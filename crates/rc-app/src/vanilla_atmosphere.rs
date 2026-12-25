//! Pure-Vanilla Atmosphere, Fancy 3D Clouds, Starfield, 8-Phase Moon, Sunrise/Sunset Glow,
//! Special Vanilla Particles (Crit/Sweep/Enchant/Drip) & Totem of Undying Pop Animation.

#![allow(dead_code)]

use crate::renderer::HudVertex;
use crate::ui::font::push_rect;

/// Deterministic Vanilla night starfield (fixed seed, normalized unit sphere directions + sizes).
#[derive(Clone, Debug)]
pub struct StarField {
    pub stars: Vec<([f32; 3], f32)>,
}

impl Default for StarField {
    fn default() -> Self {
        let mut seed: u64 = 10842; // Classic Vanilla starfield RNG seed
        let mut stars = Vec::with_capacity(240);
        for _ in 0..240 {
            let rx = next_f32(&mut seed) * 2.0 - 1.0;
            let ry = next_f32(&mut seed).abs() * 0.92 + 0.08;
            let rz = next_f32(&mut seed) * 2.0 - 1.0;
            let len = (rx * rx + ry * ry + rz * rz).sqrt().max(0.001);
            let size = 0.008 + next_f32(&mut seed) * 0.012;
            stars.push(([rx / len, ry / len, rz / len], size));
        }
        Self { stars }
    }
}

fn next_f32(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*state >> 40) as u32) as f32 / (1u32 << 24) as f32
}

/// Exact Mojang Vanilla cloud geometry & drift constants (`clouds.png` texel -> 12x4x12 blocks).
pub const CLOUD_Y_LEVEL: f32 = 192.0;
pub const CLOUD_THICKNESS: f32 = 4.0;
pub const CLOUD_CELL_SIZE: f32 = 12.0;
/// Westward drift speed: `0.03` blocks/tick at 20 TPS = `0.6` blocks/second.
pub const CLOUD_DRIFT_BLOCKS_PER_SEC: f32 = 0.6;

/// Exact Mojang 4-tier cloud face shading: top `1.0`, north/south (`±Z`) `0.9`, east/west (`±X`) `0.8`, bottom `0.7`.
#[inline]
pub fn cloud_face_shade(nx: f32, ny: f32, nz: f32) -> f32 {
    if ny > 0.5 {
        1.0
    } else if ny < -0.5 {
        0.7
    } else if nz.abs() >= nx.abs() {
        0.9
    } else {
        0.8
    }
}

/// CPU-side grid view over `textures/environment/clouds.png` for opacity & neighbor face-culling checks.
#[derive(Clone, Debug)]
pub struct CloudTextureGrid {
    pub width: u32,
    pub height: u32,
    pub opaque: Vec<bool>,
}

impl CloudTextureGrid {
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Self {
        let count = (width as usize).saturating_mul(height as usize);
        let mut opaque = Vec::with_capacity(count);
        for i in 0..count {
            let a = rgba.get(i * 4 + 3).copied().unwrap_or(0);
            opaque.push(a >= 128);
        }
        Self {
            width: width.max(1),
            height: height.max(1),
            opaque,
        }
    }

    #[inline]
    pub fn is_opaque_wrapped(&self, gx: i32, gz: i32) -> bool {
        let x = gx.rem_euclid(self.width as i32) as usize;
        let z = gz.rem_euclid(self.height as i32) as usize;
        self.opaque
            .get(z * self.width as usize + x)
            .copied()
            .unwrap_or(false)
    }

    /// True only when cell `(gx, gz)` is opaque and the neighbor along `(dx, dz)` is transparent.
    #[inline]
    pub fn should_emit_side(&self, gx: i32, gz: i32, dx: i32, dz: i32) -> bool {
        self.is_opaque_wrapped(gx, gz) && !self.is_opaque_wrapped(gx + dx, gz + dz)
    }
}

/// 3D Fancy Clouds descriptor (blocky 12x4x12 cells drifting west at 0.03 blocks/tick = 0.6 blocks/sec).
#[derive(Clone, Debug)]
pub struct FancyCloudLayer {
    pub y_level: f32,
    pub thickness: f32,
    pub drift_x: f32,
}

impl Default for FancyCloudLayer {
    fn default() -> Self {
        Self {
            y_level: CLOUD_Y_LEVEL,
            thickness: CLOUD_THICKNESS,
            drift_x: 0.0,
        }
    }
}

impl FancyCloudLayer {
    pub fn step(&mut self, dt: f32) {
        self.drift_x = (self.drift_x + dt * CLOUD_DRIFT_BLOCKS_PER_SEC) % (256.0 * CLOUD_CELL_SIZE);
    }

    /// Sample cloud cell occupancy from a real `clouds.png` grid when available, else fallback.
    pub fn has_cloud_in_grid(grid: &CloudTextureGrid, gx: i32, gz: i32) -> bool {
        grid.is_opaque_wrapped(gx, gz)
    }
}

/// Vanilla 8-phase moon UV offset `(u_col 0..=3, v_row 0..=1)` from `day_count % 8`.
#[inline]
pub fn moon_phase_uv_cell(day_count: u64) -> (u32, u32) {
    let phase = (day_count % 8) as u32;
    (phase % 4, phase / 4)
}

/// Sunrise / sunset warm orange-red horizon tint factor (`0.0..=1.0`) from Vanilla `time_of_day` (`0..24000`).
pub fn sunrise_sunset_glow(time_of_day: i64) -> ([f32; 3], f32) {
    let t = (time_of_day.rem_euclid(24000)) as f32;
    let dist_sunset = (t - 12500.0).abs();
    let dist_sunrise = (t - 23000.0).abs().min((t + 1000.0).abs());
    let strength = (1.0 - dist_sunset.min(dist_sunrise) / 1400.0).clamp(0.0, 1.0);
    ([0.96, 0.44, 0.18], strength)
}

/// Vanilla biome precipitation classification (snow in cold biomes, none in desert/savanna, rain otherwise).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BiomePrecipitation {
    None,
    Rain,
    Snow,
}

pub fn precipitation_for_temperature(temp: f32) -> BiomePrecipitation {
    if temp < 0.15 {
        BiomePrecipitation::Snow
    } else if temp > 1.5 {
        BiomePrecipitation::None
    } else {
        BiomePrecipitation::Rain
    }
}

/// Special Vanilla particle presets (Crit star, Sweep attack arc, Enchanting rune, Ceiling drip).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum VanillaParticlePreset {
    CritGoldStar,
    SweepArc,
    EnchantRune,
    WaterDrip,
    LavaDrip,
    PortalPurple,
    TotemSparkle,
}

impl VanillaParticlePreset {
    pub fn color_rgba(self) -> [f32; 4] {
        match self {
            Self::CritGoldStar => [0.98, 0.86, 0.35, 1.0],
            Self::SweepArc => [0.94, 0.96, 1.0, 0.88],
            Self::EnchantRune => [0.76, 0.82, 1.0, 0.95],
            Self::WaterDrip => [0.20, 0.48, 0.98, 0.90],
            Self::LavaDrip => [1.0, 0.38, 0.06, 0.96],
            Self::PortalPurple => [0.68, 0.22, 0.95, 0.92],
            Self::TotemSparkle => [0.35, 0.96, 0.42, 0.98],
        }
    }
}

/// W59: 3D pop-up kinematic pose for the Totem of Undying (`EntityEvent status=35`).
#[derive(Copy, Clone, Debug)]
pub struct TotemPose {
    pub depth: f32,
    pub scale: f32,
    pub rot_y: f32,
    pub rot_z: f32,
    pub alpha: f32,
}

/// Vanilla Totem of Undying full-screen 3D pop-up animation (`EntityEvent status=35`, 2.0 seconds).
#[derive(Clone, Debug, Default)]
pub struct TotemPopAnim {
    pub remaining_secs: f32,
}

impl TotemPopAnim {
    pub fn trigger(&mut self) {
        self.remaining_secs = 2.0;
    }

    pub fn active(&self) -> bool {
        self.remaining_secs > 0.001
    }

    pub fn progress(&self) -> f32 {
        (1.0 - (self.remaining_secs / 2.0)).clamp(0.0, 1.0)
    }

    pub fn step(&mut self, dt: f32) {
        if self.remaining_secs > 0.0 {
            self.remaining_secs = (self.remaining_secs - dt).max(0.0);
        }
    }

    /// Compute damped bounce depth, scale, Y/Z full-revolution tumble, and tail fade.
    pub fn pose(&self) -> Option<TotemPose> {
        if !self.active() {
            return None;
        }
        let p = self.progress();
        // Damped elastic bounce flying from deep inside the screen toward the viewer
        let bounce = 1.0 - (-p * 6.5).exp() * (p * 11.0).cos();
        let tail = ((p - 0.65) / 0.35).clamp(0.0, 1.0);
        let smooth_tail = tail * tail * (3.0 - 2.0 * tail);
        let scale = (0.10 + 0.56 * bounce.max(0.0)) * (1.0 - 0.25 * smooth_tail);
        let depth = 1.80 - 1.12 * (1.0 - (1.0 - p).powi(3));
        // Graceful full 360° Y-axis tumble with gentle Z-axis sway
        let rot_y = p * std::f32::consts::TAU + (p * std::f32::consts::PI * 3.0).sin() * 0.16;
        let rot_z = (p * std::f32::consts::TAU).sin() * 0.36;
        let alpha = (1.0 - smooth_tail).clamp(0.0, 1.0);
        Some(TotemPose {
            depth,
            scale,
            rot_y,
            rot_z,
            alpha,
        })
    }

    pub fn append_overlay(&self, verts: &mut Vec<HudVertex>, _aspect: f32) {
        let Some(pose) = self.pose() else { return };
        // Soft golden-emerald flash halo behind the real 3D extruded totem model
        let p = self.progress();
        let flash = (1.0 - p * 2.2).clamp(0.0, 1.0);
        if flash > 0.01 {
            push_rect(
                verts,
                -1.0,
                -1.0,
                1.0,
                1.0,
                [0.98, 0.88, 0.32, flash * 0.22 * pose.alpha],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sunset_glow_peaks_at_12500() {
        let (_, peak) = sunrise_sunset_glow(12500);
        let (_, noon) = sunrise_sunset_glow(6000);
        assert!(peak > 0.95);
        assert!(noon < 0.01);
    }
}
