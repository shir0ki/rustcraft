//! Vanilla 1.21.4 Multiplayer HUD overlays & Death Screen:
//! - Tab Player List (`PlayerInfoUpdate` / `PlayerInfoRemove`) with 5-bar ping signal
//! - Top-center Boss Bar stack (`BossEvent`) with colors & notched divisions
//! - Center-screen Title / Subtitle (`SetTitleText` / `SetSubtitleText`) & Action Bar
//! - Crimson "YOU DIED!" Respawn screen wired to C2S `ClientCommand(Respawn)`

#![allow(dead_code)]

use std::collections::HashMap;

use rc_proto::{BossBarAction, PlayerListDelta};

use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_centered, draw_text_left, draw_text_right, push_rect};
use crate::ui::theme::{ButtonStyle, UiTheme};
use crate::ui::{UiAction, UiHitbox};

#[derive(Clone, Debug)]
pub struct PlayerListEntry {
    pub uuid: [u8; 16],
    pub name: String,
    pub gamemode: i32,
    pub ping_ms: i32,
    pub listed: bool,
}

#[derive(Clone, Debug)]
pub struct BossBarEntry {
    pub uuid: [u8; 16],
    pub title: String,
    pub health: f32,
    pub color: u8,
    pub division: u8,
}

#[derive(Default, Debug)]
pub struct MultiplayerHudState {
    pub players: HashMap<[u8; 16], PlayerListEntry>,
    pub boss_bars: Vec<BossBarEntry>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub title_elapsed: f32,
    pub title_fade_in: f32,
    pub title_stay: f32,
    pub title_fade_out: f32,
    pub action_bar: Option<String>,
    pub action_bar_timer: f32,
    /// Remote players' block-breaking progress (`entity_id -> (block_pos, stage 0..=9)`).
    pub remote_cracks: HashMap<i32, ([i32; 3], u8)>,
    pub scoreboard: crate::ui::scoreboard::ScoreboardState,
    pub tab_header: String,
    pub tab_footer: String,
    pub disconnect_reason: Option<String>,
}

impl MultiplayerHudState {
    pub fn new() -> Self {
        Self {
            title_fade_in: 0.5,
            title_stay: 3.5,
            title_fade_out: 1.0,
            ..Self::default()
        }
    }

    pub fn clear_server_state(&mut self) {
        self.players.clear();
        self.boss_bars.clear();
        self.title = None;
        self.subtitle = None;
        self.action_bar = None;
        self.remote_cracks.clear();
        self.scoreboard.clear();
        self.tab_header.clear();
        self.tab_footer.clear();
        self.disconnect_reason = None;
    }

    pub fn step(&mut self, dt: f32) {
        if self.title.is_some() || self.subtitle.is_some() {
            self.title_elapsed += dt;
            let total = self.title_fade_in + self.title_stay + self.title_fade_out;
            if self.title_elapsed >= total {
                self.title = None;
                self.subtitle = None;
            }
        }
        if self.action_bar_timer > 0.0 {
            self.action_bar_timer = (self.action_bar_timer - dt).max(0.0);
            if self.action_bar_timer <= 0.0 {
                self.action_bar = None;
            }
        }
    }

    pub fn set_title(&mut self, text: String) {
        self.title = Some(text);
        self.title_elapsed = 0.0;
    }

    pub fn set_subtitle(&mut self, text: String) {
        self.subtitle = Some(text);
        if self.title.is_none() {
            self.title_elapsed = 0.0;
        }
    }

    pub fn set_title_times(&mut self, fade_in_ticks: i32, stay_ticks: i32, fade_out_ticks: i32) {
        self.title_fade_in = (fade_in_ticks.max(0) as f32) / 20.0;
        self.title_stay = (stay_ticks.max(0) as f32) / 20.0;
        self.title_fade_out = (fade_out_ticks.max(0) as f32) / 20.0;
    }

    pub fn set_action_bar(&mut self, text: String) {
        self.action_bar = Some(text);
        self.action_bar_timer = 3.0;
    }

    pub fn apply_boss_bar(&mut self, uuid: [u8; 16], action: BossBarAction) {
        match action {
            BossBarAction::Add {
                title,
                health,
                color,
                division,
            } => {
                if let Some(existing) = self.boss_bars.iter_mut().find(|b| b.uuid == uuid) {
                    existing.title = title;
                    existing.health = health.clamp(0.0, 1.0);
                    existing.color = color;
                    existing.division = division;
                } else {
                    self.boss_bars.push(BossBarEntry {
                        uuid,
                        title,
                        health: health.clamp(0.0, 1.0),
                        color,
                        division,
                    });
                }
            }
            BossBarAction::Remove => {
                self.boss_bars.retain(|b| b.uuid != uuid);
            }
            BossBarAction::UpdateHealth { health } => {
                if let Some(b) = self.boss_bars.iter_mut().find(|b| b.uuid == uuid) {
                    b.health = health.clamp(0.0, 1.0);
                }
            }
            BossBarAction::UpdateTitle { title } => {
                if let Some(b) = self.boss_bars.iter_mut().find(|b| b.uuid == uuid) {
                    b.title = title;
                }
            }
            BossBarAction::UpdateStyle { color, division } => {
                if let Some(b) = self.boss_bars.iter_mut().find(|b| b.uuid == uuid) {
                    b.color = color;
                    b.division = division;
                }
            }
        }
    }

    pub fn apply_player_info_update(&mut self, entries: Vec<PlayerListDelta>) {
        for d in entries {
            let entry = self
                .players
                .entry(d.uuid)
                .or_insert_with(|| PlayerListEntry {
                    uuid: d.uuid,
                    name: String::new(),
                    gamemode: 0,
                    ping_ms: 0,
                    listed: true,
                });
            if let Some(name) = d.name {
                entry.name = name;
            }
            if let Some(gm) = d.gamemode {
                entry.gamemode = gm;
            }
            if let Some(ping) = d.ping_ms {
                entry.ping_ms = ping;
            }
            if let Some(listed) = d.listed {
                entry.listed = listed;
            }
        }
    }

    pub fn apply_player_info_remove(&mut self, uuids: &[[u8; 16]]) {
        for u in uuids {
            self.players.remove(u);
        }
    }

    pub fn apply_block_destruction(&mut self, entity_id: i32, pos: [i32; 3], stage: u8) {
        if stage > 9 {
            self.remote_cracks.remove(&entity_id);
        } else {
            self.remote_cracks.insert(entity_id, (pos, stage));
        }
    }

    pub fn title_alpha(&self) -> f32 {
        let t = self.title_elapsed;
        if t < self.title_fade_in && self.title_fade_in > 0.001 {
            (t / self.title_fade_in).clamp(0.0, 1.0)
        } else if t < self.title_fade_in + self.title_stay {
            1.0
        } else if self.title_fade_out > 0.001 {
            let out_t = t - self.title_fade_in - self.title_stay;
            (1.0 - out_t / self.title_fade_out).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

fn boss_bar_color(code: u8) -> [f32; 4] {
    match code {
        0 => [0.925, 0.0, 0.722, 0.98], // Vanilla Ender Dragon Pink/Magenta (#EC00B8)
        1 => [0.16, 0.60, 0.94, 0.98], // Blue
        2 => [0.88, 0.18, 0.16, 0.98], // Red
        3 => [0.22, 0.80, 0.24, 0.98], // Green
        4 => [0.94, 0.82, 0.18, 0.98], // Yellow
        5 => [0.64, 0.22, 0.88, 0.98], // Purple
        _ => [0.92, 0.94, 0.96, 0.98], // White
    }
}

fn boss_bar_notches(div: u8) -> u32 {
    match div {
        1 => 6,
        2 => 10,
        3 => 12,
        4 => 20,
        _ => 0,
    }
}

/// Render up to 3 stacked top-center Vanilla Boss Bars.
pub fn append_boss_bars(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    state: &MultiplayerHudState,
) {
    if state.boss_bars.is_empty() {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let bar_w = (0.76 / safe_aspect).clamp(0.42, 0.78);
    let bar_h = 0.018;
    let mut top_y = 0.92;

    for bar in state.boss_bars.iter().take(3) {
        let title = bar.title.to_ascii_uppercase();
        draw_text_centered(
            out,
            &title,
            0.002,
            top_y + 0.022,
            0.0050,
            safe_aspect,
            [0.04, 0.04, 0.06, 0.90],
        );
        draw_text_centered(
            out,
            &title,
            0.0,
            top_y + 0.024,
            0.0050,
            safe_aspect,
            [0.98, 0.98, 1.0, 1.0],
        );

        let x0 = -bar_w * 0.5;
        let x1 = bar_w * 0.5;
        let y0 = top_y - bar_h;
        let y1 = top_y;
        let col = boss_bar_color(bar.color);

        // Dark track & colored fill
        push_rect(out, x0 - 0.004, y0 - 0.003, x1 + 0.004, y1 + 0.003, [0.05, 0.06, 0.08, 0.85]);
        push_rect(out, x0, y0, x1, y1, [col[0] * 0.24, col[1] * 0.24, col[2] * 0.24, 0.90]);
        let fill_x1 = x0 + bar_w * bar.health.clamp(0.0, 1.0);
        if fill_x1 > x0 + 0.001 {
            push_rect(out, x0, y0, fill_x1, y1, col);
            push_rect(
                out,
                x0,
                y1 - bar_h * 0.32,
                fill_x1,
                y1,
                [(col[0] + 0.18).min(1.0), (col[1] + 0.18).min(1.0), (col[2] + 0.18).min(1.0), 0.72],
            );
        }

        // Notched segment dividers (6 / 10 / 12 / 20)
        let notches = boss_bar_notches(bar.division);
        if notches > 0 {
            let nw = 0.0025 / safe_aspect;
            for i in 1..notches {
                let nx = x0 + bar_w * (i as f32 / notches as f32);
                push_rect(out, nx - nw, y0, nx + nw, y1, [0.04, 0.05, 0.07, 0.80]);
            }
        }
        top_y -= 0.072;
    }
}

/// Render center-screen Vanilla Title / Subtitle and hotbar-above Action Bar.
pub fn append_titles_and_actionbar(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    state: &MultiplayerHudState,
) {
    let safe_aspect = aspect.max(0.5);
    let alpha = state.title_alpha();
    if alpha > 0.02 {
        if let Some(title) = &state.title {
            let t = title.to_ascii_uppercase();
            draw_text_centered(out, &t, 0.004, 0.146, 0.0145, safe_aspect, [0.04, 0.04, 0.06, alpha * 0.85]);
            draw_text_centered(out, &t, 0.0, 0.150, 0.0145, safe_aspect, [0.99, 0.98, 0.92, alpha]);
        }
        if let Some(sub) = &state.subtitle {
            let s = sub.to_ascii_uppercase();
            draw_text_centered(out, &s, 0.003, 0.058, 0.0072, safe_aspect, [0.04, 0.04, 0.06, alpha * 0.85]);
            draw_text_centered(out, &s, 0.0, 0.060, 0.0072, safe_aspect, [0.90, 0.93, 0.98, alpha]);
        }
    }

    if let Some(ab) = &state.action_bar {
        let a = (state.action_bar_timer.min(0.6) / 0.6).clamp(0.0, 1.0);
        if a > 0.02 {
            let txt = ab.to_ascii_uppercase();
            draw_text_centered(out, &txt, 0.002, -0.602, 0.0056, safe_aspect, [0.04, 0.05, 0.07, a * 0.85]);
            draw_text_centered(out, &txt, 0.0, -0.600, 0.0056, safe_aspect, [0.98, 0.96, 0.72, a]);
        }
    }
}

/// Render the Vanilla `Tab` online player list overlay (with 5-bar ping indicator).
pub fn append_tab_player_list(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    state: &MultiplayerHudState,
    local_username: &str,
    server_label: Option<&str>,
    theme: crate::ui::theme::UiTheme,
) {
    let safe_aspect = aspect.max(0.5);
    let mut rows: Vec<(String, i32, i32)> = state
        .players
        .values()
        .filter(|p| p.listed && !p.name.is_empty())
        .map(|p| (p.name.clone(), p.ping_ms, p.gamemode))
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    if rows.is_empty() {
        rows.push((local_username.to_owned(), 0, 0));
    }

    let visible = rows.len().min(16);
    let row_h = 0.050;
    let panel_w = (0.92 / safe_aspect).clamp(0.56, 0.92);
    let header_h = 0.064;
    let tab_hdr_h = if state.tab_header.trim().is_empty() { 0.0 } else { 0.044 };
    let tab_ftr_h = if state.tab_footer.trim().is_empty() { 0.0 } else { 0.044 };
    let panel_h = header_h + tab_hdr_h + visible as f32 * row_h + tab_ftr_h + 0.024;
    let x0 = -panel_w * 0.5;
    let x1 = panel_w * 0.5;
    let y1 = 0.88;
    let y0 = y1 - panel_h;

    if theme == crate::ui::theme::UiTheme::Java {
        push_rect(out, x0, y1 - header_h - tab_hdr_h + 0.004, x1, y1, [0.04, 0.04, 0.05, 0.56]);
    } else {
        push_rect(out, x0 - 0.005, y0 - 0.005, x1 + 0.005, y1 + 0.005, [0.02, 0.03, 0.05, 0.82]);
        push_rect(out, x0, y0, x1, y1, [0.06, 0.08, 0.11, 0.78]);
    }

    let title = match server_label {
        Some(lbl) => format!("PLAYERS ({}) - {}", rows.len(), lbl.to_ascii_uppercase()),
        None => format!("PLAYERS ({}) - LOCAL SESSION", rows.len()),
    };
    draw_text_centered(out, &title, 0.0, y1 - header_h * 0.5, 0.0050, safe_aspect, [0.95, 0.97, 1.0, 0.98]);
    if tab_hdr_h > 0.0 {
        draw_text_centered(
            out,
            state.tab_header.trim(),
            0.0,
            y1 - header_h - tab_hdr_h * 0.5,
            0.0040,
            safe_aspect,
            [0.88, 0.90, 0.95, 0.96],
        );
    }

    for (idx, (name, ping, gm)) in rows.iter().take(visible).enumerate() {
        let ry1 = y1 - header_h - tab_hdr_h - idx as f32 * row_h;
        let ry0 = ry1 - row_h + 0.006;
        let bg = if theme == crate::ui::theme::UiTheme::Java {
            [0.08, 0.08, 0.10, 0.56]
        } else if idx % 2 == 0 {
            [0.12, 0.14, 0.19, 0.72]
        } else {
            [0.09, 0.11, 0.15, 0.72]
        };
        push_rect(out, x0 + 0.012, ry0, x1 - 0.012, ry1, bg);

        let cy = (ry0 + ry1) * 0.5;
        let gm_tag = match gm {
            1 => " [C]",
            2 => " [A]",
            3 => " [SP]",
            _ => "",
        };
        let label = format!("{}{}", name.to_ascii_uppercase(), gm_tag);
        let name_col = if *gm == 3 {
            [0.65, 0.65, 0.65, 0.65]
        } else {
            [0.94, 0.96, 1.0, 0.98]
        };
        draw_text_left(out, &label, x0 + 0.026, cy, 0.0046, safe_aspect, name_col);

        // Ping ms text + 5-bar Vanilla signal icon
        let ping_txt = format!("{ping}MS");
        let bars_x1 = x1 - 0.022;
        let bar_step = 0.008 / safe_aspect;
        let bar_w = 0.0055 / safe_aspect;
        if let Some(score) = state.scoreboard.list_score(name) {
            draw_text_right(
                out,
                &format!("{score}"),
                bars_x1 - bar_step * 5.8 - 0.085 / safe_aspect,
                cy,
                0.0042,
                safe_aspect,
                [1.0, 0.85, 0.25, 0.98],
            );
        }
        let lit_bars = if *ping <= 0 {
            5
        } else if *ping < 150 {
            5
        } else if *ping < 300 {
            4
        } else if *ping < 600 {
            3
        } else if *ping < 1000 {
            2
        } else {
            1
        };
        let bar_col = if lit_bars >= 4 {
            [0.24, 0.88, 0.34, 0.98]
        } else if lit_bars >= 2 {
            [0.94, 0.78, 0.20, 0.98]
        } else {
            [0.90, 0.24, 0.22, 0.98]
        };
        draw_text_right(
            out,
            &ping_txt,
            bars_x1 - bar_step * 5.8,
            cy,
            0.0040,
            safe_aspect,
            [0.72, 0.78, 0.86, 0.92],
        );
        for b in 0..5 {
            let bx0 = bars_x1 - (5 - b) as f32 * bar_step;
            let bh = 0.007 + b as f32 * 0.0042;
            let col = if b < lit_bars {
                bar_col
            } else {
                [0.22, 0.24, 0.28, 0.65]
            };
            push_rect(out, bx0, ry0 + 0.008, bx0 + bar_w, ry0 + 0.008 + bh, col);
        }
    }

    if tab_ftr_h > 0.0 {
        let fy1 = y1 - header_h - tab_hdr_h - visible as f32 * row_h - 0.004;
        let fy0 = fy1 - tab_ftr_h;
        if theme == crate::ui::theme::UiTheme::Java {
            push_rect(out, x0, fy0, x1, fy1, [0.04, 0.04, 0.05, 0.56]);
        }
        draw_text_centered(
            out,
            state.tab_footer.trim(),
            0.0,
            (fy0 + fy1) * 0.5,
            0.0040,
            safe_aspect,
            [0.88, 0.90, 0.95, 0.96],
        );
    }
}

/// Classic Vanilla Crimson Death Screen ("你死了！") with official 9-slice Respawn & Title buttons.
#[allow(clippy::too_many_arguments)]
pub fn build_death_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<crate::renderer::HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cursor_ndc: (f32, f32),
    xp_level: u32,
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
) -> Vec<UiHitbox> {
    let mut hits = Vec::with_capacity(4);
    let safe_aspect = aspect.max(0.5);
    let gp = crate::ui::theme::VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    // Translucent crimson vignette wash
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.42, 0.04, 0.04, 0.62]);

    draw_text_centered(top_out, "你死了！", 0.004, 0.356, 0.014, safe_aspect, [0.06, 0.01, 0.01, 0.92]);
    draw_text_centered(top_out, "你死了！", 0.0, 0.362, 0.014, safe_aspect, [0.98, 0.94, 0.94, 1.0]);

    let score = format!("分数: {}", xp_level * 100);
    draw_text_centered(top_out, &score, 0.0, 0.19, 0.0064, safe_aspect, [0.98, 0.88, 0.36, 0.98]);

    let bw = 200.0 * px;
    let bh = 20.0 * py;
    let x0 = -bw * 0.5;
    let x1 = bw * 0.5;

    let r_y0 = -0.06;
    crate::ui::screens::push_vanilla_button_9slice(
        theme, bg_out, tex_out, top_out, &mut hits,
        x0, r_y0, x1, r_y0 + bh,
        "重生", ButtonStyle::Normal, safe_aspect,
        is_hov(x0, r_y0, x1, r_y0 + bh),
        hud_sprites, UiAction::Respawn,
    );

    let t_y0 = r_y0 - bh - 6.0 * py;
    crate::ui::screens::push_vanilla_button_9slice(
        theme, bg_out, tex_out, top_out, &mut hits,
        x0, t_y0, x1, t_y0 + bh,
        "标题画面", ButtonStyle::Normal, safe_aspect,
        is_hov(x0, t_y0, x1, t_y0 + bh),
        hud_sprites, UiAction::OpenMainMenu,
    );

    hits
}
