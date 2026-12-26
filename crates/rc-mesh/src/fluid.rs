//! Sloped water/lava corner heightfield solver, flow vectors, and waterlogged fluid geometry.

use rc_world::{BlockRegistry, BlockShape, World};

use crate::biome_tint::SectionBiomeGrid;
use crate::lighting;
use crate::vertex::PackedVertex;

#[inline]
pub(crate) fn effective_fluid_level(p: &rc_world::BlockProps) -> Option<u8> {
    p.fluid_level
        .or(if p.is_waterlogged { Some(0) } else { None })
}

#[inline]
pub(crate) fn is_water_fluid(p: &rc_world::BlockProps) -> bool {
    p.is_water || p.is_waterlogged
}

#[inline]
pub(crate) fn is_same_fluid(a: &rc_world::BlockProps, b: &rc_world::BlockProps) -> bool {
    effective_fluid_level(a).is_some()
        && effective_fluid_level(b).is_some()
        && is_water_fluid(a) == is_water_fluid(b)
}

/// Compute Vanilla 1:1 fluid corner height at corner `(cx, cz)` (`0..=1` relative to `(wx, wy, wz)`):
/// - If any of the 4 adjacent horizontal cells has the same fluid directly above it, or is a falling
///   waterfall (`level >= 8`), the corner snaps to `1.0`.
/// - Otherwise average valid non-solid same-fluid heights `(8 - (lvl & 7)) / 9.0` across the 2x2 neighborhood
///   (yielding `8/9 ~= 0.8889` i.e. `14.2/16` for still source blocks).
fn sample_fluid_corner_height(
    world: &World,
    registry: &BlockRegistry,
    wx: i32,
    wy: i32,
    wz: i32,
    cx: i32,
    cz: i32,
    self_props: &rc_world::BlockProps,
    self_lvl: u8,
) -> f32 {
    let mut sum = 0.0f32;
    let mut weight_sum = 0u32;
    for dx in (cx - 1)..=cx {
        for dz in (cz - 1)..=cz {
            let gx = wx + dx;
            let gz = wz + dz;
            let gp = registry.get(world.get_block(gx, wy, gz));
            if is_same_fluid(self_props, gp) {
                let above_p = registry.get(world.get_block(gx, wy + 1, gz));
                if is_same_fluid(self_props, above_p) {
                    return 1.0;
                }
                let glvl = effective_fluid_level(gp).unwrap_or(0);
                if glvl >= 8 {
                    return 1.0;
                }
                let h = (8u8.saturating_sub(glvl & 7)) as f32 / 9.0;
                // Vanilla LiquidBlockRenderer::calculateAverageHeight: source/high cells (>= 0.8) have weight 10
                if h >= 0.8 {
                    sum += h * 10.0;
                    weight_sum += 10;
                } else {
                    sum += h;
                    weight_sum += 1;
                }
            } else if !gp.solid && self_lvl > 0 {
                // Non-solid non-fluid (air/plants) tapers flowing streams smoothly toward 0.0
                weight_sum += 1;
            }
        }
    }
    if weight_sum > 0 {
        (sum / weight_sum as f32).clamp(0.05, 1.0)
    } else {
        ((8u8.saturating_sub(self_lvl & 7)) as f32 / 9.0).clamp(0.05, 1.0)
    }
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-5 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Emit Vanilla 1:1 fluid geometry for `water[level=0..15]` and `lava[level=0..15]`:
/// - `14.2/16` (`8/9`) still source height, 2x2 corner-averaged flowing slopes (`level=1..7`),
///   and full-height falling waterfalls (`level=8..15` or same fluid above).
/// - Seam-tight trapezoidal side walls whose top edges match the exact top corner heights.
/// - Dual-sided top surface (upward + downward back-face) so underwater players see the surface overhead.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_fluid_cell(
    world: &World,
    registry: &BlockRegistry,
    padded_light: &lighting::PaddedLightCache,
    px: usize,
    py: usize,
    pz: usize,
    x: u32,
    y: u32,
    z: u32,
    wx: i32,
    wy: i32,
    wz: i32,
    props: &rc_world::BlockProps,
    fluid_lvl: u8,
    biome_grid: &SectionBiomeGrid,
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
) -> usize {
    let mut culled = 0usize;
    let fx = x as f32;
    let fy = y as f32;
    let fz = z as f32;

    let above_props = registry.get(world.get_block(wx, wy + 1, wz));
    let same_above = is_same_fluid(props, above_props);

    let (h_nw, h_ne, h_sw, h_se) = if same_above || fluid_lvl >= 8 {
        (1.0f32, 1.0f32, 1.0f32, 1.0f32)
    } else {
        (
            sample_fluid_corner_height(world, registry, wx, wy, wz, 0, 0, props, fluid_lvl),
            sample_fluid_corner_height(world, registry, wx, wy, wz, 1, 0, props, fluid_lvl),
            sample_fluid_corner_height(world, registry, wx, wy, wz, 0, 1, props, fluid_lvl),
            sample_fluid_corner_height(world, registry, wx, wy, wz, 1, 1, props, fluid_lvl),
        )
    };

    let (self_sky, self_blk_raw) = padded_light.get(px, py, pz);
    let self_blk = self_blk_raw.max(props.light_emission);

    // 4-neighbor Vanilla flow vector (fx_flow, fz_flow) pointing downhill
    let mut flow_x = ((h_nw + h_sw) - (h_ne + h_se)) * 0.5;
    let mut flow_z = ((h_nw + h_ne) - (h_sw + h_se)) * 0.5;
    let self_eff_lvl = if fluid_lvl >= 8 {
        8i32
    } else {
        (8u8.saturating_sub(fluid_lvl & 7)) as i32
    };
    for (dx, dz) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
        let np = registry.get(world.get_block(wx + dx, wy, wz + dz));
        if is_same_fluid(props, np) {
            let nlvl = effective_fluid_level(np).unwrap_or(0);
            let n_eff = if nlvl >= 8 {
                8i32
            } else {
                (8u8.saturating_sub(nlvl & 7)) as i32
            };
            let diff = (self_eff_lvl - n_eff) as f32;
            flow_x += (dx as f32) * diff * 0.25;
            flow_z += (dz as f32) * diff * 0.25;
        } else if !np.solid {
            let below_np = registry.get(world.get_block(wx + dx, wy - 1, wz + dz));
            if is_same_fluid(props, below_np) {
                flow_x += (dx as f32) * 1.5;
                flow_z += (dz as f32) * 1.5;
            }
        }
    }
    let is_flowing_top = flow_x.abs() >= 1e-4 || flow_z.abs() >= 1e-4;
    let top_extra_flags: u8 = if is_flowing_top {
        let angle = flow_z.atan2(flow_x);
        let q = ((angle / std::f32::consts::TAU).rem_euclid(1.0) * 64.0).round() as u32 & 0x3F;
        0x80u8 | (q as u8)
    } else {
        0u8
    };

    // 1. Top surface (+Y) + downward underside (-Y) for underwater sky refraction visibility
    if !same_above {
        let (tex_id, direct) = if is_flowing_top {
            props.fluid_flow_tile()
        } else {
            props.fluid_still_tile()
        };
        let (top_sky, top_blk_raw) = padded_light.get(px, py + 1, pz);
        let sky_l = top_sky.max(self_sky);
        let blk_l = top_blk_raw.max(self_blk);

        let p_sw = [fx, fy + h_sw, fz + 1.0];
        let p_se = [fx + 1.0, fy + h_se, fz + 1.0];
        let p_ne = [fx + 1.0, fy + h_ne, fz];
        let p_nw = [fx, fy + h_nw, fz];

        // Compute true sloped surface normal from corner heights
        let ex = [1.0, 0.5 * ((h_se - h_sw) + (h_ne - h_nw)), 0.0];
        let ez = [0.0, 0.5 * ((h_sw - h_nw) + (h_se - h_ne)), 1.0];
        // ez x ex points upward (+Y)
        let top_n = normalize3([
            ez[1] * ex[2] - ez[2] * ex[1],
            ez[2] * ex[0] - ez[0] * ex[2],
            ez[0] * ex[1] - ez[1] * ex[0],
        ]);
        let bot_n = [-top_n[0], -top_n[1], -top_n[2]];

        let v_base = verts.len() as u32;
        let top_corners = [
            (p_sw, [0.0f32, 1.0]),
            (p_se, [1.0, 1.0]),
            (p_ne, [1.0, 0.0]),
            (p_nw, [0.0, 0.0]),
        ];
        for (pos, uv) in top_corners {
            verts.push(
                PackedVertex::from_model_vertex(
                    pos,
                    top_n,
                    uv,
                    3,
                    tex_id,
                    direct,
                    props.tint,
                    sky_l,
                    blk_l,
                    biome_grid.sample_word3(props.tint_source, pos[0], pos[1], pos[2]),
                    top_extra_flags,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[
            v_base,
            v_base + 1,
            v_base + 2,
            v_base,
            v_base + 2,
            v_base + 3,
        ]);

        // Downward-facing underside quad for underwater view looking up at the surface
        let u_base = verts.len() as u32;
        for (pos, uv) in top_corners {
            verts.push(
                PackedVertex::from_model_vertex(
                    [pos[0], (pos[1] - 0.0015).max(fy), pos[2]],
                    bot_n,
                    uv,
                    3,
                    tex_id,
                    direct,
                    props.tint,
                    self_sky,
                    self_blk,
                    biome_grid.sample_word3(props.tint_source, pos[0], pos[1], pos[2]),
                    top_extra_flags,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[
            u_base,
            u_base + 2,
            u_base + 1,
            u_base,
            u_base + 3,
            u_base + 2,
        ]);
    } else {
        culled += 1;
    }

    // 2. Bottom surface (-Y)
    let below_props = registry.get(world.get_block(wx, wy - 1, wz));
    let below_occluded = (below_props.opaque && below_props.shape == BlockShape::FullCube)
        || is_same_fluid(props, below_props);
    if !below_occluded {
        let (tex_id, direct) = props.tile_for_face(3);
        let (bot_sky, bot_blk_raw) = padded_light.get(px, py - 1, pz);
        let sky_l = bot_sky.max(self_sky);
        let blk_l = bot_blk_raw.max(self_blk);
        let v_base = verts.len() as u32;
        let corners = [
            ([fx, fy, fz], [0.0f32, 0.0]),
            ([fx + 1.0, fy, fz], [1.0, 0.0]),
            ([fx + 1.0, fy, fz + 1.0], [1.0, 1.0]),
            ([fx, fy, fz + 1.0], [0.0, 1.0]),
        ];
        for (pos, uv) in corners {
            verts.push(
                PackedVertex::from_model_vertex(
                    pos,
                    [0.0, -1.0, 0.0],
                    uv,
                    3,
                    tex_id,
                    direct,
                    props.tint,
                    sky_l,
                    blk_l,
                    biome_grid.sample_word3(props.tint_source, pos[0], pos[1], pos[2]),
                    0,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[
            v_base,
            v_base + 1,
            v_base + 2,
            v_base,
            v_base + 2,
            v_base + 3,
        ]);
    } else {
        culled += 1;
    }

    // 3. Four trapezoidal side walls (+X East, -X West, +Z South, -Z North)
    // Corner order matches FACES CCW winding: [bottom_a, bottom_b, top_b, top_a]
    let side_specs: [(usize, i32, i32, [f32; 3], [f32; 2], [f32; 2], f32, f32); 4] = [
        // +X (East): bottom (1,z+1)->(1,z), top (1,h_ne,z)->(1,h_se,z+1)
        (0, 1, 0, [1.0, 0.0, 0.0], [1.0, 1.0], [1.0, 0.0], h_se, h_ne),
        // -X (West): bottom (0,z)->(0,z+1), top (0,h_sw,z+1)->(0,h_nw,z)
        (
            1,
            -1,
            0,
            [-1.0, 0.0, 0.0],
            [0.0, 0.0],
            [0.0, 1.0],
            h_nw,
            h_sw,
        ),
        // +Z (South): bottom (x,1)->(x+1,1), top (x+1,h_se,1)->(x,h_sw,1)
        (4, 0, 1, [0.0, 0.0, 1.0], [0.0, 1.0], [1.0, 1.0], h_sw, h_se),
        // -Z (North): bottom (x+1,0)->(x,0), top (x,h_nw,0)->(x+1,h_ne,0)
        (
            5,
            0,
            -1,
            [0.0, 0.0, -1.0],
            [1.0, 0.0],
            [0.0, 0.0],
            h_ne,
            h_nw,
        ),
    ];

    for (face_idx, dx, dz, normal, xz_a, xz_b, h_a, h_b) in side_specs {
        let nprops = registry.get(world.get_block(wx + dx, wy, wz + dz));
        let occluded = is_same_fluid(props, nprops)
            || (nprops.opaque && nprops.shape == BlockShape::FullCube)
            || h_a.max(h_b) <= 0.001;
        if occluded {
            culled += 1;
            continue;
        }
        let _ = face_idx;
        let n_short = nprops
            .name
            .strip_prefix("minecraft:")
            .unwrap_or(&nprops.name);
        let against_glass = props.is_water
            && (matches!(n_short, "glass" | "tinted_glass" | "glass_pane" | "beacon")
                || n_short.ends_with("_stained_glass")
                || n_short.ends_with("_stained_glass_pane"));
        let ((tex_id, direct), side_extra_flags) = if against_glass {
            let tile = registry
                .water_overlay_tile()
                .map(|t| (t, true))
                .unwrap_or_else(|| props.fluid_still_tile());
            (tile, 0u8)
        } else {
            (props.fluid_flow_tile(), 0xC0u8)
        };
        let npx = (px as i32 + dx) as usize;
        let npz = (pz as i32 + dz) as usize;
        let (nsky, nblk_raw) = padded_light.get(npx, py, npz);
        let sky_l = nsky.max(self_sky);
        let blk_l = nblk_raw.max(self_blk);

        let v_base = verts.len() as u32;
        let quad = [
            ([fx + xz_a[0], fy, fz + xz_a[1]], [0.0f32, 1.0]),
            ([fx + xz_b[0], fy, fz + xz_b[1]], [1.0, 1.0]),
            (
                [fx + xz_b[0], fy + h_b, fz + xz_b[1]],
                [1.0, (1.0 - h_b).clamp(0.0, 1.0)],
            ),
            (
                [fx + xz_a[0], fy + h_a, fz + xz_a[1]],
                [0.0, (1.0 - h_a).clamp(0.0, 1.0)],
            ),
        ];
        for (pos, uv) in quad {
            verts.push(
                PackedVertex::from_model_vertex(
                    pos,
                    normal,
                    uv,
                    3,
                    tex_id,
                    direct,
                    props.tint,
                    sky_l,
                    blk_l,
                    biome_grid.sample_word3(props.tint_source, pos[0], pos[1], pos[2]),
                    side_extra_flags,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[
            v_base,
            v_base + 1,
            v_base + 2,
            v_base,
            v_base + 2,
            v_base + 3,
        ]);
    }

    culled
}
