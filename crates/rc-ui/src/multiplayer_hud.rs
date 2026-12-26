//! Vanilla 26.4.1 Multiplayer HUD overlays & Death Screen:
//! - Tab Player List (`PlayerInfoUpdate` / `PlayerInfoRemove`) with rich-text header/footer,
//!   real 8x8 skin face + 8x8 hat layer mini avatars, rich-text display names, & 5-bar ping signal
//! - Top-center Boss Bar stack (`BossEvent`) with official 7-color + notched `boss_bar/*.png` sprites
//!   and `#RRGGBB` rich-text titles
//! - Center-screen fade-in/out Title / Subtitle (`SetTitleText` / `SetSubtitleText`) & Action Bar
//! - Crimson "你死了！" Respawn screen wired to C2S `ClientCommand(Respawn)`


use std::collections::HashMap;

use rc_proto::text_component::{StyledTextSpan, TextComponent};
use rc_proto::{BossBarAction, PlayerListDelta};

use rc_entity_meshes::entity_meshes::EntityAtlasLookup;
use rc_inventory::HudSpriteTiles;
use rc_hud::{HudTexVertex, HudVertex};
use rc_hud::{
    push_entity_atlas_subrect, push_tiled_gui_sprite, push_tiled_gui_sprite_clipped_x,
};
use crate::font::{
    draw_styled_spans_centered, draw_styled_spans_fitted_centered, draw_styled_spans_fitted_left,
    draw_text_centered, draw_text_right, push_rect, styled_spans_width, wrap_styled_spans_ndc,
};
use crate::theme::{ButtonStyle, UiTheme};
use crate::{UiAction, UiHitbox};

#[derive(Clone, Debug)]
pub struct PlayerListEntry {
    pub uuid: [u8; 16],
    pub name: String,
    pub display_spans: Vec<StyledTextSpan>,
    pub has_custom_display: bool,
    pub gamemode: i32,
    pub ping_ms: i32,
    pub listed: bool,
}

#[derive(Clone, Debug)]
pub struct BossBarEntry {
    pub uuid: [u8; 16],
    pub title: String,
    pub title_spans: Vec<StyledTextSpan>,
    pub health: f32,
    pub color: u8,
    pub division: u8,
    pub flags: u8,
}

#[derive(Default, Debug)]
pub struct MultiplayerHudState {
    pub players: HashMap<[u8; 16], PlayerListEntry>,
    pub boss_bars: Vec<BossBarEntry>,
    pub title: Option<String>,
    pub title_spans: Option<Vec<StyledTextSpan>>,
    pub subtitle: Option<String>,
    pub subtitle_spans: Option<Vec<StyledTextSpan>>,
    pub title_elapsed: f32,
    pub title_fade_in: f32,
    pub title_stay: f32,
    pub title_fade_out: f32,
    pub action_bar: Option<String>,
    pub action_bar_spans: Option<Vec<StyledTextSpan>>,
    pub action_bar_timer: f32,
    /// Remote players' block-breaking progress (`entity_id -> (block_pos, stage 0..=9)`).
    pub remote_cracks: HashMap<i32, ([i32; 3], u8)>,
    pub scoreboard: crate::scoreboard::ScoreboardState,
    pub tab_header: String,
    pub tab_header_spans: Vec<StyledTextSpan>,
    pub tab_footer: String,
    pub tab_footer_spans: Vec<StyledTextSpan>,
    pub disconnect_reason: Option<String>,
    pub disconnect_spans: Option<Vec<StyledTextSpan>>,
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
        self.title_spans = None;
        self.subtitle = None;
        self.subtitle_spans = None;
        self.action_bar = None;
        self.action_bar_spans = None;
        self.remote_cracks.clear();
        self.scoreboard.clear();
        self.tab_header.clear();
        self.tab_header_spans.clear();
        self.tab_footer.clear();
        self.tab_footer_spans.clear();
        self.disconnect_reason = None;
        self.disconnect_spans = None;
    }

    pub fn step(&mut self, dt: f32) {
        if self.title.is_some() || self.subtitle.is_some() {
            self.title_elapsed += dt;
            let total = self.title_fade_in + self.title_stay + self.title_fade_out;
            if self.title_elapsed >= total {
                self.title = None;
                self.title_spans = None;
                self.subtitle = None;
                self.subtitle_spans = None;
            }
        }
        if self.action_bar_timer > 0.0 {
            self.action_bar_timer = (self.action_bar_timer - dt).max(0.0);
            if self.action_bar_timer <= 0.0 {
                self.action_bar = None;
                self.action_bar_spans = None;
            }
        }
    }

    pub fn set_title(&mut self, text: String) {
        let spans = rc_config::i18n::flatten_text_or_component(&text, None);
        self.set_title_styled(text, spans);
    }

    pub fn set_title_styled(&mut self, text: String, spans: Vec<StyledTextSpan>) {
        self.title = Some(text);
        self.title_spans = Some(spans);
        self.title_elapsed = 0.0;
    }

    pub fn set_subtitle_styled(&mut self, text: String, spans: Vec<StyledTextSpan>) {
        self.subtitle = Some(text);
        self.subtitle_spans = Some(spans);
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
        let spans = rc_config::i18n::flatten_text_or_component(&text, None);
        self.set_action_bar_styled(text, spans);
    }

    pub fn set_action_bar_styled(&mut self, text: String, spans: Vec<StyledTextSpan>) {
        self.action_bar = Some(text);
        self.action_bar_spans = Some(spans);
        self.action_bar_timer = 3.0;
    }

    pub fn set_tab_header_footer(
        &mut self,
        header: String,
        header_comp: Option<&TextComponent>,
        footer: String,
        footer_comp: Option<&TextComponent>,
    ) {
        self.tab_header_spans = if header.trim().is_empty() && header_comp.is_none() {
            Vec::new()
        } else {
            rc_config::i18n::flatten_text_or_component(&header, header_comp)
        };
        self.tab_footer_spans = if footer.trim().is_empty() && footer_comp.is_none() {
            Vec::new()
        } else {
            rc_config::i18n::flatten_text_or_component(&footer, footer_comp)
        };
        self.tab_header = header;
        self.tab_footer = footer;
    }

    pub fn apply_boss_bar(&mut self, uuid: [u8; 16], action: BossBarAction) {
        match action {
            BossBarAction::Add {
                title,
                title_component,
                health,
                color,
                division,
            } => {
                let title_spans =
                    rc_config::i18n::flatten_text_or_component(&title, title_component.as_ref());
                if let Some(existing) = self.boss_bars.iter_mut().find(|b| b.uuid == uuid) {
                    existing.title = title;
                    existing.title_spans = title_spans;
                    existing.health = health.clamp(0.0, 1.0);
                    existing.color = color;
                    existing.division = division;
                } else {
                    if self.boss_bars.len() >= 64 {
                        self.boss_bars.remove(0);
                    }
                    self.boss_bars.push(BossBarEntry {
                        uuid,
                        title,
                        title_spans,
                        health: health.clamp(0.0, 1.0),
                        color,
                        division,
                        flags: 0,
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
            BossBarAction::UpdateTitle {
                title,
                title_component,
            } => {
                if let Some(b) = self.boss_bars.iter_mut().find(|b| b.uuid == uuid) {
                    b.title_spans =
                        rc_config::i18n::flatten_text_or_component(&title, title_component.as_ref());
                    b.title = title;
                }
            }
            BossBarAction::UpdateStyle { color, division } => {
                if let Some(b) = self.boss_bars.iter_mut().find(|b| b.uuid == uuid) {
                    b.color = color;
                    b.division = division;
                }
            }
            BossBarAction::UpdateFlags { flags } => {
                if let Some(b) = self.boss_bars.iter_mut().find(|b| b.uuid == uuid) {
                    b.flags = flags;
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
                    display_spans: Vec::new(),
                    has_custom_display: false,
                    gamemode: 0,
                    ping_ms: 0,
                    listed: true,
                });
            if let Some(name) = d.name {
                entry.name = name;
                if !entry.has_custom_display {
                    entry.display_spans = rc_config::i18n::flatten_text_or_component(&entry.name, None);
                }
            }
            if let Some(disp) = d.display_name {
                let spans = rc_config::i18n::flatten_component_i18n(&disp);
                if !spans.is_empty() {
                    entry.display_spans = spans;
                    entry.has_custom_display = true;
                }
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
            if self.remote_cracks.len() >= 256 && !self.remote_cracks.contains_key(&entity_id) {
                if let Some(&evict_id) = self.remote_cracks.keys().next() {
                    self.remote_cracks.remove(&evict_id);
                }
            }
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
        1 => [0.16, 0.60, 0.94, 0.98],  // Blue
        2 => [0.88, 0.18, 0.16, 0.98],  // Red
        3 => [0.22, 0.80, 0.24, 0.98],  // Green
        4 => [0.94, 0.82, 0.18, 0.98],  // Yellow
        5 => [0.64, 0.22, 0.88, 0.98],  // Purple
        _ => [0.92, 0.94, 0.96, 0.98],  // White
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

/// Render up to 3 stacked top-center Vanilla Boss Bars using official 7-color + notched
/// `textures/gui/sprites/boss_bar/*.png` sprites and `#RRGGBB` rich-text titles.
#[allow(clippy::too_many_arguments)]
pub fn append_boss_bars(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    state: &MultiplayerHudState,
    hud_sprites: &HudSpriteTiles,
) {
    if state.boss_bars.is_empty() {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let gp = crate::theme::vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    // Exact Vanilla Java Boss Bar dimensions: 182x5 GUI pixels
    let bar_w = (182.0 * px).clamp(0.42, 0.86);
    let bar_h = (5.0 * py).max(0.018);
    let mut top_y = 0.915;

    for bar in state.boss_bars.iter().take(3) {
        let x0 = -bar_w * 0.5;
        let x1 = bar_w * 0.5;
        let y0 = top_y - bar_h;
        let y1 = top_y;
        let frac = bar.health.clamp(0.0, 1.0);
        let color_idx = (bar.color as usize).min(6);
        let notch_idx = match bar.division {
            1 => Some(0usize),
            2 => Some(1usize),
            3 => Some(2usize),
            4 => Some(3usize),
            _ => None,
        };

        if let (Some(bg_spr), Some(prog_spr)) = (
            &hud_sprites.boss_bar_bg[color_idx],
            &hud_sprites.boss_bar_progress[color_idx],
        ) {
            push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, bg_spr, [1.0, 1.0, 1.0]);
            if frac > 0.001 {
                push_tiled_gui_sprite_clipped_x(
                    tex_out,
                    x0,
                    y0,
                    x1,
                    y1,
                    prog_spr,
                    frac,
                    [1.0, 1.0, 1.0],
                );
            }
            if let Some(ni) = notch_idx {
                if let Some(nbg) = &hud_sprites.boss_bar_notch_bg[ni] {
                    push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, nbg, [1.0, 1.0, 1.0]);
                }
                if frac > 0.001 {
                    if let Some(nprog) = &hud_sprites.boss_bar_notch_progress[ni] {
                        push_tiled_gui_sprite_clipped_x(
                            tex_out,
                            x0,
                            y0,
                            x1,
                            y1,
                            nprog,
                            frac,
                            [1.0, 1.0, 1.0],
                        );
                    }
                }
            }
        } else {
            // Procedural fallback when JAR sprites are absent (e.g. unit tests)
            let col = boss_bar_color(bar.color);
            push_rect(
                bg_out,
                x0 - 0.004,
                y0 - 0.003,
                x1 + 0.004,
                y1 + 0.003,
                [0.05, 0.06, 0.08, 0.85],
            );
            push_rect(
                bg_out,
                x0,
                y0,
                x1,
                y1,
                [col[0] * 0.24, col[1] * 0.24, col[2] * 0.24, 0.90],
            );
            let fill_x1 = x0 + bar_w * frac;
            if fill_x1 > x0 + 0.001 {
                push_rect(bg_out, x0, y0, fill_x1, y1, col);
                push_rect(
                    bg_out,
                    x0,
                    y1 - bar_h * 0.32,
                    fill_x1,
                    y1,
                    [
                        (col[0] + 0.18).min(1.0),
                        (col[1] + 0.18).min(1.0),
                        (col[2] + 0.18).min(1.0),
                        0.72,
                    ],
                );
            }
            let notches = boss_bar_notches(bar.division);
            if notches > 0 {
                let nw = 0.0025 / safe_aspect;
                for i in 1..notches {
                    let nx = x0 + bar_w * (i as f32 / notches as f32);
                    push_rect(bg_out, nx - nw, y0, nx + nw, y1, [0.04, 0.05, 0.07, 0.80]);
                }
            }
        }

        draw_styled_spans_fitted_centered(
            top_out,
            &bar.title_spans,
            0.0,
            top_y + 0.024,
            bar_w * 1.4,
            0.0050,
            safe_aspect,
            1.0,
        );
        top_y -= 0.074;
    }
}

/// Render center-screen fade-in/out Vanilla Title / Subtitle and above-hotbar Action Bar with rich text.
pub fn append_titles_and_actionbar(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    state: &MultiplayerHudState,
) {
    let safe_aspect = aspect.max(0.5);
    let alpha = state.title_alpha();
    if alpha > 0.02 {
        if let Some(spans) = &state.title_spans {
            draw_styled_spans_fitted_centered(
                out,
                spans,
                0.0,
                0.155,
                1.72,
                0.0150,
                safe_aspect,
                alpha,
            );
        }
        if let Some(spans) = &state.subtitle_spans {
            draw_styled_spans_fitted_centered(
                out,
                spans,
                0.0,
                0.052,
                1.68,
                0.0074,
                safe_aspect,
                alpha,
            );
        }
    }

    if let Some(spans) = &state.action_bar_spans {
        let a = (state.action_bar_timer.min(0.6) / 0.6).clamp(0.0, 1.0);
        if a > 0.02 {
            draw_styled_spans_fitted_centered(
                out,
                spans,
                0.0,
                -0.595,
                1.60,
                0.0056,
                safe_aspect,
                a,
            );
        }
    }
}

/// Render the Vanilla `Tab` online player list overlay:
/// - Rich-text multi-line header & footer banners
/// - Real 8x8 skin face + 8x8 hat layer mini avatar on the left of every player
/// - Full `#RRGGBB` rich-text player display names + scoreboard list scores + 5-bar green ping signal
#[allow(clippy::too_many_arguments)]
pub fn append_tab_player_list(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    state: &MultiplayerHudState,
    local_username: &str,
    server_label: Option<&str>,
    theme: UiTheme,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let safe_aspect = aspect.max(0.5);
    let mut rows: Vec<([u8; 16], String, Vec<StyledTextSpan>, i32, i32)> = state
        .players
        .values()
        .filter(|p| p.listed && (!p.name.is_empty() || !p.display_spans.is_empty()))
        .map(|p| {
            let spans = if !p.display_spans.is_empty() {
                p.display_spans.clone()
            } else {
                rc_config::i18n::flatten_text_or_component(&p.name, None)
            };
            (p.uuid, p.name.clone(), spans, p.ping_ms, p.gamemode)
        })
        .collect();
    rows.sort_by_key(|a| a.1.to_ascii_lowercase());
    if rows.is_empty() {
        rows.push((
            [0u8; 16],
            local_username.to_owned(),
            rc_config::i18n::flatten_text_or_component(local_username, None),
            0,
            0,
        ));
    }

    let visible = rows.len().min(16);
    let row_h = 0.048;
    let name_px = 0.0046;
    let banner_px = 0.0042;
    let banner_line_h = 0.040;
    let avatar_h = row_h * 0.72;
    let avatar_w = avatar_h / safe_aspect;

    let mut max_name_w = 0.34 / safe_aspect;
    for (_, _, spans, _, _) in rows.iter().take(visible) {
        max_name_w = max_name_w.max(styled_spans_width(spans, name_px, safe_aspect));
    }
    let panel_w = (max_name_w + avatar_w + 0.36 / safe_aspect)
        .clamp(0.62 / safe_aspect, 1.48 / safe_aspect)
        .min(1.52);

    let header_lines = if !state.tab_header_spans.is_empty() {
        wrap_styled_spans_ndc(
            &state.tab_header_spans,
            panel_w - 0.04,
            banner_px,
            safe_aspect,
        )
    } else {
        Vec::new()
    };
    let footer_lines = if !state.tab_footer_spans.is_empty() {
        wrap_styled_spans_ndc(
            &state.tab_footer_spans,
            panel_w - 0.04,
            banner_px,
            safe_aspect,
        )
    } else {
        Vec::new()
    };

    let title_bar_h = 0.056;
    let tab_hdr_h = if header_lines.is_empty() {
        0.0
    } else {
        header_lines.len().min(4) as f32 * banner_line_h + 0.012
    };
    let tab_ftr_h = if footer_lines.is_empty() {
        0.0
    } else {
        footer_lines.len().min(4) as f32 * banner_line_h + 0.012
    };
    let panel_h = title_bar_h + tab_hdr_h + visible as f32 * row_h + tab_ftr_h + 0.022;
    let x0 = -panel_w * 0.5;
    let x1 = panel_w * 0.5;
    let y1 = 0.90;
    let y0 = y1 - panel_h;

    if theme == UiTheme::Java {
        push_rect(bg_out, x0, y0, x1, y1, [0.0, 0.0, 0.0, 0.56]);
    } else {
        push_rect(
            bg_out,
            x0 - 0.005,
            y0 - 0.005,
            x1 + 0.005,
            y1 + 0.005,
            [0.02, 0.03, 0.05, 0.82],
        );
        push_rect(bg_out, x0, y0, x1, y1, [0.06, 0.08, 0.11, 0.78]);
    }

    let title = match server_label {
        Some(lbl) => format!("Players ({}) - {lbl}", rows.len()),
        None => format!("Players ({}) - Local Session", rows.len()),
    };
    draw_text_centered(
        top_out,
        &title,
        0.0,
        y1 - title_bar_h * 0.5,
        0.0048,
        safe_aspect,
        [0.95, 0.97, 1.0, 0.98],
    );

    if !header_lines.is_empty() {
        for (li, line) in header_lines.iter().take(4).enumerate() {
            let ly = y1 - title_bar_h - 0.006 - (li as f32 + 0.5) * banner_line_h;
            draw_styled_spans_centered(top_out, line, 0.0, ly, banner_px, safe_aspect, 0.98);
        }
    }

    for (idx, (uuid, name, spans, ping, gm)) in rows.iter().take(visible).enumerate() {
        let ry1 = y1 - title_bar_h - tab_hdr_h - idx as f32 * row_h;
        let ry0 = ry1 - row_h + 0.005;
        let bg = if theme == UiTheme::Java {
            [0.14, 0.14, 0.16, 0.58]
        } else if idx % 2 == 0 {
            [0.12, 0.14, 0.19, 0.72]
        } else {
            [0.09, 0.11, 0.15, 0.72]
        };
        push_rect(bg_out, x0 + 0.012, ry0, x1 - 0.012, ry1, bg);

        let cy = (ry0 + ry1) * 0.5;
        // 8x8 Player Skin Face + 8x8 Hat Layer mini avatar on the left
        let av_x0 = x0 + 0.020;
        let av_x1 = av_x0 + avatar_w;
        let av_y0 = cy - avatar_h * 0.5;
        let av_y1 = cy + avatar_h * 0.5;
        let skin_key = rc_assets::dynamic_skin_atlas_key(*uuid);
        let skin_rect = entity_atlas.and_then(|ea| {
            ea.resolve_any(&[
                skin_key.as_str(),
                "entity/player/wide/steve",
                "entity/player/slim/alex",
            ])
            .map(|r| (r, ea.width, ea.height))
        });
        let alpha_mult = if *gm == 3 { 0.58 } else { 1.0 };
        if let Some((rect, aw, ah)) = skin_rect {
            let tint = [1.0, 1.0, 1.0, alpha_mult];
            // Base 8x8 face `(8, 8, 8, 8)` on 64x64 Mojang skin layout
            push_entity_atlas_subrect(
                tex_out,
                av_x0,
                av_y0,
                av_x1,
                av_y1,
                rect,
                aw,
                ah,
                (8.0, 8.0, 8.0, 8.0),
                (64.0, 64.0),
                tint,
            );
            // Outer 8x8 hat/helmet overlay `(40, 8, 8, 8)` slightly expanded by 0.5px
            let hat_pad_x = avatar_w * 0.06;
            let hat_pad_y = avatar_h * 0.06;
            push_entity_atlas_subrect(
                tex_out,
                av_x0 - hat_pad_x,
                av_y0 - hat_pad_y,
                av_x1 + hat_pad_x,
                av_y1 + hat_pad_y,
                rect,
                aw,
                ah,
                (40.0, 8.0, 8.0, 8.0),
                (64.0, 64.0),
                tint,
            );
        } else {
            // Clean procedural Steve face fallback when entity_atlas is not yet loaded
            push_rect(
                bg_out,
                av_x0,
                av_y0,
                av_x1,
                av_y1,
                [0.76, 0.58, 0.46, alpha_mult],
            );
            push_rect(
                bg_out,
                av_x0,
                av_y1 - avatar_h * 0.28,
                av_x1,
                av_y1,
                [0.24, 0.16, 0.10, alpha_mult],
            );
        }

        let bars_x1 = x1 - 0.022;
        let bar_step = 0.008 / safe_aspect;
        let bar_w = 0.0055 / safe_aspect;
        let name_x0 = av_x1 + 0.012 / safe_aspect;
        let name_max_w = (bars_x1 - bar_step * 6.5 - 0.12 / safe_aspect - name_x0).max(0.12);

        draw_styled_spans_fitted_left(
            top_out,
            spans,
            name_x0,
            cy,
            name_max_w,
            name_px,
            safe_aspect,
            if *gm == 3 { 0.62 } else { 0.98 },
        );

        // Optional scoreboard player-list score
        if let Some(score) = state.scoreboard.list_score(name) {
            draw_text_right(
                top_out,
                &format!("{score}"),
                bars_x1 - bar_step * 5.8 - 0.085 / safe_aspect,
                cy,
                0.0042,
                safe_aspect,
                [1.0, 0.85, 0.25, 0.98],
            );
        }

        // Ping ms text + 5-bar Vanilla green signal icon
        let ping_txt = format!("{ping}ms");
        let lit_bars = if *ping <= 0 || *ping < 150 {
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
            top_out,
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
            push_rect(
                top_out,
                bx0,
                ry0 + 0.008,
                bx0 + bar_w,
                ry0 + 0.008 + bh,
                col,
            );
        }
    }

    if !footer_lines.is_empty() {
        let fy1 = y1 - title_bar_h - tab_hdr_h - visible as f32 * row_h - 0.006;
        for (li, line) in footer_lines.iter().take(4).enumerate() {
            let ly = fy1 - (li as f32 + 0.5) * banner_line_h;
            draw_styled_spans_centered(top_out, line, 0.0, ly, banner_px, safe_aspect, 0.96);
        }
    }
}

/// Classic Vanilla Crimson Death Screen ("你死了！") with official 9-slice Respawn & Title buttons.
#[allow(clippy::too_many_arguments)]
pub fn build_death_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cursor_ndc: (f32, f32),
    xp_level: u32,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
) -> Vec<UiHitbox> {
    let mut hits = Vec::with_capacity(4);
    let safe_aspect = aspect.max(0.5);
    let gp = crate::theme::vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    // Translucent crimson vignette wash
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.42, 0.04, 0.04, 0.62]);

    draw_text_centered(
        top_out,
        "你死了！",
        0.004,
        0.356,
        0.014,
        safe_aspect,
        [0.06, 0.01, 0.01, 0.92],
    );
    draw_text_centered(
        top_out,
        "你死了！",
        0.0,
        0.362,
        0.014,
        safe_aspect,
        [0.98, 0.94, 0.94, 1.0],
    );

    let score = format!("分数: {}", xp_level * 100);
    draw_text_centered(
        top_out,
        &score,
        0.0,
        0.19,
        0.0064,
        safe_aspect,
        [0.98, 0.88, 0.36, 0.98],
    );

    let bw = 200.0 * px;
    let bh = 20.0 * py;
    let x0 = -bw * 0.5;
    let x1 = bw * 0.5;

    let r_y0 = -0.06;
    crate::screens::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hits,
        x0,
        r_y0,
        x1,
        r_y0 + bh,
        "重生",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x0, r_y0, x1, r_y0 + bh),
        hud_sprites,
        UiAction::Respawn,
    );

    let t_y0 = r_y0 - bh - 6.0 * py;
    crate::screens::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hits,
        x0,
        t_y0,
        x1,
        t_y0 + bh,
        "标题画面",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x0, t_y0, x1, t_y0 + bh),
        hud_sprites,
        UiAction::OpenMainMenu,
    );

    hits
}

impl MultiplayerHudState {
    /// F27 (v107): Return sorted, deduplicated online player names matching `prefix` (case-insensitive).
    pub fn matching_player_names(&self, prefix: &str) -> Vec<String> {
        let p = prefix.to_ascii_lowercase();
        let mut names: Vec<String> = self
            .players
            .values()
            .filter(|e| !e.name.is_empty() && e.name.to_ascii_lowercase().starts_with(&p))
            .map(|e| e.name.clone())
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

/// F27 (v107): Build local instant command & player-name autocomplete candidates:
/// - Leading `/` with no space: matches Brigadier root commands + client commands (+ offline builtins).
/// - Leading `/` with a space (argument position): matches online player names + `@a/@p/@s/@e/@r` selectors.
/// - Plain chat (Tab press): matches online player names for the trailing token.
pub fn build_local_command_and_player_suggestions(
    chat_input: &str,
    root_commands: &[String],
    online_players: &[String],
    is_offline: bool,
) -> Vec<String> {
    if let Some(after_slash) = chat_input.strip_prefix('/') {
        if let Some(space_pos) = after_slash.rfind(' ') {
            let arg_prefix = after_slash[space_pos + 1..].to_ascii_lowercase();
            let mut out: Vec<String> = online_players
                .iter()
                .filter(|n| !n.is_empty() && n.to_ascii_lowercase().starts_with(&arg_prefix))
                .cloned()
                .collect();
            for sel in ["@a", "@p", "@s", "@e", "@r"] {
                if sel.starts_with(&arg_prefix) && !out.iter().any(|x| x == sel) {
                    out.push(sel.to_owned());
                }
            }
            out.sort();
            out.dedup();
            return out;
        }
        let prefix = after_slash.to_ascii_lowercase();
        let mut local_matches: Vec<String> = root_commands
            .iter()
            .filter(|c| c.to_ascii_lowercase().starts_with(&prefix))
            .cloned()
            .collect();
        for client_cmd in ["rc_shader", "rc_upscaler"] {
            if client_cmd.starts_with(&prefix) && !local_matches.iter().any(|m| m == client_cmd) {
                local_matches.push(client_cmd.to_owned());
            }
        }
        if local_matches.is_empty() && is_offline {
            for c in [
                "gamemode", "time", "weather", "tp", "give", "clear", "kill", "help", "seed",
            ] {
                if c.starts_with(&prefix) {
                    local_matches.push(c.to_owned());
                }
            }
        }
        local_matches.sort();
        local_matches.dedup();
        return local_matches;
    }
    let token = match chat_input.rfind(' ') {
        Some(pos) => &chat_input[pos + 1..],
        None => chat_input,
    };
    let prefix = token.to_ascii_lowercase();
    let mut names: Vec<String> = online_players
        .iter()
        .filter(|n| !n.is_empty() && n.to_ascii_lowercase().starts_with(&prefix))
        .cloned()
        .collect();
    names.sort();
    names.dedup();
    names
}

/// F27 (v107): Apply a chosen candidate to the active chat input, replacing only the current token.
pub fn apply_chat_suggestion(chat_input: &str, pick: &str) -> String {
    if let Some(space_pos) = chat_input.rfind(' ') {
        let mut out = chat_input[..=space_pos].to_owned();
        out.push_str(pick);
        out
    } else if chat_input.starts_with('/') && !pick.starts_with('/') {
        format!("/{pick}")
    } else {
        pick.to_owned()
    }
}

/// N21 (v190): Compute gray inline ghost completion suffix for the active chat input & selected suggestion.
pub fn compute_inline_ghost_suffix(
    chat_input: &str,
    suggestions: &[String],
    selected_idx: usize,
) -> Option<String> {
    if suggestions.is_empty() || chat_input.is_empty() {
        return None;
    }
    let pick = &suggestions[selected_idx % suggestions.len()];
    let token = match chat_input.rfind(' ') {
        Some(pos) => &chat_input[pos + 1..],
        None => chat_input.strip_prefix('/').unwrap_or(chat_input),
    };
    let pick_bare = pick.strip_prefix('/').unwrap_or(pick);
    if token.is_empty() {
        return Some(pick_bare.to_owned());
    }
    if pick_bare.len() > token.len()
        && pick_bare.is_char_boundary(token.len())
        && pick_bare[..token.len()].eq_ignore_ascii_case(token)
    {
        return Some(pick_bare[token.len()..].to_owned());
    }
    None
}

/// N21 (v190): Render dark-backed Brigadier / Tab-completion candidate popup above the chat input box.
pub fn append_command_suggest_popup(
    out: &mut Vec<HudVertex>,
    left_x: f32,
    in_y1: f32,
    line_h: f32,
    px_h: f32,
    safe_aspect: f32,
    chat_suggestions: &[String],
    chat_suggestion_idx: usize,
) {
    if chat_suggestions.is_empty() {
        return;
    }
    let max_show = chat_suggestions.len().min(8);
    let total = chat_suggestions.len();
    let sel = chat_suggestion_idx % total;
    let window_start = if sel >= max_show {
        sel + 1 - max_show
    } else {
        0
    };
    let sug_h = max_show as f32 * line_h + 0.020;
    let sug_y0 = in_y1 + 0.008;
    let sug_y1 = sug_y0 + sug_h;
    let sug_w = 0.66;
    push_rect(
        out,
        left_x - 0.015,
        sug_y0,
        left_x + sug_w,
        sug_y1,
        [0.02, 0.03, 0.05, 0.94],
    );
    push_rect(
        out,
        left_x - 0.015,
        sug_y1 - 0.003,
        left_x + sug_w,
        sug_y1,
        [0.42, 0.85, 0.58, 0.90],
    );
    if total > 1 {
        let badge = format!("{}/{} [Tab]", sel + 1, total);
        draw_text_right(
            out,
            &badge,
            left_x + sug_w - 0.010,
            sug_y1 - 0.014,
            px_h * 0.72,
            safe_aspect,
            [0.65, 0.82, 0.72, 0.92],
        );
    }
    for (row_i, (orig_i, s)) in chat_suggestions
        .iter()
        .enumerate()
        .skip(window_start)
        .take(max_show)
        .enumerate()
    {
        let row_y = sug_y0 + 0.014 + row_i as f32 * line_h + line_h * 0.35;
        let selected = orig_i == sel;
        if selected {
            push_rect(
                out,
                left_x - 0.010,
                row_y - line_h * 0.42,
                left_x + sug_w - 0.005,
                row_y + line_h * 0.42,
                [0.18, 0.42, 0.30, 0.78],
            );
        }
        let col = if selected {
            [1.0, 0.96, 0.42, 1.0]
        } else {
            [0.86, 0.90, 0.94, 0.92]
        };
        let label: String = s.chars().take(38).collect();
        crate::font::draw_text_left(out, &label, left_x, row_y, px_h * 0.92, safe_aspect, col);
    }
}

/// N41 (v210): Format OS IME uncommitted preedit text with Vanilla underline (`§n§e...§r`)
/// so Chinese/Japanese/Korean composition is clearly distinguished from committed text.
pub fn format_ime_preedit_inline(preedit: &str) -> String {
    if preedit.is_empty() {
        String::new()
    } else {
        format!("§n§e{preedit}§r")
    }
}

/// R57 (v57): Interactive rich-text chat span hitbox (NDC coordinates).
#[derive(Clone, Debug)]
pub struct ChatSpanHitbox {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub click_event: Option<rc_proto::text_component::ClickEvent>,
    pub hover_event: Option<rc_proto::text_component::HoverEvent>,
}

impl ChatSpanHitbox {
    #[inline]
    pub fn contains(&self, nx: f32, ny: f32) -> bool {
        nx >= self.x0 && nx <= self.x1 && ny >= self.y0 && ny <= self.y1
    }
}

/// R57 (v57): Draw authentic Vanilla dark-purple bordered tooltip for chat `HoverEvent`.
pub fn draw_chat_hover_tooltip(
    out: &mut Vec<HudVertex>,
    hover: &rc_proto::text_component::HoverEvent,
    cursor_ndc: (f32, f32),
    aspect: f32,
) {
    let mut lines: Vec<String> = Vec::new();
    match hover {
        rc_proto::text_component::HoverEvent::ShowText(text) => {
            for l in text.lines() {
                if !l.is_empty() {
                    lines.push(l.to_owned());
                }
            }
        }
        rc_proto::text_component::HoverEvent::ShowItem { id, count } => {
            let short = id.strip_prefix("minecraft:").unwrap_or(id);
            lines.push(format!("§e{short}"));
            if let Some(c) = count {
                if *c > 1 {
                    lines.push(format!("§7Count: {c}"));
                }
            }
            lines.push(format!("§8{id}"));
        }
        rc_proto::text_component::HoverEvent::ShowEntity {
            name,
            entity_type,
            uuid,
        } => {
            if let Some(n) = name {
                lines.push(format!("§f{n}"));
            }
            lines.push(format!("§7Type: {entity_type}"));
            if let Some(u) = uuid {
                lines.push(format!("§8{u}"));
            }
        }
    }
    if lines.is_empty() {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let px_h = 0.0046;
    let line_h = px_h * 10.5;
    let max_line_w = lines
        .iter()
        .map(|l| crate::font::text_width(l, px_h, safe_aspect))
        .fold(0.14_f32, f32::max)
        .min(0.86);
    let pad_x = 0.018 / safe_aspect;
    let pad_y = 0.014;
    let box_w = max_line_w + pad_x * 2.0;
    let box_h = lines.len() as f32 * line_h + pad_y * 2.0;

    let mut x0 = cursor_ndc.0 + 0.025 / safe_aspect;
    let mut y0 = cursor_ndc.1 + 0.025;
    if x0 + box_w > 0.97 {
        x0 = (cursor_ndc.0 - box_w - 0.02 / safe_aspect).max(-0.97);
    }
    if y0 + box_h > 0.96 {
        y0 = (0.96 - box_h).max(-0.94);
    }
    let x1 = x0 + box_w;
    let y1 = y0 + box_h;
    let bw = 0.004 / safe_aspect;
    let bh = 0.004;

    // Vanilla #100010F0 outer dark frame + #5000FF50 purple inner border
    push_rect(
        out,
        x0 - bw,
        y0 - bh,
        x1 + bw,
        y1 + bh,
        [0.06, 0.0, 0.06, 0.94],
    );
    push_rect(out, x0, y1 - bh, x1, y1, [0.31, 0.0, 0.98, 0.72]);
    push_rect(out, x0, y0, x1, y0 + bh, [0.16, 0.0, 0.50, 0.72]);
    push_rect(out, x0, y0, x0 + bw, y1, [0.24, 0.0, 0.78, 0.72]);
    push_rect(out, x1 - bw, y0, x1, y1, [0.24, 0.0, 0.78, 0.72]);
    push_rect(
        out,
        x0 + bw,
        y0 + bh,
        x1 - bw,
        y1 - bh,
        [0.06, 0.0, 0.08, 0.94],
    );

    for (idx, line) in lines.iter().enumerate() {
        let ly = y1 - pad_y - (idx as f32 + 0.5) * line_h;
        crate::font::draw_text_fitted_left(
            out,
            line,
            x0 + pad_x,
            ly,
            max_line_w,
            px_h,
            safe_aspect,
            [0.98, 0.98, 0.98, 1.0],
        );
    }
}

#[cfg(test)]
mod command_suggestion_ui_tests {
    use super::{
        apply_chat_suggestion, build_local_command_and_player_suggestions,
        compute_inline_ghost_suffix,
    };

    #[test]
    fn slash_command_and_player_name_suggestions_work() {
        let roots = vec!["tp".to_owned(), "time".to_owned(), "gamemode".to_owned()];
        let players = vec!["Alice".to_owned(), "Alex".to_owned(), "Bob".to_owned()];

        let root_all = build_local_command_and_player_suggestions("/", &roots, &players, false);
        assert!(root_all.contains(&"tp".to_owned()));
        assert!(root_all.contains(&"gamemode".to_owned()));

        let root_t = build_local_command_and_player_suggestions("/t", &roots, &players, false);
        assert_eq!(root_t, vec!["time".to_owned(), "tp".to_owned()]);
        assert_eq!(apply_chat_suggestion("/t", "tp"), "/tp");

        let arg_al = build_local_command_and_player_suggestions("/tp al", &roots, &players, false);
        assert_eq!(arg_al, vec!["Alex".to_owned(), "Alice".to_owned()]);
        assert_eq!(apply_chat_suggestion("/tp al", "Alice"), "/tp Alice");
        assert_eq!(
            compute_inline_ghost_suffix("/tp al", &arg_al, 1),
            Some("ice".to_owned())
        );

        let plain_b = build_local_command_and_player_suggestions("hi b", &roots, &players, false);
        assert_eq!(plain_b, vec!["Bob".to_owned()]);
        assert_eq!(apply_chat_suggestion("hi b", "Bob"), "hi Bob");
    }
}
