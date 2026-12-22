//! Complete version-maintainable vanilla item catalog (45 items across Blocks,
//! Tools & Weapons, Materials, and Food & Potions).

use rc_world::BlockStateId;

use crate::blocks::*;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ItemCategory {
    Blocks,
    Tools,
    Materials,
    FoodAndPotions,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum StatusEffectKind {
    Speed,
    JumpBoost,
    NightVision,
    Regeneration,
    WaterBreathing,
    Haste,
    FireResistance,
    Poison,
}

impl StatusEffectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Speed => "SPEED",
            Self::JumpBoost => "JUMP BOOST",
            Self::NightVision => "NIGHT VISION",
            Self::Regeneration => "REGEN",
            Self::WaterBreathing => "WATER BREATH",
            Self::Haste => "HASTE",
            Self::FireResistance => "FIRE RES",
            Self::Poison => "POISON",
        }
    }

    pub fn color(self) -> [f32; 3] {
        match self {
            Self::Speed => [0.46, 0.78, 0.96],
            Self::JumpBoost => [0.42, 0.92, 0.48],
            Self::NightVision => [0.35, 0.42, 0.95],
            Self::Regeneration => [0.95, 0.42, 0.68],
            Self::WaterBreathing => [0.24, 0.64, 0.92],
            Self::Haste => [0.96, 0.84, 0.30],
            Self::FireResistance => [0.96, 0.56, 0.20],
            Self::Poison => [0.32, 0.68, 0.24],
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "speed" => Some(Self::Speed),
            "jump" | "jump_boost" => Some(Self::JumpBoost),
            "night_vision" | "nightvision" | "nv" => Some(Self::NightVision),
            "regeneration" | "regen" => Some(Self::Regeneration),
            "water_breathing" | "water" => Some(Self::WaterBreathing),
            "haste" => Some(Self::Haste),
            "fire_resistance" | "fire_res" | "fireres" => Some(Self::FireResistance),
            "poison" => Some(Self::Poison),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ItemAction {
    PlaceBlock(BlockStateId),
    Tool { kind: ToolKind, tier: ToolTier },
    Material,
    Food { hunger: u8, heal: u8 },
    Potion(StatusEffectKind, u16),
}

#[derive(Clone, Debug)]
pub struct ItemDef {
    pub id: &'static str,
    pub name: &'static str,
    pub category: ItemCategory,
    pub texture_key: &'static str,
    pub fallback_tile: u32,
    pub tint: [f32; 3],
    pub hand_color: [f32; 3],
    pub is_tool_shape: bool,
    pub max_stack: u8,
    pub action: ItemAction,
}

pub fn build_vanilla_item_catalog() -> Vec<ItemDef> {
    vec![
        // --- Building & Functional Blocks (0..=21) ---
        ItemDef { id: "stone", name: "Stone", category: ItemCategory::Blocks, texture_key: "block/stone", fallback_tile: 0, tint: [1.0; 3], hand_color: [0.52, 0.54, 0.57], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(STONE) },
        ItemDef { id: "dirt", name: "Dirt", category: ItemCategory::Blocks, texture_key: "block/dirt", fallback_tile: 1, tint: [1.0; 3], hand_color: [0.49, 0.34, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(DIRT) },
        ItemDef { id: "grass_block", name: "Grass Block", category: ItemCategory::Blocks, texture_key: "block/grass_block_side", fallback_tile: 3, tint: [1.0; 3], hand_color: [0.36, 0.68, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(GRASS) },
        ItemDef { id: "sand", name: "Sand", category: ItemCategory::Blocks, texture_key: "block/sand", fallback_tile: 4, tint: [1.0; 3], hand_color: [0.85, 0.78, 0.52], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(SAND) },
        ItemDef { id: "oak_log", name: "Oak Log", category: ItemCategory::Blocks, texture_key: "block/oak_log", fallback_tile: 5, tint: [1.0; 3], hand_color: [0.42, 0.29, 0.16], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_LOG) },
        ItemDef { id: "oak_leaves", name: "Oak Leaves", category: ItemCategory::Blocks, texture_key: "block/oak_leaves", fallback_tile: 7, tint: [0.45, 0.82, 0.30], hand_color: [0.26, 0.58, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_LEAVES) },
        ItemDef { id: "oak_planks", name: "Oak Planks", category: ItemCategory::Blocks, texture_key: "block/oak_planks", fallback_tile: 9, tint: [1.0; 3], hand_color: [0.64, 0.51, 0.31], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_PLANKS) },
        ItemDef { id: "cobblestone", name: "Cobblestone", category: ItemCategory::Blocks, texture_key: "block/cobblestone", fallback_tile: 10, tint: [1.0; 3], hand_color: [0.50, 0.50, 0.50], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(COBBLESTONE) },
        ItemDef { id: "glass", name: "Glass", category: ItemCategory::Blocks, texture_key: "block/glass", fallback_tile: 11, tint: [1.0; 3], hand_color: [0.78, 0.90, 0.96], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(GLASS) },
        ItemDef { id: "coal_ore", name: "Coal Ore", category: ItemCategory::Blocks, texture_key: "block/coal_ore", fallback_tile: 13, tint: [1.0; 3], hand_color: [0.30, 0.31, 0.33], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(COAL_ORE) },
        ItemDef { id: "iron_ore", name: "Iron Ore", category: ItemCategory::Blocks, texture_key: "block/iron_ore", fallback_tile: 14, tint: [1.0; 3], hand_color: [0.66, 0.54, 0.46], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(IRON_ORE) },
        ItemDef { id: "gold_ore", name: "Gold Ore", category: ItemCategory::Blocks, texture_key: "block/gold_ore", fallback_tile: 15, tint: [1.0; 3], hand_color: [0.87, 0.75, 0.27], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(GOLD_ORE) },
        ItemDef { id: "diamond_ore", name: "Diamond Ore", category: ItemCategory::Blocks, texture_key: "block/diamond_ore", fallback_tile: 16, tint: [1.0; 3], hand_color: [0.34, 0.85, 0.88], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(DIAMOND_ORE) },
        ItemDef { id: "bricks", name: "Bricks", category: ItemCategory::Blocks, texture_key: "block/bricks", fallback_tile: 17, tint: [1.0; 3], hand_color: [0.59, 0.36, 0.29], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(BRICKS) },
        ItemDef { id: "crafting_table", name: "Crafting Table", category: ItemCategory::Blocks, texture_key: "block/crafting_table_side", fallback_tile: 18, tint: [1.0; 3], hand_color: [0.55, 0.39, 0.24], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(CRAFTING_TABLE) },
        ItemDef { id: "torch", name: "Torch", category: ItemCategory::Blocks, texture_key: "block/torch", fallback_tile: 15, tint: [1.0, 0.90, 0.55], hand_color: [1.0, 0.82, 0.32], is_tool_shape: true, max_stack: 64, action: ItemAction::PlaceBlock(TORCH) },
        ItemDef { id: "furnace", name: "Furnace", category: ItemCategory::Blocks, texture_key: "block/furnace_front", fallback_tile: 10, tint: [0.85, 0.85, 0.88], hand_color: [0.44, 0.45, 0.48], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(FURNACE) },
        ItemDef { id: "chest", name: "Chest", category: ItemCategory::Blocks, texture_key: "block/oak_planks", fallback_tile: 9, tint: [0.88, 0.68, 0.38], hand_color: [0.68, 0.48, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(CHEST) },
        ItemDef { id: "glowstone", name: "Glowstone", category: ItemCategory::Blocks, texture_key: "block/glowstone", fallback_tile: 15, tint: [1.0, 0.94, 0.68], hand_color: [0.98, 0.88, 0.52], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(GLOWSTONE) },
        ItemDef { id: "oak_slab", name: "Oak Slab", category: ItemCategory::Blocks, texture_key: "block/oak_planks", fallback_tile: 9, tint: [1.0; 3], hand_color: [0.64, 0.51, 0.31], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_SLAB) },
        ItemDef { id: "tall_grass", name: "Short Grass", category: ItemCategory::Blocks, texture_key: "block/short_grass", fallback_tile: 7, tint: [0.46, 0.84, 0.32], hand_color: [0.36, 0.72, 0.26], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(TALL_GRASS) },
        ItemDef { id: "poppy", name: "Poppy", category: ItemCategory::Blocks, texture_key: "block/poppy", fallback_tile: 17, tint: [1.0; 3], hand_color: [0.92, 0.20, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(POPPY) },
        ItemDef { id: "redstone_torch", name: "Redstone Torch", category: ItemCategory::Blocks, texture_key: "block/redstone_torch", fallback_tile: 17, tint: [1.0, 0.28, 0.24], hand_color: [0.96, 0.22, 0.18], is_tool_shape: true, max_stack: 64, action: ItemAction::PlaceBlock(REDSTONE_TORCH) },
        ItemDef { id: "redstone", name: "Redstone Dust", category: ItemCategory::Blocks, texture_key: "item/redstone", fallback_tile: 17, tint: [0.96, 0.16, 0.16], hand_color: [0.92, 0.14, 0.14], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(REDSTONE_WIRE) },
        ItemDef { id: "redstone_lamp", name: "Redstone Lamp", category: ItemCategory::Blocks, texture_key: "block/redstone_lamp", fallback_tile: 10, tint: [0.82, 0.64, 0.42], hand_color: [0.68, 0.48, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(REDSTONE_LAMP_OFF) },
        ItemDef { id: "lever", name: "Lever", category: ItemCategory::Blocks, texture_key: "block/lever", fallback_tile: 10, tint: [0.78, 0.72, 0.62], hand_color: [0.62, 0.56, 0.48], is_tool_shape: true, max_stack: 64, action: ItemAction::PlaceBlock(LEVER_OFF) },
        ItemDef { id: "red_bed", name: "Red Bed", category: ItemCategory::Blocks, texture_key: "block/red_wool", fallback_tile: 17, tint: [0.94, 0.22, 0.22], hand_color: [0.88, 0.20, 0.20], is_tool_shape: false, max_stack: 1, action: ItemAction::PlaceBlock(RED_BED) },
        ItemDef { id: "oak_door", name: "Oak Door", category: ItemCategory::Blocks, texture_key: "item/oak_door", fallback_tile: 9, tint: [0.86, 0.70, 0.46], hand_color: [0.68, 0.52, 0.30], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_DOOR_CLOSED) },
        ItemDef { id: "obsidian", name: "Obsidian", category: ItemCategory::Blocks, texture_key: "block/obsidian", fallback_tile: 12, tint: [0.22, 0.14, 0.32], hand_color: [0.16, 0.10, 0.24], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OBSIDIAN) },
        ItemDef { id: "netherrack", name: "Netherrack", category: ItemCategory::Blocks, texture_key: "block/netherrack", fallback_tile: 17, tint: [0.76, 0.28, 0.28], hand_color: [0.58, 0.20, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(NETHERRACK) },
        ItemDef { id: "soul_sand", name: "Soul Sand", category: ItemCategory::Blocks, texture_key: "block/soul_sand", fallback_tile: 1, tint: [0.46, 0.36, 0.28], hand_color: [0.36, 0.26, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(SOUL_SAND) },
        ItemDef { id: "enchanting_table", name: "Enchanting Table", category: ItemCategory::Blocks, texture_key: "block/enchanting_table_top", fallback_tile: 12, tint: [0.52, 0.22, 0.68], hand_color: [0.42, 0.18, 0.54], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(ENCHANTING_TABLE) },
        // --- Tools & Combat (22..=31) ---
        ItemDef { id: "wooden_pickaxe", name: "Wooden Pickaxe", category: ItemCategory::Tools, texture_key: "item/wooden_pickaxe", fallback_tile: 9, tint: [1.0; 3], hand_color: [0.60, 0.45, 0.25], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Pickaxe, tier: ToolTier::Wood } },
        ItemDef { id: "stone_pickaxe", name: "Stone Pickaxe", category: ItemCategory::Tools, texture_key: "item/stone_pickaxe", fallback_tile: 10, tint: [1.0; 3], hand_color: [0.56, 0.56, 0.58], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Pickaxe, tier: ToolTier::Stone } },
        ItemDef { id: "iron_pickaxe", name: "Iron Pickaxe", category: ItemCategory::Tools, texture_key: "item/iron_pickaxe", fallback_tile: 14, tint: [1.0; 3], hand_color: [0.84, 0.85, 0.88], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Pickaxe, tier: ToolTier::Iron } },
        ItemDef { id: "diamond_pickaxe", name: "Diamond Pickaxe", category: ItemCategory::Tools, texture_key: "item/diamond_pickaxe", fallback_tile: 16, tint: [1.0; 3], hand_color: [0.32, 0.88, 0.90], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Pickaxe, tier: ToolTier::Diamond } },
        ItemDef { id: "iron_axe", name: "Iron Axe", category: ItemCategory::Tools, texture_key: "item/iron_axe", fallback_tile: 14, tint: [1.0; 3], hand_color: [0.80, 0.82, 0.85], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Axe, tier: ToolTier::Iron } },
        ItemDef { id: "diamond_axe", name: "Diamond Axe", category: ItemCategory::Tools, texture_key: "item/diamond_axe", fallback_tile: 16, tint: [1.0; 3], hand_color: [0.32, 0.88, 0.90], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Axe, tier: ToolTier::Diamond } },
        ItemDef { id: "iron_shovel", name: "Iron Shovel", category: ItemCategory::Tools, texture_key: "item/iron_shovel", fallback_tile: 14, tint: [1.0; 3], hand_color: [0.76, 0.78, 0.82], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Shovel, tier: ToolTier::Iron } },
        ItemDef { id: "iron_sword", name: "Iron Sword", category: ItemCategory::Tools, texture_key: "item/iron_sword", fallback_tile: 14, tint: [1.0; 3], hand_color: [0.84, 0.86, 0.90], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Sword, tier: ToolTier::Iron } },
        ItemDef { id: "diamond_sword", name: "Diamond Sword", category: ItemCategory::Tools, texture_key: "item/diamond_sword", fallback_tile: 16, tint: [1.0; 3], hand_color: [0.38, 0.92, 0.94], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Sword, tier: ToolTier::Diamond } },
        ItemDef { id: "bow", name: "Bow", category: ItemCategory::Tools, texture_key: "item/bow", fallback_tile: 5, tint: [1.0; 3], hand_color: [0.58, 0.40, 0.22], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Hand, tier: ToolTier::Wood } },
        ItemDef { id: "diamond_helmet", name: "Diamond Helmet", category: ItemCategory::Tools, texture_key: "item/diamond_helmet", fallback_tile: 16, tint: [0.36, 0.90, 0.94], hand_color: [0.34, 0.88, 0.92], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "diamond_chestplate", name: "Diamond Chestplate", category: ItemCategory::Tools, texture_key: "item/diamond_chestplate", fallback_tile: 16, tint: [0.36, 0.90, 0.94], hand_color: [0.34, 0.88, 0.92], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "diamond_leggings", name: "Diamond Leggings", category: ItemCategory::Tools, texture_key: "item/diamond_leggings", fallback_tile: 16, tint: [0.36, 0.90, 0.94], hand_color: [0.34, 0.88, 0.92], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "diamond_boots", name: "Diamond Boots", category: ItemCategory::Tools, texture_key: "item/diamond_boots", fallback_tile: 16, tint: [0.36, 0.90, 0.94], hand_color: [0.34, 0.88, 0.92], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        // --- Raw & Crafted Materials (32..=39) ---
        ItemDef { id: "stick", name: "Stick", category: ItemCategory::Materials, texture_key: "item/stick", fallback_tile: 5, tint: [1.0; 3], hand_color: [0.52, 0.36, 0.18], is_tool_shape: true, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "coal", name: "Coal", category: ItemCategory::Materials, texture_key: "item/coal", fallback_tile: 13, tint: [1.0; 3], hand_color: [0.18, 0.18, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "raw_iron", name: "Raw Iron", category: ItemCategory::Materials, texture_key: "item/raw_iron", fallback_tile: 14, tint: [1.0; 3], hand_color: [0.74, 0.62, 0.52], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "iron_ingot", name: "Iron Ingot", category: ItemCategory::Materials, texture_key: "item/iron_ingot", fallback_tile: 14, tint: [1.0; 3], hand_color: [0.88, 0.89, 0.92], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "raw_gold", name: "Raw Gold", category: ItemCategory::Materials, texture_key: "item/raw_gold", fallback_tile: 15, tint: [1.0; 3], hand_color: [0.92, 0.78, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "gold_ingot", name: "Gold Ingot", category: ItemCategory::Materials, texture_key: "item/gold_ingot", fallback_tile: 15, tint: [1.0; 3], hand_color: [0.98, 0.84, 0.26], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "diamond", name: "Diamond", category: ItemCategory::Materials, texture_key: "item/diamond", fallback_tile: 16, tint: [1.0; 3], hand_color: [0.34, 0.90, 0.94], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "wheat", name: "Wheat", category: ItemCategory::Materials, texture_key: "item/wheat", fallback_tile: 4, tint: [1.0; 3], hand_color: [0.86, 0.74, 0.30], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        // --- Food & Potions (40..=47) ---
        ItemDef { id: "cooked_beef", name: "Steak", category: ItemCategory::FoodAndPotions, texture_key: "item/cooked_beef", fallback_tile: 17, tint: [1.0; 3], hand_color: [0.56, 0.28, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::Food { hunger: 8, heal: 2 } },
        ItemDef { id: "golden_apple", name: "Golden Apple", category: ItemCategory::FoodAndPotions, texture_key: "item/golden_apple", fallback_tile: 15, tint: [1.0; 3], hand_color: [0.96, 0.82, 0.24], is_tool_shape: false, max_stack: 64, action: ItemAction::Food { hunger: 6, heal: 8 } },
        ItemDef { id: "bread", name: "Bread", category: ItemCategory::FoodAndPotions, texture_key: "item/bread", fallback_tile: 4, tint: [1.0; 3], hand_color: [0.78, 0.60, 0.30], is_tool_shape: false, max_stack: 64, action: ItemAction::Food { hunger: 5, heal: 1 } },
        ItemDef { id: "potion_night_vision", name: "Night Vision", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", fallback_tile: 8, tint: [0.35, 0.45, 0.98], hand_color: [0.35, 0.45, 0.98], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::NightVision, 180) },
        ItemDef { id: "potion_speed", name: "Swiftness", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", fallback_tile: 16, tint: [0.46, 0.80, 0.98], hand_color: [0.46, 0.80, 0.98], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::Speed, 120) },
        ItemDef { id: "potion_jump", name: "Leaping", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", fallback_tile: 2, tint: [0.42, 0.94, 0.48], hand_color: [0.42, 0.94, 0.48], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::JumpBoost, 120) },
        ItemDef { id: "potion_regen", name: "Regeneration", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", fallback_tile: 17, tint: [0.96, 0.44, 0.70], hand_color: [0.96, 0.44, 0.70], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::Regeneration, 45) },
        ItemDef { id: "potion_haste", name: "Haste Brew", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", fallback_tile: 15, tint: [0.96, 0.84, 0.30], hand_color: [0.96, 0.84, 0.30], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::Haste, 90) },
        // --- Java Survival Utilities & Endgame Gear ---
        ItemDef { id: "bucket", name: "Bucket", category: ItemCategory::Tools, texture_key: "item/bucket", fallback_tile: 14, tint: [0.85, 0.86, 0.90], hand_color: [0.82, 0.84, 0.88], is_tool_shape: false, max_stack: 16, action: ItemAction::Material },
        ItemDef { id: "water_bucket", name: "Water Bucket", category: ItemCategory::Tools, texture_key: "item/water_bucket", fallback_tile: 8, tint: [0.24, 0.56, 0.96], hand_color: [0.24, 0.56, 0.96], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "flint_and_steel", name: "Flint and Steel", category: ItemCategory::Tools, texture_key: "item/flint_and_steel", fallback_tile: 13, tint: [0.78, 0.80, 0.84], hand_color: [0.76, 0.78, 0.82], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Hand, tier: ToolTier::Iron } },
        ItemDef { id: "bone_meal", name: "Bone Meal", category: ItemCategory::Materials, texture_key: "item/bone_meal", fallback_tile: 11, tint: [0.95, 0.95, 0.92], hand_color: [0.95, 0.95, 0.92], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "arrow", name: "Arrow", category: ItemCategory::Tools, texture_key: "item/arrow", fallback_tile: 5, tint: [0.86, 0.82, 0.72], hand_color: [0.82, 0.78, 0.68], is_tool_shape: true, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "ender_pearl", name: "Ender Pearl", category: ItemCategory::Tools, texture_key: "item/ender_pearl", fallback_tile: 16, tint: [0.12, 0.52, 0.48], hand_color: [0.12, 0.56, 0.50], is_tool_shape: false, max_stack: 16, action: ItemAction::Material },
        ItemDef { id: "firework_rocket", name: "Firework Rocket", category: ItemCategory::Tools, texture_key: "item/firework_rocket", fallback_tile: 17, tint: [0.96, 0.34, 0.28], hand_color: [0.96, 0.34, 0.28], is_tool_shape: true, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "totem_of_undying", name: "Totem of Undying", category: ItemCategory::Tools, texture_key: "item/totem_of_undying", fallback_tile: 15, tint: [0.98, 0.84, 0.24], hand_color: [0.98, 0.84, 0.24], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "emerald", name: "Emerald", category: ItemCategory::Materials, texture_key: "item/emerald", fallback_tile: 2, tint: [0.16, 0.86, 0.42], hand_color: [0.16, 0.86, 0.42], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "blaze_powder", name: "Blaze Powder", category: ItemCategory::Materials, texture_key: "item/blaze_powder", fallback_tile: 15, tint: [0.98, 0.62, 0.14], hand_color: [0.98, 0.62, 0.14], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "nether_wart", name: "Nether Wart", category: ItemCategory::Materials, texture_key: "item/nether_wart", fallback_tile: 17, tint: [0.68, 0.16, 0.22], hand_color: [0.68, 0.16, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "potion_fire_res", name: "Fire Resistance", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", fallback_tile: 15, tint: [0.96, 0.56, 0.20], hand_color: [0.96, 0.56, 0.20], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::FireResistance, 180) },
    ]
}
