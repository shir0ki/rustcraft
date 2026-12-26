//! Core player inventory state: `ItemStack`, slot arrays, vitals, status effects, XP, and atlas binding.

use rc_data::blocks::{ToolKind, ToolTier};
use rc_data::items::build_vanilla_item_catalog;
pub use rc_data::items::{ItemAction, ItemCategory, ItemDef, StatusEffectKind};

use rc_assets::VanillaAtlas;

use super::containers::{ActiveContainer, BrewingStandState, FurnaceState};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum GameMode {
    Survival,
    Creative,
}

#[derive(Clone, Debug)]
pub struct ActiveEffect {
    pub kind: StatusEffectKind,
    pub remaining_secs: f32,
    /// True for beacon/conduit ambient effects (uses blue `effect_background_ambient.png`).
    pub ambient: bool,
}

#[derive(Copy, Clone, Debug)]
pub struct BlockIconFaces {
    pub top_tile: u32,
    pub top_tint: [f32; 3],
    pub left_tile: u32,
    pub right_tile: u32,
    pub side_tint: [f32; 3],
    pub height_ratio: f32,
    /// W62: Pre-rasterized 3D isometric icon UV `[u0, v0, u1, v1]` in `GuiBlockIconAtlas`.
    pub gui_icon_uv: Option<[f32; 4]>,
}

/// W65: Two-layer 2D item icon descriptor (`layer0` + optional `layer1`) for potions,
/// tipped arrows, dyed leather armor, and firework stars.
#[derive(Copy, Clone, Debug)]
pub struct ItemIconLayers {
    pub layer0_tile: u32,
    pub layer0_tint: [f32; 3],
    pub layer1: Option<(u32, [f32; 3])>,
}

/// A single entry in a data-driven Creative Inventory category tab loaded directly from `minecraft.jar`.
#[derive(Copy, Clone, Debug)]
pub enum CreativeEntry {
    Block(BlockIconFaces),
    Item(u32),
}

#[derive(Clone, Debug, Default)]
pub struct HudSpriteTiles {
    pub heart_container: Option<u32>,
    pub heart_container_blinking: Option<u32>,
    pub heart_container_hardcore: Option<u32>,
    pub heart_container_hardcore_blinking: Option<u32>,
    pub heart_full: Option<u32>,
    pub heart_half: Option<u32>,
    pub heart_full_blinking: Option<u32>,
    pub heart_half_blinking: Option<u32>,
    pub heart_hardcore_full: Option<u32>,
    pub heart_hardcore_half: Option<u32>,
    pub heart_absorbing_full: Option<u32>,
    pub heart_absorbing_half: Option<u32>,
    pub heart_absorbing_hardcore_full: Option<u32>,
    pub heart_absorbing_hardcore_half: Option<u32>,
    pub heart_poisoned_full: Option<u32>,
    pub heart_poisoned_half: Option<u32>,
    pub heart_poisoned_hardcore_full: Option<u32>,
    pub heart_poisoned_hardcore_half: Option<u32>,
    pub heart_withered_full: Option<u32>,
    pub heart_withered_half: Option<u32>,
    pub heart_withered_hardcore_full: Option<u32>,
    pub heart_withered_hardcore_half: Option<u32>,
    pub heart_frozen_full: Option<u32>,
    pub heart_frozen_half: Option<u32>,
    pub heart_frozen_hardcore_full: Option<u32>,
    pub heart_frozen_hardcore_half: Option<u32>,
    pub heart_vehicle_container: Option<u32>,
    pub heart_vehicle_full: Option<u32>,
    pub heart_vehicle_half: Option<u32>,
    pub armor_empty: Option<u32>,
    pub armor_half: Option<u32>,
    pub armor_full: Option<u32>,
    pub food_empty: Option<u32>,
    pub food_half: Option<u32>,
    pub food_full: Option<u32>,
    pub food_empty_hunger: Option<u32>,
    pub food_half_hunger: Option<u32>,
    pub food_full_hunger: Option<u32>,
    pub air: Option<u32>,
    pub air_bursting: Option<u32>,
    pub air_empty: Option<u32>,
    pub jump_bar_bg: Option<rc_assets::TiledGuiSprite>,
    pub jump_bar_progress: Option<rc_assets::TiledGuiSprite>,
    pub effect_bg: Option<rc_assets::TiledGuiSprite>,
    pub effect_bg_ambient: Option<rc_assets::TiledGuiSprite>,
    pub mob_effect_icons: std::collections::HashMap<&'static str, rc_assets::TiledGuiSprite>,
    pub hotbar: Option<rc_assets::TiledGuiSprite>,
    pub hotbar_selection: Option<rc_assets::TiledGuiSprite>,
    pub xp_bg: Option<rc_assets::TiledGuiSprite>,
    pub xp_progress: Option<rc_assets::TiledGuiSprite>,
    pub crosshair: Option<rc_assets::TiledGuiSprite>,
    pub scroller: Option<rc_assets::TiledGuiSprite>,
    pub recipe_book_button: Option<rc_assets::TiledGuiSprite>,
    pub recipe_book_panel: Option<rc_assets::TiledGuiSprite>,
    pub recipe_book_tab: Option<rc_assets::TiledGuiSprite>,
    pub recipe_book_tab_selected: Option<rc_assets::TiledGuiSprite>,
    pub recipe_book_slot_craftable: Option<rc_assets::TiledGuiSprite>,
    pub recipe_book_slot_uncraftable: Option<rc_assets::TiledGuiSprite>,
    pub recipe_book_filter_enabled: Option<rc_assets::TiledGuiSprite>,
    pub recipe_book_filter_disabled: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_crafting_table: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_furnace: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_chest: Option<rc_assets::TiledGuiSprite>,
    pub furnace_lit_progress: Option<rc_assets::TiledGuiSprite>,
    pub furnace_burn_progress: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_villager: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_brewing_stand: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_smithing: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_generic_54: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_hopper: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_dispenser: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_anvil: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_enchanting_table: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_beacon: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_stonecutter: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_loom: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_grindstone: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_cartography_table: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_crafter: Option<rc_assets::TiledGuiSprite>,
    pub anvil_error: Option<rc_assets::TiledGuiSprite>,
    pub anvil_text_field: Option<rc_assets::TiledGuiSprite>,
    pub enchant_slot: Option<rc_assets::TiledGuiSprite>,
    pub enchant_slot_highlighted: Option<rc_assets::TiledGuiSprite>,
    pub enchant_slot_disabled: Option<rc_assets::TiledGuiSprite>,
    pub enchant_levels: [Option<rc_assets::TiledGuiSprite>; 3],
    pub brewing_fuel_length: Option<rc_assets::TiledGuiSprite>,
    pub brewing_brew_progress: Option<rc_assets::TiledGuiSprite>,
    pub brewing_bubbles: Option<rc_assets::TiledGuiSprite>,
    pub villager_trade_arrow: Option<rc_assets::TiledGuiSprite>,
    pub villager_trade_arrow_out_of_stock: Option<rc_assets::TiledGuiSprite>,
    pub villager_discount_strike: Option<rc_assets::TiledGuiSprite>,
    pub villager_scroller: Option<rc_assets::TiledGuiSprite>,
    pub pack_icons: std::collections::HashMap<String, rc_assets::TiledGuiSprite>,
    pub splash_text: Option<String>,
    pub server_favicons: std::collections::HashMap<usize, rc_assets::TiledGuiSprite>,
    pub unknown_server_icon: Option<rc_assets::TiledGuiSprite>,
    pub server_ping_5: Option<rc_assets::TiledGuiSprite>,
    pub server_ping_3: Option<rc_assets::TiledGuiSprite>,
    pub server_ping_1: Option<rc_assets::TiledGuiSprite>,
    pub server_pinging: Option<rc_assets::TiledGuiSprite>,
    pub server_unreachable: Option<rc_assets::TiledGuiSprite>,
    pub advancements_window: Option<rc_assets::TiledGuiSprite>,
    pub book_panel: Option<rc_assets::TiledGuiSprite>,
    pub social_bg: Option<rc_assets::TiledGuiSprite>,
    pub social_mute_btn: Option<rc_assets::TiledGuiSprite>,
    pub social_unmute_btn: Option<rc_assets::TiledGuiSprite>,
    pub popup_bg: Option<rc_assets::TiledGuiSprite>,
    pub boss_bar_bg: [Option<rc_assets::TiledGuiSprite>; 7],
    pub boss_bar_progress: [Option<rc_assets::TiledGuiSprite>; 7],
    pub boss_bar_notch_bg: [Option<rc_assets::TiledGuiSprite>; 4],
    pub boss_bar_notch_progress: [Option<rc_assets::TiledGuiSprite>; 4],
    pub tooltip_bg: Option<rc_assets::TiledGuiSprite>,
    pub tooltip_frame: Option<rc_assets::TiledGuiSprite>,
    pub potion_overlay: Option<u32>,
    pub potion_bottle: Option<u32>,
    pub splash_potion_bottle: Option<u32>,
    pub lingering_potion_bottle: Option<u32>,
    pub tipped_arrow_head: Option<u32>,
    pub tipped_arrow_base: Option<u32>,
    pub leather_overlays: [Option<u32>; 4],
    pub firework_star_overlay: Option<u32>,
    pub crosshair_attack_bg: Option<rc_assets::TiledGuiSprite>,
    pub crosshair_attack_progress: Option<rc_assets::TiledGuiSprite>,
    pub crosshair_attack_full: Option<rc_assets::TiledGuiSprite>,
    pub hotbar_attack_bg: Option<rc_assets::TiledGuiSprite>,
    pub hotbar_attack_progress: Option<rc_assets::TiledGuiSprite>,
    pub slot_armor: [Option<u32>; 4],
    pub slot_shield: Option<u32>,
    /// Official `item/<tier>_<slot>` tiles indexed as `[tier_idx * 4 + slot_idx]`
    /// (`tier_idx`: 0=Leather, 1=Iron, 2=Gold, 3=Diamond; `slot_idx`: 0=Helmet, 1=Chest, 2=Legs, 3=Boots).
    pub equipped_armor: [Option<u32>; 16],
    // Official 26.4.1 container panels & creative tabs
    pub inv_panel_survival: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_creative_items: Option<rc_assets::TiledGuiSprite>,
    pub inv_panel_creative_survival: Option<rc_assets::TiledGuiSprite>,
    pub tab_top_sel: [Option<rc_assets::TiledGuiSprite>; 3],
    pub tab_top_unsel: [Option<rc_assets::TiledGuiSprite>; 3],
    pub tab_bot_sel: [Option<rc_assets::TiledGuiSprite>; 3],
    pub tab_bot_unsel: [Option<rc_assets::TiledGuiSprite>; 3],
    // Official 26.4.1 Steve skin parts
    pub steve_head: Option<u32>,
    pub steve_body: Option<u32>,
    pub steve_arm: Option<u32>,
    pub steve_leg: Option<u32>,
    // Official 26.4.1 Main Menu title, buttons, and icons
    pub title_minecraft: Option<rc_assets::TiledGuiSprite>,
    pub title_edition: Option<rc_assets::TiledGuiSprite>,
    pub widget_button: Option<rc_assets::TiledGuiSprite>,
    pub widget_button_highlighted: Option<rc_assets::TiledGuiSprite>,
    pub widget_button_disabled: Option<rc_assets::TiledGuiSprite>,
    pub widget_slider: Option<rc_assets::TiledGuiSprite>,
    pub widget_slider_highlighted: Option<rc_assets::TiledGuiSprite>,
    pub widget_slider_handle: Option<rc_assets::TiledGuiSprite>,
    pub widget_slider_handle_highlighted: Option<rc_assets::TiledGuiSprite>,
    pub widget_text_field: Option<rc_assets::TiledGuiSprite>,
    pub widget_text_field_highlighted: Option<rc_assets::TiledGuiSprite>,
    pub widget_scroller: Option<rc_assets::TiledGuiSprite>,
    pub widget_scroller_bg: Option<rc_assets::TiledGuiSprite>,
    pub header_separator: Option<rc_assets::TiledGuiSprite>,
    pub footer_separator: Option<rc_assets::TiledGuiSprite>,
    pub toast_advancement: Option<rc_assets::TiledGuiSprite>,
    pub toast_recipe: Option<rc_assets::TiledGuiSprite>,
    pub toast_system: Option<rc_assets::TiledGuiSprite>,
    pub grass_block_faces: Option<BlockIconFaces>,
    pub icon_language: Option<rc_assets::TiledGuiSprite>,
    pub icon_accessibility: Option<rc_assets::TiledGuiSprite>,
    // Official 26.4.1 Creative Tab Icons (13 tabs: Colored Blocks, Functional, Saved Hotbars, Search, Tools, Combat, Food, Spawn Eggs)
    pub tab_cyan_wool: Option<u32>,
    pub tab_oak_sign: Option<u32>,
    pub tab_bookshelf: Option<u32>,
    pub tab_oak_planks: Option<u32>,
    pub tab_compass: Option<u32>,
    pub tab_diamond_shovel: Option<u32>,
    pub tab_netherite_sword: Option<u32>,
    pub tab_apple: Option<u32>,
    pub tab_pig_spawn_egg: Option<u32>,
    /// Full official 26.4.1 Building Blocks catalog (all 5x9=45+ slots in Vanilla material order)
    pub creative_tabs: [Vec<CreativeEntry>; 12],
}

#[derive(Clone, Debug)]
pub struct ItemStack {
    pub catalog_idx: usize,
    pub count: u8,
    /// W64: Decoded 26.4.1 Item Data Components (custom_name, lore, enchantments, damage, trim, potion, container).
    pub components: Option<rc_proto::item_components::ItemDisplayComponents>,
}

impl ItemStack {
    #[inline]
    pub fn new(catalog_idx: usize, count: u8) -> Self {
        Self {
            catalog_idx,
            count,
            components: None,
        }
    }

    /// Returns `(remaining_fraction_0_to_1, rgb8_color)` using Vanilla HSV durability calculation
    /// when `components` has `damage > 0` and `max_damage > 0`.
    pub fn durability_bar(&self) -> Option<(f32, [u8; 3])> {
        let c = self.components.as_ref()?;
        rc_proto::item_components::durability_bar_color(c.damage?, c.max_damage?)
    }

    /// P1-F8-01 / P1-M2: Two stacks can merge when `catalog_idx` matches and gameplay-affecting
    /// Data Components are equivalent (ignoring transport/display-only metadata fields).
    #[inline]
    pub fn can_stack_with(&self, other: &ItemStack) -> bool {
        if self.catalog_idx != other.catalog_idx {
            return false;
        }
        match (&self.components, &other.components) {
            (None, None) => true,
            (Some(a), Some(b)) => a.stack_compatible(b),
            (Some(a), None) => a.is_gameplay_default(),
            (None, Some(b)) => b.is_gameplay_default(),
        }
    }

    /// P1-F6-03: Query enchantment level on this stack (with or without `minecraft:` prefix).
    pub fn enchantment_level(&self, target: &str) -> u8 {
        let norm_t = target.strip_prefix("minecraft:").unwrap_or(target);
        self.components
            .as_ref()
            .and_then(|c| {
                c.enchantments.iter().find_map(|(id, lvl)| {
                    let norm_id = id.strip_prefix("minecraft:").unwrap_or(id);
                    (norm_id == norm_t && *lvl > 0).then_some((*lvl).min(255) as u8)
                })
            })
            .unwrap_or(0)
    }
}

/// 1.21.2 Bundle interactive storage state (up to 64 weight units + selectable sub-slot).
pub use rc_assets::BundleContents;

/// Vanilla Java XP points required to advance from `level` to `level + 1`.
pub fn xp_for_next_level(level: u32) -> u32 {
    match level {
        0..=15 => 2 * level + 7,
        16..=30 => 5 * level - 38,
        _ => 9u32.saturating_mul(level).saturating_sub(158),
    }
}

/// Cumulative Vanilla Java XP points required to reach `level` from level 0 (`O(1)` closed form).
pub fn total_xp_for_level(level: u32) -> u32 {
    let l = level as i128;
    let xp = if level <= 16 {
        l * l + 6 * l
    } else if level <= 31 {
        (5 * l * l - 81 * l + 720) / 2
    } else {
        (9 * l * l - 325 * l + 4440) / 2
    };
    xp.clamp(0, u32::MAX as i128) as u32
}

/// N22 (v191): `mode = 5` Quick Craft drag state (`0/4` start -> `1/5` add -> `2/6` end).
#[derive(Clone, Debug, Default)]
pub struct QuickCraftDrag {
    pub active: bool,
    /// `0` = Left-button even split, `1` = Right-button place 1 per slot.
    pub drag_mode: u8,
    pub slots: Vec<i16>,
}

impl QuickCraftDrag {
    #[inline]
    pub fn is_slot_highlighted(&self, slot: i16) -> bool {
        self.active && self.slots.contains(&slot)
    }

    pub fn preview_add_for_slot(&self, slot: i16, cursor_count: u8) -> u8 {
        if !self.active || !self.slots.contains(&slot) || self.slots.is_empty() || cursor_count == 0
        {
            return 0;
        }
        if self.drag_mode == 0 {
            (cursor_count as usize / self.slots.len()).max(1) as u8
        } else {
            1
        }
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.drag_mode = 0;
        self.slots.clear();
    }
}

/// N22/N23: Complete `ContainerClick` transaction payload ready for `send_container_click_ex`.
#[derive(Clone, Debug)]
pub struct ContainerClickTx {
    pub window_id: i32,
    pub state_id: i32,
    pub slot: i16,
    pub button: i8,
    pub mode: i32,
    pub changed_slots: Vec<(i16, Option<rc_proto::play_send::HashedStack>)>,
    pub carried: Option<rc_proto::play_send::HashedStack>,
}

pub struct PlayerInventory {
    pub catalog: Vec<ItemDef>,
    /// Synced `minecraft:item` registry ID -> canonical ResourceLocation table from server/registries.
    pub item_registry_names: Vec<String>,
    pub resolved_tiles: Vec<u32>,
    pub block_icon_faces: Vec<Option<BlockIconFaces>>,
    pub atlas_bound: bool,
    pub hud_sprites: HudSpriteTiles,
    pub hotbar: [Option<ItemStack>; 9],
    pub hotbar_durability: [Option<f32>; 9],
    pub pickup_pop_timer: [f32; 9],
    pub offhand_durability: Option<f32>,
    /// W66: Hardcore mode hearts flag (cracked skull-eye heart sprites).
    pub is_hardcore: bool,
    /// W66: Active mount/vehicle health `(current_hp, max_hp)` for orange vehicle hearts.
    pub mount_health: Option<(f32, f32)>,
    /// W66: Horse/camel jump charge progress `0.0..=1.0` for `jump_bar_{background,progress}`.
    pub horse_jump_charge: f32,
    pub storage: [Option<ItemStack>; 27],
    pub cursor_item: Option<ItemStack>,
    pub selected_slot: usize,
    pub mode: GameMode,
    pub health: f32,
    pub max_health: f32,
    pub hunger: f32,
    pub saturation: f32,
    pub armor: u8,
    pub armor_loadout: rc_assets::armor::ArmorLoadout,
    pub air: f32,
    pub xp_level: u32,
    pub xp_progress: f32,
    pub effects: Vec<ActiveEffect>,
    pub active_tab: usize, // 0=All, 1=Blocks, 2=Tools, 3=Materials, 4=Food/Potions
    pub creative_scroll_row: usize,
    /// 26.4 Gameplay Screen Keyboard Navigation focused slot (`0..9` hotbar, `9..36` storage).
    pub focused_slot: Option<usize>,
    /// 1.21 Crafter 9-slot disabled bitmask (bits 0..=8).
    pub crafter_disabled_mask: u16,
    pub recipe_book_panel: super::containers::RecipeBookPanelState,
    /// 1.12 Creative Saved Hotbars (`C+1..9` save, `X+1..9` load).
    pub saved_hotbars: [[Option<ItemStack>; 9]; 9],
    pub bundle_contents: BundleContents,
    /// W64: Active item cooldowns (`item_id` -> `(remaining_secs, total_secs)`) from `SetCooldown` (`0x17`).
    pub item_cooldowns: std::collections::HashMap<String, (f32, f32)>,
    pub furnace: FurnaceState,
    pub brewing_stand: BrewingStandState,
    pub villager_trader: crate::villager::VillagerTrader,
    pub anvil_prior_work: [u32; 9],
    pub offhand_anvil_prior_work: u32,
    pub enchanting_bookshelves: u8,
    pub player_state_id: i32,
    pub active_container: Option<ActiveContainer>,
    pub armor_stacks: [Option<ItemStack>; 4],
    pub offhand_stack: Option<ItemStack>,
    pub quick_craft: QuickCraftDrag,
    pub last_left_click: Option<(i16, std::time::Instant)>,
    regen_accum: f32,
}

/// Data-driven builder that populates all 12 Creative Inventory tabs directly from the official
/// `minecraft.jar` `block_models` (`models/block/*.json`) and `tile_index` (`textures/item/*.png`).
fn build_creative_tabs_from_jar(atlas: &VanillaAtlas) -> [Vec<CreativeEntry>; 12] {
    let mut tabs: [Vec<CreativeEntry>; 12] = Default::default();

    let model_to_faces = |block_id: &str| -> Option<BlockIconFaces> {
        let m = atlas.block_models.get(block_id)?;
        let side_k = m.side.as_deref().or(m.top.as_deref())?;
        let side_t = *atlas.tile_index.get(side_k)?;
        let top_t = m
            .top
            .as_deref()
            .and_then(|k| atlas.tile_index.get(k).copied())
            .unwrap_or(side_t);
        let front_t = m
            .front
            .as_deref()
            .and_then(|k| atlas.tile_index.get(k).copied())
            .unwrap_or(side_t);
        let (top_tint, side_tint) = if block_id == "grass_block" {
            ([0.52, 0.82, 0.34], [1.0, 1.0, 1.0])
        } else if block_id.ends_with("_leaves")
            && !block_id.contains("cherry")
            && !block_id.contains("azalea")
        {
            ([0.45, 0.74, 0.32], [0.45, 0.74, 0.32])
        } else {
            ([1.0; 3], [1.0; 3])
        };
        Some(BlockIconFaces {
            top_tile: top_t,
            top_tint,
            left_tile: front_t,
            right_tile: side_t,
            side_tint,
            height_ratio: m.height_ratio,
            gui_icon_uv: atlas.gui_icon_atlas.get_uv(block_id),
        })
    };

    let push_block = |tabs: &mut [Vec<CreativeEntry>; 12], tab: usize, id: &str| {
        if let Some(f) = model_to_faces(id) {
            tabs[tab].push(CreativeEntry::Block(f));
        }
    };
    let push_item = |tabs: &mut [Vec<CreativeEntry>; 12], tab: usize, id: &str| {
        if let Some(&t) = atlas.tile_index.get(&format!("item/{id}")) {
            tabs[tab].push(CreativeEntry::Item(t));
        }
    };

    // Tab 0: Building Blocks — curated Vanilla 26.4.1 wood/stone/deepslate/brick progression first, then all remaining building models
    const PRIORITY_BUILDING: &[&str] = &[
        "oak_log",
        "stripped_oak_log",
        "oak_planks",
        "oak_slab",
        "spruce_log",
        "stripped_spruce_log",
        "spruce_planks",
        "spruce_slab",
        "birch_log",
        "stripped_birch_log",
        "birch_planks",
        "birch_slab",
        "jungle_log",
        "stripped_jungle_log",
        "jungle_planks",
        "acacia_log",
        "stripped_acacia_log",
        "acacia_planks",
        "dark_oak_log",
        "stripped_dark_oak_log",
        "dark_oak_planks",
        "mangrove_log",
        "stripped_mangrove_log",
        "mangrove_planks",
        "cherry_log",
        "stripped_cherry_log",
        "cherry_planks",
        "pale_oak_log",
        "stripped_pale_oak_log",
        "pale_oak_planks",
        "bamboo_block",
        "bamboo_planks",
        "bamboo_mosaic",
        "crimson_stem",
        "crimson_planks",
        "warped_stem",
        "warped_planks",
        "stone",
        "cobblestone",
        "mossy_cobblestone",
        "smooth_stone",
        "stone_bricks",
        "mossy_stone_bricks",
        "cracked_stone_bricks",
        "chiseled_stone_bricks",
        "granite",
        "polished_granite",
        "diorite",
        "polished_diorite",
        "andesite",
        "polished_andesite",
        "deepslate",
        "cobbled_deepslate",
        "polished_deepslate",
        "deepslate_bricks",
        "deepslate_tiles",
        "tuff",
        "polished_tuff",
        "tuff_bricks",
        "bricks",
        "mud_bricks",
        "sandstone",
        "cut_sandstone",
        "smooth_sandstone",
        "prismarine",
        "prismarine_bricks",
        "nether_bricks",
        "blackstone",
        "polished_blackstone_bricks",
        "quartz_block",
        "copper_block",
        "cut_copper",
        "exposed_copper",
        "weathered_copper",
        "oxidized_copper",
    ];
    for &id in PRIORITY_BUILDING {
        push_block(&mut tabs, 0, id);
    }

    // Collect & sort all parsed block models from minecraft.jar for remaining categories
    let mut model_names: Vec<&str> = atlas.block_models.keys().map(String::as_str).collect();
    model_names.sort_unstable();
    for &name in &model_names {
        if name.contains("_top")
            || name.contains("_bottom")
            || name.contains("_inner")
            || name.contains("_outer")
            || name.contains("_side")
            || name.contains("_post")
            || name.contains("_inventory")
            || name.contains("_open")
            || name.contains("_on")
            || name.contains("_lit")
            || name.contains("_stage")
            || name.contains("_double")
            || name.contains("_wall")
            || name.contains("_hanging")
        {
            continue;
        }
        // Tab 1: Colored Blocks (wool, terracotta, concrete, stained glass, glazed terracotta)
        if name.ends_with("_wool")
            || name.ends_with("_terracotta")
            || name.ends_with("_concrete")
            || name.ends_with("_concrete_powder")
            || name.ends_with("_stained_glass")
        {
            push_block(&mut tabs, 1, name);
            continue;
        }
        // Tab 2: Natural Blocks (grass, dirt, sand, gravel, ores, leaves, logs, ice, snow, moss, stone)
        if name == "grass_block"
            || name == "dirt"
            || name == "coarse_dirt"
            || name == "podzol"
            || name == "mycelium"
            || name == "mud"
            || name == "clay"
            || name == "gravel"
            || name == "sand"
            || name == "red_sand"
            || name == "ice"
            || name == "packed_ice"
            || name == "blue_ice"
            || name == "snow_block"
            || name == "moss_block"
            || name == "obsidian"
            || name == "crying_obsidian"
            || name == "netherrack"
            || name == "soul_sand"
            || name == "soul_soil"
            || name == "end_stone"
            || name == "glowstone"
            || name == "magma_block"
            || name.ends_with("_ore")
            || name.ends_with("_leaves")
        {
            push_block(&mut tabs, 2, name);
            continue;
        }
        // Tab 3: Functional Blocks
        if matches!(
            name,
            "crafting_table"
                | "furnace"
                | "blast_furnace"
                | "smoker"
                | "bookshelf"
                | "chiseled_bookshelf"
                | "barrel"
                | "loom"
                | "cartography_table"
                | "fletching_table"
                | "smithing_table"
                | "stonecutter"
                | "jukebox"
                | "note_block"
                | "beacon"
                | "lodestone"
                | "respawn_anchor"
                | "crafter"
                | "shroomlight"
                | "sea_lantern"
                | "ochre_froglight"
                | "verdant_froglight"
                | "pearlescent_froglight"
                | "sponge"
                | "wet_sponge"
                | "hay_block"
                | "bee_nest"
                | "beehive"
                | "composter"
                | "scaffolding"
        ) {
            push_block(&mut tabs, 3, name);
            continue;
        }
        // Tab 4: Redstone Blocks
        if matches!(
            name,
            "redstone_block"
                | "redstone_lamp"
                | "piston"
                | "sticky_piston"
                | "slime_block"
                | "honey_block"
                | "observer"
                | "dispenser"
                | "dropper"
                | "tnt"
                | "target"
                | "calibrated_sculk_sensor"
                | "sculk_sensor"
                | "daylight_detector"
                | "copper_bulb"
                | "crafter"
        ) {
            push_block(&mut tabs, 4, name);
        }
    }

    // Collect & sort all official 26.4.1 item sprites from minecraft.jar
    let mut item_names: Vec<&str> = atlas
        .tile_index
        .keys()
        .filter_map(|k| k.strip_prefix("item/"))
        .collect();
    item_names.sort_unstable();

    for &name in &item_names {
        // Skip animation frames or overlays
        if name.contains("_overlay")
            || name.contains("_pulling")
            || name.contains("_cast")
            || name.starts_with("compass_") && name != "compass_16"
            || name.starts_with("clock_") && name != "clock_00"
            || name.starts_with("recovery_compass_") && name != "recovery_compass_16"
        {
            continue;
        }
        if name.ends_with("_spawn_egg") {
            push_item(&mut tabs, 11, name);
        } else if name.ends_with("_sword")
            || name.ends_with("_helmet")
            || name.ends_with("_chestplate")
            || name.ends_with("_leggings")
            || name.ends_with("_boots")
            || matches!(
                name,
                "bow"
                    | "crossbow"
                    | "trident"
                    | "mace"
                    | "arrow"
                    | "spectral_arrow"
                    | "tipped_arrow"
                    | "totem_of_undying"
                    | "wolf_armor"
                    | "diamond_horse_armor"
                    | "iron_horse_armor"
                    | "golden_horse_armor"
            )
        {
            push_item(&mut tabs, 8, name);
        } else if name.ends_with("_pickaxe")
            || name.ends_with("_axe")
            || name.ends_with("_shovel")
            || name.ends_with("_hoe")
            || name.ends_with("_bucket")
            || name.ends_with("_boat")
            || name.ends_with("_minecart")
            || name.ends_with("_music_disc")
            || name.starts_with("music_disc_")
            || matches!(
                name,
                "flint_and_steel"
                    | "shears"
                    | "fishing_rod"
                    | "spyglass"
                    | "brush"
                    | "compass_16"
                    | "clock_00"
                    | "elytra"
                    | "saddle"
                    | "lead"
                    | "name_tag"
                    | "firework_rocket"
                    | "goat_horn"
                    | "ender_pearl"
                    | "ender_eye"
            )
        {
            push_item(&mut tabs, 7, name);
        } else if matches!(
            name,
            "apple"
                | "golden_apple"
                | "bread"
                | "cooked_beef"
                | "beef"
                | "cooked_porkchop"
                | "porkchop"
                | "cooked_chicken"
                | "chicken"
                | "cooked_mutton"
                | "mutton"
                | "cooked_rabbit"
                | "rabbit"
                | "cooked_cod"
                | "cod"
                | "cooked_salmon"
                | "salmon"
                | "carrot"
                | "golden_carrot"
                | "potato"
                | "baked_potato"
                | "beetroot"
                | "melon_slice"
                | "sweet_berries"
                | "glow_berries"
                | "cookie"
                | "pumpkin_pie"
                | "cake"
                | "mushroom_stew"
                | "beetroot_soup"
                | "rabbit_stew"
                | "honey_bottle"
                | "milk_bucket"
                | "potion"
                | "splash_potion"
                | "lingering_potion"
                | "dried_kelp"
                | "chorus_fruit"
                | "tropical_fish"
                | "pufferfish"
                | "rotten_flesh"
                | "spider_eye"
        ) {
            push_item(&mut tabs, 9, name);
        } else if name.ends_with("_ingot")
            || name.ends_with("_nugget")
            || name.ends_with("_dye")
            || name.ends_with("_sherd")
            || name.ends_with("_smithing_template")
            || matches!(
                name,
                "coal"
                    | "charcoal"
                    | "raw_iron"
                    | "raw_copper"
                    | "raw_gold"
                    | "emerald"
                    | "lapis_lazuli"
                    | "diamond"
                    | "amethyst_shard"
                    | "quartz"
                    | "netherite_scrap"
                    | "stick"
                    | "flint"
                    | "wheat"
                    | "bone"
                    | "bone_meal"
                    | "string"
                    | "feather"
                    | "gunpowder"
                    | "leather"
                    | "brick"
                    | "nether_brick"
                    | "clay_ball"
                    | "paper"
                    | "book"
                    | "slime_ball"
                    | "glowstone_dust"
                    | "blaze_rod"
                    | "blaze_powder"
                    | "ghast_tear"
                    | "magma_cream"
                    | "nether_star"
                    | "prismarine_shard"
                    | "prismarine_crystals"
                    | "phantom_membrane"
                    | "nautilus_shell"
                    | "heart_of_the_sea"
                    | "scute"
                    | "armadillo_scute"
                    | "breeze_rod"
                    | "heavy_core"
                    | "echo_shard"
                    | "disc_fragment_5"
                    | "sugar"
                    | "egg"
                    | "honeycomb"
                    | "resin_clump"
                    | "resin_brick"
            )
        {
            push_item(&mut tabs, 10, name);
        } else if name.contains("redstone") || name == "repeater" || name == "comparator" {
            push_item(&mut tabs, 4, name);
        }
    }

    // Tab 5 (Saved Hotbars) & Tab 6 (Search Items = combined catalog of all blocks + items)
    let mut search = Vec::with_capacity(256);
    for t in [0usize, 1, 2, 3, 4, 7, 8, 9, 10, 11] {
        search.extend(tabs[t].iter().copied());
    }
    tabs[6] = search;

    // Ensure Tab 5 (Saved Hotbars) has a clean empty list (matches Vanilla empty saved hotbars)
    tabs
}

impl PlayerInventory {
    pub fn new() -> Self {
        let catalog = build_vanilla_item_catalog();
        let resolved_tiles: Vec<u32> = vec![0; catalog.len()];
        let block_icon_faces = Self::build_block_icon_faces(&catalog, &resolved_tiles, None, None);
        let find = |id: &str| catalog.iter().position(|d| d.id == id).unwrap_or(0);

        let hotbar = [
            Some(ItemStack {
                catalog_idx: find("diamond_pickaxe"),
                count: 1,
                components: None,
            }),
            Some(ItemStack {
                catalog_idx: find("iron_axe"),
                count: 1,
                components: None,
            }),
            Some(ItemStack {
                catalog_idx: find("oak_log"),
                count: 16,
                components: None,
            }),
            Some(ItemStack {
                catalog_idx: find("cobblestone"),
                count: 32,
                components: None,
            }),
            Some(ItemStack {
                catalog_idx: find("torch"),
                count: 16,
                components: None,
            }),
            Some(ItemStack {
                catalog_idx: find("crafting_table"),
                count: 2,
                components: None,
            }),
            Some(ItemStack {
                catalog_idx: find("furnace"),
                count: 2,
                components: None,
            }),
            Some(ItemStack {
                catalog_idx: find("cooked_beef"),
                count: 16,
                components: None,
            }),
            Some(ItemStack {
                catalog_idx: find("potion_night_vision"),
                count: 4,
                components: None,
            }),
        ];

        let mut storage: [Option<ItemStack>; 27] = std::array::from_fn(|_| None);
        storage[0] = Some(ItemStack {
            catalog_idx: find("coal"),
            count: 16,
            components: None,
        });
        storage[1] = Some(ItemStack {
            catalog_idx: find("raw_iron"),
            count: 12,
            components: None,
        });
        storage[2] = Some(ItemStack {
            catalog_idx: find("sand"),
            count: 16,
            components: None,
        });
        storage[3] = Some(ItemStack {
            catalog_idx: find("stick"),
            count: 16,
            components: None,
        });
        storage[4] = Some(ItemStack {
            catalog_idx: find("diamond"),
            count: 6,
            components: None,
        });
        storage[5] = Some(ItemStack {
            catalog_idx: find("glowstone"),
            count: 8,
            components: None,
        });

        Self {
            catalog,
            item_registry_names: Vec::new(),
            resolved_tiles,
            block_icon_faces,
            atlas_bound: false,
            hud_sprites: HudSpriteTiles::default(),
            hotbar,
            hotbar_durability: [None; 9],
            pickup_pop_timer: [0.0; 9],
            offhand_durability: None,
            is_hardcore: false,
            mount_health: None,
            horse_jump_charge: 0.0,
            storage,
            cursor_item: None,
            selected_slot: 0,
            mode: GameMode::Survival,
            health: 20.0,
            max_health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            armor: rc_assets::armor::ArmorLoadout::new().total_defense(),
            armor_loadout: rc_assets::armor::ArmorLoadout::new(),
            air: 20.0,
            xp_level: 7,
            xp_progress: 0.45,
            effects: Vec::new(),
            active_tab: 0,
            creative_scroll_row: 0,
            focused_slot: None,
            crafter_disabled_mask: 0,
            recipe_book_panel: super::containers::RecipeBookPanelState::default(),
            saved_hotbars: std::array::from_fn(|_| std::array::from_fn(|_| None)),
            bundle_contents: BundleContents::default(),
            item_cooldowns: std::collections::HashMap::new(),
            furnace: FurnaceState::default(),
            brewing_stand: BrewingStandState::default(),
            villager_trader: crate::villager::VillagerTrader::default_local_trader(),
            anvil_prior_work: [0; 9],
            offhand_anvil_prior_work: 0,
            enchanting_bookshelves: 0,
            player_state_id: 0,
            active_container: None,
            armor_stacks: [None, None, None, None],
            offhand_stack: None,
            quick_craft: QuickCraftDrag::default(),
            last_left_click: None,
            regen_accum: 0.0,
        }
    }

    /// Genuine from-0 Vanilla Survival inventory: empty hotbar, empty storage, 0 armor, 0 XP.
    pub fn new_empty_survival() -> Self {
        let catalog = build_vanilla_item_catalog();
        let resolved_tiles: Vec<u32> = vec![0; catalog.len()];
        let block_icon_faces = Self::build_block_icon_faces(&catalog, &resolved_tiles, None, None);
        Self {
            catalog,
            item_registry_names: Vec::new(),
            resolved_tiles,
            block_icon_faces,
            atlas_bound: false,
            hud_sprites: HudSpriteTiles::default(),
            hotbar: std::array::from_fn(|_| None),
            hotbar_durability: [None; 9],
            pickup_pop_timer: [0.0; 9],
            offhand_durability: None,
            is_hardcore: false,
            mount_health: None,
            horse_jump_charge: 0.0,
            storage: std::array::from_fn(|_| None),
            cursor_item: None,
            selected_slot: 0,
            mode: GameMode::Survival,
            health: 20.0,
            max_health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            armor: 0,
            armor_loadout: rc_assets::armor::ArmorLoadout::empty(),
            air: 20.0,
            xp_level: 0,
            xp_progress: 0.0,
            effects: Vec::new(),
            active_tab: 0,
            creative_scroll_row: 0,
            focused_slot: None,
            crafter_disabled_mask: 0,
            recipe_book_panel: super::containers::RecipeBookPanelState::default(),
            saved_hotbars: std::array::from_fn(|_| std::array::from_fn(|_| None)),
            bundle_contents: BundleContents::default(),
            item_cooldowns: std::collections::HashMap::new(),
            furnace: FurnaceState::default(),
            brewing_stand: BrewingStandState::default(),
            villager_trader: crate::villager::VillagerTrader::default_local_trader(),
            anvil_prior_work: [0; 9],
            offhand_anvil_prior_work: 0,
            enchanting_bookshelves: 0,
            player_state_id: 0,
            active_container: None,
            armor_stacks: [None, None, None, None],
            offhand_stack: None,
            quick_craft: QuickCraftDrag::default(),
            last_left_click: None,
            regen_accum: 0.0,
        }
    }

    /// Map an armor item ID to its Vanilla `(ArmorSlot, ArmorTier)`.
    pub fn armor_item_spec(
        item_id: &str,
    ) -> Option<(rc_assets::armor::ArmorSlot, rc_assets::armor::ArmorTier)> {
        use rc_assets::armor::{ArmorSlot, ArmorTier};
        match item_id {
            "diamond_helmet" => Some((ArmorSlot::Helmet, ArmorTier::Diamond)),
            "diamond_chestplate" => Some((ArmorSlot::Chestplate, ArmorTier::Diamond)),
            "diamond_leggings" => Some((ArmorSlot::Leggings, ArmorTier::Diamond)),
            "diamond_boots" => Some((ArmorSlot::Boots, ArmorTier::Diamond)),
            _ => None,
        }
    }

    /// Equip an armor piece from inventory into `self.armor_loadout` and sync `self.armor`.
    pub fn equip_armor_item(&mut self, item_id: &str) -> Option<String> {
        let (slot, tier) = Self::armor_item_spec(item_id)?;
        if self.mode != GameMode::Creative && !self.consume_item(item_id, 1) {
            return None;
        }
        self.armor_loadout.equip(slot, tier);
        self.sync_armor_points();
        Some(format!(
            "EQUIPPED {} (ARMOR {}/20)",
            item_id.to_ascii_uppercase(),
            self.armor
        ))
    }

    pub fn find_catalog_idx(&self, item_id: &str) -> Option<usize> {
        self.catalog.iter().position(|d| d.id == item_id)
    }

    fn build_block_icon_faces(
        catalog: &[ItemDef],
        resolved_tiles: &[u32],
        atlas: Option<&VanillaAtlas>,
        registry: Option<&rc_world::BlockRegistry>,
    ) -> Vec<Option<BlockIconFaces>> {
        let lookup = |key: &str, fallback: u32| -> u32 {
            atlas
                .and_then(|a| a.tile_index.get(key).copied())
                .unwrap_or(fallback)
        };
        let has_real_tex = |key: &str| -> bool {
            atlas
                .map(|a| a.tile_index.contains_key(key))
                .unwrap_or(false)
        };

        catalog
            .iter()
            .enumerate()
            .map(|(i, item)| {
                if item.category != ItemCategory::Blocks {
                    return None;
                }
                let def_tile = resolved_tiles.get(i).copied().unwrap_or(0);
                let real = has_real_tex(item.texture_key);
                let base_tint = if real { [1.0, 1.0, 1.0] } else { item.tint };

                // Single Source of Truth: derive 2D-vs-3D shape, per-face tiles, tint, and height
                // directly from BlockRegistry whenever this item places a block.
                if let (Some(reg), ItemAction::PlaceBlock(block_id)) = (registry, item.action) {
                    let props = reg.get(block_id);
                    if matches!(
                        props.shape,
                        rc_world::BlockShape::Torch
                            | rc_world::BlockShape::CrossPlant
                            | rc_world::BlockShape::RedstoneWire
                            | rc_world::BlockShape::Door
                    ) {
                        return None;
                    }
                    // Special multi-part bed item texture when available
                    if block_id == rc_data::blocks::RED_BED && has_real_tex("block/red_bed_head_up")
                    {
                        return Some(BlockIconFaces {
                            top_tile: lookup("block/red_bed_head_up", def_tile),
                            top_tint: [1.0, 1.0, 1.0],
                            left_tile: lookup("block/red_bed_head_west", def_tile),
                            right_tile: lookup("block/red_bed_foot_south", def_tile),
                            side_tint: [1.0, 1.0, 1.0],
                            height_ratio: 0.56,
                            gui_icon_uv: atlas.and_then(|a| a.gui_icon_atlas.get_uv("red_bed")),
                        });
                    }
                    let (top_tile, left_tile, right_tile) = if let Some(ft) = props.face_tiles {
                        // face_tiles order: [+X, -X, +Y, -Y, +Z (front), -Z]
                        (ft[2] as u32, ft[4] as u32, ft[0] as u32)
                    } else {
                        (def_tile, def_tile, def_tile)
                    };
                    let (top_tint, side_tint) = match props.tint {
                        rc_world::BlockTint::Grass => ([0.49, 0.78, 0.30], [1.0, 1.0, 1.0]),
                        rc_world::BlockTint::Foliage => ([0.42, 0.74, 0.28], [0.42, 0.74, 0.28]),
                        _ => (base_tint, base_tint),
                    };
                    let height_ratio = match props.shape {
                        rc_world::BlockShape::Bed => 0.56,
                        rc_world::BlockShape::SlabBottom => {
                            if block_id == rc_data::blocks::ENCHANTING_TABLE {
                                0.75
                            } else {
                                0.50
                            }
                        }
                        _ => 1.0,
                    };
                    return Some(BlockIconFaces {
                        top_tile,
                        top_tint,
                        left_tile,
                        right_tile,
                        side_tint,
                        height_ratio,
                        gui_icon_uv: atlas.and_then(|a| a.gui_icon_atlas.get_uv(item.id)),
                    });
                }

                // Fallback before atlas/registry binding (unit tests / headless)
                if matches!(
                    item.id,
                    "torch"
                        | "tall_grass"
                        | "poppy"
                        | "redstone_torch"
                        | "redstone"
                        | "lever"
                        | "oak_door"
                        | "redstone_repeater"
                ) {
                    return None;
                }
                Some(BlockIconFaces {
                    top_tile: def_tile,
                    top_tint: base_tint,
                    left_tile: def_tile,
                    right_tile: def_tile,
                    side_tint: base_tint,
                    height_ratio: if item.id == "oak_slab" { 0.50 } else { 1.0 },
                    gui_icon_uv: atlas.and_then(|a| a.gui_icon_atlas.get_uv(item.id)),
                })
            })
            .collect()
    }

    pub fn bind_atlas(&mut self, atlas: &VanillaAtlas, registry: &rc_world::BlockRegistry) {
        self.resolved_tiles = self
            .catalog
            .iter()
            .map(|item| {
                atlas
                    .tile_index
                    .get(item.texture_key)
                    .copied()
                    .or_else(|| match item.action {
                        ItemAction::PlaceBlock(b) => {
                            registry.get(b).face_tiles.map(|ft| ft[4] as u32)
                        }
                        _ => None,
                    })
                    .unwrap_or(atlas.core.stone)
            })
            .collect();
        self.block_icon_faces = Self::build_block_icon_faces(
            &self.catalog,
            &self.resolved_tiles,
            Some(atlas),
            Some(registry),
        );
        self.hud_sprites = HudSpriteTiles {
            heart_container: atlas.tile_index.get("hud/heart/container").copied(),
            heart_container_blinking: atlas
                .tile_index
                .get("hud/heart/container_blinking")
                .copied(),
            heart_container_hardcore: atlas
                .tile_index
                .get("hud/heart/container_hardcore")
                .copied(),
            heart_container_hardcore_blinking: atlas
                .tile_index
                .get("hud/heart/container_hardcore_blinking")
                .copied(),
            heart_full: atlas.tile_index.get("hud/heart/full").copied(),
            heart_half: atlas.tile_index.get("hud/heart/half").copied(),
            heart_full_blinking: atlas.tile_index.get("hud/heart/full_blinking").copied(),
            heart_half_blinking: atlas.tile_index.get("hud/heart/half_blinking").copied(),
            heart_hardcore_full: atlas.tile_index.get("hud/heart/hardcore_full").copied(),
            heart_hardcore_half: atlas.tile_index.get("hud/heart/hardcore_half").copied(),
            heart_absorbing_full: atlas.tile_index.get("hud/heart/absorbing_full").copied(),
            heart_absorbing_half: atlas.tile_index.get("hud/heart/absorbing_half").copied(),
            heart_absorbing_hardcore_full: atlas
                .tile_index
                .get("hud/heart/absorbing_hardcore_full")
                .copied(),
            heart_absorbing_hardcore_half: atlas
                .tile_index
                .get("hud/heart/absorbing_hardcore_half")
                .copied(),
            heart_poisoned_full: atlas.tile_index.get("hud/heart/poisoned_full").copied(),
            heart_poisoned_half: atlas.tile_index.get("hud/heart/poisoned_half").copied(),
            heart_poisoned_hardcore_full: atlas
                .tile_index
                .get("hud/heart/poisoned_hardcore_full")
                .copied(),
            heart_poisoned_hardcore_half: atlas
                .tile_index
                .get("hud/heart/poisoned_hardcore_half")
                .copied(),
            heart_withered_full: atlas.tile_index.get("hud/heart/withered_full").copied(),
            heart_withered_half: atlas.tile_index.get("hud/heart/withered_half").copied(),
            heart_withered_hardcore_full: atlas
                .tile_index
                .get("hud/heart/withered_hardcore_full")
                .copied(),
            heart_withered_hardcore_half: atlas
                .tile_index
                .get("hud/heart/withered_hardcore_half")
                .copied(),
            heart_frozen_full: atlas.tile_index.get("hud/heart/frozen_full").copied(),
            heart_frozen_half: atlas.tile_index.get("hud/heart/frozen_half").copied(),
            heart_frozen_hardcore_full: atlas
                .tile_index
                .get("hud/heart/frozen_hardcore_full")
                .copied(),
            heart_frozen_hardcore_half: atlas
                .tile_index
                .get("hud/heart/frozen_hardcore_half")
                .copied(),
            heart_vehicle_container: atlas.tile_index.get("hud/heart/vehicle_container").copied(),
            heart_vehicle_full: atlas.tile_index.get("hud/heart/vehicle_full").copied(),
            heart_vehicle_half: atlas.tile_index.get("hud/heart/vehicle_half").copied(),
            armor_empty: atlas.tile_index.get("hud/armor_empty").copied(),
            armor_half: atlas.tile_index.get("hud/armor_half").copied(),
            armor_full: atlas.tile_index.get("hud/armor_full").copied(),
            food_empty: atlas.tile_index.get("hud/food_empty").copied(),
            food_half: atlas.tile_index.get("hud/food_half").copied(),
            food_full: atlas.tile_index.get("hud/food_full").copied(),
            food_empty_hunger: atlas.tile_index.get("hud/food_empty_hunger").copied(),
            food_half_hunger: atlas.tile_index.get("hud/food_half_hunger").copied(),
            food_full_hunger: atlas.tile_index.get("hud/food_full_hunger").copied(),
            air: atlas.tile_index.get("hud/air").copied(),
            air_bursting: atlas.tile_index.get("hud/air_bursting").copied(),
            air_empty: atlas.tile_index.get("hud/air_empty").copied(),
            jump_bar_bg: atlas.gui_sprites.get("hud/jump_bar_background").cloned(),
            jump_bar_progress: atlas.gui_sprites.get("hud/jump_bar_progress").cloned(),
            effect_bg: atlas.gui_sprites.get("hud/effect_background").cloned(),
            effect_bg_ambient: atlas
                .gui_sprites
                .get("hud/effect_background_ambient")
                .cloned(),
            mob_effect_icons: {
                let mut m = std::collections::HashMap::new();
                for key in [
                    "speed",
                    "jump_boost",
                    "night_vision",
                    "regeneration",
                    "water_breathing",
                    "haste",
                    "fire_resistance",
                    "poison",
                    "wither",
                    "absorption",
                    "hunger",
                ] {
                    if let Some(spr) = atlas.gui_sprites.get(&format!("mob_effect/{key}")) {
                        m.insert(key, spr.clone());
                    }
                }
                m
            },
            hotbar: atlas.gui_sprites.get("hud/hotbar").cloned(),
            hotbar_selection: atlas.gui_sprites.get("hud/hotbar_selection").cloned(),
            xp_bg: atlas
                .gui_sprites
                .get("hud/experience_bar_background")
                .cloned(),
            xp_progress: atlas
                .gui_sprites
                .get("hud/experience_bar_progress")
                .cloned(),
            crosshair: atlas.gui_sprites.get("hud/crosshair").cloned(),
            scroller: atlas
                .gui_sprites
                .get("container/creative_inventory/scroller")
                .cloned(),
            recipe_book_button: atlas.gui_sprites.get("gui/recipe_book_button").cloned(),
            recipe_book_panel: atlas.gui_sprites.get("gui/recipe_book/panel").cloned(),
            recipe_book_tab: atlas.gui_sprites.get("gui/recipe_book/tab").cloned(),
            recipe_book_tab_selected: atlas
                .gui_sprites
                .get("gui/recipe_book/tab_selected")
                .cloned(),
            recipe_book_slot_craftable: atlas
                .gui_sprites
                .get("gui/recipe_book/slot_craftable")
                .cloned(),
            recipe_book_slot_uncraftable: atlas
                .gui_sprites
                .get("gui/recipe_book/slot_uncraftable")
                .cloned(),
            recipe_book_filter_enabled: atlas
                .gui_sprites
                .get("gui/recipe_book/filter_enabled")
                .cloned(),
            recipe_book_filter_disabled: atlas
                .gui_sprites
                .get("gui/recipe_book/filter_disabled")
                .cloned(),
            inv_panel_crafting_table: atlas
                .gui_sprites
                .get("gui/container/crafting_table")
                .cloned(),
            inv_panel_furnace: atlas.gui_sprites.get("gui/container/furnace").cloned(),
            inv_panel_chest: atlas.gui_sprites.get("gui/container/chest").cloned(),
            furnace_lit_progress: atlas.gui_sprites.get("gui/furnace/lit_progress").cloned(),
            furnace_burn_progress: atlas.gui_sprites.get("gui/furnace/burn_progress").cloned(),
            inv_panel_villager: atlas.gui_sprites.get("gui/container/villager").cloned(),
            inv_panel_brewing_stand: atlas
                .gui_sprites
                .get("gui/container/brewing_stand")
                .cloned(),
            inv_panel_smithing: atlas.gui_sprites.get("gui/container/smithing").cloned(),
            inv_panel_generic_54: atlas.gui_sprites.get("gui/container/generic_54").cloned(),
            inv_panel_hopper: atlas.gui_sprites.get("gui/container/hopper").cloned(),
            inv_panel_dispenser: atlas.gui_sprites.get("gui/container/dispenser").cloned(),
            inv_panel_anvil: atlas.gui_sprites.get("gui/container/anvil").cloned(),
            inv_panel_enchanting_table: atlas
                .gui_sprites
                .get("gui/container/enchanting_table")
                .cloned(),
            inv_panel_beacon: atlas.gui_sprites.get("gui/container/beacon").cloned(),
            inv_panel_stonecutter: atlas.gui_sprites.get("gui/container/stonecutter").cloned(),
            inv_panel_loom: atlas.gui_sprites.get("gui/container/loom").cloned(),
            inv_panel_grindstone: atlas.gui_sprites.get("gui/container/grindstone").cloned(),
            inv_panel_cartography_table: atlas
                .gui_sprites
                .get("gui/container/cartography_table")
                .cloned(),
            inv_panel_crafter: atlas.gui_sprites.get("gui/container/crafter").cloned(),
            anvil_error: atlas.gui_sprites.get("gui/anvil/error").cloned(),
            anvil_text_field: atlas.gui_sprites.get("gui/anvil/text_field").cloned(),
            enchant_slot: atlas.gui_sprites.get("gui/enchanting/slot").cloned(),
            enchant_slot_highlighted: atlas
                .gui_sprites
                .get("gui/enchanting/slot_highlighted")
                .cloned(),
            enchant_slot_disabled: atlas
                .gui_sprites
                .get("gui/enchanting/slot_disabled")
                .cloned(),
            enchant_levels: [
                atlas.gui_sprites.get("gui/enchanting/level_1").cloned(),
                atlas.gui_sprites.get("gui/enchanting/level_2").cloned(),
                atlas.gui_sprites.get("gui/enchanting/level_3").cloned(),
            ],
            brewing_fuel_length: atlas.gui_sprites.get("gui/brewing/fuel_length").cloned(),
            brewing_brew_progress: atlas.gui_sprites.get("gui/brewing/brew_progress").cloned(),
            brewing_bubbles: atlas.gui_sprites.get("gui/brewing/bubbles").cloned(),
            villager_trade_arrow: atlas.gui_sprites.get("gui/villager/trade_arrow").cloned(),
            villager_trade_arrow_out_of_stock: atlas
                .gui_sprites
                .get("gui/villager/trade_arrow_out_of_stock")
                .cloned(),
            villager_discount_strike: atlas
                .gui_sprites
                .get("gui/villager/discount_strikethrough")
                .cloned(),
            villager_scroller: atlas.gui_sprites.get("gui/villager/scroller").cloned(),
            pack_icons: atlas
                .gui_sprites
                .iter()
                .filter_map(|(k, v)| {
                    k.strip_prefix("gui/pack_icon/")
                        .map(|id| (id.to_owned(), v.clone()))
                })
                .collect(),
            splash_text: atlas.pick_splash_text(),
            server_favicons: std::collections::HashMap::new(),
            unknown_server_icon: atlas.gui_sprites.get("gui/misc/unknown_server").cloned(),
            server_ping_5: atlas.gui_sprites.get("gui/server_list/ping_5").cloned(),
            server_ping_3: atlas.gui_sprites.get("gui/server_list/ping_3").cloned(),
            server_ping_1: atlas.gui_sprites.get("gui/server_list/ping_1").cloned(),
            server_pinging: atlas.gui_sprites.get("gui/server_list/pinging_1").cloned(),
            server_unreachable: atlas
                .gui_sprites
                .get("gui/server_list/unreachable")
                .cloned(),
            advancements_window: atlas.gui_sprites.get("gui/advancements/window").cloned(),
            book_panel: atlas.gui_sprites.get("gui/book/panel").cloned(),
            social_bg: atlas.gui_sprites.get("gui/social/background").cloned(),
            social_mute_btn: atlas.gui_sprites.get("gui/social/mute_button").cloned(),
            social_unmute_btn: atlas.gui_sprites.get("gui/social/unmute_button").cloned(),
            popup_bg: atlas.gui_sprites.get("gui/popup/background").cloned(),
            boss_bar_bg: [
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/pink_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/blue_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/red_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/green_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/yellow_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/purple_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/white_background")
                    .cloned(),
            ],
            boss_bar_progress: [
                atlas.gui_sprites.get("gui/boss_bar/pink_progress").cloned(),
                atlas.gui_sprites.get("gui/boss_bar/blue_progress").cloned(),
                atlas.gui_sprites.get("gui/boss_bar/red_progress").cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/green_progress")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/yellow_progress")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/purple_progress")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/white_progress")
                    .cloned(),
            ],
            boss_bar_notch_bg: [
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/notched_6_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/notched_10_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/notched_12_background")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/notched_20_background")
                    .cloned(),
            ],
            boss_bar_notch_progress: [
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/notched_6_progress")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/notched_10_progress")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/notched_12_progress")
                    .cloned(),
                atlas
                    .gui_sprites
                    .get("gui/boss_bar/notched_20_progress")
                    .cloned(),
            ],
            tooltip_bg: atlas.gui_sprites.get("gui/tooltip/background").cloned(),
            tooltip_frame: atlas.gui_sprites.get("gui/tooltip/frame").cloned(),
            potion_overlay: atlas.tile_index.get("item/potion_overlay").copied(),
            potion_bottle: atlas.tile_index.get("item/potion").copied(),
            splash_potion_bottle: atlas.tile_index.get("item/splash_potion").copied(),
            lingering_potion_bottle: atlas.tile_index.get("item/lingering_potion").copied(),
            tipped_arrow_head: atlas.tile_index.get("item/tipped_arrow_head").copied(),
            tipped_arrow_base: atlas.tile_index.get("item/tipped_arrow_base").copied(),
            leather_overlays: [
                atlas.tile_index.get("item/leather_helmet_overlay").copied(),
                atlas
                    .tile_index
                    .get("item/leather_chestplate_overlay")
                    .copied(),
                atlas
                    .tile_index
                    .get("item/leather_leggings_overlay")
                    .copied(),
                atlas.tile_index.get("item/leather_boots_overlay").copied(),
            ],
            firework_star_overlay: atlas.tile_index.get("item/firework_star_overlay").copied(),
            crosshair_attack_bg: atlas
                .gui_sprites
                .get("gui/hud/crosshair_attack_indicator_background")
                .cloned(),
            crosshair_attack_progress: atlas
                .gui_sprites
                .get("gui/hud/crosshair_attack_indicator_progress")
                .cloned(),
            crosshair_attack_full: atlas
                .gui_sprites
                .get("gui/hud/crosshair_attack_indicator_full")
                .cloned(),
            hotbar_attack_bg: atlas
                .gui_sprites
                .get("gui/hud/hotbar_attack_indicator_background")
                .cloned(),
            hotbar_attack_progress: atlas
                .gui_sprites
                .get("gui/hud/hotbar_attack_indicator_progress")
                .cloned(),
            slot_armor: [
                atlas.tile_index.get("gui/slot_helmet").copied(),
                atlas.tile_index.get("gui/slot_chestplate").copied(),
                atlas.tile_index.get("gui/slot_leggings").copied(),
                atlas.tile_index.get("gui/slot_boots").copied(),
            ],
            slot_shield: atlas.tile_index.get("gui/slot_shield").copied(),
            equipped_armor: [
                atlas.tile_index.get("item/leather_helmet").copied(),
                atlas.tile_index.get("item/leather_chestplate").copied(),
                atlas.tile_index.get("item/leather_leggings").copied(),
                atlas.tile_index.get("item/leather_boots").copied(),
                atlas.tile_index.get("item/iron_helmet").copied(),
                atlas.tile_index.get("item/iron_chestplate").copied(),
                atlas.tile_index.get("item/iron_leggings").copied(),
                atlas.tile_index.get("item/iron_boots").copied(),
                atlas.tile_index.get("item/golden_helmet").copied(),
                atlas.tile_index.get("item/golden_chestplate").copied(),
                atlas.tile_index.get("item/golden_leggings").copied(),
                atlas.tile_index.get("item/golden_boots").copied(),
                atlas.tile_index.get("item/diamond_helmet").copied(),
                atlas.tile_index.get("item/diamond_chestplate").copied(),
                atlas.tile_index.get("item/diamond_leggings").copied(),
                atlas.tile_index.get("item/diamond_boots").copied(),
            ],
            inv_panel_survival: atlas.gui_sprites.get("gui/container/inventory").cloned(),
            inv_panel_creative_items: atlas
                .gui_sprites
                .get("gui/container/creative_items")
                .cloned(),
            inv_panel_creative_survival: atlas
                .gui_sprites
                .get("gui/container/creative_inventory")
                .cloned(),
            tab_top_sel: [
                atlas.gui_sprites.get("gui/tab_top_sel_1").cloned(),
                atlas.gui_sprites.get("gui/tab_top_sel_2").cloned(),
                atlas.gui_sprites.get("gui/tab_top_sel_7").cloned(),
            ],
            tab_top_unsel: [
                atlas.gui_sprites.get("gui/tab_top_unsel_1").cloned(),
                atlas.gui_sprites.get("gui/tab_top_unsel_2").cloned(),
                atlas.gui_sprites.get("gui/tab_top_unsel_7").cloned(),
            ],
            tab_bot_sel: [
                atlas.gui_sprites.get("gui/tab_bot_sel_1").cloned(),
                atlas.gui_sprites.get("gui/tab_bot_sel_2").cloned(),
                atlas.gui_sprites.get("gui/tab_bot_sel_7").cloned(),
            ],
            tab_bot_unsel: [
                atlas.gui_sprites.get("gui/tab_bot_unsel_1").cloned(),
                atlas.gui_sprites.get("gui/tab_bot_unsel_2").cloned(),
                atlas.gui_sprites.get("gui/tab_bot_unsel_7").cloned(),
            ],
            steve_head: atlas.tile_index.get("entity/steve_head").copied(),
            steve_body: atlas.tile_index.get("entity/steve_body").copied(),
            steve_arm: atlas.tile_index.get("entity/steve_arm").copied(),
            steve_leg: atlas.tile_index.get("entity/steve_leg").copied(),
            title_minecraft: atlas.gui_sprites.get("gui/title/minecraft").cloned(),
            title_edition: atlas.gui_sprites.get("gui/title/edition").cloned(),
            widget_button: atlas.gui_sprites.get("gui/widget/button").cloned(),
            widget_button_highlighted: atlas
                .gui_sprites
                .get("gui/widget/button_highlighted")
                .cloned(),
            widget_button_disabled: atlas.gui_sprites.get("gui/widget/button_disabled").cloned(),
            widget_slider: atlas.gui_sprites.get("gui/widget/slider").cloned(),
            widget_slider_highlighted: atlas
                .gui_sprites
                .get("gui/widget/slider_highlighted")
                .cloned(),
            widget_slider_handle: atlas.gui_sprites.get("gui/widget/slider_handle").cloned(),
            widget_slider_handle_highlighted: atlas
                .gui_sprites
                .get("gui/widget/slider_handle_highlighted")
                .cloned(),
            widget_text_field: atlas.gui_sprites.get("gui/widget/text_field").cloned(),
            widget_text_field_highlighted: atlas
                .gui_sprites
                .get("gui/widget/text_field_highlighted")
                .cloned(),
            widget_scroller: atlas.gui_sprites.get("gui/widget/scroller").cloned(),
            widget_scroller_bg: atlas
                .gui_sprites
                .get("gui/widget/scroller_background")
                .cloned(),
            header_separator: atlas.gui_sprites.get("gui/header_separator").cloned(),
            footer_separator: atlas.gui_sprites.get("gui/footer_separator").cloned(),
            toast_advancement: atlas.gui_sprites.get("gui/toast/advancement").cloned(),
            toast_recipe: atlas.gui_sprites.get("gui/toast/recipe").cloned(),
            toast_system: atlas.gui_sprites.get("gui/toast/system").cloned(),
            grass_block_faces: match (
                atlas.tile_index.get("block/grass_block_top").copied(),
                atlas.tile_index.get("block/grass_block_side").copied(),
            ) {
                (Some(top_tile), Some(side_tile)) => Some(BlockIconFaces {
                    top_tile,
                    top_tint: [0.56, 0.85, 0.36],
                    left_tile: side_tile,
                    right_tile: side_tile,
                    side_tint: [1.0, 1.0, 1.0],
                    height_ratio: 1.0,
                    gui_icon_uv: atlas.gui_icon_atlas.get_uv("grass_block"),
                }),
                _ => None,
            },
            icon_language: atlas.gui_sprites.get("gui/icon/language").cloned(),
            icon_accessibility: atlas.gui_sprites.get("gui/icon/accessibility").cloned(),
            tab_cyan_wool: atlas.tile_index.get("block/cyan_wool").copied(),
            tab_oak_sign: atlas.tile_index.get("item/oak_sign").copied(),
            tab_bookshelf: atlas.tile_index.get("block/bookshelf").copied(),
            tab_oak_planks: atlas.tile_index.get("block/oak_planks").copied(),
            tab_compass: atlas.tile_index.get("item/compass_16").copied(),
            tab_diamond_shovel: atlas.tile_index.get("item/diamond_shovel").copied(),
            tab_netherite_sword: atlas.tile_index.get("item/netherite_sword").copied(),
            tab_apple: atlas.tile_index.get("item/apple").copied(),
            tab_pig_spawn_egg: atlas.tile_index.get("item/pig_spawn_egg").copied(),
            creative_tabs: build_creative_tabs_from_jar(atlas),
        };
        self.atlas_bound = true;
    }

    pub fn block_icon_faces(&self, catalog_idx: usize) -> Option<BlockIconFaces> {
        self.block_icon_faces.get(catalog_idx).copied().flatten()
    }

    pub fn icon_tint(&self, catalog_idx: usize) -> [f32; 3] {
        let Some(def) = self.catalog.get(catalog_idx) else {
            return [1.0; 3];
        };
        if !self.atlas_bound {
            return def.tint;
        }
        // Keep intentional tints on biome-grayscale plants & potions; use full white for real Vanilla sprites
        if matches!(def.id, "oak_leaves" | "tall_grass" | "chest") || def.id.starts_with("potion_")
        {
            def.tint
        } else {
            [1.0, 1.0, 1.0]
        }
    }

    /// Decrements durability on the currently selected tool (Vanilla 2px durability bar).
    /// Returns `true` when the tool shatters at 0 durability.
    pub fn damage_selected_tool(&mut self, wear: f32) -> bool {
        if self.mode == GameMode::Creative {
            return false;
        }
        let is_tool = self
            .selected_item()
            .map(|d| d.is_tool_shape)
            .unwrap_or(false);
        if !is_tool {
            return false;
        }
        let unbreaking = self.armor_loadout.unbreaking as f32;
        let eff_wear = wear / (1.0 + unbreaking * 0.5);
        let slot = self.selected_slot;
        let cur = self.hotbar_durability[slot].unwrap_or(1.0);
        let next = (cur - eff_wear).clamp(0.0, 1.0);
        if next <= 0.001 {
            self.hotbar[slot] = None;
            self.hotbar_durability[slot] = None;
            self.anvil_prior_work[slot] = 0;
            true
        } else {
            self.hotbar_durability[slot] = Some(next);
            false
        }
    }

    pub fn selected_item(&self) -> Option<&ItemDef> {
        let stack = self.hotbar[self.selected_slot].as_ref()?;
        self.catalog.get(stack.catalog_idx)
    }

    pub fn selected_item_name(&self) -> &'static str {
        self.selected_item().map(|d| d.name).unwrap_or("")
    }

    pub fn held_tool(&self) -> (ToolKind, ToolTier) {
        match self.selected_item().map(|d| d.action) {
            Some(ItemAction::Tool { kind, tier }) => (kind, tier),
            _ => (ToolKind::Hand, ToolTier::None),
        }
    }

    pub fn tile_for_catalog(&self, idx: usize) -> u32 {
        self.resolved_tiles.get(idx).copied().unwrap_or(0)
    }

    pub fn equip_catalog_item(&mut self, catalog_idx: usize) {
        if let Some(def) = self.catalog.get(catalog_idx) {
            let count = match def.action {
                ItemAction::Tool { .. } => 1,
                ItemAction::Potion(_, _) => 4,
                ItemAction::Food { .. } => 16,
                _ => def.max_stack,
            };
            if self
                .cursor_item
                .as_ref()
                .map(|c| c.catalog_idx == catalog_idx)
                .unwrap_or(false)
            {
                self.cursor_item = None;
            } else {
                self.cursor_item = None;
                self.hotbar[self.selected_slot] = Some(ItemStack {
                    catalog_idx,
                    count,
                    components: None,
                });
                self.pickup_pop_timer[self.selected_slot] = 0.25;
            }
        }
    }

    /// Add `count` of `item_id` into matching stacks or the first empty hotbar/storage slot.
    pub fn give_item(&mut self, item_id: &str, mut count: u8) -> bool {
        let Some(cat_idx) = self.find_catalog_idx(item_id) else {
            return false;
        };
        let max_stack = self.catalog[cat_idx].max_stack;

        // 1. Top up existing stacks in hotbar then storage
        for (idx, slot) in self
            .hotbar
            .iter_mut()
            .chain(self.storage.iter_mut())
            .enumerate()
        {
            if count == 0 {
                return true;
            }
            if let Some(st) = slot.as_mut() {
                if st.catalog_idx == cat_idx && st.count < max_stack {
                    let add = (max_stack - st.count).min(count);
                    st.count += add;
                    count -= add;
                    if idx < 9 {
                        self.pickup_pop_timer[idx] = 0.25;
                    }
                }
            }
        }
        // 2. Place in empty slots
        for (idx, slot) in self
            .hotbar
            .iter_mut()
            .chain(self.storage.iter_mut())
            .enumerate()
        {
            if count == 0 {
                return true;
            }
            if slot.is_none() {
                let add = max_stack.min(count);
                *slot = Some(ItemStack {
                    catalog_idx: cat_idx,
                    count: add,
                    components: None,
                });
                count -= add;
                if idx < 9 {
                    self.pickup_pop_timer[idx] = 0.25;
                }
            }
        }
        count == 0
    }

    pub fn count_item(&self, item_id: &str) -> u32 {
        let Some(cat_idx) = self.find_catalog_idx(item_id) else {
            return 0;
        };
        self.hotbar
            .iter()
            .chain(self.storage.iter())
            .filter_map(|s| s.as_ref())
            .filter(|s| s.catalog_idx == cat_idx)
            .map(|s| s.count as u32)
            .sum()
    }

    pub fn can_fit_item(&self, def_id: usize, count: u8) -> bool {
        let Some(def) = self.catalog.get(def_id) else {
            return false;
        };
        if count == 0 {
            return true;
        }
        let max_stack = def.max_stack.min(64);
        let mut capacity: u32 = 0;
        for slot in self.hotbar.iter().chain(self.storage.iter()) {
            match slot {
                None => capacity = capacity.saturating_add(max_stack as u32),
                Some(st) if st.catalog_idx == def_id && st.count < max_stack => {
                    capacity = capacity.saturating_add((max_stack - st.count) as u32);
                }
                _ => {}
            }
            if capacity >= count as u32 {
                return true;
            }
        }
        false
    }

    pub fn consume_item(&mut self, item_id: &str, mut needed: u8) -> bool {
        if self.count_item(item_id) < needed as u32 {
            return false;
        }
        let Some(cat_idx) = self.find_catalog_idx(item_id) else {
            return false;
        };
        for slot in self.hotbar.iter_mut().chain(self.storage.iter_mut()) {
            if needed == 0 {
                break;
            }
            if let Some(st) = slot.as_mut() {
                if st.catalog_idx == cat_idx {
                    if st.count > needed {
                        st.count -= needed;
                        needed = 0;
                    } else {
                        needed -= st.count;
                        *slot = None;
                    }
                }
            }
        }
        needed == 0
    }

    /// Decrements durability on the off-hand shield when blocking an attack.
    /// Returns `true` if the shield shatters at 0 durability.
    pub fn damage_offhand_shield(&mut self, wear: f32) -> bool {
        if self.mode == GameMode::Creative {
            return false;
        }
        let unbreaking = self.armor_loadout.unbreaking as f32;
        let eff_wear = wear / (1.0 + unbreaking * 0.5);
        let cur = self.offhand_durability.unwrap_or(1.0);
        let next = (cur - eff_wear).clamp(0.0, 1.0);
        if next <= 0.001 {
            self.offhand_durability = None;
            true
        } else {
            self.offhand_durability = Some(next);
            false
        }
    }

    pub fn add_effect_ambient(
        &mut self,
        kind: StatusEffectKind,
        duration_secs: f32,
        ambient: bool,
    ) {
        if let Some(existing) = self.effects.iter_mut().find(|e| e.kind == kind) {
            existing.remaining_secs = existing.remaining_secs.max(duration_secs);
            existing.ambient = ambient;
        } else {
            self.effects.push(ActiveEffect {
                kind,
                remaining_secs: duration_secs,
                ambient,
            });
        }
    }

    pub fn remove_effect(&mut self, kind: StatusEffectKind) {
        self.effects.retain(|e| e.kind != kind);
    }

    pub fn add_effect(&mut self, kind: StatusEffectKind, duration_secs: f32) {
        self.add_effect_ambient(kind, duration_secs, false);
    }

    pub fn has_effect(&self, kind: StatusEffectKind) -> bool {
        self.effects
            .iter()
            .any(|e| e.kind == kind && e.remaining_secs > 0.0)
    }

    pub fn effect_remaining_secs(&self, kind: StatusEffectKind) -> f32 {
        self.effects
            .iter()
            .filter(|e| e.kind == kind && e.remaining_secs > 0.0)
            .map(|e| e.remaining_secs)
            .fold(0.0_f32, f32::max)
    }

    pub fn clear_effects(&mut self) {
        self.effects.clear();
    }

    /// Add discrete Vanilla XP orb points using the exact `xp_for_next_level` curve.
    pub fn add_xp_points(&mut self, points: u32) {
        let mut remaining = points as f32;
        if self.armor_loadout.mending > 0 {
            if let Some(dur) = self.hotbar_durability[self.selected_slot].as_mut() {
                if *dur < 1.0 {
                    let missing = 1.0 - *dur;
                    let xp_needed = missing / 0.02;
                    if remaining <= xp_needed {
                        *dur = (*dur + remaining * 0.02).min(1.0);
                        return;
                    }
                    *dur = 1.0;
                    remaining -= xp_needed;
                }
            }
        }
        while remaining > 0.0 {
            let needed = xp_for_next_level(self.xp_level).max(1) as f32;
            let to_next = (1.0 - self.xp_progress).max(0.0) * needed;
            if remaining >= to_next {
                remaining -= to_next;
                self.xp_level = self.xp_level.saturating_add(1);
                self.xp_progress = 0.0;
            } else {
                self.xp_progress = (self.xp_progress + remaining / needed).clamp(0.0, 0.9999);
                break;
            }
        }
    }

    /// Total accumulated Vanilla XP points matching `total_xp_for_level(self.xp_level)`.
    pub fn total_xp_points(&self) -> u32 {
        let base = total_xp_for_level(self.xp_level);
        let frac = (self.xp_progress.clamp(0.0, 1.0) * xp_for_next_level(self.xp_level) as f32)
            .floor() as u32;
        base.saturating_add(frac)
    }

    pub fn apply_damage(&mut self, amount: f32) -> bool {
        self.apply_damage_typed(amount, false)
    }

    pub fn apply_damage_typed(&mut self, amount: f32, is_fall: bool) -> bool {
        if self.mode == GameMode::Creative || !amount.is_finite() || amount <= 0.0 {
            return false;
        }
        let mitigated = self.armor_loadout.mitigate_damage(amount, is_fall).max(0.5);
        self.health = (self.health - mitigated).max(0.0);
        true
    }

    /// Fire/lava damage respecting active `FireResistance` status effect.
    pub fn apply_fire_damage(&mut self, amount: f32) -> bool {
        if self.has_effect(StatusEffectKind::FireResistance) {
            return false;
        }
        self.apply_damage_typed(amount, false)
    }

    pub fn sync_armor_points(&mut self) {
        self.armor = self.armor_loadout.total_defense();
    }

    /// Tick status effects, furnace smelting, underwater oxygen, hunger & natural regeneration.
    /// Register or clear an item cooldown from Java Play S2C `SetCooldown` (`0x17`).
    pub fn set_item_cooldown(&mut self, cooldown_group: &str, ticks: i32) {
        let key = cooldown_group
            .trim()
            .strip_prefix("minecraft:")
            .unwrap_or(cooldown_group.trim())
            .to_owned();
        if key.is_empty() {
            return;
        }
        if ticks <= 0 {
            self.item_cooldowns.remove(&key);
        } else {
            let secs = (ticks as f32 / 20.0).max(0.05);
            self.item_cooldowns.insert(key, (secs, secs));
        }
    }

    /// Returns remaining cooldown fraction `0.0..=1.0` for `item_id` if currently on cooldown.
    pub fn item_cooldown_fraction(&self, item_id: &str) -> Option<f32> {
        let key = item_id
            .trim()
            .strip_prefix("minecraft:")
            .unwrap_or(item_id.trim());
        let &(rem, total) = self.item_cooldowns.get(key)?;
        if total > 0.0 && rem > 0.0 {
            Some((rem / total).clamp(0.0, 1.0))
        } else {
            None
        }
    }

    /// Resolve a catalog item index by ID (stripping optional `minecraft:` prefix).
    pub fn resolve_catalog_idx(&self, raw_id: &str) -> Option<usize> {
        let key = raw_id
            .trim()
            .strip_prefix("minecraft:")
            .unwrap_or(raw_id.trim());
        if let Some(num_str) = key.strip_prefix("#id:") {
            if let Ok(idx) = num_str.parse::<usize>() {
                if !self.catalog.is_empty() {
                    return Some(idx.min(self.catalog.len() - 1));
                }
            }
        }
        self.catalog.iter().position(|d| d.id == key)
    }

    /// W65: Exact Vanilla Java 1.9+ / 26.4.1 weapon attack speed (attacks/second) for the currently held item.
    pub fn held_attack_speed_hz(&self) -> f32 {
        let Some(stack) = self.hotbar.get(self.selected_slot).and_then(|s| s.as_ref()) else {
            return 4.0;
        };
        let Some(def) = self.catalog.get(stack.catalog_idx) else {
            return 4.0;
        };
        let id = def.id;
        if id.ends_with("_sword") {
            1.6
        } else if id == "wooden_axe" || id == "stone_axe" {
            0.8
        } else if id == "iron_axe" {
            0.9
        } else if id.ends_with("_axe") {
            1.0
        } else if id == "trident" {
            1.1
        } else if id == "mace" {
            0.6
        } else if id.ends_with("_pickaxe") {
            1.2
        } else if id.ends_with("_shovel") || id == "wooden_hoe" || id == "golden_hoe" {
            1.0
        } else if id == "stone_hoe" {
            2.0
        } else if id == "iron_hoe" {
            3.0
        } else {
            4.0
        }
    }

    pub fn tick(&mut self, dt: f32, underwater: bool, sprinting: bool) {
        if dt > 0.0 && !self.item_cooldowns.is_empty() {
            self.item_cooldowns.retain(|_, (rem, _)| {
                *rem -= dt;
                *rem > 0.0
            });
        }
        for eff in &mut self.effects {
            eff.remaining_secs -= dt;
        }
        self.effects.retain(|e| e.remaining_secs > 0.0);
        for t in &mut self.pickup_pop_timer {
            if *t > 0.0 {
                *t = (*t - dt).max(0.0);
            }
        }

        self.tick_furnace(dt);
        self.brewing_stand.step(dt);
        if self.brewing_stand.ingredient.is_none() {
            let mut collected_count = 0u32;
            for slot_idx in 0..3 {
                if let Some(id) = self.brewing_stand.bottles[slot_idx] {
                    if id != "water_bottle" && id != "awkward_potion" {
                        let catalog_id = match id {
                            "potion_swiftness"
                            | "potion_swiftness_extended"
                            | "potion_swiftness_ii" => "potion_speed",
                            "potion_fire_res_extended" => "potion_fire_res",
                            "potion_night_vision_extended" => "potion_night_vision",
                            other => other,
                        };
                        if let Some(idx) = self.find_catalog_idx(catalog_id) {
                            if self.can_fit_item(idx, 1) {
                                self.give_item(catalog_id, 1);
                                self.brewing_stand.bottles[slot_idx] = None;
                                collected_count += 1;
                            }
                        }
                    }
                }
            }
            if collected_count > 0 {
                self.add_xp_points(collected_count.saturating_mul(3));
            }
        }

        if self.mode == GameMode::Creative {
            self.air = 20.0;
            self.health = self.max_health;
            self.hunger = 20.0;
            self.saturation = 20.0;
            return;
        }

        if underwater && !self.has_effect(StatusEffectKind::WaterBreathing) {
            self.air = (self.air - dt * 1.6).max(0.0);
            if self.air <= 0.0 {
                self.health = (self.health - dt * 1.5).max(0.0);
            }
        } else {
            self.air = (self.air + dt * 5.0).min(20.0);
        }

        if sprinting {
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - dt * 0.10).max(0.0);
            } else {
                self.hunger = (self.hunger - dt * 0.06).max(0.0);
            }
        }

        self.regen_accum += dt;
        if self.regen_accum >= 1.0 {
            self.regen_accum -= 1.0;
            if self.has_effect(StatusEffectKind::Poison) && self.health > 1.0 {
                self.health = (self.health - 1.0).max(1.0);
            }
            if self.has_effect(StatusEffectKind::Wither) && self.health > 0.0 {
                self.health = (self.health - 1.0).max(0.0);
            }
            if self.has_effect(StatusEffectKind::Regeneration) {
                self.health = (self.health + 1.5).min(self.max_health);
            } else if self.hunger >= 20.0 && self.saturation > 0.0 && self.health < self.max_health
            {
                self.health = (self.health + 1.5).min(self.max_health);
                self.saturation = (self.saturation - 0.6).max(0.0);
            } else if self.hunger >= 18.0 && self.health < self.max_health {
                self.health = (self.health + 0.5).min(self.max_health);
                if self.saturation > 0.0 {
                    self.saturation = (self.saturation - 0.15).max(0.0);
                } else {
                    self.hunger = (self.hunger - 0.15).max(0.0);
                }
            } else if self.hunger <= 0.0 && self.health > 1.0 {
                self.health = (self.health - 0.5).max(1.0);
            }
        }
    }

    pub fn filtered_catalog_indices(&self) -> Vec<usize> {
        self.catalog
            .iter()
            .enumerate()
            .filter(|(_, d)| match self.active_tab {
                1 => d.category == ItemCategory::Blocks,
                2 => d.category == ItemCategory::Tools,
                3 => d.category == ItemCategory::Materials,
                4 => d.category == ItemCategory::FoodAndPotions,
                _ => true,
            })
            .map(|(i, _)| i)
            .collect()
    }
}

impl Default for PlayerInventory {
    fn default() -> Self {
        Self::new()
    }
}
