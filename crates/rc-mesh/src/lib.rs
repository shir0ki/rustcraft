//! Zero-bloat chunk mesher emitting 8-byte packed vertices with face culling and AO.
//!
//! Layout per vertex (`[u32; 2]`, 8 bytes total):
//! - `word0`:
//!   - bits  0..=4 : local x (0..=16)
//!   - bits  5..=9 : local y (0..=16)
//!   - bits 10..=14: local z (0..=16)
//!   - bits 15..=17: face normal index (0..=5)
//!   - bits 18..=19: ambient occlusion level (0..=3)
//!   - bits 20..=21: UV corner index (0..=3)
//!   - bit  22     : sub-block half-Y offset (adds +0.5 in Y for slabs/torches)
//! - `word1`:
//!   - bits  0..=15: texture atlas id (legacy core id or direct atlas tile index)
//!   - bit  16     : direct atlas tile flag (1 = direct tile index, 0 = core_tiles switch)
//!   - bits 17..=18: tint mode (0 = none, 1 = grass, 2 = foliage, 3 = water)
//!   - bits 19..=31: reserved (block/sky light)

pub mod async_pool;
pub mod block_entity_mesh;
pub mod block_model;
pub mod blockstate;
pub mod entity_rig;
pub mod frustum;
pub mod item_model;
pub mod lighting;
pub mod non_cube;
pub use async_pool::{PriorityMeshPool, default_worker_count};
pub use frustum::{
    FrustumPlanes, SECTION_FRUSTUM_PADDING, sort_opaque_front_to_back,
    sort_translucent_back_to_front,
};
pub use block_entity_mesh::{
    BlockEntityPart, BlockEntityQuad, BlockFacing, ChestKind, SignKind, build_bed_mesh,
    build_campfire_mesh, build_chest_mesh, build_enchanting_book_mesh, build_shulker_box_mesh,
    build_sign_mesh,
};
pub use blockstate::{
    AppliedModelRef, BlockStateDefinition, MultipartCase, MultipartCondition, WeightedModelEntry,
    hash_block_pos, parse_blockstate_json, resolve_blockstate_quads, select_weighted_model,
};
pub use entity_rig::{
    BoneId, EntityRig, EntityRigKind, ModelPartBox, PX_TO_BLOCK, RigPose, RigQuad,
    evaluate_rig_quads,
};
pub use item_model::{
    ItemDisplayKind, ItemDisplayTransform, ItemMeshQuad, ItemUseAction, ItemViewContext,
    MAX_ITEM_TEXTURE_DIM, OPAQUE_ALPHA_THRESHOLD, compute_item_display_transform,
    extrude_item_texture_rgba,
};

use rc_world::{BlockRegistry, BlockShape, BlockStateId, BlockTint, SECTION_SIZE, SectionPos, World};

/// Compact 8-byte vertex ready for GPU upload and WGSL bit-unpacking.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PackedVertex {
    pub word0: u32,
    pub word1: u32,
}

impl PackedVertex {
    #[inline]
    pub fn pack(
        x: u32,
        y: u32,
        z: u32,
        normal_idx: u32,
        ao: u32,
        uv_corner: u32,
        texture_id: u16,
    ) -> Self {
        Self::pack_ex(
            x,
            y,
            z,
            normal_idx,
            ao,
            uv_corner,
            texture_id,
            false,
            BlockTint::None,
            false,
        )
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn pack_ex(
        x: u32,
        y: u32,
        z: u32,
        normal_idx: u32,
        ao: u32,
        uv_corner: u32,
        texture_id: u16,
        direct_atlas: bool,
        tint: BlockTint,
        half_y: bool,
    ) -> Self {
        Self::pack_lit(x, y, z, normal_idx, ao, uv_corner, texture_id, direct_atlas, tint, half_y, 15, 0)
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn pack_lit(
        x: u32,
        y: u32,
        z: u32,
        normal_idx: u32,
        ao: u32,
        uv_corner: u32,
        texture_id: u16,
        direct_atlas: bool,
        tint: BlockTint,
        half_y: bool,
        sky_light: u8,
        block_light: u8,
    ) -> Self {
        Self::pack_sub(
            x, y, z, normal_idx, ao, uv_corner, texture_id, direct_atlas, tint,
            false, half_y, false, 0, sky_light, block_light,
        )
    }

    /// Extended 8-byte sub-voxel packer encoding `half_x/y/z` (+0.5) and `sub_mode` (0..3)
    /// into bits 22..26 of `word0` with zero extra vertex memory.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn pack_sub(
        x: u32,
        y: u32,
        z: u32,
        normal_idx: u32,
        ao: u32,
        uv_corner: u32,
        texture_id: u16,
        direct_atlas: bool,
        tint: BlockTint,
        half_x: bool,
        half_y: bool,
        half_z: bool,
        sub_mode: u32,
        sky_light: u8,
        block_light: u8,
    ) -> Self {
        let word0 = (x & 0x1F)
            | ((y & 0x1F) << 5)
            | ((z & 0x1F) << 10)
            | ((normal_idx & 0x07) << 15)
            | ((ao & 0x03) << 18)
            | ((uv_corner & 0x03) << 20)
            | ((half_y as u32) << 22)
            | ((half_x as u32) << 23)
            | ((half_z as u32) << 24)
            | ((sub_mode & 0x0F) << 25);
        let word1 = (texture_id as u32)
            | ((direct_atlas as u32) << 16)
            | (((tint as u32) & 0x03) << 17)
            | (((block_light as u32) & 0x0F) << 19)
            | (((sky_light as u32) & 0x0F) << 23);
        Self { word0, word1 }
    }

    /// Stamp block-ID-agnostic material flags from `BlockProps` into `word1` bits 27..=30:
    /// - bit 27: `is_emissive` (`props.light_emission > 0`)
    /// - bit 28: `is_cross_plant` (`props.shape == BlockShape::CrossPlant`)
    /// - bit 29: `is_portal` (`props.is_portal`)
    /// - bit 30: `is_cutout` (`!props.opaque && !props.is_water`)
    #[inline]
    pub fn with_props_flags(mut self, props: &rc_world::BlockProps) -> Self {
        let mut flags = 0u32;
        if props.light_emission > 0 {
            flags |= 1 << 27;
        }
        if props.shape == BlockShape::CrossPlant {
            flags |= 1 << 28;
        }
        if props.is_portal {
            flags |= 1 << 29;
        }
        if !props.opaque && !props.is_translucent {
            flags |= 1 << 30;
        }
        self.word1 |= flags;
        self
    }

    #[inline]
    pub fn with_raw_mat_flags(mut self, emissive: bool, cross_plant: bool, portal: bool, cutout: bool) -> Self {
        if emissive { self.word1 |= 1 << 27; }
        if cross_plant { self.word1 |= 1 << 28; }
        if portal { self.word1 |= 1 << 29; }
        if cutout { self.word1 |= 1 << 30; }
        self
    }

    #[inline]
    pub fn position(&self) -> (u32, u32, u32) {
        (
            self.word0 & 0x1F,
            (self.word0 >> 5) & 0x1F,
            (self.word0 >> 10) & 0x1F,
        )
    }

    #[inline]
    pub fn normal_idx(&self) -> u32 {
        (self.word0 >> 15) & 0x07
    }

    #[inline]
    pub fn ao(&self) -> u32 {
        (self.word0 >> 18) & 0x03
    }

    #[inline]
    pub fn texture_id(&self) -> u16 {
        (self.word1 & 0xFFFF) as u16
    }

    #[inline]
    pub fn is_direct_atlas(&self) -> bool {
        ((self.word1 >> 16) & 1) != 0
    }

    #[inline]
    pub fn tint_bits(&self) -> u32 {
        (self.word1 >> 17) & 0x03
    }
}

/// Generated geometry buffers for a single chunk section.
#[derive(Clone, Default, Debug)]
pub struct SectionMesh {
    pub vertices: Vec<PackedVertex>,
    pub indices: Vec<u32>,
    /// Optional translucent geometry (e.g. water) rendered in a second alpha-blended pass.
    pub water_vertices: Vec<PackedVertex>,
    pub water_indices: Vec<u32>,
}

impl SectionMesh {
    #[inline]
    pub fn quad_count(&self) -> usize {
        (self.indices.len() + self.water_indices.len()) / 6
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty() && self.water_indices.is_empty()
    }

    #[inline]
    pub fn byte_size(&self) -> usize {
        (self.vertices.len() + self.water_vertices.len()) * std::mem::size_of::<PackedVertex>()
            + (self.indices.len() + self.water_indices.len()) * std::mem::size_of::<u32>()
    }

    /// Release excess `Vec` doubling slack once a section mesh is finalized for caching.
    pub fn shrink_to_fit(&mut self) {
        self.vertices.shrink_to_fit();
        self.indices.shrink_to_fit();
        self.water_vertices.shrink_to_fit();
        self.water_indices.shrink_to_fit();
    }

    /// Sort translucent water quads back-to-front relative to section-local camera coordinates.
    pub fn sort_water_quads_back_to_front(&mut self, cam_local: [f32; 3]) {
        let quad_count = self.water_indices.len() / 6;
        if quad_count <= 1 {
            return;
        }
        let mut quads: Vec<(f32, [u32; 6])> = Vec::with_capacity(quad_count);
        for q in 0..quad_count {
            let base = q * 6;
            let idx = [
                self.water_indices[base],
                self.water_indices[base + 1],
                self.water_indices[base + 2],
                self.water_indices[base + 3],
                self.water_indices[base + 4],
                self.water_indices[base + 5],
            ];
            if (idx[0] as usize) >= self.water_vertices.len() || (idx[2] as usize) >= self.water_vertices.len() {
                continue;
            }
            let v0 = self.water_vertices[idx[0] as usize].position();
            let v2 = self.water_vertices[idx[2] as usize].position();
            let cx = (v0.0 + v2.0) as f32 * 0.5 - cam_local[0];
            let cy = (v0.1 + v2.1) as f32 * 0.5 - cam_local[1];
            let cz = (v0.2 + v2.2) as f32 * 0.5 - cam_local[2];
            quads.push((cx * cx + cy * cy + cz * cz, idx));
        }
        quads.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.water_indices.clear();
        for (_, idx) in quads {
            self.water_indices.extend_from_slice(&idx);
        }
    }
}

struct FaceDef {
    dir: [i32; 3],
    /// Four quad corners in CCW order relative to block origin.
    corners: [[u32; 3]; 4],
    /// Tangent axes used for neighbor-based ambient occlusion sampling.
    u_axis: [i32; 3],
    v_axis: [i32; 3],
}

const FACES: [FaceDef; 6] = [
    // +X (East)
    FaceDef {
        dir: [1, 0, 0],
        corners: [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]],
        u_axis: [0, 0, 1],
        v_axis: [0, 1, 0],
    },
    // -X (West)
    FaceDef {
        dir: [-1, 0, 0],
        corners: [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
        u_axis: [0, 0, 1],
        v_axis: [0, 1, 0],
    },
    // +Y (Up)
    FaceDef {
        dir: [0, 1, 0],
        corners: [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]],
        u_axis: [1, 0, 0],
        v_axis: [0, 0, 1],
    },
    // -Y (Down)
    FaceDef {
        dir: [0, -1, 0],
        corners: [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
        u_axis: [1, 0, 0],
        v_axis: [0, 0, 1],
    },
    // +Z (South)
    FaceDef {
        dir: [0, 0, 1],
        corners: [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
        u_axis: [1, 0, 0],
        v_axis: [0, 1, 0],
    },
    // -Z (North)
    FaceDef {
        dir: [0, 0, -1],
        corners: [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
        u_axis: [1, 0, 0],
        v_axis: [0, 1, 0],
    },
];

/// Diagnostic & profiling statistics emitted alongside a built `SectionMesh`.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MeshStats {
    pub solid_quads: usize,
    pub translucent_quads: usize,
    pub culled_faces: usize,
    pub vertices: usize,
    pub indices: usize,
    pub approx_bytes: usize,
}

const PADDED_DIM: usize = SECTION_SIZE + 2; // 18
const PADDED_SLICE: usize = PADDED_DIM * PADDED_DIM; // 324
const PADDED_VOL: usize = PADDED_DIM * PADDED_DIM * PADDED_DIM; // 5832

#[inline]
fn padded_idx(px: usize, py: usize, pz: usize) -> usize {
    py * PADDED_SLICE + pz * PADDED_DIM + px
}

/// Populate a stack-allocated 18×18×18 neighborhood (center + 26 neighbors) with at most 27
/// `World::section` lookups, eliminating ~200k HashMap queries per section in `mesh_section`.
fn build_padded_neighborhood(
    world: &World,
    registry: &BlockRegistry,
    section_pos: SectionPos,
    center: &rc_world::ChunkSection,
) -> ([BlockStateId; PADDED_VOL], [bool; PADDED_VOL]) {
    let mut blocks = [BlockStateId::AIR; PADDED_VOL];
    let mut opaque = [false; PADDED_VOL];

    // 1. Center 16×16×16 interior (zero HashMap lookups)
    for y in 0..SECTION_SIZE {
        for z in 0..SECTION_SIZE {
            let row = padded_idx(1, y + 1, z + 1);
            for x in 0..SECTION_SIZE {
                let st = center.get(x, y, z);
                if st != BlockStateId::AIR {
                    blocks[row + x] = st;
                    opaque[row + x] = registry.is_opaque(st);
                }
            }
        }
    }

    // 2. 26 neighbor borders (6 faces, 12 edges, 8 corners)
    for dy in -1i32..=1 {
        let (py_range, sy_offset) = match dy {
            -1 => (0..1usize, 15usize),
            0 => (1..17usize, 0usize),
            _ => (17..18usize, 0usize),
        };
        for dz in -1i32..=1 {
            let (pz_range, sz_offset) = match dz {
                -1 => (0..1usize, 15usize),
                0 => (1..17usize, 0usize),
                _ => (17..18usize, 0usize),
            };
            for dx in -1i32..=1 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let npos = SectionPos::new(section_pos.x + dx, section_pos.y + dy, section_pos.z + dz);
                let Some(nsec) = world.section(npos) else {
                    continue;
                };
                if nsec.is_empty() {
                    continue;
                }
                let (px_range, sx_offset) = match dx {
                    -1 => (0..1usize, 15usize),
                    0 => (1..17usize, 0usize),
                    _ => (17..18usize, 0usize),
                };
                for py in py_range.clone() {
                    let sy = if dy == 0 { py - 1 } else { sy_offset };
                    for pz in pz_range.clone() {
                        let sz = if dz == 0 { pz - 1 } else { sz_offset };
                        let base = padded_idx(0, py, pz);
                        for px in px_range.clone() {
                            let sx = if dx == 0 { px - 1 } else { sx_offset };
                            let st = nsec.get(sx, sy, sz);
                            if st != BlockStateId::AIR {
                                blocks[base + px] = st;
                                opaque[base + px] = registry.is_opaque(st);
                            }
                        }
                    }
                }
            }
        }
    }

    (blocks, opaque)
}

#[inline]
fn is_utility_name(short: &str) -> bool {
    matches!(
        short,
        "enchanting_table"
            | "anvil"
            | "chipped_anvil"
            | "damaged_anvil"
            | "cauldron"
            | "water_cauldron"
            | "lava_cauldron"
            | "powder_snow_cauldron"
            | "campfire"
            | "soul_campfire"
    ) || short.ends_with("_trapdoor")
}

/// Build a culled, AO-lit mesh for `section_pos`.
pub fn mesh_section(world: &World, registry: &BlockRegistry, section_pos: SectionPos) -> SectionMesh {
    mesh_section_with_stats(world, registry, section_pos).0
}

/// Build a culled, AO-lit mesh for `section_pos` along with `MeshStats` (solid/translucent quads,
/// culled face count, and byte footprint).
pub fn mesh_section_with_stats(
    world: &World,
    registry: &BlockRegistry,
    section_pos: SectionPos,
) -> (SectionMesh, MeshStats) {
    mesh_section_with_light_sampler(world, registry, section_pos, world)
}

/// Build a culled, smooth-lit & AO mesh using an explicit [`lighting::LightSampler`] (e.g. a
/// snapshotted `LightMap` or server-synced light cache) backed by a per-section `18×18×18`
/// [`lighting::PaddedLightCache`].
pub fn mesh_section_with_light_sampler<L: lighting::LightSampler>(
    world: &World,
    registry: &BlockRegistry,
    section_pos: SectionPos,
    light_sampler: &L,
) -> (SectionMesh, MeshStats) {
    let Some(section) = world.section(section_pos) else {
        return (SectionMesh::default(), MeshStats::default());
    };
    if section.is_empty() {
        return (SectionMesh::default(), MeshStats::default());
    }

    // Pre-size solid buffers to avoid repeated Vec doubling allocations on typical terrain sections.
    let mut mesh = SectionMesh {
        vertices: Vec::with_capacity(1024),
        indices: Vec::with_capacity(1536),
        water_vertices: Vec::new(),
        water_indices: Vec::new(),
    };
    let (padded_blocks, padded_opaque) = build_padded_neighborhood(world, registry, section_pos, section);
    let padded_light = lighting::PaddedLightCache::from_sampler(section_pos, light_sampler);
    let mut culled_faces = 0usize;

    let base_x = section_pos.x * SECTION_SIZE as i32;
    let base_y = section_pos.y * SECTION_SIZE as i32;
    let base_z = section_pos.z * SECTION_SIZE as i32;

    for y in 0..SECTION_SIZE {
        let py = y + 1;
        for z in 0..SECTION_SIZE {
            let pz = z + 1;
            let row_idx = padded_idx(1, py, pz);
            for x in 0..SECTION_SIZE {
                let state = padded_blocks[row_idx + x];
                if state == BlockStateId::AIR {
                    continue;
                }
                let px = x + 1;
                let props = registry.get(state);
                let wx = base_x + x as i32;
                let wy = base_y + y as i32;
                let wz = base_z + z as i32;

                // Fast-path: skip string comparisons for opaque full cubes (~95% of terrain).
                let is_utility = if !props.opaque {
                    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                    is_utility_name(short)
                } else {
                    false
                };
                if is_utility
                {
                    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                    let (sky_l, blk_l) = padded_light.get(px, py, pz);
                    let blk_l = blk_l.max(props.light_emission);
                    emit_utility_block(
                        &mut mesh.vertices,
                        &mut mesh.indices,
                        x as u32,
                        y as u32,
                        z as u32,
                        props,
                        short,
                        sky_l,
                        blk_l,
                    );
                    continue;
                }

                match props.shape {
                    BlockShape::Empty => {
                        continue;
                    }
                    BlockShape::WallShelf => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_wall_shelf(
                            &mut mesh.vertices,
                            &mut mesh.indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            props,
                            sky_l,
                            blk_l,
                        );
                        continue;
                    }
                    BlockShape::CrossPlant => {
                        let (tex_id, direct) = props.tile_for_face(0);
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_cross_quads(
                            &mut mesh.vertices,
                            &mut mesh.indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            tex_id,
                            direct,
                            props.tint,
                            sky_l,
                            blk_l,
                        );
                        continue;
                    }
                    BlockShape::Torch => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_torch_column(
                            &mut mesh.vertices,
                            &mut mesh.indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            props,
                            sky_l,
                            blk_l,
                        );
                        continue;
                    }
                    BlockShape::SlabBottom | BlockShape::SlabTop | BlockShape::Bed => {
                        let is_top = props.shape == BlockShape::SlabTop;
                        let (sky_l, blk_l) = padded_light.get(px, py + 1, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_slab(
                            &mut mesh.vertices,
                            &mut mesh.indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            props,
                            is_top,
                            sky_l,
                            blk_l,
                        );
                        continue;
                    }
                    BlockShape::Stair => {
                        let (sky_l, blk_l) = padded_light.get(px, py + 1, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_stair(&mut mesh.vertices, &mut mesh.indices, x as u32, y as u32, z as u32, props, sky_l, blk_l);
                        continue;
                    }
                    BlockShape::Door => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_door(&mut mesh.vertices, &mut mesh.indices, x as u32, y as u32, z as u32, props, sky_l, blk_l);
                        continue;
                    }
                    BlockShape::RedstoneWire => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_flat_layer(&mut mesh.vertices, &mut mesh.indices, x as u32, y as u32, z as u32, props, sky_l, blk_l);
                        continue;
                    }
                    BlockShape::Fence => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_fence_connected(
                            world,
                            registry,
                            wx,
                            wy,
                            wz,
                            &mut mesh.vertices,
                            &mut mesh.indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            props,
                            sky_l,
                            blk_l,
                        );
                        continue;
                    }
                    BlockShape::Portal => {
                        let (tex_id, direct) = props.tile_for_face(0);
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        // Orient thin centered plane along X if adjacent X neighbors are portal/solid, else along Z.
                        let nx_l = world.get_block(wx - 1, wy, wz);
                        let nx_r = world.get_block(wx + 1, wy, wz);
                        let along_x = nx_l == state || nx_r == state
                            || registry.is_opaque(nx_l) || registry.is_opaque(nx_r);
                        emit_portal_pane(
                            &mut mesh.water_vertices,
                            &mut mesh.water_indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            tex_id,
                            direct,
                            along_x,
                            sky_l,
                            blk_l,
                        );
                        continue;
                    }
                    BlockShape::Lantern => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_lantern(&mut mesh.vertices, &mut mesh.indices, x as u32, y as u32, z as u32, props, sky_l, blk_l);
                        continue;
                    }
                    BlockShape::Pane => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        let (target_verts, target_indices) = if props.is_translucent {
                            (&mut mesh.water_vertices, &mut mesh.water_indices)
                        } else {
                            (&mut mesh.vertices, &mut mesh.indices)
                        };
                        emit_pane_connected(
                            world,
                            registry,
                            wx,
                            wy,
                            wz,
                            target_verts,
                            target_indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            props,
                            sky_l,
                            blk_l,
                        );
                        continue;
                    }
                    BlockShape::FullCube => {}
                }

                for (face_idx, face) in FACES.iter().enumerate() {
                    let npx = (px as i32 + face.dir[0]) as usize;
                    let npy = (py as i32 + face.dir[1]) as usize;
                    let npz = (pz as i32 + face.dir[2]) as usize;
                    let n_pidx = padded_idx(npx, npy, npz);
                    let neighbor = padded_blocks[n_pidx];

                    // Cull hidden faces against opaque neighbors, identical non-opaque states,
                    // or same-material translucent neighbors (water levels, ice, matching stained glass).
                    let cull_same_translucent = if props.is_translucent && neighbor != BlockStateId::AIR {
                        if neighbor == state {
                            true
                        } else {
                            let nprops = registry.get(neighbor);
                            (props.is_water && nprops.is_water)
                                || (nprops.is_translucent
                                    && (props.canonical_state == nprops.canonical_state
                                        || props.name == nprops.name))
                        }
                    } else {
                        !props.opaque && neighbor == state
                    };
                    if padded_opaque[n_pidx] || cull_same_translucent {
                        culled_faces += 1;
                        continue;
                    }


                    let (tex_id, direct) = props.tile_for_face(face_idx);
                    let (target_verts, target_indices) = if props.is_translucent {
                        (&mut mesh.water_vertices, &mut mesh.water_indices)
                    } else {
                        (&mut mesh.vertices, &mut mesh.indices)
                    };
                    let v_base = target_verts.len() as u32;
                    let center_light = padded_light.get(npx, npy, npz);
                    let mut quad_samples = [lighting::VertexLightSample {
                        ao: 3,
                        sky_light: center_light.0,
                        block_light: center_light.1,
                    }; 4];

                    for (c_idx, corner) in face.corners.iter().enumerate() {
                        let su = if dot_axis(corner, face.u_axis) > 0 { 1 } else { -1 };
                        let sv = if dot_axis(corner, face.v_axis) > 0 { 1 } else { -1 };

                        let s1_px = (npx as i32 + face.u_axis[0] * su) as usize;
                        let s1_py = (npy as i32 + face.u_axis[1] * su) as usize;
                        let s1_pz = (npz as i32 + face.u_axis[2] * su) as usize;

                        let s2_px = (npx as i32 + face.v_axis[0] * sv) as usize;
                        let s2_py = (npy as i32 + face.v_axis[1] * sv) as usize;
                        let s2_pz = (npz as i32 + face.v_axis[2] * sv) as usize;

                        let cr_px = (npx as i32 + face.u_axis[0] * su + face.v_axis[0] * sv) as usize;
                        let cr_py = (npy as i32 + face.u_axis[1] * su + face.v_axis[1] * sv) as usize;
                        let cr_pz = (npz as i32 + face.u_axis[2] * su + face.v_axis[2] * sv) as usize;

                        let s1 = padded_opaque[padded_idx(s1_px, s1_py, s1_pz)];
                        let s2 = padded_opaque[padded_idx(s2_px, s2_py, s2_pz)];
                        let cr = padded_opaque[padded_idx(cr_px, cr_py, cr_pz)];

                        let sample = lighting::sample_smooth_vertex_light(
                            center_light,
                            s1,
                            padded_light.get(s1_px, s1_py, s1_pz),
                            s2,
                            padded_light.get(s2_px, s2_py, s2_pz),
                            cr,
                            padded_light.get(cr_px, cr_py, cr_pz),
                            props.light_emission,
                        );
                        quad_samples[c_idx] = sample;

                        target_verts.push(PackedVertex::pack_lit(
                            x as u32 + corner[0],
                            y as u32 + corner[1],
                            z as u32 + corner[2],
                            face_idx as u32,
                            sample.ao,
                            c_idx as u32,
                            tex_id,
                            direct,
                            props.tint,
                            false,
                            sample.sky_light,
                            sample.block_light,
                        ).with_props_flags(props));
                    }

                    // Flip quad diagonal when AO or smooth-light interpolation is anisotropic.
                    let quad_light = lighting::QuadLightSamples { corners: quad_samples };
                    if !quad_light.flip_diagonal() {
                        target_indices.extend_from_slice(&[
                            v_base,
                            v_base + 1,
                            v_base + 2,
                            v_base,
                            v_base + 2,
                            v_base + 3,
                        ]);
                    } else {
                        target_indices.extend_from_slice(&[
                            v_base + 1,
                            v_base + 2,
                            v_base + 3,
                            v_base + 1,
                            v_base + 3,
                            v_base,
                        ]);
                    }
                }
            }
        }
    }

    mesh.shrink_to_fit();
    let stats = MeshStats {
        solid_quads: mesh.indices.len() / 6,
        translucent_quads: mesh.water_indices.len() / 6,
        culled_faces,
        vertices: mesh.vertices.len() + mesh.water_vertices.len(),
        indices: mesh.indices.len() + mesh.water_indices.len(),
        approx_bytes: mesh.byte_size(),
    };
    (mesh, stats)
}

#[allow(clippy::too_many_arguments)]
fn emit_portal_pane(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    tex_id: u16,
    direct: bool,
    along_x: bool,
    sky_light: u8,
    block_light: u8,
) {
    // Thin centered vertical portal sheet (half_z=1 when along X, half_x=1 when along Z), double-sided.
    let (planes, normals, half_bit): ([[[u32; 3]; 4]; 2], [u32; 2], u32) = if along_x {
        (
            [
                [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]],
                [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
            ],
            [4, 5],
            1u32 << 24, // half_z = +0.5
        )
    } else {
        (
            [
                [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
                [[0, 0, 1], [0, 0, 0], [0, 1, 0], [0, 1, 1]],
            ],
            [0, 1],
            1u32 << 23, // half_x = +0.5
        )
    };
    for (p_idx, corners) in planes.iter().enumerate() {
        let base = verts.len() as u32;
        for (c_idx, c) in corners.iter().enumerate() {
            let mut v = PackedVertex::pack_lit(
                x + c[0],
                y + c[1],
                z + c[2],
                normals[p_idx],
                3,
                c_idx as u32,
                tex_id,
                direct,
                BlockTint::None,
                false,
                sky_light,
                block_light,
            ).with_raw_mat_flags(true, false, true, true);
            v.word0 |= half_bit;
            verts.push(v);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

fn emit_cross_quads(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    tex_id: u16,
    direct: bool,
    tint: BlockTint,
    sky_light: u8,
    block_light: u8,
) {
    // Two intersecting double-sided diagonal planes inside the 1x1x1 block cell.
    let planes: [[[u32; 3]; 4]; 4] = [
        [[0, 0, 0], [1, 0, 1], [1, 1, 1], [0, 1, 0]],
        [[1, 0, 1], [0, 0, 0], [0, 1, 0], [1, 1, 1]],
        [[1, 0, 0], [0, 0, 1], [0, 1, 1], [1, 1, 0]],
        [[0, 0, 1], [1, 0, 0], [1, 1, 0], [0, 1, 1]],
    ];
    for corners in planes {
        let base = verts.len() as u32;
        for (c_idx, c) in corners.iter().enumerate() {
            verts.push(PackedVertex::pack_lit(
                x + c[0],
                y + c[1],
                z + c[2],
                2, // +Y upward normal for even foliage lighting
                3,
                c_idx as u32,
                tex_id,
                direct,
                tint,
                false,
                sky_light,
                block_light,
            ).with_raw_mat_flags(false, true, false, true));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_slab(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    is_top: bool,
    sky_light: u8,
    block_light: u8,
) {
    for (face_idx, face) in FACES.iter().enumerate() {
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            // Map y=0..1 to [0.0..0.5] for bottom slab or [0.5..1.0] for top slab using half_y bit.
            let (cy, half_y) = if is_top {
                if corner[1] == 0 { (y, true) } else { (y + 1, false) }
            } else if corner[1] == 0 {
                (y, false)
            } else {
                (y, true)
            };
            verts.push(PackedVertex::pack_lit(
                x + corner[0],
                cy,
                z + corner[2],
                face_idx as u32,
                3,
                c_idx as u32,
                tex_id,
                direct,
                props.tint,
                half_y,
                sky_light,
                block_light,
            ).with_props_flags(props));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[inline]
fn dot_axis(corner: &[u32; 3], axis: [i32; 3]) -> i32 {
    corner[0] as i32 * axis[0] + corner[1] as i32 * axis[1] + corner[2] as i32 * axis[2]
}


/// Emit a real L-shaped Vanilla Stair (lower full half-slab + upper back half-step).
#[allow(clippy::too_many_arguments)]
fn emit_stair(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let dir = props.facing & 0x03; // 0=N(-Z), 1=S(+Z), 2=E(+X), 3=W(-X)
    let upside_down = (props.facing & 0x04) != 0;
    // 1. Base full slab (bottom for normal stairs, top for upside-down stairs)
    emit_slab(verts, indices, x, y, z, props, upside_down, sky_light, block_light);
    // 2. Step half-block oriented by `facing` & `half`
    let skip_face = if upside_down { 2 } else { 3 };
    for (face_idx, face) in FACES.iter().enumerate() {
        if face_idx == skip_face {
            continue;
        }
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            let (vy, hy) = if upside_down {
                if corner[1] == 0 { (y, false) } else { (y, true) }
            } else if corner[1] == 0 {
                (y, true)
            } else {
                (y + 1, false)
            };
            let (vx, hx, vz, hz) = match dir {
                0 => {
                    // North (-Z): step occupies z in [0.0, 0.5]
                    let (vz, hz) = if corner[2] == 0 { (z, false) } else { (z, true) };
                    (x + corner[0], false, vz, hz)
                }
                2 => {
                    // East (+X): step occupies x in [0.5, 1.0]
                    let (vx, hx) = if corner[0] == 0 { (x, true) } else { (x + 1, false) };
                    (vx, hx, z + corner[2], false)
                }
                3 => {
                    // West (-X): step occupies x in [0.0, 0.5]
                    let (vx, hx) = if corner[0] == 0 { (x, false) } else { (x, true) };
                    (vx, hx, z + corner[2], false)
                }
                _ => {
                    // South (+Z): step occupies z in [0.5, 1.0]
                    let (vz, hz) = if corner[2] == 0 { (z, true) } else { (z + 1, false) };
                    (x + corner[0], false, vz, hz)
                }
            };
            verts.push(PackedVertex::pack_sub(
                vx, vy, vz,
                face_idx as u32, 3, c_idx as u32,
                tex_id, direct, props.tint,
                hx, hy, hz, 0,
                sky_light, block_light,
            ).with_props_flags(props));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Emit a compact centered 6/16 x 9/16 x 6/16 3D prism (`sub_mode = 6`: Lantern, Flower Pot, Candle, Skull, Heavy Core).
#[allow(clippy::too_many_arguments)]
fn emit_lantern(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    for (face_idx, face) in FACES.iter().enumerate() {
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            verts.push(
                PackedVertex::pack_sub(
                    x,
                    y,
                    z,
                    face_idx as u32,
                    3,
                    c_idx as u32,
                    tex_id,
                    direct,
                    props.tint,
                    corner[0] == 1,
                    corner[1] == 1,
                    corner[2] == 1,
                    6,
                    sky_light,
                    block_light,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[inline]
fn connects_to_pane(world: &World, registry: &BlockRegistry, wx: i32, wy: i32, wz: i32) -> bool {
    let p = registry.get(world.get_block(wx, wy, wz));
    p.opaque || p.shape == BlockShape::Pane
}

/// Emit a 2/16 center post (`sub_mode = 9`) plus 2/16 connecting pane arms (`sub_mode = 7/8`)
/// toward each opaque or `BlockShape::Pane` horizontal neighbor `(x±1, y, z)` / `(x, y, z±1)`.
#[allow(clippy::too_many_arguments)]
fn emit_pane_connected(
    world: &World,
    registry: &BlockRegistry,
    wx: i32,
    wy: i32,
    wz: i32,
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let conn_e = connects_to_pane(world, registry, wx + 1, wy, wz);
    let conn_w = connects_to_pane(world, registry, wx - 1, wy, wz);
    let conn_s = connects_to_pane(world, registry, wx, wy, wz + 1);
    let conn_n = connects_to_pane(world, registry, wx, wy, wz - 1);
    let full_y = [(0, false), (1, false)];

    // Full-height 2/16 x 2/16 center post (`sub_mode = 9`)
    emit_sub_box(
        verts,
        indices,
        x,
        y,
        z,
        props,
        [(0, false), (0, true)],
        full_y,
        [(0, false), (0, true)],
        9,
        sky_light,
        block_light,
    );
    if conn_e {
        // East arm (+X): x in [0.5, 1.0], z in [0.4375, 0.5625] (`sub_mode = 7`)
        emit_sub_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [(0, true), (1, false)],
            full_y,
            [(0, false), (0, true)],
            7,
            sky_light,
            block_light,
        );
    }
    if conn_w {
        // West arm (-X): x in [0.0, 0.5], z in [0.4375, 0.5625] (`sub_mode = 7`)
        emit_sub_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [(0, false), (0, true)],
            full_y,
            [(0, false), (0, true)],
            7,
            sky_light,
            block_light,
        );
    }
    if conn_s {
        // South arm (+Z): z in [0.5, 1.0], x in [0.4375, 0.5625] (`sub_mode = 8`)
        emit_sub_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [(0, false), (0, true)],
            full_y,
            [(0, true), (1, false)],
            8,
            sky_light,
            block_light,
        );
    }
    if conn_n {
        // North arm (-Z): z in [0.0, 0.5], x in [0.4375, 0.5625] (`sub_mode = 8`)
        emit_sub_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [(0, false), (0, true)],
            full_y,
            [(0, false), (0, true)],
            8,
            sky_light,
            block_light,
        );
    }
}

/// Emit an authentic 3D 2/16 x 10/16 x 2/16 centered Vanilla Torch column (`sub_mode = 4`).
#[allow(clippy::too_many_arguments)]
fn emit_torch_column(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let (tex_id, direct) = props.tile_for_face(0);
    for (face_idx, face) in FACES.iter().enumerate() {
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            verts.push(PackedVertex::pack_sub(
                x,
                y,
                z,
                face_idx as u32,
                3,
                c_idx as u32,
                tex_id,
                direct,
                props.tint,
                corner[0] == 1,
                corner[1] == 1,
                corner[2] == 1,
                4,
                sky_light,
                block_light,
            ).with_props_flags(props));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Emit a thin 3/16 Vanilla Door leaf flush against the facing edge.
/// Repo facing convention: 0=North(-Z), 1=South(+Z), 2=East(+X), 3=West(-X).
#[allow(clippy::too_many_arguments)]
fn emit_door(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let dir = props.facing & 0x03;
    for (face_idx, face) in FACES.iter().enumerate() {
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            let (vx, hx, vz, hz, sub) = match dir {
                0 => {
                    // North (-Z): z in [0.0, 0.1875]
                    let sub = if corner[2] == 1 { 2u32 } else { 0u32 };
                    (x + corner[0], false, z, false, sub)
                }
                1 => {
                    // South (+Z): z in [0.6875, 1.0] (flush against +Z edge)
                    if corner[2] == 0 {
                        (x + corner[0], false, z, true, 2u32)
                    } else {
                        (x + corner[0], false, z + 1, false, 0u32)
                    }
                }
                2 => {
                    // East (+X): x in [0.6875, 1.0] (flush against +X edge via sub_mode = 10)
                    if corner[0] == 0 {
                        (x, true, z + corner[2], false, 10u32)
                    } else {
                        (x + 1, false, z + corner[2], false, 0u32)
                    }
                }
                _ => {
                    // West (-X): x in [0.0, 0.1875] (via sub_mode = 10)
                    let sub = if corner[0] == 1 { 10u32 } else { 0u32 };
                    (x, false, z + corner[2], false, sub)
                }
            };
            verts.push(
                PackedVertex::pack_sub(
                    vx,
                    y + corner[1],
                    vz,
                    face_idx as u32,
                    3,
                    c_idx as u32,
                    tex_id,
                    direct,
                    props.tint,
                    hx,
                    false,
                    hz,
                    sub,
                    sky_light,
                    block_light,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Emit a wall-attached horizontal shelf bracket (e.g. 26.4.1 `shelf_mushroom` on tree trunks).
/// Occupies y in [0.50, 0.6875] (`sub_mode = 5` adds +0.1875 Y) and half-depth attached to the trunk wall.
#[allow(clippy::too_many_arguments)]
fn emit_wall_shelf(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let dir = props.facing & 0x03; // 0=N(-Z), 1=S(+Z), 2=E(+X), 3=W(-X)
    for (face_idx, face) in FACES.iter().enumerate() {
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            let sub = if corner[1] == 1 { 5u32 } else { 0u32 };
            let (vx, hx, vz, hz) = match dir {
                0 => {
                    // Facing North (-Z): attached to South (+Z) wall -> z in [0.5, 1.0]
                    let (vz, hz) = if corner[2] == 0 { (z, true) } else { (z + 1, false) };
                    (x + corner[0], false, vz, hz)
                }
                1 => {
                    // Facing South (+Z): attached to North (-Z) wall -> z in [0.0, 0.5]
                    let (vz, hz) = if corner[2] == 0 { (z, false) } else { (z, true) };
                    (x + corner[0], false, vz, hz)
                }
                2 => {
                    // Facing East (+X): attached to West (-X) wall -> x in [0.0, 0.5]
                    let (vx, hx) = if corner[0] == 0 { (x, false) } else { (x, true) };
                    (vx, hx, z + corner[2], false)
                }
                _ => {
                    // Facing West (-X): attached to East (+X) wall -> x in [0.5, 1.0]
                    let (vx, hx) = if corner[0] == 0 { (x, true) } else { (x + 1, false) };
                    (vx, hx, z + corner[2], false)
                }
            };
            verts.push(
                PackedVertex::pack_sub(
                    vx,
                    y,
                    vz,
                    face_idx as u32,
                    3,
                    c_idx as u32,
                    tex_id,
                    direct,
                    props.tint,
                    hx,
                    true,
                    hz,
                    sub,
                    sky_light,
                    block_light,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Emit a flat 1/16 height Vanilla layer (Redstone wire, carpet, rail, pressure plate).
#[allow(clippy::too_many_arguments)]
fn emit_flat_layer(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let (tex_id, direct) = props.tile_for_face(2);
    let base = verts.len() as u32;
    for (c_idx, corner) in FACES[2].corners.iter().enumerate() {
        verts.push(PackedVertex::pack_sub(
            x + corner[0], y, z + corner[2],
            2, 3, c_idx as u32,
            tex_id, direct, props.tint,
            false, false, false, 1, // +0.0625 Y
            sky_light, block_light,
        ).with_props_flags(props));
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Emit a centered 4/16 Vanilla Fence post (`sub_mode = 3`).
#[allow(clippy::too_many_arguments)]
fn emit_fence(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    for (face_idx, face) in FACES.iter().enumerate() {
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            verts.push(PackedVertex::pack_sub(
                x, y + corner[1], z,
                face_idx as u32, 3, c_idx as u32,
                tex_id, direct, props.tint,
                corner[0] == 1, false, corner[2] == 1, 3, // centered 0.375..0.625 post inset in shader
                sky_light, block_light,
            ).with_props_flags(props));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[inline]
fn connects_to_fence(world: &World, registry: &BlockRegistry, wx: i32, wy: i32, wz: i32) -> bool {
    let p = registry.get(world.get_block(wx, wy, wz));
    p.opaque || p.shape == BlockShape::Fence
}

/// Emit a centered 4/16 fence post plus exact Vanilla lower (0.25..0.4375) and upper (0.75..0.9375)
/// horizontal rails (`sub_mode = 12..=15`) connecting to opaque or `BlockShape::Fence` neighbors.
#[allow(clippy::too_many_arguments)]
fn emit_fence_connected(
    world: &World,
    registry: &BlockRegistry,
    wx: i32,
    wy: i32,
    wz: i32,
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    emit_fence(verts, indices, x, y, z, props, sky_light, block_light);

    let dirs = [
        (1i32, 0i32, connects_to_fence(world, registry, wx + 1, wy, wz)),
        (-1, 0, connects_to_fence(world, registry, wx - 1, wy, wz)),
        (0, 1, connects_to_fence(world, registry, wx, wy, wz + 1)),
        (0, -1, connects_to_fence(world, registry, wx, wy, wz - 1)),
    ];

    for (dx, dz, connected) in dirs {
        if !connected {
            continue;
        }
        let along_x = dx != 0;
        let (bot_sub, top_sub) = if along_x { (15u32, 13u32) } else { (14u32, 12u32) };
        for rail_upper in [false, true] {
            for (face_idx, face) in FACES.iter().enumerate() {
                let (tex_id, direct) = props.tile_for_face(face_idx);
                let base = verts.len() as u32;
                for (c_idx, corner) in face.corners.iter().enumerate() {
                    let sub = if corner[1] == 0 { bot_sub } else { top_sub };
                    let (vx, hx, vz, hz) = if dx > 0 {
                        let (vx, hx) = if corner[0] == 0 { (x, true) } else { (x + 1, false) };
                        (vx, hx, z, corner[2] == 1)
                    } else if dx < 0 {
                        let (vx, hx) = if corner[0] == 0 { (x, false) } else { (x, true) };
                        (vx, hx, z, corner[2] == 1)
                    } else if dz > 0 {
                        let (vz, hz) = if corner[2] == 0 { (z, true) } else { (z + 1, false) };
                        (x, corner[0] == 1, vz, hz)
                    } else {
                        let (vz, hz) = if corner[2] == 0 { (z, false) } else { (z, true) };
                        (x, corner[0] == 1, vz, hz)
                    };
                    verts.push(
                        PackedVertex::pack_sub(
                            vx,
                            y,
                            vz,
                            face_idx as u32,
                            3,
                            c_idx as u32,
                            tex_id,
                            direct,
                            props.tint,
                            hx,
                            rail_upper,
                            hz,
                            sub,
                            sky_light,
                            block_light,
                        )
                        .with_props_flags(props),
                    );
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
    }
}

/// Emit a single sub-voxel box inside `[x..=x+1, y..=y+1, z..=z+1]`.
#[allow(clippy::too_many_arguments)]
fn emit_sub_box(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    x_bounds: [(u32, bool); 2],
    y_bounds: [(u32, bool); 2],
    z_bounds: [(u32, bool); 2],
    sub_mode: u32,
    sky_light: u8,
    block_light: u8,
) {
    for (face_idx, face) in FACES.iter().enumerate() {
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            let (dx, hx) = x_bounds[corner[0] as usize];
            let (dy, hy) = y_bounds[corner[1] as usize];
            let (dz, hz) = z_bounds[corner[2] as usize];
            verts.push(
                PackedVertex::pack_sub(
                    x + dx,
                    y + dy,
                    z + dz,
                    face_idx as u32,
                    3,
                    c_idx as u32,
                    tex_id,
                    direct,
                    props.tint,
                    hx,
                    hy,
                    hz,
                    sub_mode,
                    sky_light,
                    block_light,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Emit distinct multi-box shapes for utility blocks (`enchanting_table`, `anvil`,
/// `cauldron`, `campfire`/`soul_campfire`, and `*_trapdoor`).
#[allow(clippy::too_many_arguments)]
fn emit_utility_block(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    short: &str,
    sky_light: u8,
    block_light: u8,
) {
    let full = [(0, false), (1, false)];
    if short == "enchanting_table" {
        // Exact 3/4-height table: y in [0.0, 0.75] (bottom sub=0, top half_y=true + sub=11)
        for (face_idx, face) in FACES.iter().enumerate() {
            let (tex_id, direct) = props.tile_for_face(face_idx);
            let base = verts.len() as u32;
            for (c_idx, corner) in face.corners.iter().enumerate() {
                let (hy, sub) = if corner[1] == 0 { (false, 0u32) } else { (true, 11u32) };
                verts.push(
                    PackedVertex::pack_sub(
                        x + corner[0],
                        y,
                        z + corner[2],
                        face_idx as u32,
                        3,
                        c_idx as u32,
                        tex_id,
                        direct,
                        props.tint,
                        false,
                        hy,
                        false,
                        sub,
                        sky_light,
                        block_light,
                    )
                    .with_props_flags(props),
                );
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    } else if matches!(short, "anvil" | "chipped_anvil" | "damaged_anvil") {
        // 3-tier anvil: lower base (0..0.25), narrow 4/16 neck (0.25..0.5), top face (0.5..1.0)
        for (face_idx, face) in FACES.iter().enumerate() {
            let (tex_id, direct) = props.tile_for_face(face_idx);
            let base = verts.len() as u32;
            for (c_idx, corner) in face.corners.iter().enumerate() {
                let sub = if corner[1] == 0 { 0u32 } else { 11u32 };
                verts.push(
                    PackedVertex::pack_sub(
                        x + corner[0],
                        y,
                        z + corner[2],
                        face_idx as u32,
                        3,
                        c_idx as u32,
                        tex_id,
                        direct,
                        props.tint,
                        false,
                        false,
                        false,
                        sub,
                        sky_light,
                        block_light,
                    )
                    .with_props_flags(props),
                );
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        // Narrow 4/16 neck (0..0.5)
        emit_sub_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [(0, false), (0, true)],
            [(0, false), (0, true)],
            [(0, false), (0, true)],
            3,
            sky_light,
            block_light,
        );
        // Heavy top anvil head (0.5..1.0)
        emit_sub_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            full,
            [(0, true), (1, false)],
            full,
            0,
            sky_light,
            block_light,
        );
    } else if matches!(
        short,
        "cauldron" | "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron"
    ) {
        // Hollow cauldron basin: bottom floor (0..0.25) + 4 thin perimeter walls
        for (face_idx, face) in FACES.iter().enumerate() {
            let (tex_id, direct) = props.tile_for_face(face_idx);
            let base = verts.len() as u32;
            for (c_idx, corner) in face.corners.iter().enumerate() {
                let sub = if corner[1] == 0 { 0u32 } else { 11u32 };
                verts.push(
                    PackedVertex::pack_sub(
                        x + corner[0],
                        y,
                        z + corner[2],
                        face_idx as u32,
                        3,
                        c_idx as u32,
                        tex_id,
                        direct,
                        props.tint,
                        false,
                        false,
                        false,
                        sub,
                        sky_light,
                        block_light,
                    )
                    .with_props_flags(props),
                );
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        // North wall (z: 0..0.1875) & South wall (z: 0.6875..1.0)
        for wall_south in [false, true] {
            for (face_idx, face) in FACES.iter().enumerate() {
                let (tex_id, direct) = props.tile_for_face(face_idx);
                let base = verts.len() as u32;
                for (c_idx, corner) in face.corners.iter().enumerate() {
                    let (vz, hz, sub) = if !wall_south {
                        (z, false, if corner[2] == 1 { 2u32 } else { 0u32 })
                    } else if corner[2] == 0 {
                        (z, true, 2u32)
                    } else {
                        (z + 1, false, 0u32)
                    };
                    verts.push(
                        PackedVertex::pack_sub(
                            x + corner[0],
                            y + corner[1],
                            vz,
                            face_idx as u32,
                            3,
                            c_idx as u32,
                            tex_id,
                            direct,
                            props.tint,
                            false,
                            false,
                            hz,
                            sub,
                            sky_light,
                            block_light,
                        )
                        .with_props_flags(props),
                    );
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
        // West wall (x: 0..0.1875) & East wall (x: 0.6875..1.0)
        for wall_east in [false, true] {
            for (face_idx, face) in FACES.iter().enumerate() {
                let (tex_id, direct) = props.tile_for_face(face_idx);
                let base = verts.len() as u32;
                for (c_idx, corner) in face.corners.iter().enumerate() {
                    let (vx, hx, sub) = if !wall_east {
                        (x, false, if corner[0] == 1 { 10u32 } else { 0u32 })
                    } else if corner[0] == 0 {
                        (x, true, 10u32)
                    } else {
                        (x + 1, false, 0u32)
                    };
                    verts.push(
                        PackedVertex::pack_sub(
                            vx,
                            y + corner[1],
                            z + corner[2],
                            face_idx as u32,
                            3,
                            c_idx as u32,
                            tex_id,
                            direct,
                            props.tint,
                            hx,
                            false,
                            false,
                            sub,
                            sky_light,
                            block_light,
                        )
                        .with_props_flags(props),
                    );
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
    } else if matches!(short, "campfire" | "soul_campfire") {
        // Crossed log bed (y: 0..0.50 via crossed 2/16 beams sub_mode = 7 & 8)
        emit_sub_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            full,
            [(0, false), (0, true)],
            [(0, false), (0, true)],
            7,
            sky_light,
            block_light,
        );
        emit_sub_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [(0, false), (0, true)],
            [(0, false), (0, true)],
            full,
            8,
            sky_light,
            block_light,
        );
    } else {
        // Trapdoor: bottom (y: 0..0.1875) or top (`SlabTop`, y: 0.75..1.0)
        let is_top = props.shape == BlockShape::SlabTop;
        for (face_idx, face) in FACES.iter().enumerate() {
            let (tex_id, direct) = props.tile_for_face(face_idx);
            let base = verts.len() as u32;
            for (c_idx, corner) in face.corners.iter().enumerate() {
                let (vy, hy, sub) = if is_top {
                    if corner[1] == 0 {
                        (y, true, 11u32) // y + 0.75
                    } else {
                        (y + 1, false, 0u32) // y + 1.0
                    }
                } else {
                    (y, false, if corner[1] == 1 { 5u32 } else { 0u32 })
                };
                verts.push(
                    PackedVertex::pack_sub(
                        x + corner[0],
                        vy,
                        z + corner[2],
                        face_idx as u32,
                        3,
                        c_idx as u32,
                        tex_id,
                        direct,
                        props.tint,
                        false,
                        hy,
                        false,
                        sub,
                        sky_light,
                        block_light,
                    )
                    .with_props_flags(props),
                );
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lantern_and_pane_shapes_emit_sub_modes_6_and_7() {
        let sample = r##"{
            "minecraft:air": { "states": [ { "id": 0 } ] },
            "minecraft:lantern": { "states": [ { "id": 1 } ] },
            "minecraft:iron_bars": { "states": [ { "id": 2 } ] }
        }"##;
        let reg = BlockRegistry::from_vanilla_blocks_json(sample, |_| Some(55)).unwrap();
        assert_eq!(reg.get(rc_world::BlockStateId(1)).shape, BlockShape::Lantern);
        assert_eq!(reg.get(rc_world::BlockStateId(2)).shape, BlockShape::Pane);
        let mut world = World::new();
        world.set_block(2, 2, 2, rc_world::BlockStateId(1));
        world.set_block(6, 2, 2, rc_world::BlockStateId(2));
        let mesh = mesh_section(&world, &reg, SectionPos::new(0, 0, 0));
        assert_eq!(mesh.vertices.len(), 48);
        let lantern_sub_modes = mesh.vertices.iter().filter(|v| ((v.word0 >> 25) & 0x0F) == 6).count();
        let pane_post_sub_modes = mesh.vertices.iter().filter(|v| ((v.word0 >> 25) & 0x0F) == 9).count();
        assert_eq!(lantern_sub_modes, 24);
        assert_eq!(pane_post_sub_modes, 24);
    }

    #[test]
    fn v72_connected_fences_panes_doors_and_utility_blocks() {
        let sample = r##"{
            "minecraft:air": { "states": [ { "id": 0 } ] },
            "minecraft:stone": { "states": [ { "id": 1 } ] },
            "minecraft:oak_fence": { "states": [ { "id": 2 } ] },
            "minecraft:glass_pane": { "states": [ { "id": 3 } ] },
            "minecraft:enchanting_table": { "states": [ { "id": 4 } ] },
            "minecraft:anvil": { "states": [ { "id": 5 } ] },
            "minecraft:cauldron": { "states": [ { "id": 6 } ] }
        }"##;
        let reg = BlockRegistry::from_vanilla_blocks_json(sample, |_| Some(55)).unwrap();
        let mut world = World::new();
        // Adjacent fence + stone => post (24) + 2 rails (48) = 72 verts for fence + stone faces
        world.set_block(2, 2, 2, rc_world::BlockStateId(2));
        world.set_block(3, 2, 2, rc_world::BlockStateId(2));
        let mesh = mesh_section(&world, &reg, SectionPos::new(0, 0, 0));
        let rail_verts = mesh.vertices.iter().filter(|v| matches!((v.word0 >> 25) & 0x0F, 12..=15)).count();
        assert_eq!(rail_verts, 96); // 2 fences * 2 rails * 24 verts

        // Connected glass pane (E-W) => center posts (sub 9) + X arms (sub 7)
        let mut w2 = World::new();
        w2.set_block(4, 2, 4, rc_world::BlockStateId(3));
        w2.set_block(5, 2, 4, rc_world::BlockStateId(3));
        let m2 = mesh_section(&w2, &reg, SectionPos::new(0, 0, 0));
        let x_arms = m2.vertices.iter().filter(|v| ((v.word0 >> 25) & 0x0F) == 7).count();
        assert_eq!(x_arms, 48);

        // Utility blocks: enchanting_table (24), anvil (72), cauldron (120)
        let mut w3 = World::new();
        w3.set_block(1, 1, 1, rc_world::BlockStateId(4));
        w3.set_block(4, 1, 1, rc_world::BlockStateId(5));
        w3.set_block(7, 1, 1, rc_world::BlockStateId(6));
        let m3 = mesh_section(&w3, &reg, SectionPos::new(0, 0, 0));
        assert_eq!(m3.vertices.len(), 24 + 72 + 120);
    }

    #[test]
    fn packed_vertex_roundtrip_is_8_bytes() {
        assert_eq!(std::mem::size_of::<PackedVertex>(), 8);
        let v = PackedVertex::pack(16, 12, 3, 2, 1, 3, 42);
        assert_eq!(v.position(), (16, 12, 3));
        assert_eq!(v.normal_idx(), 2);
        assert_eq!(v.ao(), 1);
        assert_eq!(v.texture_id(), 42);
        assert!(!v.is_direct_atlas());

        let v2 = PackedVertex::pack_ex(4, 5, 6, 2, 3, 1, 1200, true, BlockTint::Grass, true);
        assert_eq!(v2.texture_id(), 1200);
        assert!(v2.is_direct_atlas());
        assert_eq!(v2.tint_bits(), BlockTint::Grass as u32);
    }

    #[test]
    fn adjacent_opaque_blocks_cull_shared_face() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        let stone = rc_world::blocks::STONE;
        world.set_block(0, 0, 0, stone);
        world.set_block(1, 0, 0, stone);

        let mesh = mesh_section(&world, &reg, SectionPos::new(0, 0, 0));
        // 2 cubes = 12 faces minus 2 shared interior faces = 10 quads.
        assert_eq!(mesh.quad_count(), 10);
    }

    #[test]
    fn cross_plant_emits_four_double_sided_quads() {
        let sample = r##"{
            "minecraft:air": { "states": [ { "id": 0 } ] },
            "minecraft:poppy": { "states": [ { "id": 1 } ] }
        }"##;
        let reg = BlockRegistry::from_vanilla_blocks_json(sample, |_| Some(55)).unwrap();
        let mut world = World::new();
        world.set_block(2, 2, 2, rc_world::blocks::STONE);
        let mesh = mesh_section(&world, &reg, SectionPos::new(0, 0, 0));
        assert_eq!(mesh.quad_count(), 4);
    }

    #[test]
    fn water_quad_sorter_orders_farthest_first() {
        let mut sm = SectionMesh::default();
        for z in [1u32, 10u32] {
            let b = sm.water_vertices.len() as u32;
            sm.water_vertices.push(PackedVertex::pack(0, 0, z, 2, 3, 0, 7));
            sm.water_vertices.push(PackedVertex::pack(1, 0, z, 2, 3, 1, 7));
            sm.water_vertices.push(PackedVertex::pack(1, 0, z + 1, 2, 3, 2, 7));
            sm.water_vertices.push(PackedVertex::pack(0, 0, z + 1, 2, 3, 3, 7));
            sm.water_indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        sm.sort_water_quads_back_to_front([0.0, 0.0, 0.0]);
        let first_z = sm.water_vertices[sm.water_indices[0] as usize].position().2;
        assert_eq!(first_z, 10, "farthest water quad must render first");
    }

    #[test]
    fn fence_post_packs_centered_sub_mode_3() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let props = reg.get(rc_world::blocks::OAK_PLANKS);
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        emit_fence(&mut verts, &mut indices, 4, 2, 6, props, 15, 0);
        assert_eq!(verts.len(), 24);
        assert!(verts.iter().all(|v| v.position().0 == 4 && v.position().2 == 6));
        assert!(verts.iter().all(|v| ((v.word0 >> 25) & 3) == 3));
        assert!(verts.iter().any(|v| ((v.word0 >> 23) & 1) == 0));
        assert!(verts.iter().any(|v| ((v.word0 >> 23) & 1) == 1));
    }
}

#[cfg(test)]
mod v76_block_model_tests {
    use crate::block_model::{
        parse_raw_block_model_json, resolve_block_model_chain,
    };
    use crate::non_cube::build_resolved_model_quads;

    #[test]
    fn cross_model_inheritance_22_5_rotation_and_uv_mapping() {
        let base_cross = r##"{
            "elements": [
                {
                    "from": [0.8, 0, 8],
                    "to": [15.2, 16, 8],
                    "rotation": { "origin": [8, 8, 8], "axis": "y", "angle": 45, "rescale": true },
                    "faces": {
                        "north": { "uv": [0, 0, 16, 16], "texture": "#cross", "rotation": 270 },
                        "south": { "uv": [0, 0, 16, 16], "texture": "#cross" }
                    }
                }
            ]
        }"##;
        let dandelion = r##"{
            "parent": "minecraft:block/cross",
            "textures": { "cross": "minecraft:block/dandelion" }
        }"##;

        let resolved = resolve_block_model_chain("minecraft:block/dandelion", |id| match id {
            "minecraft:block/dandelion" => parse_raw_block_model_json(dandelion),
            "minecraft:block/cross" => parse_raw_block_model_json(base_cross),
            _ => None,
        })
        .expect("dandelion should inherit elements from cross");

        let quads = build_resolved_model_quads(&resolved, [0.0, 64.0, 0.0], 0, [false; 6], |t| {
            if t == "minecraft:block/dandelion" { 42 } else { 0 }
        });
        assert_eq!(quads.len(), 2);
        assert!(quads.iter().all(|q| q.quad.tile_idx == 42));
        assert!(quads.iter().all(|q| q.cullface.is_none()));
        // Verify 45 deg Y element rotation on the north face normal and 270 deg UV rotation
        let inv_s2 = std::f32::consts::FRAC_1_SQRT_2;
        let north_q = quads
            .iter()
            .find(|q| (q.quad.normal[0] + inv_s2).abs() < 1e-4 && (q.quad.normal[2] + inv_s2).abs() < 1e-4)
            .expect("rotated north quad present");
        assert_eq!(north_q.uvs, [[1.0, 1.0], [1.0, 0.0], [0.0, 0.0], [0.0, 1.0]]);
    }
}

#[cfg(test)]
mod v79_perf_culling_tests {
    use super::*;
    use rc_world::blocks;

    #[test]
    fn enclosed_opaque_cube_has_zero_internal_faces_and_reports_stats() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        // Solid 3x3x3 stone cube: 27 blocks -> only 9*6 = 54 exterior faces, 27*6 - 54 = 108 internal faces culled
        for x in 4..7 {
            for y in 4..7 {
                for z in 4..7 {
                    world.set_block(x, y, z, blocks::STONE);
                }
            }
        }
        let (mesh, stats) = mesh_section_with_stats(&world, &reg, SectionPos::new(0, 0, 0));
        assert_eq!(stats.solid_quads, 54);
        assert_eq!(stats.translucent_quads, 0);
        assert_eq!(stats.culled_faces, 108);
        assert_eq!(stats.vertices, 54 * 4);
        assert_eq!(mesh.quad_count(), 54);
    }

    #[test]
    fn adjacent_translucent_water_and_glass_cull_internal_faces_and_separate_passes() {
        let sample = r##"{
            "minecraft:air": { "states": [{ "id": 0, "default": true }] },
            "minecraft:water": {
                "states": [
                    { "id": 1, "properties": { "level": "0" } },
                    { "id": 2, "properties": { "level": "1" } }
                ]
            },
            "minecraft:blue_stained_glass": {
                "states": [
                    { "id": 3, "default": true }
                ]
            },
            "minecraft:stone": { "states": [{ "id": 4, "default": true }] }
        }"##;
        let reg = BlockRegistry::from_vanilla_blocks_json(sample, |_| Some(10)).unwrap();
        let mut world = World::new();
        // Two adjacent water blocks with DIFFERENT state IDs (level 0 and level 1) must cull shared internal face!
        world.set_block(2, 2, 2, BlockStateId(1));
        world.set_block(3, 2, 2, BlockStateId(2));
        // Two adjacent blue_stained_glass blocks must cull shared internal face and route to translucent pass
        world.set_block(6, 2, 2, BlockStateId(3));
        world.set_block(7, 2, 2, BlockStateId(3));
        // One isolated stone block in solid pass (6 quads)
        world.set_block(10, 2, 2, BlockStateId(4));

        let (mesh, stats) = mesh_section_with_stats(&world, &reg, SectionPos::new(0, 0, 0));
        assert_eq!(stats.solid_quads, 6);
        // 2 water blocks (12 - 2 internal = 10) + 2 stained glass (12 - 2 internal = 10) = 20 translucent quads
        assert_eq!(stats.translucent_quads, 20);
        assert_eq!(mesh.water_indices.len() / 6, 20);
        assert_eq!(stats.culled_faces, 4);
    }

    #[test]
    fn cross_section_boundary_culling_uses_padded_neighborhood_accurately() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        // Stone at x=15 in section (0,0,0) and adjacent stone at x=16 in section (1,0,0)
        world.set_block(15, 5, 5, blocks::STONE);
        world.set_block(16, 5, 5, blocks::STONE);
        let (_mesh, stats) = mesh_section_with_stats(&world, &reg, SectionPos::new(0, 0, 0));
        assert_eq!(stats.solid_quads, 5);
        assert_eq!(stats.culled_faces, 1);
    }
}
