//! Dynamic 3D weather system (Clear, Rain, Thunder) with falling rain streaks
//! and periodic lightning flashes.

use glam::Vec3;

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

    pub fn step(&mut self, dt: f32, camera_pos: Vec3) {
        let target_rain = match self.kind {
            WeatherKind::Clear => 0.0,
            WeatherKind::Rain => 0.85,
            WeatherKind::Thunder => 1.0,
        };
        self.rain_strength += (target_rain - self.rain_strength) * (dt * 1.8).min(1.0);
        self.thunder_flash = (self.thunder_flash - dt * 3.8).max(0.0);

        if self.kind == WeatherKind::Thunder {
            self.lightning_cooldown -= dt;
            if self.lightning_cooldown <= 0.0 {
                self.thunder_flash = 1.0;
                self.lightning_cooldown = 4.0 + self.next_f32() * 7.0;
            }
        }

        if self.rain_strength < 0.05 {
            self.drops.clear();
            return;
        }

        let desired = (self.rain_strength * 220.0) as usize;
        while self.drops.len() < desired {
            let rx = (self.next_f32() - 0.5) * 32.0;
            let ry = self.next_f32() * 18.0 - 4.0;
            let rz = (self.next_f32() - 0.5) * 32.0;
            self.drops.push(camera_pos + Vec3::new(rx, ry, rz));
        }

        let fall_speed = 19.0 * dt;
        let wind_x = 1.6 * dt;
        let len = self.drops.len();
        for i in 0..len {
            let mut p = self.drops[i];
            p.y -= fall_speed;
            p.x += wind_x;
            if p.y < camera_pos.y - 6.0 || (p - camera_pos).length_squared() > 24.0 * 24.0 {
                let rx = (self.next_f32() - 0.5) * 32.0;
                let ry = 10.0 + self.next_f32() * 10.0;
                let rz = (self.next_f32() - 0.5) * 32.0;
                p = camera_pos + Vec3::new(rx, ry, rz);
            }
            self.drops[i] = p;
        }
    }
}
