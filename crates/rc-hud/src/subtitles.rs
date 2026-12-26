//! Java Edition-exclusive Vanilla Accessibility Subtitles (`Show Subtitles`).
//!
//! N38 (v207): Displays translated `sounds.json` subtitles in the bottom-right corner with
//! exact horizontal-angle directional indicators (`±25°` centered without arrows, `< 字幕` on
//! the left, `字幕 >` on the right), deduplicating identical labels and fading over `3.0` s.

use crate::HudVertex;
use crate::font::{draw_text_centered, draw_text_left, push_rect};

/// F29 (v109): Relative horizontal bearing of a 3D sound emitter with respect to the listener.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SubtitleDirection {
    Center,
    Left,
    Right,
    Behind,
}

#[derive(Clone, Debug)]
pub struct SubtitleEntry {
    pub label: String,
    pub pos: [f32; 3],
    pub remaining: f32,
}

#[derive(Default, Debug)]
pub struct SubtitleOverlayState {
    pub enabled: bool,
    entries: Vec<SubtitleEntry>,
}

/// N38/N40: Compute directional subtitle text from listener position/orientation and 3D emitter:
/// - Within `±25°` of camera forward: `label`
/// - Left (`angle < -25°`): `< label`
/// - Right (`angle > +25°`): `label >`
///
/// F29 (v109): Compute relative horizontal direction (`Center`, `Left`, `Right`, `Behind`)
/// of a 3D sound emitter from the listener's position and look basis.
pub fn compute_subtitle_direction(
    sound_pos: [f32; 3],
    listener_pos: [f32; 3],
    listener_right: [f32; 3],
    listener_forward: [f32; 3],
) -> SubtitleDirection {
    let dx = sound_pos[0] - listener_pos[0];
    let dz = sound_pos[2] - listener_pos[2];
    let horiz_dist = (dx * dx + dz * dz).sqrt();
    if horiz_dist <= 0.5 {
        return SubtitleDirection::Center;
    }
    let fwd_len = (listener_forward[0] * listener_forward[0]
        + listener_forward[2] * listener_forward[2])
        .sqrt();
    let (fx, fz) = if fwd_len > 1e-4 {
        (listener_forward[0] / fwd_len, listener_forward[2] / fwd_len)
    } else {
        (0.0, -1.0)
    };
    let r_len =
        (listener_right[0] * listener_right[0] + listener_right[2] * listener_right[2]).sqrt();
    let (rx, rz) = if r_len > 1e-4 {
        (listener_right[0] / r_len, listener_right[2] / r_len)
    } else {
        (1.0, 0.0)
    };
    let nx = dx / horiz_dist;
    let nz = dz / horiz_dist;
    let fwd_dot = nx * fx + nz * fz;
    let right_dot = nx * rx + nz * rz;
    let angle_deg = right_dot.atan2(fwd_dot).to_degrees();
    if angle_deg.abs() <= 25.0 {
        SubtitleDirection::Center
    } else if angle_deg.abs() >= 170.0 {
        SubtitleDirection::Behind
    } else if angle_deg < 0.0 {
        SubtitleDirection::Left
    } else {
        SubtitleDirection::Right
    }
}

pub fn format_directional_subtitle(
    label: &str,
    sound_pos: [f32; 3],
    listener_pos: [f32; 3],
    listener_right: [f32; 3],
    listener_forward: [f32; 3],
) -> String {
    match compute_subtitle_direction(sound_pos, listener_pos, listener_right, listener_forward) {
        SubtitleDirection::Center => label.to_owned(),
        SubtitleDirection::Left => format!("< {label}"),
        SubtitleDirection::Right => format!("{label} >"),
        SubtitleDirection::Behind => format!("< {label} >"),
    }
}

impl SubtitleOverlayState {
    pub fn push(&mut self, label: impl Into<String>, pos: [f32; 3]) {
        if !self.enabled {
            return;
        }
        let text = label.into();
        if text.is_empty() {
            return;
        }
        if let Some(existing) = self.entries.iter_mut().find(|e| e.label == text) {
            existing.pos = pos;
            existing.remaining = 3.0;
            return;
        }
        self.entries.push(SubtitleEntry {
            label: text,
            pos,
            remaining: 3.0,
        });
        if self.entries.len() > 6 {
            self.entries.remove(0);
        }
    }

    pub fn step(&mut self, dt: f32) {
        for e in &mut self.entries {
            e.remaining -= dt;
        }
        self.entries.retain(|e| e.remaining > 0.0);
    }

    pub fn append_hud(
        &self,
        out: &mut Vec<HudVertex>,
        aspect: f32,
        gui_scale: u8,
        listener_pos: [f32; 3],
        listener_right: [f32; 3],
        listener_forward: [f32; 3],
    ) {
        if !self.enabled || self.entries.is_empty() {
            return;
        }
        let safe_aspect = aspect.max(0.5);
        // P2-F8-01: Scale subtitle typography and panel bounds cleanly with gui_scale (0=Auto, 1..=4).
        let scale_mult = match gui_scale {
            1 => 0.72_f32,
            2 => 0.88_f32,
            4 => 1.18_f32,
            _ => 1.0_f32,
        };
        let px_h = 0.0044 * scale_mult;
        let row_h = 0.052 * scale_mult;
        let panel_w = (0.55 * scale_mult).min(0.86);
        let x1 = 0.97;
        let x0 = (x1 - panel_w).max(0.10);
        let mut y0 = -0.80 + (scale_mult - 1.0).max(0.0) * 0.06;

        for e in self.entries.iter().rev() {
            let alpha = (e.remaining / 0.8).clamp(0.0, 1.0);
            let dir =
                compute_subtitle_direction(e.pos, listener_pos, listener_right, listener_forward);
            let y1 = y0 + row_h;
            let cy = (y0 + y1) * 0.5;
            push_rect(out, x0, y0, x1, y1, [0.04, 0.05, 0.07, 0.72 * alpha]);
            draw_text_centered(
                out,
                &e.label,
                (x0 + x1) * 0.5,
                cy,
                px_h,
                safe_aspect,
                [0.95, 0.96, 0.98, alpha],
            );
            let arrow_col = [1.0, 0.88, 0.42, alpha];
            if matches!(dir, SubtitleDirection::Left | SubtitleDirection::Behind) {
                draw_text_left(out, "<", x0 + 0.014, cy, px_h, safe_aspect, arrow_col);
            }
            if matches!(dir, SubtitleDirection::Right | SubtitleDirection::Behind) {
                draw_text_left(out, ">", x1 - 0.032, cy, px_h, safe_aspect, arrow_col);
            }
            y0 = y1 + 0.006;
        }
    }
}

#[cfg(test)]
mod n40_subtitle_tests {
    use super::*;

    #[test]
    fn directional_subtitle_360_rotation_and_timeout_cleanup() {
        let listener = [0.0, 64.0, 0.0];
        let sound = [0.0, 64.0, -10.0]; // due North (-Z)

        // Sweep camera yaw 0..360° (0° = facing North -Z, +90° = facing East +X)
        let mut saw_center = false;
        let mut saw_left = false;
        let mut saw_right = false;
        for deg in (0..360).step_by(15) {
            let rad = (deg as f32).to_radians();
            let fwd = [rad.sin(), 0.0, -rad.cos()];
            let right = [rad.cos(), 0.0, rad.sin()];
            let txt = format_directional_subtitle("脚步声", sound, listener, right, fwd);
            if deg <= 15 || deg >= 345 {
                assert_eq!(txt, "脚步声", "deg={deg} should have no arrows");
                saw_center = true;
            } else if (30..=165).contains(&deg) {
                // Facing East/SE -> North sound is to the player's LEFT
                assert_eq!(txt, "< 脚步声", "deg={deg} should show left arrow");
                saw_left = true;
            } else if (195..=330).contains(&deg) {
                // Facing West/NW -> North sound is to the player's RIGHT
                assert_eq!(txt, "脚步声 >", "deg={deg} should show right arrow");
                saw_right = true;
            }
        }
        assert!(saw_center && saw_left && saw_right);

        // Deduplication refresh & 3.0s timeout expiry
        let mut ov = SubtitleOverlayState {
            enabled: true,
            ..Default::default()
        };
        ov.push("苦力怕嘶嘶声", [1.0, 64.0, 0.0]);
        ov.step(2.0);
        assert_eq!(ov.entries.len(), 1);
        // Pushing same label refreshes timer back to 3.0s and updates coordinates
        ov.push("苦力怕嘶嘶声", [5.0, 64.0, 0.0]);
        assert_eq!(ov.entries.len(), 1);
        assert!((ov.entries[0].remaining - 3.0).abs() < 1e-5);
        assert_eq!(ov.entries[0].pos[0], 5.0);
        // Step past 3.0s -> expired & cleaned up
        ov.step(3.1);
        assert!(ov.entries.is_empty());
    }
}
