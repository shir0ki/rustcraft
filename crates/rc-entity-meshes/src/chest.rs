//! Per-coordinate 27-slot vanilla Chest storage container.

use std::collections::HashMap;

use rc_inventory::{ItemStack, PlayerInventory};

pub struct ChestStore {
    chests: HashMap<[i32; 3], [Option<ItemStack>; 27]>,
    pub active_pos: Option<[i32; 3]>,
}

impl ChestStore {
    pub fn new() -> Self {
        Self {
            chests: HashMap::new(),
            active_pos: None,
        }
    }

    /// Pre-populate the starter cottage chest with survival essentials.
    #[allow(dead_code)]
    pub fn seed_starter_chest(&mut self, pos: [i32; 3], inv: &PlayerInventory) {
        let mut slots: [Option<ItemStack>; 27] = std::array::from_fn(|_| None);
        let starter_loot = [
            ("iron_pickaxe", 1),
            ("diamond_sword", 1),
            ("torch", 32),
            ("cooked_beef", 16),
            ("apple", 8),
            ("coal", 24),
            ("raw_iron", 16),
            ("diamond", 4),
            ("glowstone", 8),
            ("potion_speed", 2),
            ("bow", 1),
            ("red_bed", 1),
            ("redstone_torch", 8),
            ("redstone", 32),
            ("redstone_lamp", 8),
            ("lever", 4),
            ("oak_door", 4),
            ("diamond_chestplate", 1),
            ("diamond_helmet", 1),
            ("diamond_leggings", 1),
            ("diamond_boots", 1),
            ("enchanting_table", 1),
            ("obsidian", 16),
        ];
        for (i, (id, count)) in starter_loot.iter().enumerate() {
            if let Some(cat_idx) = inv.find_catalog_idx(id) {
                slots[i] = Some(ItemStack {
                    catalog_idx: cat_idx,
                    count: *count,
                    components: None,
                });
            }
        }
        self.chests.insert(pos, slots);
    }

    pub fn open(&mut self, pos: [i32; 3]) {
        self.chests
            .entry(pos)
            .or_insert_with(|| std::array::from_fn(|_| None));
        self.active_pos = Some(pos);
    }

    /// Remove a chest at `pos` (when broken) and return all stored stacks to spill as drops.
    pub fn remove_at(&mut self, pos: [i32; 3]) -> Vec<ItemStack> {
        if self.active_pos == Some(pos) {
            self.active_pos = None;
        }
        let Some(slots) = self.chests.remove(&pos) else {
            return Vec::new();
        };
        slots.into_iter().flatten().collect()
    }

    pub fn active_slots(&self) -> Option<&[Option<ItemStack>; 27]> {
        let pos = self.active_pos?;
        self.chests.get(&pos)
    }

    /// Peek the first non-empty stack's `catalog_idx` in the chest at `pos` (for hopper transfer).
    pub fn peek_first_item(&self, pos: [i32; 3]) -> Option<usize> {
        let slots = self.chests.get(&pos)?;
        slots.iter().flatten().next().map(|s| s.catalog_idx)
    }

    /// Remove 1 item from the first non-empty slot in the chest at `pos`.
    pub fn take_one_from(&mut self, pos: [i32; 3]) -> Option<usize> {
        let slots = self.chests.get_mut(&pos)?;
        for slot in slots.iter_mut() {
            if let Some(st) = slot.as_mut() {
                let idx = st.catalog_idx;
                if st.count > 1 {
                    st.count -= 1;
                } else {
                    *slot = None;
                }
                return Some(idx);
            }
        }
        None
    }

    /// Check whether a chest at `pos` can accept 1 item of `catalog_idx`.
    pub fn can_insert_one_at(&self, pos: [i32; 3], catalog_idx: usize, max_stack: u8) -> bool {
        let Some(slots) = self.chests.get(&pos) else {
            return true;
        };
        let cap = max_stack.max(1);
        slots.iter().any(|s| match s {
            None => true,
            Some(st) => st.catalog_idx == catalog_idx && st.count < cap,
        })
    }

    /// Insert 1 item of `catalog_idx` into the chest at `pos` (stacking first, then empty slot).
    pub fn insert_one_at(&mut self, pos: [i32; 3], catalog_idx: usize, max_stack: u8) -> bool {
        let slots = self
            .chests
            .entry(pos)
            .or_insert_with(|| std::array::from_fn(|_| None));
        let cap = max_stack.max(1);
        for slot in slots.iter_mut() {
            if let Some(st) = slot.as_mut() {
                if st.catalog_idx == catalog_idx && st.count < cap {
                    st.count += 1;
                    return true;
                }
            }
        }
        for slot in slots.iter_mut() {
            if slot.is_none() {
                *slot = Some(ItemStack {
                    catalog_idx,
                    count: 1,
                    components: None,
                });
                return true;
            }
        }
        false
    }

    /// Move the currently selected hotbar stack into the open chest.
    pub fn store_selected(&mut self, inv: &mut PlayerInventory) -> Option<String> {
        let pos = self.active_pos?;
        let stack = inv.hotbar[inv.selected_slot].clone()?;
        let slots = self
            .chests
            .entry(pos)
            .or_insert_with(|| std::array::from_fn(|_| None));
        let empty_idx = slots.iter().position(|s| s.is_none())?;
        let name = inv.catalog[stack.catalog_idx].name;
        slots[empty_idx] = Some(stack);
        inv.hotbar[inv.selected_slot] = None;
        Some(format!("STORED {}", name.to_ascii_uppercase()))
    }

    /// Take an item stack from chest slot `slot_idx` into the player's inventory.
    pub fn take_slot(&mut self, slot_idx: usize, inv: &mut PlayerInventory) -> Option<String> {
        let pos = self.active_pos?;
        let slots = self.chests.get_mut(&pos)?;
        let stack = slots.get_mut(slot_idx)?.take()?;
        let def = &inv.catalog[stack.catalog_idx];
        let name = def.name;
        let id = def.id;
        inv.give_item(id, stack.count);
        Some(format!(
            "TOOK {}X {}",
            stack.count,
            name.to_ascii_uppercase()
        ))
    }
}

/// Compute the connected partner block coordinate for a Vanilla double chest half (`left` / `right`),
/// or `None` for single chests.
#[inline]
pub fn double_chest_partner(
    pos: [i32; 3],
    join: crate::block_entities::ChestJoin,
    facing: rc_mesh::BlockFacing,
) -> Option<[i32; 3]> {
    let kind = join.to_mesh_kind(crate::block_entities::ChestVariant::Normal);
    let off = kind.connected_partner_offset(facing)?;
    Some([pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]])
}

impl Default for ChestStore {
    fn default() -> Self {
        Self::new()
    }
}
