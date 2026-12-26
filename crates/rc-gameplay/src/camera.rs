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
    pub underwater_fov_blend: f32,
    pub view_bob_offset: Vec3,
    /// N43 (v212): Cinematic Camera smooth inertial damping toggle.
    pub cinematic_mode: bool,
    cinematic_vel_yaw: f32,
    cinematic_vel_pitch: f32,
}

/// N43 (v212): Official Mojang Java Edition cubic mouse sensitivity conversion:
/// `f = sens * 0.6 + 0.2; mult = f^3 * 8.0 * 0.15` (degrees per raw pixel -> radians).
pub fn mojang_mouse_delta_radians(
    dx: f64,
    dy: f64,
    mouse_sens: f32,
    invert_y: bool,
    zoom_scale: f32,
) -> (f32, f32) {
    // RustCraft default mouse_sens = 1.0 corresponds to Vanilla slider 0.5 (100%).
    let sens = (mouse_sens * 0.5).clamp(0.0, 1.5);
    let f = sens * 0.6 + 0.2;
    let mult_deg = f * f * f * 8.0 * 0.15;
    let rad_per_px = mult_deg.to_radians() * zoom_scale.clamp(0.05, 2.0);
    let pitch_sign = if invert_y { 1.0 } else { -1.0 };
    (
        (dx as f32) * rad_per_px,
        (dy as f32) * rad_per_px * pitch_sign,
    )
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
            underwater_fov_blend: 0.0,
            view_bob_offset: Vec3::ZERO,
            cinematic_mode: false,
            cinematic_vel_yaw: 0.0,
            cinematic_vel_pitch: 0.0,
        }
    }

    pub fn forward(&self) -> Vec3 {
        let (sin_y, cos_y) = self.yaw.sin_cos();
        let (sin_p, cos_p) = self.pitch.sin_cos();
        Vec3::new(cos_y * cos_p, sin_p, sin_y * cos_p)
            .try_normalize()
            .unwrap_or(Vec3::NEG_Z)
    }

    pub fn right(&self) -> Vec3 {
        self.forward()
            .cross(Vec3::Y)
            .try_normalize()
            .unwrap_or(Vec3::X)
    }

    /// Build a collision-aware render camera for `F5` third-person perspectives.
    /// `is_solid(bx, by, bz)` prevents the camera boom from clipping inside terrain blocks.
    pub fn render_camera<F>(&self, mut is_solid: F) -> Camera
    where
        F: FnMut(i32, i32, i32) -> bool,
    {
        let fwd = self.forward();
        let (boom_dir, look_yaw, look_pitch) = match self.perspective {
            CameraPerspective::FirstPerson => return self.clone(),
            CameraPerspective::ThirdPersonBack => (-fwd, self.yaw, self.pitch),
            CameraPerspective::ThirdPersonFront => {
                (fwd, self.yaw + std::f32::consts::PI, -self.pitch)
            }
        };

        // W59: Spring-Arm voxel raycast (3D DDA + 4-corner near-plane frustum margin).
        // Clips smoothly to 0.12 blocks in front of the nearest solid collidable face.
        let max_dist = 4.0_f32;
        let wall_margin = 0.12_f32;
        let dir = boom_dir.normalize_or_zero();
        let right = dir.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        let up = right.cross(dir).normalize_or_zero();
        let corner_pad = 0.09_f32;
        let offsets = [
            Vec3::ZERO,
            right * corner_pad + up * corner_pad,
            -right * corner_pad + up * corner_pad,
            right * corner_pad - up * corner_pad,
            -right * corner_pad - up * corner_pad,
        ];

        let mut safe_dist = max_dist;
        for off in offsets {
            let origin = self.pos + off;
            let mut vx = origin.x.floor() as i32;
            let mut vy = origin.y.floor() as i32;
            let mut vz = origin.z.floor() as i32;

            let step_x = if dir.x > 0.0 {
                1
            } else if dir.x < 0.0 {
                -1
            } else {
                0
            };
            let step_y = if dir.y > 0.0 {
                1
            } else if dir.y < 0.0 {
                -1
            } else {
                0
            };
            let step_z = if dir.z > 0.0 {
                1
            } else if dir.z < 0.0 {
                -1
            } else {
                0
            };

            let t_delta_x = if dir.x != 0.0 {
                (1.0 / dir.x).abs()
            } else {
                f32::INFINITY
            };
            let t_delta_y = if dir.y != 0.0 {
                (1.0 / dir.y).abs()
            } else {
                f32::INFINITY
            };
            let t_delta_z = if dir.z != 0.0 {
                (1.0 / dir.z).abs()
            } else {
                f32::INFINITY
            };

            let mut t_max_x = if dir.x > 0.0 {
                ((vx as f32 + 1.0) - origin.x) / dir.x
            } else if dir.x < 0.0 {
                (vx as f32 - origin.x) / dir.x
            } else {
                f32::INFINITY
            };
            let mut t_max_y = if dir.y > 0.0 {
                ((vy as f32 + 1.0) - origin.y) / dir.y
            } else if dir.y < 0.0 {
                (vy as f32 - origin.y) / dir.y
            } else {
                f32::INFINITY
            };
            let mut t_max_z = if dir.z > 0.0 {
                ((vz as f32 + 1.0) - origin.z) / dir.z
            } else if dir.z < 0.0 {
                (vz as f32 - origin.z) / dir.z
            } else {
                f32::INFINITY
            };

            let mut t_hit;
            for _ in 0..16 {
                if t_max_x < t_max_y {
                    if t_max_x < t_max_z {
                        t_hit = t_max_x;
                        if t_hit >= safe_dist {
                            break;
                        }
                        vx += step_x;
                        t_max_x += t_delta_x;
                    } else {
                        t_hit = t_max_z;
                        if t_hit >= safe_dist {
                            break;
                        }
                        vz += step_z;
                        t_max_z += t_delta_z;
                    }
                } else if t_max_y < t_max_z {
                    t_hit = t_max_y;
                    if t_hit >= safe_dist {
                        break;
                    }
                    vy += step_y;
                    t_max_y += t_delta_y;
                } else {
                    t_hit = t_max_z;
                    if t_hit >= safe_dist {
                        break;
                    }
                    vz += step_z;
                    t_max_z += t_delta_z;
                }
                if is_solid(vx, vy, vz) {
                    safe_dist = safe_dist.min((t_hit - wall_margin).max(0.0));
                    break;
                }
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
            underwater_fov_blend: self.underwater_fov_blend,
            view_bob_offset: self.view_bob_offset,
            cinematic_mode: self.cinematic_mode,
            cinematic_vel_yaw: 0.0,
            cinematic_vel_pitch: 0.0,
        }
    }

    /// Trigger Vanilla first-person camera tilt when taking damage (`dir`: -1.0 or +1.0).
    pub fn trigger_damage_tilt(&mut self, dir: f32) {
        self.trigger_damage_tilt_scaled(dir, 1.0);
    }

    /// W57: Authentic Vanilla `14°` directional Damage Tilt scaled by user Accessibility setting (`0.0..=1.0`).
    pub fn trigger_damage_tilt_scaled(&mut self, dir: f32, scale: f32) {
        let sign = if dir >= 0.0 { 1.0 } else { -1.0 };
        self.damage_tilt_roll = sign * 14.0_f32.to_radians() * scale.clamp(0.0, 1.0);
    }

    /// W57: Trigger directional roll impulse directly from server `HurtAnimation` `hurt_yaw` (degrees).
    pub fn trigger_directional_hurt(&mut self, hurt_yaw_deg: f32, scale: f32) {
        let rel = (hurt_yaw_deg.to_radians() - self.yaw).sin();
        let dir = if rel.abs() < 0.05 { 1.0 } else { rel.signum() };
        self.trigger_damage_tilt_scaled(dir, scale);
    }

    /// Smoothly decay damage tilt roll and interpolate dynamic sprint/speed FOV.
    pub fn step_visual_effects(&mut self, dt: f32, sprinting: bool, speed_amp: i32) {
        self.step_visual_effects_ext(dt, sprinting, false, speed_amp, false);
    }

    /// W57: Frame-rate-independent exponential FOV blending combining sprint (`+10%`),
    /// creative flight (`+10%`), speed/slowness attributes, and underwater refraction (`60/70`).
    pub fn step_visual_effects_ext(
        &mut self,
        dt: f32,
        sprinting: bool,
        flying: bool,
        speed_amp: i32,
        underwater: bool,
    ) {
        if !dt.is_finite() {
            return;
        }
        let dt = dt.clamp(0.0, 0.1);
        self.damage_tilt_roll *= (-dt * 8.5).exp();
        if self.damage_tilt_roll.abs() < 0.001 {
            self.damage_tilt_roll = 0.0;
        }
        let mut mul = 1.0_f32;
        if sprinting {
            mul += 0.08;
        }
        if flying {
            mul += 0.08;
        }
        if speed_amp > 0 {
            mul += (speed_amp.min(5) as f32) * 0.05;
        } else if speed_amp < 0 {
            mul -= ((-speed_amp).min(4) as f32) * 0.06;
        }
        let target_rad = self.fov_radians * (mul.clamp(0.70, 1.38) - 1.0);
        let alpha = 1.0 - (-dt * 6.5).exp();
        self.dynamic_fov_offset += (target_rad - self.dynamic_fov_offset) * alpha;

        let target_uw = if underwater { 1.0 } else { 0.0 };
        self.underwater_fov_blend +=
            (target_uw - self.underwater_fov_blend) * (1.0 - (-dt * 6.5).exp());
    }

    /// W57: Smooth Vanilla-style figure-8 camera view bobbing (active only while moving on ground).
    pub fn step_view_bob(&mut self, walk_bob: f32, horiz_speed: f32, active: bool, dt: f32) {
        if !dt.is_finite() {
            return;
        }
        let dt = dt.clamp(0.0, 0.1);
        let target = if active && horiz_speed > 0.015 {
            let amp = (horiz_speed * 0.14).clamp(0.0, 0.048);
            let bx = walk_bob.sin() * amp * 0.70;
            // Smooth cosine dip (continuous derivative, no sharp V-cusp like sin().abs())
            let by = -(walk_bob * 2.0).cos() * 0.5 * amp;
            self.right().normalize_or_zero() * bx + Vec3::Y * by
        } else {
            Vec3::ZERO
        };
        let alpha = 1.0 - (-dt * 10.0).exp();
        self.view_bob_offset = self.view_bob_offset.lerp(target, alpha);
    }

    fn effective_up(&self) -> Vec3 {
        if self.damage_tilt_roll.abs() < 0.001 {
            return Vec3::Y;
        }
        let (s, c) = self.damage_tilt_roll.sin_cos();
        (Vec3::Y * c + self.right() * s).try_normalize().unwrap_or(Vec3::Y)
    }

    fn effective_fov(&self) -> f32 {
        let scale = self.fov_effects_scale.clamp(0.0, 1.0);
        let bow_zoom = -(self.bow_charge.clamp(0.0, 1.0) * 14.0_f32.to_radians());
        let uw_mul = 1.0 + (60.0 / 70.0 - 1.0) * self.underwater_fov_blend.clamp(0.0, 1.0);
        let base = ((self.fov_radians + (self.dynamic_fov_offset + bow_zoom) * scale) * uw_mul)
            .clamp(0.35, 2.25);
        let spy = self.spyglass_zoom.clamp(0.0, 1.0);
        if spy > 0.001 {
            // Smooth 0.1x telephoto zoom matching Vanilla Spyglass scope
            let target_spy_fov = (base * 0.10).clamp(0.06, 0.25);
            base + (target_spy_fov - base) * spy
        } else {
            base
        }
    }

    /// W56: Proportional mouse-look sensitivity damping while zoomed through a Spyglass (`0.1x`).
    pub fn spyglass_sensitivity_scale(&self) -> f32 {
        let spy = self.spyglass_zoom.clamp(0.0, 1.0);
        1.0 - spy * 0.90
    }

    /// F32: Compute dynamic far clip plane `z_far` from chunk render distance (chunks -> blocks),
    /// ensuring distant chunks, clouds, and sky horizon are never clipped while preserving depth precision.
    #[inline]
    pub fn z_far_for_render_distance(render_distance_chunks: u32) -> f32 {
        let rd_blocks = (render_distance_chunks.max(2) as f32) * 16.0;
        (rd_blocks * 2.5 + 128.0).clamp(256.0, 2048.0)
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.view_proj_with_z_far(aspect, 400.0)
    }

    pub fn view_proj_with_z_far(&self, aspect: f32, z_far: f32) -> Mat4 {
        let view = Mat4::look_to_rh(
            self.pos + self.view_bob_offset,
            self.forward(),
            self.effective_up(),
        );
        let proj =
            Mat4::perspective_rh(self.effective_fov(), aspect.max(0.1), 0.1, z_far.max(64.0));
        proj * view
    }

    /// Projection matrix with sub-pixel NDC jitter `(jx, jy)` for TAA / TSR temporal accumulation.
    pub fn view_proj_jittered(&self, aspect: f32, jitter_ndc: (f32, f32)) -> Mat4 {
        self.view_proj_jittered_with_z_far(aspect, jitter_ndc, 400.0)
    }

    pub fn view_proj_jittered_with_z_far(
        &self,
        aspect: f32,
        jitter_ndc: (f32, f32),
        z_far: f32,
    ) -> Mat4 {
        let view = Mat4::look_to_rh(
            self.pos + self.view_bob_offset,
            self.forward(),
            self.effective_up(),
        );
        let mut proj =
            Mat4::perspective_rh(self.effective_fov(), aspect.max(0.1), 0.1, z_far.max(64.0));
        proj.z_axis.x -= jitter_ndc.0;
        proj.z_axis.y -= jitter_ndc.1;
        proj * view
    }

    pub fn rotate(&mut self, dyaw: f32, dpitch: f32) {
        if dyaw.is_finite() {
            self.yaw = (self.yaw + dyaw).rem_euclid(std::f32::consts::TAU);
        }
        if dpitch.is_finite() {
            self.pitch = (self.pitch + dpitch).clamp(-1.54, 1.54);
        }
    }

    /// N43 (v212): Toggle Cinematic Camera smooth inertia mode; clears residual drift on disable.
    pub fn toggle_cinematic(&mut self) -> bool {
        self.cinematic_mode = !self.cinematic_mode;
        if !self.cinematic_mode {
            self.cinematic_vel_yaw = 0.0;
            self.cinematic_vel_pitch = 0.0;
        }
        self.cinematic_mode
    }

    /// N43 (v212): Apply mouse/stick look delta directly, or feed smooth inertial velocity in Cinematic mode.
    pub fn apply_look_delta(&mut self, dyaw: f32, dpitch: f32) {
        if self.cinematic_mode {
            self.cinematic_vel_yaw = (self.cinematic_vel_yaw + dyaw * 0.45).clamp(-1.8, 1.8);
            self.cinematic_vel_pitch = (self.cinematic_vel_pitch + dpitch * 0.45).clamp(-1.4, 1.4);
        } else {
            self.rotate(dyaw, dpitch);
        }
    }

    /// N43 (v212): Advance Cinematic Camera exponential inertial damping every frame.
    pub fn step_cinematic(&mut self, dt: f32) {
        if !self.cinematic_mode {
            return;
        }
        let dt = dt.clamp(0.0, 0.1);
        let factor = 1.0 - (-dt * 4.5).exp();
        let step_y = self.cinematic_vel_yaw * factor;
        let step_p = self.cinematic_vel_pitch * factor;
        self.rotate(step_y, step_p);
        let decay = (-dt * 3.8).exp();
        self.cinematic_vel_yaw *= decay;
        self.cinematic_vel_pitch *= decay;
        if self.cinematic_vel_yaw.abs() < 1e-5 {
            self.cinematic_vel_yaw = 0.0;
        }
        if self.cinematic_vel_pitch.abs() < 1e-5 {
            self.cinematic_vel_pitch = 0.0;
        }
    }
}
