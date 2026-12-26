//! Inventory click, quick-craft drag, Shift-transfer, hotbar shortcuts, item drop & consumption actions.

use rc_data::items::{ItemAction, ItemDef};
use rc_data::recipes::{find_smelt_recipe, fuel_burn_secs};

use super::state::{ContainerClickTx, GameMode, ItemStack, PlayerInventory};
use super::tooltip::is_bundle_item_id;

/// F25 (v105): Prepared `SelectBundleItem` C2S payload produced when scrolling a hovered Bundle slot.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SelectBundleItemTx {
    pub slot_id: i32,
    pub selected_item_index: i32,
}

impl PlayerInventory {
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
            self.storage[empty_idx] = Some(ItemStack {
                catalog_idx: cat_idx,
                count: take,
                components: None,
            });
            return Some(format!("SPLIT {take}X {name} -> STORAGE"));
        }
        if let Some(empty_hb) = self.hotbar.iter().position(|s| s.is_none()) {
            self.hotbar[empty_hb] = Some(ItemStack {
                catalog_idx: cat_idx,
                count: take,
                components: None,
            });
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
                *dst = Some(ItemStack {
                    catalog_idx: stack.catalog_idx,
                    count: add,
                    components: None,
                });
                remaining -= add;
            }
        }
        if remaining > 0 {
            self.hotbar[slot] = Some(ItemStack {
                catalog_idx: stack.catalog_idx,
                count: remaining,
                components: None,
            });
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
                    let take = st.count.div_ceil(2);
                    st.count -= take;
                    self.cursor_item = Some(ItemStack {
                        catalog_idx: st.catalog_idx,
                        count: take,
                        components: None,
                    });
                    Some(format!(
                        "PICKED UP {take}X {}",
                        self.catalog[st.catalog_idx].name.to_ascii_uppercase()
                    ))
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
                    self.hotbar[slot] = Some(ItemStack {
                        catalog_idx: cur.catalog_idx,
                        count: 1,
                        components: None,
                    });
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
    pub fn cursor_click_storage(
        &mut self,
        slot: usize,
        right_click: bool,
        shift: bool,
    ) -> Option<String> {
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
                    let take = st.count.div_ceil(2);
                    st.count -= take;
                    self.cursor_item = Some(ItemStack {
                        catalog_idx: st.catalog_idx,
                        count: take,
                        components: None,
                    });
                    Some(format!(
                        "SPLIT {take}X {}",
                        self.catalog[st.catalog_idx].name.to_ascii_uppercase()
                    ))
                } else {
                    let taken = self.storage[slot].take()?;
                    self.cursor_item = Some(taken);
                    Some("PICKED UP STORAGE STACK".to_owned())
                }
            }
            (Some(cur), None) => {
                if right_click && cur.count > 1 {
                    cur.count -= 1;
                    self.storage[slot] = Some(ItemStack {
                        catalog_idx: cur.catalog_idx,
                        count: 1,
                        components: None,
                    });
                    Some("PLACED 1 ITEM".to_owned())
                } else {
                    self.storage[slot] = self.cursor_item.take();
                    Some("STORED STACK".to_owned())
                }
            }
            (Some(cur), Some(st)) => {
                if cur.catalog_idx == st.catalog_idx {
                    let cap = max_stack_of(&self.catalog, st.catalog_idx);
                    let add = if right_click {
                        1.min(cap.saturating_sub(st.count))
                    } else {
                        cap.saturating_sub(st.count).min(cur.count)
                    };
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
        self.hotbar[slot] = Some(ItemStack {
            catalog_idx: new_idx,
            count: 1,
            components: None,
        });
        self.hotbar_durability[slot] = None;
        self.anvil_prior_work[slot] = 0;
        self.pickup_pop_timer[slot] = 0.25;
        true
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
            self.hotbar[slot] = Some(ItemStack {
                catalog_idx: idx,
                count: cnt.clamp(1, 64) as u8,
                components: None,
            });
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
    pub fn pick_block(
        &mut self,
        block: rc_world::BlockStateId,
        registry: &rc_world::BlockRegistry,
    ) -> Option<&'static str> {
        let block_name = registry.get(block).name.as_ref();
        let short_name = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
        let canonical = registry.canonical_state(block);
        let cat_idx = self.find_catalog_idx(short_name).or_else(|| {
            self.catalog
                .iter()
                .position(|d| matches!(d.action, ItemAction::PlaceBlock(b) if b == canonical))
        })?;
        if let Some(hb_slot) = self.hotbar.iter().position(|s| {
            s.as_ref()
                .map(|x| x.catalog_idx == cat_idx)
                .unwrap_or(false)
        }) {
            self.selected_slot = hb_slot;
            return Some(self.catalog[cat_idx].name);
        }
        if let Some(st_slot) = self.storage.iter().position(|s| {
            s.as_ref()
                .map(|x| x.catalog_idx == cat_idx)
                .unwrap_or(false)
        }) {
            let cur = self.hotbar[self.selected_slot].take();
            self.hotbar[self.selected_slot] = self.storage[st_slot].take();
            self.storage[st_slot] = cur;
            self.hotbar_durability[self.selected_slot] = None;
            self.anvil_prior_work[self.selected_slot] = 0;
            self.pickup_pop_timer[self.selected_slot] = 0.25;
            return Some(self.catalog[cat_idx].name);
        }
        if self.mode == GameMode::Creative {
            self.hotbar[self.selected_slot] = Some(ItemStack {
                catalog_idx: cat_idx,
                count: 64.min(self.catalog[cat_idx].max_stack),
                components: None,
            });
            self.hotbar_durability[self.selected_slot] = None;
            self.anvil_prior_work[self.selected_slot] = 0;
            self.pickup_pop_timer[self.selected_slot] = 0.25;
            return Some(self.catalog[cat_idx].name);
        }
        None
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
                    Some(format!(
                        "EQUIPPED {} (ARMOR {}/20)",
                        def.name.to_ascii_uppercase(),
                        self.armor
                    ))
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

    fn snapshot_all_slots(&self) -> Vec<(i16, Option<rc_proto::play_send::HashedStack>)> {
        let total = self.active_total_slots();
        let mut snap = Vec::with_capacity(total);
        for s in 0..total {
            snap.push((
                s as i16,
                Self::stack_to_hashed(self.protocol_slot_get(s as i16)),
            ));
        }
        snap
    }

    fn diff_changed_slots(
        &self,
        before: &[(i16, Option<rc_proto::play_send::HashedStack>)],
    ) -> Vec<(i16, Option<rc_proto::play_send::HashedStack>)> {
        let mut changed = Vec::new();
        for (slot, prev) in before {
            let now = Self::stack_to_hashed(self.protocol_slot_get(*slot));
            if &now != prev {
                changed.push((*slot, now));
            }
        }
        changed
    }

    fn stack_max(&self, catalog_idx: usize) -> u8 {
        self.catalog
            .get(catalog_idx)
            .map_or(64, |d| d.max_stack)
            .max(1)
    }

    fn move_stack_into_range(
        &mut self,
        mut stack: ItemStack,
        range: std::ops::Range<i16>,
        reverse: bool,
        offhand_out: &mut Option<(i32, i32)>,
    ) -> Option<ItemStack> {
        let cap = self.stack_max(stack.catalog_idx);
        let indices: Vec<i16> = if reverse {
            range.clone().rev().collect()
        } else {
            range.collect()
        };
        // Pass 1: merge into existing matching non-full stacks
        for &s in &indices {
            if stack.count == 0 {
                return None;
            }
            if let Some(existing) = self.protocol_slot_get(s).cloned() {
                if existing.catalog_idx == stack.catalog_idx && existing.count < cap {
                    let add = (cap - existing.count).min(stack.count);
                    let mut updated = existing;
                    updated.count += add;
                    stack.count -= add;
                    let _ = self.protocol_slot_set(s, Some(updated), offhand_out);
                }
            }
        }
        // Pass 2: fill empty slots
        for &s in &indices {
            if stack.count == 0 {
                return None;
            }
            if self.protocol_slot_get(s).is_none() {
                let put = stack.count.min(cap);
                let mut placed = stack.clone();
                placed.count = put;
                stack.count -= put;
                let _ = self.protocol_slot_set(s, Some(placed), offhand_out);
            }
        }
        if stack.count > 0 { Some(stack) } else { None }
    }

    /// N22 + N23: Execute Java `ContainerClick` (`mode 0..=4, 6`) locally for instant prediction
    /// and return the exact `ContainerClickTx` (with `changed_slots` + `carried` `HashedStack`s).
    pub fn execute_container_click(
        &mut self,
        slot: i16,
        button: i8,
        mode: i32,
        offhand_out: &mut Option<(i32, i32)>,
    ) -> ContainerClickTx {
        let before = self.snapshot_all_slots();
        let window_id = self.current_window_id();
        let state_id = self.current_state_id();

        match mode {
            // Mode 0: Pickup (left=whole stack, right=half/place-1, slot=-999=drop outside)
            0 => {
                if slot == -999 {
                    if let Some(mut cur) = self.cursor_item.take() {
                        if button == 1 && cur.count > 1 {
                            cur.count -= 1;
                            self.cursor_item = Some(cur);
                        }
                    }
                } else if slot >= 0 {
                    let right = button == 1;
                    let target = self.protocol_slot_get(slot).cloned();
                    match (self.cursor_item.clone(), target) {
                        (None, None) => {}
                        (None, Some(mut st)) => {
                            if right && st.count > 1 {
                                let take = st.count.div_ceil(2);
                                st.count -= take;
                                let mut picked = st.clone();
                                picked.count = take;
                                self.cursor_item = Some(picked);
                                let _ = self.protocol_slot_set(slot, Some(st), offhand_out);
                            } else {
                                self.cursor_item = Some(st);
                                let _ = self.protocol_slot_set(slot, None, offhand_out);
                            }
                        }
                        (Some(mut cur), None) => {
                            if right && cur.count > 1 {
                                cur.count -= 1;
                                let mut one = cur.clone();
                                one.count = 1;
                                self.cursor_item = Some(cur);
                                let _ = self.protocol_slot_set(slot, Some(one), offhand_out);
                            } else {
                                self.cursor_item = None;
                                let _ = self.protocol_slot_set(slot, Some(cur), offhand_out);
                            }
                        }
                        (Some(mut cur), Some(mut st)) => {
                            if cur.can_stack_with(&st) {
                                let cap = self.stack_max(st.catalog_idx);
                                let space = cap.saturating_sub(st.count);
                                if space > 0 {
                                    let add = if right {
                                        1.min(space)
                                    } else {
                                        space.min(cur.count)
                                    };
                                    st.count += add;
                                    cur.count -= add;
                                    self.cursor_item = if cur.count > 0 { Some(cur) } else { None };
                                    let _ = self.protocol_slot_set(slot, Some(st), offhand_out);
                                }
                            } else {
                                self.cursor_item = Some(st);
                                let _ = self.protocol_slot_set(slot, Some(cur), offhand_out);
                            }
                        }
                    }
                }
            }
            // Mode 1: Quick Move (Shift+click smart transfer between chest/furnace/armor/storage/hotbar)
            1 => {
                if let Some(st) = self.protocol_slot_get(slot).cloned() {
                    let _ = self.protocol_slot_set(slot, None, offhand_out);
                    let remainder = if let Some(c) = self.active_container.as_ref() {
                        let n = c.slots.len() as i16;
                        let is_furnace = c.is_furnace();
                        if slot < n {
                            // Container -> player hotbar (reverse) then storage (reverse)
                            let r1 = self.move_stack_into_range(
                                st,
                                (n + 27)..(n + 36),
                                true,
                                offhand_out,
                            );
                            if let Some(rem) = r1 {
                                self.move_stack_into_range(rem, n..(n + 27), true, offhand_out)
                            } else {
                                None
                            }
                        } else if is_furnace && n >= 3 {
                            // Player -> Furnace: fuel goes to slot 1, smeltable goes to slot 0
                            let item_id = self.catalog.get(st.catalog_idx).map_or("", |d| d.id);
                            if fuel_burn_secs(item_id) > 0.0 {
                                self.move_stack_into_range(st, 1..2, false, offhand_out)
                            } else if find_smelt_recipe(item_id).is_some() {
                                self.move_stack_into_range(st, 0..1, false, offhand_out)
                            } else if slot < n + 27 {
                                self.move_stack_into_range(
                                    st,
                                    (n + 27)..(n + 36),
                                    false,
                                    offhand_out,
                                )
                            } else {
                                self.move_stack_into_range(st, n..(n + 27), false, offhand_out)
                            }
                        } else {
                            // Player -> Chest/container slots 0..n
                            self.move_stack_into_range(st, 0..n, false, offhand_out)
                        }
                    } else {
                        // Player inventory window_id == 0
                        let item_id = self.catalog.get(st.catalog_idx).map_or("", |d| d.id);
                        let armor_target =
                            Self::armor_item_spec(item_id).map(|(aslot, _)| match aslot {
                                rc_assets::armor::ArmorSlot::Helmet => 5i16,
                                rc_assets::armor::ArmorSlot::Chestplate => 6i16,
                                rc_assets::armor::ArmorSlot::Leggings => 7i16,
                                rc_assets::armor::ArmorSlot::Boots => 8i16,
                            });
                        if (5..=8).contains(&slot) || slot == 45 {
                            let r1 = self.move_stack_into_range(st, 9..36, false, offhand_out);
                            if let Some(rem) = r1 {
                                self.move_stack_into_range(rem, 36..45, false, offhand_out)
                            } else {
                                None
                            }
                        } else if let Some(at) =
                            armor_target.filter(|&a| self.protocol_slot_get(a).is_none())
                        {
                            let _ = self.protocol_slot_set(at, Some(st), offhand_out);
                            None
                        } else if (9..36).contains(&slot) {
                            self.move_stack_into_range(st, 36..45, false, offhand_out)
                        } else if (36..45).contains(&slot) {
                            self.move_stack_into_range(st, 9..36, false, offhand_out)
                        } else {
                            Some(st)
                        }
                    };
                    if let Some(rem) = remainder {
                        let _ = self.protocol_slot_set(slot, Some(rem), offhand_out);
                    }
                }
            }
            // Mode 2: Swap (button 0..=8 -> hotbar slot, button 40 -> offhand)
            2 => {
                if slot >= 0 {
                    if (0..=8).contains(&button) {
                        let hb_slot = if let Some(c) = &self.active_container {
                            (c.slots.len() + 27 + button as usize) as i16
                        } else {
                            36 + button as i16
                        };
                        let a = self.protocol_slot_get(slot).cloned();
                        let b = self.protocol_slot_get(hb_slot).cloned();
                        // P1-F8-01: Reject invalid armor swaps into player armor slots 5..=8.
                        let armor_ok = if self.active_container.is_none() && (5..=8).contains(&slot) {
                            match &b {
                                None => true,
                                Some(item) => {
                                    let id = self.catalog.get(item.catalog_idx).map_or("", |d| d.id);
                                    Self::armor_item_spec(id).is_some_and(|(aslot, _)| {
                                        matches!(
                                            (slot, aslot),
                                            (5, rc_assets::armor::ArmorSlot::Helmet)
                                                | (6, rc_assets::armor::ArmorSlot::Chestplate)
                                                | (7, rc_assets::armor::ArmorSlot::Leggings)
                                                | (8, rc_assets::armor::ArmorSlot::Boots)
                                        )
                                    })
                                }
                            }
                        } else {
                            true
                        };
                        if armor_ok {
                            let _ = self.protocol_slot_set(slot, b, offhand_out);
                            let _ = self.protocol_slot_set(hb_slot, a, offhand_out);
                        }
                    } else if button == 40 {
                        let a = self.protocol_slot_get(slot).cloned();
                        let b = self.offhand_stack.clone();
                        let _ = self.protocol_slot_set(slot, b, offhand_out);
                        self.offhand_durability =
                            a.as_ref().and_then(|s| s.durability_bar().map(|(f, _)| f));
                        *offhand_out = a.as_ref().map(|s| (s.count as i32, s.catalog_idx as i32));
                        self.offhand_stack = a;
                    }
                }
            }
            // Mode 3: Clone (Creative middle-click -> full max_stack onto cursor)
            3 => {
                if self.mode == GameMode::Creative && self.cursor_item.is_none() {
                    if let Some(mut st) = self.protocol_slot_get(slot).cloned() {
                        st.count = self.stack_max(st.catalog_idx);
                        self.cursor_item = Some(st);
                    }
                }
            }
            // Mode 4: Throw (button 0 = drop 1, button 1 = drop full stack)
            4 => {
                if let Some(mut st) = self.protocol_slot_get(slot).cloned() {
                    if button == 1 || st.count <= 1 {
                        let _ = self.protocol_slot_set(slot, None, offhand_out);
                    } else {
                        st.count -= 1;
                        let _ = self.protocol_slot_set(slot, Some(st), offhand_out);
                    }
                }
            }
            // Mode 6: Pickup All (double-click gathers matching stacks up to max_stack)
            6 => {
                if let Some(mut cur) = self.cursor_item.clone() {
                    let cap = self.stack_max(cur.catalog_idx);
                    let total = self.active_total_slots() as i16;
                    // Pass 1: partial stacks first, Pass 2: full stacks
                    let output_slot: Option<i16> = match &self.active_container {
                        None => Some(0), // 2x2 player crafting result
                        Some(c) => c.output_slot(),
                    };
                    for pass in 0..2 {
                        for s in 0..total {
                            if cur.count >= cap {
                                break;
                            }
                            if Some(s) == output_slot {
                                continue;
                            }
                            if let Some(mut st) = self.protocol_slot_get(s).cloned() {
                                if !st.can_stack_with(&cur) {
                                    continue;
                                }
                                let is_full = st.count >= cap;
                                if (pass == 0 && is_full) || (pass == 1 && !is_full) {
                                    continue;
                                }
                                let take = (cap - cur.count).min(st.count);
                                cur.count += take;
                                st.count -= take;
                                let next = if st.count > 0 { Some(st) } else { None };
                                let _ = self.protocol_slot_set(s, next, offhand_out);
                            }
                        }
                    }
                    self.cursor_item = Some(cur);
                }
            }
            _ => {}
        }

        ContainerClickTx {
            window_id,
            state_id,
            slot,
            button,
            mode,
            changed_slots: self.diff_changed_slots(&before),
            carried: Self::stack_to_hashed(self.cursor_item.as_ref()),
        }
    }

    /// N22 `mode = 5` Phase 1: Start Quick Craft drag (`button = 0` left / `4` right, `slot = -999`).
    pub fn begin_quick_craft(&mut self, drag_mode: u8) -> Option<ContainerClickTx> {
        let cur = self.cursor_item.as_ref()?;
        if cur.count == 0 {
            return None;
        }
        let effective_mode = if drag_mode == 2 && self.mode == GameMode::Creative {
            2
        } else {
            drag_mode.min(1)
        };
        self.quick_craft.active = true;
        self.quick_craft.drag_mode = effective_mode;
        self.quick_craft.slots.clear();
        Some(ContainerClickTx {
            window_id: self.current_window_id(),
            state_id: self.current_state_id(),
            slot: -999,
            button: match effective_mode {
                0 => 0,
                1 => 4,
                _ => 8,
            },
            mode: 5,
            changed_slots: Vec::new(),
            carried: Self::stack_to_hashed(self.cursor_item.as_ref()),
        })
    }

    /// N22 `mode = 5` Phase 2: Add a hovered slot during drag (`button = 1` left / `5` right).
    pub fn add_quick_craft_slot(&mut self, slot: i16) -> Option<ContainerClickTx> {
        if !self.quick_craft.active || slot < 0 || self.quick_craft.slots.contains(&slot) {
            return None;
        }
        let cur = self.cursor_item.as_ref()?;
        let cap = self.stack_max(cur.catalog_idx);
        // Must have enough items in cursor to distribute at least 1 to each slot (unless Creative clone mode 2)
        if self.quick_craft.drag_mode != 2 && (self.quick_craft.slots.len() + 1) > cur.count as usize {
            return None;
        }
        if let Some(existing) = self.protocol_slot_get(slot) {
            if !existing.can_stack_with(cur) || existing.count >= cap {
                return None;
            }
        }
        self.quick_craft.slots.push(slot);
        Some(ContainerClickTx {
            window_id: self.current_window_id(),
            state_id: self.current_state_id(),
            slot,
            button: match self.quick_craft.drag_mode {
                0 => 1,
                1 => 5,
                _ => 9,
            },
            mode: 5,
            changed_slots: Vec::new(),
            carried: Self::stack_to_hashed(self.cursor_item.as_ref()),
        })
    }

    /// N22 `mode = 5` Phase 3: End Quick Craft drag (`button = 2` left / `6` right, `slot = -999`),
    /// distributing items and returning `changed_slots` + updated `carried`.
    pub fn finish_quick_craft(
        &mut self,
        offhand_out: &mut Option<(i32, i32)>,
    ) -> Option<ContainerClickTx> {
        if !self.quick_craft.active {
            return None;
        }
        let drag_mode = self.quick_craft.drag_mode;
        let slots = std::mem::take(&mut self.quick_craft.slots);
        self.quick_craft.active = false;

        let before = self.snapshot_all_slots();
        let window_id = self.current_window_id();
        let state_id = self.current_state_id();

        if !slots.is_empty() {
            if let Some(mut cur) = self.cursor_item.clone() {
                let cap = self.stack_max(cur.catalog_idx);
                let per_slot = match drag_mode {
                    0 => (cur.count as usize / slots.len()).max(1) as u8,
                    2 => cap,
                    _ => 1,
                };
                for &s in &slots {
                    if drag_mode != 2 && cur.count == 0 {
                        break;
                    }
                    match self.protocol_slot_get(s).cloned() {
                        None => {
                            let put = if drag_mode == 2 {
                                cap
                            } else {
                                per_slot.min(cur.count).min(cap)
                            };
                            let mut placed = cur.clone();
                            placed.count = put;
                            if drag_mode != 2 {
                                cur.count -= put;
                            }
                            let _ = self.protocol_slot_set(s, Some(placed), offhand_out);
                        }
                        Some(mut existing)
                            if existing.can_stack_with(&cur) && existing.count < cap =>
                        {
                            let put = if drag_mode == 2 {
                                cap - existing.count
                            } else {
                                per_slot.min(cur.count).min(cap - existing.count)
                            };
                            existing.count += put;
                            if drag_mode != 2 {
                                cur.count -= put;
                            }
                            let _ = self.protocol_slot_set(s, Some(existing), offhand_out);
                        }
                        _ => {}
                    }
                }
                self.cursor_item = if cur.count > 0 { Some(cur) } else { None };
            }
        }

        Some(ContainerClickTx {
            window_id,
            state_id,
            slot: -999,
            button: match drag_mode {
                0 => 2,
                1 => 6,
                _ => 10,
            },
            mode: 5,
            changed_slots: self.diff_changed_slots(&before),
            carried: Self::stack_to_hashed(self.cursor_item.as_ref()),
        })
    }

    /// F25 (v105): Handle mouse-wheel cycling over a hovered protocol slot containing a Bundle.
    /// Updates local selection index (wrapping cleanly across `bundle_contents`) and returns
    /// a `SelectBundleItemTx` ready to transmit via `send_select_bundle_item`.
    pub fn scroll_bundle_slot(
        &mut self,
        protocol_slot: i16,
        wheel_delta: i32,
    ) -> Option<SelectBundleItemTx> {
        if protocol_slot < 0 || wheel_delta == 0 {
            return None;
        }
        let stack = self.protocol_slot_get(protocol_slot)?;
        let item_id = stack
            .components
            .as_ref()
            .map(|c| c.item_id.as_str())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.catalog.get(stack.catalog_idx).map(|d| d.id))
            .unwrap_or("");
        if !is_bundle_item_id(item_id) {
            return None;
        }
        let items: Vec<(String, u8)> = stack
            .components
            .as_ref()
            .filter(|c| !c.container.is_empty())
            .map(|c| c.container.clone())
            .unwrap_or_else(|| self.bundle_contents.items.clone());
        if items.is_empty() {
            self.bundle_contents.selected_idx = 0;
            return None;
        }
        if self.bundle_contents.items != items {
            self.bundle_contents.items = items;
            self.bundle_contents.selected_idx = self
                .bundle_contents
                .selected_idx
                .min(self.bundle_contents.items.len() - 1);
        }
        self.bundle_contents.cycle_selection(wheel_delta);
        Some(SelectBundleItemTx {
            slot_id: i32::from(protocol_slot),
            selected_item_index: self.bundle_contents.selected_idx as i32,
        })
    }

    /// F25 (v105): Clear bundle sub-item selection (`selected_item_index = -1`) for a hovered slot.
    pub fn clear_bundle_selection(&mut self, protocol_slot: i16) -> Option<SelectBundleItemTx> {
        if protocol_slot < 0 {
            return None;
        }
        self.bundle_contents.selected_idx = 0;
        Some(SelectBundleItemTx {
            slot_id: i32::from(protocol_slot),
            selected_item_index: -1,
        })
    }
}

#[cfg(test)]
mod bundle_tests {
    use super::*;

    #[test]
    fn bundle_scroll_cycles_selection_and_emits_select_bundle_item_tx() {
        let mut inv = PlayerInventory::new();
        let comps = rc_proto::item_components::ItemDisplayComponents {
            item_id: "minecraft:bundle".to_owned(),
            container: vec![
                ("minecraft:cobblestone".to_owned(), 16),
                ("minecraft:ender_pearl".to_owned(), 4),
                ("minecraft:oak_planks".to_owned(), 8),
            ],
            ..Default::default()
        };
        inv.hotbar[0] = Some(ItemStack {
            catalog_idx: 0,
            count: 1,
            components: Some(comps.clone()),
        });

        // Protocol slot 36 maps to hotbar[0] in player inventory window
        let tx1 = inv.scroll_bundle_slot(36, 1).expect("bundle scroll +1");
        assert_eq!(
            tx1,
            SelectBundleItemTx {
                slot_id: 36,
                selected_item_index: 1
            }
        );

        let tx2 = inv.scroll_bundle_slot(36, 1).expect("bundle scroll +1");
        assert_eq!(
            tx2,
            SelectBundleItemTx {
                slot_id: 36,
                selected_item_index: 2
            }
        );

        let tx3 = inv.scroll_bundle_slot(36, 1).expect("bundle scroll wrap");
        assert_eq!(
            tx3,
            SelectBundleItemTx {
                slot_id: 36,
                selected_item_index: 0
            }
        );

        let tx_back = inv
            .scroll_bundle_slot(36, -1)
            .expect("bundle scroll -1 wrap");
        assert_eq!(
            tx_back,
            SelectBundleItemTx {
                slot_id: 36,
                selected_item_index: 2
            }
        );

        // Tooltip preview reflects weighted capacity (16*1 + 4*4 + 8*1 = 40/64) and selected index 2
        let preview = inv
            .build_bundle_tooltip_preview(&comps)
            .expect("bundle tooltip preview");
        assert_eq!(preview.weight, 40);
        assert_eq!(preview.capacity_label(), "40/64");
        assert_eq!(preview.selected_idx, Some(2));
        assert!(preview.entries[2].selected);
        assert!(!preview.entries[0].selected);

        // Non-bundle slot returns None
        assert!(inv.scroll_bundle_slot(37, 1).is_none());
    }
}

#[cfg(test)]
mod p1_f8_inventory_tests {
    use super::*;

    #[test]
    fn stacks_with_different_components_do_not_merge() {
        let mut a = ItemStack::new(1, 1);
        a.components = Some(rc_proto::item_components::ItemDisplayComponents {
            enchantments: vec![("minecraft:sharpness".to_owned(), 5)],
            ..Default::default()
        });
        let mut b = ItemStack::new(1, 1);
        b.components = Some(rc_proto::item_components::ItemDisplayComponents {
            enchantments: vec![("minecraft:smite".to_owned(), 5)],
            ..Default::default()
        });
        assert!(!a.can_stack_with(&b));
        assert!(a.can_stack_with(&a.clone()));
    }
}
