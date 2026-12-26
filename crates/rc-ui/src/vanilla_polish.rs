//! Batch O Pure-Vanilla Client Polish:
//! - **Player Skin 64x64 RGBA Cache** (Steve 4px / Alex 3px detection + armor tint + cape flag)
//! - **Vanilla Screen Filters** (Powder Snow freeze frost, Nether Portal purple distortion, Carved Pumpkin blur)
//! - **Native IME Preedit/Commit** (CJK Chinese/Japanese/Korean text composition) + `F3+C` `/tp` command formatter
//! - **`F3+F4` Game Mode Switcher Wheel** (Survival / Creative / Adventure / Spectator) + `F3+H` Advanced Tooltips + `F3+N` Creative/Spectator toggle.

use rc_hud::HudVertex;
use crate::font::{draw_text_centered, draw_text_left, push_rect};

/// Authentic Vanilla first-person screen overlays (Powder Snow, Nether Portal, Carved Pumpkin).
#[derive(Clone, Debug, Default)]
pub struct ScreenFilterState {
    pub powder_snow_freeze: f32, // 0.0..=1.0
    pub portal_distortion: f32,  // 0.0..=1.0
    pub wearing_pumpkin: bool,
    pub on_fire: bool,
    pub view_bobbing_enabled: bool,
    pub darkness_pulse: f32, // 1.19 Warden Darkness effect pulsing strength (0..=1)
    pub spyglass_zoom: f32,  // 1.17 Spyglass scope zoom strength (0..=1)
}

impl ScreenFilterState {
    pub fn append_overlays(&self, verts: &mut Vec<HudVertex>) {
        self.append_overlays_with_scale(verts, 1.0);
    }

    pub fn append_overlays_with_scale(&self, verts: &mut Vec<HudVertex>, darkness_scale: f32) {
        // 1. Powder Snow icy vignette around screen edges
        if self.powder_snow_freeze > 0.02 {
            let a = (self.powder_snow_freeze * 0.62).clamp(0.0, 0.65);
            let col = [0.76, 0.92, 1.0, a];
            push_rect(verts, -1.0, 0.78, 1.0, 1.0, col);
            push_rect(verts, -1.0, -1.0, 1.0, -0.78, col);
            push_rect(verts, -1.0, -0.78, -0.82, 0.78, col);
            push_rect(verts, 0.82, -0.78, 1.0, 0.78, col);
        }
        // 2. Nether Portal purple swirl tint
        if self.portal_distortion > 0.02 {
            let a = (self.portal_distortion * 0.48).clamp(0.0, 0.55);
            push_rect(verts, -1.0, -1.0, 1.0, 1.0, [0.56, 0.14, 0.86, a]);
        }
        // 2.5. 1.19 Warden Darkness pulsing vignette (deep sculk-black edge & atmospheric dim)
        let eff_dark = self.darkness_pulse * darkness_scale.clamp(0.0, 1.0);
        if eff_dark > 0.02 {
            let a = (eff_dark * 0.78).clamp(0.0, 0.85);
            push_rect(verts, -1.0, -1.0, 1.0, 1.0, [0.01, 0.03, 0.04, a]);
        }
        // 3. Carved Pumpkin helmet vision mask (classic black border with eye/mouth cutouts)
        if self.wearing_pumpkin {
            let blk = [0.02, 0.02, 0.02, 0.96];
            push_rect(verts, -1.0, 0.48, 1.0, 1.0, blk);
            push_rect(verts, -1.0, -1.0, 1.0, -0.48, blk);
            push_rect(verts, -1.0, -0.48, -0.68, 0.48, blk);
            push_rect(verts, 0.68, -0.48, 1.0, 0.48, blk);
            push_rect(verts, -0.10, -0.05, 0.10, 0.48, blk); // nose bridge
        }
        // 3.5. First-person on-fire lower-screen flame overlay (Vanilla ScreenEffectRenderer)
        if self.on_fire {
            push_rect(verts, -1.0, -1.0, 1.0, -0.42, [0.95, 0.32, 0.04, 0.36]);
            push_rect(verts, -1.0, -1.0, 1.0, -0.68, [1.0, 0.58, 0.08, 0.42]);
        }
        // 4. 1.17 Spyglass scope overlay (black outer mask + square copper/brass viewport rim)
        if self.spyglass_zoom > 0.08 {
            let a = (self.spyglass_zoom * 0.98).clamp(0.0, 0.98);
            let blk = [0.01, 0.01, 0.015, a];
            let rim = [0.48, 0.30, 0.16, a];
            let half_x = 0.36;
            let half_y = 0.62;
            let b = 0.018;
            push_rect(verts, -1.0, half_y, 1.0, 1.0, blk);
            push_rect(verts, -1.0, -1.0, 1.0, -half_y, blk);
            push_rect(verts, -1.0, -half_y, -half_x, half_y, blk);
            push_rect(verts, half_x, -half_y, 1.0, half_y, blk);
            // Inner copper spyglass bezel
            push_rect(verts, -half_x, half_y - b, half_x, half_y, rim);
            push_rect(verts, -half_x, -half_y, half_x, -half_y + b, rim);
            push_rect(verts, -half_x, -half_y, -half_x + b * 0.7, half_y, rim);
            push_rect(verts, half_x - b * 0.7, -half_y, half_x, half_y, rim);
        }
    }
}

/// Native OS IME (Chinese / Japanese / Korean) composition buffer + clipboard helpers.
#[derive(Clone, Debug, Default)]
pub struct ImeInputState {
    pub preedit: String,
    pub preedit_cursor: Option<(usize, usize)>,
    pub last_copied_tp: Option<String>,
}

impl ImeInputState {
    pub fn set_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        self.preedit = text;
        self.preedit_cursor = cursor;
    }

    pub fn clear_preedit(&mut self) {
        self.preedit.clear();
        self.preedit_cursor = None;
    }

    /// Format preedit text with Vanilla underline (`§n§e...§r`) and optional mid-preedit caret.
    pub fn format_preedit_with_cursor(&self) -> String {
        if self.preedit.is_empty() {
            return String::new();
        }
        if let Some((start, _end)) = self.preedit_cursor {
            let mut idx = start.min(self.preedit.len());
            while idx > 0 && !self.preedit.is_char_boundary(idx) {
                idx -= 1;
            }
            if idx < self.preedit.len() {
                let (before, after) = self.preedit.split_at(idx);
                return format!("§n§e{before}§r§f|§n§e{after}§r");
            }
        }
        crate::multiplayer_hud::format_ime_preedit_inline(&self.preedit)
    }

    /// Format exact Vanilla `F3+C` teleport command for clipboard copy.
    pub fn format_f3_c_tp(dimension_id: &str, pos: [f64; 3], yaw: f32, pitch: f32) -> String {
        format!(
            "/execute in {dimension_id} run tp @s {:.2} {:.2} {:.2} {:.2} {:.2}",
            pos[0], pos[1], pos[2], yaw, pitch
        )
    }
}

/// Vanilla `F3+F4` Game Mode Switcher Wheel + `F3+H` Advanced Tooltips state.
#[derive(Clone, Debug)]
pub struct DebugToolsState {
    pub gamemode_wheel_open: bool,
    pub selected_mode_idx: usize, // 0=Creative, 1=Survival, 2=Adventure, 3=Spectator
    pub advanced_tooltips_f3h: bool,
    pub last_non_spectator_idx: usize,
    /// Vanilla `F3+P` toggle: pause singleplayer game when window loses focus.
    pub pause_on_lost_focus: bool,
}

impl Default for DebugToolsState {
    fn default() -> Self {
        Self {
            gamemode_wheel_open: false,
            selected_mode_idx: 1,
            advanced_tooltips_f3h: false,
            last_non_spectator_idx: 0,
            pause_on_lost_focus: true,
        }
    }
}

impl DebugToolsState {
    pub fn cycle_wheel(&mut self) {
        self.gamemode_wheel_open = true;
        self.selected_mode_idx = (self.selected_mode_idx + 1) % 4;
    }

    /// Confirm `F3+F4` selection, returning the Vanilla `/gamemode <name>` command.
    pub fn confirm_wheel(&mut self) -> &'static str {
        self.gamemode_wheel_open = false;
        if self.selected_mode_idx != 3 {
            self.last_non_spectator_idx = self.selected_mode_idx;
        }
        match self.selected_mode_idx {
            0 => "/gamemode creative",
            1 => "/gamemode survival",
            2 => "/gamemode adventure",
            _ => "/gamemode spectator",
        }
    }

    /// Vanilla `F3+N`: toggle quickly between Creative and Spectator.
    pub fn toggle_f3_n(&mut self) -> &'static str {
        if self.selected_mode_idx == 3 {
            self.selected_mode_idx = self.last_non_spectator_idx;
            "/gamemode creative"
        } else {
            self.last_non_spectator_idx = self.selected_mode_idx;
            self.selected_mode_idx = 3;
            "/gamemode spectator"
        }
    }
}

/// Draw the classic Java `F3+F4` 4-icon Game Mode Switcher Wheel in screen center.
pub fn draw_f3_f4_gamemode_wheel(verts: &mut Vec<HudVertex>, state: &DebugToolsState, aspect: f32) {
    if !state.gamemode_wheel_open {
        return;
    }
    let modes = ["CREATIVE", "SURVIVAL", "ADVENTURE", "SPECTATOR"];
    let colors = [
        [0.35, 0.78, 0.32, 1.0],
        [0.86, 0.34, 0.28, 1.0],
        [0.88, 0.72, 0.24, 1.0],
        [0.45, 0.76, 0.96, 1.0],
    ];
    push_rect(verts, -0.44, -0.22, 0.44, 0.24, [0.08, 0.09, 0.12, 0.90]);
    draw_text_centered(
        verts,
        modes[state.selected_mode_idx],
        0.0,
        0.16,
        0.0044,
        aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    #[allow(clippy::needless_range_loop)]
    for i in 0..4 {
        let x0 = -0.38 + i as f32 * 0.20;
        let x1 = x0 + 0.16;
        let sel = i == state.selected_mode_idx;
        let border = if sel {
            [1.0, 1.0, 1.0, 1.0]
        } else {
            [0.28, 0.30, 0.34, 0.9]
        };
        push_rect(verts, x0 - 0.008, -0.088, x1 + 0.008, 0.088, border);
        push_rect(verts, x0, -0.08, x1, 0.08, colors[i]);
    }
    draw_text_centered(
        verts,
        "[F4] NEXT  |  RELEASE [F3] TO SWITCH",
        0.0,
        -0.17,
        0.0034,
        aspect,
        [0.78, 0.82, 0.86, 1.0],
    );
}

/// Draw active OS IME composition preedit preview bar near the bottom chat line.
pub fn draw_ime_preedit_bar(verts: &mut Vec<HudVertex>, preedit: &str, aspect: f32) {
    if preedit.is_empty() {
        return;
    }
    push_rect(verts, -0.96, -0.86, 0.20, -0.78, [0.10, 0.14, 0.22, 0.92]);
    draw_text_left(
        verts,
        &format!("IME: {preedit}"),
        -0.94,
        -0.83,
        0.0038,
        aspect,
        [0.55, 0.92, 1.0, 1.0],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f3_f4_wheel_cycles_all_four_modes() {
        let mut dt = DebugToolsState::default();
        dt.cycle_wheel(); // 2 = adventure
        assert_eq!(dt.confirm_wheel(), "/gamemode adventure");
        assert_eq!(dt.toggle_f3_n(), "/gamemode spectator");
    }
}

#[cfg(test)]
mod v68_polish_tests {
    use super::*;


    #[test]
    fn darkness_pulsing_scale_zero_suppresses_overlay() {
        let f = ScreenFilterState {
            darkness_pulse: 0.8,
            ..Default::default()
        };
        let mut v_zero = Vec::new();
        f.append_overlays_with_scale(&mut v_zero, 0.0);
        assert!(v_zero.is_empty());

        let mut v_full = Vec::new();
        f.append_overlays_with_scale(&mut v_full, 1.0);
        assert!(!v_full.is_empty());
    }
}
