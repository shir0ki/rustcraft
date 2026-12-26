//! First-Person Arm Animation State & Vanilla Spectator Mode State.

use crate::HudVertex;
use crate::font::push_rect;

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

    /// Render fallback 2D overlay silhouette when 3D arm mesh is unavailable.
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

        let rx0 = 0.56 - swing_arc * 0.18 + bob_x;
        let ry0 = -1.02 - equip_dip + swing_arc * 0.14 - bob_y + eat_bob;
        let rw = 0.28 * s;
        let rh = 0.42;
        push_rect(
            verts,
            rx0 + 0.05 * s,
            ry0,
            rx0 + rw,
            ry0 + rh * 0.62,
            [0.82, 0.64, 0.50, 0.96],
        );
        push_rect(
            verts,
            rx0,
            ry0 + rh * 0.45,
            rx0 + rw * 0.85,
            ry0 + rh,
            held_color,
        );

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
}

impl Default for SpectatorState {
    fn default() -> Self {
        Self {
            active: false,
            fly_speed: 0.10,
        }
    }
}

impl SpectatorState {
    pub fn adjust_speed(&mut self, scroll_delta: f32) {
        self.fly_speed = (self.fly_speed + scroll_delta * 0.015).clamp(0.02, 0.50);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_swing_and_spectator_speed_clamp() {
        let mut arm = FirstPersonArmState::default();
        arm.on_slot_changed();
        assert_eq!(arm.equip_progress, 0.0);
        arm.trigger_swing();
        arm.step(0.1, 4.0, true);
        assert!(arm.equip_progress > 0.0 && arm.swing_progress > 0.01);

        let mut spec = SpectatorState::default();
        spec.adjust_speed(100.0);
        assert!((spec.fly_speed - 0.50).abs() < 1e-6);
        spec.adjust_speed(-100.0);
        assert!((spec.fly_speed - 0.02).abs() < 1e-6);
    }
}
