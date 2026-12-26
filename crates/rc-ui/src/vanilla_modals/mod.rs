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


pub use rc_platform::WorldGameMode;

use std::collections::{HashMap, HashSet};

use rc_proto::ServerEdition;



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

/// N28 (v197): Pending server resource pack confirmation prompt.
#[derive(Clone, Debug)]
pub struct ResourcePackPromptState {
    pub uuid: [u8; 16],
    pub url: String,
    pub hash: String,
    pub forced: bool,
    pub prompt: Option<String>,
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

    // Sign Editor & Book Viewer (N25 v194)
    pub sign_editor_open: bool,
    pub sign_pos: [i32; 3],
    pub sign_is_front: bool,
    pub sign_wood_type: String,
    pub sign_lines: [String; 4],
    pub sign_active_line: usize,
    /// 1.17 Glow Ink Sac: renders sign text with bright glowing outline.
    pub sign_glowing: bool,
    pub book_open: bool,
    pub book_title: String,
    pub book_pages: Vec<String>,
    pub book_page_idx: usize,
    pub book_editable: bool,
    pub book_signing: bool,
    pub book_slot: i32,
    pub book_lectern_window_id: Option<i32>,
    // Server Links modal (N27 v196)
    pub server_links_open: bool,
    pub server_links: Vec<(String, String)>,
    // Server Resource Pack confirmation prompt (N28 v197)
    pub resource_pack_prompt: Option<ResourcePackPromptState>,

    // Disconnected & Direct Connect modals (N29 v198)
    pub disconnected_reason: Option<String>,
    pub disconnected_spans: Option<Vec<rc_proto::text_component::StyledTextSpan>>,
    pub direct_connect_open: bool,
    pub direct_host: String,
    pub direct_port: u16,
    pub direct_explicit_port: Option<u16>,
    pub direct_edition: ServerEdition,

    // Advancements (`L`), Statistics (`AwardStats`), Social (`P`)
    pub advancements_open: bool,
    /// 1.12 Remembered Advancements tab: 0=Minecraft, 1=Adventure, 2=Nether, 3=The End, 4=Husbandry
    pub advancements_tab: usize,
    pub unlocked_advancements: Vec<(String, String)>,
    pub stats: HashMap<String, i32>,
    pub social_open: bool,
    pub social_search: String,
    pub social_blocked_only: bool,
    pub muted_players: HashSet<String>,
    pub muted_uuids: HashSet<[u8; 16]>,
    pub social_scroll_offset: usize,

    // Multi-Profile Account Switcher & Official Realms Session State (rc-auth v78 ready)
    pub profiles: Vec<AccountProfile>,
    pub active_profile: usize,
    pub realms_session: rc_auth::GameSession,
    pub realms_auth_step: Option<rc_auth::AuthStep>,
    pub realms_device_code: Option<(String, String)>,
    pub realms_list: Vec<rc_auth::RealmEndpoint>,
    pub realms_status: String,

    // N54 (v223): First-launch visual asset setup wizard telemetry
    pub wizard_progress: f32,
    pub wizard_stage: String,
    pub wizard_detail: String,
    pub wizard_current: usize,
    pub wizard_total: usize,
    pub wizard_speed_mbps: f32,
    pub wizard_eta_secs: Option<u64>,
    pub wizard_failed: bool,
    pub wizard_error: Option<String>,
    pub wizard_proxy_open: bool,
    pub wizard_proxy_mode: String,
    pub wizard_proxy_url: String,

    // N57 (v226): Edit World screen state
    pub edit_world_folder: String,
    pub edit_world_name: String,
    pub edit_world_status: String,

    // N58 (v227): Open to LAN modal state
    pub lan_gamemode: WorldGameMode,
    pub lan_allow_cheats: bool,
    pub lan_port_preset: u16,
    pub lan_active_port: Option<u16>,

    // N59 (v228): Multi-account switcher state
    pub account_switcher_open: bool,
    pub saved_accounts: Vec<rc_auth::session::CachedAuthSession>,
    pub active_account_uuid: Option<String>,
    /// R57 (v57): Pending external URL awaiting user confirmation from chat ClickEvent::OpenUrl.
    pub pending_chat_url: Option<String>,
    /// R58 (v58): Advancements tree drag-pan offset & Statistics category/scroll state.
    pub advancements_pan: [f32; 2],
    pub advancements_dragging: bool,
    pub advancements_drag_last: (f32, f32),
    pub statistics_category: usize,
    pub statistics_scroll: usize,
    pub typed_stats: Vec<(i32, i32, i32)>,
    /// F29 (v109): Command Block & Structure Block editor modal state.
    pub cmd_block_open: bool,
    pub cmd_block_pos: [i32; 3],
    pub cmd_block_command: String,
    pub cmd_block_mode: i32,
    pub cmd_block_conditional: bool,
    pub cmd_block_always_active: bool,
    pub cmd_block_track_output: bool,
    pub cmd_block_last_output: Option<String>,
    pub struct_block_open: bool,
    pub struct_block_pos: [i32; 3],
    pub struct_block_name: String,
    pub struct_block_mode: i32,
    pub struct_block_offset: [i8; 3],
    pub struct_block_size: [i8; 3],
    pub struct_block_mirror: i32,
    pub struct_block_rotation: i32,
    pub struct_block_metadata: String,
    pub struct_block_integrity: f32,
    pub struct_block_ignore_entities: bool,
    pub struct_block_show_air: bool,
    pub struct_block_show_bounds: bool,
    pub struct_block_seed: i64,
    pub struct_block_strict: bool,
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
            sign_wood_type: "oak".to_owned(),
            sign_lines: [String::new(), String::new(), String::new(), String::new()],
            sign_active_line: 0,
            sign_glowing: false,
            book_open: false,
            book_title: "Written Book".to_owned(),
            book_pages: vec![String::new()],
            book_page_idx: 0,
            book_editable: false,
            book_signing: false,
            book_slot: 0,
            book_lectern_window_id: None,
            server_links_open: false,
            server_links: Vec::new(),
            resource_pack_prompt: None,
            disconnected_reason: None,
            disconnected_spans: None,
            direct_connect_open: false,
            direct_host: "127.0.0.1".to_owned(),
            direct_port: 25565,
            direct_explicit_port: None,
            direct_edition: ServerEdition::Java,
            advancements_open: false,
            advancements_tab: 0,
            unlocked_advancements: Vec::new(),
            stats: HashMap::new(),
            social_open: false,
            social_search: String::new(),
            social_blocked_only: false,
            muted_players: HashSet::new(),
            muted_uuids: HashSet::new(),
            social_scroll_offset: 0,
            profiles: vec![AccountProfile {
                username: "RustCrafter".to_owned(),
                is_microsoft: false,
                uuid_short: "offline".to_owned(),
            }],
            active_profile: 0,
            realms_session: rc_auth::GameSession::offline_dev("RustCrafter"),
            realms_auth_step: None,
            realms_device_code: None,
            realms_list: Vec::new(),
            realms_status: "未登录 Microsoft 正版账号（点击下方登录以连接官方 Realms）".to_owned(),
            wizard_progress: 0.0,
            wizard_stage: "正在校验 26.4.1 资源与运行时".to_owned(),
            wizard_detail: String::new(),
            wizard_current: 0,
            wizard_total: 0,
            wizard_speed_mbps: 0.0,
            wizard_eta_secs: None,
            wizard_failed: false,
            wizard_error: None,
            wizard_proxy_open: false,
            wizard_proxy_mode: "system".to_owned(),
            wizard_proxy_url: String::new(),
            edit_world_folder: String::new(),
            edit_world_name: String::new(),
            edit_world_status: String::new(),
            lan_gamemode: WorldGameMode::Survival,
            lan_allow_cheats: false,
            lan_port_preset: 0,
            lan_active_port: None,
            account_switcher_open: false,
            saved_accounts: Vec::new(),
            active_account_uuid: None,
            pending_chat_url: None,
            advancements_pan: [0.0, 0.0],
            advancements_dragging: false,
            advancements_drag_last: (0.0, 0.0),
            statistics_category: 0,
            statistics_scroll: 0,
            typed_stats: Vec::new(),
            cmd_block_open: false,
            cmd_block_pos: [0, 0, 0],
            cmd_block_command: String::new(),
            cmd_block_mode: 2,
            cmd_block_conditional: false,
            cmd_block_always_active: false,
            cmd_block_track_output: true,
            cmd_block_last_output: None,
            struct_block_open: false,
            struct_block_pos: [0, 0, 0],
            struct_block_name: "minecraft:structure".to_owned(),
            struct_block_mode: 0,
            struct_block_offset: [0, 1, 0],
            struct_block_size: [5, 5, 5],
            struct_block_mirror: 0,
            struct_block_rotation: 0,
            struct_block_metadata: String::new(),
            struct_block_integrity: 1.0,
            struct_block_ignore_entities: true,
            struct_block_show_air: false,
            struct_block_show_bounds: true,
            struct_block_seed: 0,
            struct_block_strict: false,
        }
    }
}

impl VanillaModalState {
    /// N25 (v194): Open dual-sided Sign Editor with matching wood type and existing text.
    /// F29 (v109): Open Command Block editor modal (`mode`: 0=Chain, 1=Repeat, 2=Impulse).
    pub fn open_command_block(
        &mut self,
        pos: [i32; 3],
        mode: i32,
        existing: Option<&rc_entity_meshes::block_entities::CommandBlockData>,
    ) {
        self.cmd_block_open = true;
        self.struct_block_open = false;
        self.cmd_block_pos = pos;
        if let Some(data) = existing {
            self.cmd_block_mode = data.mode.clamp(0, 2);
            self.cmd_block_command = data.command.clone();
            self.cmd_block_conditional = data.conditional;
            self.cmd_block_always_active = data.always_active;
            self.cmd_block_track_output = data.track_output;
            self.cmd_block_last_output = data.last_output.clone();
        } else {
            self.cmd_block_mode = mode.clamp(0, 2);
            self.cmd_block_command.clear();
            self.cmd_block_conditional = false;
            self.cmd_block_always_active = mode == 0;
            self.cmd_block_track_output = true;
            self.cmd_block_last_output = None;
        }
    }

    /// F29 (v109): Open Structure Block editor modal with complete server NBT backfill.
    pub fn open_structure_block(
        &mut self,
        pos: [i32; 3],
        existing: Option<&rc_entity_meshes::block_entities::StructureBlockData>,
    ) {
        self.struct_block_open = true;
        self.cmd_block_open = false;
        self.struct_block_pos = pos;
        let defaults = rc_entity_meshes::block_entities::StructureBlockData::default();
        let data = existing.unwrap_or(&defaults);
        self.struct_block_name = data.name.clone();
        self.struct_block_mode = data.mode.clamp(0, 3);
        self.struct_block_offset = data.offset;
        self.struct_block_size = data.size;
        self.struct_block_mirror = data.mirror.clamp(0, 2);
        self.struct_block_rotation = data.rotation.clamp(0, 3);
        self.struct_block_metadata = data.metadata.clone();
        self.struct_block_integrity = data.integrity.clamp(0.0, 1.0);
        self.struct_block_seed = data.seed;
        self.struct_block_ignore_entities = data.ignore_entities;
        self.struct_block_show_air = data.show_air;
        self.struct_block_show_bounds = data.show_bounds;
        self.struct_block_strict = data.strict;
    }

    /// F29 (v109): Build protocol `StructureBlockUpdate` packet payload from current modal state.
    pub fn build_structure_block_update(
        &self,
        update_type: i32,
    ) -> rc_proto::play_send::StructureBlockUpdate {
        rc_proto::play_send::StructureBlockUpdate {
            x: self.struct_block_pos[0],
            y: self.struct_block_pos[1],
            z: self.struct_block_pos[2],
            update_type: update_type.clamp(0, 3),
            mode: self.struct_block_mode.clamp(0, 3),
            name: self.struct_block_name.trim().to_owned(),
            offset: self.struct_block_offset,
            size: self.struct_block_size,
            mirror: self.struct_block_mirror.clamp(0, 2),
            rotation: self.struct_block_rotation.clamp(0, 3),
            metadata: self.struct_block_metadata.clone(),
            integrity: self.struct_block_integrity.clamp(0.0, 1.0),
            seed: self.struct_block_seed,
            ignore_entities: self.struct_block_ignore_entities,
            show_air: self.struct_block_show_air,
            show_bounding_box: self.struct_block_show_bounds,
            strict: self.struct_block_strict,
        }
    }

    pub fn open_sign_editor(
        &mut self,
        pos: [i32; 3],
        is_front: bool,
        wood_type: &str,
        existing_lines: Option<[String; 4]>,
    ) {
        self.cmd_block_open = false;
        self.struct_block_open = false;
        self.sign_editor_open = true;
        self.sign_pos = pos;
        self.sign_is_front = is_front;
        self.sign_wood_type = wood_type.to_owned();
        self.sign_lines = existing_lines
            .unwrap_or_else(|| [String::new(), String::new(), String::new(), String::new()]);
        self.sign_active_line = 0;
    }

    /// N25 (v194): Open held Book & Quill (`writable_book`) or Written Book (`written_book`).
    pub fn open_hand_book(&mut self, slot: i32, editable: bool, custom_title: Option<String>) {
        self.book_open = true;
        self.book_editable = editable;
        self.book_signing = false;
        self.book_slot = slot;
        self.book_lectern_window_id = None;
        self.book_page_idx = 0;
        self.book_title = custom_title.unwrap_or_else(|| {
            if editable {
                String::new()
            } else {
                "成书".to_owned()
            }
        });
        if self.book_pages.is_empty() {
            self.book_pages.push(String::new());
        }
    }

    /// N25 (v194): Open Lectern book viewer (`ContainerOpen` `window_type == 17`).
    pub fn open_lectern_book(&mut self, window_id: i32, title: String) {
        self.book_open = true;
        self.book_editable = false;
        self.book_signing = false;
        self.book_lectern_window_id = Some(window_id);
        self.book_page_idx = 0;
        if !title.is_empty() {
            self.book_title = title;
        }
        if self.book_pages.is_empty() {
            self.book_pages.push("讲台上的书本已就绪。".to_owned());
        }
    }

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

    /// Screen-aware Vanilla Java `ContainerSetData (S2C)` property decoder.
    /// In Vanilla Java, property indices are scoped per `AbstractContainerMenu` type:
    /// - `EnchantmentMenu`: `0..=2` = level costs, `4..=6` = enchantment clue IDs
    /// - `AnvilMenu`: `0` = `repairCost`
    /// - `AbstractFurnaceMenu`: `0` = burn_time, `1` = burn_max, `2` = cook_time, `3` = cook_max
    pub fn apply_container_property_for_screen(
        &mut self,
        screen: crate::ScreenState,
        prop: i16,
        value: i16,
    ) {
        match screen {
            crate::ScreenState::EnchantingTable => match prop {
                0..=2 => self.enchant_levels[prop as usize] = value,
                4..=6 => self.enchant_clues[(prop - 4) as usize] = value,
                _ => {}
            },
            crate::ScreenState::Anvil => {
                if prop == 0 {
                    self.anvil_cost = value;
                }
            }
            crate::ScreenState::Furnace => match prop {
                0 => self.furnace_burn_time = value,
                1 => self.furnace_burn_max = value.max(1),
                2 => self.furnace_cook_time = value,
                3 => self.furnace_cook_max = value.max(1),
                _ => {}
            },
            _ => self.apply_container_property(prop, value),
        }
    }

    pub fn record_advancement(&mut self, id: String, title: String) {
        if !self.unlocked_advancements.iter().any(|(k, _)| k == &id) {
            self.unlocked_advancements.push((id, title));
        }
    }

    pub fn upsert_typed_stat(&mut self, cat: i32, stat: i32, val: i32) {
        if let Some(existing) = self
            .typed_stats
            .iter_mut()
            .find(|(c, s, _)| *c == cat && *s == stat)
        {
            existing.2 = val;
        } else if self.typed_stats.len() < 512 {
            self.typed_stats.push((cat, stat, val));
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

    #[allow(dead_code)]
    pub fn is_chat_blocked(
        &self,
        sender_uuid: Option<[u8; 16]>,
        component: Option<&rc_proto::text_component::TextComponent>,
        chat_line: &str,
    ) -> bool {
        crate::screens::social::is_chat_message_blocked(
            sender_uuid,
            component,
            chat_line,
            &self.muted_players,
            &self.muted_uuids,
        )
    }

    pub fn scroll_social(&mut self, delta: i32, total_items: usize) {
        self.social_scroll_offset = crate::screens::social::clamp_social_scroll(
            self.social_scroll_offset,
            delta,
            total_items,
        );
    }

    pub fn active_username(&self) -> &str {
        self.profiles
            .get(self.active_profile)
            .map(|p| p.username.as_str())
            .unwrap_or("RustCrafter")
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

pub fn player_name_hash(name: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in name.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}


mod asset_wizard;
mod block_editors;
mod network_prompts;
mod overlays;
mod sign_book;

pub use asset_wizard::append_asset_setup_wizard_screen;
pub use block_editors::{draw_command_block_overlay, draw_structure_block_overlay};
pub use network_prompts::{
    draw_chat_url_confirm_overlay, draw_disconnected_overlay, draw_resource_pack_prompt_overlay,
    draw_server_links_overlay,
};
pub use overlays::{
    draw_advancements_overlay, draw_handheld_map_preview, draw_vanilla_item_tooltip,
};
pub use sign_book::{
    detect_sign_wood_type, draw_book_viewer_overlay, draw_sign_editor_overlay,
    extract_book_page_command_at, sign_line_visual_width,
};

#[cfg(test)]
mod block_entity_modal_tests {
    use rc_entity_meshes::block_entities::*;

#[test]
fn command_and_structure_block_nbt_store_backfill_and_unload() {
    let mut store = BlockEntityStore::new();
    let cmd_nbt = rc_proto::CommandBlockNbtData {
        command: "say hello 26.4.1".to_owned(),
        auto: true,
        track_output: false,
        last_output: Some("ok".to_owned()),
        ..Default::default()
    };
    store.set_command_block_nbt([3, 64, 5], &cmd_nbt, 1, true);

    let sb_nbt = rc_proto::StructureBlockNbtData {
        name: "minecraft:village_house".to_owned(),
        pos_x: 1,
        pos_y: 2,
        pos_z: -3,
        size_x: 12,
        size_y: 8,
        size_z: 10,
        rotation: "CLOCKWISE_90".to_owned(),
        mirror: "LEFT_RIGHT".to_owned(),
        mode: "LOAD".to_owned(),
        integrity: 0.75,
        seed: 42_000_007,
        metadata: "meta".to_owned(),
        ignore_entities: false,
        show_air: true,
        show_bounding_box: true,
        strict: true,
        powered: false,
    };
    store.set_structure_block_nbt([4, 64, 6], &sb_nbt);

    let mut modals = crate::vanilla_modals::VanillaModalState::default();
    modals.open_command_block([3, 64, 5], 2, store.command_blocks.get(&[3, 64, 5]));
    assert_eq!(modals.cmd_block_command, "say hello 26.4.1");
    assert_eq!(modals.cmd_block_mode, 1);
    assert!(modals.cmd_block_conditional);
    assert!(modals.cmd_block_always_active);
    assert!(!modals.cmd_block_track_output);
    assert_eq!(modals.cmd_block_last_output.as_deref(), Some("ok"));

    // Opening an unknown command block must not leak previous block's values
    modals.open_command_block([9, 64, 9], 2, None);
    assert!(modals.cmd_block_command.is_empty());
    assert!(!modals.cmd_block_conditional);

    // Structure block backfill preserves seed and strict
    modals.open_structure_block([4, 64, 6], store.structure_blocks.get(&[4, 64, 6]));
    let pkt = modals.build_structure_block_update(1);
    assert_eq!(pkt.name, "minecraft:village_house");
    assert_eq!(pkt.mode, 1);
    assert_eq!(pkt.rotation, 1);
    assert_eq!(pkt.mirror, 1);
    assert_eq!(pkt.offset, [1, 2, -3]);
    assert_eq!(pkt.size, [12, 8, 10]);
    assert_eq!(pkt.seed, 42_000_007);
    assert!(pkt.strict);
    assert!(pkt.show_air);
    assert!(!pkt.ignore_entities);

    // Chunk unload cleans up command_blocks and structure_blocks
    let removed = store.unload_chunk(0, 0);
    assert_eq!(removed, 2);
    assert!(store.command_blocks.is_empty());
    assert!(store.structure_blocks.is_empty());
}
}
