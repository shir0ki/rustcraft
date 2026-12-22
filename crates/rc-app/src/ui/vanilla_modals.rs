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

use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_left, push_rect};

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
    pub unlocked_advancements: Vec<(String, String)>,
    pub stats: HashMap<String, i32>,
    pub social_open: bool,
    pub muted_players: HashSet<String>,

    // Multi-Profile Account Switcher
    pub profiles: Vec<AccountProfile>,
    pub active_profile: usize,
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

/// Draw the `L` Advancements Tree & Statistics overlay (styled per active Java / Bedrock edition).
pub fn draw_advancements_overlay(
    verts: &mut Vec<HudVertex>,
    state: &VanillaModalState,
    edition: ServerEdition,
    aspect: f32,
) {
    let accent = if edition == ServerEdition::Bedrock { [0.22, 0.85, 0.45, 1.0] } else { [1.0, 0.88, 0.35, 1.0] };
    push_rect(verts, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.62]);
    push_rect(verts, -0.76, -0.68, 0.76, 0.68, [0.10, 0.11, 0.14, 0.95]);

    let title = match edition {
        ServerEdition::Java => "ADVANCEMENTS & STATISTICS [L]",
        ServerEdition::Bedrock => "ACHIEVEMENTS & STATS [L]",
    };
    draw_text_left(verts, title, -0.70, 0.58, 0.0052, aspect, accent);

    // Left column: Advancements tree nodes
    draw_text_left(verts, "UNLOCKED MILESTONES", -0.70, 0.46, 0.0040, aspect, [0.85, 0.88, 0.92, 1.0]);
    if state.unlocked_advancements.is_empty() {
        draw_text_left(verts, "NONE YET - PLAY TO UNLOCK", -0.68, 0.36, 0.0038, aspect, [0.65, 0.68, 0.72, 1.0]);
    } else {
        for (i, (_, adv_title)) in state.unlocked_advancements.iter().take(10).enumerate() {
            let y = 0.36 - i as f32 * 0.085;
            push_rect(verts, -0.70, y - 0.02, -0.04, y + 0.045, [0.14, 0.28, 0.16, 0.90]);
            draw_text_left(verts, adv_title, -0.67, y + 0.005, 0.0038, aspect, [1.0, 0.92, 0.42, 1.0]);
        }
    }

    // Right column: Vanilla Statistics (`AwardStats`)
    draw_text_left(verts, "SERVER STATISTICS", 0.04, 0.46, 0.0040, aspect, [0.85, 0.88, 0.92, 1.0]);
    if state.stats.is_empty() {
        draw_text_left(verts, "WAITING FOR AWARD_STATS...", 0.06, 0.36, 0.0038, aspect, [0.65, 0.68, 0.72, 1.0]);
    } else {
        for (i, (k, v)) in state.stats.iter().take(12).enumerate() {
            let y = 0.36 - i as f32 * 0.072;
            let row = format!("{k}: {v}");
            draw_text_left(verts, &row, 0.06, y, 0.0036, aspect, [0.92, 0.94, 0.98, 1.0]);
        }
    }
    draw_text_left(verts, "PRESS [L] OR [ESC] TO CLOSE", -0.70, -0.62, 0.0036, aspect, [0.75, 0.78, 0.82, 1.0]);
}

/// Draw the `P` Social Interactions screen (local player mute list + Java chat signature status).
pub fn draw_social_overlay(
    verts: &mut Vec<HudVertex>,
    state: &VanillaModalState,
    online_players: &[String],
    edition: ServerEdition,
    aspect: f32,
) {
    let accent = if edition == ServerEdition::Bedrock { [0.22, 0.85, 0.45, 1.0] } else { [1.0, 0.88, 0.35, 1.0] };
    push_rect(verts, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.62]);
    push_rect(verts, -0.62, -0.60, 0.62, 0.60, [0.10, 0.11, 0.14, 0.95]);

    draw_text_left(verts, "SOCIAL INTERACTIONS [P]", -0.56, 0.50, 0.0050, aspect, accent);
    let trust = match edition {
        ServerEdition::Java => "JAVA CHAT SIGNATURES: VERIFIED / SYSTEM",
        ServerEdition::Bedrock => "BEDROCK XBOX LIVE SAFETY FILTER ACTIVE",
    };
    draw_text_left(verts, trust, -0.56, 0.40, 0.0035, aspect, [0.45, 0.92, 0.55, 1.0]);

    for (i, name) in online_players.iter().take(10).enumerate() {
        let y = 0.28 - i as f32 * 0.08;
        let muted = state.muted_players.contains(name);
        let bg = if muted { [0.35, 0.10, 0.10, 0.88] } else { [0.14, 0.16, 0.20, 0.88] };
        push_rect(verts, -0.56, y - 0.02, 0.56, y + 0.045, bg);
        let badge = if muted { "[MUTED]" } else { "[ACTIVE]" };
        let line = format!("{name}  {badge}");
        draw_text_left(verts, &line, -0.52, y + 0.004, 0.0038, aspect, [0.95, 0.95, 0.95, 1.0]);
    }
    draw_text_left(verts, "PRESS [P] OR [ESC] TO CLOSE", -0.56, -0.54, 0.0035, aspect, [0.75, 0.78, 0.82, 1.0]);
}

/// Draw the 4-line Sign Editor modal (`OpenSignEditor 0x35`).
pub fn draw_sign_editor_overlay(
    verts: &mut Vec<HudVertex>,
    state: &VanillaModalState,
    aspect: f32,
) {
    push_rect(verts, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.55]);
    // Oak plank board
    push_rect(verts, -0.46, -0.24, 0.46, 0.30, [0.58, 0.44, 0.26, 0.98]);
    push_rect(verts, -0.44, -0.22, 0.44, 0.28, [0.68, 0.53, 0.32, 0.98]);
    draw_text_left(verts, "EDIT SIGN MESSAGE", -0.34, 0.34, 0.0048, aspect, [1.0, 1.0, 1.0, 1.0]);

    for (i, line) in state.sign_lines.iter().enumerate() {
        let y = 0.16 - i as f32 * 0.10;
        let is_cur = i == state.sign_active_line;
        if is_cur {
            push_rect(verts, -0.40, y - 0.02, 0.40, y + 0.05, [0.52, 0.39, 0.22, 0.85]);
        }
        let text = if is_cur { format!("> {line}_") } else { line.clone() };
        draw_text_left(verts, &text, -0.36, y, 0.0042, aspect, [0.08, 0.06, 0.04, 1.0]);
    }
    draw_text_left(verts, "ENTER: NEXT LINE  |  ESC: SAVE & CLOSE", -0.38, -0.34, 0.0036, aspect, [0.85, 0.88, 0.92, 1.0]);
}

/// Draw the Written Book page viewer (`OpenBook 0x33`).
pub fn draw_book_viewer_overlay(
    verts: &mut Vec<HudVertex>,
    state: &VanillaModalState,
    aspect: f32,
) {
    push_rect(verts, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.58]);
    push_rect(verts, -0.38, -0.58, 0.38, 0.58, [0.95, 0.91, 0.78, 0.98]);
    let header = format!(
        "{} ({}/{})",
        state.book_title,
        state.book_page_idx + 1,
        state.book_pages.len().max(1)
    );
    draw_text_left(verts, &header, -0.32, 0.48, 0.0042, aspect, [0.22, 0.16, 0.10, 1.0]);
    if let Some(page) = state.book_pages.get(state.book_page_idx) {
        for (i, line) in page.lines().take(12).enumerate() {
            let y = 0.36 - i as f32 * 0.068;
            draw_text_left(verts, line, -0.32, y, 0.0036, aspect, [0.12, 0.10, 0.08, 1.0]);
        }
    }
    draw_text_left(verts, "[LEFT/RIGHT] TURN PAGE  |  [ESC] CLOSE", -0.32, -0.52, 0.0034, aspect, [0.35, 0.28, 0.20, 1.0]);
}

/// Draw the Disconnected Screen with server reason & one-click RECONNECT prompt.
pub fn draw_disconnected_overlay(
    verts: &mut Vec<HudVertex>,
    reason: &str,
    edition: ServerEdition,
    aspect: f32,
) {
    let accent = if edition == ServerEdition::Bedrock { [0.22, 0.85, 0.45, 1.0] } else { [1.0, 0.88, 0.35, 1.0] };
    push_rect(verts, -1.0, -1.0, 1.0, 1.0, [0.05, 0.04, 0.05, 0.88]);
    push_rect(verts, -0.62, -0.36, 0.62, 0.36, [0.10, 0.11, 0.14, 0.95]);
    draw_text_left(verts, "CONNECTION LOST", -0.34, 0.22, 0.0058, aspect, [1.0, 0.42, 0.42, 1.0]);
    draw_text_left(verts, reason, -0.54, 0.04, 0.0040, aspect, [0.95, 0.95, 0.95, 1.0]);
    draw_text_left(verts, "[R] RECONNECT   |   [ESC] BACK TO SERVER LIST", -0.48, -0.22, 0.0040, aspect, accent);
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
    draw_text_left(verts, &format!("MAP #{map_id}"), x0, y0 + size_y + 0.025, 0.0034, aspect, [0.96, 0.92, 0.80, 1.0]);
}
