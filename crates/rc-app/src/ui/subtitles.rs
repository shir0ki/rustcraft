//! Java Edition-exclusive Vanilla Accessibility Subtitles (`Show Subtitles`).
//!
//! Displays recent 3D world sounds in the bottom-right corner with directional
//! `<` / `>` arrows showing whether the sound originated to the player's left or right.

use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_centered, push_rect};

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

impl SubtitleOverlayState {
    pub fn push(&mut self, label: impl Into<String>, pos: [f32; 3]) {
        if !self.enabled {
            return;
        }
        let text = label.into();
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

    /// Render Java-exclusive bottom-right directional subtitles.
    pub fn append_hud(
        &self,
        out: &mut Vec<HudVertex>,
        aspect: f32,
        listener_pos: [f32; 3],
        listener_right: [f32; 3],
    ) {
        if !self.enabled || self.entries.is_empty() {
            return;
        }
        let safe_aspect = aspect.max(0.5);
        let px_h = 0.0044;
        let row_h = 0.052;
        let x1 = 0.97;
        let x0 = 0.42;
        let mut y0 = -0.84;

        for e in self.entries.iter().rev() {
            let alpha = (e.remaining / 0.8).clamp(0.0, 1.0);
            let dx = e.pos[0] - listener_pos[0];
            let dz = e.pos[2] - listener_pos[2];
            let dist = (dx * dx + dz * dz).sqrt();
            let side = if dist > 0.5 {
                (dx * listener_right[0] + dz * listener_right[2]) / dist
            } else {
                0.0
            };
            let formatted = if side < -0.25 {
                format!("<  {}", e.label)
            } else if side > 0.25 {
                format!("{}  >", e.label)
            } else {
                e.label.clone()
            };
            let y1 = y0 + row_h;
            push_rect(out, x0, y0, x1, y1, [0.04, 0.05, 0.07, 0.68 * alpha]);
            draw_text_centered(
                out,
                &formatted,
                (x0 + x1) * 0.5,
                (y0 + y1) * 0.5,
                px_h,
                safe_aspect,
                [0.95, 0.96, 0.98, alpha],
            );
            y0 = y1 + 0.006;
        }
    }
}
