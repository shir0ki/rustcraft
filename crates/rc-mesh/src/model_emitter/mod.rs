//! Prebaked JSON block model emitter and custom non-cube geometry (stairs, slabs, doors, panes, torches, plants).

use rc_world::{BiomeTintSource, BlockRegistry, BlockStateId, BlockTint};

use crate::biome_tint::SectionBiomeGrid;
use crate::block_model;
use crate::lighting;
use crate::non_cube;
use crate::section_builder::{FACES, PADDED_DIM, PADDED_VOL, padded_idx};
use crate::vertex::{DEFAULT_VERTEX_BIOME_RGB, PackedVertex};

/// F31: Unified micro normal offset (`1/32` block = 1 LSB of `PackedVertex` 10-bit local coord
/// quantization) applied along face normals to eliminate coplanar Z-fighting on attached decals,
/// wall overlays, and overlapping JSON block model quads without quantizing back to zero.
pub const MICRO_NORMAL_OFFSET: f32 = 1.0 / 32.0;

#[inline]
fn offset_pos_along_normal(pos: [f32; 3], normal: [f32; 3], distance: f32) -> [f32; 3] {
    [
        pos[0] + normal[0] * distance,
        pos[1] + normal[1] * distance,
        pos[2] + normal[2] * distance,
    ]
}

#[inline]
fn quad_aabb(corners: &[[f32; 3]; 4]) -> ([f32; 3], [f32; 3]) {
    let mut min = corners[0];
    let mut max = corners[0];
    for c in &corners[1..] {
        for a in 0..3 {
            if c[a] < min[a] {
                min[a] = c[a];
            }
            if c[a] > max[a] {
                max[a] = c[a];
            }
        }
    }
    (min, max)
}

#[inline]
fn coplanar_aabb_overlaps(a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3])) -> bool {
    const EPS: f32 = 1e-3;
    let mut strict_axes = 0u8;
    for i in 0..3 {
        if a.1[i] < b.0[i] - EPS || b.1[i] < a.0[i] - EPS {
            return false;
        }
        let a_span = a.1[i] - a.0[i];
        let b_span = b.1[i] - b.0[i];
        if a_span > EPS && b_span > EPS && a.1[i] > b.0[i] + EPS && b.1[i] > a.0[i] + EPS {
            strict_axes += 1;
        }
    }
    strict_axes >= 2
}

/// Zero-allocation stack tracker for coplanar overlapping quads within a single block model.
struct CoplanarQuadTracker {
    entries: [([i8; 3], i16, [f32; 3], [f32; 3]); 16],
    len: usize,
}

impl CoplanarQuadTracker {
    #[inline]
    fn new() -> Self {
        Self {
            entries: [([0; 3], 0, [0.0; 3], [0.0; 3]); 16],
            len: 0,
        }
    }

    /// Returns a multiple of `MICRO_NORMAL_OFFSET` when `corners` either overlaps an earlier
    /// coplanar quad facing the same direction (e.g. grass_block_side_overlay) or is a
    /// non-cullface surface decal flush with a unit-block boundary facing inward.
    #[inline]
    fn normal_offset_for(
        &mut self,
        local_corners: &[[f32; 3]; 4],
        normal: [f32; 3],
        has_cullface: bool,
    ) -> f32 {
        let qn = [
            (normal[0] * 16.0).round().clamp(-16.0, 16.0) as i8,
            (normal[1] * 16.0).round().clamp(-16.0, 16.0) as i8,
            (normal[2] * 16.0).round().clamp(-16.0, 16.0) as i8,
        ];
        let c0 = local_corners[0];
        let plane_d = c0[0] * normal[0] + c0[1] * normal[1] + c0[2] * normal[2];
        let qd = (plane_d * 32.0).round().clamp(-1024.0, 1024.0) as i16;
        let aabb = quad_aabb(local_corners);

        let mut layer = 0u32;
        for &(prev_n, prev_d, prev_min, prev_max) in &self.entries[..self.len] {
            if prev_n == qn && prev_d == qd && coplanar_aabb_overlaps(aabb, (prev_min, prev_max)) {
                layer += 1;
            }
        }
        if self.len < self.entries.len() {
            self.entries[self.len] = (qn, qd, aabb.0, aabb.1);
            self.len += 1;
        }
        if layer > 0 {
            return MICRO_NORMAL_OFFSET * (layer as f32);
        }

        if !has_cullface {
            const BOUNDARY_EPS: f32 = 1e-3;
            let flush_min = (normal[0] > 0.9
                && local_corners.iter().all(|c| c[0].abs() < BOUNDARY_EPS))
                || (normal[1] > 0.9 && local_corners.iter().all(|c| c[1].abs() < BOUNDARY_EPS))
                || (normal[2] > 0.9 && local_corners.iter().all(|c| c[2].abs() < BOUNDARY_EPS));
            let flush_max = (normal[0] < -0.9
                && local_corners
                    .iter()
                    .all(|c| (c[0] - 1.0).abs() < BOUNDARY_EPS))
                || (normal[1] < -0.9
                    && local_corners
                        .iter()
                        .all(|c| (c[1] - 1.0).abs() < BOUNDARY_EPS))
                || (normal[2] < -0.9
                    && local_corners
                        .iter()
                        .all(|c| (c[2] - 1.0).abs() < BOUNDARY_EPS));
            if flush_min || flush_max {
                return MICRO_NORMAL_OFFSET;
            }
        }
        0.0
    }
}

#[allow(clippy::too_many_arguments)]
pub fn emit_resolved_model_quads(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: usize,
    y: usize,
    z: usize,
    props: &rc_world::BlockProps,
    quads: &[non_cube::TexturedModelQuad],
    padded_opaque: &[bool; PADDED_VOL],
    padded_light: &lighting::PaddedLightCache,
    biome_rgb: u32,
) -> usize {
    let px = (x + 1) as isize;
    let py = (y + 1) as isize;
    let pz = (z + 1) as isize;
    let mut culled = 0usize;

    let clamp_pad = |v: isize| -> usize { v.clamp(0, (PADDED_DIM - 1) as isize) as usize };
    let mut coplanar_tracker = CoplanarQuadTracker::new();

    for quad in quads {
        // 1. Neighbor cullface check against 18×18×18 padded_opaque
        if let Some(cf) = quad.cullface {
            let (nx, ny, nz) = match cf {
                block_model::BlockFace::Down => (px, py - 1, pz),
                block_model::BlockFace::Up => (px, py + 1, pz),
                block_model::BlockFace::North => (px, py, pz - 1),
                block_model::BlockFace::South => (px, py, pz + 1),
                block_model::BlockFace::West => (px - 1, py, pz),
                block_model::BlockFace::East => (px + 1, py, pz),
            };
            if padded_opaque[padded_idx(clamp_pad(nx), clamp_pad(ny), clamp_pad(nz))] {
                culled += 1;
                continue;
            }
        }

        // 2. Dominant normal axis & tangent axes for per-corner smooth lighting / AO
        let n = quad.quad.normal;
        let ax = n[0].abs();
        let ay = n[1].abs();
        let az = n[2].abs();
        let (dir, u_axis, v_axis, dom_axis): ([isize; 3], [isize; 3], [isize; 3], usize) =
            if ax >= ay && ax >= az {
                let s = if n[0] >= 0.0 { 1 } else { -1 };
                ([s, 0, 0], [0, 1, 0], [0, 0, 1], 0)
            } else if ay >= ax && ay >= az {
                let s = if n[1] >= 0.0 { 1 } else { -1 };
                ([0, s, 0], [1, 0, 0], [0, 0, 1], 1)
            } else {
                let s = if n[2] >= 0.0 { 1 } else { -1 };
                ([0, 0, s], [1, 0, 0], [0, 1, 0], 2)
            };

        let disable_ao = !quad.ambient_occlusion || props.light_emission > 0;
        let tint = if quad.tint_index.is_some() {
            props.tint
        } else {
            BlockTint::None
        };

        let mut samples = [lighting::VertexLightSample {
            ao: 3,
            sky_light: 15,
            block_light: props.light_emission,
        }; 4];

        for (i, corner) in quad.quad.corners.iter().enumerate() {
            let rel = [
                corner[0] - x as f32,
                corner[1] - y as f32,
                corner[2] - z as f32,
            ];
            let axis_val = rel[dom_axis];
            let on_exterior = quad.cullface.is_some()
                || (dir[dom_axis] > 0 && axis_val > 0.98)
                || (dir[dom_axis] < 0 && axis_val < 0.02);

            let cx = if on_exterior { px + dir[0] } else { px };
            let cy = if on_exterior { py + dir[1] } else { py };
            let cz = if on_exterior { pz + dir[2] } else { pz };

            let rel_u =
                rel[0] * u_axis[0] as f32 + rel[1] * u_axis[1] as f32 + rel[2] * u_axis[2] as f32;
            let rel_v =
                rel[0] * v_axis[0] as f32 + rel[1] * v_axis[1] as f32 + rel[2] * v_axis[2] as f32;
            let su: isize = if rel_u >= 0.5 { 1 } else { -1 };
            let sv: isize = if rel_v >= 0.5 { 1 } else { -1 };

            let c_x = clamp_pad(cx);
            let c_y = clamp_pad(cy);
            let c_z = clamp_pad(cz);
            let center_light = padded_light.get(c_x, c_y, c_z);

            let s1x = clamp_pad(cx + su * u_axis[0]);
            let s1y = clamp_pad(cy + su * u_axis[1]);
            let s1z = clamp_pad(cz + su * u_axis[2]);
            let side1_opaque = padded_opaque[padded_idx(s1x, s1y, s1z)];
            let side1_light = padded_light.get(s1x, s1y, s1z);

            let s2x = clamp_pad(cx + sv * v_axis[0]);
            let s2y = clamp_pad(cy + sv * v_axis[1]);
            let s2z = clamp_pad(cz + sv * v_axis[2]);
            let side2_opaque = padded_opaque[padded_idx(s2x, s2y, s2z)];
            let side2_light = padded_light.get(s2x, s2y, s2z);

            let crx = clamp_pad(cx + su * u_axis[0] + sv * v_axis[0]);
            let cry = clamp_pad(cy + su * u_axis[1] + sv * v_axis[1]);
            let crz = clamp_pad(cz + su * u_axis[2] + sv * v_axis[2]);
            let corner_opaque = padded_opaque[padded_idx(crx, cry, crz)];
            let corner_light = padded_light.get(crx, cry, crz);

            let mut sample = lighting::sample_smooth_vertex_light(
                center_light,
                side1_opaque,
                side1_light,
                side2_opaque,
                side2_light,
                corner_opaque,
                corner_light,
                props.light_emission,
            );
            if disable_ao {
                sample.ao = 3;
            }
            samples[i] = sample;
        }

        let local_corners = [
            [
                quad.quad.corners[0][0] - x as f32,
                quad.quad.corners[0][1] - y as f32,
                quad.quad.corners[0][2] - z as f32,
            ],
            [
                quad.quad.corners[1][0] - x as f32,
                quad.quad.corners[1][1] - y as f32,
                quad.quad.corners[1][2] - z as f32,
            ],
            [
                quad.quad.corners[2][0] - x as f32,
                quad.quad.corners[2][1] - y as f32,
                quad.quad.corners[2][2] - z as f32,
            ],
            [
                quad.quad.corners[3][0] - x as f32,
                quad.quad.corners[3][1] - y as f32,
                quad.quad.corners[3][2] - z as f32,
            ],
        ];
        let normal_eps = coplanar_tracker.normal_offset_for(
            &local_corners,
            quad.quad.normal,
            quad.cullface.is_some(),
        );
        let base = verts.len() as u32;
        for i in 0..4 {
            let pos = if normal_eps > 0.0 {
                offset_pos_along_normal(quad.quad.corners[i], quad.quad.normal, normal_eps)
            } else {
                quad.quad.corners[i]
            };
            let v = PackedVertex::from_model_vertex(
                pos,
                quad.quad.normal,
                quad.uvs[i],
                samples[i].ao,
                quad.quad.tile_idx as u16,
                true,
                tint,
                samples[i].sky_light,
                samples[i].block_light,
                biome_rgb,
                0,
            )
            .with_props_flags(props);
            verts.push(v);
        }

        let ql = lighting::QuadLightSamples { corners: samples };
        if ql.flip_diagonal() {
            indices.extend_from_slice(&[base + 1, base + 2, base + 3, base + 1, base + 3, base]);
        } else {
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    culled
}

/// W04: Zero-allocation emitter for prebaked Vanilla JSON block models stored in
/// [`rc_world::CompiledBlockModelTable`]. Handles `cullface` neighbor culling, per-corner
/// smooth sky/block lighting + AO, `tint_index`-gated biome tinting, and anisotropic AO flip.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_prebaked_model(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    state: BlockStateId,
    props: &rc_world::BlockProps,
    quads: &[rc_world::PrebakedModelQuad],
    padded_blocks: &[BlockStateId],
    padded_opaque: &[bool],
    registry: &BlockRegistry,
    padded_light: &lighting::PaddedLightCache,
    biome_grid: &SectionBiomeGrid,
) -> usize {
    let px = (x + 1) as isize;
    let py = (y + 1) as isize;
    let pz = (z + 1) as isize;
    let mut culled = 0usize;

    #[inline]
    fn clamp_pad(v: isize) -> usize {
        v.clamp(0, (PADDED_DIM - 1) as isize) as usize
    }
    let mut coplanar_tracker = CoplanarQuadTracker::new();

    for quad in quads {
        if let Some(cf) = quad.cullface {
            let (dx, dy, dz): (isize, isize, isize) = match cf {
                0 => (0, -1, 0), // Down
                1 => (0, 1, 0),  // Up
                2 => (0, 0, -1), // North
                3 => (0, 0, 1),  // South
                4 => (-1, 0, 0), // West
                _ => (1, 0, 0),  // East
            };
            let nx = (px + dx) as usize;
            let ny = (py + dy) as usize;
            let nz = (pz + dz) as usize;
            let n_pidx = padded_idx(nx, ny, nz);
            let cull_same_translucent = if props.is_translucent {
                let neighbor = padded_blocks[n_pidx];
                if neighbor == BlockStateId::AIR {
                    false
                } else if neighbor == state {
                    true
                } else {
                    let nprops = registry.get(neighbor);
                    nprops.is_translucent
                        && (props.canonical_state == nprops.canonical_state
                            || props.name == nprops.name)
                }
            } else {
                false
            };
            if padded_opaque[n_pidx] || cull_same_translucent {
                culled += 1;
                continue;
            }
        }

        let n = quad.normal;
        let ax = n[0].abs();
        let ay = n[1].abs();
        let az = n[2].abs();
        let (dir, u_axis, v_axis, dom_axis): ([isize; 3], [isize; 3], [isize; 3], usize) =
            if ax >= ay && ax >= az {
                let s = if n[0] >= 0.0 { 1 } else { -1 };
                ([s, 0, 0], [0, 1, 0], [0, 0, 1], 0)
            } else if ay >= ax && ay >= az {
                let s = if n[1] >= 0.0 { 1 } else { -1 };
                ([0, s, 0], [1, 0, 0], [0, 0, 1], 1)
            } else {
                let s = if n[2] >= 0.0 { 1 } else { -1 };
                ([0, 0, s], [1, 0, 0], [0, 1, 0], 2)
            };

        let disable_ao = !quad.ambient_occlusion || props.light_emission > 0;
        let tint = if quad.tint_index.is_some() {
            props.tint
        } else {
            BlockTint::None
        };

        let mut samples = [lighting::VertexLightSample {
            ao: 3,
            sky_light: 15,
            block_light: props.light_emission,
        }; 4];

        for (i, rel) in quad.corners.iter().enumerate() {
            let axis_val = rel[dom_axis];
            let on_exterior = quad.cullface.is_some()
                || (dir[dom_axis] > 0 && axis_val > 0.98)
                || (dir[dom_axis] < 0 && axis_val < 0.02);

            let cx = if on_exterior { px + dir[0] } else { px };
            let cy = if on_exterior { py + dir[1] } else { py };
            let cz = if on_exterior { pz + dir[2] } else { pz };

            let rel_u =
                rel[0] * u_axis[0] as f32 + rel[1] * u_axis[1] as f32 + rel[2] * u_axis[2] as f32;
            let rel_v =
                rel[0] * v_axis[0] as f32 + rel[1] * v_axis[1] as f32 + rel[2] * v_axis[2] as f32;
            let su: isize = if rel_u >= 0.5 { 1 } else { -1 };
            let sv: isize = if rel_v >= 0.5 { 1 } else { -1 };

            let center_light = padded_light.get(clamp_pad(cx), clamp_pad(cy), clamp_pad(cz));

            let s1x = clamp_pad(cx + su * u_axis[0]);
            let s1y = clamp_pad(cy + su * u_axis[1]);
            let s1z = clamp_pad(cz + su * u_axis[2]);
            let side1_opaque = padded_opaque[padded_idx(s1x, s1y, s1z)];
            let side1_light = padded_light.get(s1x, s1y, s1z);

            let s2x = clamp_pad(cx + sv * v_axis[0]);
            let s2y = clamp_pad(cy + sv * v_axis[1]);
            let s2z = clamp_pad(cz + sv * v_axis[2]);
            let side2_opaque = padded_opaque[padded_idx(s2x, s2y, s2z)];
            let side2_light = padded_light.get(s2x, s2y, s2z);

            let crx = clamp_pad(cx + su * u_axis[0] + sv * v_axis[0]);
            let cry = clamp_pad(cy + su * u_axis[1] + sv * v_axis[1]);
            let crz = clamp_pad(cz + su * u_axis[2] + sv * v_axis[2]);
            let corner_opaque = padded_opaque[padded_idx(crx, cry, crz)];
            let corner_light = padded_light.get(crx, cry, crz);

            let mut sample = lighting::sample_smooth_vertex_light(
                center_light,
                side1_opaque,
                side1_light,
                side2_opaque,
                side2_light,
                corner_opaque,
                corner_light,
                props.light_emission,
            );
            if disable_ao {
                sample.ao = 3;
            }
            samples[i] = sample;
        }

        let base = verts.len() as u32;
        let quad_tint_source = if quad.tint_index.is_some() {
            props.tint_source
        } else {
            BiomeTintSource::None
        };
        let normal_eps =
            coplanar_tracker.normal_offset_for(&quad.corners, quad.normal, quad.cullface.is_some());
        for i in 0..4 {
            let base_pos = [
                x as f32 + quad.corners[i][0],
                y as f32 + quad.corners[i][1],
                z as f32 + quad.corners[i][2],
            ];
            let pos = if normal_eps > 0.0 {
                offset_pos_along_normal(base_pos, quad.normal, normal_eps)
            } else {
                base_pos
            };
            let corner_biome_rgb =
                biome_grid.sample_word3(quad_tint_source, pos[0], pos[1], pos[2]);
            let v = PackedVertex::from_model_vertex(
                pos,
                quad.normal,
                quad.uvs[i],
                samples[i].ao,
                quad.tile_id,
                true,
                tint,
                samples[i].sky_light,
                samples[i].block_light,
                corner_biome_rgb,
                0,
            )
            .with_props_flags(props)
            .with_wind_anchor(props.wind_sway, quad.corners[i][1]);
            verts.push(v);
        }

        let ql = lighting::QuadLightSamples { corners: samples };
        if ql.flip_diagonal() {
            indices.extend_from_slice(&[base + 1, base + 2, base + 3, base + 1, base + 3, base]);
        } else {
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    culled
}

/// W04: Emit an axis-aligned cuboid `[min_x..max_x, min_y..max_y, min_z..max_z]` in local block
/// coordinates `[0.0..1.0]` with exact Mojang pixel-proportional UV cropping (zero texture squishing).
/// `skip_face_mask` uses bit `face_idx` (`0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z`) to omit internal faces.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_uv_cropped_box(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    min_pos: [f32; 3],
    max_pos: [f32; 3],
    skip_face_mask: u8,
    sky_light: u8,
    block_light: u8,
) {
    const CARDINAL_NORMALS: [[f32; 3]; 6] = [
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    for (face_idx, face) in FACES.iter().enumerate() {
        if (skip_face_mask & (1u8 << face_idx)) != 0 {
            continue;
        }
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let normal = CARDINAL_NORMALS[face_idx];
        let base = verts.len() as u32;
        for corner in &face.corners {
            let lx = if corner[0] == 0 {
                min_pos[0]
            } else {
                max_pos[0]
            };
            let ly = if corner[1] == 0 {
                min_pos[1]
            } else {
                max_pos[1]
            };
            let lz = if corner[2] == 0 {
                min_pos[2]
            } else {
                max_pos[2]
            };
            // Mojang 1:1 auto-UV projection for each cardinal face:
            //   +X: u = 1 - z, v = 1 - y
            //   -X: u = z,     v = 1 - y
            //   +Y: u = x,     v = z
            //   -Y: u = x,     v = 1 - z
            //   +Z: u = x,     v = 1 - y
            //   -Z: u = 1 - x, v = 1 - y
            let (u, v) = match face_idx {
                0 => (1.0 - lz, 1.0 - ly),
                1 => (lz, 1.0 - ly),
                2 => (lx, lz),
                3 => (lx, 1.0 - lz),
                4 => (lx, 1.0 - ly),
                _ => (1.0 - lx, 1.0 - ly),
            };
            verts.push(
                PackedVertex::from_model_vertex(
                    [x as f32 + lx, y as f32 + ly, z as f32 + lz],
                    normal,
                    [u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)],
                    3,
                    tex_id,
                    direct,
                    props.tint,
                    sky_light,
                    block_light,
                    DEFAULT_VERTEX_BIOME_RGB,
                    0,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[inline]
pub(crate) fn emit_portal_pane(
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
    let (planes, normals, half_x, half_z): ([[[u32; 3]; 4]; 2], [u32; 2], bool, bool) = if along_x {
        (
            [
                [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]],
                [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
            ],
            [4, 5],
            false,
            true,
        )
    } else {
        (
            [
                [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
                [[0, 0, 1], [0, 0, 0], [0, 1, 0], [0, 1, 1]],
            ],
            [0, 1],
            true,
            false,
        )
    };
    for (p_idx, corners) in planes.iter().enumerate() {
        let base = verts.len() as u32;
        for (c_idx, c) in corners.iter().enumerate() {
            let v = PackedVertex::pack_sub(
                x + c[0],
                y + c[1],
                z + c[2],
                normals[p_idx],
                3,
                c_idx as u32,
                tex_id,
                direct,
                BlockTint::None,
                half_x,
                false,
                half_z,
                0,
                sky_light,
                block_light,
            )
            .with_raw_mat_flags(true, false, true, true);
            verts.push(v);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}


/// Helper to emit pre-transformed quads from `non_cube` with optional forced emissive / bloom extra_flags.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_transformed_quads(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    quads: &[non_cube::TransformedBoxQuad],
    force_emissive: bool,
    extra_flags: u8,
    sky_light: u8,
    block_light: u8,
) {
    for q in quads {
        let (tex_id, direct) = props.tile_for_face(q.face_idx);
        let base = verts.len() as u32;
        for i in 0..4 {
            let mut v = PackedVertex::from_model_vertex(
                [
                    x as f32 + q.corners[i][0],
                    y as f32 + q.corners[i][1],
                    z as f32 + q.corners[i][2],
                ],
                q.normal,
                q.uvs[i],
                3,
                tex_id,
                direct,
                props.tint,
                sky_light,
                block_light,
                DEFAULT_VERTEX_BIOME_RGB,
                extra_flags,
            )
            .with_props_flags(props);
            if force_emissive {
                v.word2 |= 1 << 27;
            }
            verts.push(v);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}


mod panes_lanterns;
mod plants;
mod slabs_stairs;
mod torches_doors;

pub(crate) use panes_lanterns::{
    emit_attached_surface_quad, emit_lantern, emit_pane_connected,
};
pub use plants::mojang_plant_xz_offset;
pub(crate) use plants::emit_cross_quads_for_block;
pub(crate) use slabs_stairs::{dot_axis, emit_slab, emit_stair};
pub(crate) use torches_doors::{
    emit_door, emit_torch_column, emit_wall_shelf, rod_box_for_facing,
};
