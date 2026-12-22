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

#[derive(Clone, Debug)]
pub struct ItemStack {
    pub catalog_idx: usize,
    pub count: u8,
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
    VillagerTradeOffer { label: "15X WHEAT -> 1X EMERALD", cost_id: "wheat", cost_qty: 15, reward_id: "emerald", reward_qty: 1 },
    VillagerTradeOffer { label: "15X COAL -> 1X EMERALD", cost_id: "coal", cost_qty: 15, reward_id: "emerald", reward_qty: 1 },
    VillagerTradeOffer { label: "1X EMERALD -> 4X BREAD", cost_id: "emerald", cost_qty: 1, reward_id: "bread", reward_qty: 4 },
    VillagerTradeOffer { label: "3X EMERALD -> IRON PICKAXE", cost_id: "emerald", cost_qty: 3, reward_id: "iron_pickaxe", reward_qty: 1 },
    VillagerTradeOffer { label: "5X EMERALD -> ENDER PEARL", cost_id: "emerald", cost_qty: 5, reward_id: "ender_pearl", reward_qty: 1 },
    VillagerTradeOffer { label: "8X EMERALD -> TOTEM", cost_id: "emerald", cost_qty: 8, reward_id: "totem_of_undying", reward_qty: 1 },
];

#[derive(Copy, Clone, Debug)]
pub struct BrewingRecipe {
    pub label: &'static str,
    pub reagent_id: &'static str,
    pub output_id: &'static str,
}

pub const BREW_RECIPES: &[BrewingRecipe] = &[
    BrewingRecipe { label: "BLAZE + NETHER WART -> FIRE RES", reagent_id: "nether_wart", output_id: "potion_fire_res" },
    BrewingRecipe { label: "BLAZE + WHEAT -> SWIFTNESS", reagent_id: "wheat", output_id: "potion_speed" },
    BrewingRecipe { label: "BLAZE + GOLD INGOT -> NIGHT VISION", reagent_id: "gold_ingot", output_id: "potion_night_vision" },
    BrewingRecipe { label: "BLAZE + EMERALD -> REGENERATION", reagent_id: "emerald", output_id: "potion_regen" },
];

#[derive(Clone, Debug, Default)]
pub struct FurnaceState {
    pub input: Option<ItemStack>,
    pub fuel: Option<ItemStack>,
    pub output: Option<ItemStack>,
    pub burn_remaining: f32,
    pub burn_max: f32,
    pub smelt_progress: f32,
    pub smelt_duration: f32,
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
    pub armor: u8,
    pub armor_loadout: crate::armor::ArmorLoadout,
    pub air: f32,
    pub xp_level: u32,
    pub xp_progress: f32,
    pub effects: Vec<ActiveEffect>,
    pub active_tab: usize, // 0=All, 1=Blocks, 2=Tools, 3=Materials, 4=Food/Potions
    pub furnace: FurnaceState,
    regen_accum: f32,
}

impl PlayerInventory {
    pub fn new() -> Self {
        let catalog = build_vanilla_item_catalog();
        let resolved_tiles = catalog.iter().map(|d| d.fallback_tile).collect();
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
            armor: crate::armor::ArmorLoadout::new().total_defense(),
            armor_loadout: crate::armor::ArmorLoadout::new(),
            air: 20.0,
            xp_level: 7,
            xp_progress: 0.45,
            effects: Vec::new(),
            active_tab: 0,
            furnace: FurnaceState::default(),
            regen_accum: 0.0,
        }
    }

    /// Genuine from-0 Vanilla Survival inventory: empty hotbar, empty storage, 0 armor, 0 XP.
    pub fn new_empty_survival() -> Self {
        let catalog = build_vanilla_item_catalog();
        let resolved_tiles = catalog.iter().map(|d| d.fallback_tile).collect();
        Self {
            catalog,
            resolved_tiles,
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
            armor: 0,
            armor_loadout: crate::armor::ArmorLoadout::empty(),
            air: 20.0,
            xp_level: 0,
            xp_progress: 0.0,
            effects: Vec::new(),
            active_tab: 0,
            furnace: FurnaceState::default(),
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

    pub fn bind_atlas(&mut self, atlas: &VanillaAtlas) {
        self.resolved_tiles = self
            .catalog
            .iter()
            .map(|item| {
                atlas
                    .tile_index
                    .get(item.texture_key)
                    .copied()
                    .unwrap_or(item.fallback_tile.min(atlas.total_tiles.saturating_sub(1) as u32))
            })
            .collect();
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

    pub fn selected_item(&self) -> Option<&ItemDef> {
        let stack = self.hotbar[self.selected_slot].as_ref()?;
        self.catalog.get(stack.catalog_idx)
    }

    pub fn selected_item_name(&self) -> &'static str {
        self.selected_item().map(|d| d.name).unwrap_or("Empty Hand")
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
            self.hotbar[self.selected_slot] = Some(ItemStack { catalog_idx, count });
            self.pickup_pop_timer[self.selected_slot] = 0.25;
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
        self.add_xp(0.12);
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
        self.pickup_pop_timer[slot] = 0.25;
        true
    }

    /// Execute a Vanilla Villager trade offer.
    pub fn execute_villager_trade(&mut self, offer_idx: usize) -> Option<String> {
        let offer = VILLAGER_TRADES.get(offer_idx)?;
        if self.mode != GameMode::Creative && self.count_item(offer.cost_id) < offer.cost_qty as u32 {
            return None;
        }
        let out_idx = self.find_catalog_idx(offer.reward_id)?;
        if !self.can_fit_item(out_idx, offer.reward_qty) {
            return None;
        }
        if self.mode != GameMode::Creative {
            self.consume_item(offer.cost_id, offer.cost_qty);
        }
        self.give_item(offer.reward_id, offer.reward_qty);
        self.add_xp(0.25);
        Some(format!("TRADED: {}", offer.label))
    }

    /// Brew a Vanilla potion at a Brewing Stand (consumes 1 blaze_powder + 1 reagent).
    pub fn brew_potion(&mut self, recipe_idx: usize) -> Option<String> {
        let rec = BREW_RECIPES.get(recipe_idx)?;
        let out_idx = self.find_catalog_idx(rec.output_id)?;
        if !self.can_fit_item(out_idx, 1) {
            return None;
        }
        if self.mode != GameMode::Creative {
            if self.count_item("blaze_powder") < 1 || self.count_item(rec.reagent_id) < 1 {
                return None;
            }
            self.consume_item("blaze_powder", 1);
            self.consume_item(rec.reagent_id, 1);
        }
        self.give_item(rec.output_id, 1);
        self.add_xp(0.20);
        Some(format!("BREWED {}", rec.output_id.to_ascii_uppercase()))
    }

    /// Vanilla Anvil repair: spends 1 XP level to restore selected tool durability to 100%.
    pub fn anvil_repair_selected(&mut self) -> Option<String> {
        let slot = self.selected_slot;
        let is_tool = self.selected_item().map(|d| d.is_tool_shape).unwrap_or(false);
        if !is_tool {
            return None;
        }
        if self.mode != GameMode::Creative && self.xp_level < 1 {
            return None;
        }
        if self.mode != GameMode::Creative {
            self.xp_level -= 1;
        }
        self.hotbar_durability[slot] = Some(1.0);
        Some(format!("ANVIL REPAIRED {} (100%)", self.selected_item_name().to_ascii_uppercase()))
    }

    /// Vanilla Grindstone disenchant: strips active enchantments and refunds XP levels.
    pub fn grindstone_disenchant(&mut self) -> Option<String> {
        let total_lvls = self.armor_loadout.sharpness as u32
            + self.armor_loadout.power as u32
            + self.armor_loadout.efficiency as u32
            + self.armor_loadout.protection as u32
            + self.armor_loadout.feather_falling as u32
            + self.armor_loadout.unbreaking as u32;
        if total_lvls == 0 {
            return None;
        }
        self.armor_loadout.sharpness = 0;
        self.armor_loadout.power = 0;
        self.armor_loadout.efficiency = 0;
        self.armor_loadout.protection = 0;
        self.armor_loadout.feather_falling = 0;
        self.armor_loadout.unbreaking = 0;
        self.xp_level = self.xp_level.saturating_add(total_lvls);
        Some(format!("GRINDSTONE DISENCHANTED (+{total_lvls} XP LVLS)"))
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
        let prev_offhand = offhand.take();
        let prev_off_dur = self.offhand_durability.take();
        if let Some((cnt, cat_id)) = prev_offhand {
            let idx = (cat_id as usize).min(self.catalog.len().saturating_sub(1));
            self.hotbar[slot] = Some(ItemStack { catalog_idx: idx, count: cnt.clamp(1, 64) as u8 });
            self.hotbar_durability[slot] = prev_off_dur;
        }
        if let Some(st) = main_item {
            *offhand = Some((st.count as i32, st.catalog_idx as i32));
            self.offhand_durability = main_dur;
        }
    }

    /// Vanilla Java Middle-Click Pick Block: selects matching hotbar slot, swaps from storage,
    /// or equips directly in Creative mode.
    pub fn pick_block(&mut self, block: rc_world::BlockStateId) -> Option<&'static str> {
        let cat_idx = self.catalog.iter().position(|d| matches!(d.action, ItemAction::PlaceBlock(b) if b == block))?;
        if let Some(hb_slot) = self.hotbar.iter().position(|s| s.as_ref().map(|x| x.catalog_idx == cat_idx).unwrap_or(false)) {
            self.selected_slot = hb_slot;
            return Some(self.catalog[cat_idx].name);
        }
        if let Some(st_slot) = self.storage.iter().position(|s| s.as_ref().map(|x| x.catalog_idx == cat_idx).unwrap_or(false)) {
            let cur = self.hotbar[self.selected_slot].take();
            self.hotbar[self.selected_slot] = self.storage[st_slot].take();
            self.storage[st_slot] = cur;
            self.pickup_pop_timer[self.selected_slot] = 0.25;
            return Some(self.catalog[cat_idx].name);
        }
        if self.mode == GameMode::Creative {
            self.hotbar[self.selected_slot] = Some(ItemStack { catalog_idx: cat_idx, count: 64.min(self.catalog[cat_idx].max_stack) });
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
            self.add_xp(0.12);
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

    /// Load the currently selected hotbar item into the Furnace input slot if smeltable.
    pub fn furnace_load_input_from_selected(&mut self) -> Option<String> {
        let st = self.hotbar[self.selected_slot].clone()?;
        let item_id = self.catalog[st.catalog_idx].id;
        let item_name = self.catalog[st.catalog_idx].name;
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
        self.add_xp(0.30);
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

    pub fn add_xp(&mut self, amount: f32) {
        self.xp_progress += amount;
        while self.xp_progress >= 1.0 {
            self.xp_progress -= 1.0;
            self.xp_level += 1;
        }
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

        if self.mode == GameMode::Creative {
            self.air = 20.0;
            self.health = self.max_health;
            self.hunger = 20.0;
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
            self.hunger = (self.hunger - dt * 0.06).max(0.0);
        }

        self.regen_accum += dt;
        if self.regen_accum >= 1.0 {
            self.regen_accum -= 1.0;
            if self.has_effect(StatusEffectKind::Poison) && self.health > 1.0 {
                self.health = (self.health - 1.0).max(1.0);
            }
            if self.has_effect(StatusEffectKind::Regeneration) {
                self.health = (self.health + 1.5).min(self.max_health);
            } else if self.hunger >= 18.0 && self.health < self.max_health {
                self.health = (self.health + 0.5).min(self.max_health);
                self.hunger = (self.hunger - 0.15).max(0.0);
            } else if self.hunger <= 0.0 && self.health > 1.0 {
                self.health = (self.health - 0.5).max(1.0);
            }
        }
    }

    pub fn tick_furnace(&mut self, dt: f32) {
        if self.furnace.burn_remaining > 0.0 {
            self.furnace.burn_remaining = (self.furnace.burn_remaining - dt).max(0.0);
        }

        let recipe = self
            .furnace
            .input
            .as_ref()
            .and_then(|st| find_smelt_recipe(self.catalog[st.catalog_idx].id));
        let Some(recipe) = recipe else {
            self.furnace.smelt_progress = 0.0;
            self.furnace.smelt_duration = 0.0;
            return;
        };
        let Some(out_idx) = self.find_catalog_idx(recipe.output_id) else {
            return;
        };
        // Check if output slot can accept out_idx
        let can_output = match &self.furnace.output {
            None => true,
            Some(o) => o.catalog_idx == out_idx && o.count < 64,
        };
        if !can_output {
            return;
        }

        // Ignite next fuel item if burn ran out
        if self.furnace.burn_remaining <= 0.0 {
            if let Some(fuel_st) = self.furnace.fuel.as_mut() {
                let burn = fuel_burn_secs(self.catalog[fuel_st.catalog_idx].id);
                if burn > 0.0 {
                    self.furnace.burn_remaining = burn;
                    self.furnace.burn_max = burn;
                    if fuel_st.count > 1 {
                        fuel_st.count -= 1;
                    } else {
                        self.furnace.fuel = None;
                    }
                }
            }
        }

        if self.furnace.burn_remaining > 0.0 {
            self.furnace.smelt_duration = recipe.smelt_secs;
            self.furnace.smelt_progress += dt;
            if self.furnace.smelt_progress >= recipe.smelt_secs {
                self.furnace.smelt_progress = 0.0;
                if let Some(inp) = self.furnace.input.as_mut() {
                    if inp.count > 1 {
                        inp.count -= 1;
                    } else {
                        self.furnace.input = None;
                    }
                }
                if let Some(out) = self.furnace.output.as_mut() {
                    out.count = (out.count + 1).min(64);
                } else {
                    self.furnace.output = Some(ItemStack { catalog_idx: out_idx, count: 1 });
                }
            }
        } else {
            self.furnace.smelt_progress = (self.furnace.smelt_progress - dt * 0.5).max(0.0);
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
        assert!(inv.pick_block(rc_data::blocks::COBBLESTONE).is_some());
        assert_eq!(inv.selected_slot, 3);
    }
}
