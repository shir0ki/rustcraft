//! Workstation container models (Furnace, Brewing Stand, Villager Trading, Anvil, Enchanting, Stonecutter) & protocol slot mapping.

use rc_data::items::ItemDef;
use rc_data::recipes::{CRAFT_RECIPES, CraftRecipe, find_smelt_recipe, fuel_burn_secs};

use super::state::{GameMode, ItemStack, PlayerInventory};

#[derive(Copy, Clone, Debug)]
pub struct VillagerTradeOffer {
    pub label: &'static str,
    pub cost_id: &'static str,
    pub cost_qty: u8,
    pub reward_id: &'static str,
    pub reward_qty: u8,
}

pub const VILLAGER_TRADES: &[VillagerTradeOffer] = &[
    VillagerTradeOffer {
        label: "15x 小麦 -> 1x 绿宝石",
        cost_id: "wheat",
        cost_qty: 15,
        reward_id: "emerald",
        reward_qty: 1,
    },
    VillagerTradeOffer {
        label: "15x 煤炭 -> 1x 绿宝石",
        cost_id: "coal",
        cost_qty: 15,
        reward_id: "emerald",
        reward_qty: 1,
    },
    VillagerTradeOffer {
        label: "1x 绿宝石 -> 4x 面包",
        cost_id: "emerald",
        cost_qty: 1,
        reward_id: "bread",
        reward_qty: 4,
    },
    VillagerTradeOffer {
        label: "3x 绿宝石 -> 铁镐",
        cost_id: "emerald",
        cost_qty: 3,
        reward_id: "iron_pickaxe",
        reward_qty: 1,
    },
    VillagerTradeOffer {
        label: "5x 绿宝石 -> 末影珍珠",
        cost_id: "emerald",
        cost_qty: 5,
        reward_id: "ender_pearl",
        reward_qty: 1,
    },
    VillagerTradeOffer {
        label: "8x 绿宝石 -> 不死图腾",
        cost_id: "emerald",
        cost_qty: 8,
        reward_id: "totem_of_undying",
        reward_qty: 1,
    },
];

#[derive(Copy, Clone, Debug)]
pub struct BrewingRecipe {
    pub label: &'static str,
    pub reagent_id: &'static str,
    pub output_id: &'static str,
}

pub const BREW_RECIPES: &[BrewingRecipe] = &[
    BrewingRecipe {
        label: "岩浆膏 -> 抗火药水 (20s)",
        reagent_id: "magma_cream",
        output_id: "potion_fire_res",
    },
    BrewingRecipe {
        label: "糖 -> 迅捷药水 (20s)",
        reagent_id: "sugar",
        output_id: "potion_speed",
    },
    BrewingRecipe {
        label: "金胡萝卜 -> 夜视药水 (20s)",
        reagent_id: "golden_carrot",
        output_id: "potion_night_vision",
    },
    BrewingRecipe {
        label: "恶魂之泪 -> 再生药水 (20s)",
        reagent_id: "ghast_tear",
        output_id: "potion_regen",
    },
];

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
        let Some(ing) = self.ingredient.take() else {
            self.brew_secs = 0.0;
            return false;
        };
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
    pub variant: crate::containers::FurnaceVariant,
}

impl FurnaceState {
    pub fn burn_ratio(&self) -> f32 {
        if self.burn_max <= 0.01 {
            0.0
        } else {
            (self.burn_remaining / self.burn_max).clamp(0.0, 1.0)
        }
    }

    pub fn smelt_ratio(&self) -> f32 {
        if self.smelt_duration <= 0.01 {
            0.0
        } else {
            (self.smelt_progress / self.smelt_duration).clamp(0.0, 1.0)
        }
    }
}

/// Canonical `minecraft:menu` container type parsed strictly from registry resource names
/// (zero hardcoded protocol numeric IDs).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum MenuKind {
    Generic9x1,
    Generic9x2,
    Generic9x3,
    Generic9x4,
    Generic9x5,
    Generic9x6,
    Generic3x3,
    Crafter3x3,
    Anvil,
    Beacon,
    BlastFurnace,
    BrewingStand,
    Crafting,
    Enchantment,
    Furnace,
    Grindstone,
    Hopper,
    Lectern,
    Loom,
    Merchant,
    ShulkerBox,
    Smithing,
    Smoker,
    CartographyTable,
    Stonecutter,
}

impl MenuKind {
    /// Parse a canonical `minecraft:menu` resource name (with or without `minecraft:` prefix).
    pub fn from_name(menu_name: &str) -> Self {
        let short = menu_name.strip_prefix("minecraft:").unwrap_or(menu_name);
        match short {
            "generic_9x1" => Self::Generic9x1,
            "generic_9x2" => Self::Generic9x2,
            "generic_9x3" => Self::Generic9x3,
            "generic_9x4" => Self::Generic9x4,
            "generic_9x5" => Self::Generic9x5,
            "generic_9x6" => Self::Generic9x6,
            "generic_3x3" => Self::Generic3x3,
            "crafter_3x3" => Self::Crafter3x3,
            "anvil" => Self::Anvil,
            "beacon" => Self::Beacon,
            "blast_furnace" => Self::BlastFurnace,
            "brewing_stand" => Self::BrewingStand,
            "crafting" => Self::Crafting,
            "enchantment" => Self::Enchantment,
            "furnace" => Self::Furnace,
            "grindstone" => Self::Grindstone,
            "hopper" => Self::Hopper,
            "lectern" => Self::Lectern,
            "loom" => Self::Loom,
            "merchant" => Self::Merchant,
            "shulker_box" => Self::ShulkerBox,
            "smithing" => Self::Smithing,
            "smoker" => Self::Smoker,
            "cartography_table" => Self::CartographyTable,
            "stonecutter" => Self::Stonecutter,
            _ => Self::Generic9x3,
        }
    }

    /// Container slot count for this menu type.
    #[inline]
    pub fn slot_count(self) -> usize {
        match self {
            Self::Generic9x1 | Self::Generic3x3 => 9,
            Self::Generic9x2 => 18,
            Self::Generic9x3 | Self::ShulkerBox => 27,
            Self::Generic9x4 => 36,
            Self::Generic9x5 => 45,
            Self::Generic9x6 => 54,
            Self::Crafter3x3 | Self::Crafting => 10,
            Self::Anvil
            | Self::BlastFurnace
            | Self::Furnace
            | Self::Grindstone
            | Self::Merchant
            | Self::Smoker
            | Self::CartographyTable => 3,
            Self::Beacon | Self::Lectern => 1,
            Self::BrewingStand | Self::Hopper => 5,
            Self::Enchantment | Self::Stonecutter => 2,
            Self::Loom | Self::Smithing => 4,
        }
    }
}

/// N23 (v192): Active server-synchronized container window state.
#[derive(Clone, Debug)]
pub struct ActiveContainer {
    pub window_id: i32,
    pub menu_kind: MenuKind,
    pub state_id: i32,
    pub title: String,
    pub slots: Vec<Option<ItemStack>>,
}

impl ActiveContainer {
    pub fn new(window_id: i32, menu_kind: MenuKind, title: String) -> Self {
        let count = menu_kind.slot_count();
        Self {
            window_id,
            menu_kind,
            state_id: 0,
            title,
            slots: vec![None; count],
        }
    }

    #[inline]
    pub fn container_slot_count(&self) -> usize {
        self.slots.len()
    }

    #[inline]
    pub fn is_furnace(&self) -> bool {
        matches!(
            self.menu_kind,
            MenuKind::BlastFurnace | MenuKind::Furnace | MenuKind::Smoker
        )
    }

    #[inline]
    pub fn is_crafter(&self) -> bool {
        self.menu_kind == MenuKind::Crafter3x3
    }

    /// Result/output slot index for double-click exclusion.
    #[inline]
    pub fn output_slot(&self) -> Option<i16> {
        match self.menu_kind {
            MenuKind::Crafter3x3 => Some(9),
            MenuKind::Anvil
            | MenuKind::Grindstone
            | MenuKind::CartographyTable
            | MenuKind::BlastFurnace
            | MenuKind::Furnace
            | MenuKind::Smoker
            | MenuKind::Merchant => Some(2),
            MenuKind::Crafting => Some(0),
            MenuKind::Loom | MenuKind::Smithing => Some(3),
            MenuKind::Stonecutter => Some(1),
            _ => None,
        }
    }
}

/// F26 (v106): Prepared `ContainerSlotStateChanged` C2S payload for Crafter 3x3 slot locking.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct CrafterSlotStateTx {
    pub slot_id: i32,
    pub window_id: i32,
    /// Vanilla wire semantics: `true` = enabled/unlocked, `false` = disabled/locked.
    pub enabled: bool,
}

/// F26 (v106): Java-native Recipe Book UI state (open/filter/search query) for Crafting & Furnace screens.
#[derive(Clone, Debug, Default)]
pub struct RecipeBookPanelState {
    pub open: bool,
    pub craftable_only: bool,
    pub search_query: String,
    pub search_focused: bool,
}

impl RecipeBookPanelState {
    /// Filter `CRAFT_RECIPES` by case-insensitive substring (`id` or `name`) and optional `craftable_only`.
    pub fn filtered_recipe_indices(&self, inv: &PlayerInventory) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        CRAFT_RECIPES
            .iter()
            .enumerate()
            .filter(|(idx, r)| {
                if self.craftable_only && !inv.can_craft_idx(*idx) {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                r.output_id.to_ascii_lowercase().contains(&q)
                    || r.name.to_ascii_lowercase().contains(&q)
            })
            .map(|(idx, _)| idx)
            .collect()
    }
}

/// F26 (v106): Prepared `RecipeBookChangeSettings` C2S payload.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RecipeBookSettingsTx {
    pub book_id: i32,
    pub open: bool,
    pub filtered: bool,
}

/// F26 (v106): Prepared `PlaceRecipe` C2S payload for Recipe Book quick-fill.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PlaceRecipeTx {
    pub window_id: i32,
    pub recipe_id: i32,
    pub make_all: bool,
}

impl PlayerInventory {
    pub fn can_craft_idx(&self, recipe_idx: usize) -> bool {
        CRAFT_RECIPES
            .get(recipe_idx)
            .map(|r| self.can_craft(r))
            .unwrap_or(false)
    }

    pub fn recipe_output_catalog_idx(&self, recipe_idx: usize) -> Option<usize> {
        let recipe = CRAFT_RECIPES.get(recipe_idx)?;
        self.catalog.iter().position(|d| d.id == recipe.output_id)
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

    /// Shift+Click Craft All: crafts up to 16 batches while ingredients remain.
    pub fn craft_recipe_all(&mut self, recipe_idx: usize) -> Option<String> {
        let recipe = CRAFT_RECIPES.get(recipe_idx)?;
        let out_idx = self.find_catalog_idx(recipe.output_id)?;
        let max_batches = if self.mode == GameMode::Creative {
            1
        } else {
            16
        };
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
            Some(format!(
                "CRAFTED {}X {}",
                crafted,
                recipe.name.to_ascii_uppercase()
            ))
        }
    }

    /// Execute a Vanilla Villager trade offer backed by `self.villager_trader` (demand, max_uses, XP & leveling).
    pub fn execute_villager_trade(&mut self, offer_idx: usize) -> Option<String> {
        let cost_qty = self.villager_trader.effective_cost(offer_idx, 0)?;
        let (cost_id, reward_id, reward_qty, xp_reward, locked) = {
            let o = self.villager_trader.offers.get(offer_idx)?;
            (
                o.cost_item,
                o.result_item,
                o.result_count,
                o.xp_reward,
                o.uses >= o.max_uses,
            )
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
            let rem =
                (BrewingStandState::BREW_DURATION_SECS - self.brewing_stand.brew_secs).max(0.0);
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
        let is_tool = self
            .selected_item()
            .map(|d| d.is_tool_shape)
            .unwrap_or(false);
        if !is_tool {
            return None;
        }
        let creative = self.mode == GameMode::Creative;
        let (cost, next_work) = match rc_assets::armor::anvil_combine_cost(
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

    /// F26 (v106): Toggle a Crafter 3x3 slot (`0..9`) and return a `CrafterSlotStateTx` ready
    /// to transmit via `send_container_slot_state_changed`.
    pub fn toggle_crafter_slot_tx(&mut self, slot: usize) -> Option<CrafterSlotStateTx> {
        if slot >= 9 {
            return None;
        }
        let disabled = self.toggle_crafter_slot(slot);
        Some(CrafterSlotStateTx {
            slot_id: slot as i32,
            window_id: self.current_window_id(),
            enabled: !disabled,
        })
    }

    /// F26 (v106): Apply server-authoritative Crafter slot disabled state (`slot` in `0..9`).
    pub fn set_crafter_slot_disabled(&mut self, slot: usize, disabled: bool) {
        if slot < 9 {
            if disabled {
                self.crafter_disabled_mask |= 1u16 << slot;
            } else {
                self.crafter_disabled_mask &= !(1u16 << slot);
            }
        }
    }

    /// F26 (v106): Resolve Vanilla Recipe Book category ID (`0`=Crafting, `1`=Furnace, `2`=BlastFurnace, `3`=Smoker).
    pub fn active_recipe_book_id(&self) -> i32 {
        match self.active_container.as_ref().map(|c| c.menu_kind) {
            Some(MenuKind::Furnace) => 1,
            Some(MenuKind::BlastFurnace) => 2,
            Some(MenuKind::Smoker) => 3,
            _ => 0,
        }
    }

    /// F26 (v106): Build a `RecipeBookSettingsTx` targeting the active container's recipe book.
    pub fn prepare_recipe_book_settings_tx(
        &self,
        open: bool,
        filtered: bool,
    ) -> RecipeBookSettingsTx {
        RecipeBookSettingsTx {
            book_id: self.active_recipe_book_id(),
            open,
            filtered,
        }
    }

    /// F26 (v106): Build a `PlaceRecipeTx` for quick-filling a recipe into the active container.
    pub fn prepare_place_recipe_tx(&self, recipe_id: i32, make_all: bool) -> PlaceRecipeTx {
        PlaceRecipeTx {
            window_id: self.current_window_id(),
            recipe_id,
            make_all,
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
        let offered = rc_assets::armor::enchanting_slot_levels(self.enchanting_bookshelves, 4);
        let req_level = offered[tier_idx] as u32;
        let spend_lvls = rc_assets::armor::ENCHANTING_LAPIS_COSTS[tier_idx] as u32;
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
            self.furnace.input = Some(ItemStack {
                catalog_idx: st.catalog_idx,
                count: take,
                components: None,
            });
            take
        };
        if self.mode != GameMode::Creative {
            self.consume_item(item_id, added);
        }
        Some(format!(
            "LOADED {added}X {} INTO FURNACE",
            item_name.to_ascii_uppercase()
        ))
    }

    /// Load fuel (coal/planks/logs/sticks) from selected slot or inventory into the Furnace fuel slot.
    pub fn furnace_load_fuel(&mut self) -> Option<String> {
        let fuel_idx = self.hotbar[self.selected_slot]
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
            self.furnace.fuel = Some(ItemStack {
                catalog_idx: fuel_idx,
                count: take,
                components: None,
            });
            take
        };
        if self.mode != GameMode::Creative {
            self.consume_item(def_id, added);
        }
        Some(format!(
            "ADDED FUEL: {added}X {}",
            def_name.to_ascii_uppercase()
        ))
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
        Some(format!(
            "COLLECTED {}X {}",
            out.count,
            name.to_ascii_uppercase()
        ))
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
                    furnace.output = Some(ItemStack {
                        catalog_idx: out_idx,
                        count: 1,
                        components: None,
                    });
                }
            }
        } else {
            furnace.smelt_progress = (furnace.smelt_progress - dt * 0.5).max(0.0);
        }
    }

    pub fn tick_furnace(&mut self, dt: f32) {
        Self::step_furnace_state(&mut self.furnace, &self.catalog, dt);
    }

    /// Current active protocol `window_id` (`0` for player inventory, `> 0` for open server container).
    #[inline]
    pub fn current_window_id(&self) -> i32 {
        self.active_container.as_ref().map_or(0, |c| c.window_id)
    }

    /// Current authoritative `state_id` for the active window.
    #[inline]
    pub fn current_state_id(&self) -> i32 {
        self.active_container
            .as_ref()
            .map_or(self.player_state_id, |c| c.state_id)
    }

    /// Update authoritative `state_id` from server `ContainerSetSlot` / `ContainerSetContent`.
    pub fn update_state_id(&mut self, window_id: i32, state_id: i32) {
        if window_id == 0 {
            self.player_state_id = state_id;
        }
        if let Some(c) = self.active_container.as_mut() {
            if c.window_id == window_id {
                c.state_id = state_id;
            }
        }
    }

    /// Open a server container window by canonical `minecraft:menu` resource name and cancel any unfinished drag state.
    pub fn open_remote_container(&mut self, window_id: i32, menu_name: &str, title: String) {
        self.quick_craft.reset();
        self.last_left_click = None;
        let menu_kind = MenuKind::from_name(menu_name);
        self.active_container = Some(ActiveContainer::new(window_id, menu_kind, title));
    }

    /// Close matching server container window and cancel any unfinished drag state.
    pub fn close_remote_container(&mut self, window_id: i32) {
        self.quick_craft.reset();
        self.last_left_click = None;
        if self
            .active_container
            .as_ref()
            .is_some_and(|c| c.window_id == window_id)
        {
            self.active_container = None;
        }
    }

    /// N23: Unconditionally cancel any unfinished `mode=5` Quick Craft drag.
    #[inline]
    pub fn cancel_quick_craft(&mut self) {
        self.quick_craft.reset();
    }

    /// Convert a local `ItemStack` to protocol `HashedStack` for `ContainerClick` anti-desync sync.
    pub fn stack_to_hashed(stack: Option<&ItemStack>) -> Option<rc_proto::play_send::HashedStack> {
        let st = stack?;
        if st.count == 0 {
            return None;
        }
        let item_id = st
            .components
            .as_ref()
            .and_then(|c| c.server_item_id)
            .unwrap_or(st.catalog_idx as i32);
        let (added_hashes, removed_ids) = match st.components.as_ref() {
            Some(c) => (
                c.added_component_hashes.clone(),
                c.removed_component_ids.clone(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        Some(rc_proto::play_send::HashedStack {
            item_id,
            count: st.count as i32,
            added_hashes,
            removed_ids,
        })
    }

    /// Resolve a protocol `minecraft:item` network ID using the dynamically synced
    /// `protocol_to_catalog` / `item_registry_names` tables in O(1) time.
    pub fn resolve_protocol_item_id(&self, id: i32) -> (usize, Option<String>) {
        if id >= 0 {
            let uid = id as usize;
            if let Some(Some(cat_idx)) = self.protocol_to_catalog.get(uid) {
                let name = self.catalog.get(*cat_idx).map(|d| d.id.to_owned());
                return (*cat_idx, name);
            }
            if let Some(reg_name) = self.item_registry_names.get(uid) {
                if !reg_name.is_empty() {
                    let short = reg_name
                        .strip_prefix("minecraft:")
                        .unwrap_or(reg_name.as_str());
                    if let Some(pos) = self.find_catalog_idx(short) {
                        return (pos, Some(short.to_owned()));
                    }
                    return (0, Some(short.to_owned()));
                }
            }
        }
        if !self.protocol_to_catalog.is_empty() || !self.item_registry_names.is_empty() {
            return (0, None);
        }
        let max_cat = self.catalog.len().saturating_sub(1);
        let fallback_idx = (id.max(0) as usize).min(max_cat);
        let fallback_name = self.catalog.get(fallback_idx).map(|d| d.id.to_owned());
        (fallback_idx, fallback_name)
    }

    pub(super) fn resolve_server_stack(
        &self,
        cnt: i32,
        id: i32,
        comps: Option<rc_proto::item_components::ItemDisplayComponents>,
    ) -> Option<ItemStack> {
        if cnt <= 0 || self.catalog.is_empty() {
            return None;
        }
        let (cat_idx, resolved_name) = self.resolve_protocol_item_id(id);
        let mut comps = comps;
        let c = comps.get_or_insert_with(Default::default);
        c.server_item_id = Some(id);
        if c.item_id.is_empty() {
            if let Some(name) = resolved_name {
                c.item_id = name;
            } else {
                c.item_id = self.catalog[cat_idx].id.to_owned();
            }
        }
        for (sub_id, _) in &mut c.container {
            if let Some(raw_num) = sub_id.strip_prefix("#id:") {
                if let Ok(nid) = raw_num.parse::<i32>() {
                    let (_, sub_name) = self.resolve_protocol_item_id(nid);
                    if let Some(name) = sub_name {
                        *sub_id = name;
                    }
                }
            }
        }
        Some(ItemStack {
            catalog_idx: cat_idx,
            count: cnt.clamp(1, 99) as u8,
            components: comps,
        })
    }

    pub(super) fn sync_armor_slot_meta(&mut self, armor_idx: usize) {
        if armor_idx >= 4 {
            return;
        }
        let tier = self.armor_stacks[armor_idx]
            .as_ref()
            .and_then(|s| self.catalog.get(s.catalog_idx))
            .and_then(|d| Self::armor_item_spec(d.id))
            .map(|(_, t)| t);
        self.armor_loadout.slots[armor_idx] = tier;
        self.armor = self.armor_loadout.total_defense();
    }

    /// Total number of interactive slots in the currently active window.
    pub fn active_total_slots(&self) -> usize {
        if let Some(c) = &self.active_container {
            c.slots.len() + 36
        } else {
            46
        }
    }

    /// Read a slot by its exact Java protocol index for the currently active window.
    pub fn protocol_slot_get(&self, slot: i16) -> Option<&ItemStack> {
        if slot < 0 {
            return None;
        }
        let idx = slot as usize;
        if let Some(c) = &self.active_container {
            let n = c.slots.len();
            if idx < n {
                c.slots[idx].as_ref()
            } else if idx < n + 27 {
                self.storage[idx - n].as_ref()
            } else if idx < n + 36 {
                self.hotbar[idx - (n + 27)].as_ref()
            } else {
                None
            }
        } else {
            match idx {
                0 => self.craft_output.as_ref(),
                1..=4 => self.craft_grid[idx - 1].as_ref(),
                5..=8 => self.armor_stacks[idx - 5].as_ref(),
                9..=35 => self.storage[idx - 9].as_ref(),
                36..=44 => self.hotbar[idx - 36].as_ref(),
                45 => self.offhand_stack.as_ref(),
                _ => None,
            }
        }
    }

    /// Write a slot by its exact Java protocol index and keep durability/armor/offhand mirrors in sync.
    pub fn protocol_slot_set(
        &mut self,
        slot: i16,
        stack: Option<ItemStack>,
        offhand_out: &mut Option<(i32, i32)>,
    ) -> bool {
        if slot < 0 {
            return false;
        }
        let idx = slot as usize;
        if let Some(c) = self.active_container.as_mut() {
            let n = c.slots.len();
            if idx < n {
                c.slots[idx] = stack;
                return true;
            } else if idx < n + 27 {
                self.storage[idx - n] = stack;
                return true;
            } else if idx < n + 36 {
                let hb = idx - (n + 27);
                self.hotbar_durability[hb] = stack
                    .as_ref()
                    .and_then(|s| s.durability_bar().map(|(f, _)| f));
                self.hotbar[hb] = stack;
                return true;
            }
            return false;
        }
        match idx {
            0 => {
                self.craft_output = stack;
                true
            }
            1..=4 => {
                self.craft_grid[idx - 1] = stack;
                true
            }
            5..=8 => {
                let a = idx - 5;
                self.armor_stacks[a] = stack;
                self.sync_armor_slot_meta(a);
                true
            }
            9..=35 => {
                self.storage[idx - 9] = stack;
                true
            }
            36..=44 => {
                let hb = idx - 36;
                self.hotbar_durability[hb] = stack
                    .as_ref()
                    .and_then(|s| s.durability_bar().map(|(f, _)| f));
                self.hotbar[hb] = stack;
                true
            }
            45 => {
                self.offhand_durability = stack
                    .as_ref()
                    .and_then(|s| s.durability_bar().map(|(f, _)| f));
                *offhand_out = stack.as_ref().map(|s| {
                    let wire_id = s
                        .components
                        .as_ref()
                        .and_then(|c| c.server_item_id)
                        .unwrap_or(s.catalog_idx as i32);
                    (s.count as i32, wire_id)
                });
                self.offhand_stack = stack;
                true
            }
            _ => false,
        }
    }

    /// N23: Apply authoritative `ContainerSetSlot` from server.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_server_container_slot(
        &mut self,
        window_id: i32,
        state_id: i32,
        slot: i16,
        item_count: i32,
        item_id: i32,
        components: Option<rc_proto::item_components::ItemDisplayComponents>,
        offhand_out: &mut Option<(i32, i32)>,
    ) {
        self.update_state_id(window_id, state_id);
        let st = self.resolve_server_stack(item_count, item_id, components);
        if window_id == -1 && slot == -1 {
            self.cursor_item = st;
            return;
        }
        if window_id == -2 {
            // Direct player Inventory update (`SetPlayerInventory` 0x6F/0x66 or legacy window_id == -2):
            // 0..=8 = hotbar, 9..=35 = main storage, 36..=39 = armor (feet..head), 40 = offhand.
            match slot {
                0..=8 => {
                    let hb = slot as usize;
                    self.hotbar_durability[hb] =
                        st.as_ref().and_then(|s| s.durability_bar().map(|(f, _)| f));
                    self.hotbar[hb] = st;
                }
                9..=35 => {
                    self.storage[(slot - 9) as usize] = st;
                }
                36..=39 => {
                    let a = (39 - slot) as usize;
                    self.armor_stacks[a] = st;
                    self.sync_armor_slot_meta(a);
                }
                40 => {
                    self.offhand_durability =
                        st.as_ref().and_then(|s| s.durability_bar().map(|(f, _)| f));
                    *offhand_out = if item_count > 0 {
                        Some((item_count, item_id))
                    } else {
                        None
                    };
                    self.offhand_stack = st;
                }
                _ => {}
            }
            return;
        }
        if window_id == 0 {
            let idx = slot;
            match idx {
                0 => {
                    self.craft_output = st;
                }
                1..=4 => {
                    self.craft_grid[(idx - 1) as usize] = st;
                }
                5..=8 => {
                    let a = (idx - 5) as usize;
                    self.armor_stacks[a] = st;
                    self.sync_armor_slot_meta(a);
                }
                9..=35 => {
                    self.storage[(idx - 9) as usize] = st;
                }
                36..=44 => {
                    let hb = (idx - 36) as usize;
                    self.hotbar_durability[hb] =
                        st.as_ref().and_then(|s| s.durability_bar().map(|(f, _)| f));
                    self.hotbar[hb] = st;
                }
                45 => {
                    self.offhand_durability =
                        st.as_ref().and_then(|s| s.durability_bar().map(|(f, _)| f));
                    *offhand_out = if item_count > 0 {
                        Some((item_count, item_id))
                    } else {
                        None
                    };
                    self.offhand_stack = st;
                }
                _ => {}
            }
        } else if self
            .active_container
            .as_ref()
            .is_some_and(|c| c.window_id == window_id)
        {
            let _ = self.protocol_slot_set(slot, st, offhand_out);
        }
    }

    /// N23: Unconditionally overwrite local prediction and cancel unfinished drag state on `ContainerSetContent`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_server_container_content(
        &mut self,
        window_id: i32,
        state_id: i32,
        slots: &[(i32, i32)],
        slot_components: &[Option<rc_proto::item_components::ItemDisplayComponents>],
        carried: (i32, i32),
        carried_components: Option<rc_proto::item_components::ItemDisplayComponents>,
        offhand_out: &mut Option<(i32, i32)>,
    ) {
        self.update_state_id(window_id, state_id);
        self.cancel_quick_craft();
        self.last_left_click = None;
        self.cursor_item = self.resolve_server_stack(carried.0, carried.1, carried_components);

        if window_id == 0 {
            for (i, &(cnt, id)) in slots.iter().enumerate() {
                let comps = slot_components.get(i).cloned().flatten();
                let st = self.resolve_server_stack(cnt, id, comps);
                match i {
                    0 => {
                        self.craft_output = st;
                    }
                    1..=4 => {
                        self.craft_grid[i - 1] = st;
                    }
                    5..=8 => {
                        let a = i - 5;
                        self.armor_stacks[a] = st;
                        self.sync_armor_slot_meta(a);
                    }
                    9..=35 => {
                        self.storage[i - 9] = st;
                    }
                    36..=44 => {
                        let hb = i - 36;
                        self.hotbar_durability[hb] =
                            st.as_ref().and_then(|s| s.durability_bar().map(|(f, _)| f));
                        self.hotbar[hb] = st;
                    }
                    45 => {
                        self.offhand_durability =
                            st.as_ref().and_then(|s| s.durability_bar().map(|(f, _)| f));
                        *offhand_out = if cnt > 0 { Some((cnt, id)) } else { None };
                        self.offhand_stack = st;
                    }
                    _ => {}
                }
            }
        } else if self
            .active_container
            .as_ref()
            .is_some_and(|c| c.window_id == window_id)
        {
            // Resize container slot slice if server sent more slots than default estimate
            if let Some(c) = self.active_container.as_mut() {
                if slots.len() > 36 {
                    let expected_container = slots.len() - 36;
                    if c.slots.len() != expected_container {
                        c.slots.resize(expected_container, None);
                    }
                }
            }
            for (i, &(cnt, id)) in slots.iter().enumerate() {
                let comps = slot_components.get(i).cloned().flatten();
                let st = self.resolve_server_stack(cnt, id, comps);
                let _ = self.protocol_slot_set(i as i16, st, offhand_out);
            }
        }
    }
}

#[cfg(test)]
mod crafter_and_recipe_book_tests {
    use super::*;

    #[test]
    fn crafter_slot_toggle_tx_and_recipe_book_tx_helpers() {
        let mut inv = PlayerInventory::new();
        inv.open_remote_container(7, "minecraft:crafter_3x3", "Crafter".to_owned());
        assert!(inv.active_container.as_ref().unwrap().is_crafter());
        assert_eq!(
            inv.active_container
                .as_ref()
                .unwrap()
                .container_slot_count(),
            10
        );

        // Lock slot 3 -> enabled=false
        let tx_lock = inv.toggle_crafter_slot_tx(3).expect("lock slot 3");
        assert_eq!(
            tx_lock,
            CrafterSlotStateTx {
                slot_id: 3,
                window_id: 7,
                enabled: false
            }
        );
        assert_eq!(inv.crafter_disabled_mask, 1 << 3);

        // Unlock slot 3 -> enabled=true
        let tx_unlock = inv.toggle_crafter_slot_tx(3).expect("unlock slot 3");
        assert_eq!(
            tx_unlock,
            CrafterSlotStateTx {
                slot_id: 3,
                window_id: 7,
                enabled: true
            }
        );
        assert_eq!(inv.crafter_disabled_mask, 0);
        assert!(inv.toggle_crafter_slot_tx(9).is_none());

        // Recipe book ID maps BlastFurnace -> 2, Furnace -> 1, Smoker -> 3, Crafting -> 0
        inv.open_remote_container(9, "minecraft:furnace", "Furnace".to_owned());
        assert_eq!(
            inv.prepare_recipe_book_settings_tx(true, true),
            RecipeBookSettingsTx {
                book_id: 1,
                open: true,
                filtered: true
            }
        );
        assert_eq!(
            inv.prepare_place_recipe_tx(108, true),
            PlaceRecipeTx {
                window_id: 9,
                recipe_id: 108,
                make_all: true
            }
        );
        inv.open_remote_container(10, "minecraft:blast_furnace", "Blast Furnace".to_owned());
        assert_eq!(inv.active_recipe_book_id(), 2);
        inv.open_remote_container(11, "minecraft:smoker", "Smoker".to_owned());
        assert_eq!(inv.active_recipe_book_id(), 3);
    }

    #[test]
    fn p1_m5_container_output_slot_matches_26_4_1_menu_registry() {
        let mut inv = PlayerInventory::new();
        inv.open_remote_container(1, "minecraft:crafter_3x3", "Crafter".to_owned());
        assert_eq!(inv.active_container.as_ref().unwrap().output_slot(), Some(9));
        inv.open_remote_container(2, "minecraft:crafting", "Crafting".to_owned());
        assert_eq!(inv.active_container.as_ref().unwrap().output_slot(), Some(0));
        inv.open_remote_container(3, "minecraft:furnace", "Furnace".to_owned());
        assert_eq!(inv.active_container.as_ref().unwrap().output_slot(), Some(2));
        inv.open_remote_container(4, "minecraft:shulker_box", "Shulker Box".to_owned());
        assert_eq!(inv.active_container.as_ref().unwrap().output_slot(), None);
        inv.open_remote_container(5, "minecraft:smithing", "Smithing".to_owned());
        assert_eq!(inv.active_container.as_ref().unwrap().output_slot(), Some(3));
        inv.open_remote_container(6, "minecraft:stonecutter", "Stonecutter".to_owned());
        assert_eq!(inv.active_container.as_ref().unwrap().output_slot(), Some(1));
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum FurnaceVariant {
    #[default]
    Furnace,
    BlastFurnace,
    Smoker,
}

impl FurnaceVariant {
    pub fn smelt_duration_secs(self) -> f32 {
        match self {
            Self::Furnace => 10.0,
            Self::BlastFurnace | Self::Smoker => 5.0,
        }
    }

    /// Vanilla recipe filtering: Blast Furnace accepts only ores/metals; Smoker accepts only foods.
    pub fn accepts_input(self, input_id: &str) -> bool {
        match self {
            Self::Furnace => rc_data::recipes::find_smelt_recipe(input_id).is_some(),
            Self::BlastFurnace => rc_data::recipes::is_blast_furnace_input(input_id),
            Self::Smoker => rc_data::recipes::is_smoker_input(input_id),
        }
    }
}
