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
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*state >> 40) as u32) as f32 / (1u32 << 24) as f32
}

/// 3D Fancy Clouds descriptor (blocky 12x4x12 cells drifting west at 0.03 blocks/tick).
#[derive(Clone, Debug)]
pub struct FancyCloudLayer {
    pub y_level: f32,
    pub thickness: f32,
    pub drift_x: f32,
}

impl Default for FancyCloudLayer {
    fn default() -> Self {
        Self {
            y_level: 192.0,
            thickness: 4.0,
            drift_x: 0.0,
        }
    }
}

impl FancyCloudLayer {
    pub fn step(&mut self, dt: f32) {
        self.drift_x = (self.drift_x + dt * 0.6) % 2048.0;
    }

    /// Deterministic cloud cell occupancy at cloud grid `(gx, gz)`.
    pub fn has_cloud(gx: i32, gz: i32) -> bool {
        let h = ((gx.wrapping_mul(374761393)) ^ (gz.wrapping_mul(668265263))) as u32;
        let mixed = (h ^ (h >> 13)).wrapping_mul(1274126177);
        (mixed & 0x07) < 2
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

/// Vanilla Totem of Undying full-screen pop-up animation (`EntityEvent status=35`, 2.0 seconds).
#[derive(Clone, Debug, Default)]
pub struct TotemPopAnim {
    pub remaining_secs: f32,
}

impl TotemPopAnim {
    pub fn trigger(&mut self) {
        self.remaining_secs = 2.0;
    }

    pub fn step(&mut self, dt: f32) {
        if self.remaining_secs > 0.0 {
            self.remaining_secs = (self.remaining_secs - dt).max(0.0);
        }
    }

    pub fn append_overlay(&self, verts: &mut Vec<HudVertex>, aspect: f32) {
        if self.remaining_secs <= 0.0 {
            return;
        }
        let progress = 1.0 - (self.remaining_secs / 2.0); // 0..1
        let scale = (progress * std::f32::consts::PI).sin().max(0.0) * 0.46;
        let alpha = (1.0 - progress).clamp(0.0, 1.0);
        let s = scale / aspect.max(0.5);
        // Golden Totem silhouette + emerald eyes
        push_rect(verts, -0.30 * s, -0.42 * scale, 0.30 * s, 0.42 * scale, [0.95, 0.80, 0.22, alpha]);
        push_rect(verts, -0.52 * s, -0.04 * scale, 0.52 * s, 0.16 * scale, [0.88, 0.72, 0.16, alpha]);
        push_rect(verts, -0.16 * s, 0.16 * scale, -0.04 * s, 0.28 * scale, [0.18, 0.92, 0.36, alpha]);
        push_rect(verts, 0.04 * s, 0.16 * scale, 0.16 * s, 0.28 * scale, [0.18, 0.92, 0.36, alpha]);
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
