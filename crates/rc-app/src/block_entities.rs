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
    /// True for 26.4.1 Copper Chests (regular / exposed / weathered / oxidized / waxed).
    pub is_copper: bool,
}

#[derive(Clone, Debug)]
pub struct BannerState {
    pub pos: [i32; 3],
    pub yaw: f32,
    pub color: [f32; 3],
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
        is_copper: bool,
    },
    Banner {
        pos: [i32; 3],
        yaw: f32,
        color: [f32; 3],
        sway_angle: f32,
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

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BeaconState {
    pub level: u8,
    pub primary_effect: rc_data::items::StatusEffectKind,
}

impl Default for BeaconState {
    fn default() -> Self {
        Self {
            level: 0,
            primary_effect: rc_data::items::StatusEffectKind::Speed,
        }
    }
}

pub struct BlockEntityStore {
    pub chests: HashMap<[i32; 3], ChestAnimState>,
    pub enchanting_tables: HashMap<[i32; 3], EnchantingTableState>,
    pub signs: HashMap<[i32; 3], SignState>,
    pub banners: HashMap<[i32; 3], BannerState>,
    pub campfires: HashMap<[i32; 3], CampfireState>,
    pub hoppers: HashMap<[i32; 3], HopperState>,
    pub beacons: HashMap<[i32; 3], BeaconState>,
    pub active_beacon_pos: Option<[i32; 3]>,
    pub furnaces: HashMap<[i32; 3], crate::inventory::FurnaceState>,
    pub active_furnace_pos: Option<[i32; 3]>,
    pub respawn_anchors: HashMap<[i32; 3], rc_world::dimension::RespawnAnchorState>,
    pub lightning_rods: Vec<[i32; 3]>,
    pub torches: Vec<[i32; 3]>,
    pub lit_furnaces: Vec<[i32; 3]>,
    pub completed_campfire_drops: Vec<([i32; 3], &'static str)>,
    pub hopper_transfer_ready: Vec<[i32; 3]>,
    particle_accum: f32,
    anim_time: f32,
}

impl BlockEntityStore {
    pub fn new() -> Self {
        Self {
            chests: HashMap::new(),
            enchanting_tables: HashMap::new(),
            signs: HashMap::new(),
            banners: HashMap::new(),
            campfires: HashMap::new(),
            hoppers: HashMap::new(),
            beacons: HashMap::new(),
            active_beacon_pos: None,
            furnaces: HashMap::new(),
            active_furnace_pos: None,
            respawn_anchors: HashMap::new(),
            lightning_rods: Vec::new(),
            torches: Vec::new(),
            lit_furnaces: Vec::new(),
            completed_campfire_drops: Vec::new(),
            hopper_transfer_ready: Vec::new(),
            particle_accum: 0.0,
            anim_time: 0.0,
        }
    }

    pub fn register_chest(&mut self, pos: [i32; 3], yaw: f32) {
        self.register_chest_ex(pos, yaw, false);
    }

    pub fn register_chest_ex(&mut self, pos: [i32; 3], yaw: f32, is_copper: bool) {
        let entry = self.chests.entry(pos).or_insert(ChestAnimState {
            pos,
            yaw,
            open_progress: 0.0,
            is_copper,
        });
        entry.is_copper = entry.is_copper || is_copper;
    }

    pub fn register_banner(&mut self, pos: [i32; 3], yaw: f32, color: [f32; 3]) {
        self.banners.insert(pos, BannerState { pos, yaw, color });
    }

    pub fn register_enchanting_table(&mut self, pos: [i32; 3]) {
        self.enchanting_tables.entry(pos).or_insert(EnchantingTableState {
            pos,
            book_yaw: 0.0,
            book_open: 0.0,
            bob_phase: 0.0,
        });
    }

    #[allow(dead_code)]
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

    pub fn register_campfire(&mut self, pos: [i32; 3]) {
        self.campfires.entry(pos).or_insert_with(CampfireState::new);
    }

    pub fn campfire_add_item(
        &mut self,
        pos: [i32; 3],
        item_id: &'static str,
        cooked_item_id: &'static str,
    ) -> bool {
        self.campfires
            .entry(pos)
            .or_insert_with(CampfireState::new)
            .add_item(item_id, cooked_item_id)
    }

    pub fn register_hopper(&mut self, pos: [i32; 3]) {
        self.hoppers.entry(pos).or_insert_with(HopperState::new);
    }

    pub fn register_beacon(&mut self, pos: [i32; 3], mineral_blocks: u32) -> u8 {
        let level = beacon_pyramid_level(mineral_blocks);
        let entry = self.beacons.entry(pos).or_default();
        entry.level = level;
        level
    }

    pub fn set_beacon_primary_effect(
        &mut self,
        pos: [i32; 3],
        effect: rc_data::items::StatusEffectKind,
    ) -> bool {
        if let Some(b) = self.beacons.get_mut(&pos) {
            b.primary_effect = effect;
            true
        } else {
            false
        }
    }

    pub fn register_furnace_state(&mut self, pos: [i32; 3], variant: FurnaceVariant) {
        let entry = self.furnaces.entry(pos).or_default();
        entry.variant = variant;
    }

    pub fn remove_furnace_at(&mut self, pos: [i32; 3]) -> Option<crate::inventory::FurnaceState> {
        if self.active_furnace_pos == Some(pos) {
            self.active_furnace_pos = None;
        }
        self.furnaces.remove(&pos)
    }

    pub fn register_lightning_rod(&mut self, pos: [i32; 3]) {
        if !self.lightning_rods.contains(&pos) {
            self.lightning_rods.push(pos);
        }
    }

    pub fn register_respawn_anchor(&mut self, pos: [i32; 3]) {
        self.respawn_anchors
            .entry(pos)
            .or_insert_with(|| rc_world::dimension::RespawnAnchorState::new(0));
    }

    /// Returns the highest active beacon pyramid level whose Vanilla effect volume covers `player_pos`
    /// (horizontal `±radius`, downward `radius`, upward to world height limit `320 + radius`).
    #[cfg(test)]
    pub fn player_in_beacon_range(&self, player_pos: Vec3) -> Option<u8> {
        self.player_beacon_effects(player_pos)
            .into_iter()
            .map(|(lvl, _)| lvl)
            .max()
    }

    /// Returns `(pyramid_level, primary_effect)` for every active beacon covering `player_pos`.
    pub fn player_beacon_effects(
        &self,
        player_pos: Vec3,
    ) -> Vec<(u8, rc_data::items::StatusEffectKind)> {
        let mut out = Vec::new();
        for (&pos, state) in &self.beacons {
            let radius = beacon_effect_radius(state.level);
            if radius <= 0.0 {
                continue;
            }
            let dx = (player_pos.x - (pos[0] as f32 + 0.5)).abs();
            let dz = (player_pos.z - (pos[2] as f32 + 0.5)).abs();
            let min_y = (pos[1] as f32) - radius;
            let max_y = 320.0 + radius;
            if dx <= radius && dz <= radius && player_pos.y >= min_y && player_pos.y <= max_y {
                out.push((state.level, state.primary_effect));
            }
        }
        out
    }

    pub fn remove_at(&mut self, pos: [i32; 3]) -> Vec<&'static str> {
        self.chests.remove(&pos);
        self.enchanting_tables.remove(&pos);
        self.signs.remove(&pos);
        self.banners.remove(&pos);
        let mut spilled = Vec::new();
        if let Some(cf) = self.campfires.remove(&pos) {
            for slot in cf.slots.into_iter().flatten() {
                spilled.push(slot.item_id);
            }
        }
        self.hoppers.remove(&pos);
        self.beacons.remove(&pos);
        if self.active_beacon_pos == Some(pos) {
            self.active_beacon_pos = None;
        }
        self.furnaces.remove(&pos);
        if self.active_furnace_pos == Some(pos) {
            self.active_furnace_pos = None;
        }
        self.respawn_anchors.remove(&pos);
        self.lightning_rods.retain(|p| *p != pos);
        self.torches.retain(|p| *p != pos);
        self.lit_furnaces.retain(|p| *p != pos);
        spilled
    }

    /// Seed starter cottage block entities (chest hinge, welcome sign, enchanting altar).
    #[allow(dead_code)]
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
        // Smooth chest lid opening/closing (Vanilla 0.1/tick -> ~2.0/sec)
        // Note: Do NOT auto-register `open_chest_pos` here so a chest broken while open cannot respawn a phantom lid.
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
        self.anim_time += dt;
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

        // Step active campfires (4 slots, 30.0s Vanilla cook timer) & hoppers (0.4s / 8-tick transfer)
        for (&pos, cf) in &mut self.campfires {
            for cooked_id in cf.step(dt) {
                self.completed_campfire_drops.push((pos, cooked_id));
            }
        }
        for (&pos, hopper) in &mut self.hoppers {
            if hopper.step(dt) {
                self.hopper_transfer_ready.push(pos);
            }
        }
    }

    /// Build render snapshots for `GpuRenderer::render`.
    pub fn render_infos(&self) -> Vec<BlockEntityRenderInfo> {
        let mut out = Vec::with_capacity(
            self.chests.len() + self.enchanting_tables.len() + self.signs.len() + self.banners.len(),
        );
        for c in self.chests.values() {
            // Vanilla cubic ease-out: `1 - (1 - t)^3`
            let inv = 1.0 - c.open_progress;
            let eased = 1.0 - inv * inv * inv;
            out.push(BlockEntityRenderInfo::ChestLid {
                pos: c.pos,
                yaw: c.yaw,
                lid_angle_rad: eased * std::f32::consts::FRAC_PI_2,
                is_copper: c.is_copper,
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
        for b in self.banners.values() {
            let sway_angle = 0.03 + (self.anim_time * 1.9 + b.pos[0] as f32 * 0.6 + b.pos[2] as f32 * 0.4).sin() * 0.055;
            out.push(BlockEntityRenderInfo::Banner {
                pos: b.pos,
                yaw: b.yaw,
                color: b.color,
                sway_angle,
            });
        }
        out
    }

    /// Check if the player is looking at a registered sign to show its readable text.
    pub fn sign_text_at(&self, pos: [i32; 3]) -> Option<&[String; 4]> {
        self.signs.get(&pos).map(|s| &s.lines)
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

#[derive(Copy, Clone, Debug, Default)]
pub struct HopperState {
    pub cooldown_secs: f32,
}

impl HopperState {
    pub const TRANSFER_COOLDOWN_SECS: f32 = 0.4;

    pub fn new() -> Self {
        Self { cooldown_secs: 0.0 }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        self.cooldown_secs = (self.cooldown_secs - dt).max(0.0);
        if self.cooldown_secs <= 1e-5 {
            self.cooldown_secs = Self::TRANSFER_COOLDOWN_SECS;
            true
        } else {
            false
        }
    }
}

pub fn beacon_pyramid_level(mineral_blocks: u32) -> u8 {
    match mineral_blocks {
        0..=8 => 0,
        9..=33 => 1,
        34..=82 => 2,
        83..=163 => 3,
        _ => 4,
    }
}

pub fn beacon_effect_radius(level: u8) -> f32 {
    match level {
        0 => 0.0,
        1 => 20.0,
        2 => 30.0,
        3 => 40.0,
        _ => 50.0,
    }
}

#[derive(Copy, Clone, Debug)]
pub struct CampfireSlot {
    pub item_id: &'static str,
    pub cooked_item_id: &'static str,
    pub progress_secs: f32,
}

#[derive(Clone, Debug, Default)]
pub struct CampfireState {
    pub slots: [Option<CampfireSlot>; 4],
}

impl CampfireState {
    pub const COOK_DURATION_SECS: f32 = 30.0;

    pub fn new() -> Self {
        Self { slots: [None; 4] }
    }

    pub fn add_item(&mut self, item_id: &'static str, cooked_item_id: &'static str) -> bool {
        for slot in &mut self.slots {
            if slot.is_none() {
                *slot = Some(CampfireSlot {
                    item_id,
                    cooked_item_id,
                    progress_secs: 0.0,
                });
                return true;
            }
        }
        false
    }

    pub fn step(&mut self, dt: f32) -> Vec<&'static str> {
        let mut finished = Vec::new();
        if !dt.is_finite() || dt <= 0.0 {
            return finished;
        }
        for slot in &mut self.slots {
            if let Some(entry) = slot {
                entry.progress_secs += dt;
                if entry.progress_secs >= Self::COOK_DURATION_SECS {
                    finished.push(entry.cooked_item_id);
                    *slot = None;
                }
            }
        }
        finished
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

    #[test]
    fn furnace_variants_match_vanilla_smelt_durations() {
        assert_eq!(FurnaceVariant::Furnace.smelt_duration_secs(), 10.0);
        assert_eq!(FurnaceVariant::BlastFurnace.smelt_duration_secs(), 5.0);
        assert_eq!(FurnaceVariant::Smoker.smelt_duration_secs(), 5.0);
    }

    #[test]
    fn hopper_respects_eight_tick_cooldown() {
        let mut hopper = HopperState::new();
        assert!(hopper.step(0.05));
        for _ in 0..7 {
            assert!(!hopper.step(0.05));
        }
        assert!(hopper.step(0.05));
    }

    #[test]
    fn beacon_levels_and_radii_match_vanilla() {
        assert_eq!(beacon_pyramid_level(0), 0);
        assert_eq!(beacon_pyramid_level(8), 0);
        assert_eq!(beacon_pyramid_level(9), 1);
        assert_eq!(beacon_pyramid_level(34), 2);
        assert_eq!(beacon_pyramid_level(83), 3);
        assert_eq!(beacon_pyramid_level(164), 4);
        assert_eq!(beacon_pyramid_level(250), 4);
        assert_eq!(beacon_effect_radius(0), 0.0);
        assert_eq!(beacon_effect_radius(1), 20.0);
        assert_eq!(beacon_effect_radius(2), 30.0);
        assert_eq!(beacon_effect_radius(3), 40.0);
        assert_eq!(beacon_effect_radius(4), 50.0);
    }

    #[test]
    fn campfire_holds_four_items_and_cooks_in_30_seconds() {
        let mut cf = CampfireState::new();
        assert!(cf.add_item("raw_beef", "cooked_beef"));
        assert!(cf.add_item("raw_porkchop", "cooked_porkchop"));
        assert!(cf.add_item("raw_chicken", "cooked_chicken"));
        assert!(cf.add_item("raw_cod", "cooked_cod"));
        assert!(!cf.add_item("potato", "baked_potato"));
        assert!(cf.step(29.0).is_empty());
        let done = cf.step(1.0);
        assert_eq!(done, vec!["cooked_beef", "cooked_porkchop", "cooked_chicken", "cooked_cod"]);
        assert!(cf.slots.iter().all(|s| s.is_none()));
    }

    #[test]
    fn block_entity_store_wires_campfire_beacon_hopper_and_spills_on_break() {
        let mut store = BlockEntityStore::new();
        let mut particles = crate::particles::ParticleStore::new();
        store.register_campfire([2, 64, 2]);
        assert!(store.campfire_add_item([2, 64, 2], "raw_beef", "cooked_beef"));
        assert!(store.campfire_add_item([2, 64, 2], "potato", "baked_potato"));
        store.register_hopper([3, 64, 2]);
        assert_eq!(store.register_beacon([0, 64, 0], 164), 4);
        assert_eq!(store.player_in_beacon_range(Vec3::new(40.0, 64.0, 0.0)), Some(4));
        assert_eq!(store.player_in_beacon_range(Vec3::new(60.0, 64.0, 0.0)), None);

        store.step(15.0, Vec3::ZERO, None, &mut particles);
        assert!(store.completed_campfire_drops.is_empty());
        assert_eq!(store.hopper_transfer_ready, vec![[3, 64, 2]]);
        let spilled = store.remove_at([2, 64, 2]);
        assert_eq!(spilled, vec!["raw_beef", "potato"]);
    }

    #[test]
    fn broken_chest_does_not_respawn_phantom_lid_on_step() {
        let mut store = BlockEntityStore::new();
        let mut particles = crate::particles::ParticleStore::new();
        let pos = [4, 64, 4];
        store.register_chest_ex(pos, 0.0, true);
        store.remove_at(pos);
        store.step(0.5, Vec3::ZERO, Some(pos), &mut particles);
        assert!(!store.chests.contains_key(&pos));
    }

    #[test]
    fn beacon_vertical_range_and_primary_effect_switching_match_vanilla() {
        let mut store = BlockEntityStore::new();
        let pos = [0, 64, 0];
        assert_eq!(store.register_beacon(pos, 164), 4);
        assert!(store.set_beacon_primary_effect(pos, rc_data::items::StatusEffectKind::Haste));
        // Extends upward to world height limit (y=319)
        let high = store.player_beacon_effects(Vec3::new(10.0, 319.0, 0.0));
        assert_eq!(high, vec![(4, rc_data::items::StatusEffectKind::Haste)]);
        // Too far below beacon (y < 64 - 50 = 14) is out of range
        assert!(store.player_beacon_effects(Vec3::new(0.0, 5.0, 0.0)).is_empty());
        // Blast Furnace vs Smoker recipe filtering
        assert!(FurnaceVariant::BlastFurnace.accepts_input("raw_iron"));
        assert!(!FurnaceVariant::BlastFurnace.accepts_input("raw_beef"));
        assert!(FurnaceVariant::Smoker.accepts_input("raw_beef"));
        assert!(!FurnaceVariant::Smoker.accepts_input("raw_iron"));
    }
}
