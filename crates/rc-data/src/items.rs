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
    Wither,
    Absorption,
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
            Self::Wither => "WITHER",
            Self::Absorption => "ABSORPTION",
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
            Self::Wither => [0.22, 0.16, 0.16],
            Self::Absorption => [0.98, 0.82, 0.14],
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
            "wither" => Some(Self::Wither),
            "absorption" => Some(Self::Absorption),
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
    pub tint: [f32; 3],
    pub hand_color: [f32; 3],
    pub is_tool_shape: bool,
    pub max_stack: u8,
    pub action: ItemAction,
}

pub fn build_vanilla_item_catalog() -> Vec<ItemDef> {
    vec![
        // --- Building & Functional Blocks (0..=21) ---
        ItemDef { id: "stone", name: "Stone", category: ItemCategory::Blocks, texture_key: "block/stone", tint: [1.0; 3], hand_color: [0.52, 0.54, 0.57], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(STONE) },
        ItemDef { id: "dirt", name: "Dirt", category: ItemCategory::Blocks, texture_key: "block/dirt", tint: [1.0; 3], hand_color: [0.49, 0.34, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(DIRT) },
        ItemDef { id: "grass_block", name: "Grass Block", category: ItemCategory::Blocks, texture_key: "block/grass_block_side", tint: [1.0; 3], hand_color: [0.36, 0.68, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(GRASS) },
        ItemDef { id: "sand", name: "Sand", category: ItemCategory::Blocks, texture_key: "block/sand", tint: [1.0; 3], hand_color: [0.85, 0.78, 0.52], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(SAND) },
        ItemDef { id: "oak_log", name: "Oak Log", category: ItemCategory::Blocks, texture_key: "block/oak_log", tint: [1.0; 3], hand_color: [0.42, 0.29, 0.16], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_LOG) },
        ItemDef { id: "oak_leaves", name: "Oak Leaves", category: ItemCategory::Blocks, texture_key: "block/oak_leaves", tint: [0.45, 0.82, 0.30], hand_color: [0.26, 0.58, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_LEAVES) },
        ItemDef { id: "oak_planks", name: "Oak Planks", category: ItemCategory::Blocks, texture_key: "block/oak_planks", tint: [1.0; 3], hand_color: [0.64, 0.51, 0.31], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_PLANKS) },
        ItemDef { id: "cobblestone", name: "Cobblestone", category: ItemCategory::Blocks, texture_key: "block/cobblestone", tint: [1.0; 3], hand_color: [0.50, 0.50, 0.50], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(COBBLESTONE) },
        ItemDef { id: "glass", name: "Glass", category: ItemCategory::Blocks, texture_key: "block/glass", tint: [1.0; 3], hand_color: [0.78, 0.90, 0.96], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(GLASS) },
        ItemDef { id: "coal_ore", name: "Coal Ore", category: ItemCategory::Blocks, texture_key: "block/coal_ore", tint: [1.0; 3], hand_color: [0.30, 0.31, 0.33], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(COAL_ORE) },
        ItemDef { id: "iron_ore", name: "Iron Ore", category: ItemCategory::Blocks, texture_key: "block/iron_ore", tint: [1.0; 3], hand_color: [0.66, 0.54, 0.46], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(IRON_ORE) },
        ItemDef { id: "gold_ore", name: "Gold Ore", category: ItemCategory::Blocks, texture_key: "block/gold_ore", tint: [1.0; 3], hand_color: [0.87, 0.75, 0.27], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(GOLD_ORE) },
        ItemDef { id: "diamond_ore", name: "Diamond Ore", category: ItemCategory::Blocks, texture_key: "block/diamond_ore", tint: [1.0; 3], hand_color: [0.34, 0.85, 0.88], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(DIAMOND_ORE) },
        ItemDef { id: "bricks", name: "Bricks", category: ItemCategory::Blocks, texture_key: "block/bricks", tint: [1.0; 3], hand_color: [0.59, 0.36, 0.29], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(BRICKS) },
        ItemDef { id: "crafting_table", name: "Crafting Table", category: ItemCategory::Blocks, texture_key: "block/crafting_table_side", tint: [1.0; 3], hand_color: [0.55, 0.39, 0.24], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(CRAFTING_TABLE) },
        ItemDef { id: "torch", name: "Torch", category: ItemCategory::Blocks, texture_key: "block/torch", tint: [1.0; 3], hand_color: [1.0, 0.82, 0.32], is_tool_shape: true, max_stack: 64, action: ItemAction::PlaceBlock(TORCH) },
        ItemDef { id: "furnace", name: "Furnace", category: ItemCategory::Blocks, texture_key: "block/furnace_front", tint: [1.0; 3], hand_color: [0.44, 0.45, 0.48], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(FURNACE) },
        ItemDef { id: "chest", name: "Chest", category: ItemCategory::Blocks, texture_key: "entity/chest_front", tint: [1.0; 3], hand_color: [0.68, 0.48, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(CHEST) },
        ItemDef { id: "glowstone", name: "Glowstone", category: ItemCategory::Blocks, texture_key: "block/glowstone", tint: [1.0; 3], hand_color: [0.98, 0.88, 0.52], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(GLOWSTONE) },
        ItemDef { id: "oak_slab", name: "Oak Slab", category: ItemCategory::Blocks, texture_key: "block/oak_planks", tint: [1.0; 3], hand_color: [0.64, 0.51, 0.31], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_SLAB) },
        ItemDef { id: "tall_grass", name: "Short Grass", category: ItemCategory::Blocks, texture_key: "block/short_grass", tint: [0.46, 0.84, 0.32], hand_color: [0.36, 0.72, 0.26], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(TALL_GRASS) },
        ItemDef { id: "poppy", name: "Poppy", category: ItemCategory::Blocks, texture_key: "block/poppy", tint: [1.0; 3], hand_color: [0.92, 0.20, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(POPPY) },
        ItemDef { id: "redstone_torch", name: "Redstone Torch", category: ItemCategory::Blocks, texture_key: "block/redstone_torch", tint: [1.0; 3], hand_color: [0.96, 0.22, 0.18], is_tool_shape: true, max_stack: 64, action: ItemAction::PlaceBlock(REDSTONE_TORCH) },
        ItemDef { id: "redstone", name: "Redstone Dust", category: ItemCategory::Blocks, texture_key: "item/redstone", tint: [1.0; 3], hand_color: [0.92, 0.14, 0.14], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(REDSTONE_WIRE) },
        ItemDef { id: "redstone_lamp", name: "Redstone Lamp", category: ItemCategory::Blocks, texture_key: "block/redstone_lamp", tint: [1.0; 3], hand_color: [0.68, 0.48, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(REDSTONE_LAMP_OFF) },
        ItemDef { id: "lever", name: "Lever", category: ItemCategory::Blocks, texture_key: "block/lever", tint: [1.0; 3], hand_color: [0.62, 0.56, 0.48], is_tool_shape: true, max_stack: 64, action: ItemAction::PlaceBlock(LEVER_OFF) },
        ItemDef { id: "red_bed", name: "Red Bed", category: ItemCategory::Blocks, texture_key: "block/red_wool", tint: [1.0; 3], hand_color: [0.88, 0.20, 0.20], is_tool_shape: false, max_stack: 1, action: ItemAction::PlaceBlock(RED_BED) },
        ItemDef { id: "oak_door", name: "Oak Door", category: ItemCategory::Blocks, texture_key: "item/oak_door", tint: [1.0; 3], hand_color: [0.68, 0.52, 0.30], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OAK_DOOR_CLOSED) },
        ItemDef { id: "obsidian", name: "Obsidian", category: ItemCategory::Blocks, texture_key: "block/obsidian", tint: [1.0; 3], hand_color: [0.16, 0.10, 0.24], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(OBSIDIAN) },
        ItemDef { id: "netherrack", name: "Netherrack", category: ItemCategory::Blocks, texture_key: "block/netherrack", tint: [1.0; 3], hand_color: [0.58, 0.20, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(NETHERRACK) },
        ItemDef { id: "soul_sand", name: "Soul Sand", category: ItemCategory::Blocks, texture_key: "block/soul_sand", tint: [1.0; 3], hand_color: [0.36, 0.26, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(SOUL_SAND) },
        ItemDef { id: "enchanting_table", name: "Enchanting Table", category: ItemCategory::Blocks, texture_key: "block/enchanting_table_top", tint: [1.0; 3], hand_color: [0.42, 0.18, 0.54], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(ENCHANTING_TABLE) },
        ItemDef { id: "redstone_repeater", name: "Redstone Repeater", category: ItemCategory::Blocks, texture_key: "item/repeater", tint: [1.0; 3], hand_color: [0.62, 0.56, 0.54], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(REDSTONE_REPEATER_OFF) },
        ItemDef { id: "end_stone", name: "End Stone", category: ItemCategory::Blocks, texture_key: "block/end_stone", tint: [1.0; 3], hand_color: [0.86, 0.88, 0.64], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(END_STONE) },
        ItemDef { id: "piston", name: "Piston", category: ItemCategory::Blocks, texture_key: "block/piston_side", tint: [1.0; 3], hand_color: [0.58, 0.52, 0.42], is_tool_shape: false, max_stack: 64, action: ItemAction::PlaceBlock(PISTON_OFF) },
        // --- Tools & Combat (22..=31) ---
        ItemDef { id: "wooden_pickaxe", name: "Wooden Pickaxe", category: ItemCategory::Tools, texture_key: "item/wooden_pickaxe", tint: [1.0; 3], hand_color: [0.60, 0.45, 0.25], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Pickaxe, tier: ToolTier::Wood } },
        ItemDef { id: "stone_pickaxe", name: "Stone Pickaxe", category: ItemCategory::Tools, texture_key: "item/stone_pickaxe", tint: [1.0; 3], hand_color: [0.56, 0.56, 0.58], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Pickaxe, tier: ToolTier::Stone } },
        ItemDef { id: "iron_pickaxe", name: "Iron Pickaxe", category: ItemCategory::Tools, texture_key: "item/iron_pickaxe", tint: [1.0; 3], hand_color: [0.84, 0.85, 0.88], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Pickaxe, tier: ToolTier::Iron } },
        ItemDef { id: "diamond_pickaxe", name: "Diamond Pickaxe", category: ItemCategory::Tools, texture_key: "item/diamond_pickaxe", tint: [1.0; 3], hand_color: [0.32, 0.88, 0.90], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Pickaxe, tier: ToolTier::Diamond } },
        ItemDef { id: "iron_axe", name: "Iron Axe", category: ItemCategory::Tools, texture_key: "item/iron_axe", tint: [1.0; 3], hand_color: [0.80, 0.82, 0.85], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Axe, tier: ToolTier::Iron } },
        ItemDef { id: "diamond_axe", name: "Diamond Axe", category: ItemCategory::Tools, texture_key: "item/diamond_axe", tint: [1.0; 3], hand_color: [0.32, 0.88, 0.90], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Axe, tier: ToolTier::Diamond } },
        ItemDef { id: "iron_shovel", name: "Iron Shovel", category: ItemCategory::Tools, texture_key: "item/iron_shovel", tint: [1.0; 3], hand_color: [0.76, 0.78, 0.82], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Shovel, tier: ToolTier::Iron } },
        ItemDef { id: "iron_sword", name: "Iron Sword", category: ItemCategory::Tools, texture_key: "item/iron_sword", tint: [1.0; 3], hand_color: [0.84, 0.86, 0.90], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Sword, tier: ToolTier::Iron } },
        ItemDef { id: "diamond_sword", name: "Diamond Sword", category: ItemCategory::Tools, texture_key: "item/diamond_sword", tint: [1.0; 3], hand_color: [0.38, 0.92, 0.94], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Sword, tier: ToolTier::Diamond } },
        ItemDef { id: "bow", name: "Bow", category: ItemCategory::Tools, texture_key: "item/bow", tint: [1.0; 3], hand_color: [0.58, 0.40, 0.22], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Hand, tier: ToolTier::Wood } },
        ItemDef { id: "diamond_helmet", name: "Diamond Helmet", category: ItemCategory::Tools, texture_key: "item/diamond_helmet", tint: [1.0; 3], hand_color: [0.34, 0.88, 0.92], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "diamond_chestplate", name: "Diamond Chestplate", category: ItemCategory::Tools, texture_key: "item/diamond_chestplate", tint: [1.0; 3], hand_color: [0.34, 0.88, 0.92], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "diamond_leggings", name: "Diamond Leggings", category: ItemCategory::Tools, texture_key: "item/diamond_leggings", tint: [1.0; 3], hand_color: [0.34, 0.88, 0.92], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "diamond_boots", name: "Diamond Boots", category: ItemCategory::Tools, texture_key: "item/diamond_boots", tint: [1.0; 3], hand_color: [0.34, 0.88, 0.92], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        // --- Raw & Crafted Materials (32..=39) ---
        ItemDef { id: "stick", name: "Stick", category: ItemCategory::Materials, texture_key: "item/stick", tint: [1.0; 3], hand_color: [0.52, 0.36, 0.18], is_tool_shape: true, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "coal", name: "Coal", category: ItemCategory::Materials, texture_key: "item/coal", tint: [1.0; 3], hand_color: [0.18, 0.18, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "raw_iron", name: "Raw Iron", category: ItemCategory::Materials, texture_key: "item/raw_iron", tint: [1.0; 3], hand_color: [0.74, 0.62, 0.52], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "iron_ingot", name: "Iron Ingot", category: ItemCategory::Materials, texture_key: "item/iron_ingot", tint: [1.0; 3], hand_color: [0.88, 0.89, 0.92], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "raw_gold", name: "Raw Gold", category: ItemCategory::Materials, texture_key: "item/raw_gold", tint: [1.0; 3], hand_color: [0.92, 0.78, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "gold_ingot", name: "Gold Ingot", category: ItemCategory::Materials, texture_key: "item/gold_ingot", tint: [1.0; 3], hand_color: [0.98, 0.84, 0.26], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "diamond", name: "Diamond", category: ItemCategory::Materials, texture_key: "item/diamond", tint: [1.0; 3], hand_color: [0.34, 0.90, 0.94], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "wheat", name: "Wheat", category: ItemCategory::Materials, texture_key: "item/wheat", tint: [1.0; 3], hand_color: [0.86, 0.74, 0.30], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        // --- Food & Potions (40..=47) ---
        ItemDef { id: "cooked_beef", name: "Steak", category: ItemCategory::FoodAndPotions, texture_key: "item/cooked_beef", tint: [1.0; 3], hand_color: [0.56, 0.28, 0.20], is_tool_shape: false, max_stack: 64, action: ItemAction::Food { hunger: 8, heal: 2 } },
        ItemDef { id: "raw_beef", name: "Raw Beef", category: ItemCategory::FoodAndPotions, texture_key: "item/beef", tint: [1.0; 3], hand_color: [0.78, 0.28, 0.26], is_tool_shape: false, max_stack: 64, action: ItemAction::Food { hunger: 3, heal: 0 } },
        ItemDef { id: "lapis_lazuli", name: "Lapis Lazuli", category: ItemCategory::Materials, texture_key: "item/lapis_lazuli", tint: [1.0; 3], hand_color: [0.18, 0.34, 0.86], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "golden_apple", name: "Golden Apple", category: ItemCategory::FoodAndPotions, texture_key: "item/golden_apple", tint: [1.0; 3], hand_color: [0.96, 0.82, 0.24], is_tool_shape: false, max_stack: 64, action: ItemAction::Food { hunger: 6, heal: 8 } },
        ItemDef { id: "bread", name: "Bread", category: ItemCategory::FoodAndPotions, texture_key: "item/bread", tint: [1.0; 3], hand_color: [0.78, 0.60, 0.30], is_tool_shape: false, max_stack: 64, action: ItemAction::Food { hunger: 5, heal: 1 } },
        ItemDef { id: "potion_night_vision", name: "Night Vision", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", tint: [0.35, 0.45, 0.98], hand_color: [0.35, 0.45, 0.98], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::NightVision, 180) },
        ItemDef { id: "potion_speed", name: "Swiftness", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", tint: [0.46, 0.80, 0.98], hand_color: [0.46, 0.80, 0.98], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::Speed, 120) },
        ItemDef { id: "potion_jump", name: "Leaping", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", tint: [0.42, 0.94, 0.48], hand_color: [0.42, 0.94, 0.48], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::JumpBoost, 120) },
        ItemDef { id: "potion_regen", name: "Regeneration", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", tint: [0.96, 0.44, 0.70], hand_color: [0.96, 0.44, 0.70], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::Regeneration, 45) },
        ItemDef { id: "potion_haste", name: "Haste Brew", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", tint: [0.96, 0.84, 0.30], hand_color: [0.96, 0.84, 0.30], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::Haste, 90) },
        // --- Java Survival Utilities & Endgame Gear ---
        ItemDef { id: "bucket", name: "Bucket", category: ItemCategory::Tools, texture_key: "item/bucket", tint: [1.0; 3], hand_color: [0.82, 0.84, 0.88], is_tool_shape: false, max_stack: 16, action: ItemAction::Material },
        ItemDef { id: "water_bucket", name: "Water Bucket", category: ItemCategory::Tools, texture_key: "item/water_bucket", tint: [1.0; 3], hand_color: [0.24, 0.56, 0.96], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "flint_and_steel", name: "Flint and Steel", category: ItemCategory::Tools, texture_key: "item/flint_and_steel", tint: [1.0; 3], hand_color: [0.76, 0.78, 0.82], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Hand, tier: ToolTier::Iron } },
        ItemDef { id: "bone_meal", name: "Bone Meal", category: ItemCategory::Materials, texture_key: "item/bone_meal", tint: [1.0; 3], hand_color: [0.95, 0.95, 0.92], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "arrow", name: "Arrow", category: ItemCategory::Tools, texture_key: "item/arrow", tint: [1.0; 3], hand_color: [0.82, 0.78, 0.68], is_tool_shape: true, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "ender_pearl", name: "Ender Pearl", category: ItemCategory::Tools, texture_key: "item/ender_pearl", tint: [1.0; 3], hand_color: [0.12, 0.56, 0.50], is_tool_shape: false, max_stack: 16, action: ItemAction::Material },
        ItemDef { id: "firework_rocket", name: "Firework Rocket", category: ItemCategory::Tools, texture_key: "item/firework_rocket", tint: [1.0; 3], hand_color: [0.96, 0.34, 0.28], is_tool_shape: true, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "totem_of_undying", name: "Totem of Undying", category: ItemCategory::Tools, texture_key: "item/totem_of_undying", tint: [1.0; 3], hand_color: [0.98, 0.84, 0.24], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "emerald", name: "Emerald", category: ItemCategory::Materials, texture_key: "item/emerald", tint: [1.0; 3], hand_color: [0.16, 0.86, 0.42], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "blaze_powder", name: "Blaze Powder", category: ItemCategory::Materials, texture_key: "item/blaze_powder", tint: [1.0; 3], hand_color: [0.98, 0.62, 0.14], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "nether_wart", name: "Nether Wart", category: ItemCategory::Materials, texture_key: "item/nether_wart", tint: [1.0; 3], hand_color: [0.68, 0.16, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "magma_cream", name: "Magma Cream", category: ItemCategory::Materials, texture_key: "item/magma_cream", tint: [1.0; 3], hand_color: [0.96, 0.46, 0.14], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "sugar", name: "Sugar", category: ItemCategory::Materials, texture_key: "item/sugar", tint: [1.0; 3], hand_color: [0.96, 0.96, 0.98], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "golden_carrot", name: "Golden Carrot", category: ItemCategory::FoodAndPotions, texture_key: "item/golden_carrot", tint: [1.0; 3], hand_color: [0.98, 0.80, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::Food { hunger: 6, heal: 2 } },
        ItemDef { id: "potion_fire_res", name: "Fire Resistance", category: ItemCategory::FoodAndPotions, texture_key: "item/potion", tint: [0.96, 0.56, 0.20], hand_color: [0.96, 0.56, 0.20], is_tool_shape: false, max_stack: 16, action: ItemAction::Potion(StatusEffectKind::FireResistance, 180) },
        // --- 1.21 -> 26.4.1 Modern Drops Items & Ingredients ---
        ItemDef { id: "heavy_core", name: "Heavy Core", category: ItemCategory::Materials, texture_key: "block/heavy_core", tint: [1.0; 3], hand_color: [0.34, 0.36, 0.40], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "breeze_rod", name: "Breeze Rod", category: ItemCategory::Materials, texture_key: "item/breeze_rod", tint: [1.0; 3], hand_color: [0.70, 0.78, 0.96], is_tool_shape: true, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "mace", name: "Mace", category: ItemCategory::Tools, texture_key: "item/mace", tint: [1.0; 3], hand_color: [0.56, 0.58, 0.66], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Sword, tier: ToolTier::Diamond } },
        ItemDef { id: "crafter", name: "Crafter", category: ItemCategory::Materials, texture_key: "block/crafter_top", tint: [1.0; 3], hand_color: [0.62, 0.54, 0.44], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "copper_block", name: "Block of Copper", category: ItemCategory::Materials, texture_key: "block/copper_block", tint: [1.0; 3], hand_color: [0.76, 0.42, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "copper_ingot", name: "Copper Ingot", category: ItemCategory::Materials, texture_key: "item/copper_ingot", tint: [1.0; 3], hand_color: [0.80, 0.46, 0.30], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "copper_nugget", name: "Copper Nugget", category: ItemCategory::Materials, texture_key: "item/copper_nugget", tint: [1.0; 3], hand_color: [0.78, 0.44, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "copper_bulb", name: "Copper Bulb", category: ItemCategory::Materials, texture_key: "block/copper_bulb", tint: [1.0; 3], hand_color: [0.78, 0.44, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "copper_chest", name: "Copper Chest", category: ItemCategory::Materials, texture_key: "block/copper_block", tint: [1.0; 3], hand_color: [0.78, 0.44, 0.28], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "copper_lantern", name: "Copper Lantern", category: ItemCategory::Materials, texture_key: "item/copper_lantern", tint: [1.0; 3], hand_color: [0.34, 0.84, 0.68], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "blaze_rod", name: "Blaze Rod", category: ItemCategory::Materials, texture_key: "item/blaze_rod", tint: [1.0; 3], hand_color: [0.98, 0.74, 0.16], is_tool_shape: true, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "leather", name: "Leather", category: ItemCategory::Materials, texture_key: "item/leather", tint: [1.0; 3], hand_color: [0.64, 0.38, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "string", name: "String", category: ItemCategory::Materials, texture_key: "item/string", tint: [1.0; 3], hand_color: [0.92, 0.92, 0.92], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "bundle", name: "Bundle", category: ItemCategory::Tools, texture_key: "item/bundle", tint: [1.0; 3], hand_color: [0.68, 0.44, 0.24], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "paper", name: "Paper", category: ItemCategory::Materials, texture_key: "item/paper", tint: [1.0; 3], hand_color: [0.94, 0.94, 0.92], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "name_tag", name: "Name Tag", category: ItemCategory::Tools, texture_key: "item/name_tag", tint: [1.0; 3], hand_color: [0.84, 0.78, 0.64], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "dandelion", name: "Dandelion", category: ItemCategory::Materials, texture_key: "block/dandelion", tint: [1.0; 3], hand_color: [0.98, 0.88, 0.18], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "gold_nugget", name: "Gold Nugget", category: ItemCategory::Materials, texture_key: "item/gold_nugget", tint: [1.0; 3], hand_color: [0.98, 0.84, 0.24], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "golden_dandelion", name: "Golden Dandelion", category: ItemCategory::Materials, texture_key: "block/dandelion", tint: [1.0, 0.86, 0.22], hand_color: [0.98, 0.84, 0.22], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "saddle", name: "Saddle", category: ItemCategory::Tools, texture_key: "item/saddle", tint: [1.0; 3], hand_color: [0.62, 0.34, 0.18], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "ghast_tear", name: "Ghast Tear", category: ItemCategory::Materials, texture_key: "item/ghast_tear", tint: [1.0; 3], hand_color: [0.88, 0.94, 0.96], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "dried_ghast", name: "Dried Ghast", category: ItemCategory::Materials, texture_key: "block/dried_ghast_hydration_0_north", tint: [1.0; 3], hand_color: [0.80, 0.76, 0.72], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "wool", name: "White Wool", category: ItemCategory::Materials, texture_key: "block/white_wool", tint: [1.0; 3], hand_color: [0.94, 0.94, 0.94], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "harness", name: "Harness", category: ItemCategory::Tools, texture_key: "item/white_harness", tint: [1.0; 3], hand_color: [0.76, 0.56, 0.36], is_tool_shape: false, max_stack: 1, action: ItemAction::Material },
        ItemDef { id: "resin_brick", name: "Resin Brick", category: ItemCategory::Materials, texture_key: "item/resin_brick", tint: [1.0; 3], hand_color: [0.86, 0.40, 0.16], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "resin_bricks", name: "Resin Bricks", category: ItemCategory::Materials, texture_key: "block/resin_bricks", tint: [1.0; 3], hand_color: [0.84, 0.38, 0.14], is_tool_shape: false, max_stack: 64, action: ItemAction::Material },
        ItemDef { id: "spear", name: "Spear", category: ItemCategory::Tools, texture_key: "item/iron_spear", tint: [1.0; 3], hand_color: [0.82, 0.84, 0.88], is_tool_shape: true, max_stack: 1, action: ItemAction::Tool { kind: ToolKind::Sword, tier: ToolTier::Iron } },
    ]
}
