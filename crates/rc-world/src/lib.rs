//! Data-oriented Minecraft world representation.
//!
//! No per-block heap objects or OOP inheritance: every 16x16x16 chunk section
//! stores compact numeric `BlockStateId` indices in a flat paletted container.

#[cfg(feature = "offline-sandbox")]
pub mod anvil;
pub mod json;
pub mod vanilla_blocks;
pub use vanilla_blocks::{
    Aabb, BlockDigSpec, DigToolKind, SmallBoxes, block_dig_spec, query_block_collision_boxes,
};
pub mod dimension;
pub mod light;
pub use light::{CompactLightSection, CompactNibbleArray, LightMap, PackedLight};
#[cfg(feature = "offline-sandbox")]
pub mod redstone;
#[cfg(feature = "offline-sandbox")]
pub mod save;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

pub const SECTION_SIZE: usize = 16;
pub const SECTION_VOLUME: usize = SECTION_SIZE * SECTION_SIZE * SECTION_SIZE;

/// Compact numeric block state ID mapped by the data-driven registry.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub struct BlockStateId(pub u32);

/// Single Source of Truth for all bootstrap vanilla block IDs (0..=43).
/// Re-exported by `rc-data::blocks` so world, meshing, data, and UI can never drift.
pub mod blocks {
    use super::BlockStateId;

    pub const AIR: BlockStateId = BlockStateId(0);
    pub const STONE: BlockStateId = BlockStateId(1);
    pub const DIRT: BlockStateId = BlockStateId(2);
    pub const GRASS: BlockStateId = BlockStateId(3);
    pub const SAND: BlockStateId = BlockStateId(4);
    pub const OAK_LOG: BlockStateId = BlockStateId(5);
    pub const OAK_LEAVES: BlockStateId = BlockStateId(6);
    pub const WATER: BlockStateId = BlockStateId(7);
    pub const OAK_PLANKS: BlockStateId = BlockStateId(8);
    pub const COBBLESTONE: BlockStateId = BlockStateId(9);
    pub const GLASS: BlockStateId = BlockStateId(10);
    pub const BEDROCK: BlockStateId = BlockStateId(11);
    pub const COAL_ORE: BlockStateId = BlockStateId(12);
    pub const IRON_ORE: BlockStateId = BlockStateId(13);
    pub const GOLD_ORE: BlockStateId = BlockStateId(14);
    pub const DIAMOND_ORE: BlockStateId = BlockStateId(15);
    pub const BRICKS: BlockStateId = BlockStateId(16);
    pub const CRAFTING_TABLE: BlockStateId = BlockStateId(17);
    pub const TORCH: BlockStateId = BlockStateId(18);
    pub const FURNACE: BlockStateId = BlockStateId(19);
    pub const CHEST: BlockStateId = BlockStateId(20);
    pub const GLOWSTONE: BlockStateId = BlockStateId(21);
    pub const OAK_SLAB: BlockStateId = BlockStateId(22);
    pub const TALL_GRASS: BlockStateId = BlockStateId(23);
    pub const POPPY: BlockStateId = BlockStateId(24);
    pub const REDSTONE_TORCH: BlockStateId = BlockStateId(25);
    pub const REDSTONE_WIRE: BlockStateId = BlockStateId(26);
    pub const REDSTONE_LAMP_OFF: BlockStateId = BlockStateId(27);
    pub const REDSTONE_LAMP_ON: BlockStateId = BlockStateId(28);
    pub const LEVER_OFF: BlockStateId = BlockStateId(29);
    pub const LEVER_ON: BlockStateId = BlockStateId(30);
    pub const RED_BED: BlockStateId = BlockStateId(31);
    pub const OAK_DOOR_CLOSED: BlockStateId = BlockStateId(32);
    pub const OAK_DOOR_OPEN: BlockStateId = BlockStateId(33);
    pub const OBSIDIAN: BlockStateId = BlockStateId(34);
    pub const NETHER_PORTAL: BlockStateId = BlockStateId(35);
    pub const NETHERRACK: BlockStateId = BlockStateId(36);
    pub const SOUL_SAND: BlockStateId = BlockStateId(37);
    pub const ENCHANTING_TABLE: BlockStateId = BlockStateId(38);
    pub const REDSTONE_REPEATER_OFF: BlockStateId = BlockStateId(39);
    pub const REDSTONE_REPEATER_ON: BlockStateId = BlockStateId(40);
    pub const PISTON_OFF: BlockStateId = BlockStateId(41);
    pub const PISTON_EXTENDED: BlockStateId = BlockStateId(42);
    pub const END_STONE: BlockStateId = BlockStateId(43);
}

impl BlockStateId {
    pub const AIR: Self = Self(0);
}

/// Geometry shape used by `rc-mesh` for non-cubic vanilla blocks.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum BlockShape {
    #[default]
    FullCube,
    Empty,
    CrossPlant,
    SlabBottom,
    SlabTop,
    Torch,
    Stair,
    Door,
    Bed,
    RedstoneWire,
    Fence,
    WallShelf,
    Portal,
    /// Compact centered 6/16 x 9/16 x 6/16 3D prism (lantern, flower_pot, candle, skull, heavy_core).
    Lantern,
    /// Thin centered 2/16 vertical pane (glass_pane, iron_bars, copper_bars, chain, ladder).
    Pane,
}

/// Biome/material tint flag packed into `PackedVertex::word1`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
#[repr(u8)]
pub enum BlockTint {
    #[default]
    None = 0,
    Grass = 1,
    Foliage = 2,
    Water = 3,
}

/// Exact Vanilla 26.4.1 per-vertex tint source baked into `PackedVertex.word3` by `rc-mesh`.
/// Preserves fixed-color leaves (`birch_leaves` `#80A755`, `spruce_leaves` `#619961`), dry foliage
/// (`leaf_litter`), and untinted leaves (`cherry_leaves`, `pale_oak_leaves`).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum BiomeTintSource {
    #[default]
    None,
    Grass,
    Foliage,
    DryFoliage,
    Water,
    /// Fixed Vanilla constant sRGB `0xRRGGBB` (e.g. `birch_leaves` = `0x80A755`, `spruce_leaves` = `0x619961`).
    FixedSrgb(u32),
}

/// Anchor-aware shader-pack mode vertex wind animation class (strictly inactive in pure Vanilla mode).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum WindSway {
    /// Static solid/structural block (logs, planks, stone, glass, chests, standing lanterns, etc.).
    #[default]
    None,
    /// Ground-rooted flora, crops, seagrass, lower tall plants, and fire:
    /// root vertices (`local_y <= 0.15`) have strictly zero displacement; top vertices sway.
    GroundRooted,
    /// Upper half of 2-block tall plants (`half=upper`): bottom matches lower-half top phase seamlessly,
    /// upper vertices bend further smoothly.
    TallUpper,
    /// Ceiling-anchored hanging flora & hanging lanterns (`weeping_vines`, `cave_vines`,
    /// `pale_hanging_moss`, `hanging_roots`, `vine`, `lantern[hanging=true]`):
    /// top anchor (`local_y >= 0.85`) is stationary while lower tip sways gently.
    Hanging,
    /// Tree leaves (`*_leaves`): high-frequency, small-amplitude branch flutter, scaling 1.8x in storms.
    Leaves,
    /// Floating lily pads (`lily_pad`): gentle vertical bob matching shader-pack mode water ripples.
    LilyPad,
}

/// Precomputed linear-RGB biome tints for a single Vanilla biome network ID.
#[derive(Copy, Clone, Debug)]
pub struct BiomeTintEntry {
    pub grass_rgb: [f32; 3],
    pub foliage_rgb: [f32; 3],
    pub dry_foliage_rgb: [f32; 3],
    pub water_rgb: [f32; 3],
    /// True for `swamp` / `mangrove_swamp` to apply Vanilla's per-coordinate two-tone grass noise.
    pub is_swamp_grass: bool,
}

impl Default for BiomeTintEntry {
    fn default() -> Self {
        // Plains defaults in linear RGB
        Self {
            grass_rgb: [0.283, 0.511, 0.100],
            foliage_rgb: [0.175, 0.440, 0.050],
            dry_foliage_rgb: [0.230, 0.145, 0.068],
            water_rgb: [0.050, 0.181, 0.776],
            is_swamp_grass: false,
        }
    }
}

/// Shared read-only biome tint lookup table mounted on `BlockRegistry` for lock-free per-vertex meshing.
#[derive(Clone, Debug)]
pub struct BiomeTintPalette {
    /// Indexed by biome network ID (`0..entries.len()`).
    pub entries: Vec<BiomeTintEntry>,
    /// Fallback entry when a biome ID is out of range.
    pub default_entry: BiomeTintEntry,
    /// Cross-chunk biome blend radius in blocks (`0` = off, `1` = 3x3, `2` = 5x5, `3` = 7x7).
    pub blend_radius: u8,
    /// Precomputed linear RGB for swamp warm grass patch (`0x6A7039`).
    pub swamp_warm_grass: [f32; 3],
    /// Precomputed linear RGB for swamp cool grass patch (`0x4C763C`).
    pub swamp_cool_grass: [f32; 3],
}

impl BiomeTintPalette {
    #[inline]
    pub fn get(&self, biome_id: u16) -> &BiomeTintEntry {
        self.entries
            .get(biome_id as usize)
            .unwrap_or(&self.default_entry)
    }
}

/// Static block properties loaded from Mojang registries (or bootstrap table).
#[derive(Clone, Debug)]
pub struct BlockProps {
    pub name: Cow<'static, str>,
    pub opaque: bool,
    pub solid: bool,
    pub is_water: bool,
    /// True for `waterlogged=true` states and inherently submerged aquatic flora
    /// (`seagrass`, `tall_seagrass`, `kelp`, `kelp_plant`, `bubble_column`).
    pub is_waterlogged: bool,
    /// Vanilla fluid level (`Some(0..=15)` for `water`/`lava`/`bubble_column`, `None` otherwise).
    /// `0` = full source, `1..=7` = flowing height, `8..=15` = falling waterfall column.
    pub fluid_level: Option<u8>,
    pub is_translucent: bool,
    pub is_portal: bool,
    pub shape: BlockShape,
    pub tint: BlockTint,
    /// Per-vertex biome/fixed tint source baked into `PackedVertex.word3`.
    pub tint_source: BiomeTintSource,
    /// Anchor-aware shader-pack mode vertex wind animation class (W19).
    pub wind_sway: WindSway,
    /// Orientation bitfield: bits 0..2 = facing (0=N, 1=S, 2=E, 3=W), bit 2 = top/upper half.
    pub facing: u8,
    /// Canonical block ID (e.g. `REDSTONE_LAMP_ON -> REDSTONE_LAMP_OFF`) used by Pick Block & drops.
    pub canonical_state: BlockStateId,
    /// Block ID index for diagnostics and legacy fallback (`0..=43`).
    pub texture_id: u16,
    /// Declarative Mojang atlas texture keys per face: `[+X, -X, +Y, -Y, +Z, -Z]`.
    pub face_texture_keys: Option<[&'static str; 6]>,
    /// Resolved direct atlas tile indices per face: `[+X, -X, +Y, -Y, +Z, -Z]`.
    pub face_tiles: Option<[u16; 6]>,
    /// Vanilla point-light emission level (`0..=15`, e.g. Torch=14, Glowstone=15).
    pub light_emission: u8,
    /// Raw Mojang state properties string (`"facing=north,half=top,open=true"`) for JSON blockstate resolution.
    pub state_properties: Option<Box<str>>,
}

impl BlockProps {
    fn bootstrap(id: BlockStateId, name: &'static str, opaque: bool, solid: bool) -> Self {
        Self {
            name: Cow::Borrowed(name),
            opaque,
            solid,
            is_water: false,
            is_waterlogged: false,
            fluid_level: None,
            is_translucent: matches!(id, blocks::WATER | blocks::NETHER_PORTAL),
            is_portal: false,
            shape: BlockShape::FullCube,
            tint: BlockTint::None,
            tint_source: BiomeTintSource::None,
            wind_sway: WindSway::None,
            facing: 0,
            canonical_state: id,
            texture_id: id.0 as u16,
            face_texture_keys: None,
            face_tiles: None,
            light_emission: 0,
            state_properties: None,
        }
    }

    fn tex_all(mut self, key: &'static str) -> Self {
        self.face_texture_keys = Some([key; 6]);
        self
    }

    fn tex_top_side_bottom(
        mut self,
        top: &'static str,
        side: &'static str,
        bottom: &'static str,
    ) -> Self {
        self.face_texture_keys = Some([side, side, top, bottom, side, side]);
        self
    }

    fn tex_front_top_side_bottom(
        mut self,
        front: &'static str,
        top: &'static str,
        side: &'static str,
        bottom: &'static str,
    ) -> Self {
        // Face order: [+X, -X, +Y, -Y, +Z, -Z]; front on -Z (index 5) and +Z (index 4) match vanilla furnace/table
        self.face_texture_keys = Some([side, side, top, bottom, front, side]);
        self
    }

    fn with_shape(mut self, shape: BlockShape) -> Self {
        self.shape = shape;
        self
    }

    fn with_tint(mut self, tint: BlockTint) -> Self {
        self.tint = tint;
        self.tint_source = match tint {
            BlockTint::None => BiomeTintSource::None,
            BlockTint::Grass => BiomeTintSource::Grass,
            BlockTint::Foliage => BiomeTintSource::Foliage,
            BlockTint::Water => BiomeTintSource::Water,
        };
        self
    }

    fn with_light(mut self, emission: u8) -> Self {
        self.light_emission = emission;
        self
    }

    fn with_canonical(mut self, canonical: BlockStateId) -> Self {
        self.canonical_state = canonical;
        self
    }

    /// Resolve `(texture_id, is_direct_atlas_tile)` for face index `0..=5`.
    #[inline]
    pub fn tile_for_face(&self, face_idx: usize) -> (u16, bool) {
        if let Some(tiles) = self.face_tiles {
            (tiles[face_idx.min(5)], true)
        } else {
            (self.texture_id, false)
        }
    }

    /// Still fluid texture (`block/water_still` or `block/lava_still`, stored in face +Y).
    #[inline]
    pub fn fluid_still_tile(&self) -> (u16, bool) {
        self.tile_for_face(2)
    }

    /// Flowing fluid texture (`block/water_flow` or `block/lava_flow`, stored in side face +X).
    #[inline]
    pub fn fluid_flow_tile(&self) -> (u16, bool) {
        self.tile_for_face(0)
    }
}

/// Compact pre-baked JSON model quad in block-local `[0..1]^3` space with resolved atlas `tile_id`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PrebakedModelQuad {
    pub corners: [[f32; 3]; 4],
    pub normal: [f32; 3],
    pub uvs: [[f32; 2]; 4],
    /// Direct atlas tile index in `VanillaAtlas`.
    pub tile_id: u16,
    /// Mapped neighbor cullface (`0=Down, 1=Up, 2=North, 3=South, 4=West, 5=East`), or `None`.
    pub cullface: Option<u8>,
    /// Optional Mojang `"tintindex"` (`Some(i)` = apply `props.tint`, `None` = untinted).
    pub tint_index: Option<i32>,
    /// Model-level `"ambientocclusion"` setting (`false` forces AO=3).
    pub ambient_occlusion: bool,
}

/// Pre-compiled per-`BlockStateId` model entry supporting single models, weighted random variants,
/// and merged `multipart` static geometry.
#[derive(Clone, Debug)]
pub enum CompiledStateModel {
    Single(Arc<[PrebakedModelQuad]>),
    Weighted(Arc<[(u32, Arc<[PrebakedModelQuad]>)]>),
}

/// O(1) read-only `BlockStateId -> CompiledStateModel` cache shared lock-free across `PriorityMeshPool` workers.
#[derive(Clone, Debug, Default)]
pub struct CompiledBlockModelTable {
    entries: Vec<Option<CompiledStateModel>>,
    compiled_count: usize,
}

impl CompiledBlockModelTable {
    pub fn new(entries: Vec<Option<CompiledStateModel>>) -> Self {
        let compiled_count = entries.iter().filter(|e| e.is_some()).count();
        Self {
            entries,
            compiled_count,
        }
    }

    #[inline]
    pub fn get(&self, id: BlockStateId) -> Option<&CompiledStateModel> {
        self.entries.get(id.0 as usize).and_then(Option::as_ref)
    }

    /// Deterministically select pre-baked local `[0..1]^3` quads for `id` at world `(wx, wy, wz)`.
    #[inline]
    pub fn select_quads(
        &self,
        id: BlockStateId,
        wx: i32,
        wy: i32,
        wz: i32,
    ) -> Option<&[PrebakedModelQuad]> {
        match self.get(id)? {
            CompiledStateModel::Single(quads) => Some(quads.as_ref()),
            CompiledStateModel::Weighted(variants) => {
                if variants.is_empty() {
                    return None;
                }
                if variants.len() == 1 {
                    return Some(variants[0].1.as_ref());
                }
                let total_weight: u64 = variants.iter().map(|(w, _)| (*w).max(1) as u64).sum();
                let mut h = (wx as i64).wrapping_mul(3_129_871)
                    ^ ((wz as i64).wrapping_mul(116_129_781))
                    ^ (wy as i64);
                h = h
                    .wrapping_mul(h)
                    .wrapping_mul(42_317_861)
                    .wrapping_add(h.wrapping_mul(11));
                let mut u = (h as u64) >> 16;
                u ^= u >> 30;
                u = u.wrapping_mul(0xbf58_476d_1ce4_e5b9);
                u ^= u >> 27;
                u = u.wrapping_mul(0x94d0_49bb_1331_11eb);
                let mut pick = (u ^ (u >> 31)) % total_weight.max(1);
                for (w, quads) in variants.iter() {
                    let wt = (*w).max(1) as u64;
                    if pick < wt {
                        return Some(quads.as_ref());
                    }
                    pick -= wt;
                }
                Some(variants[0].1.as_ref())
            }
        }
    }

    #[inline]
    pub fn compiled_count(&self) -> usize {
        self.compiled_count
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.compiled_count == 0
    }
}

#[derive(Clone)]
pub struct BlockRegistry {
    props: Vec<BlockProps>,
    /// True when `props` is indexed directly by official Mojang protocol `state_id`.
    protocol_indexed: bool,
    /// Pre-compiled JSON blockstate/model quad table indexed by `BlockStateId` (lock-free `Arc`).
    compiled_models: Option<Arc<CompiledBlockModelTable>>,
    /// Cached canonical `minecraft:water[level=0]` state ID for waterlogged fluid shell rendering.
    water_state_id: BlockStateId,
    /// Optional `block/water_overlay` atlas tile used for water side walls pressed against glass.
    water_overlay_tile: Option<u16>,
    /// Shared read-only biome tint palette for per-vertex cross-chunk biome blending in `rc-mesh`.
    biome_palette: Option<Arc<BiomeTintPalette>>,
}

impl BlockRegistry {
    pub fn bootstrap_vanilla_subset() -> Self {
        use blocks::*;
        let mut water = BlockProps::bootstrap(WATER, "minecraft:water", false, false)
            .with_tint(BlockTint::Water)
            .tex_top_side_bottom("block/water_still", "block/water_flow", "block/water_still");
        water.is_water = true;
        water.fluid_level = Some(0);

        let mut portal =
            BlockProps::bootstrap(NETHER_PORTAL, "minecraft:nether_portal", false, false)
                .with_shape(BlockShape::Portal)
                .with_light(11)
                .tex_all("block/nether_portal");
        portal.is_portal = true;

        let props = vec![
            BlockProps::bootstrap(AIR, "minecraft:air", false, false),
            BlockProps::bootstrap(STONE, "minecraft:stone", true, true).tex_all("block/stone"),
            BlockProps::bootstrap(DIRT, "minecraft:dirt", true, true).tex_all("block/dirt"),
            BlockProps::bootstrap(GRASS, "minecraft:grass_block", true, true)
                .with_tint(BlockTint::Grass)
                .tex_top_side_bottom(
                    "block/grass_block_top",
                    "block/grass_block_side",
                    "block/dirt",
                ),
            BlockProps::bootstrap(SAND, "minecraft:sand", true, true).tex_all("block/sand"),
            BlockProps::bootstrap(OAK_LOG, "minecraft:oak_log", true, true).tex_top_side_bottom(
                "block/oak_log_top",
                "block/oak_log",
                "block/oak_log_top",
            ),
            {
                let mut p = BlockProps::bootstrap(OAK_LEAVES, "minecraft:oak_leaves", false, true)
                    .with_tint(BlockTint::Foliage)
                    .tex_all("block/oak_leaves");
                p.wind_sway = WindSway::Leaves;
                p
            },
            water,
            BlockProps::bootstrap(OAK_PLANKS, "minecraft:oak_planks", true, true)
                .tex_all("block/oak_planks"),
            BlockProps::bootstrap(COBBLESTONE, "minecraft:cobblestone", true, true)
                .tex_all("block/cobblestone"),
            BlockProps::bootstrap(GLASS, "minecraft:glass", false, true).tex_all("block/glass"),
            BlockProps::bootstrap(BEDROCK, "minecraft:bedrock", true, true)
                .tex_all("block/bedrock"),
            BlockProps::bootstrap(COAL_ORE, "minecraft:coal_ore", true, true)
                .tex_all("block/coal_ore"),
            BlockProps::bootstrap(IRON_ORE, "minecraft:iron_ore", true, true)
                .tex_all("block/iron_ore"),
            BlockProps::bootstrap(GOLD_ORE, "minecraft:gold_ore", true, true)
                .tex_all("block/gold_ore"),
            BlockProps::bootstrap(DIAMOND_ORE, "minecraft:diamond_ore", true, true)
                .tex_all("block/diamond_ore"),
            BlockProps::bootstrap(BRICKS, "minecraft:bricks", true, true).tex_all("block/bricks"),
            BlockProps::bootstrap(CRAFTING_TABLE, "minecraft:crafting_table", true, true)
                .tex_front_top_side_bottom(
                    "block/crafting_table_front",
                    "block/crafting_table_top",
                    "block/crafting_table_side",
                    "block/oak_planks",
                ),
            BlockProps::bootstrap(TORCH, "minecraft:torch", false, false)
                .with_shape(BlockShape::Torch)
                .with_light(14)
                .tex_all("block/torch"),
            BlockProps::bootstrap(FURNACE, "minecraft:furnace", true, true)
                .with_light(10)
                .tex_front_top_side_bottom(
                    "block/furnace_front",
                    "block/furnace_top",
                    "block/furnace_side",
                    "block/furnace_top",
                ),
            BlockProps::bootstrap(CHEST, "minecraft:chest", false, true).tex_front_top_side_bottom(
                "entity/chest_front",
                "entity/chest_top",
                "entity/chest_side",
                "entity/chest_top",
            ),
            BlockProps::bootstrap(GLOWSTONE, "minecraft:glowstone", true, true)
                .with_light(15)
                .tex_all("block/glowstone"),
            BlockProps::bootstrap(OAK_SLAB, "minecraft:oak_slab", false, true)
                .with_shape(BlockShape::SlabBottom)
                .tex_all("block/oak_planks"),
            {
                let mut p =
                    BlockProps::bootstrap(TALL_GRASS, "minecraft:short_grass", false, false)
                        .with_shape(BlockShape::CrossPlant)
                        .with_tint(BlockTint::Grass)
                        .tex_all("block/short_grass");
                p.wind_sway = WindSway::GroundRooted;
                p
            },
            BlockProps::bootstrap(POPPY, "minecraft:poppy", false, false)
                .with_shape(BlockShape::CrossPlant)
                .tex_all("block/poppy"),
            BlockProps::bootstrap(REDSTONE_TORCH, "minecraft:redstone_torch", false, false)
                .with_shape(BlockShape::Torch)
                .with_light(7)
                .tex_all("block/redstone_torch"),
            BlockProps::bootstrap(REDSTONE_WIRE, "minecraft:redstone_wire", false, false)
                .with_shape(BlockShape::RedstoneWire)
                .tex_all("block/red_wool"),
            BlockProps::bootstrap(REDSTONE_LAMP_OFF, "minecraft:redstone_lamp", true, true)
                .tex_all("block/redstone_lamp"),
            BlockProps::bootstrap(REDSTONE_LAMP_ON, "minecraft:redstone_lamp_lit", true, true)
                .with_light(15)
                .with_canonical(REDSTONE_LAMP_OFF)
                .tex_all("block/redstone_lamp_on"),
            BlockProps::bootstrap(LEVER_OFF, "minecraft:lever", false, false)
                .with_shape(BlockShape::Torch)
                .tex_all("block/lever"),
            BlockProps::bootstrap(LEVER_ON, "minecraft:lever_on", false, false)
                .with_shape(BlockShape::Torch)
                .with_light(4)
                .with_canonical(LEVER_OFF)
                .tex_all("block/lever"),
            BlockProps::bootstrap(RED_BED, "minecraft:red_bed", false, true)
                .with_shape(BlockShape::Bed)
                .tex_all("block/red_wool"),
            BlockProps::bootstrap(OAK_DOOR_CLOSED, "minecraft:oak_door", false, true)
                .with_shape(BlockShape::Door)
                .tex_all("block/oak_door_top"),
            BlockProps::bootstrap(OAK_DOOR_OPEN, "minecraft:oak_door_open", false, false)
                .with_shape(BlockShape::Door)
                .with_canonical(OAK_DOOR_CLOSED)
                .tex_all("block/oak_door_top"),
            BlockProps::bootstrap(OBSIDIAN, "minecraft:obsidian", true, true)
                .tex_all("block/obsidian"),
            portal,
            BlockProps::bootstrap(NETHERRACK, "minecraft:netherrack", true, true)
                .tex_all("block/netherrack"),
            BlockProps::bootstrap(SOUL_SAND, "minecraft:soul_sand", true, true)
                .tex_all("block/soul_sand"),
            BlockProps::bootstrap(ENCHANTING_TABLE, "minecraft:enchanting_table", false, true)
                .with_shape(BlockShape::SlabBottom)
                .with_light(7)
                .tex_top_side_bottom(
                    "block/enchanting_table_top",
                    "block/enchanting_table_side",
                    "block/enchanting_table_bottom",
                ),
            BlockProps::bootstrap(REDSTONE_REPEATER_OFF, "minecraft:repeater", false, true)
                .with_shape(BlockShape::RedstoneWire)
                .tex_all("block/repeater"),
            BlockProps::bootstrap(REDSTONE_REPEATER_ON, "minecraft:repeater_on", false, true)
                .with_shape(BlockShape::RedstoneWire)
                .with_light(7)
                .with_canonical(REDSTONE_REPEATER_OFF)
                .tex_all("block/repeater_on"),
            BlockProps::bootstrap(PISTON_OFF, "minecraft:piston", true, true).tex_top_side_bottom(
                "block/piston_top",
                "block/piston_side",
                "block/piston_bottom",
            ),
            BlockProps::bootstrap(PISTON_EXTENDED, "minecraft:piston_extended", true, true)
                .with_canonical(PISTON_OFF)
                .tex_top_side_bottom(
                    "block/piston_top_sticky",
                    "block/piston_side",
                    "block/piston_bottom",
                ),
            BlockProps::bootstrap(END_STONE, "minecraft:end_stone", true, true)
                .tex_all("block/end_stone"),
        ];

        Self {
            props,
            protocol_indexed: false,
            compiled_models: None,
            water_state_id: blocks::WATER,
            water_overlay_tile: None,
            biome_palette: None,
        }
    }

    /// Load a complete Mojang `reports/blocks.json` file and bind every block state ID
    /// directly to its real texture tile(s) from the loaded Minecraft JAR atlas.
    ///
    /// Zero external JSON dependency: parses `"minecraft:<name>"` top-level blocks
    /// and every `"id": <num>` entry inside `"states": [...]`.
    #[inline]
    pub fn len(&self) -> usize {
        self.props.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.props.is_empty()
    }

    #[inline]
    pub fn is_protocol_indexed(&self) -> bool {
        self.protocol_indexed
    }

    /// Translate an incoming vanilla server `raw_state_id` into a valid `BlockStateId`
    /// in this registry. When `blocks.json` is loaded, this is a 1-to-1 identity map;
    /// otherwise it uses a curated modern vanilla overworld state-ID fallback table.
    #[inline]
    pub fn map_protocol_state(&self, raw_state_id: u32) -> BlockStateId {
        if self.protocol_indexed {
            if (raw_state_id as usize) < self.props.len() {
                BlockStateId(raw_state_id)
            } else {
                BlockStateId(1)
            }
        } else {
            map_fallback_protocol_state(raw_state_id)
        }
    }

    /// Refine block geometry shapes using data-driven Mojang JSON `elements` (`from`/`to`) bounds.
    /// Upgrades `FullCube` blocks whose official JSON models define non-cubic geometry.
    pub fn apply_model_shape_overrides<F>(&mut self, resolve_shape: F) -> usize
    where
        F: Fn(&str) -> Option<BlockShape>,
    {
        let mut refined = 0usize;
        for prop in &mut self.props {
            if prop.shape != BlockShape::FullCube {
                continue;
            }
            let short = prop.name.strip_prefix("minecraft:").unwrap_or(&prop.name);
            if let Some(new_shape) = resolve_shape(short) {
                if new_shape != BlockShape::FullCube && new_shape != BlockShape::Empty {
                    prop.shape = new_shape;
                    prop.opaque = false;
                    refined += 1;
                }
            }
        }
        refined
    }

    /// Data-driven atlas binding: resolves every block's declarative `face_texture_keys`
    /// directly against the loaded atlas, populating `face_tiles` for 100% of non-air blocks.
    pub fn bind_vanilla_tiles<F>(&mut self, lookup: F)
    where
        F: Fn(&str) -> Option<u32>,
    {
        let resolve_key = |key: &str| -> Option<u16> {
            let fallbacks: &[&str] = match key {
                "block/short_grass" => &["block/short_grass", "block/grass"],
                "block/redstone_lamp_on" => &["block/redstone_lamp_on", "block/glowstone"],
                "block/oak_door_top" => &["block/oak_door_top", "block/oak_planks"],
                "block/crafting_table_front" => {
                    &["block/crafting_table_front", "block/crafting_table_side"]
                }
                "block/furnace_front" => &[
                    "block/furnace_front",
                    "block/furnace_front_on",
                    "block/furnace_side",
                ],
                "entity/chest_top" => &["entity/chest_top", "block/barrel_top", "block/oak_planks"],
                "entity/chest_front" => &[
                    "entity/chest_front",
                    "block/barrel_side",
                    "block/oak_planks",
                ],
                "entity/chest_side" => {
                    &["entity/chest_side", "block/barrel_side", "block/oak_planks"]
                }
                "block/enchanting_table_bottom" => {
                    &["block/enchanting_table_bottom", "block/obsidian"]
                }
                "block/repeater_on" => &[
                    "block/repeater_on",
                    "block/repeater",
                    "block/redstone_torch",
                ],
                "block/piston_top" => {
                    &["block/piston_top", "block/piston_side", "block/oak_planks"]
                }
                "block/piston_top_sticky" => &[
                    "block/piston_top_sticky",
                    "block/piston_top",
                    "block/piston_side",
                ],
                "block/piston_bottom" => &["block/piston_bottom", "block/cobblestone"],
                _ => &[],
            };
            if let Some(t) = lookup(key) {
                if t <= u16::MAX as u32 {
                    return Some(t as u16);
                }
            }
            for &fb in fallbacks {
                if let Some(t) = lookup(fb) {
                    if t <= u16::MAX as u32 {
                        return Some(t as u16);
                    }
                }
            }
            lookup("block/stone")
                .filter(|&t| t <= u16::MAX as u32)
                .map(|t| t as u16)
        };

        for prop in &mut self.props {
            if prop.face_tiles.is_some() {
                continue;
            }
            if let Some(keys) = prop.face_texture_keys {
                let mut tiles = [0u16; 6];
                let mut any_resolved = false;
                for (i, &k) in keys.iter().enumerate() {
                    if let Some(t) = resolve_key(k) {
                        tiles[i] = t;
                        any_resolved = true;
                    }
                }
                if any_resolved {
                    prop.face_tiles = Some(tiles);
                }
            }
        }
    }

    /// Return the canonical placeable/item block state (e.g. `REDSTONE_LAMP_ON -> REDSTONE_LAMP_OFF`).
    #[inline]
    pub fn canonical_state(&self, id: BlockStateId) -> BlockStateId {
        self.get(id).canonical_state
    }

    pub fn get(&self, id: BlockStateId) -> &BlockProps {
        if let Some(p) = self.props.get(id.0 as usize) {
            p
        } else if id.0 == 0 {
            &self.props[0]
        } else {
            // Never silently turn unknown non-air server block states into invisible AIR (void).
            self.props.get(1).unwrap_or(&self.props[0])
        }
    }

    /// Canonical still-water `BlockProps` (`water_still` + `water_flow` + `BlockTint::Water`)
    /// used to render surrounding water volume inside `waterlogged=true` blocks & aquatic plants.
    #[inline]
    pub fn water_props(&self) -> &BlockProps {
        self.get(self.water_state_id)
    }

    #[inline]
    pub fn water_state_id(&self) -> BlockStateId {
        self.water_state_id
    }

    /// Direct atlas tile for `block/water_overlay` (used on water side walls adjacent to glass).
    #[inline]
    pub fn water_overlay_tile(&self) -> Option<u16> {
        self.water_overlay_tile
    }

    /// Mount a shared read-only `BiomeTintPalette` for per-vertex biome blending in `rc-mesh`.
    pub fn set_biome_palette(&mut self, palette: Arc<BiomeTintPalette>) {
        self.biome_palette = Some(palette);
    }

    #[inline]
    pub fn biome_palette(&self) -> Option<&BiomeTintPalette> {
        self.biome_palette.as_deref()
    }

    #[inline]
    pub fn is_opaque(&self, id: BlockStateId) -> bool {
        self.get(id).opaque
    }

    #[inline]
    pub fn is_solid(&self, id: BlockStateId) -> bool {
        self.get(id).solid
    }

    /// Look up the first matching `BlockStateId` by short (`"stone"`) or full (`"minecraft:stone"`) name.
    pub fn find_by_name(&self, name: &str) -> Option<BlockStateId> {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let full = format!("minecraft:{short}");
        for (id, prop) in self.props.iter().enumerate() {
            let bname: &str = prop.name.as_ref();
            if bname == full || bname == short {
                return Some(BlockStateId(id as u32));
            }
        }
        None
    }

    /// Build a fast O(1) short-name -> first `BlockStateId` lookup index for bulk registry sync.
    pub fn build_name_index(&self) -> HashMap<&str, BlockStateId> {
        let mut map = HashMap::with_capacity(1536);
        for (id, prop) in self.props.iter().enumerate() {
            let short = prop
                .name
                .as_ref()
                .strip_prefix("minecraft:")
                .unwrap_or(prop.name.as_ref());
            map.entry(short).or_insert(BlockStateId(id as u32));
        }
        map
    }

    /// Install or hot-swap the pre-compiled JSON block model cache (`Arc` zero-copy across mesh workers).
    #[inline]
    pub fn set_compiled_models(&mut self, table: Arc<CompiledBlockModelTable>) {
        self.compiled_models = if table.is_empty() { None } else { Some(table) };
    }

    /// Access the pre-compiled JSON block model cache, if built.
    #[inline]
    pub fn compiled_models(&self) -> Option<&Arc<CompiledBlockModelTable>> {
        self.compiled_models.as_ref()
    }

    /// O(1) lookup of pre-baked `[0..1]^3` JSON model quads for `id` at world block `(wx, wy, wz)`.
    #[inline]
    pub fn prebaked_quads(
        &self,
        id: BlockStateId,
        wx: i32,
        wy: i32,
        wz: i32,
    ) -> Option<&[PrebakedModelQuad]> {
        self.compiled_models.as_ref()?.select_quads(id, wx, wy, wz)
    }
}

/// Curated fallback mapping for modern Minecraft Java (1.20–26.x) when `blocks.json`
/// has not been provided yet. Maps the most common overworld state IDs cleanly.
#[inline]
fn map_fallback_protocol_state(raw_id: u32) -> BlockStateId {
    use blocks::*;
    match raw_id {
        0 => AIR,
        1..=7 => STONE,        // stone / granite / diorite / andesite
        8 | 9 => GRASS,        // grass_block
        10..=12 => DIRT,       // dirt / coarse_dirt / podzol
        14 => COBBLESTONE,     // cobblestone
        15..=22 => OAK_PLANKS, // planks
        79 => BEDROCK,         // bedrock
        80..=95 => WATER,      // water
        112..=114 => SAND,     // sand / red_sand / gravel
        115..=125 => COAL_ORE, // ores
        126..=155 => OAK_LOG,  // logs
        250..=450 => OAK_LEAVES,
        451..=470 => GLASS,
        _ => STONE, // Neutral stone fallback for unknown multiplayer states
    }
}

/// Chunk section coordinate `(cx, sy, cz)` where each unit is 16 blocks.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct SectionPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl SectionPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
}

/// Adaptive bit-packed 16x16x16 section block storage (zero external dependencies).
///
/// Automatically scales memory footprint with section palette diversity:
/// - `Uniform`: 0 heap allocation (single `BlockStateId`)
/// - `Bits4`: `<= 16` distinct states -> `2 KiB` (`[u64; 256]`, 16 nibbles/word)
/// - `Bits8`: `<= 256` distinct states -> `4 KiB` (`[u64; 512]`, 8 bytes/word)
/// - `Direct`: `> 256` distinct states -> `16 KiB` (`[BlockStateId; 4096]`)
#[derive(Clone, Debug)]
pub enum PalettedBlocks {
    /// Entire 16x16x16 section filled with a single block state (0 heap allocation).
    Uniform(BlockStateId),
    /// 4-bit packed palette indices (`<= 16` states, 2 KiB packed buffer).
    Bits4 {
        palette: Vec<BlockStateId>,
        packed: Box<[u64; 256]>,
    },
    /// 8-bit packed palette indices (`<= 256` states, 4 KiB packed buffer).
    Bits8 {
        palette: Vec<BlockStateId>,
        packed: Box<[u64; 512]>,
    },
    /// Direct uncompressed storage (`> 256` states, 16 KiB).
    Direct(Box<[BlockStateId; SECTION_VOLUME]>),
}

/// Backwards-compatible alias for [`PalettedBlocks`].
pub type PalettedStorage = PalettedBlocks;

impl PalettedBlocks {
    #[inline]
    pub const fn uniform(state: BlockStateId) -> Self {
        Self::Uniform(state)
    }

    #[inline]
    pub const fn index(x: usize, y: usize, z: usize) -> usize {
        debug_assert!(x < SECTION_SIZE && y < SECTION_SIZE && z < SECTION_SIZE);
        (y << 8) | (z << 4) | x
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockStateId {
        let cell = Self::index(x, y, z);
        match self {
            Self::Uniform(state) => *state,
            Self::Bits4 { palette, packed } => {
                let p_idx = ((packed[cell >> 4] >> ((cell & 15) << 2)) & 0xF) as usize;
                palette[p_idx]
            }
            Self::Bits8 { palette, packed } => {
                let p_idx = ((packed[cell >> 3] >> ((cell & 7) << 3)) & 0xFF) as usize;
                palette[p_idx]
            }
            Self::Direct(blocks) => blocks[cell],
        }
    }

    #[inline]
    fn write_bits4(packed: &mut [u64; 256], cell: usize, val: u64) {
        let word = cell >> 4;
        let shift = (cell & 15) << 2;
        packed[word] = (packed[word] & !(0xFu64 << shift)) | ((val & 0xF) << shift);
    }

    #[inline]
    fn write_bits8(packed: &mut [u64; 512], cell: usize, val: u64) {
        let word = cell >> 3;
        let shift = (cell & 7) << 3;
        packed[word] = (packed[word] & !(0xFFu64 << shift)) | ((val & 0xFF) << shift);
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockStateId) {
        let cell = Self::index(x, y, z);
        match self {
            Self::Uniform(current) => {
                if *current == state {
                    return;
                }
                let palette = vec![*current, state];
                let mut packed = Box::new([0u64; 256]);
                Self::write_bits4(&mut packed, cell, 1);
                *self = Self::Bits4 { palette, packed };
            }
            Self::Bits4 { palette, packed } => {
                if let Some(p_idx) = palette.iter().position(|&b| b == state) {
                    Self::write_bits4(packed, cell, p_idx as u64);
                    return;
                }
                if palette.len() < 16 {
                    let p_idx = palette.len();
                    palette.push(state);
                    Self::write_bits4(packed, cell, p_idx as u64);
                    return;
                }
                // Seamless promotion: Bits4 -> Bits8
                let mut new_packed = Box::new([0u64; 512]);
                for w4 in 0..256 {
                    let word = packed[w4];
                    let mut lo = 0u64;
                    let mut hi = 0u64;
                    for lane in 0..8 {
                        lo |= ((word >> (lane << 2)) & 0xF) << (lane << 3);
                        hi |= ((word >> ((lane + 8) << 2)) & 0xF) << (lane << 3);
                    }
                    new_packed[w4 * 2] = lo;
                    new_packed[w4 * 2 + 1] = hi;
                }
                let mut new_palette = std::mem::take(palette);
                let p_idx = new_palette.len();
                new_palette.push(state);
                Self::write_bits8(&mut new_packed, cell, p_idx as u64);
                *self = Self::Bits8 {
                    palette: new_palette,
                    packed: new_packed,
                };
            }
            Self::Bits8 { palette, packed } => {
                if let Some(p_idx) = palette.iter().position(|&b| b == state) {
                    Self::write_bits8(packed, cell, p_idx as u64);
                    return;
                }
                if palette.len() < 256 {
                    let p_idx = palette.len();
                    palette.push(state);
                    Self::write_bits8(packed, cell, p_idx as u64);
                    return;
                }
                // Seamless promotion: Bits8 -> Direct
                let mut direct = Box::new([BlockStateId::AIR; SECTION_VOLUME]);
                for w8 in 0..512 {
                    let word = packed[w8];
                    let base = w8 << 3;
                    for lane in 0..8 {
                        let p_idx = ((word >> (lane << 3)) & 0xFF) as usize;
                        direct[base + lane] = palette[p_idx];
                    }
                }
                direct[cell] = state;
                *self = Self::Direct(direct);
            }
            Self::Direct(blocks) => {
                blocks[cell] = state;
            }
        }
    }

    /// High-speed batch decode of all 4,096 blocks into a caller-supplied flat `[y][z][x]` slice
    /// for cache-friendly neighborhood building in `rc-mesh`.
    pub fn decode_all(&self, out: &mut [BlockStateId; SECTION_VOLUME]) {
        match self {
            Self::Uniform(state) => out.fill(*state),
            Self::Bits4 { palette, packed } => {
                for (w, &word) in packed.iter().enumerate() {
                    let base = w << 4;
                    let mut v = word;
                    for lane in 0..16 {
                        out[base + lane] = palette[(v & 0xF) as usize];
                        v >>= 4;
                    }
                }
            }
            Self::Bits8 { palette, packed } => {
                for (w, &word) in packed.iter().enumerate() {
                    let base = w << 3;
                    let mut v = word;
                    for lane in 0..8 {
                        out[base + lane] = palette[(v & 0xFF) as usize];
                        v >>= 8;
                    }
                }
            }
            Self::Direct(blocks) => out.copy_from_slice(blocks.as_ref()),
        }
    }

    /// Approximate heap + inline memory used by this section in bytes.
    pub fn approx_bytes(&self) -> usize {
        match self {
            Self::Uniform(_) => std::mem::size_of::<Self>(),
            Self::Bits4 { palette, .. } => {
                std::mem::size_of::<Self>()
                    + palette.len() * std::mem::size_of::<BlockStateId>()
                    + 256 * std::mem::size_of::<u64>()
            }
            Self::Bits8 { palette, .. } => {
                std::mem::size_of::<Self>()
                    + palette.len() * std::mem::size_of::<BlockStateId>()
                    + 512 * std::mem::size_of::<u64>()
            }
            Self::Direct(_) => {
                std::mem::size_of::<Self>() + SECTION_VOLUME * std::mem::size_of::<BlockStateId>()
            }
        }
    }

    /// Fold a section back to `Uniform` (0 heap bytes) whenever all 4,096 blocks hold the same
    /// `BlockStateId`, freeing the packed buffer and palette Vec.
    pub fn try_compact(&mut self) -> bool {
        match self {
            Self::Uniform(_) => false,
            Self::Bits4 { palette, packed } => {
                let first_idx = packed[0] & 0xF;
                let uniform_word = first_idx * 0x1111_1111_1111_1111u64;
                if packed.iter().all(|&w| w == uniform_word) {
                    let state = palette
                        .get(first_idx as usize)
                        .copied()
                        .unwrap_or(BlockStateId::AIR);
                    *self = Self::Uniform(state);
                    return true;
                }
                palette.shrink_to_fit();
                false
            }
            Self::Bits8 { palette, packed } => {
                let first_idx = packed[0] & 0xFF;
                let uniform_word = first_idx * 0x0101_0101_0101_0101u64;
                if packed.iter().all(|&w| w == uniform_word) {
                    let state = palette
                        .get(first_idx as usize)
                        .copied()
                        .unwrap_or(BlockStateId::AIR);
                    *self = Self::Uniform(state);
                    return true;
                }
                palette.shrink_to_fit();
                false
            }
            Self::Direct(blocks) => {
                let first = blocks[0];
                if blocks.iter().all(|&b| b == first) {
                    *self = Self::Uniform(first);
                    return true;
                }
                false
            }
        }
    }

    /// Alias for [`Self::try_compact`].
    #[inline]
    pub fn compact(&mut self) -> bool {
        self.try_compact()
    }

    #[inline]
    pub fn is_all_air(&self) -> bool {
        matches!(self, Self::Uniform(BlockStateId::AIR))
    }
}

/// Compact 4x4x4 quart-resolution biome palette ID storage for a 16x16x16 section.
#[derive(Clone, Debug)]
pub enum BiomeStorage {
    Uniform(u16),
    /// Indexed as `(qy << 4) | (qz << 2) | qx` where `qx, qy, qz in 0..4`.
    Grid(Box<[u16; 64]>),
}

impl BiomeStorage {
    #[inline]
    pub fn get_quart(&self, qx: usize, qy: usize, qz: usize) -> u16 {
        match self {
            Self::Uniform(id) => *id,
            Self::Grid(grid) => grid[((qy & 3) << 4) | ((qz & 3) << 2) | (qx & 3)],
        }
    }

    pub fn from_grid(grid: [u16; 64]) -> Self {
        let first = grid[0];
        if grid.iter().all(|&b| b == first) {
            Self::Uniform(first)
        } else {
            Self::Grid(Box::new(grid))
        }
    }

    pub fn approx_bytes(&self) -> usize {
        match self {
            Self::Uniform(_) => std::mem::size_of::<Self>(),
            Self::Grid(_) => std::mem::size_of::<Self>() + 64 * std::mem::size_of::<u16>(),
        }
    }
}

/// Immutable-friendly chunk section wrapped in `Arc` for lock-free meshing snapshots.
#[derive(Clone, Debug)]
pub struct ChunkSection {
    storage: PalettedBlocks,
    biomes: BiomeStorage,
}

impl ChunkSection {
    pub fn empty() -> Self {
        Self {
            storage: PalettedBlocks::uniform(BlockStateId::AIR),
            biomes: BiomeStorage::Uniform(0),
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockStateId {
        self.storage.get(x, y, z)
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockStateId) {
        self.storage.set(x, y, z, state);
    }

    /// Batch-decode all 4,096 block states into `out` (indexed `(y << 8) | (z << 4) | x`).
    #[inline]
    pub fn decode_all(&self, out: &mut [BlockStateId; SECTION_VOLUME]) {
        self.storage.decode_all(out);
    }

    #[inline]
    pub fn get_biome_quart(&self, qx: usize, qy: usize, qz: usize) -> u16 {
        self.biomes.get_quart(qx, qy, qz)
    }

    #[inline]
    pub fn get_biome_local(&self, x: usize, y: usize, z: usize) -> u16 {
        self.biomes
            .get_quart((x >> 2) & 3, (y >> 2) & 3, (z >> 2) & 3)
    }

    pub fn set_biomes_4x4x4(&mut self, grid: [u16; 64]) {
        self.biomes = BiomeStorage::from_grid(grid);
    }

    pub fn set_uniform_biome(&mut self, biome_id: u16) {
        self.biomes = BiomeStorage::Uniform(biome_id);
    }

    pub fn approx_bytes(&self) -> usize {
        self.storage.approx_bytes() + self.biomes.approx_bytes()
    }

    /// Fold uniform sections (e.g. pure air or pure deepslate) back to zero-heap `Uniform`.
    #[inline]
    pub fn try_compact(&mut self) -> bool {
        self.storage.try_compact()
    }

    #[inline]
    pub fn compact(&mut self) -> bool {
        self.storage.try_compact()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.storage.is_all_air()
    }
}

/// Sparse world storage mapping `SectionPos` to copy-on-write section snapshots.
#[derive(Default)]
pub struct World {
    sections: HashMap<SectionPos, Arc<ChunkSection>>,
    light_map: light::LightMap,
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_section(&mut self, pos: SectionPos, section: ChunkSection) {
        self.sections.insert(pos, Arc::new(section));
    }

    pub fn section(&self, pos: SectionPos) -> Option<&Arc<ChunkSection>> {
        self.sections.get(&pos)
    }

    pub fn section_snapshot(&self, pos: SectionPos) -> Option<Arc<ChunkSection>> {
        self.sections.get(&pos).cloned()
    }

    /// Build a lightweight `World` slice containing `Arc` clones of `center` + its 26 neighbors
    /// and a cloned 3×3×3 `LightMap` neighborhood for off-thread meshing without cloning the full world.
    pub fn section_window(&self, center: SectionPos) -> World {
        let mut sections = HashMap::with_capacity(27);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let sp = SectionPos::new(center.x + dx, center.y + dy, center.z + dz);
                    if let Some(sec) = self.sections.get(&sp) {
                        sections.insert(sp, Arc::clone(sec));
                    }
                }
            }
        }
        World {
            sections,
            light_map: self.light_map.snapshot_around(center),
        }
    }

    /// Returns `true` if at least one section in chunk column `(cx, cz)` is currently loaded.
    pub fn has_chunk_column(&self, cx: i32, cz: i32) -> bool {
        if self.sections.is_empty() {
            return false;
        }
        (-4..=24).any(|sy| self.sections.contains_key(&SectionPos::new(cx, sy, cz)))
            || self.sections.keys().any(|sp| sp.x == cx && sp.z == cz)
    }

    /// Number of distinct loaded chunk columns `(cx, cz)`.
    pub fn loaded_chunk_count(&self) -> usize {
        let mut cols = std::collections::HashSet::with_capacity(self.sections.len() / 8 + 1);
        for sp in self.sections.keys() {
            cols.insert((sp.x, sp.z));
        }
        cols.len()
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    pub fn section_positions(&self) -> Vec<SectionPos> {
        self.sections.keys().copied().collect()
    }

    /// Iterate over loaded section positions within chunk column bounds `[cx0..=cx1] x [cz0..=cz1]`
    /// without allocating a full-world `Vec`.
    pub fn for_each_section_in_columns<F: FnMut(SectionPos)>(
        &self,
        cx0: i32,
        cx1: i32,
        cz0: i32,
        cz1: i32,
        mut f: F,
    ) {
        for &sp in self.sections.keys() {
            if sp.x >= cx0 && sp.x <= cx1 && sp.z >= cz0 && sp.z <= cz1 {
                f(sp);
            }
        }
    }

    /// Unload every section (and matching light sections) in chunk column `(cx, cz)`
    /// (driven by S2C `ForgetLevelChunk`), shrinking excess map capacity to prevent leaks.
    pub fn remove_chunk_column(&mut self, cx: i32, cz: i32) -> Vec<SectionPos> {
        let removed: Vec<SectionPos> = self
            .sections
            .keys()
            .copied()
            .filter(|p| p.x == cx && p.z == cz)
            .collect();
        for sp in &removed {
            self.sections.remove(sp);
        }
        self.light_map.remove_chunk_column(cx, cz);
        if !removed.is_empty()
            && self.sections.capacity() > self.sections.len().saturating_mul(4).max(64)
        {
            self.sections.shrink_to_fit();
        }
        removed
    }

    /// Unload every block and light section in chunk column `(cx, cz)`, reclaiming memory.
    /// Returns the number of unloaded block sections.
    pub fn unload_chunk_column(&mut self, cx: i32, cz: i32) -> usize {
        self.remove_chunk_column(cx, cz).len()
    }

    /// Unload all chunk columns outside Chebyshev distance `radius` from `(center_cx, center_cz)`.
    /// Reclaims both block sections and light sections, and returns the sorted list of unloaded
    /// `(cx, cz)` column coordinates so the GPU renderer can evict matching section buffers.
    pub fn unload_chunks_outside(
        &mut self,
        center_cx: i32,
        center_cz: i32,
        radius: i32,
    ) -> Vec<(i32, i32)> {
        let r = radius.max(0);
        let r_u32 = r as u32;
        let mut unloaded_cols: Vec<(i32, i32)> = Vec::new();
        self.sections.retain(|sp, _| {
            let keep = sp.x.abs_diff(center_cx).max(sp.z.abs_diff(center_cz)) <= r_u32;
            if !keep {
                unloaded_cols.push((sp.x, sp.z));
            }
            keep
        });
        self.light_map
            .remove_chunks_outside(center_cx, center_cz, r);
        unloaded_cols.sort_unstable();
        unloaded_cols.dedup();
        if !unloaded_cols.is_empty()
            && self.sections.capacity() > self.sections.len().saturating_mul(4).max(64)
        {
            self.sections.shrink_to_fit();
        }
        unloaded_cols
    }

    /// Batch incremental light update for `SectionBlocksUpdate` / multi-block changes.
    pub fn update_light_for_blocks(
        &mut self,
        registry: &BlockRegistry,
        positions: &[[i32; 3]],
        has_sky_light: bool,
    ) {
        let mut lm = std::mem::take(&mut self.light_map);
        lm.update_blocks_with_sky(self, registry, positions, has_sky_light);
        self.light_map = lm;
    }

    #[inline]
    pub fn light_section_count(&self) -> usize {
        self.light_map.section_count()
    }

    #[inline]
    pub fn light_memory_bytes(&self) -> usize {
        self.light_map.approx_memory_bytes()
    }

    /// Clear all loaded sections and light data (used on server dimension respawn).
    pub fn clear(&mut self) {
        self.sections.clear();
        self.light_map = light::LightMap::default();
    }

    #[inline]
    pub fn get_light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.light_map.get(x, y, z)
    }

    /// Sample the 4x4x4 quart biome registry ID at world coordinates `(x, y, z)`.
    /// Returns `None` if the enclosing section is not loaded.
    #[inline]
    pub fn get_biome(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        let sp = SectionPos::new(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        let sec = self.sections.get(&sp)?;
        let lx = x.rem_euclid(16) as usize;
        let ly = y.rem_euclid(16) as usize;
        let lz = z.rem_euclid(16) as usize;
        Some(sec.get_biome_local(lx, ly, lz))
    }

    #[inline]
    pub fn light_map(&self) -> &light::LightMap {
        &self.light_map
    }

    #[inline]
    pub fn set_has_sky_light(&mut self, has_sky_light: bool) {
        self.light_map.set_has_sky_light(has_sky_light);
    }

    /// Apply Vanilla 2048-byte sky nibble array from server `UpdateLight` / `LevelChunkWithLight`.
    pub fn apply_sky_light_section(&mut self, sp: SectionPos, nibbles: &[u8; 2048]) {
        self.light_map.apply_sky_nibble_section(sp, nibbles);
    }

    /// Apply uniform sky light level (`0..=15`) to section `sp` with zero heap allocation.
    pub fn apply_sky_light_uniform(&mut self, sp: SectionPos, level: u8) {
        self.light_map.apply_sky_uniform_section(sp, level);
    }

    /// Apply Vanilla 2048-byte block nibble array from server `UpdateLight` / `LevelChunkWithLight`.
    pub fn apply_block_light_section(&mut self, sp: SectionPos, nibbles: &[u8; 2048]) {
        self.light_map.apply_block_nibble_section(sp, nibbles);
    }

    /// Apply uniform block light level (`0..=15`) to section `sp` with zero heap allocation.
    pub fn apply_block_light_uniform(&mut self, sp: SectionPos, level: u8) {
        self.light_map.apply_block_uniform_section(sp, level);
    }

    /// Clear sky light to `0` across section `sp` (for server `empty_sky_y_mask`).
    pub fn clear_sky_light_section(&mut self, sp: SectionPos) {
        self.light_map.clear_sky_section(sp);
    }

    /// Clear block light to `0` across section `sp` (for server `empty_block_y_mask`).
    pub fn clear_block_light_section(&mut self, sp: SectionPos) {
        self.light_map.clear_block_section(sp);
    }

    /// Apply decoded server chunk sky & block light section updates for `(chunk_x, chunk_z)`.
    pub fn apply_server_chunk_light(
        &mut self,
        chunk_x: i32,
        chunk_z: i32,
        sky_sections: &[(i32, Option<&[u8; 2048]>)],
        block_sections: &[(i32, Option<&[u8; 2048]>)],
    ) {
        self.light_map
            .apply_server_chunk_light(chunk_x, chunk_z, sky_sections, block_sections);
    }

    pub fn recompute_light(&mut self, registry: &BlockRegistry) {
        self.recompute_light_with_sky(registry, true);
    }

    pub fn recompute_light_with_sky(&mut self, registry: &BlockRegistry, has_sky_light: bool) {
        let mut lm = std::mem::take(&mut self.light_map);
        lm.recompute_with_sky(self, registry, has_sky_light);
        self.light_map = lm;
    }

    pub fn update_light_around(&mut self, registry: &BlockRegistry, wx: i32, wy: i32, wz: i32) {
        self.update_light_around_with_sky(registry, wx, wy, wz, true);
    }

    pub fn update_light_around_with_sky(
        &mut self,
        registry: &BlockRegistry,
        wx: i32,
        wy: i32,
        wz: i32,
        has_sky_light: bool,
    ) {
        let mut lm = std::mem::take(&mut self.light_map);
        lm.update_around_with_sky(self, registry, [wx, wy, wz], has_sky_light);
        self.light_map = lm;
    }

    /// Microsecond-scale single-block + downward column light update safe for hot network paths.
    pub fn update_block_light_fast(
        &mut self,
        registry: &BlockRegistry,
        wx: i32,
        wy: i32,
        wz: i32,
        has_sky_light: bool,
    ) {
        let mut lm = std::mem::take(&mut self.light_map);
        lm.update_block_light_fast(self, registry, wx, wy, wz, has_sky_light);
        self.light_map = lm;
    }

    pub fn approx_memory_bytes(&self) -> usize {
        let block_bytes: usize = self.sections.values().map(|s| s.approx_bytes()).sum();
        block_bytes + self.light_map.approx_memory_bytes()
    }

    #[inline]
    pub fn get_block(&self, wx: i32, wy: i32, wz: i32) -> BlockStateId {
        let sp = SectionPos::new(wx.div_euclid(16), wy.div_euclid(16), wz.div_euclid(16));
        let Some(sec) = self.sections.get(&sp) else {
            return BlockStateId::AIR;
        };
        sec.get(
            wx.rem_euclid(16) as usize,
            wy.rem_euclid(16) as usize,
            wz.rem_euclid(16) as usize,
        )
    }

    pub fn set_block(&mut self, wx: i32, wy: i32, wz: i32, state: BlockStateId) {
        let sp = SectionPos::new(wx.div_euclid(16), wy.div_euclid(16), wz.div_euclid(16));
        if state == BlockStateId::AIR && !self.sections.contains_key(&sp) {
            return;
        }
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| Arc::new(ChunkSection::empty()));
        Arc::make_mut(entry).set(
            wx.rem_euclid(16) as usize,
            wy.rem_euclid(16) as usize,
            wz.rem_euclid(16) as usize,
            state,
        );
    }
}


#[cfg(windows)]
fn move_file_ex_replace(tmp: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    unsafe extern "system" {
        fn MoveFileExW(lp_existing: *const u16, lp_new: *const u16, dw_flags: u32) -> i32;
    }
    let src_w: Vec<u16> = tmp.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: both pointers are valid NUL-terminated UTF-16 buffers for the duration of the call.
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[allow(dead_code)]
pub fn atomic_replace_file(tmp: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let mut last_err = std::io::Error::other("atomic replace failed");
        for attempt in 0..5u64 {
            match move_file_ex_replace(tmp, dst) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = e;
                    std::thread::sleep(std::time::Duration::from_millis(10 * (attempt + 1)));
                }
            }
        }
        let _ = std::fs::remove_file(tmp);
        Err(last_err)
    }
    #[cfg(not(windows))]
    {
        match std::fs::rename(tmp, dst) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                let _ = std::fs::remove_file(tmp);
                Err(first_err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_section_stays_compact() {
        let sec = ChunkSection::empty();
        assert!(sec.is_empty());
        assert_eq!(sec.get(5, 7, 9), BlockStateId::AIR);
        assert!(sec.approx_bytes() <= 64);
    }

    #[test]
    fn world_negative_coordinates_map_correctly() {
        let mut world = World::new();
        let stone = BlockStateId(1);
        world.set_block(-1, -1, -1, stone);
        assert_eq!(world.get_block(-1, -1, -1), stone);
        assert_eq!(world.get_block(0, 0, 0), BlockStateId::AIR);
        assert!(world.section(SectionPos::new(-1, -1, -1)).is_some());
    }

    #[test]
    fn blocks_json_parses_horizontal_log_axis_and_stair_orientation() {
        let sample = r#"{
            "minecraft:oak_log": {
                "states": [
                    { "id": 10, "properties": { "axis": "y" } },
                    { "id": 11, "properties": { "axis": "x" } },
                    { "id": 12, "properties": { "axis": "z" } }
                ]
            },
            "minecraft:oak_stairs": {
                "states": [
                    { "id": 13, "properties": { "facing": "east", "half": "top" } }
                ]
            }
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json(sample, |key| match key {
            "block/oak_log_top" => Some(100),
            "block/oak_log" => Some(101),
            "block/oak_planks" => Some(102),
            _ => None,
        })
        .unwrap();
        // axis=y -> top/bottom (faces 2,3) get 100
        assert_eq!(
            reg.get(BlockStateId(10)).face_tiles,
            Some([101, 101, 100, 100, 101, 101])
        );
        // axis=x -> +X/-X (faces 0,1) get 100
        assert_eq!(
            reg.get(BlockStateId(11)).face_tiles,
            Some([100, 100, 101, 101, 101, 101])
        );
        // axis=z -> +Z/-Z (faces 4,5) get 100
        assert_eq!(
            reg.get(BlockStateId(12)).face_tiles,
            Some([101, 101, 101, 101, 100, 100])
        );
        // east (2) | top (4) = 6
        assert_eq!(reg.get(BlockStateId(13)).facing, 6);
    }

    #[test]
    fn blocks_json_loader_maps_states_and_shapes() {
        let sample = r#"{
            "minecraft:air": { "states": [ { "id": 0, "default": true } ] },
            "minecraft:stone": { "states": [ { "id": 1, "default": true } ] },
            "minecraft:oak_slab": {
                "states": [
                    { "id": 5, "properties": { "type": "top" } },
                    { "id": 6, "properties": { "type": "bottom" } }
                ]
            },
            "minecraft:poppy": { "states": [ { "id": 9, "default": true } ] }
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json(sample, |key| match key {
            "block/stone" => Some(42),
            "block/oak_planks" => Some(99),
            "block/poppy" => Some(123),
            _ => None,
        })
        .unwrap();
        assert!(reg.is_protocol_indexed());
        assert_eq!(reg.get(BlockStateId(1)).tile_for_face(2), (42, true));
        assert_eq!(reg.get(BlockStateId(5)).shape, BlockShape::SlabTop);
        assert_eq!(reg.get(BlockStateId(6)).shape, BlockShape::SlabBottom);
        assert_eq!(reg.get(BlockStateId(6)).tile_for_face(0), (99, true));
        assert_eq!(reg.get(BlockStateId(9)).shape, BlockShape::CrossPlant);
        assert!(!reg.is_solid(BlockStateId(9)));
    }

    #[test]
    fn bootstrap_registry_block_ids_match_tex_ids_one_to_one() {
        let mut reg = BlockRegistry::bootstrap_vanilla_subset();
        assert_eq!(reg.len(), 44);
        for id in 0u32..44u32 {
            let props = reg.get(BlockStateId(id));
            assert_eq!(
                props.texture_id as u32, id,
                "BlockStateId({id}) ({}) had mismatched texture_id {}",
                props.name, props.texture_id
            );
            if id > 0 {
                assert!(
                    props.face_texture_keys.is_some(),
                    "BlockStateId({id}) ({}) missing declarative face_texture_keys",
                    props.name
                );
            }
        }
        // Verify data-driven atlas binding populates 100% of non-air blocks
        reg.bind_vanilla_tiles(|k| Some((k.len() as u32) + 10));
        for id in 1u32..44u32 {
            assert!(
                reg.get(BlockStateId(id)).face_tiles.is_some(),
                "BlockStateId({id}) ({}) failed to bind face_tiles",
                reg.get(BlockStateId(id)).name
            );
        }
        assert_eq!(
            reg.canonical_state(blocks::REDSTONE_LAMP_ON),
            blocks::REDSTONE_LAMP_OFF
        );
        assert_eq!(
            reg.canonical_state(blocks::PISTON_EXTENDED),
            blocks::PISTON_OFF
        );
    }

    #[test]
    fn blocks_json_resolves_shelf_mushroom_derived_blocks_and_invisible_empty() {
        let sample = r#"{
            "minecraft:air": { "states": [{ "id": 0, "default": true }] },
            "minecraft:barrier": { "states": [{ "id": 1, "default": true }] },
            "minecraft:shelf_mushroom": {
                "states": [
                    { "id": 2, "properties": { "age": "1", "facing": "east" } }
                ]
            },
            "minecraft:waxed_copper_block": { "states": [{ "id": 3, "default": true }] },
            "minecraft:oak_wood": { "states": [{ "id": 4, "default": true }] },
            "minecraft:custom_model_block": { "states": [{ "id": 5, "default": true }] }
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json_with_models(
            sample,
            |key| match key {
                "block/shelf_mushroom_particle" => Some(200),
                "block/copper_block" => Some(201),
                "block/oak_log" => Some(202),
                _ => None,
            },
            |short, _axis, _facing| {
                if short == "custom_model_block" {
                    Some([300; 6])
                } else {
                    None
                }
            },
        )
        .expect("parse sample");
        assert_eq!(reg.get(BlockStateId(1)).shape, BlockShape::Empty);
        assert!(reg.get(BlockStateId(1)).solid);
        assert_eq!(reg.get(BlockStateId(2)).shape, BlockShape::WallShelf);
        assert_eq!(reg.get(BlockStateId(2)).facing, 2); // east
        assert_eq!(reg.get(BlockStateId(2)).face_tiles, Some([200; 6]));
        assert_eq!(reg.get(BlockStateId(3)).face_tiles, Some([201; 6]));
        assert_eq!(reg.get(BlockStateId(4)).face_tiles, Some([202; 6]));
        assert_eq!(reg.get(BlockStateId(5)).face_tiles, Some([300; 6]));

        let poplar_sample = r#"{
            "minecraft:air": { "states": [{ "id": 0, "default": true }] },
            "minecraft:yellow_poplar_leaves": { "states": [{ "id": 1, "default": true }] },
            "minecraft:orange_poplar_leaves": { "states": [{ "id": 2, "default": true }] },
            "minecraft:red_poplar_leaves": { "states": [{ "id": 3, "default": true }] },
            "minecraft:red_shrub": { "states": [{ "id": 4, "default": true }] }
        }"#;
        let preg =
            BlockRegistry::from_vanilla_blocks_json(poplar_sample, |_| Some(10)).expect("poplar");
        assert_eq!(preg.get(BlockStateId(1)).tint, BlockTint::None);
        assert_eq!(preg.get(BlockStateId(2)).tint, BlockTint::None);
        assert_eq!(preg.get(BlockStateId(3)).tint, BlockTint::None);
        assert_eq!(preg.get(BlockStateId(4)).shape, BlockShape::CrossPlant);

        let full_video_sample = r#"{
            "minecraft:air": { "states": [{ "id": 0, "default": true }] },
            "minecraft:icicle": { "states": [{ "id": 1, "default": true }] },
            "minecraft:cave_vines": { "states": [{ "id": 2, "default": true }] },
            "minecraft:campfire": { "states": [{ "id": 3, "default": true }] },
            "minecraft:copper_lantern": { "states": [{ "id": 4, "default": true }] },
            "minecraft:brittle_ice": { "states": [{ "id": 5, "default": true }] }
        }"#;
        let vreg = BlockRegistry::from_vanilla_blocks_json(full_video_sample, |_| Some(10))
            .expect("video blocks");
        assert_eq!(vreg.get(BlockStateId(1)).shape, BlockShape::CrossPlant);
        assert_eq!(vreg.get(BlockStateId(2)).shape, BlockShape::CrossPlant);
        assert_eq!(vreg.get(BlockStateId(2)).light_emission, 14);
        assert_eq!(vreg.get(BlockStateId(3)).shape, BlockShape::SlabBottom);
        assert_eq!(vreg.get(BlockStateId(3)).light_emission, 15);
        assert_eq!(vreg.get(BlockStateId(4)).shape, BlockShape::Lantern);
        assert_eq!(vreg.get(BlockStateId(4)).light_emission, 14);
        assert!(!vreg.get(BlockStateId(5)).opaque);
    }
}

#[cfg(test)]
mod v69_mem_tests {
    use super::*;

    #[test]
    fn paletted_blocks_adaptive_promotion_compact_and_batch_decode() {
        let mut s = PalettedBlocks::uniform(BlockStateId::AIR);
        let base_bytes = s.approx_bytes();
        assert!(matches!(s, PalettedBlocks::Uniform(BlockStateId::AIR)));

        // Uniform -> Bits4 (2 KiB packed)
        s.set(3, 4, 5, BlockStateId(1));
        assert!(matches!(s, PalettedBlocks::Bits4 { .. }));
        assert!(s.approx_bytes() >= 2048 && s.approx_bytes() < 2500);
        assert_eq!(s.get(3, 4, 5), BlockStateId(1));
        assert_eq!(s.get(0, 0, 0), BlockStateId::AIR);

        // Reset back to AIR and try_compact folds to Uniform (0 heap)
        s.set(3, 4, 5, BlockStateId::AIR);
        assert!(s.try_compact());
        assert_eq!(s.approx_bytes(), base_bytes);
        assert!(s.is_all_air());

        // Promote Uniform -> Bits4 -> Bits8 -> Direct and verify every cell via get() and decode_all()
        let mut sec = ChunkSection::empty();
        for i in 0..300u32 {
            let x = (i as usize) & 15;
            let z = ((i as usize) >> 4) & 15;
            let y = ((i as usize) >> 8) & 15;
            sec.set(x, y, z, BlockStateId(i + 1));
            if i == 14 {
                assert!(matches!(sec.storage, PalettedBlocks::Bits4 { .. }));
            } else if i == 15 {
                assert!(matches!(sec.storage, PalettedBlocks::Bits8 { .. }));
            } else if i == 255 {
                assert!(matches!(sec.storage, PalettedBlocks::Direct(_)));
            }
        }
        let mut decoded = [BlockStateId::AIR; SECTION_VOLUME];
        sec.decode_all(&mut decoded);
        for i in 0..300u32 {
            let x = (i as usize) & 15;
            let z = ((i as usize) >> 4) & 15;
            let y = ((i as usize) >> 8) & 15;
            assert_eq!(sec.get(x, y, z), BlockStateId(i + 1));
            assert_eq!(decoded[PalettedBlocks::index(x, y, z)], BlockStateId(i + 1));
        }

        // Fill all 4096 cells with deepslate/stone and verify Direct -> Uniform compaction
        for y in 0..SECTION_SIZE {
            for z in 0..SECTION_SIZE {
                for x in 0..SECTION_SIZE {
                    sec.set(x, y, z, blocks::STONE);
                }
            }
        }
        assert!(sec.try_compact());
        assert!(matches!(
            sec.storage,
            PalettedBlocks::Uniform(blocks::STONE)
        ));
    }
}

#[cfg(test)]
mod v79_chunk_lifecycle_tests {
    use super::*;

    #[test]
    fn unload_chunk_column_and_outside_radius_reclaim_blocks_and_light() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        // Populate a 5x5 grid of chunk columns (-2..=2, -2..=2) with 2 vertical sections each
        for cx in -2..=2 {
            for cz in -2..=2 {
                world.set_block(cx * 16 + 4, 4, cz * 16 + 4, blocks::STONE);
                world.set_block(cx * 16 + 4, 20, cz * 16 + 4, blocks::TORCH);
            }
        }
        world.recompute_light(&reg);
        assert_eq!(world.section_count(), 50);
        assert_eq!(world.light_section_count(), 50);
        let mem_full = world.approx_memory_bytes();

        // Single-column unload removes both block and light sections
        assert_eq!(world.unload_chunk_column(2, 2), 2);
        assert_eq!(world.section_count(), 48);
        assert_eq!(world.light_section_count(), 48);

        // Radius 1 around (0, 0) keeps only 3x3 = 9 columns (18 sections), evicting remaining 15 columns
        let evicted = world.unload_chunks_outside(0, 0, 1);
        assert_eq!(evicted.len(), 15);
        assert!(!evicted.contains(&(2, 2))); // already unloaded
        assert_eq!(world.section_count(), 18);
        assert_eq!(world.light_section_count(), 18);
        assert!(world.approx_memory_bytes() < mem_full / 2);
    }

    #[test]
    fn incremental_batch_light_update_propagates_torch_locally() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        // Solid roof over a dark room at y=10
        for x in 0..16 {
            for z in 0..16 {
                world.set_block(x, 12, z, blocks::STONE);
            }
        }
        world.recompute_light_with_sky(&reg, false);
        assert_eq!(world.get_light(8, 10, 8).1, 0);

        // Place torch via simulated BlockUpdate / SectionBlocksUpdate batch
        world.set_block(8, 10, 8, blocks::TORCH);
        world.update_light_for_blocks(&reg, &[[8, 10, 8], [9, 10, 8]], false);
        assert_eq!(world.get_light(8, 10, 8).1, 14);
        assert_eq!(world.get_light(9, 10, 8).1, 13);
        assert_eq!(world.get_light(10, 10, 8).1, 12);
    }

    #[test]
    fn paletted_blocks_full_lifecycle_1_to_257_and_compact_to_air() {
        let mut sec = ChunkSection::empty();
        let mut truth = [blocks::AIR; SECTION_VOLUME];

        let verify_all = |sec: &ChunkSection, truth: &[BlockStateId; SECTION_VOLUME]| {
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        let idx = (y << 8) | (z << 4) | x;
                        assert_eq!(sec.get(x, y, z), truth[idx], "mismatch at ({x},{y},{z})");
                    }
                }
            }
        };

        // 1 distinct state: Uniform(AIR)
        assert!(sec.is_empty());
        verify_all(&sec, &truth);

        // Up to 16 distinct states (0..=15): Bits4
        for i in 1..16u32 {
            let x = (i as usize) % 16;
            let z = ((i as usize) / 16) % 16;
            let y = (i as usize) / 256;
            sec.set(x, y, z, BlockStateId(i));
            truth[(y << 8) | (z << 4) | x] = BlockStateId(i);
        }
        verify_all(&sec, &truth);

        // 17th distinct state: promote Bits4 -> Bits8
        sec.set(0, 1, 0, BlockStateId(16));
        truth[1 << 8] = BlockStateId(16);
        verify_all(&sec, &truth);

        // Fill up to 256 distinct states (0..=255): still Bits8
        for i in 17..256u32 {
            let idx = i as usize;
            let x = idx % 16;
            let z = (idx / 16) % 16;
            let y = idx / 256;
            sec.set(x, y, z, BlockStateId(i));
            truth[idx] = BlockStateId(i);
        }
        verify_all(&sec, &truth);

        // 257th distinct state: promote Bits8 -> Direct
        sec.set(0, 2, 0, BlockStateId(256));
        truth[2 << 8] = BlockStateId(256);
        verify_all(&sec, &truth);

        // Clear all 4096 voxels back to AIR and compact -> Uniform(AIR)
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    sec.set(x, y, z, blocks::AIR);
                    truth[(y << 8) | (z << 4) | x] = blocks::AIR;
                }
            }
        }
        sec.try_compact();
        assert!(sec.is_empty());
        verify_all(&sec, &truth);
    }
}

#[cfg(test)]
mod p1_f5_world_tests {
    use super::*;

    #[test]
    fn has_chunk_column_reflects_loaded_sections() {
        let mut world = World::new();
        assert!(!world.has_chunk_column(0, 0));
        world.set_block(4, 64, 4, BlockStateId(1));
        assert!(world.has_chunk_column(0, 0));
        assert!(!world.has_chunk_column(1, 0));
    }

    #[test]
    fn hopper_cauldron_and_directional_anvil_have_accurate_collision_boxes() {
        const BLOCKS_JSON: &str = r#"{
            "minecraft:air": { "states": [{ "id": 0, "default": true }] },
            "minecraft:cauldron": { "states": [{ "id": 1, "default": true }] },
            "minecraft:hopper": { "states": [{ "id": 2, "default": true }] },
            "minecraft:anvil": {
                "states": [
                    { "id": 3, "default": true, "properties": { "facing": "north" } },
                    { "id": 4, "properties": { "facing": "east" } }
                ]
            }
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json(BLOCKS_JSON, |_| Some(1))
            .expect("parse test blocks.json");
        let mut world = World::new();
        let mut boxes = SmallBoxes::new();

        world.set_block(0, 0, 0, BlockStateId(1));
        query_block_collision_boxes(&world, &reg, 0, 0, 0, &mut boxes);
        assert_eq!(boxes.len(), 5, "cauldron should have floor + 4 walls");

        world.set_block(0, 0, 0, BlockStateId(2));
        query_block_collision_boxes(&world, &reg, 0, 0, 0, &mut boxes);
        assert_eq!(boxes.len(), 5, "hopper should have bowl + 4 walls");

        world.set_block(0, 0, 0, BlockStateId(3));
        query_block_collision_boxes(&world, &reg, 0, 0, 0, &mut boxes);
        assert_eq!(boxes.len(), 1);
        let anvil_n = boxes.as_slice()[0];
        world.set_block(0, 0, 0, BlockStateId(4));
        query_block_collision_boxes(&world, &reg, 0, 0, 0, &mut boxes);
        assert_eq!(boxes.len(), 1);
        let anvil_e = boxes.as_slice()[0];
        let n_dx = anvil_n.max[0] - anvil_n.min[0];
        let n_dz = anvil_n.max[2] - anvil_n.min[2];
        let e_dx = anvil_e.max[0] - anvil_e.min[0];
        let e_dz = anvil_e.max[2] - anvil_e.min[2];
        assert!(
            (n_dx - e_dz).abs() < 1e-4 && (n_dz - e_dx).abs() < 1e-4 && (n_dx - e_dx).abs() > 0.2,
            "directional anvil should rotate its X/Z footprint between north and east: N=({n_dx},{n_dz}) E=({e_dx},{e_dz})"
        );
    }
}
