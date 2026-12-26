//! Multiplayer remote entity 60/144Hz smooth interpolation (`RemoteEntityTrack`)
//! and skeletal limb/pose animation state machine (`EntityAnimState` -> `EntityAnimPose`).
//!
//! Aligns with Vanilla Java Edition's 3-tick (`150 ms` at 20 Hz) position/rotation interpolation,
//! shortest-path `±180°` yaw wrapping, large-displacement teleport snapping, and speed-driven
//! limb swing / arm swing / hurt flash / posture blending.

use std::f32::consts::{PI, TAU};

/// Vanilla `LivingEntity` default interpolation window (`3` ticks at 20 Hz = `0.15 s`).
pub const DEFAULT_INTERP_TICKS: f32 = 3.0;
pub const DEFAULT_INTERP_SECS: f32 = DEFAULT_INTERP_TICKS / 20.0;

/// Displacement threshold (blocks) above which a server update snaps immediately instead of
/// stretching across the world.
pub const DEFAULT_TELEPORT_SNAP_DIST: f64 = 8.0;

/// Vanilla player base walking speed (blocks/sec) used to normalize limb swing amplitude.
const VANILLA_WALK_SPEED_BPS: f32 = 4.317;

/// Vanilla arm swing duration (`6` ticks at 20 Hz = `0.30 s`).
const SWING_DURATION_SECS: f32 = 0.30;

/// Vanilla red hurt-flash duration (`10` ticks at 20 Hz = `0.50 s`).
const HURT_FLASH_SECS: f32 = 0.50;

/// Wrap an angle in degrees into `(-180.0, 180.0]`, returning `0.0` for non-finite inputs.
#[inline]
pub fn wrap_degrees(deg: f32) -> f32 {
    if !deg.is_finite() {
        return 0.0;
    }
    let mut w = (deg + 180.0).rem_euclid(360.0) - 180.0;
    if w <= -180.0 {
        w += 360.0;
    }
    w
}

/// Shortest signed angular delta in degrees from `from_deg` to `to_deg` (`[-180.0, 180.0]`).
#[inline]
pub fn shortest_angle_delta(from_deg: f32, to_deg: f32) -> f32 {
    if !from_deg.is_finite() || !to_deg.is_finite() {
        return 0.0;
    }
    wrap_degrees(to_deg - from_deg)
}

/// Interpolate smoothly along the shortest arc between `from_deg` and `to_deg`.
#[inline]
pub fn lerp_angle_deg(from_deg: f32, to_deg: f32, alpha: f32) -> f32 {
    let a = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    wrap_degrees(from_deg + shortest_angle_delta(from_deg, to_deg) * a)
}

/// Sanitize a 3D world position; returns `None` if any coordinate is `NaN` or infinite.
#[inline]
fn sanitize_pos(pos: [f64; 3]) -> Option<[f64; 3]> {
    if pos[0].is_finite() && pos[1].is_finite() && pos[2].is_finite() {
        Some(pos)
    } else {
        None
    }
}

/// Frame-ready interpolated transform returned by [`RemoteEntityTrack::advance`].
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct InterpolatedTransform {
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    /// Instantaneous horizontal movement speed in blocks/sec (0.0 on teleport snap).
    pub horiz_speed_bps: f32,
    /// True on a frame where a large displacement caused a direct teleport snap.
    pub snapped: bool,
}

/// Smooth 20 Hz → 60/144 Hz interpolation track for a remote multiplayer entity.
#[derive(Clone, Debug)]
pub struct RemoteEntityTrack {
    pub current_pos: [f64; 3],
    pub target_pos: [f64; 3],
    pub current_yaw: f32,
    pub target_yaw: f32,
    pub current_pitch: f32,
    pub target_pitch: f32,
    pub current_head_yaw: f32,
    pub target_head_yaw: f32,
    pub remaining_interp_secs: f32,
    pub interp_duration_secs: f32,
    pub teleport_snap_dist: f64,
    snapped_this_frame: bool,
}

impl RemoteEntityTrack {
    /// Create a track initialized at a known spawn position and orientation.
    /// Create a track with custom interpolation duration and teleport snap threshold
    /// (used for high-speed projectiles and vehicles).
    pub fn with_tuning(
        pos: [f64; 3],
        yaw: f32,
        pitch: f32,
        head_yaw: f32,
        interp_duration_secs: f32,
        teleport_snap_dist: f64,
    ) -> Self {
        let mut tr = Self::new(pos, yaw, pitch, head_yaw);
        tr.interp_duration_secs = interp_duration_secs.clamp(0.02, 0.50);
        tr.teleport_snap_dist = teleport_snap_dist.max(4.0);
        tr
    }

    pub fn new(pos: [f64; 3], yaw: f32, pitch: f32, head_yaw: f32) -> Self {
        let safe_pos = sanitize_pos(pos).unwrap_or([0.0, 0.0, 0.0]);
        let safe_yaw = wrap_degrees(yaw);
        let safe_pitch = if pitch.is_finite() {
            pitch.clamp(-90.0, 90.0)
        } else {
            0.0
        };
        let safe_head = wrap_degrees(head_yaw);
        Self {
            current_pos: safe_pos,
            target_pos: safe_pos,
            current_yaw: safe_yaw,
            target_yaw: safe_yaw,
            current_pitch: safe_pitch,
            target_pitch: safe_pitch,
            current_head_yaw: safe_head,
            target_head_yaw: safe_head,
            remaining_interp_secs: 0.0,
            interp_duration_secs: DEFAULT_INTERP_SECS,
            teleport_snap_dist: DEFAULT_TELEPORT_SNAP_DIST,
            snapped_this_frame: false,
        }
    }

    /// P1-F5-02 / P1-F6-02: Immediately synchronize both current and target transforms
    /// (used for locally piloted vehicles and mounted passengers so `advance()` never
    /// pulls them backward to a stale pre-mount or pre-prediction position).
    pub fn snap_to(&mut self, pos: [f64; 3], yaw: f32) {
        if let Some(safe_pos) = sanitize_pos(pos) {
            self.current_pos = safe_pos;
            self.target_pos = safe_pos;
        }
        let safe_yaw = wrap_degrees(yaw);
        self.current_yaw = safe_yaw;
        self.target_yaw = safe_yaw;
        self.remaining_interp_secs = 0.0;
    }

    /// Push a new 20 Hz server position/orientation update.
    /// Non-finite inputs are ignored safely; displacements exceeding `teleport_snap_dist`
    /// snap directly without visual stretching.
    pub fn push_server_update(
        &mut self,
        pos: [f64; 3],
        yaw: f32,
        pitch: f32,
        head_yaw: Option<f32>,
    ) {
        let Some(next_pos) = sanitize_pos(pos) else {
            return;
        };
        let next_yaw = if yaw.is_finite() {
            wrap_degrees(yaw)
        } else {
            self.target_yaw
        };
        let next_pitch = if pitch.is_finite() {
            pitch.clamp(-90.0, 90.0)
        } else {
            self.target_pitch
        };
        let next_head = match head_yaw {
            Some(h) if h.is_finite() => wrap_degrees(h),
            Some(_) => self.target_head_yaw,
            None => next_yaw,
        };

        let dx = next_pos[0] - self.current_pos[0];
        let dy = next_pos[1] - self.current_pos[1];
        let dz = next_pos[2] - self.current_pos[2];
        let dist_sq = dx * dx + dy * dy + dz * dz;
        let snap_limit = if self.teleport_snap_dist.is_finite() && self.teleport_snap_dist > 0.0 {
            self.teleport_snap_dist
        } else {
            DEFAULT_TELEPORT_SNAP_DIST
        };

        if dist_sq > snap_limit * snap_limit {
            self.current_pos = next_pos;
            self.target_pos = next_pos;
            self.current_yaw = next_yaw;
            self.target_yaw = next_yaw;
            self.current_pitch = next_pitch;
            self.target_pitch = next_pitch;
            self.current_head_yaw = next_head;
            self.target_head_yaw = next_head;
            self.remaining_interp_secs = 0.0;
            self.snapped_this_frame = true;
        } else {
            self.target_pos = next_pos;
            self.target_yaw = next_yaw;
            self.target_pitch = next_pitch;
            self.target_head_yaw = next_head;
            self.remaining_interp_secs =
                if self.interp_duration_secs.is_finite() && self.interp_duration_secs > 0.0 {
                    self.interp_duration_secs
                } else {
                    DEFAULT_INTERP_SECS
                };
            self.snapped_this_frame = false;
        }
    }

    /// Push a head-only rotation packet (`RotateHead`) without altering body position.
    pub fn push_head_yaw(&mut self, head_yaw: f32) {
        if !head_yaw.is_finite() {
            return;
        }
        self.target_head_yaw = wrap_degrees(head_yaw);
        if self.remaining_interp_secs <= 0.0 {
            self.remaining_interp_secs =
                if self.interp_duration_secs.is_finite() && self.interp_duration_secs > 0.0 {
                    self.interp_duration_secs
                } else {
                    DEFAULT_INTERP_SECS
                };
        }
    }

    /// Advance interpolation by one render frame (`dt_secs`) and return the smoothed transform.
    pub fn advance(&mut self, dt_secs: f32) -> InterpolatedTransform {
        let snapped = self.snapped_this_frame;
        self.snapped_this_frame = false;

        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return InterpolatedTransform {
                pos: self.current_pos,
                yaw: self.current_yaw,
                pitch: self.current_pitch,
                head_yaw: self.current_head_yaw,
                horiz_speed_bps: 0.0,
                snapped,
            };
        }

        let prev_pos = self.current_pos;
        if self.remaining_interp_secs > 0.0 {
            let alpha = (dt_secs / self.remaining_interp_secs).clamp(0.0, 1.0);
            let alpha64 = alpha as f64;
            for i in 0..3 {
                self.current_pos[i] += (self.target_pos[i] - self.current_pos[i]) * alpha64;
            }
            self.current_yaw = lerp_angle_deg(self.current_yaw, self.target_yaw, alpha);
            self.current_pitch += (self.target_pitch - self.current_pitch) * alpha;
            self.current_head_yaw =
                lerp_angle_deg(self.current_head_yaw, self.target_head_yaw, alpha);
            self.remaining_interp_secs = (self.remaining_interp_secs - dt_secs).max(0.0);
        }

        let hdx = self.current_pos[0] - prev_pos[0];
        let hdz = self.current_pos[2] - prev_pos[2];
        let horiz_dist = (hdx * hdx + hdz * hdz).sqrt();
        let horiz_speed_bps = if snapped {
            0.0
        } else {
            ((horiz_dist / dt_secs as f64) as f32).clamp(0.0, 40.0)
        };

        InterpolatedTransform {
            pos: self.current_pos,
            yaw: self.current_yaw,
            pitch: self.current_pitch,
            head_yaw: self.current_head_yaw,
            horiz_speed_bps,
            snapped,
        }
    }
}

/// Posture flags synced from entity metadata (`SetEntityData`) for skeletal blending.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EntityPoseFlags {
    pub crouching: bool,
    pub sprinting: bool,
    pub swimming: bool,
    pub elytra_flying: bool,
    pub on_ground: bool,
}

/// Frame-ready skeletal animation pose consumed by `rc-app` entity rendering.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct EntityAnimPose {
    /// Cumulative walk cycle phase in radians.
    pub limb_swing: f32,
    /// Smoothed walk cycle amplitude (`0.0..=1.0`).
    pub limb_swing_amount: f32,
    /// Computed limb pitch angles (radians) for direct humanoid rig consumption.
    pub left_leg_pitch: f32,
    pub right_leg_pitch: f32,
    pub left_arm_pitch: f32,
    pub right_arm_pitch: f32,
    /// Attack/interact arm swing progress (`0.0..=1.0`, `0.0` when idle).
    pub swing_progress: f32,
    /// Red damage flash intensity (`0.0..=1.0`, decays to `0.0` after `0.5 s`).
    pub hurt_flash: f32,
    /// Smooth posture blend weights (`0.0..=1.0`).
    pub crouch_blend: f32,
    pub sprint_blend: f32,
    pub swim_blend: f32,
    pub elytra_blend: f32,
}

/// Per-entity skeletal animation state machine driven at render framerate (60/144+ Hz).
#[derive(Clone, Debug, Default)]
pub struct EntityAnimState {
    limb_swing: f32,
    limb_swing_amount: f32,
    swing_elapsed: f32,
    swing_active: bool,
    hurt_remaining: f32,
    crouch_blend: f32,
    sprint_blend: f32,
    swim_blend: f32,
    elytra_blend: f32,
}

impl EntityAnimState {
    /// Trigger a Vanilla 6-tick (`0.30 s`) main-hand attack/interact swing animation.
    pub fn trigger_swing(&mut self) {
        self.swing_active = true;
        self.swing_elapsed = 0.0;
    }

    /// Trigger a Vanilla 10-tick (`0.50 s`) red damage flash.
    pub fn trigger_hurt(&mut self) {
        self.hurt_remaining = HURT_FLASH_SECS;
    }

    /// Advance animation state by `dt_secs` with horizontal speed (blocks/sec) and posture flags.
    pub fn step(
        &mut self,
        dt_secs: f32,
        horiz_speed_bps: f32,
        flags: EntityPoseFlags,
    ) -> EntityAnimPose {
        let dt = if dt_secs.is_finite() && dt_secs > 0.0 {
            dt_secs.min(0.25)
        } else {
            0.0
        };
        let speed = if horiz_speed_bps.is_finite() && horiz_speed_bps > 0.0 {
            horiz_speed_bps.min(20.0)
        } else {
            0.0
        };

        // Exponential smoothing (framerate-independent) for limb amplitude and posture blends
        let blend_alpha = if dt > 0.0 {
            1.0 - (-12.0 * dt).exp()
        } else {
            0.0
        };
        let target_amp = (speed / VANILLA_WALK_SPEED_BPS).clamp(0.0, 1.0);
        self.limb_swing_amount += (target_amp - self.limb_swing_amount) * blend_alpha;
        if self.limb_swing_amount < 1e-4 && target_amp == 0.0 {
            self.limb_swing_amount = 0.0;
        }
        const LIMB_SWING_WRAP: f32 = (TAU / 0.6662) * 1024.0;
        self.limb_swing = (self.limb_swing + dt * speed * 1.4).rem_euclid(LIMB_SWING_WRAP);

        // Arm swing arc
        let swing_progress = if self.swing_active {
            self.swing_elapsed += dt;
            if self.swing_elapsed >= SWING_DURATION_SECS {
                self.swing_active = false;
                self.swing_elapsed = 0.0;
                0.0
            } else {
                (self.swing_elapsed / SWING_DURATION_SECS).clamp(0.0, 1.0)
            }
        } else {
            0.0
        };

        // Hurt red-flash decay
        if self.hurt_remaining > 0.0 {
            self.hurt_remaining = (self.hurt_remaining - dt).max(0.0);
        }
        let hurt_flash = (self.hurt_remaining / HURT_FLASH_SECS).clamp(0.0, 1.0);

        // Smooth posture blend weights
        let step_blend = |cur: &mut f32, active: bool| {
            let target = if active { 1.0 } else { 0.0 };
            *cur = (*cur + (target - *cur) * blend_alpha).clamp(0.0, 1.0);
            if !active && *cur < 1e-4 {
                *cur = 0.0;
            }
        };
        step_blend(&mut self.crouch_blend, flags.crouching);
        step_blend(&mut self.sprint_blend, flags.sprinting);
        step_blend(&mut self.swim_blend, flags.swimming);
        step_blend(&mut self.elytra_blend, flags.elytra_flying);

        // Compute Vanilla-style humanoid limb pitch angles
        let walk_sin = (self.limb_swing * 0.6662).sin();
        let leg_amp = 1.4 * self.limb_swing_amount;
        let arm_amp = 1.0 * self.limb_swing_amount;
        let left_leg_pitch = walk_sin * leg_amp;
        let right_leg_pitch = -walk_sin * leg_amp;
        let left_arm_pitch = -walk_sin * arm_amp;
        let swing_arc = if swing_progress > 0.0 {
            -(swing_progress.sqrt() * PI).sin() * 1.6
        } else {
            0.0
        };
        let right_arm_pitch = walk_sin * arm_amp + swing_arc;

        EntityAnimPose {
            limb_swing: self.limb_swing,
            limb_swing_amount: self.limb_swing_amount,
            left_leg_pitch,
            right_leg_pitch,
            left_arm_pitch,
            right_arm_pitch,
            swing_progress,
            hurt_flash,
            crouch_blend: self.crouch_blend,
            sprint_blend: self.sprint_blend,
            swim_blend: self.swim_blend,
            elytra_blend: self.elytra_blend,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_20hz_to_144hz_interpolation_converges_without_stutter() {
        let mut track = RemoteEntityTrack::new([0.0, 64.0, 0.0], 0.0, 0.0, 0.0);
        track.push_server_update([1.5, 64.0, 0.0], 45.0, 10.0, Some(60.0));

        let dt = 1.0 / 144.0;
        let mut prev_x = 0.0;
        let mut last = InterpolatedTransform::default();
        for _ in 0..24 {
            last = track.advance(dt);
            assert!(last.pos[0] >= prev_x, "x must progress monotonically");
            assert!(!last.snapped);
            prev_x = last.pos[0];
        }
        // After ~0.166s (> 0.15s 3-tick window), entity should reach target cleanly
        assert!((last.pos[0] - 1.5).abs() < 1e-4);
        assert!((last.yaw - 45.0).abs() < 1e-3);
        assert!((last.pitch - 10.0).abs() < 1e-3);
        assert!((last.head_yaw - 60.0).abs() < 1e-3);
    }

    #[test]
    fn yaw_shortest_path_crosses_180_boundary_without_360_flip() {
        assert!((shortest_angle_delta(170.0, -170.0) - 20.0).abs() < 1e-4);
        assert!((shortest_angle_delta(-170.0, 170.0) + 20.0).abs() < 1e-4);

        let mut track = RemoteEntityTrack::new([0.0, 64.0, 0.0], 170.0, 0.0, 170.0);
        track.push_server_update([0.0, 64.0, 0.0], -170.0, 0.0, Some(-170.0));

        let mid = track.advance(DEFAULT_INTERP_SECS * 0.5);
        // Halfway between +170 and -170 must be ~180 (not 0!)
        assert!(
            mid.yaw.abs() > 175.0,
            "expected yaw near ±180°, got {}",
            mid.yaw
        );
        assert!(mid.head_yaw.abs() > 175.0);
    }

    #[test]
    fn large_displacement_snaps_immediately_and_ignores_nan() {
        let mut track = RemoteEntityTrack::new([0.0, 64.0, 0.0], 0.0, 0.0, 0.0);
        track.push_server_update([50.0, 70.0, -30.0], 90.0, -15.0, None);
        let t = track.advance(1.0 / 60.0);
        assert!(t.snapped);
        assert_eq!(t.pos, [50.0, 70.0, -30.0]);
        assert_eq!(t.horiz_speed_bps, 0.0);

        // NaN/Inf server updates must be rejected without poisoning state
        track.push_server_update(
            [f64::NAN, 70.0, f64::INFINITY],
            f32::NAN,
            f32::NEG_INFINITY,
            None,
        );
        let t2 = track.advance(f32::NAN);
        assert_eq!(t2.pos, [50.0, 70.0, -30.0]);
        assert!(t2.yaw.is_finite() && t2.pitch.is_finite());
    }

    #[test]
    fn anim_state_limb_swing_arm_swing_hurt_flash_and_pose_blends() {
        let mut anim = EntityAnimState::default();
        anim.trigger_swing();
        anim.trigger_hurt();

        let flags = EntityPoseFlags {
            crouching: true,
            sprinting: false,
            swimming: true,
            elytra_flying: false,
            on_ground: true,
        };
        let mut mid_pose = EntityAnimPose::default();
        for i in 0..10 {
            let p = anim.step(0.02, VANILLA_WALK_SPEED_BPS, flags);
            if i == 4 {
                mid_pose = p;
            }
        }
        assert!(mid_pose.limb_swing > 0.0);
        assert!(mid_pose.limb_swing_amount > 0.4 && mid_pose.limb_swing_amount <= 1.0);
        assert!(mid_pose.swing_progress > 0.0 && mid_pose.swing_progress < 1.0);
        assert!(mid_pose.hurt_flash > 0.5 && mid_pose.hurt_flash < 1.0);
        assert!(mid_pose.crouch_blend > 0.5 && mid_pose.swim_blend > 0.5);

        // After 1 second standing still, swing & hurt finish and limb amplitude decays
        let mut idle_pose = EntityAnimPose::default();
        for _ in 0..50 {
            idle_pose = anim.step(0.02, 0.0, EntityPoseFlags::default());
        }
        assert_eq!(idle_pose.swing_progress, 0.0);
        assert_eq!(idle_pose.hurt_flash, 0.0);
        assert!(idle_pose.limb_swing_amount < 0.01);
        assert!(idle_pose.crouch_blend < 0.01);
        assert!(idle_pose.swim_blend < 0.01);

        // NaN/Inf dt and speed must never poison pose
        let safe = anim.step(f32::NAN, f32::INFINITY, flags);
        assert!(safe.limb_swing.is_finite() && safe.limb_swing_amount.is_finite());
    }
}
