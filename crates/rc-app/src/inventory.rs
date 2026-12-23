//! Player inventory, survival vitals, status effects, 2x2/3x3 crafting,
//! and interactive Furnace smelting powered by `rc-data`.

use rc_data::blocks::{ToolKind, ToolTier};
pub use rc_data::items::{ItemAction, ItemCategory, ItemDef, StatusEffectKind};
use rc_data::items::build_vanilla_item_catalog;
use rc_data::recipes::{CRAFT_RECIPES, CraftRecipe, find_smelt_recipe, fuel_burn_secs};

use crate::assets::VanillaAtlas;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum GameMode {
    Survival,
    Creative,
}

#[derive(Clone, Debug)]
pub struct ActiveEffect {
    pub kind: StatusEffectKind,
    pub remaining_secs: f32,
}

#[derive(Copy, Clone, Debug)]
pub struct BlockIconFaces {
    pub top_tile: u32,
    pub top_tint: [f32; 3],
    pub left_tile: u32,
    pub right_tile: u32,
    pub side_tint: [f32; 3],
    pub height_ratio: f32,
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
    pub heart_full: Option<u32>,
    pub heart_half: Option<u32>,
    pub armor_empty: Option<u32>,
    pub armor_half: Option<u32>,
    pub armor_full: Option<u32>,
    pub food_empty: Option<u32>,
    pub food_half: Option<u32>,
    pub food_full: Option<u32>,
    pub air: Option<u32>,
    pub hotbar: Option<crate::assets::TiledGuiSprite>,
    pub hotbar_selection: Option<crate::assets::TiledGuiSprite>,
    pub xp_bg: Option<crate::assets::TiledGuiSprite>,
    pub xp_progress: Option<crate::assets::TiledGuiSprite>,
    pub crosshair: Option<crate::assets::TiledGuiSprite>,
    pub scroller: Option<crate::assets::TiledGuiSprite>,
    pub recipe_book_button: Option<crate::assets::TiledGuiSprite>,
    pub recipe_book_panel: Option<crate::assets::TiledGuiSprite>,
    pub recipe_book_tab: Option<crate::assets::TiledGuiSprite>,
    pub recipe_book_tab_selected: Option<crate::assets::TiledGuiSprite>,
    pub recipe_book_slot_craftable: Option<crate::assets::TiledGuiSprite>,
    pub recipe_book_slot_uncraftable: Option<crate::assets::TiledGuiSprite>,
    pub recipe_book_filter_enabled: Option<crate::assets::TiledGuiSprite>,
    pub recipe_book_filter_disabled: Option<crate::assets::TiledGuiSprite>,
    pub inv_panel_crafting_table: Option<crate::assets::TiledGuiSprite>,
    pub inv_panel_furnace: Option<crate::assets::TiledGuiSprite>,
    pub inv_panel_chest: Option<crate::assets::TiledGuiSprite>,
    pub furnace_lit_progress: Option<crate::assets::TiledGuiSprite>,
    pub furnace_burn_progress: Option<crate::assets::TiledGuiSprite>,
    pub inv_panel_villager: Option<crate::assets::TiledGuiSprite>,
    pub inv_panel_brewing_stand: Option<crate::assets::TiledGuiSprite>,
    pub inv_panel_smithing: Option<crate::assets::TiledGuiSprite>,
    pub unknown_server_icon: Option<crate::assets::TiledGuiSprite>,
    pub server_ping_5: Option<crate::assets::TiledGuiSprite>,
    pub server_ping_3: Option<crate::assets::TiledGuiSprite>,
    pub server_ping_1: Option<crate::assets::TiledGuiSprite>,
    pub server_pinging: Option<crate::assets::TiledGuiSprite>,
    pub server_unreachable: Option<crate::assets::TiledGuiSprite>,
    pub advancements_window: Option<crate::assets::TiledGuiSprite>,
    pub book_panel: Option<crate::assets::TiledGuiSprite>,
    pub social_bg: Option<crate::assets::TiledGuiSprite>,
    pub social_mute_btn: Option<crate::assets::TiledGuiSprite>,
    pub social_unmute_btn: Option<crate::assets::TiledGuiSprite>,
    pub popup_bg: Option<crate::assets::TiledGuiSprite>,
    pub potion_overlay: Option<u32>,
    pub slot_armor: [Option<u32>; 4],
    pub slot_shield: Option<u32>,
    /// Official `item/<tier>_<slot>` tiles indexed as `[tier_idx * 4 + slot_idx]`
    /// (`tier_idx`: 0=Leather, 1=Iron, 2=Gold, 3=Diamond; `slot_idx`: 0=Helmet, 1=Chest, 2=Legs, 3=Boots).
    pub equipped_armor: [Option<u32>; 16],
    // Official 26.4.1 container panels & creative tabs
    pub inv_panel_survival: Option<crate::assets::TiledGuiSprite>,
    pub inv_panel_creative_items: Option<crate::assets::TiledGuiSprite>,
    pub inv_panel_creative_survival: Option<crate::assets::TiledGuiSprite>,
    pub tab_top_sel: [Option<crate::assets::TiledGuiSprite>; 3],
    pub tab_top_unsel: [Option<crate::assets::TiledGuiSprite>; 3],
    pub tab_bot_sel: [Option<crate::assets::TiledGuiSprite>; 3],
    pub tab_bot_unsel: [Option<crate::assets::TiledGuiSprite>; 3],
    // Official 26.4.1 Steve skin parts
    pub steve_head: Option<u32>,
    pub steve_body: Option<u32>,
    pub steve_arm: Option<u32>,
    pub steve_leg: Option<u32>,
    // Official 26.4.1 Main Menu title, buttons, and icons
    pub title_minecraft: Option<crate::assets::TiledGuiSprite>,
    pub title_edition: Option<crate::assets::TiledGuiSprite>,
    pub widget_button: Option<crate::assets::TiledGuiSprite>,
    pub widget_button_highlighted: Option<crate::assets::TiledGuiSprite>,
    pub widget_button_disabled: Option<crate::assets::TiledGuiSprite>,
    pub toast_advancement: Option<crate::assets::TiledGuiSprite>,
    pub toast_recipe: Option<crate::assets::TiledGuiSprite>,
    pub toast_system: Option<crate::assets::TiledGuiSprite>,
    pub grass_block_faces: Option<BlockIconFaces>,
    pub icon_language: Option<crate::assets::TiledGuiSprite>,
    pub icon_accessibility: Option<crate::assets::TiledGuiSprite>,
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
}

/// 1.21.2 Bundle interactive storage state (up to 64 weight units + selectable sub-slot).
#[derive(Clone, Debug, Default)]
pub struct BundleContents {
    pub items: Vec<(String, u8)>,
    pub selected_idx: usize,
}

impl BundleContents {
    pub fn weight(&self) -> u8 {
        self.items.iter().map(|(_, c)| *c).fold(0u8, |acc, c| acc.saturating_add(c)).min(64)
    }

    pub fn cycle_selection(&mut self, delta: i32) {
        if self.items.is_empty() {
            self.selected_idx = 0;
            return;
        }
        let len = self.items.len() as i32;
        self.selected_idx = (self.selected_idx as i32 + delta).rem_euclid(len) as usize;
    }
}

#[derive(Copy, Clone, Debug)]
pub struct VillagerTradeOffer {
    pub label: &'static str,
    pub cost_id: &'static str,
    pub cost_qty: u8,
    pub reward_id: &'static str,
    pub reward_qty: u8,
}

pub const VILLAGER_TRADES: &[VillagerTradeOffer] = &[
    VillagerTradeOffer { label: "15x 小麦 -> 1x 绿宝石", cost_id: "wheat", cost_qty: 15, reward_id: "emerald", reward_qty: 1 },
    VillagerTradeOffer { label: "15x 煤炭 -> 1x 绿宝石", cost_id: "coal", cost_qty: 15, reward_id: "emerald", reward_qty: 1 },
    VillagerTradeOffer { label: "1x 绿宝石 -> 4x 面包", cost_id: "emerald", cost_qty: 1, reward_id: "bread", reward_qty: 4 },
    VillagerTradeOffer { label: "3x 绿宝石 -> 铁镐", cost_id: "emerald", cost_qty: 3, reward_id: "iron_pickaxe", reward_qty: 1 },
    VillagerTradeOffer { label: "5x 绿宝石 -> 末影珍珠", cost_id: "emerald", cost_qty: 5, reward_id: "ender_pearl", reward_qty: 1 },
    VillagerTradeOffer { label: "8x 绿宝石 -> 不死图腾", cost_id: "emerald", cost_qty: 8, reward_id: "totem_of_undying", reward_qty: 1 },
];

#[derive(Copy, Clone, Debug)]
pub struct BrewingRecipe {
    pub label: &'static str,
    pub reagent_id: &'static str,
    pub output_id: &'static str,
}

pub const BREW_RECIPES: &[BrewingRecipe] = &[
    BrewingRecipe { label: "岩浆膏 -> 抗火药水 (20s)", reagent_id: "magma_cream", output_id: "potion_fire_res" },
    BrewingRecipe { label: "糖 -> 迅捷药水 (20s)", reagent_id: "sugar", output_id: "potion_speed" },
    BrewingRecipe { label: "金胡萝卜 -> 夜视药水 (20s)", reagent_id: "golden_carrot", output_id: "potion_night_vision" },
    BrewingRecipe { label: "恶魂之泪 -> 再生药水 (20s)", reagent_id: "ghast_tear", output_id: "potion_regen" },
];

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

/// Vanilla Brewing Stand simulation state (3 bottles, 1 ingredient, blaze powder fuel `0..=20`, 20.0s brew time).
#[derive(Clone, Debug, Default)]
pub struct BrewingStandState {
    pub bottles: [Option<&'static str>; 3],
    pub ingredient: Option<&'static str>,
    pub fuel_uses: u8,
    pub brew_secs: f32,
}

impl BrewingStandState {
    pub const BREW_DURATION_SECS: f32 = 20.0;
    pub const MAX_FUEL_USES: u8 = 20;

    pub fn refuel(&mut self) {
        self.fuel_uses = Self::MAX_FUEL_USES;
    }

    pub fn brew_output(bottle: &str, ingredient: &str) -> Option<&'static str> {
        match (bottle, ingredient) {
            ("water_bottle", "nether_wart") => Some("awkward_potion"),
            ("water_bottle", "fermented_spider_eye") => Some("potion_weakness"),
            ("awkward_potion", "sugar") => Some("potion_swiftness"),
            ("awkward_potion", "glistering_melon_slice") => Some("potion_healing"),
            ("awkward_potion", "magma_cream") => Some("potion_fire_res"),
            ("awkward_potion", "golden_carrot") => Some("potion_night_vision"),
            ("awkward_potion", "ghast_tear") => Some("potion_regen"),
            ("potion_swiftness", "redstone") => Some("potion_swiftness_extended"),
            ("potion_fire_res", "redstone") => Some("potion_fire_res_extended"),
            ("potion_night_vision", "redstone") => Some("potion_night_vision_extended"),
            ("potion_weakness", "redstone") => Some("potion_weakness_extended"),
            ("potion_swiftness", "glowstone_dust") => Some("potion_swiftness_ii"),
            ("potion_healing", "glowstone_dust") => Some("potion_healing_ii"),
            ("potion_healing", "fermented_spider_eye") => Some("potion_harming"),
            ("potion_healing_ii", "fermented_spider_eye") => Some("potion_harming_ii"),
            _ => None,
        }
    }

    fn has_valid_recipe(&self) -> bool {
        let Some(ing) = self.ingredient else {
            return false;
        };
        self.bottles
            .iter()
            .filter_map(|b| *b)
            .any(|b| Self::brew_output(b, ing).is_some())
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        if self.fuel_uses == 0 || !self.has_valid_recipe() {
            self.brew_secs = 0.0;
            return false;
        }
        self.brew_secs += dt;
        if self.brew_secs < Self::BREW_DURATION_SECS {
            return false;
        }
        let ing = self.ingredient.take().expect("checked in has_valid_recipe");
        for slot in &mut self.bottles {
            if let Some(bottle) = *slot {
                if let Some(out) = Self::brew_output(bottle, ing) {
                    *slot = Some(out);
                }
            }
        }
        self.fuel_uses = self.fuel_uses.saturating_sub(1);
        self.brew_secs = 0.0;
        true
    }
}

#[derive(Clone, Debug, Default)]
pub struct FurnaceState {
    pub input: Option<ItemStack>,
    pub fuel: Option<ItemStack>,
    pub output: Option<ItemStack>,
    pub burn_remaining: f32,
    pub burn_max: f32,
    pub smelt_progress: f32,
    pub smelt_duration: f32,
    pub variant: crate::block_entities::FurnaceVariant,
}

impl FurnaceState {
    pub fn burn_ratio(&self) -> f32 {
        if self.burn_max <= 0.01 { 0.0 } else { (self.burn_remaining / self.burn_max).clamp(0.0, 1.0) }
    }

    pub fn smelt_ratio(&self) -> f32 {
        if self.smelt_duration <= 0.01 { 0.0 } else { (self.smelt_progress / self.smelt_duration).clamp(0.0, 1.0) }
    }
}

pub struct PlayerInventory {
    pub catalog: Vec<ItemDef>,
    pub resolved_tiles: Vec<u32>,
    pub block_icon_faces: Vec<Option<BlockIconFaces>>,
    pub atlas_bound: bool,
    pub hud_sprites: HudSpriteTiles,
    pub hotbar: [Option<ItemStack>; 9],
    pub hotbar_durability: [Option<f32>; 9],
    pub pickup_pop_timer: [f32; 9],
    pub offhand_durability: Option<f32>,
    pub storage: [Option<ItemStack>; 27],
    pub cursor_item: Option<ItemStack>,
    pub selected_slot: usize,
    pub mode: GameMode,
    pub health: f32,
    pub max_health: f32,
    pub hunger: f32,
    pub saturation: f32,
    pub armor: u8,
    pub armor_loadout: crate::armor::ArmorLoadout,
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
    /// 1.12 Creative Saved Hotbars (`C+1..9` save, `X+1..9` load).
    pub saved_hotbars: [[Option<ItemStack>; 9]; 9],
    pub bundle_contents: BundleContents,
    pub furnace: FurnaceState,
    pub brewing_stand: BrewingStandState,
    pub villager_trader: crate::vanilla_systems::VillagerTrader,
    pub anvil_prior_work: [u32; 9],
    pub offhand_anvil_prior_work: u32,
    pub enchanting_bookshelves: u8,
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
        } else if block_id.ends_with("_leaves") && !block_id.contains("cherry") && !block_id.contains("azalea") {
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
        "oak_log", "stripped_oak_log", "oak_planks", "oak_slab",
        "spruce_log", "stripped_spruce_log", "spruce_planks", "spruce_slab",
        "birch_log", "stripped_birch_log", "birch_planks", "birch_slab",
        "jungle_log", "stripped_jungle_log", "jungle_planks",
        "acacia_log", "stripped_acacia_log", "acacia_planks",
        "dark_oak_log", "stripped_dark_oak_log", "dark_oak_planks",
        "mangrove_log", "stripped_mangrove_log", "mangrove_planks",
        "cherry_log", "stripped_cherry_log", "cherry_planks",
        "pale_oak_log", "stripped_pale_oak_log", "pale_oak_planks",
        "bamboo_block", "bamboo_planks", "bamboo_mosaic",
        "crimson_stem", "crimson_planks", "warped_stem", "warped_planks",
        "stone", "cobblestone", "mossy_cobblestone", "smooth_stone",
        "stone_bricks", "mossy_stone_bricks", "cracked_stone_bricks", "chiseled_stone_bricks",
        "granite", "polished_granite", "diorite", "polished_diorite", "andesite", "polished_andesite",
        "deepslate", "cobbled_deepslate", "polished_deepslate", "deepslate_bricks", "deepslate_tiles",
        "tuff", "polished_tuff", "tuff_bricks", "bricks", "mud_bricks",
        "sandstone", "cut_sandstone", "smooth_sandstone", "prismarine", "prismarine_bricks",
        "nether_bricks", "blackstone", "polished_blackstone_bricks", "quartz_block", "copper_block",
        "cut_copper", "exposed_copper", "weathered_copper", "oxidized_copper",
    ];
    for &id in PRIORITY_BUILDING {
        push_block(&mut tabs, 0, id);
    }

    // Collect & sort all parsed block models from minecraft.jar for remaining categories
    let mut model_names: Vec<&str> = atlas.block_models.keys().map(String::as_str).collect();
    model_names.sort_unstable();
    for &name in &model_names {
        if name.contains("_top") || name.contains("_bottom") || name.contains("_inner") || name.contains("_outer")
            || name.contains("_side") || name.contains("_post") || name.contains("_inventory")
            || name.contains("_open") || name.contains("_on") || name.contains("_lit") || name.contains("_stage")
            || name.contains("_double") || name.contains("_wall") || name.contains("_hanging")
        {
            continue;
        }
        // Tab 1: Colored Blocks (wool, terracotta, concrete, stained glass, glazed terracotta)
        if name.ends_with("_wool") || name.ends_with("_terracotta") || name.ends_with("_concrete")
            || name.ends_with("_concrete_powder") || name.ends_with("_stained_glass")
        {
            push_block(&mut tabs, 1, name);
            continue;
        }
        // Tab 2: Natural Blocks (grass, dirt, sand, gravel, ores, leaves, logs, ice, snow, moss, stone)
        if name == "grass_block" || name == "dirt" || name == "coarse_dirt" || name == "podzol"
            || name == "mycelium" || name == "mud" || name == "clay" || name == "gravel"
            || name == "sand" || name == "red_sand" || name == "ice" || name == "packed_ice"
            || name == "blue_ice" || name == "snow_block" || name == "moss_block" || name == "obsidian"
            || name == "crying_obsidian" || name == "netherrack" || name == "soul_sand"
            || name == "soul_soil" || name == "end_stone" || name == "glowstone" || name == "magma_block"
            || name.ends_with("_ore") || name.ends_with("_leaves")
        {
            push_block(&mut tabs, 2, name);
            continue;
        }
        // Tab 3: Functional Blocks
        if matches!(
            name,
            "crafting_table" | "furnace" | "blast_furnace" | "smoker" | "bookshelf"
                | "chiseled_bookshelf" | "barrel" | "loom" | "cartography_table"
                | "fletching_table" | "smithing_table" | "stonecutter" | "jukebox"
                | "note_block" | "beacon" | "lodestone" | "respawn_anchor"
                | "crafter" | "shroomlight" | "sea_lantern" | "ochre_froglight"
                | "verdant_froglight" | "pearlescent_froglight" | "sponge" | "wet_sponge"
                | "hay_block" | "bee_nest" | "beehive" | "composter" | "scaffolding"
        ) {
            push_block(&mut tabs, 3, name);
            continue;
        }
        // Tab 4: Redstone Blocks
        if matches!(
            name,
            "redstone_block" | "redstone_lamp" | "piston" | "sticky_piston" | "slime_block"
                | "honey_block" | "observer" | "dispenser" | "dropper" | "tnt" | "target"
                | "calibrated_sculk_sensor" | "sculk_sensor" | "daylight_detector"
                | "copper_bulb" | "crafter"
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
        if name.contains("_overlay") || name.contains("_pulling") || name.contains("_cast")
            || name.starts_with("compass_") && name != "compass_16"
            || name.starts_with("clock_") && name != "clock_00"
            || name.starts_with("recovery_compass_") && name != "recovery_compass_16"
        {
            continue;
        }
        if name.ends_with("_spawn_egg") {
            push_item(&mut tabs, 11, name);
        } else if name.ends_with("_sword") || name.ends_with("_helmet") || name.ends_with("_chestplate")
            || name.ends_with("_leggings") || name.ends_with("_boots")
            || matches!(name, "bow" | "crossbow" | "trident" | "mace" | "arrow" | "spectral_arrow" | "tipped_arrow" | "totem_of_undying" | "wolf_armor" | "diamond_horse_armor" | "iron_horse_armor" | "golden_horse_armor")
        {
            push_item(&mut tabs, 8, name);
        } else if name.ends_with("_pickaxe") || name.ends_with("_axe") || name.ends_with("_shovel")
            || name.ends_with("_hoe") || name.ends_with("_bucket") || name.ends_with("_boat")
            || name.ends_with("_minecart") || name.ends_with("_music_disc") || name.starts_with("music_disc_")
            || matches!(name, "flint_and_steel" | "shears" | "fishing_rod" | "spyglass" | "brush" | "compass_16" | "clock_00" | "elytra" | "saddle" | "lead" | "name_tag" | "firework_rocket" | "goat_horn" | "ender_pearl" | "ender_eye")
        {
            push_item(&mut tabs, 7, name);
        } else if matches!(
            name,
            "apple" | "golden_apple" | "bread" | "cooked_beef" | "beef" | "cooked_porkchop"
                | "porkchop" | "cooked_chicken" | "chicken" | "cooked_mutton" | "mutton"
                | "cooked_rabbit" | "rabbit" | "cooked_cod" | "cod" | "cooked_salmon" | "salmon"
                | "carrot" | "golden_carrot" | "potato" | "baked_potato" | "beetroot"
                | "melon_slice" | "sweet_berries" | "glow_berries" | "cookie" | "pumpkin_pie"
                | "cake" | "mushroom_stew" | "beetroot_soup" | "rabbit_stew" | "honey_bottle"
                | "milk_bucket" | "potion" | "splash_potion" | "lingering_potion" | "dried_kelp"
                | "chorus_fruit" | "tropical_fish" | "pufferfish" | "rotten_flesh" | "spider_eye"
        ) {
            push_item(&mut tabs, 9, name);
        } else if name.ends_with("_ingot") || name.ends_with("_nugget") || name.ends_with("_dye")
            || name.ends_with("_sherd") || name.ends_with("_smithing_template")
            || matches!(
                name,
                "coal" | "charcoal" | "raw_iron" | "raw_copper" | "raw_gold" | "emerald"
                    | "lapis_lazuli" | "diamond" | "amethyst_shard" | "quartz" | "netherite_scrap"
                    | "stick" | "flint" | "wheat" | "bone" | "bone_meal" | "string" | "feather"
                    | "gunpowder" | "leather" | "brick" | "nether_brick" | "clay_ball" | "paper"
                    | "book" | "slime_ball" | "glowstone_dust" | "blaze_rod" | "blaze_powder"
                    | "ghast_tear" | "magma_cream" | "nether_star" | "prismarine_shard"
                    | "prismarine_crystals" | "phantom_membrane" | "nautilus_shell"
                    | "heart_of_the_sea" | "scute" | "armadillo_scute" | "breeze_rod"
                    | "heavy_core" | "echo_shard" | "disc_fragment_5" | "sugar" | "egg"
                    | "honeycomb" | "resin_clump" | "resin_brick"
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
            Some(ItemStack { catalog_idx: find("diamond_pickaxe"), count: 1 }),
            Some(ItemStack { catalog_idx: find("iron_axe"), count: 1 }),
            Some(ItemStack { catalog_idx: find("oak_log"), count: 16 }),
            Some(ItemStack { catalog_idx: find("cobblestone"), count: 32 }),
            Some(ItemStack { catalog_idx: find("torch"), count: 16 }),
            Some(ItemStack { catalog_idx: find("crafting_table"), count: 2 }),
            Some(ItemStack { catalog_idx: find("furnace"), count: 2 }),
            Some(ItemStack { catalog_idx: find("cooked_beef"), count: 16 }),
            Some(ItemStack { catalog_idx: find("potion_night_vision"), count: 4 }),
        ];

        let mut storage: [Option<ItemStack>; 27] = std::array::from_fn(|_| None);
        storage[0] = Some(ItemStack { catalog_idx: find("coal"), count: 16 });
        storage[1] = Some(ItemStack { catalog_idx: find("raw_iron"), count: 12 });
        storage[2] = Some(ItemStack { catalog_idx: find("sand"), count: 16 });
        storage[3] = Some(ItemStack { catalog_idx: find("stick"), count: 16 });
        storage[4] = Some(ItemStack { catalog_idx: find("diamond"), count: 6 });
        storage[5] = Some(ItemStack { catalog_idx: find("glowstone"), count: 8 });

        Self {
            catalog,
            resolved_tiles,
            block_icon_faces,
            atlas_bound: false,
            hud_sprites: HudSpriteTiles::default(),
            hotbar,
            hotbar_durability: [None; 9],
            pickup_pop_timer: [0.0; 9],
            offhand_durability: None,
            storage,
            cursor_item: None,
            selected_slot: 0,
            mode: GameMode::Survival,
            health: 20.0,
            max_health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            armor: crate::armor::ArmorLoadout::new().total_defense(),
            armor_loadout: crate::armor::ArmorLoadout::new(),
            air: 20.0,
            xp_level: 7,
            xp_progress: 0.45,
            effects: Vec::new(),
            active_tab: 0,
            creative_scroll_row: 0,
            focused_slot: None,
            crafter_disabled_mask: 0,
            saved_hotbars: std::array::from_fn(|_| std::array::from_fn(|_| None)),
            bundle_contents: BundleContents::default(),
            furnace: FurnaceState::default(),
            brewing_stand: BrewingStandState::default(),
            villager_trader: crate::vanilla_systems::VillagerTrader::default_local_trader(),
            anvil_prior_work: [0; 9],
            offhand_anvil_prior_work: 0,
            enchanting_bookshelves: 0,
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
            resolved_tiles,
            block_icon_faces,
            atlas_bound: false,
            hud_sprites: HudSpriteTiles::default(),
            hotbar: std::array::from_fn(|_| None),
            hotbar_durability: [None; 9],
            pickup_pop_timer: [0.0; 9],
            offhand_durability: None,
            storage: std::array::from_fn(|_| None),
            cursor_item: None,
            selected_slot: 0,
            mode: GameMode::Survival,
            health: 20.0,
            max_health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            armor: 0,
            armor_loadout: crate::armor::ArmorLoadout::empty(),
            air: 20.0,
            xp_level: 0,
            xp_progress: 0.0,
            effects: Vec::new(),
            active_tab: 0,
            creative_scroll_row: 0,
            focused_slot: None,
            crafter_disabled_mask: 0,
            saved_hotbars: std::array::from_fn(|_| std::array::from_fn(|_| None)),
            bundle_contents: BundleContents::default(),
            furnace: FurnaceState::default(),
            brewing_stand: BrewingStandState::default(),
            villager_trader: crate::vanilla_systems::VillagerTrader::default_local_trader(),
            anvil_prior_work: [0; 9],
            offhand_anvil_prior_work: 0,
            enchanting_bookshelves: 0,
            regen_accum: 0.0,
        }
    }

    /// Map an armor item ID to its Vanilla `(ArmorSlot, ArmorTier)`.
    pub fn armor_item_spec(item_id: &str) -> Option<(crate::armor::ArmorSlot, crate::armor::ArmorTier)> {
        use crate::armor::{ArmorSlot, ArmorTier};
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
        Some(format!("EQUIPPED {} (ARMOR {}/20)", item_id.to_ascii_uppercase(), self.armor))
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
            atlas.map(|a| a.tile_index.contains_key(key)).unwrap_or(false)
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
                    if block_id == rc_data::blocks::RED_BED && has_real_tex("block/red_bed_head_up") {
                        return Some(BlockIconFaces {
                            top_tile: lookup("block/red_bed_head_up", def_tile),
                            top_tint: [1.0, 1.0, 1.0],
                            left_tile: lookup("block/red_bed_head_west", def_tile),
                            right_tile: lookup("block/red_bed_foot_south", def_tile),
                            side_tint: [1.0, 1.0, 1.0],
                            height_ratio: 0.56,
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
                            if block_id == rc_data::blocks::ENCHANTING_TABLE { 0.75 } else { 0.50 }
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
                    });
                }

                // Fallback before atlas/registry binding (unit tests / headless)
                if matches!(
                    item.id,
                    "torch" | "tall_grass" | "poppy" | "redstone_torch" | "redstone" | "lever" | "oak_door" | "redstone_repeater"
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
                        ItemAction::PlaceBlock(b) => registry.get(b).face_tiles.map(|ft| ft[4] as u32),
                        _ => None,
                    })
                    .unwrap_or(atlas.core.stone)
            })
            .collect();
        self.block_icon_faces = Self::build_block_icon_faces(&self.catalog, &self.resolved_tiles, Some(atlas), Some(registry));
        self.hud_sprites = HudSpriteTiles {
            heart_container: atlas.tile_index.get("hud/heart/container").copied(),
            heart_full: atlas.tile_index.get("hud/heart/full").copied(),
            heart_half: atlas.tile_index.get("hud/heart/half").copied(),
            armor_empty: atlas.tile_index.get("hud/armor_empty").copied(),
            armor_half: atlas.tile_index.get("hud/armor_half").copied(),
            armor_full: atlas.tile_index.get("hud/armor_full").copied(),
            food_empty: atlas.tile_index.get("hud/food_empty").copied(),
            food_half: atlas.tile_index.get("hud/food_half").copied(),
            food_full: atlas.tile_index.get("hud/food_full").copied(),
            air: atlas.tile_index.get("hud/air").copied(),
            hotbar: atlas.gui_sprites.get("hud/hotbar").cloned(),
            hotbar_selection: atlas.gui_sprites.get("hud/hotbar_selection").cloned(),
            xp_bg: atlas.gui_sprites.get("hud/experience_bar_background").cloned(),
            xp_progress: atlas.gui_sprites.get("hud/experience_bar_progress").cloned(),
            crosshair: atlas.gui_sprites.get("hud/crosshair").cloned(),
            scroller: atlas.gui_sprites.get("container/creative_inventory/scroller").cloned(),
            recipe_book_button: atlas.gui_sprites.get("gui/recipe_book_button").cloned(),
            recipe_book_panel: atlas.gui_sprites.get("gui/recipe_book/panel").cloned(),
            recipe_book_tab: atlas.gui_sprites.get("gui/recipe_book/tab").cloned(),
            recipe_book_tab_selected: atlas.gui_sprites.get("gui/recipe_book/tab_selected").cloned(),
            recipe_book_slot_craftable: atlas.gui_sprites.get("gui/recipe_book/slot_craftable").cloned(),
            recipe_book_slot_uncraftable: atlas.gui_sprites.get("gui/recipe_book/slot_uncraftable").cloned(),
            recipe_book_filter_enabled: atlas.gui_sprites.get("gui/recipe_book/filter_enabled").cloned(),
            recipe_book_filter_disabled: atlas.gui_sprites.get("gui/recipe_book/filter_disabled").cloned(),
            inv_panel_crafting_table: atlas.gui_sprites.get("gui/container/crafting_table").cloned(),
            inv_panel_furnace: atlas.gui_sprites.get("gui/container/furnace").cloned(),
            inv_panel_chest: atlas.gui_sprites.get("gui/container/chest").cloned(),
            furnace_lit_progress: atlas.gui_sprites.get("gui/furnace/lit_progress").cloned(),
            furnace_burn_progress: atlas.gui_sprites.get("gui/furnace/burn_progress").cloned(),
            inv_panel_villager: atlas.gui_sprites.get("gui/container/villager").cloned(),
            inv_panel_brewing_stand: atlas.gui_sprites.get("gui/container/brewing_stand").cloned(),
            inv_panel_smithing: atlas.gui_sprites.get("gui/container/smithing").cloned(),
            unknown_server_icon: atlas.gui_sprites.get("gui/misc/unknown_server").cloned(),
            server_ping_5: atlas.gui_sprites.get("gui/server_list/ping_5").cloned(),
            server_ping_3: atlas.gui_sprites.get("gui/server_list/ping_3").cloned(),
            server_ping_1: atlas.gui_sprites.get("gui/server_list/ping_1").cloned(),
            server_pinging: atlas.gui_sprites.get("gui/server_list/pinging_1").cloned(),
            server_unreachable: atlas.gui_sprites.get("gui/server_list/unreachable").cloned(),
            advancements_window: atlas.gui_sprites.get("gui/advancements/window").cloned(),
            book_panel: atlas.gui_sprites.get("gui/book/panel").cloned(),
            social_bg: atlas.gui_sprites.get("gui/social/background").cloned(),
            social_mute_btn: atlas.gui_sprites.get("gui/social/mute_button").cloned(),
            social_unmute_btn: atlas.gui_sprites.get("gui/social/unmute_button").cloned(),
            popup_bg: atlas.gui_sprites.get("gui/popup/background").cloned(),
            potion_overlay: atlas.tile_index.get("item/potion_overlay").copied(),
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
            inv_panel_creative_items: atlas.gui_sprites.get("gui/container/creative_items").cloned(),
            inv_panel_creative_survival: atlas.gui_sprites.get("gui/container/creative_inventory").cloned(),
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
            widget_button_highlighted: atlas.gui_sprites.get("gui/widget/button_highlighted").cloned(),
            widget_button_disabled: atlas.gui_sprites.get("gui/widget/button_disabled").cloned(),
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
        if matches!(def.id, "oak_leaves" | "tall_grass" | "chest") || def.id.starts_with("potion_") {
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
        let is_tool = self.selected_item().map(|d| d.is_tool_shape).unwrap_or(false);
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

    /// Right-click split stack: moves half of a hotbar stack into the first empty storage/hotbar slot.
    pub fn split_hotbar_slot(&mut self, slot: usize) -> Option<String> {
        if slot >= 9 {
            return None;
        }
        let (cat_idx, take) = {
            let st = self.hotbar[slot].as_mut()?;
            if st.count <= 1 {
                return None;
            }
            let take = st.count / 2;
            st.count -= take;
            (st.catalog_idx, take)
        };
        let name = self.catalog[cat_idx].name.to_ascii_uppercase();
        if let Some(empty_idx) = self.storage.iter().position(|s| s.is_none()) {
            self.storage[empty_idx] = Some(ItemStack { catalog_idx: cat_idx, count: take });
            return Some(format!("SPLIT {take}X {name} -> STORAGE"));
        }
        if let Some(empty_hb) = self.hotbar.iter().position(|s| s.is_none()) {
            self.hotbar[empty_hb] = Some(ItemStack { catalog_idx: cat_idx, count: take });
            self.pickup_pop_timer[empty_hb] = 0.25;
            return Some(format!("SPLIT {take}X {name} -> SLOT {}", empty_hb + 1));
        }
        // No empty slot available: restore count cleanly
        if let Some(st) = self.hotbar[slot].as_mut() {
            st.count += take;
        }
        None
    }

    /// Shift+click quick-move from hotbar slot into storage (merging matching stacks first).
    pub fn quick_move_hotbar_to_storage(&mut self, slot: usize) -> Option<String> {
        if slot >= 9 {
            return None;
        }
        let stack = self.hotbar[slot].take()?;
        let max_stack = self.catalog[stack.catalog_idx].max_stack;
        let name = self.catalog[stack.catalog_idx].name.to_ascii_uppercase();
        let mut remaining = stack.count;
        for dst in self.storage.iter_mut() {
            if remaining == 0 {
                break;
            }
            if let Some(st) = dst.as_mut() {
                if st.catalog_idx == stack.catalog_idx && st.count < max_stack {
                    let add = (max_stack - st.count).min(remaining);
                    st.count += add;
                    remaining -= add;
                }
            }
        }
        for dst in self.storage.iter_mut() {
            if remaining == 0 {
                break;
            }
            if dst.is_none() {
                let add = max_stack.min(remaining);
                *dst = Some(ItemStack { catalog_idx: stack.catalog_idx, count: add });
                remaining -= add;
            }
        }
        if remaining > 0 {
            self.hotbar[slot] = Some(ItemStack { catalog_idx: stack.catalog_idx, count: remaining });
            if remaining == stack.count {
                return None;
            }
        } else {
            self.hotbar_durability[slot] = None;
        }
        Some(format!("MOVED {name} -> STORAGE"))
    }

    /// 1.12 Creative Mode: Save current 9-slot hotbar into saved toolbar `idx` (`0..9`).
    pub fn save_hotbar(&mut self, idx: usize) {
        if idx < 9 {
            self.saved_hotbars[idx] = self.hotbar.clone();
        }
    }

    /// 1.12 Creative Mode: Restore saved toolbar `idx` (`0..9`) into active hotbar.
    pub fn load_hotbar(&mut self, idx: usize) {
        if idx < 9 {
            self.hotbar = self.saved_hotbars[idx].clone();
        }
    }

    /// 26.4 Gameplay Screen Keyboard Navigation: move focus between hotbar (`0..9`) and storage (`9..36`).
    pub fn move_keyboard_focus(&mut self, delta: isize) {
        let cur = self.focused_slot.unwrap_or(0) as isize;
        self.focused_slot = Some((cur + delta).rem_euclid(36) as usize);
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
            if self.cursor_item.as_ref().map(|c| c.catalog_idx == catalog_idx).unwrap_or(false) {
                self.cursor_item = None;
            } else {
                self.cursor_item = None;
                self.hotbar[self.selected_slot] = Some(ItemStack { catalog_idx, count });
                self.pickup_pop_timer[self.selected_slot] = 0.25;
            }
        }
    }

    /// Add `count` of `item_id` into matching stacks or the first empty hotbar/storage slot.
    pub fn give_item(&mut self, item_id: &str, mut count: u8) -> bool {
        let Some(cat_idx) = self.find_catalog_idx(item_id) else { return false };
        let max_stack = self.catalog[cat_idx].max_stack;

        // 1. Top up existing stacks in hotbar then storage
        for (idx, slot) in self.hotbar.iter_mut().chain(self.storage.iter_mut()).enumerate() {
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
        for (idx, slot) in self.hotbar.iter_mut().chain(self.storage.iter_mut()).enumerate() {
            if count == 0 {
                return true;
            }
            if slot.is_none() {
                let add = max_stack.min(count);
                *slot = Some(ItemStack { catalog_idx: cat_idx, count: add });
                count -= add;
                if idx < 9 {
                    self.pickup_pop_timer[idx] = 0.25;
                }
            }
        }
        count == 0
    }

    pub fn count_item(&self, item_id: &str) -> u32 {
        let Some(cat_idx) = self.find_catalog_idx(item_id) else { return 0 };
        self.hotbar
            .iter()
            .chain(self.storage.iter())
            .filter_map(|s| s.as_ref())
            .filter(|s| s.catalog_idx == cat_idx)
            .map(|s| s.count as u32)
            .sum()
    }

    pub fn can_fit_item(&self, def_id: usize, count: u8) -> bool {
        let Some(def) = self.catalog.get(def_id) else { return false };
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
        let Some(cat_idx) = self.find_catalog_idx(item_id) else { return false };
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

    pub fn can_craft_idx(&self, recipe_idx: usize) -> bool {
        CRAFT_RECIPES.get(recipe_idx).map(|r| self.can_craft(r)).unwrap_or(false)
    }

    pub fn recipe_output_catalog_idx(&self, recipe_idx: usize) -> Option<usize> {
        let recipe = CRAFT_RECIPES.get(recipe_idx)?;
        self.catalog.iter().position(|d| d.id == recipe.output_id)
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

    pub fn can_craft(&self, recipe: &CraftRecipe) -> bool {
        if self.mode == GameMode::Creative {
            return true;
        }
        recipe
            .ingredients
            .iter()
            .all(|&(id, qty)| self.count_item(id) >= qty as u32)
    }

    pub fn craft_recipe(&mut self, recipe_idx: usize) -> Option<String> {
        let recipe = CRAFT_RECIPES.get(recipe_idx)?;
        if !self.can_craft(recipe) {
            return None;
        }
        let out_idx = self.find_catalog_idx(recipe.output_id)?;
        if !self.can_fit_item(out_idx, recipe.output_count) {
            return None;
        }
        if self.mode != GameMode::Creative {
            for &(id, qty) in recipe.ingredients {
                self.consume_item(id, qty);
            }
        }
        self.give_item(recipe.output_id, recipe.output_count);
        self.add_xp_points(1);
        Some(format!("CRAFTED {}", recipe.name.to_ascii_uppercase()))
    }

    /// Full Vanilla cursor-item click on a hotbar slot (left=pick/place/merge/swap, right=split/place-1).
    pub fn cursor_click_hotbar(&mut self, slot: usize, right_click: bool) -> Option<String> {
        if slot >= 9 {
            return None;
        }
        self.selected_slot = slot;
        let max_stack_of = |cat: &[ItemDef], idx: usize| cat[idx].max_stack;
        match (&mut self.cursor_item, &mut self.hotbar[slot]) {
            (None, None) => None,
            (None, Some(st)) => {
                if right_click && st.count > 1 {
                    let take = (st.count + 1) / 2;
                    st.count -= take;
                    self.cursor_item = Some(ItemStack { catalog_idx: st.catalog_idx, count: take });
                    Some(format!("PICKED UP {take}X {}", self.catalog[st.catalog_idx].name.to_ascii_uppercase()))
                } else {
                    let taken = self.hotbar[slot].take()?;
                    let name = self.catalog[taken.catalog_idx].name;
                    self.cursor_item = Some(taken);
                    Some(format!("HOLDING {}", name.to_ascii_uppercase()))
                }
            }
            (Some(cur), None) => {
                if right_click && cur.count > 1 {
                    cur.count -= 1;
                    self.hotbar[slot] = Some(ItemStack { catalog_idx: cur.catalog_idx, count: 1 });
                    Some("PLACED 1 ITEM".to_owned())
                } else {
                    let placed = self.cursor_item.take()?;
                    let name = self.catalog[placed.catalog_idx].name;
                    self.hotbar[slot] = Some(placed);
                    Some(format!("PLACED {}", name.to_ascii_uppercase()))
                }
            }
            (Some(cur), Some(st)) => {
                if cur.catalog_idx == st.catalog_idx {
                    let cap = max_stack_of(&self.catalog, st.catalog_idx);
                    if right_click {
                        if st.count < cap {
                            st.count += 1;
                            cur.count -= 1;
                            if cur.count == 0 {
                                self.cursor_item = None;
                            }
                            return Some("PLACED 1 ITEM".to_owned());
                        }
                        None
                    } else {
                        let space = cap.saturating_sub(st.count);
                        if space == 0 {
                            return None;
                        }
                        let add = space.min(cur.count);
                        st.count += add;
                        cur.count -= add;
                        if cur.count == 0 {
                            self.cursor_item = None;
                        }
                        Some("MERGED STACK".to_owned())
                    }
                } else {
                    std::mem::swap(&mut self.cursor_item, &mut self.hotbar[slot]);
                    Some("SWAPPED SLOT".to_owned())
                }
            }
        }
    }

    /// Full Vanilla cursor-item click on a main storage slot (0..27).
    pub fn cursor_click_storage(&mut self, slot: usize, right_click: bool, shift: bool) -> Option<String> {
        if slot >= 27 {
            return None;
        }
        if shift {
            let st = self.storage[slot].take()?;
            let name = self.catalog[st.catalog_idx].name;
            if let Some(hb_empty) = self.hotbar.iter().position(|s| s.is_none()) {
                self.hotbar[hb_empty] = Some(st);
                self.pickup_pop_timer[hb_empty] = 0.25;
                return Some(format!("MOVED {} TO HOTBAR", name.to_ascii_uppercase()));
            }
            self.storage[slot] = Some(st);
            return None;
        }
        let max_stack_of = |cat: &[ItemDef], idx: usize| cat[idx].max_stack;
        match (&mut self.cursor_item, &mut self.storage[slot]) {
            (None, None) => None,
            (None, Some(st)) => {
                if right_click && st.count > 1 {
                    let take = (st.count + 1) / 2;
                    st.count -= take;
                    self.cursor_item = Some(ItemStack { catalog_idx: st.catalog_idx, count: take });
                    Some(format!("SPLIT {take}X {}", self.catalog[st.catalog_idx].name.to_ascii_uppercase()))
                } else {
                    let taken = self.storage[slot].take()?;
                    self.cursor_item = Some(taken);
                    Some("PICKED UP STORAGE STACK".to_owned())
                }
            }
            (Some(cur), None) => {
                if right_click && cur.count > 1 {
                    cur.count -= 1;
                    self.storage[slot] = Some(ItemStack { catalog_idx: cur.catalog_idx, count: 1 });
                    Some("PLACED 1 ITEM".to_owned())
                } else {
                    self.storage[slot] = self.cursor_item.take();
                    Some("STORED STACK".to_owned())
                }
            }
            (Some(cur), Some(st)) => {
                if cur.catalog_idx == st.catalog_idx {
                    let cap = max_stack_of(&self.catalog, st.catalog_idx);
                    let add = if right_click { 1.min(cap.saturating_sub(st.count)) } else { cap.saturating_sub(st.count).min(cur.count) };
                    st.count += add;
                    cur.count -= add;
                    if cur.count == 0 {
                        self.cursor_item = None;
                    }
                    Some("MERGED STORAGE STACK".to_owned())
                } else {
                    std::mem::swap(&mut self.cursor_item, &mut self.storage[slot]);
                    Some("SWAPPED STORAGE SLOT".to_owned())
                }
            }
        }
    }

    /// Replace the selected hotbar item (e.g. `bucket` <-> `water_bucket`).
    pub fn replace_selected_item(&mut self, new_item_id: &str) -> bool {
        let Some(new_idx) = self.find_catalog_idx(new_item_id) else {
            return false;
        };
        let slot = self.selected_slot;
        self.hotbar[slot] = Some(ItemStack { catalog_idx: new_idx, count: 1 });
        self.hotbar_durability[slot] = None;
        self.anvil_prior_work[slot] = 0;
        self.pickup_pop_timer[slot] = 0.25;
        true
    }

    /// Execute a Vanilla Villager trade offer backed by `self.villager_trader` (demand, max_uses, XP & leveling).
    pub fn execute_villager_trade(&mut self, offer_idx: usize) -> Option<String> {
        let cost_qty = self.villager_trader.effective_cost(offer_idx, 0)?;
        let (cost_id, reward_id, reward_qty, xp_reward, locked) = {
            let o = self.villager_trader.offers.get(offer_idx)?;
            (o.cost_item, o.result_item, o.result_count, o.xp_reward, o.uses >= o.max_uses)
        };
        if locked {
            return Some("TRADE LOCKED (WAIT FOR RESTOCK)".to_owned());
        }
        if self.mode != GameMode::Creative && self.count_item(cost_id) < cost_qty as u32 {
            return None;
        }
        let out_idx = self.find_catalog_idx(reward_id)?;
        if !self.can_fit_item(out_idx, reward_qty) {
            return None;
        }
        if self.mode != GameMode::Creative {
            self.consume_item(cost_id, cost_qty);
        }
        let _ = self.villager_trader.execute_trade(offer_idx)?;
        self.give_item(reward_id, reward_qty);
        self.add_xp_points(xp_reward);
        let ui_label = VILLAGER_TRADES
            .get(offer_idx)
            .map(|t| t.label)
            .unwrap_or(reward_id);
        Some(format!(
            "TRADED: {ui_label} (COST {cost_qty} | {})",
            self.villager_trader.level.label()
        ))
    }

    /// Queue a Vanilla 20s brewing cycle in `self.brewing_stand` using unified `BrewingStandState` recipes
    /// (1 blaze_powder = 20 fuel uses; finished potion & +3 XP are collected automatically on completion).
    pub fn brew_potion(&mut self, recipe_idx: usize) -> Option<String> {
        let rec = BREW_RECIPES.get(recipe_idx)?;
        let out_idx = self.find_catalog_idx(rec.output_id)?;
        if !self.can_fit_item(out_idx, 1) {
            return None;
        }
        if self.brewing_stand.ingredient.is_some() {
            let rem = (BrewingStandState::BREW_DURATION_SECS - self.brewing_stand.brew_secs).max(0.0);
            return Some(format!("BREWING IN PROGRESS ({rem:.1}s LEFT)"));
        }
        let Some(target_slot) = self.brewing_stand.bottles.iter().position(|b| b.is_none()) else {
            return Some("BREWING STAND FULL (FREE INVENTORY SPACE)".to_owned());
        };
        if self.mode != GameMode::Creative {
            if self.count_item(rec.reagent_id) < 1 {
                return None;
            }
            if self.brewing_stand.fuel_uses == 0 {
                if self.count_item("blaze_powder") < 1 {
                    return None;
                }
                self.consume_item("blaze_powder", 1);
                self.brewing_stand.refuel();
            }
            self.consume_item(rec.reagent_id, 1);
        } else if self.brewing_stand.fuel_uses == 0 {
            self.brewing_stand.refuel();
        }
        self.brewing_stand.bottles[target_slot] = Some("awkward_potion");
        self.brewing_stand.ingredient = Some(rec.reagent_id);
        self.brewing_stand.brew_secs = 0.0;
        Some(format!(
            "BREWING {} (20s, FUEL {}/20)",
            rec.output_id.to_ascii_uppercase(),
            self.brewing_stand.fuel_uses
        ))
    }

    /// Vanilla Anvil repair using `anvil_combine_cost` prior-work penalty (`2^n - 1`) and 40-level cap.
    pub fn anvil_repair_selected(&mut self) -> Option<String> {
        let slot = self.selected_slot;
        let is_tool = self.selected_item().map(|d| d.is_tool_shape).unwrap_or(false);
        if !is_tool {
            return None;
        }
        let creative = self.mode == GameMode::Creative;
        let (cost, next_work) = match crate::armor::anvil_combine_cost(
            self.anvil_prior_work[slot],
            0,
            2,
            false,
            creative,
        ) {
            Ok(pair) => pair,
            Err(_) => return Some("ANVIL: TOO EXPENSIVE! (MAX 39 LVLS)".to_owned()),
        };
        if !creative && self.xp_level < cost {
            return Some(format!("ANVIL: NEED {cost} XP LEVELS"));
        }
        if !creative {
            self.xp_level -= cost;
        }
        self.anvil_prior_work[slot] = next_work;
        self.hotbar_durability[slot] = Some(1.0);
        Some(format!(
            "ANVIL REPAIRED {} (-{cost} LVLS)",
            self.selected_item_name().to_ascii_uppercase()
        ))
    }

    /// Vanilla Grindstone disenchant: strips active enchantments and refunds XP levels.
    pub fn grindstone_disenchant(&mut self) -> Option<String> {
        let total_lvls = self.armor_loadout.sharpness as u32
            + self.armor_loadout.power as u32
            + self.armor_loadout.efficiency as u32
            + self.armor_loadout.protection as u32
            + self.armor_loadout.feather_falling as u32
            + self.armor_loadout.unbreaking as u32
            + self.armor_loadout.mending as u32
            + self.armor_loadout.looting as u32;
        if total_lvls == 0 {
            return None;
        }
        self.armor_loadout.sharpness = 0;
        self.armor_loadout.power = 0;
        self.armor_loadout.efficiency = 0;
        self.armor_loadout.protection = 0;
        self.armor_loadout.feather_falling = 0;
        self.armor_loadout.unbreaking = 0;
        self.armor_loadout.mending = 0;
        self.armor_loadout.looting = 0;
        self.xp_level = self.xp_level.saturating_add(total_lvls);
        Some(format!("GRINDSTONE DISENCHANTED (+{total_lvls} XP LVLS)"))
    }

    /// 1.21 Crafter: toggle enabled/disabled state for a 3x3 slot (`0..9`).
    pub fn toggle_crafter_slot(&mut self, slot: usize) -> bool {
        if slot < 9 {
            self.crafter_disabled_mask ^= 1u16 << slot;
            (self.crafter_disabled_mask & (1u16 << slot)) != 0
        } else {
            false
        }
    }

    /// Vanilla Enchanting Table 3-tier enchantment backed by bookshelf scaling & lapis cost curve.
    pub fn enchant_tier(&mut self, tier: u8) -> Option<String> {
        let tier_idx = (tier.clamp(1, 3) - 1) as usize;
        let at_max = match tier {
            1 => self.armor_loadout.sharpness >= 5,
            2 => self.armor_loadout.efficiency >= 5,
            _ => self.armor_loadout.unbreaking >= 3,
        };
        if at_max {
            return None;
        }
        let offered = crate::armor::enchanting_slot_levels(self.enchanting_bookshelves, 4);
        let req_level = offered[tier_idx] as u32;
        let spend_lvls = crate::armor::ENCHANTING_LAPIS_COSTS[tier_idx] as u32;
        if self.mode != GameMode::Creative {
            if self.xp_level < req_level.max(spend_lvls)
                || self.count_item("lapis_lazuli") < spend_lvls
            {
                return None;
            }
            self.xp_level -= spend_lvls;
            self.consume_item("lapis_lazuli", spend_lvls as u8);
        }
        let label = match tier {
            1 => {
                self.armor_loadout.sharpness += 1;
                format!("锋利 {} (-{spend_lvls} 级)", self.armor_loadout.sharpness)
            }
            2 => {
                self.armor_loadout.efficiency += 1;
                format!("效率 {} (-{spend_lvls} 级)", self.armor_loadout.efficiency)
            }
            _ => {
                self.armor_loadout.unbreaking += 1;
                format!("耐久 {} (-{spend_lvls} 级)", self.armor_loadout.unbreaking)
            }
        };
        Some(format!("附魔成功: {label}"))
    }

    /// Vanilla 1.14 Stonecutter 1:1 stone variant conversion.
    pub fn stonecut_variant(&mut self, output_id: &'static str) -> Option<String> {
        if self.mode != GameMode::Creative {
            if self.count_item("stone") > 0 {
                self.consume_item("stone", 1);
            } else if self.count_item("cobblestone") > 0 {
                self.consume_item("cobblestone", 1);
            } else {
                return None;
            }
        }
        self.give_item(output_id, 1);
        Some(format!("切石完成 -> {}", output_id.to_ascii_uppercase()))
    }

    /// Vanilla Java `Q` / `Ctrl+Q`: removes 1 item (or full stack) from selected hotbar slot
    /// and returns `(item_id, qty, hand_color)` for spawning a 3D dropped item entity.
    pub fn drop_selected(&mut self, entire_stack: bool) -> Option<(&'static str, u8, [f32; 3])> {
        let slot = self.selected_slot;
        let st = self.hotbar[slot].as_mut()?;
        let cat_idx = st.catalog_idx;
        let qty = if entire_stack { st.count } else { 1 };
        if self.mode != GameMode::Creative {
            if st.count > qty {
                st.count -= qty;
            } else {
                self.hotbar[slot] = None;
                self.hotbar_durability[slot] = None;
                self.anvil_prior_work[slot] = 0;
            }
        }
        let def = &self.catalog[cat_idx];
        Some((def.id, qty, def.hand_color))
    }

    /// Vanilla Java `F`: bidirectional swap between selected hotbar slot and off-hand slot.
    pub fn swap_selected_with_offhand(&mut self, offhand: &mut Option<(i32, i32)>) {
        let slot = self.selected_slot;
        let main_item = self.hotbar[slot].take();
        let main_dur = self.hotbar_durability[slot].take();
        let main_work = std::mem::take(&mut self.anvil_prior_work[slot]);
        let prev_offhand = offhand.take();
        let prev_off_dur = self.offhand_durability.take();
        let prev_off_work = std::mem::take(&mut self.offhand_anvil_prior_work);
        if let Some((cnt, cat_id)) = prev_offhand {
            let idx = (cat_id as usize).min(self.catalog.len().saturating_sub(1));
            self.hotbar[slot] = Some(ItemStack { catalog_idx: idx, count: cnt.clamp(1, 64) as u8 });
            self.hotbar_durability[slot] = prev_off_dur;
            self.anvil_prior_work[slot] = prev_off_work;
        }
        if let Some(st) = main_item {
            *offhand = Some((st.count as i32, st.catalog_idx as i32));
            self.offhand_durability = main_dur;
            self.offhand_anvil_prior_work = main_work;
        }
    }

    /// Vanilla Java Middle-Click Pick Block: selects matching hotbar slot, swaps from storage,
    /// or equips directly in Creative mode.
    pub fn pick_block(&mut self, block: rc_world::BlockStateId, registry: &rc_world::BlockRegistry) -> Option<&'static str> {
        let canonical = registry.canonical_state(block);
        let cat_idx = self.catalog.iter().position(|d| matches!(d.action, ItemAction::PlaceBlock(b) if b == canonical))?;
        if let Some(hb_slot) = self.hotbar.iter().position(|s| s.as_ref().map(|x| x.catalog_idx == cat_idx).unwrap_or(false)) {
            self.selected_slot = hb_slot;
            return Some(self.catalog[cat_idx].name);
        }
        if let Some(st_slot) = self.storage.iter().position(|s| s.as_ref().map(|x| x.catalog_idx == cat_idx).unwrap_or(false)) {
            let cur = self.hotbar[self.selected_slot].take();
            self.hotbar[self.selected_slot] = self.storage[st_slot].take();
            self.storage[st_slot] = cur;
            self.hotbar_durability[self.selected_slot] = None;
            self.anvil_prior_work[self.selected_slot] = 0;
            self.pickup_pop_timer[self.selected_slot] = 0.25;
            return Some(self.catalog[cat_idx].name);
        }
        if self.mode == GameMode::Creative {
            self.hotbar[self.selected_slot] = Some(ItemStack { catalog_idx: cat_idx, count: 64.min(self.catalog[cat_idx].max_stack) });
            self.hotbar_durability[self.selected_slot] = None;
            self.anvil_prior_work[self.selected_slot] = 0;
            self.pickup_pop_timer[self.selected_slot] = 0.25;
            return Some(self.catalog[cat_idx].name);
        }
        None
    }

    /// Shift+Click Craft All: crafts up to 16 batches while ingredients remain.
    pub fn craft_recipe_all(&mut self, recipe_idx: usize) -> Option<String> {
        let recipe = CRAFT_RECIPES.get(recipe_idx)?;
        let out_idx = self.find_catalog_idx(recipe.output_id)?;
        let max_batches = if self.mode == GameMode::Creative { 1 } else { 16 };
        let mut crafted = 0u32;
        for _ in 0..max_batches {
            if !self.can_craft(recipe) || !self.can_fit_item(out_idx, recipe.output_count) {
                break;
            }
            if self.mode != GameMode::Creative {
                for &(id, qty) in recipe.ingredients {
                    self.consume_item(id, qty);
                }
            }
            self.give_item(recipe.output_id, recipe.output_count);
            self.add_xp_points(1);
            crafted += 1;
        }
        if crafted == 0 {
            None
        } else if crafted == 1 {
            Some(format!("CRAFTED {}", recipe.name.to_ascii_uppercase()))
        } else {
            Some(format!("CRAFTED {}X {}", crafted, recipe.name.to_ascii_uppercase()))
        }
    }

    /// Load the currently selected hotbar item into the Furnace input slot if smeltable by the active variant.
    pub fn furnace_load_input_from_selected(&mut self) -> Option<String> {
        let st = self.hotbar[self.selected_slot].clone()?;
        let item_id = self.catalog[st.catalog_idx].id;
        let item_name = self.catalog[st.catalog_idx].name;
        if !self.furnace.variant.accepts_input(item_id) {
            return None;
        }
        find_smelt_recipe(item_id)?;
        let take = st.count.min(8);
        let added = if let Some(existing) = self.furnace.input.as_mut() {
            if existing.catalog_idx != st.catalog_idx {
                return None;
            }
            let add = (64u8.saturating_sub(existing.count)).min(take);
            if add == 0 {
                return None;
            }
            existing.count += add;
            add
        } else {
            self.furnace.input = Some(ItemStack { catalog_idx: st.catalog_idx, count: take });
            take
        };
        if self.mode != GameMode::Creative {
            self.consume_item(item_id, added);
        }
        Some(format!("LOADED {added}X {} INTO FURNACE", item_name.to_ascii_uppercase()))
    }

    /// Load fuel (coal/planks/logs/sticks) from selected slot or inventory into the Furnace fuel slot.
    pub fn furnace_load_fuel(&mut self) -> Option<String> {
        let fuel_idx = self
            .hotbar[self.selected_slot]
            .as_ref()
            .filter(|s| fuel_burn_secs(self.catalog[s.catalog_idx].id) > 0.0)
            .map(|s| s.catalog_idx)
            .or_else(|| {
                self.hotbar
                    .iter()
                    .chain(self.storage.iter())
                    .filter_map(|s| s.as_ref())
                    .filter(|s| fuel_burn_secs(self.catalog[s.catalog_idx].id) > 0.0)
                    .max_by(|a, b| {
                        let ba = fuel_burn_secs(self.catalog[a.catalog_idx].id);
                        let bb = fuel_burn_secs(self.catalog[b.catalog_idx].id);
                        ba.total_cmp(&bb)
                    })
                    .map(|s| s.catalog_idx)
            })?;
        let def_id = self.catalog[fuel_idx].id;
        let def_name = self.catalog[fuel_idx].name;
        let take = 4.min(self.count_item(def_id).clamp(1, u8::MAX as u32) as u8);
        let added = if let Some(existing) = self.furnace.fuel.as_mut() {
            if existing.catalog_idx != fuel_idx {
                return None;
            }
            let add = (64u8.saturating_sub(existing.count)).min(take);
            if add == 0 {
                return None;
            }
            existing.count += add;
            add
        } else {
            self.furnace.fuel = Some(ItemStack { catalog_idx: fuel_idx, count: take });
            take
        };
        if self.mode != GameMode::Creative {
            self.consume_item(def_id, added);
        }
        Some(format!("ADDED FUEL: {added}X {}", def_name.to_ascii_uppercase()))
    }

    pub fn furnace_take_output(&mut self) -> Option<String> {
        let (cat_idx, count) = {
            let out = self.furnace.output.as_ref()?;
            (out.catalog_idx, out.count)
        };
        if !self.can_fit_item(cat_idx, count) {
            return None;
        }
        let out = self.furnace.output.take()?;
        let id = self.catalog[out.catalog_idx].id;
        let name = self.catalog[out.catalog_idx].name;
        self.give_item(id, out.count);
        self.add_xp_points((out.count as u32).max(1));
        Some(format!("COLLECTED {}X {}", out.count, name.to_ascii_uppercase()))
    }

    pub fn add_effect(&mut self, kind: StatusEffectKind, duration_secs: f32) {
        if let Some(existing) = self.effects.iter_mut().find(|e| e.kind == kind) {
            existing.remaining_secs = existing.remaining_secs.max(duration_secs);
        } else {
            self.effects.push(ActiveEffect {
                kind,
                remaining_secs: duration_secs,
            });
        }
    }

    pub fn has_effect(&self, kind: StatusEffectKind) -> bool {
        self.effects.iter().any(|e| e.kind == kind && e.remaining_secs > 0.0)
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
        let frac = (self.xp_progress.clamp(0.0, 1.0) * xp_for_next_level(self.xp_level) as f32).floor() as u32;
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

    pub fn try_consume_selected(&mut self) -> Option<String> {
        let stack = self.hotbar[self.selected_slot].as_ref()?;
        let def = self.catalog.get(stack.catalog_idx)?.clone();
        match def.action {
            ItemAction::Food { hunger, heal } => {
                if self.hunger >= 20.0 && self.health >= self.max_health {
                    return None;
                }
                self.hunger = (self.hunger + hunger as f32).min(20.0);
                let sat_gain = ((hunger as f32) * 1.2).min(14.4);
                self.saturation = (self.saturation + sat_gain).min(self.hunger);
                self.health = (self.health + heal as f32).min(self.max_health);
                self.consume_one();
                Some(format!("ATE {}", def.name.to_ascii_uppercase()))
            }
            ItemAction::Potion(kind, secs) => {
                self.add_effect(kind, secs as f32);
                self.consume_one();
                Some(format!("EFFECT: {} ({secs}S)", kind.label()))
            }
            _ => {
                if let Some((slot, tier)) = Self::armor_item_spec(def.id) {
                    self.consume_one();
                    self.armor_loadout.equip(slot, tier);
                    self.sync_armor_points();
                    Some(format!("EQUIPPED {} (ARMOR {}/20)", def.name.to_ascii_uppercase(), self.armor))
                } else {
                    None
                }
            }
        }
    }

    pub fn consume_one(&mut self) {
        if self.mode == GameMode::Creative {
            return;
        }
        if let Some(stack) = self.hotbar[self.selected_slot].as_mut() {
            if stack.count > 1 {
                stack.count -= 1;
            } else {
                self.hotbar[self.selected_slot] = None;
            }
        }
    }

    /// Tick status effects, furnace smelting, underwater oxygen, hunger & natural regeneration.
    pub fn tick(&mut self, dt: f32, underwater: bool, sprinting: bool) {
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
                            "potion_swiftness" | "potion_swiftness_extended" | "potion_swiftness_ii" => "potion_speed",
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
            } else if self.hunger >= 20.0 && self.saturation > 0.0 && self.health < self.max_health {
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

    pub fn step_furnace_state(furnace: &mut FurnaceState, catalog: &[ItemDef], dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        if furnace.burn_remaining > 0.0 {
            furnace.burn_remaining = (furnace.burn_remaining - dt).max(0.0);
        }

        let recipe = furnace.input.as_ref().and_then(|st| {
            let input_id = catalog.get(st.catalog_idx)?.id;
            if !furnace.variant.accepts_input(input_id) {
                return None;
            }
            find_smelt_recipe(input_id)
        });
        let Some(recipe) = recipe else {
            furnace.smelt_progress = 0.0;
            furnace.smelt_duration = 0.0;
            return;
        };
        let Some(out_idx) = catalog.iter().position(|d| d.id == recipe.output_id) else {
            return;
        };
        // Check if output slot can accept out_idx
        let can_output = match &furnace.output {
            None => true,
            Some(o) => o.catalog_idx == out_idx && o.count < 64,
        };
        if !can_output {
            return;
        }

        // Ignite next fuel item if burn ran out
        if furnace.burn_remaining <= 0.0 {
            if let Some(fuel_st) = furnace.fuel.as_mut() {
                let burn = catalog
                    .get(fuel_st.catalog_idx)
                    .map(|d| fuel_burn_secs(d.id))
                    .unwrap_or(0.0);
                if burn > 0.0 {
                    furnace.burn_remaining = burn;
                    furnace.burn_max = burn;
                    if fuel_st.count > 1 {
                        fuel_st.count -= 1;
                    } else {
                        furnace.fuel = None;
                    }
                }
            }
        }

        if furnace.burn_remaining > 0.0 {
            let speed_scale = furnace.variant.smelt_duration_secs() / 10.0;
            let effective_smelt_secs = (recipe.smelt_secs * speed_scale).max(0.5);
            furnace.smelt_duration = effective_smelt_secs;
            furnace.smelt_progress += dt;
            if furnace.smelt_progress >= effective_smelt_secs {
                furnace.smelt_progress = 0.0;
                if let Some(inp) = furnace.input.as_mut() {
                    if inp.count > 1 {
                        inp.count -= 1;
                    } else {
                        furnace.input = None;
                    }
                }
                if let Some(out) = furnace.output.as_mut() {
                    out.count = (out.count + 1).min(64);
                } else {
                    furnace.output = Some(ItemStack { catalog_idx: out_idx, count: 1 });
                }
            }
        } else {
            furnace.smelt_progress = (furnace.smelt_progress - dt * 0.5).max(0.0);
        }
    }

    pub fn tick_furnace(&mut self, dt: f32) {
        Self::step_furnace_state(&mut self.furnace, &self.catalog, dt);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eating_food_and_potions_updates_vitals_and_effects() {
        let mut inv = PlayerInventory::new();
        inv.health = 10.0;
        inv.hunger = 10.0;
        inv.selected_slot = 7; // Steak
        assert!(inv.try_consume_selected().is_some());
        assert_eq!(inv.hunger, 18.0);
        assert_eq!(inv.health, 12.0);

        inv.selected_slot = 8; // Night Vision potion
        assert!(inv.try_consume_selected().is_some());
        assert!(inv.has_effect(StatusEffectKind::NightVision));
    }

    #[test]
    fn crafting_and_furnace_smelting_work_end_to_end() {
        let mut inv = PlayerInventory::new();
        // Craft Oak Planks x4 from Oak Log (recipe 0)
        assert!(inv.craft_recipe(0).is_some());
        assert!(inv.count_item("oak_planks") >= 4);

        // Smelt Raw Iron -> Iron Ingot in Furnace
        let raw_iron = inv.find_catalog_idx("raw_iron").unwrap();
        let coal = inv.find_catalog_idx("coal").unwrap();
        inv.furnace.input = Some(ItemStack { catalog_idx: raw_iron, count: 2 });
        inv.furnace.fuel = Some(ItemStack { catalog_idx: coal, count: 1 });
        for _ in 0..60 {
            inv.tick(0.1, false, false);
        }
        assert!(inv.furnace.output.is_some());
        assert!(inv.furnace_take_output().is_some());
        assert!(inv.count_item("iron_ingot") >= 1);
    }

    #[test]
    fn split_and_quick_move_hotbar_slots() {
        let mut inv = PlayerInventory::new();
        // Hotbar slot 3 starts with 32 cobblestone
        assert_eq!(inv.hotbar[3].as_ref().unwrap().count, 32);
        assert!(inv.split_hotbar_slot(3).is_some());
        assert_eq!(inv.hotbar[3].as_ref().unwrap().count, 16);
        assert!(inv.quick_move_hotbar_to_storage(3).is_some());
        assert!(inv.hotbar[3].is_none());
        assert_eq!(inv.count_item("cobblestone"), 32);
    }

    #[test]
    fn fire_resistance_blocks_fire_damage_and_tool_shatters_at_zero() {
        let mut inv = PlayerInventory::new();
        let start_hp = inv.health;
        inv.add_effect(StatusEffectKind::FireResistance, 30.0);
        assert!(!inv.apply_fire_damage(5.0));
        assert_eq!(inv.health, start_hp);

        // Damage diamond pickaxe in slot 0 until it shatters
        inv.selected_slot = 0;
        let mut broke = false;
        for _ in 0..10 {
            if inv.damage_selected_tool(0.35) {
                broke = true;
                break;
            }
        }
        assert!(broke);
        assert!(inv.hotbar[0].is_none());
    }

    #[test]
    fn craft_all_and_shield_durability_work() {
        let mut inv = PlayerInventory::new();
        // Oak Log (16) -> Oak Planks x4 (recipe 0)
        assert!(inv.can_craft_idx(0));
        let msg = inv.craft_recipe_all(0).expect("craft all should succeed");
        assert!(msg.contains("16X"));
        assert!(inv.count_item("oak_planks") >= 64);

        // Shield durability degrades and shatters at 0
        let mut shield_broke = false;
        for _ in 0..10 {
            if inv.damage_offhand_shield(0.35) {
                shield_broke = true;
                break;
            }
        }
        assert!(shield_broke);
        assert!(inv.offhand_durability.is_none());
    }

    #[test]
    fn java_q_drop_f_swap_and_pick_block_work() {
        let mut inv = PlayerInventory::new();
        // Slot 2 has 16 oak_log -> drop 1, then drop stack
        inv.selected_slot = 2;
        let (id, qty, _) = inv.drop_selected(false).expect("drop 1");
        assert_eq!(id, "oak_log");
        assert_eq!(qty, 1);
        assert_eq!(inv.hotbar[2].as_ref().unwrap().count, 15);
        let (_, qty_all, _) = inv.drop_selected(true).expect("drop stack");
        assert_eq!(qty_all, 15);
        assert!(inv.hotbar[2].is_none());

        // F-key bidirectional off-hand swap
        inv.selected_slot = 3; // 32 cobblestone
        let mut offhand = None;
        inv.swap_selected_with_offhand(&mut offhand);
        assert!(inv.hotbar[3].is_none());
        assert_eq!(offhand.unwrap().0, 32);
        inv.swap_selected_with_offhand(&mut offhand);
        assert!(offhand.is_none());
        assert_eq!(inv.hotbar[3].as_ref().unwrap().count, 32);

        // Middle-click pick block switches to cobblestone slot 3
        inv.selected_slot = 0;
        let reg = rc_world::BlockRegistry::bootstrap_vanilla_subset();
        assert!(inv.pick_block(rc_data::blocks::COBBLESTONE, &reg).is_some());
        assert_eq!(inv.selected_slot, 3);
        inv.give_item("redstone_lamp", 1);
        assert!(inv.pick_block(rc_data::blocks::REDSTONE_LAMP_ON, &reg).is_some());
    }
}

#[cfg(test)]
mod bundle_tests {
    use super::*;

    #[test]
    fn bundle_weight_and_selection_cycle_match_1_21_2() {
        let mut b = BundleContents {
            items: vec![("diamond".into(), 12), ("bread".into(), 20), ("emerald".into(), 32)],
            selected_idx: 0,
        };
        assert_eq!(b.weight(), 64);
        b.cycle_selection(1);
        assert_eq!(b.selected_idx, 1);
        b.cycle_selection(-2);
        assert_eq!(b.selected_idx, 2);
    }

    #[test]
    fn saved_hotbar_roundtrips_1_12_creative_toolbar() {
        let mut inv = PlayerInventory::new();
        inv.save_hotbar(2);
        let original = inv.hotbar[0].as_ref().map(|s| s.catalog_idx);
        inv.hotbar[0] = None;
        inv.load_hotbar(2);
        assert_eq!(inv.hotbar[0].as_ref().map(|s| s.catalog_idx), original);
    }
}

#[cfg(test)]
mod v70_station_tests {
    use super::*;

    #[test]
    fn crafter_slots_enchanting_and_stonecutter_work_end_to_end() {
        let mut inv = PlayerInventory::new_empty_survival();
        assert!(inv.toggle_crafter_slot(4));
        assert_eq!(inv.crafter_disabled_mask, 1 << 4);
        assert!(!inv.toggle_crafter_slot(4));
        assert_eq!(inv.crafter_disabled_mask, 0);

        inv.xp_level = 5;
        // Survival enchanting requires lapis_lazuli (1/2/3 for tiers 1/2/3)
        assert!(inv.enchant_tier(1).is_none());
        inv.give_item("lapis_lazuli", 3);
        assert!(inv.enchant_tier(1).is_some());
        assert_eq!(inv.armor_loadout.sharpness, 1);
        assert_eq!(inv.xp_level, 4);
        assert_eq!(inv.count_item("lapis_lazuli"), 2);
        assert!(inv.grindstone_disenchant().is_some());
        assert_eq!(inv.armor_loadout.sharpness, 0);
        assert_eq!(inv.xp_level, 5);

        inv.give_item("cobblestone", 2);
        assert!(inv.stonecut_variant("stone_bricks").is_some());
    }

    #[test]
    fn vanilla_xp_level_curve_matches_java() {
        assert_eq!(xp_for_next_level(0), 7);
        assert_eq!(xp_for_next_level(15), 37);
        assert_eq!(xp_for_next_level(16), 42);
        assert_eq!(xp_for_next_level(30), 112);
        assert_eq!(xp_for_next_level(31), 121);
        assert_eq!(total_xp_for_level(0), 0);
        assert_eq!(total_xp_for_level(16), 352);
        assert_eq!(total_xp_for_level(31), 1507);
    }

    #[test]
    fn brewing_stand_follows_vanilla_recipes_fuel_and_timer() {
        let mut stand = BrewingStandState::default();
        stand.bottles = [Some("water_bottle"), Some("water_bottle"), None];
        stand.ingredient = Some("nether_wart");
        assert!(!stand.step(20.0));
        assert_eq!(stand.bottles[0], Some("water_bottle"));

        stand.refuel();
        assert_eq!(stand.fuel_uses, 20);
        assert!(!stand.step(19.9));
        assert!(stand.step(0.2));
        assert_eq!(stand.fuel_uses, 19);
        assert_eq!(stand.bottles, [Some("awkward_potion"), Some("awkward_potion"), None]);
        assert!(stand.ingredient.is_none());

        stand.ingredient = Some("glistering_melon_slice");
        assert!(stand.step(20.0));
        assert_eq!(stand.bottles[0], Some("potion_healing"));

        stand.ingredient = Some("fermented_spider_eye");
        assert!(stand.step(20.0));
        assert_eq!(stand.bottles[0], Some("potion_harming"));
    }

    #[test]
    fn v75_wired_inventory_systems_work_end_to_end() {
        let mut inv = PlayerInventory::new();
        // 1. Villager trader wired: executes trade, advances XP/level, locks at max_uses
        inv.give_item("emerald", 64);
        let msg = inv.execute_villager_trade(5).expect("totem trade should succeed");
        assert!(msg.contains("TRADED"));
        assert_eq!(inv.villager_trader.xp, 30);
        assert_eq!(inv.villager_trader.level, crate::vanilla_systems::VillagerLevel::Apprentice);
        assert!(inv.execute_villager_trade(5).is_some());
        assert!(inv.execute_villager_trade(5).is_some());
        let locked = inv.execute_villager_trade(5).expect("4th trade returns locked message");
        assert!(locked.contains("LOCKED"));

        // 2. Brewing stand wired: 1 blaze_powder fuels 20 uses, unified 20s brewing cycle + busy guard
        inv.give_item("blaze_powder", 1);
        inv.give_item("magma_cream", 2);
        let q1 = inv.brew_potion(0).expect("queue first brew");
        assert!(q1.contains("BREWING"));
        assert_eq!(inv.brewing_stand.fuel_uses, 20);
        let busy = inv.brew_potion(0).expect("busy guard should report in-progress");
        assert!(busy.contains("IN PROGRESS"));
        assert_eq!(inv.count_item("magma_cream"), 1); // busy call must not consume extra reagent
        inv.tick(20.1, false, false);
        assert_eq!(inv.brewing_stand.fuel_uses, 19);
        assert!(inv.count_item("potion_fire_res") >= 1);
        assert!(inv.brew_potion(0).is_some());
        inv.tick(20.1, false, false);
        assert_eq!(inv.brewing_stand.fuel_uses, 18);

        // 3. Anvil prior-work escalation & Too Expensive cap
        inv.xp_level = 50;
        let tool_slot = inv.hotbar.iter().position(|s| s.as_ref().map(|x| inv.catalog[x.catalog_idx].is_tool_shape).unwrap_or(false)).unwrap_or(0);
        inv.selected_slot = tool_slot;
        inv.anvil_prior_work[tool_slot] = 6; // penalty = 63 >= 40
        let exp = inv.anvil_repair_selected().expect("should report too expensive");
        assert!(exp.contains("TOO EXPENSIVE"));

        // 4. Blast Furnace 2x smelting speed
        inv.furnace.variant = crate::block_entities::FurnaceVariant::BlastFurnace;
        inv.furnace.burn_remaining = 20.0;
        inv.furnace.burn_max = 20.0;
        if let Some(iron_idx) = inv.find_catalog_idx("iron_ore").or_else(|| inv.find_catalog_idx("raw_iron")) {
            inv.furnace.input = Some(ItemStack { catalog_idx: iron_idx, count: 1 });
            inv.tick_furnace(1.0);
            assert!(inv.furnace.smelt_duration > 0.0);
            let blast_dur = inv.furnace.smelt_duration;
            inv.furnace.variant = crate::block_entities::FurnaceVariant::Furnace;
            inv.tick_furnace(0.1);
            assert!((inv.furnace.smelt_duration - blast_dur * 2.0).abs() < 1e-4);
        }
    }
}
