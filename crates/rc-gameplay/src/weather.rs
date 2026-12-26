//! Dynamic 3D weather system (Clear, Rain, Thunder) with falling rain streaks
//! and periodic lightning flashes.

use glam::Vec3;
use rc_data::biomes::BiomeKind;

/// Vanilla Java Edition horizontal attraction radius for lightning rods (in blocks).
pub const LIGHTNING_ROD_RADIUS: i32 = 128;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum WeatherKind {
    Clear,
    Rain,
    Thunder,
}

impl WeatherKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => "CLEAR",
            Self::Rain => "RAIN",
            Self::Thunder => "THUNDER",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Clear => Self::Rain,
            Self::Rain => Self::Thunder,
            Self::Thunder => Self::Clear,
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PrecipitationKind {
    None,
    Rain,
    Snow,
}

pub fn precipitation_for_biome(biome: BiomeKind, raining: bool) -> PrecipitationKind {
    if !raining {
        return PrecipitationKind::None;
    }
    match biome {
        BiomeKind::Desert => PrecipitationKind::None,
        BiomeKind::Taiga => PrecipitationKind::Snow,
        _ => PrecipitationKind::Rain,
    }
}

pub fn resolve_lightning_strike(target: [i32; 3], rods: &[[i32; 3]]) -> [i32; 3] {
    let max_dist_sq = (LIGHTNING_ROD_RADIUS as i128) * (LIGHTNING_ROD_RADIUS as i128);
    let mut best: Option<(i128, [i32; 3])> = None;
    for &rod in rods {
        let dx = (rod[0] as i128) - (target[0] as i128);
        let dz = (rod[2] as i128) - (target[2] as i128);
        let dist_sq = dx * dx + dz * dz;
        let is_closer = match best {
            None => true,
            Some((best_dist_sq, _)) => dist_sq < best_dist_sq,
        };
        if dist_sq <= max_dist_sq && is_closer {
            best = Some((dist_sq, rod));
        }
    }
    best.map_or(target, |(_, pos)| pos)
}

/// A single world `(x, z)` precipitation curtain column clamped by sky-blocking roofs.
#[derive(Copy, Clone, Debug)]
pub struct PrecipColumn {
    pub x: i32,
    pub z: i32,
    pub y_min: f32,
    pub y_max: f32,
    pub is_snow: bool,
    pub light: f32,
}

/// Build precipitation curtain columns around `camera_pos` within `radius` (10 for Fancy, 5 for Fast).
/// Each `(wx, wz)` column independently queries its biome precipitation type (so biome borders show
/// rain and snow side-by-side, while deserts stay dry) and clamps `y_min` to the top of the highest
/// precipitation-blocking block so caves and eaves remain completely dry.
pub fn build_precip_columns<B, S, L>(
    camera_pos: Vec3,
    radius: i32,
    raining: bool,
    mut biome_at: B,
    mut precip_top_y: S,
    mut light_at: L,
) -> Vec<PrecipColumn>
where
    B: FnMut(i32, i32) -> BiomeKind,
    S: FnMut(i32, i32) -> f32,
    L: FnMut(i32, i32, f32) -> f32,
{
    if !raining || radius <= 0 {
        return Vec::new();
    }
    let px = camera_pos.x.floor() as i32;
    let pz = camera_pos.z.floor() as i32;
    let y_bot_limit = camera_pos.y - 12.0;
    let y_top = camera_pos.y + 12.0;
    let side = (radius * 2 + 1) as usize;
    let mut out = Vec::with_capacity(side * side);
    for dz in -radius..=radius {
        for dx in -radius..=radius {
            let wx = px + dx;
            let wz = pz + dz;
            let biome = biome_at(wx, wz);
            let precip = precipitation_for_biome(biome, true);
            if precip == PrecipitationKind::None {
                continue;
            }
            let roof = precip_top_y(wx, wz);
            let y_min = roof.max(y_bot_limit);
            if y_min >= y_top {
                continue;
            }
            let sample_y = y_min + 0.5;
            let light = light_at(wx, wz, sample_y).clamp(0.08, 1.0);
            out.push(PrecipColumn {
                x: wx,
                z: wz,
                y_min,
                y_max: y_top,
                is_snow: precip == PrecipitationKind::Snow,
                light,
            });
        }
    }
    out
}

/// W44: Active 3D forked lightning bolt (`0.15s` duration, flashes twice, illuminates sky & clouds).
#[derive(Copy, Clone, Debug)]
pub struct LightningBolt {
    pub pos: Vec3,
    pub seed: u64,
    pub remaining: f32,
    pub duration: f32,
}

impl LightningBolt {
    /// Returns visible flash intensity (`0.0..=1.0`) for two crisp flashes across `0.15s`.
    pub fn flash_intensity(&self) -> f32 {
        if self.remaining <= 0.0 || self.duration <= 0.0 {
            return 0.0;
        }
        let prog = 1.0 - (self.remaining / self.duration).clamp(0.0, 1.0);
        // Flash 1: 0.00..0.42, brief dark gap 0.42..0.58, Flash 2: 0.58..1.00
        if prog < 0.42 {
            1.0 - (prog / 0.42) * 0.25
        } else if prog < 0.58 {
            0.0
        } else {
            1.0 - ((prog - 0.58) / 0.42) * 0.35
        }
    }
}

pub struct WeatherState {
    pub kind: WeatherKind,
    pub rain_strength: f32,
    pub thunder_flash: f32,
    lightning_cooldown: f32,
    rng: u64,
    pub drops: Vec<Vec3>,
    pub columns: Vec<PrecipColumn>,
    pub lightning_bolts: Vec<LightningBolt>,
}

impl WeatherState {
    pub fn new() -> Self {
        Self {
            kind: WeatherKind::Clear,
            rain_strength: 0.0,
            thunder_flash: 0.0,
            lightning_cooldown: 4.5,
            rng: 0xD1B5_4A32_D192_ED03,
            drops: Vec::with_capacity(240),
            columns: Vec::with_capacity(441),
            lightning_bolts: Vec::new(),
        }
    }

    fn next_f32(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.rng >> 40) as f32) / ((1u32 << 24) as f32)
    }

    pub fn set(&mut self, kind: WeatherKind) {
        self.kind = kind;
    }

    pub fn cycle(&mut self) -> WeatherKind {
        self.kind = self.kind.next();
        self.kind
    }

    /// Spawn a 3D forked lightning bolt at world `pos` (`0.15s` double flash) and light up the sky.
    pub fn spawn_lightning_bolt(&mut self, pos: Vec3) {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.lightning_bolts.push(LightningBolt {
            pos,
            seed: self.rng,
            remaining: 0.15,
            duration: 0.15,
        });
        self.thunder_flash = 1.0;
    }

    /// Decay server-spawned 3D lightning bolts & sky flash in multiplayer without generating client-side strikes.
    pub fn decay_lightning_bolts(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for bolt in &mut self.lightning_bolts {
            bolt.remaining -= dt;
        }
        self.lightning_bolts.retain(|b| b.remaining > 0.0);
        let bolt_flash = self
            .lightning_bolts
            .iter()
            .map(LightningBolt::flash_intensity)
            .fold(0.0f32, f32::max);
        self.thunder_flash = ((self.thunder_flash - dt * 3.8).max(0.0)).max(bolt_flash);
    }

    pub fn step_thunder_flash(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        for bolt in &mut self.lightning_bolts {
            bolt.remaining -= dt;
        }
        self.lightning_bolts.retain(|b| b.remaining > 0.0);
        let bolt_flash = self
            .lightning_bolts
            .iter()
            .map(LightningBolt::flash_intensity)
            .fold(0.0f32, f32::max);
        self.thunder_flash = ((self.thunder_flash - dt * 3.8).max(0.0)).max(bolt_flash);
        if self.kind == WeatherKind::Thunder {
            self.lightning_cooldown -= dt;
            if self.lightning_cooldown <= 0.0 {
                self.thunder_flash = 1.0;
                self.lightning_cooldown = 4.0 + self.next_f32() * 7.0;
                return true;
            }
        }
        false
    }

    /// Rebuild per-column rain/snow curtains around `camera_pos` for the current frame.
    pub fn rebuild_columns<B, S, L>(
        &mut self,
        camera_pos: Vec3,
        radius: i32,
        enabled: bool,
        biome_at: B,
        precip_top_y: S,
        light_at: L,
    ) where
        B: FnMut(i32, i32) -> BiomeKind,
        S: FnMut(i32, i32) -> f32,
        L: FnMut(i32, i32, f32) -> f32,
    {
        if !enabled || self.rain_strength < 0.03 {
            self.columns.clear();
            return;
        }
        self.columns =
            build_precip_columns(camera_pos, radius, true, biome_at, precip_top_y, light_at);
    }

    /// Step weather rain/snow particles for `biome` and return `true` when a thunder lightning strike fires.
    pub fn step_in_biome<F>(
        &mut self,
        dt: f32,
        camera_pos: Vec3,
        biome: BiomeKind,
        mut surface_y: F,
    ) -> bool
    where
        F: FnMut(i32, i32) -> f32,
    {
        let precip = precipitation_for_biome(biome, self.kind != WeatherKind::Clear);
        let target_rain = match (self.kind, precip) {
            (WeatherKind::Clear, _) | (_, PrecipitationKind::None) => 0.0,
            (WeatherKind::Rain, _) => 0.85,
            (WeatherKind::Thunder, _) => 1.0,
        };
        let rate = if target_rain < self.rain_strength {
            3.6
        } else {
            2.2
        };
        if dt.is_finite() && dt > 0.0 {
            self.rain_strength += (target_rain - self.rain_strength) * (dt * rate).min(1.0);
        }
        let struck = self.step_thunder_flash(dt);

        if self.rain_strength < 0.03 {
            self.rain_strength = if target_rain == 0.0 {
                0.0
            } else {
                self.rain_strength
            };
            self.drops.clear();
            return struck;
        }

        let desired = (self.rain_strength * 420.0) as usize;
        if self.drops.len() > desired {
            self.drops.truncate(desired);
        }
        while self.drops.len() < desired {
            let rx = (self.next_f32() - 0.5) * 26.0;
            let ry = self.next_f32() * 18.0 - 2.0;
            let rz = (self.next_f32() - 0.5) * 26.0;
            let cand = camera_pos + Vec3::new(rx, ry, rz);
            let roof = surface_y(cand.x.floor() as i32, cand.z.floor() as i32);
            self.drops
                .push(Vec3::new(cand.x, cand.y.max(roof + 0.6), cand.z));
        }

        let fall_speed = 21.0 * dt;
        let wind_x = 1.2 * dt;
        let mut i = 0;
        while i < self.drops.len() {
            let mut p = self.drops[i];
            p.y -= fall_speed;
            p.x += wind_x;
            let roof = surface_y(p.x.floor() as i32, p.z.floor() as i32);
            if p.y <= roof + 0.35
                || p.y < camera_pos.y - 6.0
                || (p - camera_pos).length_squared() > 22.0 * 22.0
            {
                let rx = (self.next_f32() - 0.5) * 26.0;
                let ry = 10.0 + self.next_f32() * 10.0;
                let rz = (self.next_f32() - 0.5) * 26.0;
                let np = camera_pos + Vec3::new(rx, ry, rz);
                let nroof = surface_y(np.x.floor() as i32, np.z.floor() as i32);
                // Keep rain strictly above solid roofs/cave ceilings
                p = Vec3::new(np.x, np.y.max(nroof + 1.0), np.z);
            }
            self.drops[i] = p;
            i += 1;
        }
        struck
    }
}

impl Default for WeatherState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precipitation_matches_biome_rules() {
        assert_eq!(
            precipitation_for_biome(BiomeKind::Desert, true),
            PrecipitationKind::None
        );
        assert_eq!(
            precipitation_for_biome(BiomeKind::Taiga, true),
            PrecipitationKind::Snow
        );
        assert_eq!(
            precipitation_for_biome(BiomeKind::Plains, true),
            PrecipitationKind::Rain
        );
        assert_eq!(
            precipitation_for_biome(BiomeKind::Forest, true),
            PrecipitationKind::Rain
        );
        assert_eq!(
            precipitation_for_biome(BiomeKind::Ocean, true),
            PrecipitationKind::Rain
        );
        assert_eq!(
            precipitation_for_biome(BiomeKind::PaleGarden, true),
            PrecipitationKind::Rain
        );
        assert_eq!(
            precipitation_for_biome(BiomeKind::Taiga, false),
            PrecipitationKind::None
        );
        assert_eq!(
            precipitation_for_biome(BiomeKind::Plains, false),
            PrecipitationKind::None
        );
    }

    #[test]
    fn lightning_strike_attracts_to_nearest_rod_within_128_blocks() {
        let target = [0, 64, 0];
        assert_eq!(resolve_lightning_strike(target, &[]), target);
        let far_rod = [129, 70, 0];
        assert_eq!(resolve_lightning_strike(target, &[far_rod]), target);
        let edge_rod = [128, 70, 0];
        assert_eq!(resolve_lightning_strike(target, &[edge_rod]), edge_rod);
        let mid_rod = [40, 68, 30];
        let near_rod = [-10, 72, 10];
        assert_eq!(
            resolve_lightning_strike(target, &[far_rod, mid_rod, near_rod]),
            near_rod
        );
    }

    #[test]
    fn thunder_flash_timer_triggers_and_decays() {
        let mut weather = WeatherState::new();
        weather.set(WeatherKind::Rain);
        assert!(!weather.step_thunder_flash(10.0));
        assert_eq!(weather.thunder_flash, 0.0);
        weather.set(WeatherKind::Thunder);
        assert!(weather.step_thunder_flash(5.0));
        assert!((weather.thunder_flash - 1.0).abs() < 1e-6);
        assert!(!weather.step_thunder_flash(0.1));
        assert!(weather.thunder_flash > 0.0 && weather.thunder_flash < 1.0);
        assert!(!weather.step_thunder_flash(1.0));
        assert_eq!(weather.thunder_flash, 0.0);
    }
}
