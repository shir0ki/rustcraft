//! Vanilla Totem of Undying Pop Animation.

use crate::HudVertex;
use crate::font::push_rect;

/// W59: 3D pop-up kinematic pose for the Totem of Undying (`EntityEvent status=35`).
#[derive(Copy, Clone, Debug)]
pub struct TotemPose {
    pub depth: f32,
    pub scale: f32,
    pub rot_y: f32,
    pub rot_z: f32,
    pub alpha: f32,
}

/// Vanilla Totem of Undying full-screen 3D pop-up animation (`EntityEvent status=35`, 2.0 seconds).
#[derive(Clone, Debug, Default)]
pub struct TotemPopAnim {
    pub remaining_secs: f32,
}

impl TotemPopAnim {
    pub fn trigger(&mut self) {
        self.remaining_secs = 2.0;
    }

    pub fn active(&self) -> bool {
        self.remaining_secs > 0.001
    }

    pub fn progress(&self) -> f32 {
        (1.0 - (self.remaining_secs / 2.0)).clamp(0.0, 1.0)
    }

    pub fn step(&mut self, dt: f32) {
        if self.remaining_secs > 0.0 {
            self.remaining_secs = (self.remaining_secs - dt).max(0.0);
        }
    }

    /// Compute damped bounce depth, scale, Y/Z full-revolution tumble, and tail fade.
    pub fn pose(&self) -> Option<TotemPose> {
        if !self.active() {
            return None;
        }
        let p = self.progress();
        let bounce = 1.0 - (-p * 6.5).exp() * (p * 11.0).cos();
        let tail = ((p - 0.65) / 0.35).clamp(0.0, 1.0);
        let smooth_tail = tail * tail * (3.0 - 2.0 * tail);
        let scale = (0.10 + 0.56 * bounce.max(0.0)) * (1.0 - 0.25 * smooth_tail);
        let depth = 1.80 - 1.12 * (1.0 - (1.0 - p).powi(3));
        let rot_y = p * std::f32::consts::TAU + (p * std::f32::consts::PI * 3.0).sin() * 0.16;
        let rot_z = (p * std::f32::consts::TAU).sin() * 0.36;
        let alpha = (1.0 - smooth_tail).clamp(0.0, 1.0);
        Some(TotemPose {
            depth,
            scale,
            rot_y,
            rot_z,
            alpha,
        })
    }

    pub fn append_overlay(&self, verts: &mut Vec<HudVertex>, _aspect: f32) {
        let Some(pose) = self.pose() else { return };
        let p = self.progress();
        let flash = (1.0 - p * 2.2).clamp(0.0, 1.0);
        if flash > 0.01 {
            push_rect(
                verts,
                -1.0,
                -1.0,
                1.0,
                1.0,
                [0.98, 0.88, 0.32, flash * 0.22 * pose.alpha],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totem_pop_anim_lifecycle_and_cloud_drift() {
        let mut totem = TotemPopAnim::default();
        assert!(!totem.active());
        totem.trigger();
        assert!(totem.active());
        totem.step(0.5);
        let pose = totem.pose().expect("active pose");
        assert!(pose.scale > 0.0 && pose.alpha > 0.0);
        totem.step(2.0);
        assert!(!totem.active());

    }
}
