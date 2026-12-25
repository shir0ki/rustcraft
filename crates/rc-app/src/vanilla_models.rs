//! Pure-Vanilla 3D Humanoid Skeleton (Steve 4px / Alex 3px), First-Person Arm & Held Item,
//! Non-Mob 3D Entities (Dropped Item, Minecart, Boat, Painting, Item Frame), Glowing & Spectator Mode.

#![allow(dead_code)]

use crate::renderer::HudVertex;
use crate::ui::font::push_rect;

/// Steve (4px classic arm) vs Alex (3px slim arm) humanoid proportions.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SkinArmModel {
    SteveClassic,
    AlexSlim,
}

impl SkinArmModel {
    pub fn arm_width_blocks(self) -> f32 {
        match self {
            Self::SteveClassic => 4.0 / 16.0,
            Self::AlexSlim => 3.0 / 16.0,
        }
    }
}

/// 6-part Vanilla Humanoid skeletal pose computed per-frame for smooth 60+ FPS player/mob animation.
#[derive(Copy, Clone, Debug)]
pub struct HumanoidPose {
    pub arm_model: SkinArmModel,
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub body_pitch: f32,
    pub left_arm_pitch: f32,
    pub right_arm_pitch: f32,
    pub left_leg_pitch: f32,
    pub right_leg_pitch: f32,
    pub elytra_wing_spread: f32,
    pub has_cape: bool,
    pub cape_pitch: f32,
    pub glowing: bool,
}

impl HumanoidPose {
    /// Compute authentic Vanilla limb swing, attack swing, sneak lean, and elytra wing spread.
    pub fn evaluate(
        walk_phase: f32,
        walk_speed: f32,
        swing_progress: f32,
        metadata_flags: u8,
        arm_model: SkinArmModel,
    ) -> Self {
        let sneaking = (metadata_flags & 0x02) != 0;
        let gliding = (metadata_flags & 0x80) != 0;
        let glowing = (metadata_flags & 0x40) != 0;

        let limb_amp = walk_speed.clamp(0.0, 1.0) * 0.72;
        let swing_sin = walk_phase.sin() * limb_amp;
        let attack_arc = (swing_progress * std::f32::consts::PI).sin() * 1.45;

        Self {
            arm_model,
            head_yaw: 0.0,
            head_pitch: 0.0,
            body_pitch: if gliding {
                1.35
            } else if sneaking {
                0.45
            } else {
                0.0
            },
            left_arm_pitch: -swing_sin,
            right_arm_pitch: swing_sin - attack_arc,
            left_leg_pitch: swing_sin,
            right_leg_pitch: -swing_sin,
            elytra_wing_spread: if gliding { 0.85 } else { 0.12 },
            has_cape: !gliding,
            cape_pitch: (0.12 + walk_speed * 0.55).clamp(0.1, 1.1),
            glowing,
        }
    }
}

/// Non-mob Vanilla 3D entities (floating rotating dropped items, vehicles, wall decorations).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum NonMobEntityKind {
    DroppedItem,
    Minecart,
    Boat,
    Painting,
    ItemFrame,
}

impl NonMobEntityKind {
    /// Compute `(y_bob_offset, yaw_spin_rad)` for a non-mob entity at `time_secs`.
    pub fn animate(self, time_secs: f32, entity_id: i32) -> (f32, f32) {
        let phase = (entity_id as f32) * 0.73;
        match self {
            Self::DroppedItem => (
                0.15 + (time_secs * 3.0 + phase).sin() * 0.08,
                (time_secs * 1.6 + phase) % std::f32::consts::TAU,
            ),
            Self::Boat => ((time_secs * 1.8 + phase).sin() * 0.03, 0.0),
            Self::Minecart | Self::Painting | Self::ItemFrame => (0.0, 0.0),
        }
    }
}

/// First-person right-hand / off-hand animation state (swing, slot equip dip, bow pull, eating bob).
#[derive(Clone, Debug)]
pub struct FirstPersonArmState {
    pub equip_progress: f32, // 0.0 (down) -> 1.0 (ready)
    pub swing_progress: f32, // 0.0..=1.0
    pub eating_timer: f32,
    pub bow_charge: f32,
    pub shield_blocking: bool,
    pub walk_bob: f32,
}

impl Default for FirstPersonArmState {
    fn default() -> Self {
        Self {
            equip_progress: 1.0,
            swing_progress: 0.0,
            eating_timer: 0.0,
            bow_charge: 0.0,
            shield_blocking: false,
            walk_bob: 0.0,
        }
    }
}

impl FirstPersonArmState {
    pub fn on_slot_changed(&mut self) {
        self.equip_progress = 0.0;
    }

    pub fn trigger_swing(&mut self) {
        self.swing_progress = 0.01;
    }

    pub fn step(&mut self, dt: f32, horizontal_speed: f32, on_ground: bool) {
        self.equip_progress = (self.equip_progress + dt * 4.5).min(1.0);
        if self.swing_progress > 0.0 {
            self.swing_progress += dt * 4.2;
            if self.swing_progress >= 1.0 {
                self.swing_progress = 0.0;
            }
        }
        if on_ground && horizontal_speed > 0.05 {
            self.walk_bob = (self.walk_bob + dt * 9.5) % std::f32::consts::TAU;
        }
    }

    /// Render a stylized pure-Vanilla first-person right-hand/held-item + optional Java offhand shield.
    pub fn append_overlay(
        &self,
        verts: &mut Vec<HudVertex>,
        held_color: [f32; 4],
        show_java_offhand: bool,
        aspect: f32,
    ) {
        let s = 1.0 / aspect.max(0.5);
        let equip_dip = (1.0 - self.equip_progress) * 0.32;
        let swing_arc = (self.swing_progress * std::f32::consts::PI).sin();
        let bob_x = self.walk_bob.cos() * 0.014;
        let bob_y = self.walk_bob.sin().abs() * 0.016;
        let eat_bob = if self.eating_timer > 0.0 {
            (self.eating_timer * 24.0).sin() * 0.03
        } else {
            0.0
        };

        // Right hand / held item block in bottom-right corner
        let rx0 = 0.56 - swing_arc * 0.18 + bob_x;
        let ry0 = -1.02 - equip_dip + swing_arc * 0.14 - bob_y + eat_bob;
        let rw = 0.28 * s;
        let rh = 0.42;
        // Forearm skin
        push_rect(
            verts,
            rx0 + 0.05 * s,
            ry0,
            rx0 + rw,
            ry0 + rh * 0.62,
            [0.82, 0.64, 0.50, 0.96],
        );
        // Held item / tool head
        push_rect(
            verts,
            rx0,
            ry0 + rh * 0.45,
            rx0 + rw * 0.85,
            ry0 + rh,
            held_color,
        );

        // Java-exclusive off-hand shield/item silhouette on bottom-left when blocking or equipped
        if show_java_offhand && self.shield_blocking {
            let lx0 = -0.88 - bob_x;
            let ly0 = -0.82 - bob_y;
            push_rect(
                verts,
                lx0,
                ly0,
                lx0 + 0.24 * s,
                ly0 + 0.46,
                [0.46, 0.34, 0.20, 0.94],
            );
            push_rect(
                verts,
                lx0 + 0.02 * s,
                ly0 + 0.04,
                lx0 + 0.22 * s,
                ly0 + 0.42,
                [0.68, 0.70, 0.74, 0.96],
            );
        }
    }
}

/// Vanilla Spectator Mode state: noclip flying, scroll-wheel fly speed (`0.02..=0.5`), and entity spectating.
#[derive(Clone, Debug)]
pub struct SpectatorState {
    pub active: bool,
    pub fly_speed: f32,
    pub spectating_entity_id: Option<i32>,
}

impl Default for SpectatorState {
    fn default() -> Self {
        Self {
            active: false,
            fly_speed: 0.10,
            spectating_entity_id: None,
        }
    }
}

impl SpectatorState {
    pub fn adjust_speed(&mut self, scroll_delta: f32) {
        self.fly_speed = (self.fly_speed + scroll_delta * 0.015).clamp(0.02, 0.50);
    }

    pub fn attach_entity(&mut self, entity_id: i32) {
        self.spectating_entity_id = Some(entity_id);
    }

    pub fn detach(&mut self) {
        self.spectating_entity_id = None;
    }
}

/// Exact Mojang 64x64 skin/entity sheet UV box unwrapper (`[+X, -X, +Y, -Y, +Z, -Z]`).
pub fn moj_box_uv_64(u: u32, v: u32, w: u32, h: u32, d: u32) -> [[f32; 4]; 6] {
    let f = |px: u32, py: u32, pw: u32, ph: u32| -> [f32; 4] {
        [
            px as f32 / 64.0,
            py as f32 / 64.0,
            (px + pw) as f32 / 64.0,
            (py + ph) as f32 / 64.0,
        ]
    };
    [
        f(u + d + w, v + d, d, h),
        f(u, v + d, d, h),
        f(u + d, v, w, d),
        f(u + d + w, v, w, d),
        f(u + d, v + d, w, h),
        f(u + d + w + d, v + d, w, h),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn humanoid_pose_sets_elytra_and_glowing_flags() {
        let pose = HumanoidPose::evaluate(1.0, 0.8, 0.5, 0x80 | 0x40, SkinArmModel::AlexSlim);
        assert!(pose.glowing);
        assert!(pose.body_pitch > 1.0);
        assert!(!pose.has_cape);
    }

    #[test]
    fn moj_64x64_head_front_face_maps_to_8_8_16_16() {
        let uvs = moj_box_uv_64(0, 0, 8, 8, 8);
        let front = uvs[4];
        assert!((front[0] - 8.0 / 64.0).abs() < 1e-6);
        assert!((front[1] - 8.0 / 64.0).abs() < 1e-6);
        assert!((front[2] - 16.0 / 64.0).abs() < 1e-6);
        assert!((front[3] - 16.0 / 64.0).abs() < 1e-6);
    }
}
