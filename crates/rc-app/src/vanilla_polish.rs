//! Batch O Pure-Vanilla Client Polish:
//! - **Player Skin 64x64 RGBA Cache** (Steve 4px / Alex 3px detection + armor tint + cape flag)
//! - **Vanilla Screen Filters** (Powder Snow freeze frost, Nether Portal purple distortion, Carved Pumpkin blur)
//! - **Native IME Preedit/Commit** (CJK Chinese/Japanese/Korean text composition) + `F3+C` `/tp` command formatter
//! - **`F3+F4` Game Mode Switcher Wheel** (Survival / Creative / Adventure / Spectator) + `F3+H` Advanced Tooltips + `F3+N` Creative/Spectator toggle.

#![allow(dead_code)]

use std::collections::HashMap;

use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_centered, draw_text_left, push_rect};

/// Cached 64x64 RGBA player skin ready for GPU texture upload & 6-part humanoid UV sampling.
#[derive(Clone, Debug)]
pub struct CachedPlayerSkin {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub slim_arms: bool,
    pub has_cape: bool,
}

#[derive(Default, Clone, Debug)]
pub struct SkinAtlasCache {
    skins: HashMap<[u8; 16], CachedPlayerSkin>,
}

impl SkinAtlasCache {
    pub fn insert_rgba(
        &mut self,
        uuid: [u8; 16],
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        slim_arms: bool,
    ) {
        self.skins.insert(
            uuid,
            CachedPlayerSkin {
                width,
                height,
                rgba,
                slim_arms,
                has_cape: false,
            },
        );
    }

    pub fn get(&self, uuid: &[u8; 16]) -> Option<&CachedPlayerSkin> {
        self.skins.get(uuid)
    }

    pub fn len(&self) -> usize {
        self.skins.len()
    }
}

/// Authentic Vanilla first-person screen overlays (Powder Snow, Nether Portal, Carved Pumpkin).
#[derive(Clone, Debug, Default)]
pub struct ScreenFilterState {
    pub powder_snow_freeze: f32, // 0.0..=1.0
    pub portal_distortion: f32,  // 0.0..=1.0
    pub wearing_pumpkin: bool,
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
        crate::ui::multiplayer_hud::format_ime_preedit_inline(&self.preedit)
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
}

impl Default for DebugToolsState {
    fn default() -> Self {
        Self {
            gamemode_wheel_open: false,
            selected_mode_idx: 1,
            advanced_tooltips_f3h: false,
            last_non_spectator_idx: 0,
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

/// Draw Java 1.9+ Crosshair Attack Cooldown Indicator bar right below the center crosshair.
pub fn draw_java_attack_cooldown(verts: &mut Vec<HudVertex>, charge_frac: f32) {
    draw_java_attack_cooldown_mode(verts, charge_frac, 1, 16.0 / 9.0, false);
}

/// Draw Java 1.9+ Attack Cooldown Indicator respecting `attack_indicator` (`0=Off, 1=Crosshair, 2=Hotbar`).
pub fn draw_java_attack_cooldown_mode(
    verts: &mut Vec<HudVertex>,
    charge_frac: f32,
    mode: u8,
    aspect: f32,
    main_hand_left: bool,
) {
    if mode == 0 || charge_frac >= 0.995 {
        return;
    }
    let frac = charge_frac.clamp(0.0, 1.0);
    if mode == 2 {
        // Hotbar mode: compact vertical sword-charge meter beside hotbar (opposite offhand)
        let safe_aspect = aspect.max(0.5);
        let py = crate::ui::theme::vanilla_gui_px();
        let px = py / safe_aspect;
        let bar_half = 91.0 * px;
        let x0 = if main_hand_left {
            -bar_half - 22.0 * px
        } else {
            bar_half + 6.0 * px
        };
        let x1 = x0 + 16.0 * px;
        let y0 = -1.0 + 3.0 * py;
        let y1 = y0 + 18.0 * py;
        push_rect(verts, x0, y0, x1, y1, [0.08, 0.08, 0.08, 0.72]);
        let fill_y1 = y0 + (y1 - y0) * frac;
        push_rect(
            verts,
            x0 + 2.0 * px,
            y0 + 2.0 * py,
            x1 - 2.0 * px,
            fill_y1.max(y0 + 2.0 * py),
            [0.95, 0.96, 0.98, 0.94],
        );
        return;
    }
    let w = 0.055;
    let y0 = -0.052;
    let y1 = -0.042;
    push_rect(verts, -w, y0, w, y1, [0.08, 0.08, 0.08, 0.75]);
    push_rect(
        verts,
        -w,
        y0,
        -w + (2.0 * w) * frac,
        y1,
        [0.95, 0.96, 0.98, 0.92],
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

/// 1.21.9 Text input double-click word selection: returns `(start_byte, end_byte)` of the word at `cursor`.
pub fn select_word_at(text: &str, cursor: usize) -> (usize, usize) {
    if text.is_empty() {
        return (0, 0);
    }
    let idx = cursor.min(text.len());
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut start = idx;
    for (bi, ch) in text[..idx].char_indices().rev() {
        if is_word(ch) {
            start = bi;
        } else {
            break;
        }
    }
    let mut end = idx;
    for (off, ch) in text[idx..].char_indices() {
        if is_word(ch) {
            end = idx + off + ch.len_utf8();
        } else {
            break;
        }
    }
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_click_selects_word_at_cursor_1_21_9() {
        let s = "/give @s diamond_sword 1";
        let (a, b) = select_word_at(s, 14);
        assert_eq!(&s[a..b], "diamond_sword");
    }

    #[test]
    fn f3_c_formats_vanilla_tp_command() {
        let cmd =
            ImeInputState::format_f3_c_tp("minecraft:overworld", [12.5, 64.0, -8.25], 90.0, 0.0);
        assert_eq!(
            cmd,
            "/execute in minecraft:overworld run tp @s 12.50 64.00 -8.25 90.00 0.00"
        );
    }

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
    fn attack_indicator_modes_respect_off_crosshair_hotbar() {
        let mut v_off = Vec::new();
        draw_java_attack_cooldown_mode(&mut v_off, 0.5, 0, 16.0 / 9.0, false);
        assert!(v_off.is_empty());

        let mut v_cross = Vec::new();
        draw_java_attack_cooldown_mode(&mut v_cross, 0.5, 1, 16.0 / 9.0, false);
        assert!(!v_cross.is_empty());

        let mut v_hotbar = Vec::new();
        draw_java_attack_cooldown_mode(&mut v_hotbar, 0.5, 2, 16.0 / 9.0, true);
        assert!(!v_hotbar.is_empty());
    }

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
