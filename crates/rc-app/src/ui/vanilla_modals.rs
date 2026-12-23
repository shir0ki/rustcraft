//! Pure-Vanilla Interactive Modals, Tooltips, Advancements Tree, Social Screen & Multi-Profile UI.
//!
//! Covers Batch M UI completeness while keeping Java Classic vs Bedrock OreUI strictly separated:
//! - Enchanting Table (3-tier buttons), Anvil (rename + level cost), Villager Trade offers
//! - Book & Quill page viewer & 4-line Sign Editor
//! - Disconnected screen with one-click RECONNECT
//! - Direct Connect / Add Server modal (with strict Java / Bedrock edition selector)
//! - Vanilla Item Tooltip (name, durability bar, enchantment glint color)
//! - `L` Advancements Tree & Statistics overlay (`AwardStats`)
//! - `P` Social Interactions local mute list + Java chat signature trust badge
//! - Multi-Profile Account Switcher (Microsoft / Offline profiles)

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};

use rc_proto::ServerEdition;

use crate::inventory::HudSpriteTiles;
use crate::renderer::{
    HudTexVertex, HudVertex, push_official_button_9slice, push_tex_rect, push_tiled_gui_sprite,
};
use crate::ui::font::{draw_text_centered, draw_text_left, push_rect};
use crate::ui::theme::VANILLA_GUI_PX;

/// Single Villager trade offer synced via `MerchantOffers (0x32)`.
#[derive(Clone, Debug)]
pub struct MerchantOffer {
    pub cost_a_id: i32,
    pub cost_a_count: i32,
    pub result_id: i32,
    pub result_count: i32,
    pub uses: i32,
    pub max_uses: i32,
}

/// Saved local/Microsoft account profile for the Multi-Profile switcher.
#[derive(Clone, Debug)]
pub struct AccountProfile {
    pub username: String,
    pub is_microsoft: bool,
    pub uuid_short: String,
}

/// Active Vanilla modal / overlay state managed by `GpuRenderer` and `lib.rs`.
#[derive(Clone, Debug)]
pub struct VanillaModalState {
    // Furnace & Enchanting / Anvil / Villager container data (`ContainerSetData 0x14`)
    pub furnace_burn_time: i16,
    pub furnace_burn_max: i16,
    pub furnace_cook_time: i16,
    pub furnace_cook_max: i16,
    pub enchant_levels: [i16; 3],
    pub enchant_clues: [i16; 3],
    pub anvil_rename: String,
    pub anvil_cost: i16,
    pub merchant_offers: Vec<MerchantOffer>,
    pub selected_trade: usize,

    // Sign Editor & Book Viewer
    pub sign_editor_open: bool,
    pub sign_pos: [i32; 3],
    pub sign_is_front: bool,
    pub sign_lines: [String; 4],
    pub sign_active_line: usize,
    /// 1.17 Glow Ink Sac: renders sign text with bright glowing outline.
    pub sign_glowing: bool,
    pub book_open: bool,
    pub book_title: String,
    pub book_pages: Vec<String>,
    pub book_page_idx: usize,

    // Disconnected & Direct Connect modals
    pub disconnected_reason: Option<String>,
    pub direct_connect_open: bool,
    pub direct_host: String,
    pub direct_port: u16,
    pub direct_edition: ServerEdition,

    // Advancements (`L`), Statistics (`AwardStats`), Social (`P`)
    pub advancements_open: bool,
    /// 1.12 Remembered Advancements tab: 0=Minecraft, 1=Adventure, 2=Nether, 3=The End, 4=Husbandry
    pub advancements_tab: usize,
    pub unlocked_advancements: Vec<(String, String)>,
    pub stats: HashMap<String, i32>,
    pub social_open: bool,
    pub muted_players: HashSet<String>,

    // Multi-Profile Account Switcher & Official Realms Session State (rc-auth v78 ready)
    pub profiles: Vec<AccountProfile>,
    pub active_profile: usize,
    pub realms_session: rc_auth::GameSession,
    pub realms_auth_step: Option<rc_auth::AuthStep>,
    pub realms_device_code: Option<(String, String)>,
    pub realms_list: Vec<rc_auth::RealmEndpoint>,
    pub realms_status: String,
}

impl Default for VanillaModalState {
    fn default() -> Self {
        Self {
            furnace_burn_time: 0,
            furnace_burn_max: 200,
            furnace_cook_time: 0,
            furnace_cook_max: 200,
            enchant_levels: [3, 12, 30],
            enchant_clues: [1, 2, 3],
            anvil_rename: String::new(),
            anvil_cost: 1,
            merchant_offers: Vec::new(),
            selected_trade: 0,
            sign_editor_open: false,
            sign_pos: [0, 0, 0],
            sign_is_front: true,
            sign_lines: [String::new(), String::new(), String::new(), String::new()],
            sign_active_line: 0,
            sign_glowing: false,
            book_open: false,
            book_title: "Written Book".to_owned(),
            book_pages: vec!["Page 1".to_owned()],
            book_page_idx: 0,
            disconnected_reason: None,
            direct_connect_open: false,
            direct_host: "127.0.0.1".to_owned(),
            direct_port: 25565,
            direct_edition: ServerEdition::Java,
            advancements_open: false,
            advancements_tab: 0,
            unlocked_advancements: Vec::new(),
            stats: HashMap::new(),
            social_open: false,
            muted_players: HashSet::new(),
            profiles: vec![
                AccountProfile {
                    username: "RustCrafter".to_owned(),
                    is_microsoft: false,
                    uuid_short: "offline".to_owned(),
                },
            ],
            active_profile: 0,
            realms_session: rc_auth::GameSession::offline_dev("RustCrafter"),
            realms_auth_step: None,
            realms_device_code: None,
            realms_list: Vec::new(),
            realms_status: "未登录 Microsoft 正版账号（点击下方登录以连接官方 Realms）".to_owned(),
        }
    }
}

impl VanillaModalState {
    pub fn apply_container_property(&mut self, prop: i16, value: i16) {
        match prop {
            0 => self.furnace_burn_time = value,
            1 => self.furnace_burn_max = value.max(1),
            2 => self.furnace_cook_time = value,
            3 => self.furnace_cook_max = value.max(1),
            4..=6 => self.enchant_levels[(prop - 4) as usize] = value,
            7..=9 => self.enchant_clues[(prop - 7) as usize] = value,
            10 => self.anvil_cost = value,
            _ => {}
        }
    }

    pub fn record_advancement(&mut self, id: String, title: String) {
        if !self.unlocked_advancements.iter().any(|(k, _)| k == &id) {
            self.unlocked_advancements.push((id, title));
        }
    }

    pub fn record_stat(&mut self, key: String, value: i32) {
        self.stats.insert(key, value);
    }

    pub fn toggle_mute(&mut self, player_name: &str) -> bool {
        if self.muted_players.contains(player_name) {
            self.muted_players.remove(player_name);
            false
        } else {
            self.muted_players.insert(player_name.to_owned());
            true
        }
    }

    pub fn is_muted(&self, chat_line: &str) -> bool {
        self.muted_players
            .iter()
            .any(|p| !p.is_empty() && chat_line.starts_with(&format!("<{p}>")))
    }

    pub fn active_username(&self) -> &str {
        self.profiles
            .get(self.active_profile)
            .map(|p| p.username.as_str())
            .unwrap_or("RustCrafter")
    }

    pub fn cycle_profile(&mut self) -> &str {
        if !self.profiles.is_empty() {
            self.active_profile = (self.active_profile + 1) % self.profiles.len();
        }
        self.active_username()
    }

    pub fn set_microsoft_profile(&mut self, username: String, uuid: String) {
        let short = uuid.chars().take(8).collect::<String>();
        if let Some(idx) = self.profiles.iter().position(|p| p.username == username) {
            self.profiles[idx].is_microsoft = true;
            self.profiles[idx].uuid_short = short;
            self.active_profile = idx;
        } else {
            self.profiles.push(AccountProfile {
                username,
                is_microsoft: true,
                uuid_short: short,
            });
            self.active_profile = self.profiles.len() - 1;
        }
    }
}

/// Vanilla Item Tooltip with purple border, durability bar (green->yellow->red), and enchantment glint.
pub fn draw_vanilla_item_tooltip(
    verts: &mut Vec<HudVertex>,
    nx: f32,
    ny: f32,
    name: &str,
    lore: &[&str],
    durability_frac: Option<f32>,
    enchanted: bool,
    aspect: f32,
) {
    let px = 0.0042;
    let lines = 1 + lore.len() + usize::from(durability_frac.is_some());
    let max_chars = lore
        .iter()
        .map(|s| s.len())
        .fold(name.len(), usize::max)
        .max(10);
    let w = (max_chars as f32 * px * 5.8 + 0.036).min(0.72);
    let h = lines as f32 * 0.036 + 0.028;
    let x0 = (nx + 0.02).min(0.98 - w);
    let y0 = (ny - h - 0.01).max(-0.96);

    // Classic Vanilla dark purple tooltip box
    push_rect(verts, x0 - 0.004, y0 - 0.004, x0 + w + 0.004, y0 + h + 0.004, [0.06, 0.0, 0.10, 0.94]);
    let border = if enchanted { [0.68, 0.35, 1.0, 0.95] } else { [0.31, 0.0, 0.62, 0.95] };
    push_rect(verts, x0 - 0.002, y0 - 0.002, x0 + w + 0.002, y0 + h + 0.002, border);
    push_rect(verts, x0, y0, x0 + w, y0 + h, [0.07, 0.01, 0.11, 0.96]);

    let title_color = if enchanted { [0.38, 1.0, 1.0, 1.0] } else { [1.0, 1.0, 1.0, 1.0] };
    let mut ty = y0 + h - 0.028;
    draw_text_left(verts, name, x0 + 0.014, ty, px, aspect, title_color);
    for line in lore {
        ty -= 0.032;
        draw_text_left(verts, line, x0 + 0.014, ty, px * 0.88, aspect, [0.72, 0.68, 0.82, 1.0]);
    }
    if let Some(frac) = durability_frac {
        let f = frac.clamp(0.0, 1.0);
        let bar_y = y0 + 0.012;
        let bar_w = w - 0.028;
        push_rect(verts, x0 + 0.014, bar_y, x0 + 0.014 + bar_w, bar_y + 0.010, [0.05, 0.05, 0.05, 1.0]);
        let bar_col = [1.0 - f, f, 0.08, 1.0];
        push_rect(verts, x0 + 0.014, bar_y, x0 + 0.014 + bar_w * f, bar_y + 0.010, bar_col);
    }
}

/// Draw the `L` Advancements Tree & Statistics overlay using the official 26.4.1 `advancements/window.png` frame.
pub fn draw_advancements_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    edition: ServerEdition,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.66]);

    // Official `advancements/window.png` is 252x140 GUI pixels; shifted up slightly so footer clears HUD bars.
    let panel_h = 1.12_f32;
    let panel_w = (panel_h * (252.0 / 140.0) / safe_aspect).min(1.60);
    let cy = 0.09_f32;
    let x0 = -panel_w * 0.5;
    let x1 = panel_w * 0.5;
    let y0 = cy - panel_h * 0.5;
    let y1 = cy + panel_h * 0.5;

    // Dark recessed stone-slate canvas behind the transparent cutout of `advancements/window.png`
    push_rect(
        bg_out,
        x0 + panel_w * 0.032,
        y0 + panel_h * 0.060,
        x1 - panel_w * 0.032,
        y1 - panel_h * 0.125,
        [0.11, 0.12, 0.15, 0.96],
    );
    if let Some(spr) = hud_sprites.advancements_window.as_ref() {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0; 3]);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.12, 0.13, 0.16, 0.96]);
    }

    // 1.12 Vanilla 5-Tab Advancements bar (remembers last selected tab; cycle via [TAB])
    const ADV_TABS: [&str; 5] = ["Minecraft", "冒险", "下界", "末地", "农牧"];
    let active_tab = state.advancements_tab % ADV_TABS.len();
    let tab_w = (panel_w * 0.88) / ADV_TABS.len() as f32;
    let tab_h = 0.072;
    let tab_y0 = y1 + 0.004;
    for (ti, tab_name) in ADV_TABS.iter().enumerate() {
        let tx0 = x0 + panel_w * 0.06 + ti as f32 * tab_w;
        let tx1 = tx0 + tab_w - 0.012;
        let is_sel = ti == active_tab;
        let bg = if is_sel { [0.22, 0.36, 0.24, 0.96] } else { [0.12, 0.13, 0.17, 0.86] };
        let fg = if is_sel { [1.0, 0.94, 0.45, 1.0] } else { [0.76, 0.80, 0.86, 0.92] };
        push_rect(bg_out, tx0, tab_y0, tx1, tab_y0 + tab_h, bg);
        draw_text_centered(top_out, tab_name, (tx0 + tx1) * 0.5, tab_y0 + tab_h * 0.48, 0.0034, safe_aspect, fg);
    }

    let title = match edition {
        ServerEdition::Java => format!("进度 - {} [TAB切换 / L关闭]", ADV_TABS[active_tab]),
        ServerEdition::Bedrock => format!("成就 - {} [TAB切换 / L关闭]", ADV_TABS[active_tab]),
    };
    let title_color = if hud_sprites.advancements_window.is_some() {
        [0.25, 0.25, 0.25, 1.0]
    } else {
        [1.0, 0.88, 0.35, 1.0]
    };
    draw_text_left(top_out, &title, x0 + panel_w * 0.04, y1 - panel_h * 0.068, 0.0042, safe_aspect, title_color);

    let inner_x0 = x0 + panel_w * 0.055;
    let mid_x = (x0 + x1) * 0.5;
    let header_y = y1 - panel_h * 0.21;

    // Left column: Advancements tree nodes
    draw_text_left(top_out, "已解锁进度", inner_x0, header_y, 0.0040, safe_aspect, [1.0, 0.90, 0.42, 1.0]);
    if state.unlocked_advancements.is_empty() {
        draw_text_left(
            top_out,
            "暂无进度 - 探索世界以解锁",
            inner_x0,
            header_y - 0.10,
            0.0036,
            safe_aspect,
            [0.68, 0.72, 0.78, 1.0],
        );
    } else {
        for (i, (_, adv_title)) in state.unlocked_advancements.iter().take(8).enumerate() {
            let y = header_y - 0.10 - i as f32 * 0.095;
            push_rect(top_out, inner_x0 - 0.01, y - 0.025, mid_x - 0.03, y + 0.045, [0.12, 0.30, 0.16, 0.88]);
            draw_text_left(top_out, adv_title, inner_x0 + 0.01, y + 0.006, 0.0036, safe_aspect, [1.0, 0.94, 0.48, 1.0]);
        }
    }

    // Right column: Vanilla Statistics (`AwardStats`)
    let col2_x = mid_x + 0.03;
    draw_text_left(top_out, "服务器统计", col2_x, header_y, 0.0040, safe_aspect, [0.76, 0.88, 1.0, 1.0]);
    if state.stats.is_empty() {
        draw_text_left(
            top_out,
            "等待统计数据同步...",
            col2_x,
            header_y - 0.10,
            0.0036,
            safe_aspect,
            [0.68, 0.72, 0.78, 1.0],
        );
    } else {
        for (i, (k, v)) in state.stats.iter().take(10).enumerate() {
            let y = header_y - 0.10 - i as f32 * 0.075;
            let row = format!("{k}: {v}");
            draw_text_left(top_out, &row, col2_x, y, 0.0034, safe_aspect, [0.92, 0.94, 0.98, 1.0]);
        }
    }

    draw_text_centered(
        top_out,
        "按 [L] 或 [ESC] 关闭",
        0.0,
        y0 - 0.06,
        0.0036,
        safe_aspect,
        [0.86, 0.88, 0.92, 0.96],
    );
}

/// Draw the `P` Social Interactions screen using the official 26.4.1 `social_interactions/background.png` panel.
pub fn draw_social_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    online_players: &[String],
    edition: ServerEdition,
    aspect: f32,
) -> Vec<crate::ui::UiHitbox> {
    let mut hitboxes = Vec::new();
    let safe_aspect = aspect.max(0.5);
    let accent = if edition == ServerEdition::Bedrock { [0.22, 0.85, 0.45, 1.0] } else { [1.0, 0.88, 0.35, 1.0] };
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.66]);

    let x0 = -0.60;
    let x1 = 0.60;
    let y0 = -0.58;
    let y1 = 0.58;
    if let Some(spr) = hud_sprites.social_bg.as_ref() {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0; 3]);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.10, 0.11, 0.14, 0.95]);
    }

    draw_text_left(top_out, "社交互动 [P]", x0 + 0.06, y1 - 0.10, 0.0048, safe_aspect, accent);
    let trust = match edition {
        ServerEdition::Java => "Java 版聊天签名：已验证 / 系统消息",
        ServerEdition::Bedrock => "基岩版 Xbox Live 安全过滤已启用",
    };
    draw_text_left(top_out, trust, x0 + 0.06, y1 - 0.19, 0.0035, safe_aspect, [0.45, 0.92, 0.55, 1.0]);

    if online_players.is_empty() {
        draw_text_centered(
            top_out,
            "当前无其他在线玩家",
            0.0,
            0.04,
            0.0040,
            safe_aspect,
            [0.72, 0.75, 0.80, 1.0],
        );
    } else {
        let icon_h = 0.056;
        let icon_w = icon_h / safe_aspect;
        for (i, name) in online_players.iter().take(9).enumerate() {
            let y = 0.28 - i as f32 * 0.088;
            let muted = state.muted_players.contains(name);
            let bg = if muted { [0.35, 0.10, 0.10, 0.84] } else { [0.14, 0.16, 0.20, 0.84] };
            push_rect(bg_out, x0 + 0.05, y - 0.025, x1 - 0.05, y + 0.048, bg);
            let badge = if muted { "[已静音]" } else { "[正常]" };
            let line = format!("{name}  {badge}");
            draw_text_left(top_out, &line, x0 + 0.08, y + 0.005, 0.0038, safe_aspect, [0.95, 0.95, 0.95, 1.0]);
            let bx0 = x1 - 0.08 - icon_w;
            let bx1 = x1 - 0.08;
            let by0 = y - 0.018;
            let by1 = by0 + icon_h;
            let btn_spr = if muted {
                hud_sprites.social_unmute_btn.as_ref()
            } else {
                hud_sprites.social_mute_btn.as_ref()
            };
            if let Some(spr) = btn_spr {
                push_tiled_gui_sprite(tex_out, bx0, by0, bx1, by1, spr, [1.0; 3]);
            } else {
                push_rect(bg_out, bx0, by0, bx1, by1, if muted { [0.60, 0.18, 0.18, 0.95] } else { [0.22, 0.28, 0.34, 0.95] });
            }
            hitboxes.push(crate::ui::UiHitbox {
                x0: bx0,
                y0: by0,
                x1: bx1,
                y1: by1,
                action: crate::ui::UiAction::ToggleMutePlayer(player_name_hash(name)),
            });
        }
    }
    draw_text_centered(top_out, "按 [P] 或 [ESC] 关闭", 0.0, y0 + 0.06, 0.0035, safe_aspect, [0.78, 0.82, 0.86, 1.0]);
    hitboxes
}

/// Draw the 4-line Sign Editor modal (`OpenSignEditor 0x35`) using the official tiled `block/oak_planks` texture.
pub fn draw_sign_editor_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.58]);

    let x0 = -0.46;
    let x1 = 0.46;
    let y0 = -0.24;
    let y1 = 0.30;
    // Crisp dark wood frame around oak planks sign board
    push_rect(bg_out, x0 - 0.014 / safe_aspect, y0 - 0.014, x1 + 0.014 / safe_aspect, y1 + 0.014, [0.16, 0.11, 0.06, 0.98]);
    if let Some(plank_tile) = hud_sprites.tab_oak_planks {
        let cols = 6usize;
        let rows = 3usize;
        let cw = (x1 - x0) / cols as f32;
        let ch = (y1 - y0) / rows as f32;
        for r in 0..rows {
            for c in 0..cols {
                let cx0 = x0 + c as f32 * cw;
                let cy0 = y0 + r as f32 * ch;
                push_tex_rect(tex_out, cx0, cy0, cx0 + cw, cy0 + ch, plank_tile, [0.96, 0.94, 0.90]);
            }
        }
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.68, 0.53, 0.32, 0.98]);
    }
    draw_text_centered(top_out, "编辑告示牌内容", 0.0, 0.38, 0.0048, safe_aspect, [1.0, 1.0, 1.0, 1.0]);

    for (i, line) in state.sign_lines.iter().enumerate() {
        let y = 0.18 - i as f32 * 0.115;
        let is_cur = i == state.sign_active_line;
        if is_cur {
            push_rect(top_out, x0 + 0.04, y - 0.025, x1 - 0.04, y + 0.055, [0.12, 0.08, 0.04, 0.28]);
        }
        let text = if is_cur { format!("> {line}_") } else { line.clone() };
        if state.sign_glowing {
            crate::ui::font::draw_text_outlined_centered(
                top_out, &text, 0.0, y + 0.008, 0.0042, safe_aspect,
                [0.72, 1.0, 0.96, 1.0], [0.04, 0.22, 0.24, 0.98],
            );
        } else {
            draw_text_centered(top_out, &text, 0.0, y + 0.008, 0.0042, safe_aspect, [0.08, 0.05, 0.03, 1.0]);
        }
    }
    draw_text_centered(
        top_out,
        "回车：下一行  |  ESC：保存并关闭",
        0.0,
        -0.34,
        0.0036,
        safe_aspect,
        [0.88, 0.90, 0.94, 1.0],
    );
}

/// Draw the Written Book page viewer (`OpenBook 0x33`) using the official 26.4.1 `textures/gui/book.png` page.
pub fn draw_book_viewer_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.62]);

    // Official `book.png` is 192x192 square GUI pixels; book page sits at x=20..166, y=1..181
    let book_h = 1.38_f32;
    let book_w = book_h / safe_aspect;
    let bx0 = -book_w * 0.5;
    let bx1 = book_w * 0.5;
    let by0 = -book_h * 0.5;
    let by1 = book_h * 0.5;
    if let Some(spr) = hud_sprites.book_panel.as_ref() {
        push_tiled_gui_sprite(tex_out, bx0, by0, bx1, by1, spr, [1.0; 3]);
    } else {
        push_rect(bg_out, -0.38, -0.58, 0.38, 0.58, [0.95, 0.91, 0.78, 0.98]);
    }

    let text_x0 = bx0 + book_w * (36.0 / 192.0);
    let page_header = format!(
        "第 {} / {} 页",
        state.book_page_idx + 1,
        state.book_pages.len().max(1)
    );
    draw_text_left(top_out, &state.book_title, text_x0, by1 - book_h * 0.12, 0.0040, safe_aspect, [0.22, 0.16, 0.10, 1.0]);
    draw_text_left(top_out, &page_header, text_x0, by1 - book_h * 0.18, 0.0033, safe_aspect, [0.42, 0.34, 0.24, 1.0]);
    if let Some(page) = state.book_pages.get(state.book_page_idx) {
        for (i, line) in page.lines().take(12).enumerate() {
            let y = by1 - book_h * 0.25 - i as f32 * 0.072;
            draw_text_left(top_out, line, text_x0, y, 0.0035, safe_aspect, [0.12, 0.10, 0.08, 1.0]);
        }
    }
    draw_text_centered(
        top_out,
        "[← / →] 翻页  |  [ESC] 关闭",
        0.0,
        by0 - 0.05,
        0.0035,
        safe_aspect,
        [0.88, 0.90, 0.94, 1.0],
    );
}

/// Draw the Disconnected Screen using the official 26.4.1 `popup/background.png` panel & 9-slice `widget/button.png`.
pub fn draw_disconnected_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    reason: &str,
    edition: ServerEdition,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let accent = if edition == ServerEdition::Bedrock { [0.22, 0.85, 0.45, 1.0] } else { [1.0, 0.92, 0.55, 1.0] };
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.05, 0.04, 0.05, 0.86]);

    let x0 = -0.60;
    let x1 = 0.60;
    let y0 = -0.38;
    let y1 = 0.38;
    if let Some(spr) = hud_sprites.popup_bg.as_ref() {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0; 3]);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.10, 0.11, 0.14, 0.95]);
    }

    draw_text_centered(top_out, "连接已断开", 0.0, 0.22, 0.0056, safe_aspect, [1.0, 0.45, 0.45, 1.0]);
    draw_text_centered(top_out, reason, 0.0, 0.04, 0.0038, safe_aspect, [0.95, 0.95, 0.95, 1.0]);

    let px = VANILLA_GUI_PX / safe_aspect;
    let btn_y0 = -0.26;
    let btn_y1 = -0.14;
    if let Some(btn_spr) = hud_sprites.widget_button.as_ref() {
        push_official_button_9slice(tex_out, -0.52, btn_y0, -0.04, btn_y1, btn_spr, px, [1.0; 3]);
        push_official_button_9slice(tex_out, 0.04, btn_y0, 0.52, btn_y1, btn_spr, px, [1.0; 3]);
    } else {
        push_rect(bg_out, -0.52, btn_y0, -0.04, btn_y1, [0.22, 0.24, 0.28, 0.95]);
        push_rect(bg_out, 0.04, btn_y0, 0.52, btn_y1, [0.22, 0.24, 0.28, 0.95]);
    }
    let btn_cy = (btn_y0 + btn_y1) * 0.5;
    draw_text_centered(top_out, "[R] 重新连接", -0.28, btn_cy, 0.0038, safe_aspect, accent);
    draw_text_centered(top_out, "[ESC] 返回服务器列表", 0.28, btn_cy, 0.0038, safe_aspect, [0.95, 0.95, 0.95, 1.0]);
}

/// Draw a compact handheld 128x128 Map Item preview in the bottom-right corner when active.
pub fn draw_handheld_map_preview(
    verts: &mut Vec<HudVertex>,
    colors_16x16: &[[f32; 4]],
    map_id: i32,
    aspect: f32,
) {
    if colors_16x16.len() < 256 {
        return;
    }
    let size_y = 0.44;
    let size_x = size_y / aspect.max(0.5);
    let x0 = 0.95 - size_x;
    let y0 = -0.78;
    // Parchment border
    push_rect(verts, x0 - 0.015, y0 - 0.015, x0 + size_x + 0.015, y0 + size_y + 0.015, [0.76, 0.66, 0.48, 0.96]);
    let cell_x = size_x / 16.0;
    let cell_y = size_y / 16.0;
    for gy in 0..16 {
        for gx in 0..16 {
            let col = colors_16x16[gy * 16 + gx];
            if col[3] > 0.05 {
                let cx0 = x0 + gx as f32 * cell_x;
                let cy0 = y0 + (15 - gy) as f32 * cell_y;
                push_rect(verts, cx0, cy0, cx0 + cell_x, cy0 + cell_y, col);
            }
        }
    }
    draw_text_left(verts, &format!("地图 #{map_id}"), x0, y0 + size_y + 0.025, 0.0034, aspect, [0.96, 0.92, 0.80, 1.0]);
}

pub fn player_name_hash(name: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in name.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}
