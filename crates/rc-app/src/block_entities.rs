//! Vanilla Block Entities subsystem:
//! - Animated Chests (smooth 0° -> 90° cubic ease-out lid hinge when opened/closed)
//! - Enchanting Tables (floating, bobbing, player-tracking open spellbook)
//! - Standing Signs (3D wooden post + plaque + 4-line text lines)
//! - Lit Furnaces & Torches (ambient flame, smoke & enchanting glyph emitters)

use std::collections::HashMap;

use glam::Vec3;

#[derive(Clone, Debug)]
pub struct ChestAnimState {
    pub pos: [i32; 3],
    /// Facing yaw in radians (0 = +Z South, PI/2 = +X East, etc.).
    pub yaw: f32,
    /// Open progress `0.0` (closed) .. `1.0` (fully open 90°).
    pub open_progress: f32,
}

#[derive(Clone, Debug)]
pub struct EnchantingTableState {
    pub pos: [i32; 3],
    pub book_yaw: f32,
    pub book_open: f32,
    pub bob_phase: f32,
}

#[derive(Clone, Debug)]
pub struct SignState {
    pub pos: [i32; 3],
    pub yaw: f32,
    pub lines: [String; 4],
}

/// GPU-ready snapshot of animated block entities for `renderer.rs`.
#[derive(Copy, Clone, Debug)]
pub enum BlockEntityRenderInfo {
    ChestLid {
        pos: [i32; 3],
        yaw: f32,
        /// Cubic-eased lid angle in radians (`0.0 .. FRAC_PI_2`).
        lid_angle_rad: f32,
    },
    EnchantingBook {
        pos: [i32; 3],
        book_yaw: f32,
        book_open: f32,
        bob_y: f32,
    },
    SignPost {
        pos: [i32; 3],
        yaw: f32,
    },
}

pub struct BlockEntityStore {
    pub chests: HashMap<[i32; 3], ChestAnimState>,
    pub enchanting_tables: HashMap<[i32; 3], EnchantingTableState>,
    pub signs: HashMap<[i32; 3], SignState>,
    pub torches: Vec<[i32; 3]>,
    pub lit_furnaces: Vec<[i32; 3]>,
    particle_accum: f32,
}

impl BlockEntityStore {
    pub fn new() -> Self {
        Self {
            chests: HashMap::new(),
            enchanting_tables: HashMap::new(),
            signs: HashMap::new(),
            torches: Vec::new(),
            lit_furnaces: Vec::new(),
            particle_accum: 0.0,
        }
    }

    pub fn register_chest(&mut self, pos: [i32; 3], yaw: f32) {
        self.chests.entry(pos).or_insert(ChestAnimState {
            pos,
            yaw,
            open_progress: 0.0,
        });
    }

    pub fn register_enchanting_table(&mut self, pos: [i32; 3]) {
        self.enchanting_tables.entry(pos).or_insert(EnchantingTableState {
            pos,
            book_yaw: 0.0,
            book_open: 0.0,
            bob_phase: 0.0,
        });
    }

    pub fn register_sign(&mut self, pos: [i32; 3], yaw: f32, lines: [&str; 4]) {
        self.signs.insert(
            pos,
            SignState {
                pos,
                yaw,
                lines: [
                    lines[0].to_owned(),
                    lines[1].to_owned(),
                    lines[2].to_owned(),
                    lines[3].to_owned(),
                ],
            },
        );
    }

    pub fn register_torch(&mut self, pos: [i32; 3]) {
        if !self.torches.contains(&pos) {
            self.torches.push(pos);
        }
    }

    pub fn register_lit_furnace(&mut self, pos: [i32; 3]) {
        if !self.lit_furnaces.contains(&pos) {
            self.lit_furnaces.push(pos);
        }
    }

    pub fn remove_at(&mut self, pos: [i32; 3]) {
        self.chests.remove(&pos);
        self.enchanting_tables.remove(&pos);
        self.signs.remove(&pos);
        self.torches.retain(|p| *p != pos);
        self.lit_furnaces.retain(|p| *p != pos);
    }

    /// Seed starter cottage block entities (chest hinge, welcome sign, enchanting altar).
    pub fn seed_starter_entities(&mut self, chest_pos: [i32; 3], furnace_pos: [i32; 3]) {
        self.register_chest(chest_pos, 0.0);
        self.register_lit_furnace(furnace_pos);
        self.register_enchanting_table([chest_pos[0] + 4, chest_pos[1], chest_pos[2] + 2]);
        self.register_sign(
            [chest_pos[0] - 2, chest_pos[1], chest_pos[2] + 3],
            0.25,
            ["RUSTCRAFT 26.4.1", "VANILLA JAVA", "PURE RUST GPU", "ENJOY!"],
        );
    }

    /// Step all block entity animations and spawn ambient torch/furnace/enchant particles.
    pub fn step(
        &mut self,
        dt: f32,
        player_pos: Vec3,
        open_chest_pos: Option<[i32; 3]>,
        particles: &mut crate::particles::ParticleStore,
    ) {
        if let Some(pos) = open_chest_pos {
            self.register_chest(pos, 0.0);
        }
        // Smooth chest lid opening/closing (Vanilla 0.1/tick -> ~2.0/sec)
        for chest in self.chests.values_mut() {
            let target = if open_chest_pos == Some(chest.pos) { 1.0 } else { 0.0 };
            if chest.open_progress < target {
                chest.open_progress = (chest.open_progress + dt * 2.8).min(1.0);
            } else if chest.open_progress > target {
                chest.open_progress = (chest.open_progress - dt * 2.4).max(0.0);
            }
        }

        // Enchanting table floating book tracks nearby player
        for tbl in self.enchanting_tables.values_mut() {
            tbl.bob_phase += dt * 2.4;
            let center = Vec3::new(tbl.pos[0] as f32 + 0.5, tbl.pos[1] as f32 + 1.05, tbl.pos[2] as f32 + 0.5);
            let to_p = player_pos - center;
            let dist = Vec3::new(to_p.x, 0.0, to_p.z).length();
            if dist < 5.5 {
                let target_yaw = to_p.x.atan2(to_p.z);
                let diff = (target_yaw - tbl.book_yaw + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                tbl.book_yaw += diff * (dt * 6.0).min(1.0);
                tbl.book_open = (tbl.book_open + dt * 2.5).min(1.0);
            } else {
                tbl.book_yaw += dt * 0.45;
                tbl.book_open = (tbl.book_open - dt * 2.0).max(0.0);
            }
        }

        // Ambient particles at ~6 Hz so particle budget stays lean
        self.particle_accum += dt;
        if self.particle_accum >= 0.16 {
            self.particle_accum = 0.0;
            for &tp in &self.torches {
                let p = Vec3::new(tp[0] as f32 + 0.5, tp[1] as f32 + 0.68, tp[2] as f32 + 0.5);
                if p.distance_squared(player_pos) < 28.0 * 28.0 {
                    particles.spawn_flame_smoke(p, false);
                }
            }
            for &fp in &self.lit_furnaces {
                let p = Vec3::new(fp[0] as f32 + 0.5, fp[1] as f32 + 0.45, fp[2] as f32 + 1.04);
                if p.distance_squared(player_pos) < 24.0 * 24.0 {
                    particles.spawn_flame_smoke(p, true);
                }
            }
            for tbl in self.enchanting_tables.values() {
                let p = Vec3::new(tbl.pos[0] as f32 + 0.5, tbl.pos[1] as f32 + 1.15, tbl.pos[2] as f32 + 0.5);
                if p.distance_squared(player_pos) < 16.0 * 16.0 {
                    particles.spawn_enchant_glyph(p);
                }
            }
        }
    }

    /// Build render snapshots for `GpuRenderer::render`.
    pub fn render_infos(&self) -> Vec<BlockEntityRenderInfo> {
        let mut out = Vec::with_capacity(
            self.chests.len() + self.enchanting_tables.len() + self.signs.len(),
        );
        for c in self.chests.values() {
            // Vanilla cubic ease-out: `1 - (1 - t)^3`
            let inv = 1.0 - c.open_progress;
            let eased = 1.0 - inv * inv * inv;
            out.push(BlockEntityRenderInfo::ChestLid {
                pos: c.pos,
                yaw: c.yaw,
                lid_angle_rad: eased * std::f32::consts::FRAC_PI_2,
            });
        }
        for t in self.enchanting_tables.values() {
            out.push(BlockEntityRenderInfo::EnchantingBook {
                pos: t.pos,
                book_yaw: t.book_yaw,
                book_open: t.book_open,
                bob_y: t.bob_phase.sin() * 0.08,
            });
        }
        for s in self.signs.values() {
            out.push(BlockEntityRenderInfo::SignPost {
                pos: s.pos,
                yaw: s.yaw,
            });
        }
        out
    }

    /// Check if the player is looking at a registered sign to show its readable text.
    pub fn sign_text_at(&self, pos: [i32; 3]) -> Option<&[String; 4]> {
        self.signs.get(&pos).map(|s| &s.lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chest_lid_smoothly_opens_and_closes() {
        let mut store = BlockEntityStore::new();
        let mut particles = crate::particles::ParticleStore::new();
        let pos = [2, 14, 3];
        store.register_chest(pos, 0.0);

        for _ in 0..10 {
            store.step(0.05, Vec3::ZERO, Some(pos), &mut particles);
        }
        let open_p = store.chests[&pos].open_progress;
        assert!(open_p > 0.9, "chest lid should open smoothly, got {open_p}");

        for _ in 0..15 {
            store.step(0.05, Vec3::ZERO, None, &mut particles);
        }
        assert!(store.chests[&pos].open_progress < 0.05);
    }
}
