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

/// N12 (v181): Mojang 1.21.2+ / 26.4.1 `ServerboundMovePlayerPacket` flags byte:
/// - bit 0 (`0x01`): `on_ground`
/// - bit 1 (`0x02`): `horizontal_collision`
pub const MOVE_FLAG_ON_GROUND: u8 = 0x01;
pub const MOVE_FLAG_HORIZONTAL_COLLISION: u8 = 0x02;

#[inline]
pub const fn encode_move_flags(on_ground: bool, horizontal_collision: bool) -> u8 {
    (if on_ground { MOVE_FLAG_ON_GROUND } else { 0 })
        | (if horizontal_collision {
            MOVE_FLAG_HORIZONTAL_COLLISION
        } else {
            0
        })
}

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

/// Typed wrapper over Vanilla `SynchronizePlayerPosition` relative bitmask (`0x01..=0x100`).
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PositionRelatives(pub i32);

impl PositionRelatives {
    #[inline]
    pub const fn from_bits(bits: i32) -> Self {
        Self(bits)
    }

    #[inline]
    pub const fn contains(self, flag: i32) -> bool {
        (self.0 & flag) != 0
    }

    #[inline]
    pub const fn has_position_relative(self) -> bool {
        (self.0 & (REL_X | REL_Y | REL_Z)) != 0
    }

    #[inline]
    pub const fn has_rotation_relative(self) -> bool {
        (self.0 & (REL_Y_ROT | REL_X_ROT)) != 0
    }

    #[inline]
    pub const fn has_velocity_relative(self) -> bool {
        (self.0 & (REL_DELTA_X | REL_DELTA_Y | REL_DELTA_Z)) != 0
    }

    #[inline]
    pub const fn rotate_delta(self) -> bool {
        self.contains(REL_ROTATE_DELTA)
    }
}

/// Outgoing `AcceptTeleportation` (`ConfirmTeleportation`) payload paired with resolved coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TeleportAck {
    pub teleport_id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
    pub pitch: f32,
}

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
    /// Return typed `SynchronizePlayerPosition` relative flags.
    #[inline]
    pub const fn flags(&self) -> PositionRelatives {
        PositionRelatives::from_bits(self.relatives)
    }

    /// Resolve absolute `(pos, vel, yaw, pitch)` from the current client state and `relatives` bitmask.
    /// Matches Mojang `PositionMoveRotation::calculateAbsolute`:
    /// 1) Resolve position (`REL_X | REL_Y | REL_Z`) and rotation (`REL_Y_ROT | REL_X_ROT`).
    /// 2) When `REL_ROTATE_DELTA` is set, rotate the existing client velocity by `(yaw - cur_yaw)` first.
    /// 3) Apply velocity (`REL_DELTA_X | REL_DELTA_Y | REL_DELTA_Z`) relative to the (possibly rotated) base velocity.
    pub fn resolve(
        &self,
        cur_pos: Vec3,
        cur_vel: Vec3,
        cur_yaw: f32,
        cur_pitch: f32,
    ) -> (Vec3, Vec3, f32, f32) {
        let flags = self.flags();
        let sanitize_f64 = |v: f64, fallback: f64| if v.is_finite() { v } else { fallback };
        let sanitize_f32 = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };

        let sx = sanitize_f64(self.x, cur_pos.x);
        let sy = sanitize_f64(self.y, cur_pos.y);
        let sz = sanitize_f64(self.z, cur_pos.z);
        let pos = Vec3::new(
            if flags.contains(REL_X) {
                cur_pos.x + sx
            } else {
                sx
            },
            if flags.contains(REL_Y) {
                cur_pos.y + sy
            } else {
                sy
            },
            if flags.contains(REL_Z) {
                cur_pos.z + sz
            } else {
                sz
            },
        );

        let syaw = sanitize_f32(self.yaw, cur_yaw);
        let spitch = sanitize_f32(self.pitch, cur_pitch);
        let yaw = if flags.contains(REL_Y_ROT) {
            cur_yaw + syaw
        } else {
            syaw
        };
        let pitch = if flags.contains(REL_X_ROT) {
            (cur_pitch + spitch).clamp(-90.0, 90.0)
        } else {
            spitch.clamp(-90.0, 90.0)
        };

        let mut base_vx = sanitize_f64(cur_vel.x, 0.0);
        let base_vy = sanitize_f64(cur_vel.y, 0.0);
        let mut base_vz = sanitize_f64(cur_vel.z, 0.0);
        if flags.rotate_delta() {
            let delta_yaw_rad = f64::from(yaw - cur_yaw).to_radians();
            let (s, c) = delta_yaw_rad.sin_cos();
            let rvx = base_vx * c - base_vz * s;
            let rvz = base_vx * s + base_vz * c;
            base_vx = rvx;
            base_vz = rvz;
        }

        let svx = sanitize_f64(self.vx, 0.0);
        let svy = sanitize_f64(self.vy, 0.0);
        let svz = sanitize_f64(self.vz, 0.0);
        let vx = if flags.contains(REL_DELTA_X) {
            base_vx + svx
        } else {
            svx
        };
        let vy = if flags.contains(REL_DELTA_Y) {
            base_vy + svy
        } else {
            svy
        };
        let vz = if flags.contains(REL_DELTA_Z) {
            base_vz + svz
        } else {
            svz
        };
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
    pub accept_teleport: TeleportAck,
}

/// Compute latency-adaptive exponential decay rate (`1/s`) for smooth visual reconciliation.
/// Low RTT (`<= 60 ms`) converges briskly (`18.0/s`); high RTT (`100..500 ms`) softens down to `6.0/s`
/// so jittery corrections blend smoothly instead of snapping back and forth.
#[inline]
pub fn smooth_decay_rate_for_rtt(rtt_ms: f64) -> f64 {
    if !rtt_ms.is_finite() || rtt_ms <= 60.0 {
        18.0
    } else {
        let t = ((rtt_ms - 60.0) / 340.0).clamp(0.0, 1.0);
        18.0 - 12.0 * t
    }
}

/// Stateful reconciliation & teleport-confirmation tracker for multiplayer sessions.
#[derive(Clone, Debug)]
pub struct ReconciliationState {
    /// Last received `teleport_id` waiting for `AcceptTeleportation` (`ConfirmTeleportation`) C2S ack.
    pub pending_teleport_id: Option<i32>,
    /// Full pending `AcceptTeleportation` payload ready to be transmitted.
    pub pending_teleport_ack: Option<TeleportAck>,
    /// Most recently acknowledged `teleport_id`.
    pub last_acked_teleport_id: Option<i32>,
    /// Visual offset added to rendered feet position and decayed smoothly each tick/frame.
    pub visual_offset: Vec3,
    /// Cumulative number of server corrections exceeding `MOVED_WRONGLY_THRESHOLD_SQ`.
    pub rubberband_count: u64,
    /// Last confirmed server position.
    pub last_server_pos: Vec3,
    /// Monotonic counter of `decay_visual_offset` steps since the last server correction.
    pub ticks_since_correction: u64,
    /// Smoothed network RTT estimate (ms) used to adapt reconciliation damping under high latency.
    pub estimated_rtt_ms: f64,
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
            pending_teleport_ack: None,
            last_acked_teleport_id: None,
            visual_offset: Vec3::default(),
            rubberband_count: 0,
            last_server_pos: Vec3::default(),
            ticks_since_correction: 0,
            estimated_rtt_ms: 40.0,
        }
    }

    /// Update smoothed RTT estimate (ms) via EMA so high-latency sessions automatically soften reconciliation.
    pub fn update_rtt_ms(&mut self, sample_ms: f64) {
        if !sample_ms.is_finite() || sample_ms < 0.0 {
            return;
        }
        let clamped = sample_ms.clamp(0.0, 5000.0);
        self.estimated_rtt_ms = self.estimated_rtt_ms * 0.75 + clamped * 0.25;
    }

    /// Returns true if an `AcceptTeleportation` reply is still pending.
    #[inline]
    pub fn has_unacked_teleport(&self) -> bool {
        self.pending_teleport_id.is_some()
    }

    /// Apply an authoritative `SynchronizePlayerPosition` packet.
    ///
    /// Immediately snaps `resolved_pos` for physics/outgoing packets while preserving a smooth
    /// `visual_offset` (accumulated across rapid high-latency corrections) when below `HARD_SNAP_DISTANCE`.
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
        // Preserve visual continuity when consecutive corrections arrive during high-latency play.
        let prev_visual_pos = self.smoothed_render_pos(cur_pos);
        let dx = prev_visual_pos.x - resolved_pos.x;
        let dy = prev_visual_pos.y - resolved_pos.y;
        let dz = prev_visual_pos.z - resolved_pos.z;
        let phys_dx = cur_pos.x - resolved_pos.x;
        let phys_dy = cur_pos.y - resolved_pos.y;
        let phys_dz = cur_pos.z - resolved_pos.z;
        let finite_err = dx.is_finite() && dy.is_finite() && dz.is_finite();
        let error_dist_sq = if phys_dx.is_finite() && phys_dy.is_finite() && phys_dz.is_finite() {
            phys_dx * phys_dx + phys_dy * phys_dy + phys_dz * phys_dz
        } else {
            f64::INFINITY
        };
        let visual_dist_sq = if finite_err {
            dx * dx + dy * dy + dz * dz
        } else {
            f64::INFINITY
        };
        let triggered_rubberband = error_dist_sq > MOVED_WRONGLY_THRESHOLD_SQ;
        // High-latency allowance: smoothly absorb slightly wider drift before forcing a hard snap.
        let snap_limit = if self.estimated_rtt_ms >= 150.0 {
            HARD_SNAP_DISTANCE * 1.5
        } else {
            HARD_SNAP_DISTANCE
        };
        let hard_snapped = !finite_err || visual_dist_sq >= snap_limit * snap_limit;

        if hard_snapped {
            self.visual_offset = Vec3::default();
        } else {
            self.visual_offset = Vec3::new(dx, dy, dz);
        }

        if triggered_rubberband {
            self.rubberband_count = self.rubberband_count.saturating_add(1);
        }
        let accept_teleport = TeleportAck {
            teleport_id: corr.teleport_id,
            x: resolved_pos.x,
            y: resolved_pos.y,
            z: resolved_pos.z,
            yaw: resolved_yaw,
            pitch: resolved_pitch,
        };
        self.pending_teleport_id = Some(corr.teleport_id);
        self.pending_teleport_ack = Some(accept_teleport);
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
            accept_teleport,
        }
    }

    /// Take the pending `teleport_id` to emit `AcceptTeleportation` (`ConfirmTeleportation`, C2S `0x00`).
    /// While `pending_teleport_id` is `Some`, callers should suppress normal `MovePlayer*` packets.
    pub fn take_pending_teleport_confirm(&mut self) -> Option<i32> {
        let id = self.pending_teleport_id.take();
        if let Some(tid) = id {
            self.pending_teleport_ack = None;
            self.last_acked_teleport_id = Some(tid);
        }
        id
    }

    /// Take the full pending `AcceptTeleportation` payload (including resolved coordinates for 26.4.1+).
    pub fn take_pending_teleport_ack(&mut self) -> Option<TeleportAck> {
        let ack = self.pending_teleport_ack.take();
        if let Some(a) = ack {
            self.pending_teleport_id = None;
            self.last_acked_teleport_id = Some(a.teleport_id);
        }
        ack
    }

    /// Decay the visual error offset smoothly each render/sim frame (`dt_secs` in seconds),
    /// automatically adapting convergence rate to `estimated_rtt_ms`.
    pub fn decay_visual_offset(&mut self, dt_secs: f64) {
        self.decay_visual_offset_with_rtt(dt_secs, self.estimated_rtt_ms);
    }

    /// Decay the visual error offset using an explicit RTT estimate (`rtt_ms`).
    pub fn decay_visual_offset_with_rtt(&mut self, dt_secs: f64, rtt_ms: f64) {
        self.ticks_since_correction = self.ticks_since_correction.saturating_add(1);
        if !dt_secs.is_finite() {
            return;
        }
        let rate = smooth_decay_rate_for_rtt(rtt_ms);
        let factor = (-rate * dt_secs.clamp(0.0, 0.25)).exp();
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
pub fn clamp_step_for_server(delta: Vec3, posture: MovementPosture, on_ground: bool) -> Vec3 {
    clamp_step_for_server_with_impulse(delta, posture, on_ground, false)
}

/// Variant of [`clamp_step_for_server`] that preserves legitimate upward impulses
/// (slime/bed bounces, bubble columns, Jump Boost / Levitation, server `EntityVelocity` knockback).
pub fn clamp_step_for_server_with_impulse(
    delta: Vec3,
    posture: MovementPosture,
    on_ground: bool,
    allow_vertical_impulse: bool,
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
    let max_up = if allow_vertical_impulse {
        3.92
    } else {
        match posture {
            MovementPosture::Elytra => VANILLA_ELYTRA_MAX_PER_TICK,
            MovementPosture::Swim => 0.30,
            _ => 0.62, // covers jump impulse (0.42) + 0.6 slab step-up edge
        }
    };
    let max_down = match posture {
        MovementPosture::Elytra => VANILLA_ELYTRA_MAX_PER_TICK,
        _ => 3.92, // Vanilla terminal fall velocity (~78.4 m/s / 20)
    };
    let dy = if delta.y.is_finite() {
        delta.y.clamp(-max_down, max_up)
    } else {
        0.0
    };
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
            relatives: REL_X
                | REL_Y
                | REL_Y_ROT
                | REL_X_ROT
                | REL_DELTA_X
                | REL_DELTA_Y
                | REL_DELTA_Z
                | REL_ROTATE_DELTA,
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
        // Mojang order: rotate cur_vel (0.2, 0.0) by +90 deg -> (0.0, 0.2), then add REL_DELTA_X (+0.1)
        assert!((vel.x - 0.1).abs() < 1e-6);
        assert!((vel.y - 0.2).abs() < 1e-9);
        assert!((vel.z - 0.2).abs() < 1e-6);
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
        let far = ServerCorrection {
            x: 200.0,
            teleport_id: 8,
            ..corr
        };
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
        let sanitized = clamp_step_for_server(
            Vec3::new(f64::NAN, f64::INFINITY, f64::NEG_INFINITY),
            MovementPosture::Walk,
            true,
        );
        assert_eq!(sanitized, Vec3::default());
    }

    #[test]
    fn high_latency_reconciliation_softens_decay_and_tracks_accept_ack() {
        let mut low_rtt = ReconciliationState::new();
        let mut high_rtt = ReconciliationState::new();
        high_rtt.estimated_rtt_ms = 320.0;

        let corr = ServerCorrection {
            teleport_id: 99,
            x: 10.0,
            y: 64.0,
            z: 10.0,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            relatives: 0,
        };
        let _ = low_rtt.apply_server_correction(
            &corr,
            Vec3::new(11.0, 64.0, 10.0),
            Vec3::default(),
            0.0,
            0.0,
        );
        let _ = high_rtt.apply_server_correction(
            &corr,
            Vec3::new(11.0, 64.0, 10.0),
            Vec3::default(),
            0.0,
            0.0,
        );

        assert!(high_rtt.has_unacked_teleport());
        let ack = high_rtt.take_pending_teleport_ack().expect("pending ack");
        assert_eq!(ack.teleport_id, 99);
        assert_eq!(high_rtt.last_acked_teleport_id, Some(99));
        assert!(!high_rtt.has_unacked_teleport());

        low_rtt.decay_visual_offset(0.05);
        high_rtt.decay_visual_offset(0.05);
        assert!(
            high_rtt.visual_offset.x.abs() > low_rtt.visual_offset.x.abs(),
            "high RTT should decay more smoothly than low RTT"
        );
    }

    #[test]
    fn dimension_switch_and_respawn_hard_snap_and_reset_visual_offset() {
        let mut state = ReconciliationState::new();
        // Minor drift correction accumulates visual offset
        let drift = ServerCorrection {
            teleport_id: 10,
            x: 10.4,
            y: 64.0,
            z: 10.0,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            relatives: 0,
        };
        let out1 = state.apply_server_correction(
            &drift,
            Vec3::new(11.2, 64.0, 10.0),
            Vec3::default(),
            0.0,
            0.0,
        );
        assert!(out1.triggered_rubberband);
        assert!(!out1.hard_snapped);
        assert!(state.visual_offset.x.abs() > 0.5);

        // Respawn / dimension change teleports far away -> hard snap clears visual offset and updates ack
        let respawn = ServerCorrection {
            teleport_id: 11,
            x: 0.5,
            y: 120.0,
            z: 0.5,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 180.0,
            pitch: 0.0,
            relatives: 0,
        };
        let out2 = state.apply_server_correction(
            &respawn,
            out1.resolved_pos,
            Vec3::new(0.1, -0.5, 0.2),
            0.0,
            0.0,
        );
        assert!(out2.hard_snapped);
        assert_eq!(state.visual_offset, Vec3::default());
        assert_eq!(out2.resolved_vel, Vec3::default());
        let ack = state.take_pending_teleport_ack().expect("respawn ack");
        assert_eq!(ack.teleport_id, 11);
        assert_eq!(ack.x, 0.5);
        assert_eq!(ack.y, 120.0);
        assert_eq!(ack.yaw, 180.0);
    }
}
