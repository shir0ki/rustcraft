//! Runtime block-entity state store, animations, and render-info extraction.

use std::collections::HashMap;

use glam::Vec3;

use super::parsers::{
    ChestJoin, ChestVariant, DyeColor, FurnaceVariant, HeadKind, WoodType, beacon_effect_radius,
    beacon_pyramid_level, parse_banner_blockstate, parse_bed_blockstate, parse_chest_blockstate,
    parse_head_blockstate, parse_shulker_box_blockstate, parse_sign_blockstate,
};

#[derive(Clone, Debug)]
pub struct ChestAnimState {
    pub pos: [i32; 3],
    /// Facing yaw in radians (0 = +Z South, PI/2 = +X East, etc.).
    pub yaw: f32,
    /// Open progress `0.0` (closed) .. `1.0` (fully open 90°).
    pub open_progress: f32,
    /// Authoritative viewer count from server `BlockEvent` (`action_id == 1`).
    pub open_count: u8,
    /// Chest texture variant (`normal`, `trapped`, `ender`, `christmas`, `copper`).
    pub variant: ChestVariant,
    /// Single or Double (`left` / `right`) connection half.
    pub join: ChestJoin,
    /// True for 26.4.1 Copper Chests (regular / exposed / weathered / oxidized / waxed).
    pub is_copper: bool,
}

/// F22 (v102): Shared multi-layer pattern composite descriptor reused by both Banners and Shields.
#[derive(Clone, Debug)]
pub struct BannerCompositeSpec {
    pub base_color: [f32; 3],
    pub patterns: Vec<rc_proto::BannerPatternLayer>,
    pub signature: u64,
    pub banner_atlas_key: String,
    pub shield_atlas_key: String,
}

impl BannerCompositeSpec {
    pub fn new(base_color: [f32; 3], patterns: Vec<rc_proto::BannerPatternLayer>) -> Self {
        let signature = rc_assets::banner_pattern_signature(base_color, &patterns);
        let banner_atlas_key = rc_assets::banner_composite_atlas_key(
            rc_assets::BannerCompositeTarget::Banner,
            signature,
        );
        let shield_atlas_key = rc_assets::banner_composite_atlas_key(
            rc_assets::BannerCompositeTarget::Shield,
            signature,
        );
        Self {
            base_color,
            patterns,
            signature,
            banner_atlas_key,
            shield_atlas_key,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BannerState {
    pub pos: [i32; 3],
    pub yaw: f32,
    pub color: [f32; 3],
    pub is_wall: bool,
    pub patterns: Vec<rc_proto::BannerPatternLayer>,
    /// Cached `EntityTextureAtlas` key (`dynamic/banner/<sig>`) for the composited multi-layer cloth.
    pub composite_key: Option<String>,
}

#[derive(Clone, Debug)]
pub struct BellState {
    pub pos: [i32; 3],
    pub yaw: f32,
    /// Remaining ring animation timer (`0.0` = at rest, counts down from `2.5` seconds).
    pub ring_time: f32,
    pub ring_dir: f32,
}

#[derive(Clone, Debug)]
pub struct ConduitState {
    pub pos: [i32; 3],
    pub active: bool,
    pub spin_phase: f32,
}

#[derive(Clone, Debug)]
pub struct HeadState {
    pub pos: [i32; 3],
    pub kind: HeadKind,
    pub yaw: f32,
    pub is_wall: bool,
}

#[derive(Clone, Debug)]
pub struct DecoratedPotState {
    pub pos: [i32; 3],
    pub yaw: f32,
}

#[derive(Clone, Debug)]
pub struct BedAnimState {
    pub pos: [i32; 3],
    pub facing: rc_mesh::BlockFacing,
    pub part: rc_mesh::BedPart,
    pub color: DyeColor,
}

#[derive(Clone, Debug)]
pub struct ShulkerBoxAnimState {
    pub pos: [i32; 3],
    pub facing: rc_mesh::BlockFace6,
    pub color: Option<DyeColor>,
    pub open_progress: f32,
    pub open_count: u8,
}

#[derive(Clone, Debug)]
pub struct EnchantingTableState {
    pub pos: [i32; 3],
    pub book_yaw: f32,
    pub book_open: f32,
    pub bob_phase: f32,
    /// Animated turning page 1 position (`0.0` = left stack .. `1.0` = right stack).
    pub flip_left: f32,
    /// Animated turning page 2 position (`0.0` = left stack .. `1.0` = right stack).
    pub flip_right: f32,
    /// Seconds until the next automatic page turn while open.
    pub flip_timer: f32,
    /// Active flip sweep progress (`0.0..1.0`), `None` when pages are at rest.
    pub flip_sweep: Option<(f32, bool)>,
}

#[derive(Clone, Debug)]
pub struct SignState {
    pub pos: [i32; 3],
    pub yaw: f32,
    pub wood: WoodType,
    pub kind: rc_mesh::SignKind,
    pub front_text: rc_proto::SignTextFace,
    pub back_text: rc_proto::SignTextFace,
}

/// GPU-ready snapshot of animated block entities for `renderer.rs`.
#[derive(Clone, Debug)]
pub enum BlockEntityRenderInfo {
    ChestLid {
        pos: [i32; 3],
        yaw: f32,
        /// Cubic-eased lid angle in radians (`0.0 .. FRAC_PI_2`).
        lid_angle_rad: f32,
        variant: ChestVariant,
        join: ChestJoin,
        is_copper: bool,
    },
    Banner {
        pos: [i32; 3],
        yaw: f32,
        color: [f32; 3],
        is_wall: bool,
        sway_angle: f32,
        patterns: Vec<rc_proto::BannerPatternLayer>,
        composite_atlas_key: Option<String>,
    },
    Bell {
        pos: [i32; 3],
        yaw: f32,
        swing_angle: f32,
    },
    Beacon {
        pos: [i32; 3],
        active: bool,
        sky_clear: bool,
        beam_color: [f32; 3],
        anim_time: f32,
    },
    Conduit {
        pos: [i32; 3],
        active: bool,
        spin_phase: f32,
    },
    Head {
        pos: [i32; 3],
        kind: HeadKind,
        yaw: f32,
        is_wall: bool,
    },
    DecoratedPot {
        pos: [i32; 3],
        yaw: f32,
    },
    Bed {
        pos: [i32; 3],
        facing: rc_mesh::BlockFacing,
        part: rc_mesh::BedPart,
        color: DyeColor,
    },
    ShulkerBox {
        pos: [i32; 3],
        facing: rc_mesh::BlockFace6,
        color: Option<DyeColor>,
        open_progress: f32,
    },
    EnchantingBook {
        pos: [i32; 3],
        book_yaw: f32,
        book_open: f32,
        bob_y: f32,
        flip_left: f32,
        flip_right: f32,
    },
    SignPost {
        pos: [i32; 3],
        yaw: f32,
        wood: WoodType,
        kind: rc_mesh::SignKind,
        front_text: rc_proto::SignTextFace,
        back_text: rc_proto::SignTextFace,
    },
    Campfire {
        pos: [i32; 3],
        items: [Option<String>; 4],
    },
    MovingPiston {
        pos: [i32; 3],
        dir: [i32; 3],
        progress_01: f32,
        extending: bool,
        color: [f32; 3],
    },
    Spawner {
        pos: [i32; 3],
        entity_id: String,
        is_trial: bool,
        spin_phase: f32,
    },
}

/// Active 2-tick (`0.10s`) sliding piston animation state.
#[derive(Copy, Clone, Debug)]
pub struct MovingPistonState {
    pub pos: [i32; 3],
    pub dir: [i32; 3],
    pub extending: bool,
    pub progress: f32,
    pub color: [f32; 3],
}

/// Active Mob Spawner / Trial Spawner rotating inner-mob state.
#[derive(Clone, Debug)]
pub struct SpawnerState {
    pub entity_id: String,
    pub is_trial: bool,
    pub spin_phase: f32,
}

#[derive(Copy, Clone, Debug)]
pub struct BeaconState {
    pub level: u8,
    pub primary_effect: rc_data::items::StatusEffectKind,
    pub sky_clear: bool,
    pub beam_color: [f32; 3],
}

impl Default for BeaconState {
    fn default() -> Self {
        Self {
            level: 0,
            primary_effect: rc_data::items::StatusEffectKind::Speed,
            sky_clear: true,
            beam_color: [1.0, 1.0, 1.0],
        }
    }
}

/// Stored server-authoritative NBT state for a Command Block (`BlockEntityData` / `ChunkData`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandBlockData {
    pub command: String,
    pub mode: i32,
    pub conditional: bool,
    pub always_active: bool,
    pub track_output: bool,
    pub last_output: Option<String>,
}

impl Default for CommandBlockData {
    fn default() -> Self {
        Self {
            command: String::new(),
            mode: 2,
            conditional: false,
            always_active: false,
            track_output: true,
            last_output: None,
        }
    }
}

/// Stored server-authoritative NBT state for a Structure Block (`BlockEntityData` / `ChunkData`).
#[derive(Clone, Debug, PartialEq)]
pub struct StructureBlockData {
    pub name: String,
    pub mode: i32,
    pub offset: [i8; 3],
    pub size: [i8; 3],
    pub mirror: i32,
    pub rotation: i32,
    pub metadata: String,
    pub integrity: f32,
    pub seed: i64,
    pub ignore_entities: bool,
    pub show_air: bool,
    pub show_bounds: bool,
    pub strict: bool,
}

impl Default for StructureBlockData {
    fn default() -> Self {
        Self {
            name: "minecraft:structure".to_owned(),
            mode: 0,
            offset: [0, 1, 0],
            size: [5, 5, 5],
            mirror: 0,
            rotation: 0,
            metadata: String::new(),
            integrity: 1.0,
            seed: 0,
            ignore_entities: true,
            show_air: false,
            show_bounds: true,
            strict: false,
        }
    }
}

impl StructureBlockData {
    pub fn from_proto_nbt(nbt: &rc_proto::StructureBlockNbtData) -> Self {
        let mode = match nbt.mode.to_ascii_uppercase().as_str() {
            "SAVE" => 0,
            "LOAD" => 1,
            "CORNER" => 2,
            "DATA" => 3,
            _ => 0,
        };
        let mirror = match nbt.mirror.to_ascii_uppercase().as_str() {
            "LEFT_RIGHT" => 1,
            "FRONT_BACK" => 2,
            _ => 0,
        };
        let rotation = match nbt.rotation.to_ascii_uppercase().as_str() {
            "CLOCKWISE_90" => 1,
            "CLOCKWISE_180" => 2,
            "COUNTERCLOCKWISE_90" => 3,
            _ => 0,
        };
        Self {
            name: nbt.name.clone(),
            mode,
            offset: [
                nbt.pos_x.clamp(-48, 48) as i8,
                nbt.pos_y.clamp(-48, 48) as i8,
                nbt.pos_z.clamp(-48, 48) as i8,
            ],
            size: [
                nbt.size_x.clamp(0, 48) as i8,
                nbt.size_y.clamp(0, 48) as i8,
                nbt.size_z.clamp(0, 48) as i8,
            ],
            mirror,
            rotation,
            metadata: nbt.metadata.clone(),
            integrity: nbt.integrity.clamp(0.0, 1.0),
            seed: nbt.seed,
            ignore_entities: nbt.ignore_entities,
            show_air: nbt.show_air,
            show_bounds: nbt.show_bounding_box,
            strict: nbt.strict,
        }
    }
}

pub struct BlockEntityStore {
    pub chests: HashMap<[i32; 3], ChestAnimState>,
    pub beds: HashMap<[i32; 3], BedAnimState>,
    pub shulker_boxes: HashMap<[i32; 3], ShulkerBoxAnimState>,
    pub enchanting_tables: HashMap<[i32; 3], EnchantingTableState>,
    pub signs: HashMap<[i32; 3], SignState>,
    pub banners: HashMap<[i32; 3], BannerState>,
    pending_banner_composites: Vec<BannerCompositeSpec>,
    queued_banner_signatures: std::collections::HashSet<u64>,
    pub bells: HashMap<[i32; 3], BellState>,
    pub conduits: HashMap<[i32; 3], ConduitState>,
    pub heads: HashMap<[i32; 3], HeadState>,
    pub decorated_pots: HashMap<[i32; 3], DecoratedPotState>,
    pub campfires: HashMap<[i32; 3], CampfireState>,
    pub campfire_display_items: HashMap<[i32; 3], [Option<String>; 4]>,
    pub moving_pistons: Vec<MovingPistonState>,
    pub spawners: HashMap<[i32; 3], SpawnerState>,
    pub hoppers: HashMap<[i32; 3], HopperState>,
    pub beacons: HashMap<[i32; 3], BeaconState>,
    pub active_beacon_pos: Option<[i32; 3]>,
    pub furnaces: HashMap<[i32; 3], rc_inventory::FurnaceState>,
    pub active_furnace_pos: Option<[i32; 3]>,
    pub respawn_anchors: HashMap<[i32; 3], rc_world::dimension::RespawnAnchorState>,
    pub command_blocks: HashMap<[i32; 3], CommandBlockData>,
    pub structure_blocks: HashMap<[i32; 3], StructureBlockData>,
    pub lightning_rods: Vec<[i32; 3]>,
    pub torches: Vec<[i32; 3]>,
    pub lit_furnaces: Vec<[i32; 3]>,
    pub completed_campfire_drops: Vec<([i32; 3], &'static str)>,
    pub hopper_transfer_ready: Vec<[i32; 3]>,
    particle_accum: f32,
    anim_time: f32,
}

impl BlockEntityRenderInfo {
    #[inline]
    pub fn block_pos(&self) -> [i32; 3] {
        match *self {
            Self::ChestLid { pos, .. }
            | Self::Banner { pos, .. }
            | Self::Bell { pos, .. }
            | Self::Beacon { pos, .. }
            | Self::Conduit { pos, .. }
            | Self::Head { pos, .. }
            | Self::DecoratedPot { pos, .. }
            | Self::Bed { pos, .. }
            | Self::ShulkerBox { pos, .. }
            | Self::EnchantingBook { pos, .. }
            | Self::SignPost { pos, .. }
            | Self::Campfire { pos, .. }
            | Self::MovingPiston { pos, .. }
            | Self::Spawner { pos, .. } => pos,
        }
    }
}

impl BlockEntityStore {
    pub fn new() -> Self {
        Self {
            chests: HashMap::new(),
            beds: HashMap::new(),
            shulker_boxes: HashMap::new(),
            enchanting_tables: HashMap::new(),
            signs: HashMap::new(),
            banners: HashMap::new(),
            pending_banner_composites: Vec::new(),
            queued_banner_signatures: std::collections::HashSet::new(),
            bells: HashMap::new(),
            conduits: HashMap::new(),
            heads: HashMap::new(),
            decorated_pots: HashMap::new(),
            campfires: HashMap::new(),
            campfire_display_items: HashMap::new(),
            moving_pistons: Vec::new(),
            spawners: HashMap::new(),
            hoppers: HashMap::new(),
            beacons: HashMap::new(),
            active_beacon_pos: None,
            furnaces: HashMap::new(),
            active_furnace_pos: None,
            respawn_anchors: HashMap::new(),
            command_blocks: HashMap::new(),
            structure_blocks: HashMap::new(),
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
        let variant = if is_copper {
            ChestVariant::Copper
        } else {
            ChestVariant::Normal
        };
        let entry = self.chests.entry(pos).or_insert(ChestAnimState {
            pos,
            yaw,
            open_progress: 0.0,
            open_count: 0,
            variant,
            join: ChestJoin::Single,
            is_copper,
        });
        if is_copper {
            entry.is_copper = true;
            entry.variant = ChestVariant::Copper;
        }
    }

    /// Register or update a chest with exact Vanilla `facing`, `variant`, and `join` half,
    /// preserving any active `open_progress` and server `open_count`.
    pub fn register_chest_typed(
        &mut self,
        pos: [i32; 3],
        facing: rc_mesh::BlockFacing,
        variant: ChestVariant,
        join: ChestJoin,
    ) {
        let yaw = facing.yaw_from_south_rad();
        let is_copper = variant == ChestVariant::Copper;
        let entry = self.chests.entry(pos).or_insert(ChestAnimState {
            pos,
            yaw,
            open_progress: 0.0,
            open_count: 0,
            variant,
            join,
            is_copper,
        });
        entry.yaw = yaw;
        entry.variant = variant;
        entry.join = join;
        entry.is_copper = is_copper;
    }

    /// Sync a world block position against `BlockProps`: registers/updates chest state if it is a
    /// chest block, or removes any stale chest entry if the block was broken/replaced.
    pub fn sync_chest_from_props(&mut self, pos: [i32; 3], props: &rc_world::BlockProps) {
        if let Some((variant, join, facing)) = parse_chest_blockstate(props) {
            self.register_chest_typed(pos, facing, variant, join);
        } else {
            self.chests.remove(&pos);
        }
    }

    /// Apply authoritative server `BlockEvent` (`action_id == 1`) viewer count to a chest and,
    /// if it is part of a double chest, propagate `open_count` to its connected partner half.
    pub fn set_chest_open_count(&mut self, pos: [i32; 3], open_count: u8) {
        let entry = self.chests.entry(pos).or_insert(ChestAnimState {
            pos,
            yaw: 0.0,
            open_progress: 0.0,
            open_count,
            variant: ChestVariant::Normal,
            join: ChestJoin::Single,
            is_copper: false,
        });
        entry.open_count = open_count;
        let join = entry.join;
        let facing = rc_mesh::BlockFacing::from_yaw_rad(entry.yaw);
        if let Some(partner_pos) = crate::chest::double_chest_partner(pos, join, facing) {
            if let Some(partner) = self.chests.get_mut(&partner_pos) {
                partner.open_count = open_count;
            }
        }
    }

    fn enqueue_banner_composite(
        &mut self,
        base_color: [f32; 3],
        patterns: &[rc_proto::BannerPatternLayer],
    ) -> BannerCompositeSpec {
        let spec = BannerCompositeSpec::new(base_color, patterns.to_vec());
        if self.queued_banner_signatures.insert(spec.signature) {
            self.pending_banner_composites.push(spec.clone());
        }
        spec
    }

    /// Register a shield's `banner_patterns` stack in the shared banner/shield composite cache
    /// and return its `EntityTextureAtlas` key (`dynamic/shield/<sig>`).
    #[allow(dead_code)]
    pub fn register_shield_pattern_composite(
        &mut self,
        base_color: [f32; 3],
        patterns: &[rc_proto::BannerPatternLayer],
    ) -> String {
        self.enqueue_banner_composite(base_color, patterns)
            .shield_atlas_key
    }

    /// Drain newly seen `(base_color, banner_patterns)` stacks waiting to be composited into `EntityTextureAtlas`.
    pub fn drain_pending_banner_composites(&mut self) -> Vec<BannerCompositeSpec> {
        std::mem::take(&mut self.pending_banner_composites)
    }

    pub fn register_banner(&mut self, pos: [i32; 3], yaw: f32, color: [f32; 3]) {
        let patterns_clone = {
            let entry = self.banners.entry(pos).or_insert_with(|| BannerState {
                pos,
                yaw,
                color,
                is_wall: false,
                patterns: Vec::new(),
                composite_key: None,
            });
            entry.yaw = yaw;
            entry.color = color;
            entry.patterns.clone()
        };
        let spec = self.enqueue_banner_composite(color, &patterns_clone);
        if let Some(entry) = self.banners.get_mut(&pos) {
            entry.composite_key = Some(spec.banner_atlas_key);
        }
    }

    pub fn set_campfire_items(&mut self, pos: [i32; 3], items: [Option<String>; 4]) {
        if items.iter().any(|s| s.is_some()) {
            self.campfire_display_items.insert(pos, items);
        } else {
            self.campfire_display_items.remove(&pos);
        }
    }

    pub fn trigger_piston_move(
        &mut self,
        pos: [i32; 3],
        dir: [i32; 3],
        extending: bool,
        color: [f32; 3],
    ) {
        self.moving_pistons.retain(|p| p.pos != pos);
        self.moving_pistons.push(MovingPistonState {
            pos,
            dir,
            extending,
            progress: 0.0,
            color,
        });
    }

    pub fn set_spawner_entity(&mut self, pos: [i32; 3], entity_id: String, is_trial: bool) {
        let entry = self.spawners.entry(pos).or_insert_with(|| SpawnerState {
            entity_id: entity_id.clone(),
            is_trial,
            spin_phase: 0.0,
        });
        entry.entity_id = entity_id;
        entry.is_trial = is_trial;
    }

    pub fn set_command_block_nbt(
        &mut self,
        pos: [i32; 3],
        nbt: &rc_proto::CommandBlockNbtData,
        mode: i32,
        conditional: bool,
    ) {
        self.command_blocks.insert(
            pos,
            CommandBlockData {
                command: nbt.command.clone(),
                mode: mode.clamp(0, 2),
                conditional,
                always_active: nbt.auto,
                track_output: nbt.track_output,
                last_output: nbt.last_output.clone(),
            },
        );
    }

    pub fn set_structure_block_nbt(
        &mut self,
        pos: [i32; 3],
        nbt: &rc_proto::StructureBlockNbtData,
    ) {
        self.structure_blocks
            .insert(pos, StructureBlockData::from_proto_nbt(nbt));
    }

    pub fn set_banner_patterns(
        &mut self,
        pos: [i32; 3],
        patterns: Vec<rc_proto::BannerPatternLayer>,
    ) {
        if patterns.is_empty() {
            return;
        }
        let base_color = {
            let entry = self.banners.entry(pos).or_insert_with(|| BannerState {
                pos,
                yaw: 0.0,
                color: [0.90, 0.88, 0.84],
                is_wall: false,
                patterns: Vec::new(),
                composite_key: None,
            });
            entry.patterns = patterns.clone();
            entry.color
        };
        let spec = self.enqueue_banner_composite(base_color, &patterns);
        if let Some(entry) = self.banners.get_mut(&pos) {
            entry.composite_key = Some(spec.banner_atlas_key);
        }
    }

    pub fn trigger_bell_ring(&mut self, pos: [i32; 3], dir_param: u8) {
        let dir = if (dir_param & 1) == 0 { 1.0 } else { -1.0 };
        let entry = self.bells.entry(pos).or_insert(BellState {
            pos,
            yaw: 0.0,
            ring_time: 0.0,
            ring_dir: dir,
        });
        entry.ring_time = 2.5;
        entry.ring_dir = dir;
    }

    pub fn register_bed(
        &mut self,
        pos: [i32; 3],
        facing: rc_mesh::BlockFacing,
        part: rc_mesh::BedPart,
        color: DyeColor,
    ) {
        self.beds.insert(
            pos,
            BedAnimState {
                pos,
                facing,
                part,
                color,
            },
        );
    }

    pub fn register_shulker_box(
        &mut self,
        pos: [i32; 3],
        facing: rc_mesh::BlockFace6,
        color: Option<DyeColor>,
    ) {
        let entry = self
            .shulker_boxes
            .entry(pos)
            .or_insert(ShulkerBoxAnimState {
                pos,
                facing,
                color,
                open_progress: 0.0,
                open_count: 0,
            });
        entry.facing = facing;
        entry.color = color;
    }

    /// Unified block-entity sync for Chests, 16-color Beds, 16-color Shulker Boxes, and Enchanting Tables.
    pub fn sync_block_entity_from_props(&mut self, pos: [i32; 3], props: &rc_world::BlockProps) {
        if let Some((variant, join, facing)) = parse_chest_blockstate(props) {
            self.register_chest_typed(pos, facing, variant, join);
            self.beds.remove(&pos);
            self.shulker_boxes.remove(&pos);
            return;
        }
        if let Some((color, part, facing)) = parse_bed_blockstate(props) {
            self.register_bed(pos, facing, part, color);
            self.chests.remove(&pos);
            self.shulker_boxes.remove(&pos);
            return;
        }
        if let Some((color, facing)) = parse_shulker_box_blockstate(props) {
            self.register_shulker_box(pos, facing, color);
            self.chests.remove(&pos);
            self.beds.remove(&pos);
            return;
        }
        if let Some((wood, kind, yaw)) = parse_sign_blockstate(props) {
            let entry = self.signs.entry(pos).or_insert_with(|| SignState {
                pos,
                yaw,
                wood,
                kind,
                front_text: rc_proto::SignTextFace::default(),
                back_text: rc_proto::SignTextFace::default(),
            });
            entry.yaw = yaw;
            entry.wood = wood;
            entry.kind = kind;
            self.chests.remove(&pos);
            self.beds.remove(&pos);
            self.shulker_boxes.remove(&pos);
            return;
        }
        if let Some((color, is_wall, yaw)) = parse_banner_blockstate(props) {
            let patterns_clone = {
                let entry = self.banners.entry(pos).or_insert_with(|| BannerState {
                    pos,
                    yaw,
                    color,
                    is_wall,
                    patterns: Vec::new(),
                    composite_key: None,
                });
                entry.yaw = yaw;
                entry.color = color;
                entry.is_wall = is_wall;
                entry.patterns.clone()
            };
            let spec = self.enqueue_banner_composite(color, &patterns_clone);
            if let Some(entry) = self.banners.get_mut(&pos) {
                entry.composite_key = Some(spec.banner_atlas_key);
            }
            return;
        }
        if let Some((kind, is_wall, yaw)) = parse_head_blockstate(props) {
            self.heads.insert(
                pos,
                HeadState {
                    pos,
                    kind,
                    yaw,
                    is_wall,
                },
            );
            return;
        }
        let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
        match short {
            "enchanting_table" => {
                self.register_enchanting_table(pos);
                return;
            }
            "bell" => {
                let yaw = rc_mesh::BlockFacing::from_props_bits(props.facing).yaw_from_south_rad();
                let entry = self.bells.entry(pos).or_insert(BellState {
                    pos,
                    yaw,
                    ring_time: 0.0,
                    ring_dir: 1.0,
                });
                entry.yaw = yaw;
                return;
            }
            "beacon" => {
                self.beacons.entry(pos).or_insert_with(|| BeaconState {
                    level: 1,
                    primary_effect: rc_data::items::StatusEffectKind::Speed,
                    sky_clear: true,
                    beam_color: [1.0, 1.0, 1.0],
                });
                return;
            }
            "conduit" => {
                self.conduits.entry(pos).or_insert(ConduitState {
                    pos,
                    active: false,
                    spin_phase: 0.0,
                });
                return;
            }
            "decorated_pot" => {
                let yaw = rc_mesh::BlockFacing::from_props_bits(props.facing).yaw_from_south_rad();
                self.decorated_pots
                    .insert(pos, DecoratedPotState { pos, yaw });
                return;
            }
            _ => {}
        }
        self.chests.remove(&pos);
        self.beds.remove(&pos);
        self.shulker_boxes.remove(&pos);
        self.signs.remove(&pos);
        self.banners.remove(&pos);
        self.bells.remove(&pos);
        self.conduits.remove(&pos);
        self.heads.remove(&pos);
        self.decorated_pots.remove(&pos);
        self.enchanting_tables.remove(&pos);
    }

    /// Apply decoded server NBT (`front_text` + `back_text` + dye color + glowing flag) to a sign.
    pub fn set_sign_nbt_text(&mut self, pos: [i32; 3], nbt: &rc_proto::SignNbtData) {
        let entry = self.signs.entry(pos).or_insert_with(|| SignState {
            pos,
            yaw: 0.0,
            wood: WoodType::Oak,
            kind: rc_mesh::SignKind::Standing,
            front_text: rc_proto::SignTextFace::default(),
            back_text: rc_proto::SignTextFace::default(),
        });
        entry.front_text = nbt.front_text.clone();
        entry.back_text = nbt.back_text.clone();
    }

    /// Apply authoritative server `BlockEvent` (`action_id == 1`) viewer count to a Chest or Shulker Box.
    pub fn set_container_open_count(&mut self, pos: [i32; 3], open_count: u8) {
        if let Some(sb) = self.shulker_boxes.get_mut(&pos) {
            sb.open_count = open_count;
            return;
        }
        self.set_chest_open_count(pos, open_count);
    }

    pub fn register_enchanting_table(&mut self, pos: [i32; 3]) {
        self.enchanting_tables
            .entry(pos)
            .or_insert(EnchantingTableState {
                pos,
                book_yaw: 0.0,
                book_open: 0.0,
                bob_phase: 0.0,
                flip_left: 0.0,
                flip_right: 1.0,
                flip_timer: 1.8,
                flip_sweep: None,
            });
    }

    #[allow(dead_code)]
    pub fn register_sign(&mut self, pos: [i32; 3], yaw: f32, lines: [&str; 4]) {
        self.signs.insert(
            pos,
            SignState {
                pos,
                yaw,
                wood: WoodType::Oak,
                kind: rc_mesh::SignKind::Standing,
                front_text: rc_proto::SignTextFace {
                    lines: [
                        lines[0].to_owned(),
                        lines[1].to_owned(),
                        lines[2].to_owned(),
                        lines[3].to_owned(),
                    ],
                    color: "black".to_owned(),
                    has_glowing_text: false,
                },
                back_text: rc_proto::SignTextFace::default(),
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
        self.campfires.entry(pos).or_default();
    }

    pub fn campfire_add_item(
        &mut self,
        pos: [i32; 3],
        item_id: &'static str,
        cooked_item_id: &'static str,
    ) -> bool {
        self.campfires
            .entry(pos)
            .or_default()
            .add_item(item_id, cooked_item_id)
    }

    pub fn register_hopper(&mut self, pos: [i32; 3]) {
        self.hoppers.entry(pos).or_default();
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

    pub fn remove_furnace_at(&mut self, pos: [i32; 3]) -> Option<rc_inventory::FurnaceState> {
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
        self.beds.remove(&pos);
        self.shulker_boxes.remove(&pos);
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
        self.command_blocks.remove(&pos);
        self.structure_blocks.remove(&pos);
        self.bells.remove(&pos);
        self.conduits.remove(&pos);
        self.heads.remove(&pos);
        self.decorated_pots.remove(&pos);
        self.spawners.remove(&pos);
        self.campfire_display_items.remove(&pos);
        self.moving_pistons.retain(|p| p.pos != pos);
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
            [
                "RUSTCRAFT 26.4.1",
                "VANILLA JAVA",
                "PURE RUST GPU",
                "ENJOY!",
            ],
        );
    }

    /// Step all block entity animations and spawn ambient torch/furnace/enchant particles.
    pub fn step(
        &mut self,
        dt: f32,
        player_pos: Vec3,
        open_chest_pos: Option<[i32; 3]>,
        particles: &mut rc_gameplay::particles::ParticleStore,
    ) {
        // Smooth chest lid opening/closing (Vanilla 0.1/tick -> ~2.0/sec)
        // Note: Do NOT auto-register `open_chest_pos` here so a chest broken while open cannot respawn a phantom lid.
        let local_open_partner = open_chest_pos.and_then(|pos| {
            let c = self.chests.get(&pos)?;
            crate::chest::double_chest_partner(
                pos,
                c.join,
                rc_mesh::BlockFacing::from_yaw_rad(c.yaw),
            )
        });
        for chest in self.chests.values_mut() {
            let is_open = open_chest_pos == Some(chest.pos)
                || local_open_partner == Some(chest.pos)
                || chest.open_count > 0;
            let target = if is_open { 1.0 } else { 0.0 };
            if chest.open_progress < target {
                chest.open_progress = (chest.open_progress + dt * 2.8).min(1.0);
            } else if chest.open_progress > target {
                chest.open_progress = (chest.open_progress - dt * 2.4).max(0.0);
            }
        }

        // Smooth Shulker Box lid lift (+0.5 blocks) & 270° rotation
        for sb in self.shulker_boxes.values_mut() {
            let target = if open_chest_pos == Some(sb.pos) || sb.open_count > 0 {
                1.0
            } else {
                0.0
            };
            if sb.open_progress < target {
                sb.open_progress = (sb.open_progress + dt * 2.5).min(1.0);
            } else if sb.open_progress > target {
                sb.open_progress = (sb.open_progress - dt * 2.2).max(0.0);
            }
        }

        // Enchanting table floating book: smoothly tracks & opens to 180° within 3.0 blocks,
        // occasionally triggers page-turn sweeps, and gracefully closes & gently spins when idle.
        for tbl in self.enchanting_tables.values_mut() {
            tbl.bob_phase += dt * 2.4;
            let center = Vec3::new(
                tbl.pos[0] as f32 + 0.5,
                tbl.pos[1] as f32 + 1.05,
                tbl.pos[2] as f32 + 0.5,
            );
            let to_p = player_pos - center;
            let dist = Vec3::new(to_p.x, 0.0, to_p.z).length();
            if dist < 3.0 {
                let target_yaw = to_p.x.atan2(to_p.z);
                let diff = (target_yaw - tbl.book_yaw + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                tbl.book_yaw += diff * (dt * 6.5).min(1.0);
                tbl.book_open = (tbl.book_open + dt * 2.6).min(1.0);

                // Periodic page-turn sweep when book is open
                if let Some((prog, forward)) = tbl.flip_sweep.as_mut() {
                    *prog += dt * 2.2;
                    let t = prog.clamp(0.0, 1.0);
                    let eased = t * t * (3.0 - 2.0 * t);
                    if *forward {
                        tbl.flip_right = 1.0 - eased;
                        tbl.flip_left = 0.0;
                    } else {
                        tbl.flip_left = eased;
                        tbl.flip_right = 1.0;
                    }
                    if *prog >= 1.0 {
                        tbl.flip_left = 0.0;
                        tbl.flip_right = 1.0;
                        tbl.flip_sweep = None;
                    }
                } else if tbl.book_open > 0.85 {
                    tbl.flip_timer -= dt;
                    if tbl.flip_timer <= 0.0 {
                        let hash = (tbl.pos[0].wrapping_mul(73) ^ tbl.pos[2].wrapping_mul(151))
                            .wrapping_add((self.anim_time * 10.0) as i32);
                        let forward = (hash & 1) == 0;
                        tbl.flip_sweep = Some((0.0, forward));
                        tbl.flip_timer = 2.0 + ((hash.unsigned_abs() % 18) as f32) * 0.1;
                    }
                }
            } else {
                tbl.book_yaw += dt * 0.45;
                tbl.book_open = (tbl.book_open - dt * 2.0).max(0.0);
                tbl.flip_sweep = None;
                tbl.flip_left = 0.0;
                tbl.flip_right = 1.0;
            }
        }

        // Step Bell damped sinusoidal ring & Conduit orbital spin
        for bell in self.bells.values_mut() {
            if bell.ring_time > 0.0 {
                bell.ring_time = (bell.ring_time - dt).max(0.0);
            }
        }
        for cond in self.conduits.values_mut() {
            cond.spin_phase += dt * if cond.active { 2.2 } else { 0.6 };
        }

        // Ambient particles at ~6 Hz so particle budget stays lean
        self.anim_time += dt;
        const PISTON_DURATION_SECS: f32 = 0.10; // Vanilla 2 ticks
        for p in &mut self.moving_pistons {
            p.progress += dt;
        }
        self.moving_pistons
            .retain(|p| p.progress < PISTON_DURATION_SECS);
        for sp in self.spawners.values_mut() {
            let speed = if sp.is_trial { 4.8 } else { 3.2 };
            sp.spin_phase += dt * speed;
        }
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
                let p = Vec3::new(
                    tbl.pos[0] as f32 + 0.5,
                    tbl.pos[1] as f32 + 1.15,
                    tbl.pos[2] as f32 + 0.5,
                );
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
            self.chests.len()
                + self.enchanting_tables.len()
                + self.signs.len()
                + self.banners.len(),
        );
        for c in self.chests.values() {
            // Vanilla cubic ease-out: `1 - (1 - t)^3`
            let inv = 1.0 - c.open_progress;
            let eased = 1.0 - inv * inv * inv;
            out.push(BlockEntityRenderInfo::ChestLid {
                pos: c.pos,
                yaw: c.yaw,
                lid_angle_rad: eased * std::f32::consts::FRAC_PI_2,
                variant: c.variant,
                join: c.join,
                is_copper: c.is_copper,
            });
        }
        for b in self.beds.values() {
            out.push(BlockEntityRenderInfo::Bed {
                pos: b.pos,
                facing: b.facing,
                part: b.part,
                color: b.color,
            });
        }
        for sb in self.shulker_boxes.values() {
            let inv = 1.0 - sb.open_progress;
            let eased = 1.0 - inv * inv * inv;
            out.push(BlockEntityRenderInfo::ShulkerBox {
                pos: sb.pos,
                facing: sb.facing,
                color: sb.color,
                open_progress: eased,
            });
        }
        for t in self.enchanting_tables.values() {
            out.push(BlockEntityRenderInfo::EnchantingBook {
                pos: t.pos,
                book_yaw: t.book_yaw,
                book_open: t.book_open,
                bob_y: t.bob_phase.sin() * 0.06,
                flip_left: t.flip_left,
                flip_right: t.flip_right,
            });
        }
        for s in self.signs.values() {
            out.push(BlockEntityRenderInfo::SignPost {
                pos: s.pos,
                yaw: s.yaw,
                wood: s.wood,
                kind: s.kind,
                front_text: s.front_text.clone(),
                back_text: s.back_text.clone(),
            });
        }
        for b in self.banners.values() {
            let sway_angle = 0.025
                + (self.anim_time * 1.8 + b.pos[0] as f32 * 0.6 + b.pos[2] as f32 * 0.4).cos()
                    * 0.05;
            out.push(BlockEntityRenderInfo::Banner {
                pos: b.pos,
                yaw: b.yaw,
                color: b.color,
                is_wall: b.is_wall,
                sway_angle,
                patterns: b.patterns.clone(),
                composite_atlas_key: b.composite_key.clone(),
            });
        }
        for bell in self.bells.values() {
            let swing_angle = if bell.ring_time > 0.0 {
                let elapsed = (2.5 - bell.ring_time).max(0.0);
                bell.ring_dir * (-elapsed * 2.2).exp() * (elapsed * 18.0).sin() * 0.52
            } else {
                0.0
            };
            out.push(BlockEntityRenderInfo::Bell {
                pos: bell.pos,
                yaw: bell.yaw,
                swing_angle,
            });
        }
        for (&bpos, b) in &self.beacons {
            out.push(BlockEntityRenderInfo::Beacon {
                pos: bpos,
                active: b.level > 0,
                sky_clear: b.sky_clear,
                beam_color: b.beam_color,
                anim_time: self.anim_time,
            });
        }
        for c in self.conduits.values() {
            out.push(BlockEntityRenderInfo::Conduit {
                pos: c.pos,
                active: c.active,
                spin_phase: c.spin_phase,
            });
        }
        for h in self.heads.values() {
            out.push(BlockEntityRenderInfo::Head {
                pos: h.pos,
                kind: h.kind,
                yaw: h.yaw,
                is_wall: h.is_wall,
            });
        }
        for pot in self.decorated_pots.values() {
            out.push(BlockEntityRenderInfo::DecoratedPot {
                pos: pot.pos,
                yaw: pot.yaw,
            });
        }
        for (pos, items) in &self.campfire_display_items {
            out.push(BlockEntityRenderInfo::Campfire {
                pos: *pos,
                items: items.clone(),
            });
        }
        for (pos, cf) in &self.campfires {
            if !self.campfire_display_items.contains_key(pos)
                && cf.slots.iter().any(|s| s.is_some())
            {
                let items = std::array::from_fn(|i| cf.slots[i].map(|s| s.item_id.to_owned()));
                out.push(BlockEntityRenderInfo::Campfire { pos: *pos, items });
            }
        }
        for p in &self.moving_pistons {
            out.push(BlockEntityRenderInfo::MovingPiston {
                pos: p.pos,
                dir: p.dir,
                progress_01: (p.progress / 0.10).clamp(0.0, 1.0),
                extending: p.extending,
                color: p.color,
            });
        }
        for (pos, sp) in &self.spawners {
            out.push(BlockEntityRenderInfo::Spawner {
                pos: *pos,
                entity_id: sp.entity_id.clone(),
                is_trial: sp.is_trial,
                spin_phase: sp.spin_phase,
            });
        }
        out
    }

    /// Chunk bucket key `(chunk_x, chunk_z)` using Euclidean division for negative coordinates.
    #[inline]
    pub fn chunk_key(pos: [i32; 3]) -> (i32, i32) {
        (pos[0].div_euclid(16), pos[2].div_euclid(16))
    }

    /// Maximum render distance (blocks) per block entity category.
    #[inline]
    pub fn block_entity_max_dist(be: &BlockEntityRenderInfo) -> f32 {
        match be {
            BlockEntityRenderInfo::SignPost { .. } => 32.0,
            BlockEntityRenderInfo::Beacon { .. } => 256.0,
            _ => 64.0,
        }
    }

    /// Build a `(chunk_x, chunk_z)` -> block-entity count index for diagnostics & chunk management.
    #[allow(dead_code)]
    pub fn chunk_entity_counts(&self) -> HashMap<(i32, i32), usize> {
        let mut counts: HashMap<(i32, i32), usize> = HashMap::new();
        let mut bump = |p: [i32; 3]| {
            *counts.entry(Self::chunk_key(p)).or_insert(0) += 1;
        };
        for &p in self.chests.keys() {
            bump(p);
        }
        for &p in self.beds.keys() {
            bump(p);
        }
        for &p in self.shulker_boxes.keys() {
            bump(p);
        }
        for &p in self.enchanting_tables.keys() {
            bump(p);
        }
        for &p in self.signs.keys() {
            bump(p);
        }
        for &p in self.banners.keys() {
            bump(p);
        }
        for &p in self.bells.keys() {
            bump(p);
        }
        for &p in self.conduits.keys() {
            bump(p);
        }
        for &p in self.heads.keys() {
            bump(p);
        }
        for &p in self.decorated_pots.keys() {
            bump(p);
        }
        for &p in self.campfires.keys() {
            bump(p);
        }
        for &p in self.campfire_display_items.keys() {
            bump(p);
        }
        for &p in self.spawners.keys() {
            bump(p);
        }
        for &p in self.hoppers.keys() {
            bump(p);
        }
        for &p in self.beacons.keys() {
            bump(p);
        }
        for &p in self.furnaces.keys() {
            bump(p);
        }
        counts
    }

    /// F34: Clear every block entity, active interaction reference, and transient composite/drop queue
    /// (used on dimension switch, reconfiguration, server transfer, and disconnect).
    pub fn clear(&mut self) {
        self.chests.clear();
        self.beds.clear();
        self.shulker_boxes.clear();
        self.enchanting_tables.clear();
        self.signs.clear();
        self.banners.clear();
        self.pending_banner_composites.clear();
        self.queued_banner_signatures.clear();
        self.bells.clear();
        self.conduits.clear();
        self.heads.clear();
        self.decorated_pots.clear();
        self.campfires.clear();
        self.campfire_display_items.clear();
        self.moving_pistons.clear();
        self.spawners.clear();
        self.hoppers.clear();
        self.beacons.clear();
        self.active_beacon_pos = None;
        self.furnaces.clear();
        self.active_furnace_pos = None;
        self.respawn_anchors.clear();
        self.command_blocks.clear();
        self.structure_blocks.clear();
        self.lightning_rods.clear();
        self.torches.clear();
        self.lit_furnaces.clear();
        self.completed_campfire_drops.clear();
        self.hopper_transfer_ready.clear();
        self.particle_accum = 0.0;
    }

    fn total_tracked_count(&self) -> usize {
        self.chests.len()
            + self.beds.len()
            + self.shulker_boxes.len()
            + self.enchanting_tables.len()
            + self.signs.len()
            + self.banners.len()
            + self.bells.len()
            + self.conduits.len()
            + self.heads.len()
            + self.decorated_pots.len()
            + self.campfires.len()
            + self.campfire_display_items.len()
            + self.spawners.len()
            + self.hoppers.len()
            + self.beacons.len()
            + self.furnaces.len()
            + self.moving_pistons.len()
            + self.respawn_anchors.len()
            + self.command_blocks.len()
            + self.structure_blocks.len()
            + self.lightning_rods.len()
            + self.torches.len()
            + self.lit_furnaces.len()
    }

    fn unload_matching(&mut self, in_target: impl Fn(&[i32; 3]) -> bool) -> usize {
        let before = self.total_tracked_count();

        self.chests.retain(|p, _| !in_target(p));
        self.beds.retain(|p, _| !in_target(p));
        self.shulker_boxes.retain(|p, _| !in_target(p));
        self.enchanting_tables.retain(|p, _| !in_target(p));
        self.signs.retain(|p, _| !in_target(p));
        self.banners.retain(|p, _| !in_target(p));
        self.bells.retain(|p, _| !in_target(p));
        self.conduits.retain(|p, _| !in_target(p));
        self.heads.retain(|p, _| !in_target(p));
        self.decorated_pots.retain(|p, _| !in_target(p));
        self.campfires.retain(|p, _| !in_target(p));
        self.campfire_display_items.retain(|p, _| !in_target(p));
        self.spawners.retain(|p, _| !in_target(p));
        self.hoppers.retain(|p, _| !in_target(p));
        self.beacons.retain(|p, _| !in_target(p));
        self.furnaces.retain(|p, _| !in_target(p));
        self.moving_pistons.retain(|m| !in_target(&m.pos));
        self.respawn_anchors.retain(|p, _| !in_target(p));
        self.command_blocks.retain(|p, _| !in_target(p));
        self.structure_blocks.retain(|p, _| !in_target(p));
        self.lightning_rods.retain(|p| !in_target(p));
        self.torches.retain(|p| !in_target(p));
        self.lit_furnaces.retain(|p| !in_target(p));
        self.completed_campfire_drops.retain(|(p, _)| !in_target(p));
        self.hopper_transfer_ready.retain(|p| !in_target(p));
        if self.active_beacon_pos.as_ref().is_some_and(&in_target) {
            self.active_beacon_pos = None;
        }
        if self.active_furnace_pos.as_ref().is_some_and(&in_target) {
            self.active_furnace_pos = None;
        }

        let after = self.total_tracked_count();
        before.saturating_sub(after)
    }

    /// Synchronously unload every block entity residing inside chunk `(chunk_x, chunk_z)`
    /// when the server sends `UnloadChunk` or the column drops out of render distance.
    pub fn unload_chunk(&mut self, chunk_x: i32, chunk_z: i32) -> usize {
        self.unload_matching(|p| Self::chunk_key(*p) == (chunk_x, chunk_z))
    }

    /// F34: Single-pass batch reclamation for multiple unloaded chunk columns.
    pub fn unload_chunks(&mut self, cols: &std::collections::HashSet<(i32, i32)>) -> usize {
        if cols.is_empty() {
            return 0;
        }
        self.unload_matching(|p| cols.contains(&Self::chunk_key(*p)))
    }

    /// Distance- and frustum-culled block entity snapshots for large bases:
    /// - Chests / Beds / Shulker Boxes / etc.: `<= 64` blocks
    /// - Signs: `<= 32` blocks
    /// - Beacons (including tall sky beam): `<= 256` blocks
    pub fn render_infos_culled(
        &self,
        cam_pos: [f32; 3],
        frustum: Option<&rc_mesh::frustum::FrustumPlanes>,
    ) -> Vec<BlockEntityRenderInfo> {
        let mut out = self.render_infos();
        out.retain(|be| {
            let pos = be.block_pos();
            let bp = [
                pos[0] as f32 + 0.5,
                pos[1] as f32 + 0.5,
                pos[2] as f32 + 0.5,
            ];
            let max_d = Self::block_entity_max_dist(be);
            let dx = bp[0] - cam_pos[0];
            let dy = bp[1] - cam_pos[1];
            let dz = bp[2] - cam_pos[2];
            if dx * dx + dy * dy + dz * dz > max_d * max_d {
                return false;
            }
            if let Some(f) = frustum {
                let visible = match be {
                    BlockEntityRenderInfo::Beacon { active: true, .. } => {
                        let min = [bp[0] - 0.5, bp[1] - 0.5, bp[2] - 0.5];
                        let max = [bp[0] + 0.5, bp[1] + 1024.0, bp[2] + 0.5];
                        f.intersects_aabb(min, max)
                    }
                    BlockEntityRenderInfo::Banner { .. }
                    | BlockEntityRenderInfo::ChestLid { .. } => f.intersects_sphere(bp, 2.2),
                    _ => f.intersects_sphere(bp, 1.5),
                };
                if !visible {
                    return false;
                }
            }
            true
        });
        out
    }

    /// Check if the player is looking at a registered sign to show its readable text.
    pub fn sign_text_at(&self, pos: [i32; 3]) -> Option<&[String; 4]> {
        self.signs.get(&pos).map(|s| &s.front_text.lines)
    }
}

#[derive(Copy, Clone, Debug, Default)]
pub struct HopperState {
    pub cooldown_secs: f32,
}

impl HopperState {
    pub const TRANSFER_COOLDOWN_SECS: f32 = 0.4;

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

impl Default for BlockEntityStore {
    fn default() -> Self {
        Self::new()
    }
}
