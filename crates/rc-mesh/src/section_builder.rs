//! 16x16x16 chunk section meshing main loop, padded neighborhood sampling, and face culling.

use rc_world::{
    BiomeTintSource, BlockRegistry, BlockShape, BlockStateId, SECTION_SIZE, SectionPos, WindSway,
    World,
};

use crate::biome_tint::SectionBiomeGrid;
use crate::fluid::emit_fluid_cell;
use crate::frustum::FaceConnectivity;
use crate::lighting;
use crate::model_emitter::{
    dot_axis, emit_cross_quads_for_block, emit_door, emit_lantern, emit_pane_connected,
    emit_portal_pane, emit_prebaked_model, emit_slab, emit_stair, emit_torch_column,
    emit_wall_shelf,
};
use crate::non_cube::{emit_fence_connected, emit_flat_layer_at, emit_utility_block};
use crate::vertex::PackedVertex;

#[derive(Clone, Default, Debug)]
pub struct SectionMesh {
    pub vertices: Vec<PackedVertex>,
    pub indices: Vec<u32>,
    /// Optional translucent geometry (e.g. water) rendered in a second alpha-blended pass.
    pub water_vertices: Vec<PackedVertex>,
    pub water_indices: Vec<u32>,
    /// 6-face light/visibility connectivity graph computed off-thread during section meshing.
    pub visibility: FaceConnectivity,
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
            if (idx[0] as usize) >= self.water_vertices.len()
                || (idx[2] as usize) >= self.water_vertices.len()
            {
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

pub(crate) struct FaceDef {
    pub(crate) dir: [i32; 3],
    /// Four quad corners in CCW order relative to block origin.
    pub(crate) corners: [[u32; 3]; 4],
    /// Tangent axes used for neighbor-based ambient occlusion sampling.
    pub(crate) u_axis: [i32; 3],
    pub(crate) v_axis: [i32; 3],
}

pub(crate) const FACES: [FaceDef; 6] = [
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

pub(crate) const PADDED_DIM: usize = SECTION_SIZE + 2; // 18
const PADDED_SLICE: usize = PADDED_DIM * PADDED_DIM; // 324
pub(crate) const PADDED_VOL: usize = PADDED_DIM * PADDED_DIM * PADDED_DIM; // 5832

#[inline]
pub(crate) fn padded_idx(px: usize, py: usize, pz: usize) -> usize {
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

    // 1. Center 16×16×16 interior via batch-decoded slice fast path (zero per-block palette dispatch)
    let mut center_decoded = [BlockStateId::AIR; rc_world::SECTION_VOLUME];
    center.decode_all(&mut center_decoded);
    for y in 0..SECTION_SIZE {
        for z in 0..SECTION_SIZE {
            let src_row = (y << 8) | (z << 4);
            let dst_row = padded_idx(1, y + 1, z + 1);
            for x in 0..SECTION_SIZE {
                let st = center_decoded[src_row + x];
                if st != BlockStateId::AIR {
                    blocks[dst_row + x] = st;
                    opaque[dst_row + x] = registry.is_opaque(st);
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
                let npos =
                    SectionPos::new(section_pos.x + dx, section_pos.y + dy, section_pos.z + dz);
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

/// Emit Vanilla JSON model [`non_cube::TexturedModelQuad`]s for block `(x, y, z)` (`0..16`)
/// into `verts`/`indices` with `18×18×18` neighbor `cullface` culling, per-corner smooth
/// `sky_light`/`block_light` + AO sampling, and Mojang `tintindex`-gated biome tinting.
///
/// Returns the number of faces culled via `cullface`.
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
            | "hopper"
            | "piston"
            | "sticky_piston"
            | "brewing_stand"
            | "stonecutter"
            | "grindstone"
            | "lectern"
            | "farmland"
            | "dirt_path"
            | "cocoa"
            | "scaffolding"
    ) || short.ends_with("_trapdoor")
}

/// Build a culled, AO-lit mesh for `section_pos`.
/// Returns `true` for chest blocks rendered exclusively by the 3D animated block-entity pass
/// (`chest`, `trapped_chest`, `ender_chest`, and 26.4.1 copper chest variants).
#[inline]
pub fn is_chest_block_entity_name(short: &str) -> bool {
    matches!(short, "chest" | "trapped_chest" | "ender_chest")
        || (short.contains("copper") && short.ends_with("_chest"))
}

/// Returns `true` for 16-color Bed blocks rendered exclusively by the 3D block-entity pass.
#[inline]
pub fn is_bed_block_entity_name(short: &str) -> bool {
    short == "bed" || short.ends_with("_bed")
}

/// Returns `true` for undyed & 16-color Shulker Box blocks rendered exclusively by the 3D block-entity pass.
#[inline]
pub fn is_shulker_box_block_entity_name(short: &str) -> bool {
    short == "shulker_box" || short.ends_with("_shulker_box")
}

/// Returns `true` for any block whose geometry is owned exclusively by the 3D animated block-entity pass
/// (Chests, Beds, Shulker Boxes) so static chunk meshing emits zero overlapping quads.
/// Returns `true` for all 12-wood Standing, Wall, and Hanging Sign blocks.
#[inline]
pub fn is_sign_block_entity_name(short: &str) -> bool {
    short.ends_with("_sign")
        || short.ends_with("_wall_sign")
        || short.ends_with("_hanging_sign")
        || short.ends_with("_wall_hanging_sign")
}

/// Returns `true` for W34 landmark & decorative block entities rendered exclusively via 3D BE pass
/// (Banners, Bell, Beacon, Conduit, Mob Heads/Skulls, Decorated Pot).
#[inline]
pub fn is_landmark_block_entity_name(short: &str) -> bool {
    matches!(short, "bell" | "beacon" | "conduit" | "decorated_pot")
        || short.ends_with("_banner")
        || short.ends_with("_wall_banner")
        || short.ends_with("_head")
        || short.ends_with("_wall_head")
        || short.ends_with("_skull")
        || short.ends_with("_wall_skull")
}

#[inline]
pub fn is_dynamic_block_entity_only_name(short: &str) -> bool {
    is_chest_block_entity_name(short)
        || is_bed_block_entity_name(short)
        || is_shulker_box_block_entity_name(short)
        || is_sign_block_entity_name(short)
        || is_landmark_block_entity_name(short)
}

pub fn mesh_section(
    world: &World,
    registry: &BlockRegistry,
    section_pos: SectionPos,
) -> SectionMesh {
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

    let (padded_blocks, padded_opaque) =
        build_padded_neighborhood(world, registry, section_pos, section);
    let visibility = FaceConnectivity::compute_from_padded_opaque(&padded_opaque);
    // Pre-size solid buffers to avoid repeated Vec doubling allocations on typical terrain sections.
    let mut mesh = SectionMesh {
        vertices: Vec::with_capacity(1024),
        indices: Vec::with_capacity(1536),
        water_vertices: Vec::new(),
        water_indices: Vec::new(),
        visibility,
    };
    let padded_light = lighting::PaddedLightCache::from_sampler(section_pos, light_sampler);
    let biome_grid = SectionBiomeGrid::build(world, registry, section_pos);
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

                // W15: Dual-pass rendering for `waterlogged=true` blocks & submerged aquatic flora
                // (seagrass, tall_seagrass, kelp, kelp_plant): emit the surrounding still-water volume
                // into `water_vertices` and continue emitting the solid/cutout block model into `vertices`.
                if props.is_waterlogged && props.fluid_level.is_none() {
                    let water_props = registry.water_props();
                    culled_faces += emit_fluid_cell(
                        world,
                        registry,
                        &padded_light,
                        px,
                        py,
                        pz,
                        x as u32,
                        y as u32,
                        z as u32,
                        wx,
                        wy,
                        wz,
                        water_props,
                        0,
                        &biome_grid,
                        &mut mesh.water_vertices,
                        &mut mesh.water_indices,
                    );
                }

                // W31: Chests (`chest`, `trapped_chest`, `ender_chest`, copper chests) emit an empty
                // static chunk mesh so they render exclusively through the 3D animated block entity pass
                // (14x14x14 / 30x14x14 double chest + hinged lid + silver latch) without Z-fighting.
                let short_be = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                if is_dynamic_block_entity_only_name(short_be) {
                    continue;
                }

                // W04: Fast-path for prebaked Vanilla JSON block models (including weighted random
                // variants selected deterministically via world coordinates and multipart geometry).
                if let Some(prebaked) = registry.prebaked_quads(state, wx, wy, wz) {
                    let (target_verts, target_indices) = if props.is_translucent {
                        (&mut mesh.water_vertices, &mut mesh.water_indices)
                    } else {
                        (&mut mesh.vertices, &mut mesh.indices)
                    };
                    culled_faces += emit_prebaked_model(
                        target_verts,
                        target_indices,
                        x as u32,
                        y as u32,
                        z as u32,
                        state,
                        props,
                        prebaked,
                        &padded_blocks,
                        &padded_opaque,
                        registry,
                        &padded_light,
                        &biome_grid,
                    );
                    continue;
                }

                // Fast-path: skip string comparisons for opaque full cubes (~95% of terrain).
                let is_utility = if !props.opaque {
                    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                    is_utility_name(short)
                } else {
                    false
                };
                if is_utility {
                    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                    let (sky_l, blk_l) = padded_light.get(px, py, pz);
                    let blk_l = blk_l.max(props.light_emission);
                    let v_start = mesh.vertices.len();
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
                    if props.wind_sway != WindSway::None {
                        let y0 = y as f32;
                        for v in &mut mesh.vertices[v_start..] {
                            let rel_y = v.position_f32()[1] - y0;
                            *v = v.with_wind_anchor(props.wind_sway, rel_y);
                        }
                    }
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
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_cross_quads_for_block(
                            &mut mesh.vertices,
                            &mut mesh.indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            wx,
                            wz,
                            props,
                            sky_l,
                            blk_l,
                            &biome_grid,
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
                        let (s0, b0) = padded_light.get(px, py, pz);
                        let (s1, b1) = padded_light.get(px, py + 1, pz);
                        let sky_l = s0.max(s1);
                        let blk_l = b0.max(b1).max(props.light_emission);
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
                        let (s0, b0) = padded_light.get(px, py, pz);
                        let (s1, b1) = padded_light.get(px, py + 1, pz);
                        let sky_l = s0.max(s1);
                        let blk_l = b0.max(b1).max(props.light_emission);
                        emit_stair(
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
                    BlockShape::Door => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_door(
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
                    BlockShape::RedstoneWire => {
                        let (sky_l, blk_l) = padded_light.get(px, py, pz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_flat_layer_at(
                            &mut mesh.vertices,
                            &mut mesh.indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            wx,
                            wz,
                            props,
                            sky_l,
                            blk_l,
                        );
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
                        let along_x = nx_l == state
                            || nx_r == state
                            || registry.is_opaque(nx_l)
                            || registry.is_opaque(nx_r);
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
                        let v_start = mesh.vertices.len();
                        emit_lantern(
                            &mut mesh.vertices,
                            &mut mesh.indices,
                            x as u32,
                            y as u32,
                            z as u32,
                            props,
                            sky_l,
                            blk_l,
                        );
                        if props.wind_sway != WindSway::None {
                            let y0 = y as f32;
                            for v in &mut mesh.vertices[v_start..] {
                                let rel_y = v.position_f32()[1] - y0;
                                *v = v.with_wind_anchor(props.wind_sway, rel_y);
                            }
                        }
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
                    BlockShape::FullCube => {
                        if let Some(fluid_lvl) = props.fluid_level {
                            let (target_verts, target_indices) = if props.is_translucent {
                                (&mut mesh.water_vertices, &mut mesh.water_indices)
                            } else {
                                (&mut mesh.vertices, &mut mesh.indices)
                            };
                            culled_faces += emit_fluid_cell(
                                world,
                                registry,
                                &padded_light,
                                px,
                                py,
                                pz,
                                x as u32,
                                y as u32,
                                z as u32,
                                wx,
                                wy,
                                wz,
                                props,
                                fluid_lvl,
                                &biome_grid,
                                target_verts,
                                target_indices,
                            );
                            continue;
                        }
                    }
                }

                for (face_idx, face) in FACES.iter().enumerate() {
                    let npx = (px as i32 + face.dir[0]) as usize;
                    let npy = (py as i32 + face.dir[1]) as usize;
                    let npz = (pz as i32 + face.dir[2]) as usize;
                    let n_pidx = padded_idx(npx, npy, npz);
                    let neighbor = padded_blocks[n_pidx];

                    // Cull hidden faces against opaque neighbors, identical non-opaque states,
                    // or same-material translucent neighbors (water levels, ice, matching stained glass).
                    let cull_same_translucent =
                        if props.is_translucent && neighbor != BlockStateId::AIR {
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
                        let su = if dot_axis(corner, face.u_axis) > 0 {
                            1
                        } else {
                            -1
                        };
                        let sv = if dot_axis(corner, face.v_axis) > 0 {
                            1
                        } else {
                            -1
                        };

                        let s1_px = (npx as i32 + face.u_axis[0] * su) as usize;
                        let s1_py = (npy as i32 + face.u_axis[1] * su) as usize;
                        let s1_pz = (npz as i32 + face.u_axis[2] * su) as usize;

                        let s2_px = (npx as i32 + face.v_axis[0] * sv) as usize;
                        let s2_py = (npy as i32 + face.v_axis[1] * sv) as usize;
                        let s2_pz = (npz as i32 + face.v_axis[2] * sv) as usize;

                        let cr_px =
                            (npx as i32 + face.u_axis[0] * su + face.v_axis[0] * sv) as usize;
                        let cr_py =
                            (npy as i32 + face.u_axis[1] * su + face.v_axis[1] * sv) as usize;
                        let cr_pz =
                            (npz as i32 + face.u_axis[2] * su + face.v_axis[2] * sv) as usize;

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

                        let vx = x as u32 + corner[0];
                        let vy = y as u32 + corner[1];
                        let vz = z as u32 + corner[2];
                        let face_tint_src =
                            if props.tint_source == BiomeTintSource::Grass && face_idx == 3 {
                                BiomeTintSource::None
                            } else {
                                props.tint_source
                            };
                        let v_biome_rgb =
                            biome_grid.sample_word3(face_tint_src, vx as f32, vy as f32, vz as f32);
                        target_verts.push(
                            PackedVertex::pack_lit(
                                vx,
                                vy,
                                vz,
                                face_idx as u32,
                                sample.ao,
                                c_idx as u32,
                                tex_id,
                                direct,
                                props.tint,
                                false,
                                sample.sky_light,
                                sample.block_light,
                            )
                            .with_props_flags(props)
                            .with_biome_rgb(v_biome_rgb)
                            .with_wind_anchor(props.wind_sway, corner[1] as f32),
                        );
                    }

                    // Flip quad diagonal when AO or smooth-light interpolation is anisotropic.
                    let quad_light = lighting::QuadLightSamples {
                        corners: quad_samples,
                    };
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
#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::non_cube::{emit_fence, emit_flat_layer};
    use crate::*;
    #[allow(unused_imports)]
    use rc_world::BlockTint;

    #[test]
    fn lantern_and_pane_shapes_emit_sub_modes_6_and_7() {
        let sample = r##"{
            "minecraft:air": { "states": [ { "id": 0 } ] },
            "minecraft:lantern": { "states": [ { "id": 1 } ] },
            "minecraft:iron_bars": { "states": [ { "id": 2 } ] }
        }"##;
        let reg = BlockRegistry::from_vanilla_blocks_json(sample, |_| Some(55)).unwrap();
        assert_eq!(
            reg.get(rc_world::BlockStateId(1)).shape,
            BlockShape::Lantern
        );
        assert_eq!(reg.get(rc_world::BlockStateId(2)).shape, BlockShape::Pane);
        let mut world = World::new();
        world.set_block(2, 2, 2, rc_world::BlockStateId(1));
        world.set_block(6, 2, 2, rc_world::BlockStateId(2));
        let mesh = mesh_section(&world, &reg, SectionPos::new(0, 0, 0));
        assert_eq!(mesh.vertices.len(), 48);
        let lantern_verts = mesh
            .vertices
            .iter()
            .filter(|v| {
                let p = v.position_f32();
                (p[0] - 2.3125).abs() < 1e-3 || (p[0] - 2.6875).abs() < 1e-3
            })
            .count();
        let pane_post_verts = mesh
            .vertices
            .iter()
            .filter(|v| {
                let p = v.position_f32();
                (p[0] - 6.4375).abs() < 1e-3 || (p[0] - 6.5625).abs() < 1e-3
            })
            .count();
        assert_eq!(lantern_verts, 24);
        assert_eq!(pane_post_verts, 24);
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
        let rail_verts = mesh
            .vertices
            .iter()
            .filter(|v| {
                let y = v.position_f32()[1];
                (y - 2.25).abs() < 1e-3
                    || (y - 2.4375).abs() < 1e-3
                    || (y - 2.75).abs() < 1e-3
                    || (y - 2.9375).abs() < 1e-3
            })
            .count();
        assert_eq!(rail_verts, 96); // 2 fences * 2 rails * 24 verts

        // Connected glass pane (E-W) => center posts (sub 9) + X arms (sub 7)
        let mut w2 = World::new();
        w2.set_block(4, 2, 4, rc_world::BlockStateId(3));
        w2.set_block(5, 2, 4, rc_world::BlockStateId(3));
        let m2 = mesh_section(&w2, &reg, SectionPos::new(0, 0, 0));
        let x_arms = m2
            .vertices
            .iter()
            .filter(|v| {
                let p = v.position_f32();
                ((p[2] - 4.4375).abs() < 1e-3 || (p[2] - 4.5625).abs() < 1e-3)
                    && (p[0] - 4.4375).abs() > 1e-3
                    && (p[0] - 4.5625).abs() > 1e-3
                    && (p[0] - 5.4375).abs() > 1e-3
                    && (p[0] - 5.5625).abs() > 1e-3
            })
            .count();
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
            sm.water_vertices
                .push(PackedVertex::pack(0, 0, z, 2, 3, 0, 7));
            sm.water_vertices
                .push(PackedVertex::pack(1, 0, z, 2, 3, 1, 7));
            sm.water_vertices
                .push(PackedVertex::pack(1, 0, z + 1, 2, 3, 2, 7));
            sm.water_vertices
                .push(PackedVertex::pack(0, 0, z + 1, 2, 3, 3, 7));
            sm.water_indices
                .extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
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
        assert!(
            verts
                .iter()
                .all(|v| v.position().0 == 4 && v.position().2 == 6)
        );
        assert!(verts.iter().all(|v| {
            let p = v.position_f32();
            ((p[0] - 4.375).abs() < 1e-3 || (p[0] - 4.625).abs() < 1e-3)
                && ((p[2] - 6.375).abs() < 1e-3 || (p[2] - 6.625).abs() < 1e-3)
        }));
        assert!(
            verts
                .iter()
                .any(|v| (v.position_f32()[0] - 4.375).abs() < 1e-3)
        );
        assert!(
            verts
                .iter()
                .any(|v| (v.position_f32()[0] - 4.625).abs() < 1e-3)
        );
    }
}

#[cfg(test)]
mod v76_block_model_tests {
    use crate::block_model::{parse_raw_block_model_json, resolve_block_model_chain};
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
            if t == "minecraft:block/dandelion" {
                42
            } else {
                0
            }
        });
        assert_eq!(quads.len(), 2);
        assert!(quads.iter().all(|q| q.quad.tile_idx == 42));
        assert!(quads.iter().all(|q| q.cullface.is_none()));
        // Verify 45 deg Y element rotation on the north face normal and 270 deg UV rotation
        let inv_s2 = std::f32::consts::FRAC_1_SQRT_2;
        let north_q = quads
            .iter()
            .find(|q| {
                (q.quad.normal[0] + inv_s2).abs() < 1e-4 && (q.quad.normal[2] + inv_s2).abs() < 1e-4
            })
            .expect("rotated north quad present");
        assert_eq!(
            north_q.uvs,
            [[1.0, 1.0], [1.0, 0.0], [0.0, 0.0], [0.0, 1.0]]
        );
    }
}

#[cfg(test)]
mod v79_perf_culling_tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::non_cube::{emit_fence, emit_flat_layer};
    use crate::*;
    #[allow(unused_imports)]
    use rc_world::BlockTint;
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
        // 2 water blocks (10 exterior + 2 W13 underwater underside quads = 12) + 2 stained glass (10) = 22 translucent quads
        assert_eq!(stats.translucent_quads, 22);
        assert_eq!(mesh.water_indices.len() / 6, 22);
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

    #[test]
    fn w02_emit_resolved_model_quads_tintindex_uv_rotation_and_lighting() {
        let grass_like_json = r##"{
            "ambientocclusion": true,
            "textures": {
                "side": "minecraft:block/grass_block_side",
                "overlay": "minecraft:block/grass_block_side_overlay",
                "top": "minecraft:block/grass_block_top"
            },
            "elements": [
                {
                    "from": [0, 0, 0],
                    "to": [16, 16, 16],
                    "faces": {
                        "up":    { "uv": [0, 0, 16, 16], "texture": "#top", "cullface": "up", "tintindex": 0 },
                        "north": { "uv": [0, 0, 16, 16], "texture": "#side", "cullface": "north" },
                        "south": { "uv": [0, 0, 16, 16], "texture": "#side", "cullface": "south" }
                    }
                },
                {
                    "from": [0, 0, 0],
                    "to": [16, 16, 16],
                    "faces": {
                        "north": { "uv": [2, 4, 14, 16], "texture": "#overlay", "cullface": "north", "tintindex": 0 }
                    }
                }
            ]
        }"##;
        let model =
            crate::block_model::resolve_block_model_chain("minecraft:block/grass_block", |_| {
                crate::block_model::parse_raw_block_model_json(grass_like_json)
            })
            .unwrap();
        assert!(model.ambient_occlusion);

        // Build quads without pre-culling so emit_resolved_model_quads exercises padded_opaque culling.
        let quads = crate::non_cube::build_resolved_model_quads(
            &model,
            [4.0, 4.0, 4.0],
            0,
            [false; 6],
            |tex| match tex {
                "minecraft:block/grass_block_top" => 101,
                "minecraft:block/grass_block_side" => 102,
                "minecraft:block/grass_block_side_overlay" => 103,
                _ => 0,
            },
        );
        assert_eq!(quads.len(), 4);

        // South neighbor (4, 4, 5) is opaque -> culls south face; diagonal (5, 5, 4) is opaque -> darkens +Y corner AO.
        let mut padded_opaque = [false; PADDED_VOL];
        padded_opaque[padded_idx(4 + 1, 4 + 1, 5 + 1)] = true;
        padded_opaque[padded_idx(5 + 1, 5 + 1, 4 + 1)] = true;

        let sampler = lighting::UniformLightSampler { sky: 11, block: 6 };
        let padded_light =
            lighting::PaddedLightCache::from_sampler(SectionPos::new(0, 0, 0), &sampler);

        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let props = reg.get(blocks::GRASS);
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        let culled = emit_resolved_model_quads(
            &mut verts,
            &mut indices,
            4,
            4,
            4,
            props,
            &quads,
            &padded_opaque,
            &padded_light,
            DEFAULT_VERTEX_BIOME_RGB,
        );

        assert_eq!(culled, 1, "opaque south neighbor must cull south face");
        assert_eq!(verts.len(), 12, "3 surviving quads * 4 vertices");
        assert_eq!(indices.len(), 18);

        // Base north dirt-side (tile 102) has tintindex=None -> BlockTint::None;
        // Overlay north grass (tile 103) and top (tile 101) have tintindex=Some(0) -> BlockTint::Grass.
        for v in &verts {
            assert_eq!(v.sky_light(), 11);
            assert_eq!(v.block_light(), 6);
            match v.texture_id() {
                102 => assert_eq!(v.tint_bits(), BlockTint::None as u32),
                101 | 103 => assert_eq!(v.tint_bits(), BlockTint::Grass as u32),
                other => panic!("unexpected tile id {other}"),
            }
        }
        // Top face next to opaque (5,5,4) must have at least one AO-darkened corner (< 3).
        assert!(
            verts
                .iter()
                .filter(|v| v.texture_id() == 101)
                .any(|v| v.ao() < 3)
        );
        // Overlay quad carries exact cropped UV [2..14, 4..16] -> u in {0.125, 0.875}, v in {0.25, 1.0}.
        let overlay_uvs: Vec<[f32; 2]> = verts
            .iter()
            .filter(|v| v.texture_id() == 103)
            .map(|v| v.uv_f32())
            .collect();
        assert!(
            overlay_uvs
                .iter()
                .any(|uv| (uv[0] - 0.125).abs() < 1e-3 && (uv[1] - 0.25).abs() < 1e-3)
        );
        assert!(
            overlay_uvs
                .iter()
                .any(|uv| (uv[0] - 0.875).abs() < 1e-3 && (uv[1] - 1.0).abs() < 1e-3)
        );

        // Verify ambientocclusion: false + 45-degree element rotation forces AO=3 and preserves rotated normal.
        let no_ao_json = r##"{
            "ambientocclusion": false,
            "textures": { "cross": "minecraft:block/poppy" },
            "elements": [{
                "from": [0.8, 0, 8],
                "to": [15.2, 16, 8],
                "rotation": { "origin": [8, 8, 8], "axis": "y", "angle": 45, "rescale": true },
                "faces": {
                    "north": { "uv": [0, 0, 16, 16], "texture": "#cross" }
                }
            }]
        }"##;
        let no_ao_model =
            crate::block_model::resolve_block_model_chain("minecraft:block/poppy", |_| {
                crate::block_model::parse_raw_block_model_json(no_ao_json)
            })
            .unwrap();
        assert!(!no_ao_model.ambient_occlusion);
        let rot_quads = crate::non_cube::build_resolved_model_quads(
            &no_ao_model,
            [4.0, 4.0, 4.0],
            0,
            [false; 6],
            |_| 205,
        );
        let mut v2 = Vec::new();
        let mut i2 = Vec::new();
        emit_resolved_model_quads(
            &mut v2,
            &mut i2,
            4,
            4,
            4,
            props,
            &rot_quads,
            &padded_opaque,
            &padded_light,
            0x91BD59,
        );
        assert_eq!(v2.len(), 4);
        assert!(
            v2.iter().all(|v| v.ao() == 3),
            "ambientocclusion=false must force AO=3"
        );
        assert!(v2.iter().all(|v| v.biome_rgb() == 0x91BD59));
        let n = v2[0].normal_f32();
        assert!((n[0].abs() - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.04);
        assert!((n[2].abs() - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.04);
    }

    #[test]
    fn w04_stairs_corners_slab_uv_wall_and_fence_gate_geometry() {
        let mut reg = BlockRegistry::bootstrap_vanilla_subset();
        let base_props = reg.get(rc_world::blocks::STONE).clone();
        let make_props = |name: &str, shape: BlockShape, state_props: &str| {
            let mut p = base_props.clone();
            p.name = name.to_string().into();
            p.solid = true;
            p.opaque = false;
            p.shape = shape;
            p.state_properties = Some(state_props.into());
            p
        };

        // 1. Bottom slab side face UV must strictly be v in [0.5, 1.0]; top slab in [0.0, 0.5].
        let bottom_slab = make_props(
            "minecraft:stone_slab",
            BlockShape::SlabBottom,
            "type=bottom",
        );
        let top_slab = make_props("minecraft:stone_slab", BlockShape::SlabTop, "type=top");
        let (mut bv, mut bi) = (Vec::new(), Vec::new());
        emit_slab(&mut bv, &mut bi, 2, 3, 4, &bottom_slab, false, 15, 0);
        let side_vs_bottom: Vec<f32> = bv
            .iter()
            .filter(|v| v.normal_f32()[1].abs() < 0.5)
            .map(|v| v.uv_f32()[1])
            .collect();
        assert!(!side_vs_bottom.is_empty());
        assert!(side_vs_bottom.iter().all(|&vv| (0.49..=1.01).contains(&vv)));

        let (mut tv, mut ti) = (Vec::new(), Vec::new());
        emit_slab(&mut tv, &mut ti, 2, 3, 4, &top_slab, true, 15, 0);
        let side_vs_top: Vec<f32> = tv
            .iter()
            .filter(|v| v.normal_f32()[1].abs() < 0.5)
            .map(|v| v.uv_f32()[1])
            .collect();
        assert!(side_vs_top.iter().all(|&vv| (-0.01..=0.51).contains(&vv)));

        // 2. Stairs: outer_left emits 1 octant step (24 base + 20 step = 44 verts);
        // inner_right emits back half + corner octant (24 base + 20 + 16 = 60 verts).
        let outer_stair = make_props(
            "minecraft:oak_stairs",
            BlockShape::Stair,
            "facing=north,half=bottom,shape=outer_left",
        );
        let inner_stair = make_props(
            "minecraft:oak_stairs",
            BlockShape::Stair,
            "facing=east,half=top,shape=inner_right",
        );
        let (mut sv_out, mut si_out) = (Vec::new(), Vec::new());
        emit_stair(&mut sv_out, &mut si_out, 1, 2, 3, &outer_stair, 15, 0);
        assert_eq!(sv_out.len(), 44);
        let (mut sv_in, mut si_in) = (Vec::new(), Vec::new());
        emit_stair(&mut sv_in, &mut si_in, 1, 2, 3, &inner_stair, 15, 0);
        assert_eq!(sv_in.len(), 60);

        // 3. Wall with up=false, east=tall, west=low emits 2 arms (48 verts) and no center post.
        let world = World::new();
        let wall_props = make_props(
            "minecraft:cobblestone_wall",
            BlockShape::Fence,
            "up=false,east=tall,west=low,north=none,south=none",
        );
        let (mut wv, mut wi) = (Vec::new(), Vec::new());
        emit_fence_connected(
            &world,
            &reg,
            0,
            0,
            0,
            &mut wv,
            &mut wi,
            0,
            0,
            0,
            &wall_props,
            15,
            0,
        );
        assert_eq!(wv.len(), 48);
        assert!(wv.iter().any(|v| (v.position_f32()[1] - 1.0).abs() < 0.04));
        assert!(
            wv.iter()
                .any(|v| (v.position_f32()[1] - 14.0 / 16.0).abs() < 0.04)
        );

        // 4. Fence gate with in_wall=true drops post top by 3/16 (from 1.0 down to 13/16 = 0.8125).
        let gate_props = make_props(
            "minecraft:oak_fence_gate",
            BlockShape::Fence,
            "facing=north,open=false,in_wall=true",
        );
        let (mut gv, mut gi) = (Vec::new(), Vec::new());
        emit_fence_connected(
            &world,
            &reg,
            0,
            0,
            0,
            &mut gv,
            &mut gi,
            0,
            0,
            0,
            &gate_props,
            15,
            0,
        );
        let max_y = gv
            .iter()
            .map(|v| v.position_f32()[1])
            .fold(0.0f32, f32::max);
        assert!(
            (max_y - 13.0 / 16.0).abs() < 0.04,
            "in_wall gate top expected 0.8125, got {max_y}"
        );

        // 5. CompiledBlockModelTable fast-path renders prebaked quad into SectionMesh.
        let quad = rc_world::PrebakedModelQuad {
            corners: [
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
            ],
            normal: [0.0, 1.0, 0.0],
            uvs: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
            tile_id: 77,
            cullface: Some(1),
            tint_index: None,
            ambient_occlusion: true,
        };
        let mut entries = vec![None; 16];
        entries[rc_world::blocks::STONE.0 as usize] = Some(rc_world::CompiledStateModel::Single(
            std::sync::Arc::from([quad]),
        ));
        let table = rc_world::CompiledBlockModelTable::new(entries);
        reg.set_compiled_models(std::sync::Arc::new(table));
        let mut w = World::new();
        w.set_block(0, 0, 0, rc_world::blocks::STONE);
        let mesh = mesh_section(&w, &reg, SectionPos::new(0, 0, 0));
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.vertices[0].texture_id(), 77);
    }

    #[test]
    fn w05_doors_trapdoors_panes_ladders_vines_and_snow_layers() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let base_props = reg.get(rc_world::blocks::STONE).clone();
        let make_props = |name: &str, shape: BlockShape, state_props: &str, translucent: bool| {
            let mut p = base_props.clone();
            p.name = name.to_string().into();
            p.solid = true;
            p.opaque = false;
            p.is_translucent = translucent;
            p.shape = shape;
            p.state_properties = Some(state_props.into());
            p
        };

        // 1. Double doors facing north: left hinge vs right hinge mirror U on broad faces,
        //    cutout bit 30 is set, and open=true swings leaves onto West/East 3/16 walls.
        let door_l = make_props(
            "minecraft:oak_door",
            BlockShape::Door,
            "facing=north,half=lower,hinge=left,open=false",
            false,
        );
        let door_r = make_props(
            "minecraft:oak_door",
            BlockShape::Door,
            "facing=north,half=lower,hinge=right,open=false",
            false,
        );
        let door_l_open = make_props(
            "minecraft:oak_door",
            BlockShape::Door,
            "facing=north,half=lower,hinge=left,open=true",
            false,
        );
        let (mut dlv, mut dli) = (Vec::new(), Vec::new());
        let (mut drv, mut dri) = (Vec::new(), Vec::new());
        let (mut dov, mut doi) = (Vec::new(), Vec::new());
        emit_door(&mut dlv, &mut dli, 0, 0, 0, &door_l, 15, 0);
        emit_door(&mut drv, &mut dri, 0, 0, 0, &door_r, 15, 0);
        emit_door(&mut dov, &mut doi, 0, 0, 0, &door_l_open, 15, 0);
        assert!(
            dlv.iter().all(|v| (v.word2 & (1 << 30)) != 0),
            "doors must set cutout flag"
        );
        // Broad face (+Z, face_idx=4, verts 16..20) has mirrored U between left and right hinges
        assert!((dlv[16].uv_f32()[0] + drv[16].uv_f32()[0] - 1.0).abs() < 0.02);
        // Open north+left door swings onto West wall x in [0..3/16]
        let max_x_open = dov
            .iter()
            .map(|v| v.position_f32()[0])
            .fold(0.0f32, f32::max);
        assert!((max_x_open - 3.0 / 16.0).abs() < 0.02);

        // 2. Open trapdoor facing south stands vertically at Z in [0..3/16], full Y [0..1].
        let trap_open = make_props(
            "minecraft:oak_trapdoor",
            BlockShape::SlabBottom,
            "facing=south,half=bottom,open=true",
            false,
        );
        let (mut tv, mut ti) = (Vec::new(), Vec::new());
        emit_utility_block(&mut tv, &mut ti, 0, 0, 0, &trap_open, "oak_trapdoor", 15, 0);
        let max_z_trap = tv
            .iter()
            .map(|v| v.position_f32()[2])
            .fold(0.0f32, f32::max);
        let max_y_trap = tv
            .iter()
            .map(|v| v.position_f32()[1])
            .fold(0.0f32, f32::max);
        assert!((max_z_trap - 3.0 / 16.0).abs() < 0.02);
        assert!((max_y_trap - 1.0).abs() < 0.02);

        // 3. Stained glass panes cull internal faces between adjacent same-color panes.
        let pane_json = r##"{
            "minecraft:air": { "states": [ { "id": 0 } ] },
            "minecraft:blue_stained_glass_pane": { "states": [ { "id": 1 } ] }
        }"##;
        let pane_reg = BlockRegistry::from_vanilla_blocks_json(pane_json, |k| {
            if k == "block/blue_stained_glass_pane_top" {
                Some(88)
            } else {
                Some(77)
            }
        })
        .unwrap();
        let mut pw = World::new();
        pw.set_block(2, 2, 2, rc_world::BlockStateId(1));
        pw.set_block(3, 2, 2, rc_world::BlockStateId(1));
        let pm = mesh_section(&pw, &pane_reg, SectionPos::new(0, 0, 0));
        // Translucent stained glass pane renders into water_vertices with internal seam faces culled:
        // Each pane has post (5 faces = 20 verts) + 1 arm (4 faces = 16 verts) = 36 verts -> 72 total.
        assert_eq!(pm.water_vertices.len(), 72);
        assert!(
            pm.water_vertices.iter().any(|v| v.texture_id() == 88),
            "rim must use *_pane_top tile"
        );

        // 4. Snow layer 3 has height 6/16 = 0.375 and side UV v in [0.625..1.0].
        let snow3 = make_props(
            "minecraft:snow",
            BlockShape::RedstoneWire,
            "layers=3",
            false,
        );
        let (mut sv, mut si) = (Vec::new(), Vec::new());
        emit_flat_layer(&mut sv, &mut si, 0, 0, 0, &snow3, 15, 0);
        let snow_max_y = sv
            .iter()
            .map(|v| v.position_f32()[1])
            .fold(0.0f32, f32::max);
        assert!((snow_max_y - 6.0 / 16.0).abs() < 0.02);
        let side_min_v = sv
            .iter()
            .filter(|v| v.normal_f32()[1].abs() < 0.5)
            .map(|v| v.uv_f32()[1])
            .fold(1.0f32, f32::min);
        assert!((side_min_v - 10.0 / 16.0).abs() < 0.02);

        // 5. Multi-face vine (`north=true,east=true`) emits 2 double-sided quads (16 verts) offset 0.8/16.
        let vine = make_props(
            "minecraft:vine",
            BlockShape::RedstoneWire,
            "north=true,east=true,south=false",
            false,
        );
        let (mut vv, mut vi) = (Vec::new(), Vec::new());
        emit_flat_layer(&mut vv, &mut vi, 0, 0, 0, &vine, 15, 0);
        assert_eq!(vv.len(), 16);
        assert!(
            vv.iter()
                .any(|v| (v.position_f32()[2] - 0.8 / 16.0).abs() < 0.04)
        );
    }

    #[test]
    fn w06_wall_torches_lanterns_chains_candles_and_rods() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let base_props = reg.get(rc_world::blocks::STONE).clone();
        let make_props = |name: &str, shape: BlockShape, state_props: &str, emission: u8| {
            let mut p = base_props.clone();
            p.name = name.to_string().into();
            p.solid = false;
            p.opaque = false;
            p.shape = shape;
            p.light_emission = emission;
            p.state_properties = Some(state_props.into());
            p
        };

        // 1. Soul wall torch facing east tilts 22.5° toward +X and stamps emissive + soul cyan bloom (0x02).
        let soul_wt = make_props(
            "minecraft:soul_wall_torch",
            BlockShape::Torch,
            "facing=east",
            10,
        );
        let (mut wtv, mut wti) = (Vec::new(), Vec::new());
        emit_torch_column(&mut wtv, &mut wti, 0, 0, 0, &soul_wt, 15, 10);
        assert_eq!(wtv.len(), 24);
        // Top flame face (face_idx=2, verts 8..12) has tilted normal (~sin(22.5°)=0.383 on +X) & soul bloom flag 0x02
        let n_top = wtv[8].normal_f32();
        assert!(
            (n_top[0] - 22.5f32.to_radians().sin()).abs() < 0.05,
            "expected +X tilt normal, got {n_top:?}"
        );
        assert_eq!((wtv[8].word3 >> 24) & 0xFF, 0x02);
        assert_ne!(wtv[8].word2 & (1 << 27), 0);

        // 2. Hanging lantern emits body (24) + cap (24) + crossed chain hook (16) = 64 verts; standing omits hook (48).
        let hang_lan = make_props("minecraft:lantern", BlockShape::Lantern, "hanging=true", 15);
        let stand_lan = make_props(
            "minecraft:lantern",
            BlockShape::Lantern,
            "hanging=false",
            15,
        );
        let (mut hlv, mut hli) = (Vec::new(), Vec::new());
        let (mut slv, mut sli) = (Vec::new(), Vec::new());
        emit_lantern(&mut hlv, &mut hli, 0, 0, 0, &hang_lan, 15, 15);
        emit_lantern(&mut slv, &mut sli, 0, 0, 0, &stand_lan, 15, 15);
        assert_eq!(hlv.len(), 64);
        assert_eq!(slv.len(), 48);

        // 3. Chain along X axis emits 4 double-sided cutout quads (16 verts) spanning X in [0..1].
        let chain_x = make_props("minecraft:chain", BlockShape::Pane, "axis=x", 0);
        let world = World::new();
        let (mut cv, mut ci) = (Vec::new(), Vec::new());
        emit_pane_connected(
            &world, &reg, 0, 0, 0, &mut cv, &mut ci, 0, 0, 0, &chain_x, 15, 0,
        );
        assert_eq!(cv.len(), 16);
        let max_cx = cv
            .iter()
            .map(|v| v.position_f32()[0])
            .fold(0.0f32, f32::max);
        assert!((max_cx - 1.0).abs() < 0.02);

        // 4. 3 lit candles emit 3 wax pillars + 3 glowing wicks (6 * 24 = 144 verts) with emissive wicks.
        let candles3 = make_props(
            "minecraft:white_candle",
            BlockShape::Lantern,
            "candles=3,lit=true",
            9,
        );
        let (mut kdv, mut kdi) = (Vec::new(), Vec::new());
        emit_lantern(&mut kdv, &mut kdi, 0, 0, 0, &candles3, 15, 9);
        assert_eq!(kdv.len(), 144);
        assert!(
            kdv.iter()
                .any(|v| ((v.word3 >> 24) & 0xFF) == 0x01 && (v.word2 & (1 << 27)) != 0)
        );

        // 5. End rod facing east emits base at X in [0..1/16] + rod spanning X in [1/16..1.0] (48 verts).
        let end_rod = make_props("minecraft:end_rod", BlockShape::Torch, "facing=east", 14);
        let (mut erv, mut eri) = (Vec::new(), Vec::new());
        emit_torch_column(&mut erv, &mut eri, 0, 0, 0, &end_rod, 15, 14);
        assert_eq!(erv.len(), 48);
        assert!(
            (erv.iter()
                .map(|v| v.position_f32()[0])
                .fold(0.0f32, f32::max)
                - 1.0)
                .abs()
                < 0.02
        );
    }

    #[test]
    fn w07_redstone_wire_diode_lever_button_piston_and_hopper() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let base_props = reg.get(rc_world::blocks::STONE).clone();
        let make_props = |name: &str, shape: BlockShape, state_props: &str| {
            let mut p = base_props.clone();
            p.name = name.to_string().into();
            p.solid = false;
            p.opaque = false;
            p.shape = shape;
            p.state_properties = Some(state_props.into());
            p
        };

        // 1. Redstone wire power=15 with north=up, east=side emits dot + 2 floor arms + 1 vertical climbing wire (16 verts)
        //    with bright red RGB (#FF3300 -> R=255, G=51, B=0) and emissive + 0x08 bloom flag.
        let wire15 = make_props(
            "minecraft:redstone_wire",
            BlockShape::RedstoneWire,
            "north=up,south=none,east=side,west=none,power=15",
        );
        let (mut wv, mut wi) = (Vec::new(), Vec::new());
        emit_flat_layer(&mut wv, &mut wi, 0, 0, 0, &wire15, 15, 0);
        assert_eq!(wv.len(), 16);
        assert_eq!(wv[0].biome_rgb() & 0xFF, 0xFF);
        assert_eq!((wv[0].word3 >> 24) & 0xFF, 0x08);
        assert!(
            wv.iter().any(|v| (v.position_f32()[1] - 1.0).abs() < 0.02),
            "north=up must climb to y=1.0"
        );

        // 2. Repeater with delay=4 emits 2/16 base (24) + 2 torch pins (48) = 72 verts.
        let rep4 = make_props(
            "minecraft:repeater",
            BlockShape::RedstoneWire,
            "facing=north,delay=4,powered=true",
        );
        let (mut rv, mut ri) = (Vec::new(), Vec::new());
        emit_flat_layer(&mut rv, &mut ri, 0, 0, 0, &rep4, 15, 0);
        assert_eq!(rv.len(), 72);

        // 3. Comparator in subtract mode emits base (24) + 3 torch pins (72) = 96 verts.
        let comp = make_props(
            "minecraft:comparator",
            BlockShape::RedstoneWire,
            "facing=east,mode=subtract,powered=true",
        );
        let (mut cv, mut ci) = (Vec::new(), Vec::new());
        emit_flat_layer(&mut cv, &mut ci, 0, 0, 0, &comp, 15, 0);
        assert_eq!(cv.len(), 96);

        // 4. Floor lever emits base (24) + ±45° tilted handle (24) = 48 verts; pressed button has 1/16 height.
        let lever = make_props(
            "minecraft:lever",
            BlockShape::Torch,
            "face=floor,facing=north,powered=true",
        );
        let (mut lv, mut li) = (Vec::new(), Vec::new());
        emit_torch_column(&mut lv, &mut li, 0, 0, 0, &lever, 15, 0);
        assert_eq!(lv.len(), 48);

        let btn_on = make_props(
            "minecraft:stone_button",
            BlockShape::Torch,
            "face=floor,facing=north,powered=true",
        );
        let (mut bv, mut bi) = (Vec::new(), Vec::new());
        emit_torch_column(&mut bv, &mut bi, 0, 0, 0, &btn_on, 15, 0);
        let btn_h = bv
            .iter()
            .map(|v| v.position_f32()[1])
            .fold(0.0f32, f32::max);
        assert!((btn_h - 1.0 / 16.0).abs() < 0.02);

        // 5. Extended piston (12/16 recessed), piston_head (T-shaped 48 verts), and hopper (7 boxes = 168 verts).
        let pist = make_props(
            "minecraft:piston",
            BlockShape::FullCube,
            "facing=up,extended=true",
        );
        let (mut pv, mut pi) = (Vec::new(), Vec::new());
        emit_utility_block(&mut pv, &mut pi, 0, 0, 0, &pist, "piston", 15, 0);
        assert!(
            (pv.iter()
                .map(|v| v.position_f32()[1])
                .fold(0.0f32, f32::max)
                - 12.0 / 16.0)
                .abs()
                < 0.02
        );

        let phead = make_props(
            "minecraft:piston_head",
            BlockShape::Torch,
            "facing=east,type=sticky,short=false",
        );
        let (mut phv, mut phi) = (Vec::new(), Vec::new());
        emit_torch_column(&mut phv, &mut phi, 0, 0, 0, &phead, 15, 0);
        assert_eq!(phv.len(), 48);

        let hop = make_props("minecraft:hopper", BlockShape::Lantern, "facing=east");
        let (mut hv, mut hi) = (Vec::new(), Vec::new());
        emit_utility_block(&mut hv, &mut hi, 0, 0, 0, &hop, "hopper", 15, 0);
        assert_eq!(hv.len(), 168);
    }

    #[test]
    fn w08_rails_all_shapes_and_3d_workstations() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let base_props = reg.get(rc_world::blocks::STONE).clone();
        let make_props = |name: &str, shape: BlockShape, state_props: &str| {
            let mut p = base_props.clone();
            p.name = name.to_string().into();
            p.solid = false;
            p.opaque = false;
            p.shape = shape;
            p.state_properties = Some(state_props.into());
            p
        };

        // 1. Ascending east powered rail rises from y=1/16 to y=17/16 (1.0625) and sets emissive + 0x08 bloom.
        let prail = make_props(
            "minecraft:powered_rail",
            BlockShape::RedstoneWire,
            "shape=ascending_east,powered=true",
        );
        let (mut rv, mut ri) = (Vec::new(), Vec::new());
        emit_flat_layer(&mut rv, &mut ri, 0, 0, 0, &prail, 15, 0);
        assert_eq!(rv.len(), 8); // double-sided quad
        let max_y = rv
            .iter()
            .map(|v| v.position_f32()[1])
            .fold(0.0f32, f32::max);
        assert!(
            (max_y - 17.0 / 16.0).abs() < 0.02,
            "ascending rail must reach 17/16, got {max_y}"
        );
        assert_eq!((rv[0].word3 >> 24) & 0xFF, 0x08);

        // 2. Water cauldron level=2 emits basin (120) + 4 legs (96) + water surface (4) = 220 verts at y=12/16.
        let wcaul = make_props("minecraft:water_cauldron", BlockShape::FullCube, "level=2");
        let (mut cv, mut ci) = (Vec::new(), Vec::new());
        emit_utility_block(&mut cv, &mut ci, 0, 0, 0, &wcaul, "water_cauldron", 15, 0);
        assert_eq!(cv.len(), 220);
        assert!(
            cv.iter()
                .any(|v| (v.position_f32()[1] - 12.0 / 16.0).abs() < 0.02)
        );

        // 3. Brewing stand with 2 bottles emits 3 feet + rod + 2 bottle arms = 6 * 24 = 144 verts.
        let brew = make_props(
            "minecraft:brewing_stand",
            BlockShape::Lantern,
            "has_bottle_0=true,has_bottle_1=false,has_bottle_2=true",
        );
        let (mut bv, mut bi) = (Vec::new(), Vec::new());
        emit_utility_block(&mut bv, &mut bi, 0, 0, 0, &brew, "brewing_stand", 15, 0);
        assert_eq!(bv.len(), 144);

        // 4. Stonecutter emits base (24) + double-sided sawblade cutout (8) = 32 verts.
        let sc = make_props(
            "minecraft:stonecutter",
            BlockShape::FullCube,
            "facing=north",
        );
        let (mut sv, mut si) = (Vec::new(), Vec::new());
        emit_utility_block(&mut sv, &mut si, 0, 0, 0, &sc, "stonecutter", 15, 0);
        assert_eq!(sv.len(), 32);

        // 5. Lectern emits plinth (24) + pedestal (24) + 22.5° tilted desk (24) = 72 verts.
        let lec = make_props("minecraft:lectern", BlockShape::FullCube, "facing=south");
        let (mut lv, mut li) = (Vec::new(), Vec::new());
        emit_utility_block(&mut lv, &mut li, 0, 0, 0, &lec, "lectern", 15, 0);
        assert_eq!(lv.len(), 72);

        // 6. Lit soul campfire emits 4 logs (96) + crossed flame cutout (16) = 112 verts with 0x02 soul bloom.
        let camp = make_props(
            "minecraft:soul_campfire",
            BlockShape::SlabBottom,
            "lit=true",
        );
        let (mut cfv, mut cfi) = (Vec::new(), Vec::new());
        emit_utility_block(&mut cfv, &mut cfi, 0, 0, 0, &camp, "soul_campfire", 15, 10);
        assert_eq!(cfv.len(), 112);
        assert!(
            cfv.iter()
                .any(|v| ((v.word3 >> 24) & 0xFF) == 0x02 && (v.word2 & (1 << 27)) != 0)
        );
    }

    #[test]
    fn w09_crops_jitter_potted_plants_dripstone_amethyst_and_ocean_blocks() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let base_props = reg.get(rc_world::blocks::STONE).clone();
        let make_props = |name: &str, shape: BlockShape, state_props: &str| {
            let mut p = base_props.clone();
            p.name = name.to_string().into();
            p.solid = false;
            p.opaque = false;
            p.shape = shape;
            p.state_properties = Some(state_props.into());
            p
        };

        let farm = make_props("minecraft:farmland", BlockShape::FullCube, "moisture=7");
        let (mut fv, mut fi) = (Vec::new(), Vec::new());
        emit_utility_block(&mut fv, &mut fi, 0, 0, 0, &farm, "farmland", 15, 0);
        let farm_h = fv
            .iter()
            .map(|v| v.position_f32()[1])
            .fold(0.0f32, f32::max);
        assert!((farm_h - 15.0 / 16.0).abs() < 0.02);

        let wheat = make_props("minecraft:wheat", BlockShape::CrossPlant, "age=7");
        let (mut wv, mut wi) = (Vec::new(), Vec::new());
        let empty_bg = SectionBiomeGrid { cells: None };
        emit_cross_quads_for_block(&mut wv, &mut wi, 0, 0, 0, 5, 7, &wheat, 15, 0, &empty_bg);
        assert_eq!(wv.len(), 32);

        let (ox, oz) = mojang_plant_xz_offset(123, -456);
        assert!((-0.25..=0.25).contains(&ox) && (-0.25..=0.25).contains(&oz));
        assert_eq!((ox, oz), mojang_plant_xz_offset(123, -456));

        let pot = make_props("minecraft:potted_poppy", BlockShape::CrossPlant, "");
        let (mut pv, mut pi) = (Vec::new(), Vec::new());
        emit_cross_quads_for_block(&mut pv, &mut pi, 0, 0, 0, 0, 0, &pot, 15, 0, &empty_bg);
        assert_eq!(pv.len(), 44);

        let am = make_props(
            "minecraft:amethyst_cluster",
            BlockShape::CrossPlant,
            "facing=east",
        );
        let (mut av, mut ai) = (Vec::new(), Vec::new());
        emit_cross_quads_for_block(&mut av, &mut ai, 0, 0, 0, 0, 0, &am, 15, 5, &empty_bg);
        assert_eq!(av.len(), 16);
        assert_eq!((av[0].word3 >> 24) & 0xFF, 0x10);

        let scaf = make_props("minecraft:scaffolding", BlockShape::Lantern, "bottom=true");
        let (mut sv, mut si) = (Vec::new(), Vec::new());
        emit_utility_block(&mut sv, &mut si, 0, 0, 0, &scaf, "scaffolding", 15, 0);
        assert_eq!(sv.len(), 144);

        let pickles = make_props(
            "minecraft:sea_pickle",
            BlockShape::Lantern,
            "pickles=4,waterlogged=true",
        );
        let (mut spv, mut spi) = (Vec::new(), Vec::new());
        emit_lantern(&mut spv, &mut spi, 0, 0, 0, &pickles, 15, 15);
        assert_eq!(spv.len(), 96);
        assert_eq!((spv[0].word3 >> 24) & 0xFF, 0x02);
    }

    #[test]
    fn w13_still_water_meshes_at_vanilla_8_over_9_height_and_underside() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        world.set_block(4, 4, 4, rc_world::blocks::WATER);
        let mesh = mesh_section(&world, &reg, SectionPos::new(0, 0, 0));
        assert!(!mesh.water_vertices.is_empty());
        let max_y = mesh
            .water_vertices
            .iter()
            .map(|v| v.position_f32()[1])
            .fold(0.0f32, f32::max);
        // 4 + 8/9 ~= 4.8889 (1/32 quantization -> 4.875 or 4.90625)
        assert!(
            (max_y - (4.0 + 8.0 / 9.0)).abs() < 0.04,
            "expected still water top near 4.8889, got {max_y}"
        );
        // Underside (-Y normal) must also be emitted for underwater sky view
        assert!(mesh.water_vertices.iter().any(|v| v.normal_f32()[1] < -0.7));
    }

    #[test]
    fn w17_per_vertex_biome_blend_and_fixed_leaf_tints() {
        use rc_world::{BiomeTintEntry, BiomeTintPalette, BiomeTintSource};
        use std::sync::Arc;

        let mut reg = BlockRegistry::bootstrap_vanilla_subset();
        let palette = Arc::new(BiomeTintPalette {
            entries: vec![
                BiomeTintEntry {
                    grass_rgb: [0.05, 0.80, 0.05], // vibrant green
                    ..BiomeTintEntry::default()
                },
                BiomeTintEntry {
                    grass_rgb: [0.80, 0.60, 0.10], // dry desert gold
                    ..BiomeTintEntry::default()
                },
            ],
            default_entry: BiomeTintEntry::default(),
            blend_radius: 2,
            swamp_warm_grass: [0.15, 0.17, 0.04],
            swamp_cool_grass: [0.07, 0.18, 0.05],
        });
        reg.set_biome_palette(palette);

        let mut world = World::new();
        let mut sec0 = rc_world::ChunkSection::empty();
        sec0.set_uniform_biome(0);
        sec0.set(15, 4, 8, rc_world::blocks::GRASS);
        world.insert_section(SectionPos::new(0, 0, 0), sec0);

        let mut sec1 = rc_world::ChunkSection::empty();
        sec1.set_uniform_biome(1);
        sec1.set(0, 4, 8, rc_world::blocks::GRASS);
        world.insert_section(SectionPos::new(1, 0, 0), sec1);

        let bg0 = SectionBiomeGrid::build(&world, &reg, SectionPos::new(0, 0, 0));
        let bg1 = SectionBiomeGrid::build(&world, &reg, SectionPos::new(1, 0, 0));
        // Exact cross-chunk seam continuity: x=16 in sec0 == x=0 in sec1
        assert_eq!(
            bg0.sample_word3(BiomeTintSource::Grass, 16.0, 5.0, 8.0),
            bg1.sample_word3(BiomeTintSource::Grass, 0.0, 5.0, 8.0),
        );
        // Fixed Vanilla birch/spruce leaf tints ignore biome palette
        assert_eq!(
            bg0.sample_word3(BiomeTintSource::FixedSrgb(0x80A755), 8.0, 5.0, 8.0),
            pack_srgb_hex_to_word3(0x80A755),
        );
        assert_eq!(
            bg0.sample_word3(BiomeTintSource::FixedSrgb(0x619961), 8.0, 5.0, 8.0),
            pack_srgb_hex_to_word3(0x619961),
        );
        assert_eq!(
            bg0.sample_word3(BiomeTintSource::None, 8.0, 5.0, 8.0),
            DEFAULT_VERTEX_BIOME_RGB,
        );
    }

    #[test]
    fn w19_anchor_aware_wind_flags_keep_roots_and_ceilings_static() {
        let base = PackedVertex::pack(1, 1, 1, 2, 3, 0, 1);
        let root = base.with_wind_anchor(WindSway::GroundRooted, 0.0);
        assert_eq!(root.word2 & (1 << 31), 0, "ground root must never sway");
        let top = base.with_wind_anchor(WindSway::GroundRooted, 1.0);
        assert_ne!(top.word2 & (1 << 31), 0, "ground plant top must sway");
        assert_eq!((top.extra_flags() >> 5) & 3, 0);

        let upper_bot = base.with_wind_anchor(WindSway::TallUpper, 0.0);
        let upper_top = base.with_wind_anchor(WindSway::TallUpper, 1.0);
        assert_eq!(
            (upper_bot.extra_flags() >> 5) & 3,
            0,
            "tall upper waist must match lower top"
        );
        assert_eq!(
            (upper_top.extra_flags() >> 5) & 3,
            1,
            "tall upper top uses mode 1"
        );

        let hang_anchor = base.with_wind_anchor(WindSway::Hanging, 1.0);
        let hang_tip = base.with_wind_anchor(WindSway::Hanging, 0.0);
        assert_eq!(
            hang_anchor.word2 & (1 << 31),
            0,
            "hanging ceiling anchor must stay static"
        );
        assert_eq!((hang_tip.extra_flags() >> 5) & 3, 2);

        let leaf = base.with_wind_anchor(WindSway::Leaves, 0.5);
        assert_eq!((leaf.extra_flags() >> 5) & 3, 3);
    }
}
