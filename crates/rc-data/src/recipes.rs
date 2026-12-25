//! 1:1 Vanilla Crafting Table (2x2 & 3x3) and Furnace Smelting recipe tables.

#[derive(Clone, Debug)]
pub struct CraftRecipe {
    pub name: &'static str,
    pub requires_table: bool,
    /// Required ingredients as `(item_id, count)`.
    pub ingredients: &'static [(&'static str, u8)],
    pub output_id: &'static str,
    pub output_count: u8,
}

#[derive(Clone, Debug)]
pub struct SmeltRecipe {
    pub input_id: &'static str,
    pub output_id: &'static str,
    pub smelt_secs: f32,
    pub xp_reward: f32,
}

/// Core 1:1 vanilla crafting recipes (both 2x2 inventory and 3x3 crafting table).
pub const CRAFT_RECIPES: &[CraftRecipe] = &[
    // 2x2 hand-craftable
    CraftRecipe {
        name: "Oak Planks x4",
        requires_table: false,
        ingredients: &[("oak_log", 1)],
        output_id: "oak_planks",
        output_count: 4,
    },
    CraftRecipe {
        name: "Sticks x4",
        requires_table: false,
        ingredients: &[("oak_planks", 2)],
        output_id: "stick",
        output_count: 4,
    },
    CraftRecipe {
        name: "Crafting Table",
        requires_table: false,
        ingredients: &[("oak_planks", 4)],
        output_id: "crafting_table",
        output_count: 1,
    },
    CraftRecipe {
        name: "Torches x4",
        requires_table: false,
        ingredients: &[("coal", 1), ("stick", 1)],
        output_id: "torch",
        output_count: 4,
    },
    // 3x3 Crafting Table recipes
    CraftRecipe {
        name: "Furnace",
        requires_table: true,
        ingredients: &[("cobblestone", 8)],
        output_id: "furnace",
        output_count: 1,
    },
    CraftRecipe {
        name: "Chest",
        requires_table: true,
        ingredients: &[("oak_planks", 8)],
        output_id: "chest",
        output_count: 1,
    },
    CraftRecipe {
        name: "Oak Slab x6",
        requires_table: true,
        ingredients: &[("oak_planks", 3)],
        output_id: "oak_slab",
        output_count: 6,
    },
    CraftRecipe {
        name: "Bread",
        requires_table: true,
        ingredients: &[("wheat", 3)],
        output_id: "bread",
        output_count: 1,
    },
    CraftRecipe {
        name: "Wooden Pickaxe",
        requires_table: true,
        ingredients: &[("oak_planks", 3), ("stick", 2)],
        output_id: "wooden_pickaxe",
        output_count: 1,
    },
    CraftRecipe {
        name: "Stone Pickaxe",
        requires_table: true,
        ingredients: &[("cobblestone", 3), ("stick", 2)],
        output_id: "stone_pickaxe",
        output_count: 1,
    },
    CraftRecipe {
        name: "Iron Pickaxe",
        requires_table: true,
        ingredients: &[("iron_ingot", 3), ("stick", 2)],
        output_id: "iron_pickaxe",
        output_count: 1,
    },
    CraftRecipe {
        name: "Diamond Pickaxe",
        requires_table: true,
        ingredients: &[("diamond", 3), ("stick", 2)],
        output_id: "diamond_pickaxe",
        output_count: 1,
    },
    CraftRecipe {
        name: "Iron Axe",
        requires_table: true,
        ingredients: &[("iron_ingot", 3), ("stick", 2)],
        output_id: "iron_axe",
        output_count: 1,
    },
    CraftRecipe {
        name: "Diamond Axe",
        requires_table: true,
        ingredients: &[("diamond", 3), ("stick", 2)],
        output_id: "diamond_axe",
        output_count: 1,
    },
    CraftRecipe {
        name: "Iron Shovel",
        requires_table: true,
        ingredients: &[("iron_ingot", 1), ("stick", 2)],
        output_id: "iron_shovel",
        output_count: 1,
    },
    CraftRecipe {
        name: "Iron Sword",
        requires_table: true,
        ingredients: &[("iron_ingot", 2), ("stick", 1)],
        output_id: "iron_sword",
        output_count: 1,
    },
    CraftRecipe {
        name: "Diamond Sword",
        requires_table: true,
        ingredients: &[("diamond", 2), ("stick", 1)],
        output_id: "diamond_sword",
        output_count: 1,
    },
    CraftRecipe {
        name: "Golden Apple",
        requires_table: true,
        ingredients: &[("gold_ingot", 8), ("bread", 1)],
        output_id: "golden_apple",
        output_count: 1,
    },
    CraftRecipe {
        name: "Diamond Helmet",
        requires_table: true,
        ingredients: &[("diamond", 5)],
        output_id: "diamond_helmet",
        output_count: 1,
    },
    CraftRecipe {
        name: "Diamond Chestplate",
        requires_table: true,
        ingredients: &[("diamond", 8)],
        output_id: "diamond_chestplate",
        output_count: 1,
    },
    CraftRecipe {
        name: "Diamond Leggings",
        requires_table: true,
        ingredients: &[("diamond", 7)],
        output_id: "diamond_leggings",
        output_count: 1,
    },
    CraftRecipe {
        name: "Diamond Boots",
        requires_table: true,
        ingredients: &[("diamond", 4)],
        output_id: "diamond_boots",
        output_count: 1,
    },
    // 1.21 Tricky Trials -> 26.1 Tiny Takeover Vanilla recipes
    CraftRecipe {
        name: "Mace",
        requires_table: true,
        ingredients: &[("heavy_core", 1), ("breeze_rod", 1)],
        output_id: "mace",
        output_count: 1,
    },
    CraftRecipe {
        name: "Crafter",
        requires_table: true,
        ingredients: &[("iron_ingot", 5), ("crafting_table", 1), ("redstone", 2)],
        output_id: "crafter",
        output_count: 1,
    },
    CraftRecipe {
        name: "Copper Bulb",
        requires_table: true,
        ingredients: &[("copper_block", 3), ("blaze_rod", 1), ("redstone", 1)],
        output_id: "copper_bulb",
        output_count: 4,
    },
    CraftRecipe {
        name: "Bundle",
        requires_table: false,
        ingredients: &[("leather", 1), ("string", 1)],
        output_id: "bundle",
        output_count: 1,
    },
    CraftRecipe {
        name: "Name Tag",
        requires_table: false,
        ingredients: &[("paper", 1), ("iron_ingot", 1)],
        output_id: "name_tag",
        output_count: 1,
    },
    CraftRecipe {
        name: "Golden Dandelion",
        requires_table: true,
        ingredients: &[("dandelion", 1), ("gold_nugget", 8)],
        output_id: "golden_dandelion",
        output_count: 1,
    },
    CraftRecipe {
        name: "Saddle",
        requires_table: true,
        ingredients: &[("leather", 3), ("iron_ingot", 1)],
        output_id: "saddle",
        output_count: 1,
    },
    CraftRecipe {
        name: "Dried Ghast",
        requires_table: true,
        ingredients: &[("ghast_tear", 8), ("soul_sand", 1)],
        output_id: "dried_ghast",
        output_count: 1,
    },
    CraftRecipe {
        name: "Harness",
        requires_table: true,
        ingredients: &[("leather", 3), ("glass", 2), ("wool", 1)],
        output_id: "harness",
        output_count: 1,
    },
    CraftRecipe {
        name: "Copper Chest",
        requires_table: true,
        ingredients: &[("copper_ingot", 8)],
        output_id: "copper_chest",
        output_count: 1,
    },
    CraftRecipe {
        name: "Copper Lantern",
        requires_table: true,
        ingredients: &[("copper_nugget", 8), ("torch", 1)],
        output_id: "copper_lantern",
        output_count: 1,
    },
    CraftRecipe {
        name: "Resin Bricks",
        requires_table: false,
        ingredients: &[("resin_brick", 4)],
        output_id: "resin_bricks",
        output_count: 1,
    },
    CraftRecipe {
        name: "Spear",
        requires_table: true,
        ingredients: &[("iron_ingot", 1), ("stick", 2)],
        output_id: "spear",
        output_count: 1,
    },
];

/// Core 1:1 vanilla furnace smelting recipes.
pub const SMELT_RECIPES: &[SmeltRecipe] = &[
    SmeltRecipe {
        input_id: "cobblestone",
        output_id: "stone",
        smelt_secs: 4.0,
        xp_reward: 0.15,
    },
    SmeltRecipe {
        input_id: "sand",
        output_id: "glass",
        smelt_secs: 4.0,
        xp_reward: 0.15,
    },
    SmeltRecipe {
        input_id: "raw_iron",
        output_id: "iron_ingot",
        smelt_secs: 5.0,
        xp_reward: 0.35,
    },
    SmeltRecipe {
        input_id: "iron_ore",
        output_id: "iron_ingot",
        smelt_secs: 5.0,
        xp_reward: 0.35,
    },
    SmeltRecipe {
        input_id: "raw_gold",
        output_id: "gold_ingot",
        smelt_secs: 5.0,
        xp_reward: 0.45,
    },
    SmeltRecipe {
        input_id: "gold_ore",
        output_id: "gold_ingot",
        smelt_secs: 5.0,
        xp_reward: 0.45,
    },
    SmeltRecipe {
        input_id: "oak_log",
        output_id: "coal",
        smelt_secs: 4.0,
        xp_reward: 0.20,
    },
    SmeltRecipe {
        input_id: "raw_beef",
        output_id: "cooked_beef",
        smelt_secs: 5.0,
        xp_reward: 0.35,
    },
];

pub fn find_smelt_recipe(input_id: &str) -> Option<&'static SmeltRecipe> {
    SMELT_RECIPES.iter().find(|r| r.input_id == input_id)
}

/// Returns true if `input_id` is an ore/raw metal/metal gear eligible for a Vanilla Blast Furnace.
pub fn is_blast_furnace_input(input_id: &str) -> bool {
    matches!(
        input_id,
        "raw_iron" | "raw_gold" | "raw_copper" | "ancient_debris"
    ) || input_id.ends_with("_ore")
        || input_id.starts_with("iron_")
        || input_id.starts_with("golden_")
        || input_id.starts_with("chainmail_")
}

/// Returns true if `input_id` is a cookable food item eligible for a Vanilla Smoker.
pub fn is_smoker_input(input_id: &str) -> bool {
    matches!(
        input_id,
        "raw_beef"
            | "beef"
            | "raw_porkchop"
            | "porkchop"
            | "raw_chicken"
            | "chicken"
            | "raw_mutton"
            | "mutton"
            | "raw_cod"
            | "cod"
            | "raw_salmon"
            | "salmon"
            | "raw_rabbit"
            | "rabbit"
            | "potato"
            | "kelp"
    )
}

/// Vanilla fuel burn duration in seconds (0.0 if not fuel).
pub fn fuel_burn_secs(item_id: &str) -> f32 {
    match item_id {
        "coal" => 40.0,
        "oak_log" | "oak_planks" | "crafting_table" | "chest" => 12.0,
        "oak_slab" => 6.0,
        "stick" => 4.0,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smelting_and_fuel_tables_match_vanilla() {
        assert_eq!(
            find_smelt_recipe("sand").map(|r| r.output_id),
            Some("glass")
        );
        assert_eq!(
            find_smelt_recipe("raw_iron").map(|r| r.output_id),
            Some("iron_ingot")
        );
        assert!(fuel_burn_secs("coal") > fuel_burn_secs("oak_planks"));
    }

    #[test]
    fn diamond_armor_recipes_cost_24_diamonds_total() {
        let armor_ids = [
            "diamond_helmet",
            "diamond_chestplate",
            "diamond_leggings",
            "diamond_boots",
        ];
        let total: u32 = armor_ids
            .iter()
            .map(|id| {
                let r = CRAFT_RECIPES
                    .iter()
                    .find(|r| r.output_id == *id)
                    .expect("missing diamond armor recipe");
                assert!(r.requires_table);
                assert_eq!(r.ingredients.len(), 1);
                assert_eq!(r.ingredients[0].0, "diamond");
                r.ingredients[0].1 as u32
            })
            .sum();
        assert_eq!(total, 24);
    }

    #[test]
    fn modern_1_21_to_26_1_recipes_match_vanilla() {
        let mace = CRAFT_RECIPES
            .iter()
            .find(|r| r.output_id == "mace")
            .expect("mace");
        assert_eq!(mace.ingredients, &[("heavy_core", 1), ("breeze_rod", 1)]);
        let bundle = CRAFT_RECIPES
            .iter()
            .find(|r| r.output_id == "bundle")
            .expect("bundle");
        assert!(!bundle.requires_table);
        let nametag = CRAFT_RECIPES
            .iter()
            .find(|r| r.output_id == "name_tag")
            .expect("name_tag");
        assert_eq!(nametag.ingredients, &[("paper", 1), ("iron_ingot", 1)]);
        for expected in [
            "saddle",
            "dried_ghast",
            "harness",
            "copper_chest",
            "copper_lantern",
            "resin_bricks",
            "spear",
        ] {
            assert!(
                CRAFT_RECIPES.iter().any(|r| r.output_id == expected),
                "missing modern recipe: {expected}"
            );
        }
        let resin = CRAFT_RECIPES
            .iter()
            .find(|r| r.output_id == "resin_bricks")
            .expect("resin_bricks");
        assert!(!resin.requires_table);
    }
}
