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

pub struct WeatherState {
    pub kind: WeatherKind,
    pub rain_strength: f32,
    pub thunder_flash: f32,
    lightning_cooldown: f32,
    rng: u64,
    pub drops: Vec<Vec3>,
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

    pub fn step_thunder_flash(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        self.thunder_flash = (self.thunder_flash - dt * 3.8).max(0.0);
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

    /// Step weather rain/snow particles for `biome` and return `true` when a thunder lightning strike fires.
    pub fn step_in_biome<F>(&mut self, dt: f32, camera_pos: Vec3, biome: BiomeKind, mut surface_y: F) -> bool
    where
        F: FnMut(i32, i32) -> f32,
    {
        let precip = precipitation_for_biome(biome, self.kind != WeatherKind::Clear);
        let target_rain = match (self.kind, precip) {
            (WeatherKind::Clear, _) | (_, PrecipitationKind::None) => 0.0,
            (WeatherKind::Rain, _) => 0.85,
            (WeatherKind::Thunder, _) => 1.0,
        };
        let rate = if target_rain < self.rain_strength { 3.6 } else { 2.2 };
        if dt.is_finite() && dt > 0.0 {
            self.rain_strength += (target_rain - self.rain_strength) * (dt * rate).min(1.0);
        }
        let struck = self.step_thunder_flash(dt);

        if self.rain_strength < 0.03 {
            self.rain_strength = if target_rain == 0.0 { 0.0 } else { self.rain_strength };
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
            self.drops.push(Vec3::new(cand.x, cand.y.max(roof + 0.6), cand.z));
        }

        let fall_speed = 21.0 * dt;
        let wind_x = 1.2 * dt;
        let mut i = 0;
        while i < self.drops.len() {
            let mut p = self.drops[i];
            p.y -= fall_speed;
            p.x += wind_x;
            let roof = surface_y(p.x.floor() as i32, p.z.floor() as i32);
            if p.y <= roof + 0.35 || p.y < camera_pos.y - 6.0 || (p - camera_pos).length_squared() > 22.0 * 22.0 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precipitation_matches_biome_rules() {
        assert_eq!(precipitation_for_biome(BiomeKind::Desert, true), PrecipitationKind::None);
        assert_eq!(precipitation_for_biome(BiomeKind::Taiga, true), PrecipitationKind::Snow);
        assert_eq!(precipitation_for_biome(BiomeKind::Plains, true), PrecipitationKind::Rain);
        assert_eq!(precipitation_for_biome(BiomeKind::Forest, true), PrecipitationKind::Rain);
        assert_eq!(precipitation_for_biome(BiomeKind::Ocean, true), PrecipitationKind::Rain);
        assert_eq!(precipitation_for_biome(BiomeKind::PaleGarden, true), PrecipitationKind::Rain);
        assert_eq!(precipitation_for_biome(BiomeKind::Taiga, false), PrecipitationKind::None);
        assert_eq!(precipitation_for_biome(BiomeKind::Plains, false), PrecipitationKind::None);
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
        assert_eq!(resolve_lightning_strike(target, &[far_rod, mid_rod, near_rod]), near_rod);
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
