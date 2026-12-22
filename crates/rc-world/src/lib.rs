//! Data-oriented Minecraft world representation.
//!
//! No per-block heap objects or OOP inheritance: every 16x16x16 chunk section
//! stores compact numeric `BlockStateId` indices in a flat paletted container.

pub mod anvil;
pub mod dimension;
pub mod lighting;
pub mod light;
pub mod redstone;
pub mod save;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

pub const SECTION_SIZE: usize = 16;
pub const SECTION_VOLUME: usize = SECTION_SIZE * SECTION_SIZE * SECTION_SIZE;

/// Compact numeric block state ID mapped by the data-driven registry.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub struct BlockStateId(pub u32);

impl BlockStateId {
    pub const AIR: Self = Self(0);
}

/// Geometry shape used by `rc-mesh` for non-cubic vanilla blocks.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum BlockShape {
    #[default]
    FullCube,
    CrossPlant,
    SlabBottom,
    SlabTop,
    Torch,
    Stair,
    Door,
    Bed,
    RedstoneWire,
    Fence,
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

/// Static block properties loaded from Mojang registries (or bootstrap table).
#[derive(Clone, Debug)]
pub struct BlockProps {
    pub name: Cow<'static, str>,
    pub opaque: bool,
    pub solid: bool,
    pub is_water: bool,
    pub shape: BlockShape,
    pub tint: BlockTint,
    /// Legacy core texture id (`0..=17`) used when `face_tiles` is `None`.
    pub texture_id: u16,
    /// Optional direct atlas tile indices per face: `[+X, -X, +Y, -Y, +Z, -Z]`.
    pub face_tiles: Option<[u16; 6]>,
    /// Vanilla point-light emission level (`0..=15`, e.g. Torch=14, Glowstone=15).
    pub light_emission: u8,
}

impl BlockProps {
    pub const fn bootstrap(name: &'static str, opaque: bool, solid: bool, texture_id: u16) -> Self {
        Self {
            name: Cow::Borrowed(name),
            opaque,
            solid,
            is_water: false,
            shape: BlockShape::FullCube,
            tint: BlockTint::None,
            texture_id,
            face_tiles: None,
            light_emission: 0,
        }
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
}

/// Data-driven block state registry supporting both bootstrap demo blocks
/// and full vanilla `reports/blocks.json` protocol state ID tables.
#[derive(Clone, Debug)]
pub struct BlockRegistry {
    props: Vec<BlockProps>,
    /// True when `props` is indexed directly by official Mojang protocol `state_id`.
    protocol_indexed: bool,
}

impl BlockRegistry {
    pub fn bootstrap_vanilla_subset() -> Self {
        let mut water = BlockProps::bootstrap("minecraft:water", false, false, 7);
        water.is_water = true;
        water.tint = BlockTint::Water;

        let mut grass = BlockProps::bootstrap("minecraft:grass_block", true, true, 3);
        grass.tint = BlockTint::Grass;

        let mut leaves = BlockProps::bootstrap("minecraft:oak_leaves", false, true, 6);
        leaves.tint = BlockTint::Foliage;

        Self {
            props: vec![
                BlockProps::bootstrap("minecraft:air", false, false, 0),
                BlockProps::bootstrap("minecraft:stone", true, true, 1),
                BlockProps::bootstrap("minecraft:dirt", true, true, 2),
                grass,
                BlockProps::bootstrap("minecraft:sand", true, true, 4),
                BlockProps::bootstrap("minecraft:oak_log", true, true, 5),
                leaves,
                water,
                BlockProps::bootstrap("minecraft:oak_planks", true, true, 8),
                BlockProps::bootstrap("minecraft:cobblestone", true, true, 9),
                BlockProps::bootstrap("minecraft:glass", false, true, 10),
                BlockProps::bootstrap("minecraft:bedrock", true, true, 11),
                BlockProps::bootstrap("minecraft:coal_ore", true, true, 12),
                BlockProps::bootstrap("minecraft:iron_ore", true, true, 13),
                BlockProps::bootstrap("minecraft:gold_ore", true, true, 14),
                BlockProps::bootstrap("minecraft:diamond_ore", true, true, 15),
                BlockProps::bootstrap("minecraft:bricks", true, true, 16),
                BlockProps::bootstrap("minecraft:crafting_table", true, true, 17),
                {
                    let mut p = BlockProps::bootstrap("minecraft:torch", false, false, 14);
                    p.shape = BlockShape::Torch;
                    p.light_emission = 14;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:furnace", true, true, 9);
                    p.light_emission = 10;
                    p
                },
                BlockProps::bootstrap("minecraft:chest", true, true, 8),
                {
                    let mut p = BlockProps::bootstrap("minecraft:glowstone", true, true, 14);
                    p.light_emission = 15;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:oak_slab", false, true, 8);
                    p.shape = BlockShape::SlabBottom;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:short_grass", false, false, 6);
                    p.shape = BlockShape::CrossPlant;
                    p.tint = BlockTint::Foliage;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:poppy", false, false, 16);
                    p.shape = BlockShape::CrossPlant;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:redstone_torch", false, false, 16);
                    p.shape = BlockShape::Torch;
                    p.light_emission = 7;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:redstone_wire", false, false, 16);
                    p.shape = BlockShape::RedstoneWire;
                    p
                },
                BlockProps::bootstrap("minecraft:redstone_lamp", true, true, 9),
                {
                    let mut p = BlockProps::bootstrap("minecraft:redstone_lamp_lit", true, true, 14);
                    p.light_emission = 15;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:lever", false, false, 9);
                    p.shape = BlockShape::Torch;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:lever_on", false, false, 16);
                    p.shape = BlockShape::Torch;
                    p.light_emission = 4;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:red_bed", false, true, 16);
                    p.shape = BlockShape::Bed;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:oak_door", false, true, 8);
                    p.shape = BlockShape::Door;
                    p
                },
                {
                    let mut p = BlockProps::bootstrap("minecraft:oak_door_open", false, false, 8);
                    p.shape = BlockShape::CrossPlant;
                    p
                },
                BlockProps::bootstrap("minecraft:obsidian", true, true, 11),
                {
                    let mut p = BlockProps::bootstrap("minecraft:nether_portal", false, false, 15);
                    p.light_emission = 11;
                    p
                },
                BlockProps::bootstrap("minecraft:netherrack", true, true, 16),
                BlockProps::bootstrap("minecraft:soul_sand", true, true, 2),
                {
                    let mut p = BlockProps::bootstrap("minecraft:enchanting_table", false, true, 11);
                    p.shape = BlockShape::SlabBottom;
                    p.light_emission = 7;
                    p
                },
            ],
            protocol_indexed: false,
        }
    }

    /// Load a complete Mojang `reports/blocks.json` file and bind every block state ID
    /// directly to its real texture tile(s) from the loaded Minecraft JAR atlas.
    ///
    /// Zero external JSON dependency: parses `"minecraft:<name>"` top-level blocks
    /// and every `"id": <num>` entry inside `"states": [...]`.
    pub fn from_vanilla_blocks_json<F>(json: &str, mut lookup_tile: F) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<u32>,
    {
        let mut entries: Vec<(u32, String, Option<String>)> = Vec::with_capacity(28_000);
        let bytes = json.as_bytes();
        let len = bytes.len();
        let mut i = 0usize;
        let mut depth = 0i32;
        let mut current_block = String::new();
        let mut pending_state_id: Option<u32> = None;
        let mut current_slab_type: Option<String> = None;

        while i < len {
            let b = bytes[i];
            match b {
                b'{' => {
                    depth += 1;
                    if depth == 3 {
                        pending_state_id = None;
                        current_slab_type = None;
                    }
                    i += 1;
                }
                b'}' => {
                    if depth == 3 {
                        if let Some(num) = pending_state_id.take() {
                            entries.push((num, current_block.clone(), current_slab_type.take()));
                        }
                    }
                    depth -= 1;
                    i += 1;
                }
                b'"' => {
                    let Some((s, next_i)) = parse_json_string(json, i) else {
                        return Err("malformed JSON string in blocks.json".to_owned());
                    };
                    i = next_i;
                    let after_ws = skip_ws(bytes, i);
                    if after_ws < len && bytes[after_ws] == b':' {
                        i = skip_ws(bytes, after_ws + 1);
                        if depth == 1 {
                            current_block = s;
                        } else if depth == 3 && s == "id" {
                            if let Some((num, num_end)) = parse_json_u32(bytes, i) {
                                pending_state_id = Some(num);
                                i = num_end;
                            }
                        } else if depth >= 4 && s == "type" && i < len && bytes[i] == b'"' {
                            if let Some((val, val_end)) = parse_json_string(json, i) {
                                current_slab_type = Some(val);
                                i = val_end;
                            }
                        }
                    }
                }
                _ => i += 1,
            }
        }

        if entries.is_empty() {
            return Err("no block states found in blocks.json".to_owned());
        }

        let max_id = entries.iter().map(|(id, _, _)| *id).max().unwrap_or(0) as usize;
        let air = BlockProps::bootstrap("minecraft:air", false, false, 0);
        let mut props = vec![air; max_id + 1];

        for (id, name, slab_type) in entries {
            let short = name.strip_prefix("minecraft:").unwrap_or(&name);
            let is_air = matches!(short, "air" | "cave_air" | "void_air");
            if is_air {
                props[id as usize] = BlockProps {
                    name: Cow::Owned(name),
                    opaque: false,
                    solid: false,
                    is_water: false,
                    shape: BlockShape::FullCube,
                    tint: BlockTint::None,
                    texture_id: 0,
                    face_tiles: None,
                    light_emission: 0,
                };
                continue;
            }

            let is_water = short == "water" || short == "bubble_column";
            let shape = infer_block_shape(short, slab_type.as_deref());
            let tint = infer_block_tint(short);
            let (opaque, solid) = infer_block_physics(short, shape, is_water);
            let face_tiles = resolve_face_tiles(short, &mut lookup_tile);
            let light_emission = match short {
                "glowstone" | "sea_lantern" | "lava" | "jack_o_lantern" | "beacon" | "shroomlight" => 15,
                "torch" | "wall_torch" | "lantern" | "soul_lantern" | "end_rod" => 14,
                "furnace" | "blast_furnace" | "smoker" => 13,
                _ => 0,
            };

            props[id as usize] = BlockProps {
                name: Cow::Owned(name),
                opaque,
                solid,
                is_water,
                shape,
                tint,
                texture_id: 1, // fallback stone if tile missing
                face_tiles,
                light_emission,
            };
        }

        Ok(Self {
            props,
            protocol_indexed: true,
        })
    }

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

    #[inline]
    pub fn get(&self, id: BlockStateId) -> &BlockProps {
        self.props.get(id.0 as usize).unwrap_or(&self.props[0])
    }

    #[inline]
    pub fn is_opaque(&self, id: BlockStateId) -> bool {
        self.get(id).opaque
    }

    #[inline]
    pub fn is_solid(&self, id: BlockStateId) -> bool {
        self.get(id).solid
    }
}

/// Curated fallback mapping for modern Minecraft Java (1.20–26.x) when `blocks.json`
/// has not been provided yet. Maps the most common overworld state IDs cleanly.
#[inline]
fn map_fallback_protocol_state(raw_id: u32) -> BlockStateId {
    match raw_id {
        0 => BlockStateId::AIR,
        1..=7 => BlockStateId(1),      // stone / granite / diorite / andesite
        8 | 9 => BlockStateId(3),      // grass_block
        10..=12 => BlockStateId(2),    // dirt / coarse_dirt / podzol
        14 => BlockStateId(9),         // cobblestone
        15..=22 => BlockStateId(8),    // planks
        79 => BlockStateId(11),        // bedrock
        80..=95 => BlockStateId(7),    // water
        112..=114 => BlockStateId(4),  // sand / red_sand / gravel
        115..=125 => BlockStateId(12), // ores
        126..=155 => BlockStateId(5),  // logs
        250..=450 => BlockStateId(6),  // leaves
        451..=470 => BlockStateId(10), // glass
        _ => BlockStateId(1 + (raw_id % 16)),
    }
}

fn infer_block_shape(short: &str, slab_type: Option<&str>) -> BlockShape {
    if short.ends_with("_slab") {
        return match slab_type {
            Some("top") => BlockShape::SlabTop,
            Some("double") => BlockShape::FullCube,
            _ => BlockShape::SlabBottom,
        };
    }
    if short.ends_with("torch") {
        return BlockShape::Torch;
    }
    if short.ends_with("_stairs") {
        return BlockShape::Stair;
    }
    if short.ends_with("_door") || short.ends_with("_trapdoor") {
        return BlockShape::Door;
    }
    if short.ends_with("_bed") {
        return BlockShape::Bed;
    }
    if short == "redstone_wire" || short.ends_with("_carpet") || short.ends_with("_pressure_plate") || short.ends_with("rail") {
        return BlockShape::RedstoneWire;
    }
    if short.ends_with("_fence") || short.ends_with("_wall") || short == "iron_bars" {
        return BlockShape::Fence;
    }
    if matches!(
        short,
        "short_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "dandelion"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "red_tulip"
            | "orange_tulip"
            | "white_tulip"
            | "pink_tulip"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "sugar_cane"
            | "brown_mushroom"
            | "red_mushroom"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "seagrass"
            | "tall_seagrass"
            | "kelp"
            | "kelp_plant"
            | "cobweb"
    ) || short.ends_with("_sapling")
    {
        return BlockShape::CrossPlant;
    }
    BlockShape::FullCube
}

fn infer_block_tint(short: &str) -> BlockTint {
    if short == "water" || short == "bubble_column" {
        BlockTint::Water
    } else if matches!(short, "grass_block" | "short_grass" | "tall_grass" | "fern" | "large_fern" | "sugar_cane") {
        BlockTint::Grass
    } else if short.ends_with("_leaves") || short == "vine" {
        BlockTint::Foliage
    } else {
        BlockTint::None
    }
}

fn infer_block_physics(short: &str, shape: BlockShape, is_water: bool) -> (bool, bool) {
    if is_water || short == "lava" || short == "fire" || short == "soul_fire" {
        return (false, false);
    }
    match shape {
        BlockShape::CrossPlant | BlockShape::Torch | BlockShape::RedstoneWire => (false, false),
        BlockShape::SlabBottom | BlockShape::SlabTop | BlockShape::Stair | BlockShape::Door | BlockShape::Bed | BlockShape::Fence => (false, true),
        BlockShape::FullCube => {
            let transparent = short.contains("glass")
                || short.ends_with("_leaves")
                || short == "ice"
                || short == "slime_block"
                || short == "honey_block"
                || short == "spawner"
                || short == "barrier"
                || short == "snow";
            (!transparent, true)
        }
    }
}

fn resolve_face_tiles<F>(short: &str, lookup: &mut F) -> Option<[u16; 6]>
where
    F: FnMut(&str) -> Option<u32>,
{
    let find = |k: &str, lookup: &mut F| -> Option<u16> {
        lookup(&format!("block/{k}")).and_then(|v| u16::try_from(v).ok())
    };

    // Special multi-face vanilla blocks
    if short == "grass_block" {
        let top = find("grass_block_top", lookup)?;
        let side = find("grass_block_side", lookup).unwrap_or(top);
        let bot = find("dirt", lookup).unwrap_or(side);
        return Some([side, side, top, bot, side, side]);
    }
    if short == "podzol" || short == "mycelium" {
        let top = find(&format!("{short}_top"), lookup);
        let side = find(&format!("{short}_side"), lookup);
        let bot = find("dirt", lookup);
        if let (Some(t), Some(s)) = (top, side) {
            return Some([s, s, t, bot.unwrap_or(s), s, s]);
        }
    }
    if short == "water" || short == "bubble_column" {
        let t = find("water_still", lookup)?;
        return Some([t; 6]);
    }
    if short == "lava" {
        let t = find("lava_still", lookup)?;
        return Some([t; 6]);
    }

    // Generic multi-face conventions: `<name>_top`, `<name>_bottom`, `<name>_side`, `<name>_front`
    let base = find(short, lookup);
    let top = find(&format!("{short}_top"), lookup).or(base);
    let bottom = find(&format!("{short}_bottom"), lookup).or(top).or(base);
    let side = find(&format!("{short}_side"), lookup).or(base).or(top);
    let front = find(&format!("{short}_front"), lookup).or(side);

    if let (Some(t), Some(b), Some(s)) = (top, bottom, side) {
        let f = front.unwrap_or(s);
        return Some([s, s, t, b, f, s]);
    }

    // Slabs/stairs/walls often share texture with base material (`oak_slab` -> `oak_planks`, `stone_brick_slab` -> `stone_bricks`)
    for suffix in ["_slab", "_stairs", "_wall", "_fence", "_fence_gate", "_pressure_plate", "_button"] {
        if let Some(stem) = short.strip_suffix(suffix) {
            for candidate in [
                stem.to_owned(),
                format!("{stem}s"),
                format!("{stem}_planks"),
                format!("{stem}_block"),
            ] {
                if let Some(t) = find(&candidate, lookup) {
                    return Some([t; 6]);
                }
            }
        }
    }

    None
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn parse_json_string(s: &str, start: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i += 1;
            if i >= bytes.len() {
                return None;
            }
            out.push(bytes[i] as char);
            i += 1;
        } else if b == b'"' {
            return Some((out, i + 1));
        } else {
            out.push(b as char);
            i += 1;
        }
    }
    None
}

fn parse_json_u32(bytes: &[u8], start: usize) -> Option<(u32, usize)> {
    let mut i = start;
    let mut val = 0u32;
    let mut any = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        any = true;
        val = val.saturating_mul(10).saturating_add((bytes[i] - b'0') as u32);
        i += 1;
    }
    if any { Some((val, i)) } else { None }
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

/// Contiguous 16x16x16 section with automatic palette compression.
#[derive(Clone, Debug)]
pub enum PalettedStorage {
    /// Entire section filled with a single block state (zero voxel array allocation).
    Uniform(BlockStateId),
    /// Dense palette-indexed storage (`indices[idx]` points into `palette`).
    Indexed {
        palette: Vec<BlockStateId>,
        indices: Box<[u16; SECTION_VOLUME]>,
    },
}

impl PalettedStorage {
    pub fn uniform(state: BlockStateId) -> Self {
        Self::Uniform(state)
    }

    #[inline]
    pub fn index(x: usize, y: usize, z: usize) -> usize {
        debug_assert!(x < SECTION_SIZE && y < SECTION_SIZE && z < SECTION_SIZE);
        (y << 8) | (z << 4) | x
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockStateId {
        match self {
            Self::Uniform(state) => *state,
            Self::Indexed { palette, indices } => {
                let p_idx = indices[Self::index(x, y, z)] as usize;
                palette[p_idx]
            }
        }
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockStateId) {
        let cell = Self::index(x, y, z);
        match self {
            Self::Uniform(current) => {
                if *current == state {
                    return;
                }
                let palette = vec![*current, state];
                let mut indices = Box::new([0u16; SECTION_VOLUME]);
                indices[cell] = 1;
                *self = Self::Indexed { palette, indices };
            }
            Self::Indexed { palette, indices } => {
                let p_idx = match palette.iter().position(|&b| b == state) {
                    Some(i) => i,
                    None => {
                        palette.push(state);
                        palette.len() - 1
                    }
                };
                indices[cell] = p_idx as u16;
            }
        }
    }

    /// Approximate heap memory used by this section in bytes.
    pub fn approx_bytes(&self) -> usize {
        match self {
            Self::Uniform(_) => std::mem::size_of::<Self>(),
            Self::Indexed { palette, .. } => {
                std::mem::size_of::<Self>()
                    + palette.len() * std::mem::size_of::<BlockStateId>()
                    + SECTION_VOLUME * std::mem::size_of::<u16>()
            }
        }
    }

    pub fn is_all_air(&self) -> bool {
        matches!(self, Self::Uniform(BlockStateId::AIR))
    }
}

/// Immutable-friendly chunk section wrapped in `Arc` for lock-free meshing snapshots.
#[derive(Clone, Debug)]
pub struct ChunkSection {
    storage: PalettedStorage,
}

impl ChunkSection {
    pub fn empty() -> Self {
        Self {
            storage: PalettedStorage::uniform(BlockStateId::AIR),
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockStateId {
        self.storage.get(x, y, z)
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockStateId) {
        self.storage.set(x, y, z, state);
    }

    pub fn approx_bytes(&self) -> usize {
        self.storage.approx_bytes()
    }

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

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    pub fn section_positions(&self) -> Vec<SectionPos> {
        self.sections.keys().copied().collect()
    }

    /// Unload every section in chunk column `(cx, cz)` (driven by S2C `ForgetLevelChunk`).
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
        removed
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

    pub fn recompute_light(&mut self, registry: &BlockRegistry) {
        let mut lm = std::mem::take(&mut self.light_map);
        lm.recompute(self, registry);
        self.light_map = lm;
    }

    pub fn update_light_around(&mut self, registry: &BlockRegistry, wx: i32, wy: i32, wz: i32) {
        let mut lm = std::mem::take(&mut self.light_map);
        lm.update_around(self, registry, wx, wy, wz);
        self.light_map = lm;
    }

    pub fn approx_memory_bytes(&self) -> usize {
        self.sections.values().map(|s| s.approx_bytes()).sum()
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
}

#[allow(dead_code)]
fn infer_light_emission(short: &str) -> u8 {
    if short.contains("glowstone") || short.contains("sea_lantern") || short.contains("shroomlight") || short.contains("lava") || short.contains("beacon") || short.contains("lantern") {
        15
    } else if short.contains("torch") || short.contains("campfire") {
        14
    } else if short.contains("furnace") || short.contains("magma") {
        12
    } else {
        0
    }
}
