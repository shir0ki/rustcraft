//! Client-side movement prediction reconciliation & Vanilla Java `ServerGamePacketListenerImpl`
//! anti-rubberband alignment for Minecraft Java `26.4.1` (Protocol 779).
//!
//! Design invariant:
//! - When the server sends `SynchronizePlayerPosition`, the authoritative physics state snaps
//!   immediately so the next outgoing C2S `MovePlayer*` packet matches the server and never
//!   triggers `moved wrongly!`.
//! - Meanwhile, a decaying `visual_offset` absorbs small discrepancies over a few frames so
//!   corrections feel smooth to the player.

use crate::Vec3;

/// Official Vanilla Java `ServerGamePacketListenerImpl` squared error threshold (`0.25^2 = 0.0625`).
pub const MOVED_WRONGLY_THRESHOLD_SQ: f64 = 0.0625;

/// Snap visually (no lerp) if discrepancy exceeds this distance (blocks, e.g. real teleport/respawn).
pub const HARD_SNAP_DISTANCE: f64 = 6.0;

/// Exact Vanilla per-tick movement constants aligned with `LivingEntity` & `ServerGamePacketListenerImpl`.
pub const VANILLA_GRAVITY: f64 = 0.08;
pub const VANILLA_VERTICAL_DRAG: f64 = 0.98;
pub const VANILLA_WATER_GRAVITY: f64 = 0.02;
pub const VANILLA_WATER_BUOYANCY_UP: f64 = 0.04;
pub const VANILLA_SNEAK_MULT: f64 = 0.30;
pub const VANILLA_WALK_SPEED_PER_TICK: f64 = 0.21585; // ~4.317 m/s
pub const VANILLA_SPRINT_SPEED_PER_TICK: f64 = 0.2806; // ~5.612 m/s
pub const VANILLA_SPRINT_JUMP_MAX_PER_TICK: f64 = 0.61;
pub const VANILLA_ELYTRA_MAX_PER_TICK: f64 = 2.0; // server allows ~300 m/s^2 variance under elytra boost

/// Bitmask flags from Java `ClientboundPlayerPositionPacket` (`SynchronizePlayerPosition`).
pub const REL_X: i32 = 0x01;
pub const REL_Y: i32 = 0x02;
pub const REL_Z: i32 = 0x04;
pub const REL_Y_ROT: i32 = 0x08;
pub const REL_X_ROT: i32 = 0x10;
pub const REL_DELTA_X: i32 = 0x20;
pub const REL_DELTA_Y: i32 = 0x40;
pub const REL_DELTA_Z: i32 = 0x80;
pub const REL_ROTATE_DELTA: i32 = 0x100;

/// Movement posture used for per-tick anti-cheat velocity bounds checks.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MovementPosture {
    Walk,
    Sprint,
    Sneak,
    Swim,
    Elytra,
}

/// Authoritative server correction decoded from `SynchronizePlayerPosition`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ServerCorrection {
    pub teleport_id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub relatives: i32,
}

impl ServerCorrection {
    /// Resolve absolute `(pos, vel, yaw, pitch)` from the current client state and `relatives` bitmask.
    pub fn resolve(
        &self,
        cur_pos: Vec3,
        cur_vel: Vec3,
        cur_yaw: f32,
        cur_pitch: f32,
    ) -> (Vec3, Vec3, f32, f32) {
        let pos = Vec3::new(
            if (self.relatives & REL_X) != 0 { cur_pos.x + self.x } else { self.x },
            if (self.relatives & REL_Y) != 0 { cur_pos.y + self.y } else { self.y },
            if (self.relatives & REL_Z) != 0 { cur_pos.z + self.z } else { self.z },
        );
        let yaw = if (self.relatives & REL_Y_ROT) != 0 {
            cur_yaw + self.yaw
        } else {
            self.yaw
        };
        let pitch = if (self.relatives & REL_X_ROT) != 0 {
            (cur_pitch + self.pitch).clamp(-90.0, 90.0)
        } else {
            self.pitch.clamp(-90.0, 90.0)
        };
        let (mut vx, vy, mut vz) = (
            if (self.relatives & REL_DELTA_X) != 0 { cur_vel.x + self.vx } else { self.vx },
            if (self.relatives & REL_DELTA_Y) != 0 { cur_vel.y + self.vy } else { self.vy },
            if (self.relatives & REL_DELTA_Z) != 0 { cur_vel.z + self.vz } else { self.vz },
        );
        if (self.relatives & REL_ROTATE_DELTA) != 0 {
            let delta_yaw_rad = f64::from(yaw - cur_yaw).to_radians();
            let (s, c) = delta_yaw_rad.sin_cos();
            let rvx = vx * c - vz * s;
            let rvz = vx * s + vz * c;
            vx = rvx;
            vz = rvz;
        }
        (pos, Vec3::new(vx, vy, vz), yaw, pitch)
    }
}

/// Outcome of applying a `ServerCorrection` to local prediction state.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CorrectionOutcome {
    pub teleport_id: i32,
    pub resolved_pos: Vec3,
    pub resolved_vel: Vec3,
    pub resolved_yaw: f32,
    pub resolved_pitch: f32,
    pub error_dist_sq: f64,
    pub triggered_rubberband: bool,
    pub hard_snapped: bool,
}

/// Stateful reconciliation & teleport-confirmation tracker for multiplayer sessions.
#[derive(Clone, Debug)]
pub struct ReconciliationState {
    /// Last received `teleport_id` waiting for `ConfirmTeleportation` C2S ack.
    pub pending_teleport_id: Option<i32>,
    /// Visual offset added to rendered feet position and decayed smoothly each tick/frame.
    pub visual_offset: Vec3,
    /// Cumulative number of server corrections exceeding `MOVED_WRONGLY_THRESHOLD_SQ`.
    pub rubberband_count: u64,
    /// Last confirmed server position.
    pub last_server_pos: Vec3,
    /// Monotonic counter of `decay_visual_offset` steps since the last server correction.
    pub ticks_since_correction: u64,
}

impl Default for ReconciliationState {
    fn default() -> Self {
        Self::new()
    }
}

impl ReconciliationState {
    pub fn new() -> Self {
        Self {
            pending_teleport_id: None,
            visual_offset: Vec3::default(),
            rubberband_count: 0,
            last_server_pos: Vec3::default(),
            ticks_since_correction: 0,
        }
    }

    /// Apply an authoritative `SynchronizePlayerPosition` packet.
    ///
    /// Immediately snaps `resolved_pos` for physics/outgoing packets while keeping a smooth
    /// `visual_offset` when the error is below `HARD_SNAP_DISTANCE`.
    pub fn apply_server_correction(
        &mut self,
        corr: &ServerCorrection,
        cur_pos: Vec3,
        cur_vel: Vec3,
        cur_yaw: f32,
        cur_pitch: f32,
    ) -> CorrectionOutcome {
        let (resolved_pos, resolved_vel, resolved_yaw, resolved_pitch) =
            corr.resolve(cur_pos, cur_vel, cur_yaw, cur_pitch);
        let dx = cur_pos.x - resolved_pos.x;
        let dy = cur_pos.y - resolved_pos.y;
        let dz = cur_pos.z - resolved_pos.z;
        let finite_err = dx.is_finite() && dy.is_finite() && dz.is_finite();
        let error_dist_sq = if finite_err { dx * dx + dy * dy + dz * dz } else { f64::INFINITY };
        let triggered_rubberband = error_dist_sq > MOVED_WRONGLY_THRESHOLD_SQ;
        let hard_snapped = !finite_err || error_dist_sq >= HARD_SNAP_DISTANCE * HARD_SNAP_DISTANCE;

        if hard_snapped {
            self.visual_offset = Vec3::default();
        } else {
            self.visual_offset = Vec3::new(dx, dy, dz);
        }

        if triggered_rubberband {
            self.rubberband_count = self.rubberband_count.saturating_add(1);
        }
        self.pending_teleport_id = Some(corr.teleport_id);
        self.last_server_pos = resolved_pos;
        self.ticks_since_correction = 0;

        CorrectionOutcome {
            teleport_id: corr.teleport_id,
            resolved_pos,
            resolved_vel,
            resolved_yaw,
            resolved_pitch,
            error_dist_sq,
            triggered_rubberband,
            hard_snapped,
        }
    }

    /// Take the pending `teleport_id` to emit `ConfirmTeleportation` (C2S `0x00`).
    /// While `pending_teleport_id` is `Some`, callers should suppress normal `MovePlayer*` packets.
    pub fn take_pending_teleport_confirm(&mut self) -> Option<i32> {
        self.pending_teleport_id.take()
    }

    /// Decay the visual error offset smoothly each render/sim frame (`dt_secs` in seconds).
    pub fn decay_visual_offset(&mut self, dt_secs: f64) {
        self.ticks_since_correction = self.ticks_since_correction.saturating_add(1);
        if !dt_secs.is_finite() {
            return;
        }
        let factor = (-18.0 * dt_secs.clamp(0.0, 0.25)).exp();
        self.visual_offset.x *= factor;
        self.visual_offset.y *= factor;
        self.visual_offset.z *= factor;
        let sq = self.visual_offset.x * self.visual_offset.x
            + self.visual_offset.y * self.visual_offset.y
            + self.visual_offset.z * self.visual_offset.z;
        if !sq.is_finite() || sq < 1e-6 {
            self.visual_offset = Vec3::default();
        }
    }

    /// Apply visual offset on top of physics position for jitter-free rendering.
    pub fn smoothed_render_pos(&self, physics_pos: Vec3) -> Vec3 {
        Vec3::new(
            physics_pos.x + self.visual_offset.x,
            physics_pos.y + self.visual_offset.y,
            physics_pos.z + self.visual_offset.z,
        )
    }
}

/// Clamp a proposed per-tick position delta so outgoing movement stays within Vanilla Java
/// `ServerGamePacketListenerImpl` anti-cheat limits and avoids `moved wrongly!` kicks.
pub fn clamp_step_for_server(
    delta: Vec3,
    posture: MovementPosture,
    on_ground: bool,
) -> Vec3 {
    let max_horiz = match posture {
        MovementPosture::Sneak => VANILLA_WALK_SPEED_PER_TICK * VANILLA_SNEAK_MULT * 1.35,
        MovementPosture::Walk => VANILLA_WALK_SPEED_PER_TICK * 1.35,
        MovementPosture::Swim => VANILLA_WALK_SPEED_PER_TICK * 1.25,
        MovementPosture::Sprint if on_ground => VANILLA_SPRINT_SPEED_PER_TICK * 1.35,
        MovementPosture::Sprint => VANILLA_SPRINT_JUMP_MAX_PER_TICK,
        MovementPosture::Elytra => VANILLA_ELYTRA_MAX_PER_TICK,
    };
    let mut dx = if delta.x.is_finite() { delta.x } else { 0.0 };
    let mut dz = if delta.z.is_finite() { delta.z } else { 0.0 };
    let horiz_sq = dx * dx + dz * dz;
    if horiz_sq > max_horiz * max_horiz && horiz_sq > 1e-12 {
        let scale = max_horiz / horiz_sq.sqrt();
        dx *= scale;
        dz *= scale;
    }
    let max_up = match posture {
        MovementPosture::Elytra => VANILLA_ELYTRA_MAX_PER_TICK,
        MovementPosture::Swim => 0.30,
        _ => 0.62, // covers jump impulse (0.42) + 0.6 slab step-up edge
    };
    let max_down = match posture {
        MovementPosture::Elytra => VANILLA_ELYTRA_MAX_PER_TICK,
        _ => 3.92, // Vanilla terminal fall velocity (~78.4 m/s / 20)
    };
    let dy = if delta.y.is_finite() { delta.y.clamp(-max_down, max_up) } else { 0.0 };
    Vec3::new(dx, dy, dz)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_flags_apply_position_velocity_and_rotation_delta() {
        let corr = ServerCorrection {
            teleport_id: 42,
            x: 1.5,
            y: -0.5,
            z: 20.0, // absolute Z
            vx: 0.1,
            vy: 0.2,
            vz: 0.0,
            yaw: 90.0,
            pitch: -10.0,
            relatives: REL_X | REL_Y | REL_Y_ROT | REL_X_ROT | REL_DELTA_X | REL_DELTA_Y | REL_ROTATE_DELTA,
        };
        let (pos, vel, yaw, pitch) = corr.resolve(
            Vec3::new(10.0, 64.0, 5.0),
            Vec3::new(0.2, 0.0, 0.0),
            0.0,
            20.0,
        );
        assert!((pos.x - 11.5).abs() < 1e-9);
        assert!((pos.y - 63.5).abs() < 1e-9);
        assert!((pos.z - 20.0).abs() < 1e-9);
        assert!((yaw - 90.0).abs() < 1e-5);
        assert!((pitch - 10.0).abs() < 1e-5);
        // Delta yaw +90 rotates (0.3, 0.0) -> (0.0, 0.3)
        assert!(vel.x.abs() < 1e-6);
        assert!((vel.y - 0.2).abs() < 1e-9);
        assert!((vel.z - 0.3).abs() < 1e-6);
    }

    #[test]
    fn teleport_confirm_state_and_visual_decay_work() {
        let mut state = ReconciliationState::new();
        let corr = ServerCorrection {
            teleport_id: 7,
            x: 10.5,
            y: 64.0,
            z: 10.0,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            relatives: 0,
        };
        let out = state.apply_server_correction(
            &corr,
            Vec3::new(11.0, 64.0, 10.0),
            Vec3::default(),
            0.0,
            0.0,
        );
        assert!(out.triggered_rubberband);
        assert!(!out.hard_snapped);
        assert_eq!(state.rubberband_count, 1);
        assert_eq!(state.take_pending_teleport_confirm(), Some(7));
        assert_eq!(state.take_pending_teleport_confirm(), None);

        let before = state.visual_offset.x.abs();
        state.decay_visual_offset(0.05);
        assert!(state.visual_offset.x.abs() < before);
        assert!(state.smoothed_render_pos(out.resolved_pos).x > out.resolved_pos.x);

        // Far teleport must hard-snap with zero residual visual offset
        let far = ServerCorrection { x: 200.0, teleport_id: 8, ..corr };
        let far_out = state.apply_server_correction(
            &far,
            Vec3::new(10.5, 64.0, 10.0),
            Vec3::default(),
            0.0,
            0.0,
        );
        assert!(far_out.hard_snapped);
        assert_eq!(state.visual_offset.x, 0.0);
        assert_eq!(state.visual_offset.y, 0.0);
        assert_eq!(state.visual_offset.z, 0.0);
    }

    #[test]
    fn clamp_step_enforces_vanilla_posture_bounds() {
        let fast = Vec3::new(5.0, 2.0, 0.0);
        let sneak = clamp_step_for_server(fast, MovementPosture::Sneak, true);
        let walk = clamp_step_for_server(fast, MovementPosture::Walk, true);
        let sprint = clamp_step_for_server(fast, MovementPosture::Sprint, true);
        let elytra = clamp_step_for_server(fast, MovementPosture::Elytra, false);
        assert!(sneak.x < walk.x && walk.x < sprint.x && sprint.x < elytra.x);
        assert!((sneak.y - 0.62).abs() < 1e-6);
        assert!((elytra.y - 2.0).abs() < 1e-6);
        // Non-finite inputs must sanitize to 0 instead of poisoning state
        let sanitized = clamp_step_for_server(Vec3::new(f64::NAN, f64::INFINITY, f64::NEG_INFINITY), MovementPosture::Walk, true);
        assert_eq!(sanitized, Vec3::default());
    }
}
