use glam::{Mat4, Vec3};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CameraPerspective {
    FirstPerson,
    ThirdPersonBack,
    ThirdPersonFront,
}

impl CameraPerspective {
    pub fn cycle(self) -> Self {
        match self {
            Self::FirstPerson => Self::ThirdPersonBack,
            Self::ThirdPersonBack => Self::ThirdPersonFront,
            Self::ThirdPersonFront => Self::FirstPerson,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::FirstPerson => "First Person",
            Self::ThirdPersonBack => "Third Person (Back)",
            Self::ThirdPersonFront => "Third Person (Front)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Camera {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_radians: f32,
    pub speed: f32,
    pub perspective: CameraPerspective,
    pub damage_tilt_roll: f32,
    pub dynamic_fov_offset: f32,
    pub bow_charge: f32,
    pub shield_blocking: bool,
    /// 1.17 Spyglass smooth zoom factor (`0.0..=1.0`, narrows FOV toward ~10 deg).
    pub spyglass_zoom: f32,
    /// 1.16 Accessibility: FOV Effects scale (`0.0..=1.0`).
    pub fov_effects_scale: f32,
}

impl Camera {
    pub fn new(pos: Vec3, yaw: f32, pitch: f32) -> Self {
        Self {
            pos,
            yaw,
            pitch,
            fov_radians: 70.0_f32.to_radians(),
            speed: 18.0,
            perspective: CameraPerspective::FirstPerson,
            damage_tilt_roll: 0.0,
            dynamic_fov_offset: 0.0,
            bow_charge: 0.0,
            shield_blocking: false,
            spyglass_zoom: 0.0,
            fov_effects_scale: 1.0,
        }
    }

    pub fn forward(&self) -> Vec3 {
        let (sin_y, cos_y) = self.yaw.sin_cos();
        let (sin_p, cos_p) = self.pitch.sin_cos();
        Vec3::new(cos_y * cos_p, sin_p, sin_y * cos_p).normalize()
    }

    pub fn right(&self) -> Vec3 {
        self.forward().cross(Vec3::Y).normalize()
    }

    /// Build a collision-aware render camera for `F5` third-person perspectives.
    /// `is_solid(bx, by, bz)` prevents the camera boom from clipping inside terrain blocks.
    pub fn render_camera<F>(&self, mut is_solid: F) -> Camera
    where
        F: FnMut(i32, i32, i32) -> bool,
    {
        if self.perspective == CameraPerspective::FirstPerson {
            return self.clone();
        }
        let fwd = self.forward();
        let (boom_dir, look_yaw, look_pitch) = match self.perspective {
            CameraPerspective::ThirdPersonBack => (-fwd, self.yaw, self.pitch),
            CameraPerspective::ThirdPersonFront => {
                (fwd, self.yaw + std::f32::consts::PI, -self.pitch)
            }
            CameraPerspective::FirstPerson => unreachable!(),
        };

        // Vanilla 4.0-block camera boom with step-marching pullback on solid blocks
        let max_dist = 4.0f32;
        let steps = 20;
        let mut safe_dist = max_dist;
        for i in 1..=steps {
            let d = max_dist * (i as f32 / steps as f32);
            let p = self.pos + boom_dir * d;
            if is_solid(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32) {
                safe_dist = (d - 0.25).max(0.35);
                break;
            }
        }

        Camera {
            pos: self.pos + boom_dir * safe_dist,
            yaw: look_yaw,
            pitch: look_pitch,
            fov_radians: self.fov_radians,
            speed: self.speed,
            perspective: self.perspective,
            damage_tilt_roll: self.damage_tilt_roll,
            dynamic_fov_offset: self.dynamic_fov_offset,
            bow_charge: self.bow_charge,
            shield_blocking: self.shield_blocking,
            spyglass_zoom: self.spyglass_zoom,
            fov_effects_scale: self.fov_effects_scale,
        }
    }

    /// Trigger Vanilla first-person camera tilt when taking damage (`dir`: -1.0 or +1.0).
    pub fn trigger_damage_tilt(&mut self, dir: f32) {
        self.trigger_damage_tilt_scaled(dir, 1.0);
    }

    /// 1.19.4 Accessibility: Damage Tilt scaled by user setting (`0.0..=1.0`).
    pub fn trigger_damage_tilt_scaled(&mut self, dir: f32, scale: f32) {
        let sign = if dir >= 0.0 { 1.0 } else { -1.0 };
        self.damage_tilt_roll = sign * 0.14 * scale.clamp(0.0, 1.0);
    }

    /// Smoothly decay damage tilt roll and interpolate dynamic sprint/speed FOV.
    pub fn step_visual_effects(&mut self, dt: f32, sprinting: bool, speed_amp: i32) {
        self.damage_tilt_roll *= (-dt * 8.5).exp();
        if self.damage_tilt_roll.abs() < 0.001 {
            self.damage_tilt_roll = 0.0;
        }
        let mut target_fov_deg = if sprinting { 10.0 } else { 0.0 };
        if speed_amp > 0 {
            target_fov_deg += (speed_amp.min(4) as f32) * 3.5;
        }
        let target_rad = target_fov_deg.to_radians();
        let alpha = 1.0 - (-dt * 10.0).exp();
        self.dynamic_fov_offset += (target_rad - self.dynamic_fov_offset) * alpha;
    }

    fn effective_up(&self) -> Vec3 {
        if self.damage_tilt_roll.abs() < 0.001 {
            return Vec3::Y;
        }
        let (s, c) = self.damage_tilt_roll.sin_cos();
        (Vec3::Y * c + self.right() * s).normalize()
    }

    fn effective_fov(&self) -> f32 {
        let scale = self.fov_effects_scale.clamp(0.0, 1.0);
        let bow_zoom = -(self.bow_charge.clamp(0.0, 1.0) * 14.0_f32.to_radians());
        let base = (self.fov_radians + (self.dynamic_fov_offset + bow_zoom) * scale).clamp(0.35, 2.25);
        let spy = self.spyglass_zoom.clamp(0.0, 1.0);
        if spy > 0.001 {
            let target_spy_fov = 10.0_f32.to_radians();
            base + (target_spy_fov - base) * spy
        } else {
            base
        }
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_to_rh(self.pos, self.forward(), self.effective_up());
        let proj = Mat4::perspective_rh(self.effective_fov(), aspect.max(0.1), 0.1, 400.0);
        proj * view
    }

    /// Projection matrix with sub-pixel NDC jitter `(jx, jy)` for TAA / TSR temporal accumulation.
    pub fn view_proj_jittered(&self, aspect: f32, jitter_ndc: (f32, f32)) -> Mat4 {
        let view = Mat4::look_to_rh(self.pos, self.forward(), self.effective_up());
        let mut proj = Mat4::perspective_rh(self.effective_fov(), aspect.max(0.1), 0.1, 400.0);
        proj.z_axis.x -= jitter_ndc.0;
        proj.z_axis.y -= jitter_ndc.1;
        proj * view
    }

    pub fn rotate(&mut self, dyaw: f32, dpitch: f32) {
        self.yaw += dyaw;
        self.pitch = (self.pitch + dpitch).clamp(-1.54, 1.54);
    }
}
