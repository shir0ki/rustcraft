//! 3D Dropped Item Entities with Gravity, Spinning/Bobbing, and Magnetic Pickup.
//!
//! Whenever a block is mined or a mob is defeated, miniature 3D items pop out
//! with a slight upward velocity, settle on solid ground, spin and bob gently,
//! and magnetically accelerate toward the player within 1.8 blocks.

use glam::Vec3;
use rc_world::{BlockRegistry, World};

#[derive(Clone, Debug)]
pub struct DroppedItem {
    pub pos: Vec3,
    pub vel: Vec3,
    pub item_id: String,
    pub count: u8,
    pub color: [f32; 3],
    pub enchanted: bool,
    pub age: f32,
    pub pickup_delay: f32,
}

/// Vanilla dropped item stack render copy count (`ItemEntityRenderer.getRenderedAmount`):
/// `1 -> 1`, `2..=15 -> 2`, `16..=31 -> 3`, `32..=47 -> 4`, `48..=64 -> 5`.
#[inline]
pub fn vanilla_item_render_copies(count: u8) -> usize {
    match count {
        0 => 0,
        1 => 1,
        2..=15 => 2,
        16..=31 => 3,
        32..=47 => 4,
        _ => 5,
    }
}

#[derive(Copy, Clone, Debug)]
pub struct DroppedItemRender {
    pub pos: Vec3,
    pub yaw: f32,
    pub color: [f32; 3],
    pub count: u8,
    pub enchanted: bool,
    pub tile_idx: u32,
    pub is_extruded_item: bool,
    pub has_block_faces: bool,
    /// `[top, bottom, +X, -X, +Z, -Z]` atlas tiles for `0.25x` 3D block drops.
    pub block_tiles: [u32; 6],
    pub top_tint: [f32; 3],
    pub side_tint: [f32; 3],
    pub height_ratio: f32,
    pub stack_seed: u32,
}

pub struct DroppedItemStore {
    items: Vec<DroppedItem>,
    rng: u64,
}

impl DroppedItemStore {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            rng: 0xD109_5EED_CAFE_BABEu64,
        }
    }

    fn next_f32(&mut self) -> f32 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.rng >> 40) as f32) / ((1u32 << 24) as f32)
    }

    /// Spawn a 3D dropped item entity at `origin` with a subtle pop impulse.
    pub fn spawn(&mut self, origin: Vec3, item_id: &str, count: u8, color: [f32; 3]) {
        if count == 0 {
            return;
        }
        let vx = (self.next_f32() - 0.5) * 2.4;
        let vz = (self.next_f32() - 0.5) * 2.4;
        let vy = 3.2 + self.next_f32() * 1.1;
        self.items.push(DroppedItem {
            pos: origin,
            vel: Vec3::new(vx, vy, vz),
            item_id: item_id.to_string(),
            count,
            color,
            enchanted: false,
            age: 0.0,
            pickup_delay: 0.25,
        });
        if self.items.len() > 160 {
            self.items.remove(0);
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Pull 1 dropped item resting above a hopper block at `block_pos` (Vanilla 1-block intake box).
    pub fn take_one_above(&mut self, block_pos: [i32; 3]) -> Option<String> {
        let bx = block_pos[0] as f32;
        let by = block_pos[1] as f32;
        let bz = block_pos[2] as f32;
        for i in 0..self.items.len() {
            let p = self.items[i].pos;
            if p.x >= bx - 0.1
                && p.x <= bx + 1.1
                && p.z >= bz - 0.1
                && p.z <= bz + 1.1
                && p.y >= by + 0.5
                && p.y <= by + 2.1
            {
                let id = self.items[i].item_id.clone();
                if self.items[i].count > 1 {
                    self.items[i].count -= 1;
                } else {
                    self.items.swap_remove(i);
                }
                return Some(id);
            }
        }
        None
    }

    /// Step physics, magnetic player attraction, and pickup collection.
    /// Returns a list of `(item_id, count)` pairs picked up this tick.
    pub fn step(
        &mut self,
        dt: f32,
        player_pos: Vec3,
        world: &World,
        reg: &BlockRegistry,
    ) -> Vec<(String, u8)> {
        if !dt.is_finite() || dt <= 0.0 {
            return Vec::new();
        }
        let dt = dt.clamp(0.0, 0.25);
        let mut picked = Vec::new();
        let target = player_pos + Vec3::new(0.0, 0.75, 0.0);

        let mut i = 0;
        while i < self.items.len() {
            let item = &mut self.items[i];
            item.age += dt;
            item.pickup_delay = (item.pickup_delay - dt).max(0.0);

            // Despawn after 5 minutes (vanilla 6000 ticks)
            if item.age > 300.0 {
                self.items.swap_remove(i);
                continue;
            }

            // Gravity & drag
            item.vel.y = (item.vel.y - 18.0 * dt).max(-18.0);
            item.vel.x *= (1.0 - 4.5 * dt).max(0.0);
            item.vel.z *= (1.0 - 4.5 * dt).max(0.0);

            // Magnetic pull toward player within 1.85 blocks
            let to_player = target - item.pos;
            let dist = to_player.length();
            if item.pickup_delay <= 0.0 && dist < 1.85 {
                if dist < 0.65 {
                    let collected = self.items.swap_remove(i);
                    picked.push((collected.item_id, collected.count));
                    continue;
                }
                let pull = to_player / dist.max(0.01);
                item.vel += pull * (28.0 * dt);
            }

            let next = item.pos + item.vel * dt;
            let bx = next.x.floor() as i32;
            let by = (next.y - 0.14).floor() as i32;
            let bz = next.z.floor() as i32;
            let blk_props = reg.get(world.get_block(bx, by, bz));
            let top_y = match blk_props.shape {
                rc_world::BlockShape::SlabBottom => by as f32 + 0.5,
                rc_world::BlockShape::Bed => by as f32 + 0.5625,
                _ => (by + 1) as f32,
            };
            if blk_props.solid && next.y - 0.14 <= top_y {
                item.pos.x = next.x;
                item.pos.z = next.z;
                item.pos.y = top_y + 0.15;
                item.vel.y = 0.0;
                item.vel.x *= 0.6;
                item.vel.z *= 0.6;
            } else {
                item.pos = next;
            }

            i += 1;
        }

        picked
    }

    /// Build a deterministic hash seed from item id and count for stack copy offsets.
    pub fn seed_for_item(item_id: &str, count: u8) -> u32 {
        let mut h = 0x811C_9DC5u32 ^ (count as u32);
        for b in item_id.bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        h
    }

    /// Snapshot spinning & bobbing 3D render transforms with full block/extruded item resolution.
    pub fn render_snapshots_with_inventory(
        &self,
        inv: &crate::inventory::PlayerInventory,
    ) -> Vec<DroppedItemRender> {
        self.items
            .iter()
            .map(|it| {
                let bob = (it.age * 3.2).sin() * 0.08;
                let mut render = DroppedItemRender {
                    pos: it.pos + Vec3::new(0.0, bob + 0.08, 0.0),
                    yaw: it.age * 2.1,
                    color: it.color,
                    count: it.count,
                    enchanted: it.enchanted,
                    tile_idx: 0,
                    is_extruded_item: false,
                    has_block_faces: false,
                    block_tiles: [0; 6],
                    top_tint: [1.0; 3],
                    side_tint: [1.0; 3],
                    height_ratio: 1.0,
                    stack_seed: Self::seed_for_item(&it.item_id, it.count),
                };
                if let Some(cat_idx) = inv.find_catalog_idx(&it.item_id) {
                    let def = &inv.catalog[cat_idx];
                    let tile = inv.tile_for_catalog(cat_idx);
                    render.tile_idx = tile;
                    if let Some(faces) = inv.block_icon_faces(cat_idx) {
                        render.has_block_faces = true;
                        render.block_tiles = [
                            faces.top_tile,
                            faces.top_tile,
                            faces.right_tile,
                            faces.left_tile,
                            faces.left_tile,
                            faces.right_tile,
                        ];
                        render.top_tint = faces.top_tint;
                        render.side_tint = faces.side_tint;
                        render.height_ratio = faces.height_ratio.clamp(0.125, 1.0);
                    } else if def.is_tool_shape || tile > 0 {
                        render.is_extruded_item = true;
                        render.top_tint = def.tint;
                        render.side_tint = def.tint;
                    }
                }
                render
            })
            .collect()
    }

    /// Snapshot spinning & bobbing 3D render transforms without inventory atlas lookup.
    #[allow(dead_code)]
    pub fn render_snapshots(&self) -> Vec<DroppedItemRender> {
        self.items
            .iter()
            .map(|it| {
                let bob = (it.age * 3.2).sin() * 0.08;
                DroppedItemRender {
                    pos: it.pos + Vec3::new(0.0, bob + 0.08, 0.0),
                    yaw: it.age * 2.1,
                    color: it.color,
                    count: it.count,
                    enchanted: it.enchanted,
                    tile_idx: 0,
                    is_extruded_item: false,
                    has_block_faces: false,
                    block_tiles: [0; 6],
                    top_tint: [1.0; 3],
                    side_tint: [1.0; 3],
                    height_ratio: 1.0,
                    stack_seed: Self::seed_for_item(&it.item_id, it.count),
                }
            })
            .collect()
    }
}

impl Default for DroppedItemStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_item_magnetically_pulls_and_picks_up() {
        let mut world = World::new();
        for x in -2..=2 {
            for z in -2..=2 {
                world.set_block(x, 63, z, rc_world::blocks::STONE);
            }
        }
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut store = DroppedItemStore::new();
        store.spawn(Vec3::new(0.5, 64.5, 0.5), "cobblestone", 1, [0.5, 0.5, 0.5]);

        let mut collected = Vec::new();
        for _ in 0..80 {
            collected.extend(store.step(0.05, Vec3::new(1.2, 64.0, 0.5), &world, &reg));
        }
        assert_eq!(collected, vec![("cobblestone".to_string(), 1)]);
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn vanilla_stack_copy_thresholds() {
        assert_eq!(vanilla_item_render_copies(0), 0);
        assert_eq!(vanilla_item_render_copies(1), 1);
        assert_eq!(vanilla_item_render_copies(2), 2);
        assert_eq!(vanilla_item_render_copies(15), 2);
        assert_eq!(vanilla_item_render_copies(16), 3);
        assert_eq!(vanilla_item_render_copies(31), 3);
        assert_eq!(vanilla_item_render_copies(32), 4);
        assert_eq!(vanilla_item_render_copies(47), 4);
        assert_eq!(vanilla_item_render_copies(48), 5);
        assert_eq!(vanilla_item_render_copies(64), 5);
    }
}
