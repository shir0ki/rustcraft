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

pub mod block_model;
pub mod non_cube;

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
            | ((sub_mode & 0x03) << 25);
        let word1 = (texture_id as u32)
            | ((direct_atlas as u32) << 16)
            | (((tint as u32) & 0x03) << 17)
            | (((block_light as u32) & 0x0F) << 19)
            | (((sky_light as u32) & 0x0F) << 23);
        Self { word0, word1 }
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

#[inline]
fn vertex_ao(side1: bool, side2: bool, corner: bool) -> u32 {
    if side1 && side2 {
        0
    } else {
        3 - (side1 as u32 + side2 as u32 + corner as u32)
    }
}

/// Build a culled, AO-lit mesh for `section_pos`.
pub fn mesh_section(world: &World, registry: &BlockRegistry, section_pos: SectionPos) -> SectionMesh {
    let mut mesh = SectionMesh::default();
    let Some(section) = world.section(section_pos) else {
        return mesh;
    };
    if section.is_empty() {
        return mesh;
    }

    let base_x = section_pos.x * SECTION_SIZE as i32;
    let base_y = section_pos.y * SECTION_SIZE as i32;
    let base_z = section_pos.z * SECTION_SIZE as i32;

    for y in 0..SECTION_SIZE {
        for z in 0..SECTION_SIZE {
            for x in 0..SECTION_SIZE {
                let state = section.get(x, y, z);
                if state == BlockStateId::AIR {
                    continue;
                }
                let props = registry.get(state);
                let wx = base_x + x as i32;
                let wy = base_y + y as i32;
                let wz = base_z + z as i32;

                match props.shape {
                    BlockShape::CrossPlant | BlockShape::Torch => {
                        let (tex_id, direct) = props.tile_for_face(0);
                        let (sky_l, blk_l) = world.get_light(wx, wy, wz);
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
                    BlockShape::SlabBottom | BlockShape::SlabTop | BlockShape::Bed => {
                        let is_top = props.shape == BlockShape::SlabTop;
                        let (sky_l, blk_l) = world.get_light(wx, wy + 1, wz);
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
                        let (sky_l, blk_l) = world.get_light(wx, wy + 1, wz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_stair(&mut mesh.vertices, &mut mesh.indices, x as u32, y as u32, z as u32, props, sky_l, blk_l);
                        continue;
                    }
                    BlockShape::Door => {
                        let (sky_l, blk_l) = world.get_light(wx, wy, wz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_door(&mut mesh.vertices, &mut mesh.indices, x as u32, y as u32, z as u32, props, sky_l, blk_l);
                        continue;
                    }
                    BlockShape::RedstoneWire => {
                        let (sky_l, blk_l) = world.get_light(wx, wy, wz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_flat_layer(&mut mesh.vertices, &mut mesh.indices, x as u32, y as u32, z as u32, props, sky_l, blk_l);
                        continue;
                    }
                    BlockShape::Fence => {
                        let (sky_l, blk_l) = world.get_light(wx, wy, wz);
                        let blk_l = blk_l.max(props.light_emission);
                        emit_fence(&mut mesh.vertices, &mut mesh.indices, x as u32, y as u32, z as u32, props, sky_l, blk_l);
                        continue;
                    }
                    BlockShape::FullCube => {}
                }

                for (face_idx, face) in FACES.iter().enumerate() {
                    let nx = wx + face.dir[0];
                    let ny = wy + face.dir[1];
                    let nz = wz + face.dir[2];
                    let neighbor = world.get_block(nx, ny, nz);

                    // Cull hidden faces against opaque neighbors or identical translucent blocks.
                    if registry.is_opaque(neighbor) || (!props.opaque && neighbor == state) {
                        continue;
                    }

                    let (tex_id, direct) = props.tile_for_face(face_idx);
                    let (target_verts, target_indices) = if props.is_water {
                        (&mut mesh.water_vertices, &mut mesh.water_indices)
                    } else {
                        (&mut mesh.vertices, &mut mesh.indices)
                    };
                    let v_base = target_verts.len() as u32;
                    let mut aos = [3u32; 4];
                    let mut smooth_luma = [0u32; 4];
                    let (center_sky, center_blk) = world.get_light(nx, ny, nz);

                    for (c_idx, corner) in face.corners.iter().enumerate() {
                        let su = if dot_axis(corner, face.u_axis) > 0 { 1 } else { -1 };
                        let sv = if dot_axis(corner, face.v_axis) > 0 { 1 } else { -1 };

                        let s1_pos = (
                            nx + face.u_axis[0] * su,
                            ny + face.u_axis[1] * su,
                            nz + face.u_axis[2] * su,
                        );
                        let s2_pos = (
                            nx + face.v_axis[0] * sv,
                            ny + face.v_axis[1] * sv,
                            nz + face.v_axis[2] * sv,
                        );
                        let cr_pos = (
                            nx + face.u_axis[0] * su + face.v_axis[0] * sv,
                            ny + face.u_axis[1] * su + face.v_axis[1] * sv,
                            nz + face.u_axis[2] * su + face.v_axis[2] * sv,
                        );

                        let s1 = registry.is_opaque(world.get_block(s1_pos.0, s1_pos.1, s1_pos.2));
                        let s2 = registry.is_opaque(world.get_block(s2_pos.0, s2_pos.1, s2_pos.2));
                        let cr = registry.is_opaque(world.get_block(cr_pos.0, cr_pos.1, cr_pos.2));
                        let ao = vertex_ao(s1, s2, cr);
                        aos[c_idx] = ao;

                        // 1:1 Vanilla Smooth Lighting: average sky & block light across the
                        // non-opaque neighbor cells around each vertex (blocking diagonal leak when s1 && s2).
                        let mut sky_sum = center_sky as u32;
                        let mut blk_sum = center_blk as u32;
                        let mut count = 1u32;
                        if !s1 {
                            let (sk, bl) = world.get_light(s1_pos.0, s1_pos.1, s1_pos.2);
                            sky_sum += sk as u32;
                            blk_sum += bl as u32;
                            count += 1;
                        }
                        if !s2 {
                            let (sk, bl) = world.get_light(s2_pos.0, s2_pos.1, s2_pos.2);
                            sky_sum += sk as u32;
                            blk_sum += bl as u32;
                            count += 1;
                        }
                        if !(s1 && s2) && !cr {
                            let (sk, bl) = world.get_light(cr_pos.0, cr_pos.1, cr_pos.2);
                            sky_sum += sk as u32;
                            blk_sum += bl as u32;
                            count += 1;
                        }
                        let v_sky = ((sky_sum + count / 2) / count).min(15) as u8;
                        let v_blk = (((blk_sum + count / 2) / count).min(15) as u8).max(props.light_emission);
                        smooth_luma[c_idx] = v_sky.max(v_blk) as u32;

                        target_verts.push(PackedVertex::pack_lit(
                            x as u32 + corner[0],
                            y as u32 + corner[1],
                            z as u32 + corner[2],
                            face_idx as u32,
                            ao,
                            c_idx as u32,
                            tex_id,
                            direct,
                            props.tint,
                            false,
                            v_sky,
                            v_blk,
                        ));
                    }

                    // Flip quad diagonal when AO or smooth-light interpolation is anisotropic.
                    let diag_a = (aos[0] + aos[2]) * 4 + smooth_luma[0] + smooth_luma[2];
                    let diag_b = (aos[1] + aos[3]) * 4 + smooth_luma[1] + smooth_luma[3];
                    if diag_a > diag_b {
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

    mesh
}

#[allow(clippy::too_many_arguments)]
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
            ));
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
            ));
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
    // 1. Lower full slab (y: 0..0.5)
    emit_slab(verts, indices, x, y, z, props, false, sky_light, block_light);
    // 2. Upper back step (y: 0.5..1.0, z: 0.5..1.0)
    for (face_idx, face) in FACES.iter().enumerate() {
        // Skip internal -Y face at y = 0.5 where the upper step meets the lower slab.
        if face_idx == 3 {
            continue;
        }
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            let (vy, hy) = if corner[1] == 0 { (y, true) } else { (y + 1, false) };
            let (vz, hz) = if corner[2] == 0 { (z, true) } else { (z + 1, false) };
            verts.push(PackedVertex::pack_sub(
                x + corner[0], vy, vz,
                face_idx as u32, 3, c_idx as u32,
                tex_id, direct, props.tint,
                false, hy, hz, 0,
                sky_light, block_light,
            ));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Emit a thin 3/16 Vanilla Door leaf aligned along the block edge.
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
    for (face_idx, face) in FACES.iter().enumerate() {
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let base = verts.len() as u32;
        for (c_idx, corner) in face.corners.iter().enumerate() {
            let sub = if corner[2] == 1 { 2u32 } else { 0u32 };
            let vz = z; // z=0 -> 0.0, z=1 -> +0.1875 (3/16 door thickness)
            verts.push(PackedVertex::pack_sub(
                x + corner[0], y + corner[1], vz,
                face_idx as u32, 3, c_idx as u32,
                tex_id, direct, props.tint,
                false, false, false, sub,
                sky_light, block_light,
            ));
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
        ));
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Emit a centered 4/16 Vanilla Fence post.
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
            ));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let stone = BlockStateId(1);
        world.set_block(0, 0, 0, stone);
        world.set_block(1, 0, 0, stone);

        let mesh = mesh_section(&world, &reg, SectionPos::new(0, 0, 0));
        // 2 cubes = 12 faces minus 2 shared interior faces = 10 quads.
        assert_eq!(mesh.quad_count(), 10);
    }

    #[test]
    fn cross_plant_emits_four_double_sided_quads() {
        let sample = r#"{
            "minecraft:air": { "states": [ { "id": 0 } ] },
            "minecraft:poppy": { "states": [ { "id": 1 } ] }
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json(sample, |_| Some(55)).unwrap();
        let mut world = World::new();
        world.set_block(2, 2, 2, BlockStateId(1));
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
        let props = reg.get(BlockStateId(8));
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
