//! Lantern, attached surface decal, and connected glass pane / iron bars emitters.

use rc_world::{BlockRegistry, BlockShape, World};

use super::{
    MICRO_NORMAL_OFFSET, emit_transformed_quads, emit_uv_cropped_box, offset_pos_along_normal,
};
use crate::non_cube;
use crate::vertex::{DEFAULT_VERTEX_BIOME_RGB, PackedVertex};

/// W06: Emit standing/hanging Lanterns (`lantern` / `soul_lantern` with crossed iron chain hook),
/// 1..4 staggered Candles (`candles=1..4`, `lit=true/false` glowing wicks), or compact 6/16×9/16×6/16
/// decorative blocks (Flower Pot, Skull, Heavy Core, etc.).
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_lantern(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);

    // W09: Sea Pickles (`pickles=1..4`, `waterlogged=true/false` cyan-green glow)
    if short == "sea_pickle" {
        let count: usize = props
            .state_prop("pickles")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 4);
        let glowing = props.state_prop("waterlogged") != Some("false");
        let eff_blk = if glowing {
            block_light.max(3 + (count as u8) * 3)
        } else {
            block_light
        };
        let pods: &[(f32, f32, f32)] = match count {
            1 => &[(6.0, 6.0, 6.0)],
            2 => &[(3.0, 4.0, 6.0), (9.0, 8.0, 7.0)],
            3 => &[(3.0, 3.0, 6.0), (9.0, 5.0, 7.0), (6.0, 10.0, 5.0)],
            _ => &[
                (2.0, 2.0, 6.0),
                (9.0, 3.0, 7.0),
                (3.0, 9.0, 5.0),
                (10.0, 10.0, 6.0),
            ],
        };
        for &(px0, pz0, ph) in pods {
            let quads = non_cube::build_transformed_box_quads(
                [px0 / 16.0, 0.0, pz0 / 16.0],
                [(px0 + 4.0) / 16.0, ph / 16.0, (pz0 + 4.0) / 16.0],
                [0.5; 3],
                'y',
                0.0,
                [0.0; 3],
                None,
            );
            emit_transformed_quads(
                verts,
                indices,
                x,
                y,
                z,
                props,
                &quads,
                glowing,
                if glowing { 0x02 } else { 0 },
                sky_light,
                eff_blk,
            );
        }
        return;
    }

    // 1. Candles (`candles=1..4`, `lit=true/false`): staggered heights + glowing wicks when lit.
    if short == "candle" || short.ends_with("_candle") {
        let count: usize = props
            .state_prop("candles")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1)
            .clamp(1, 4);
        let lit = props.state_prop("lit") == Some("true");
        let eff_blk = if lit {
            block_light.max((count as u8) * 3)
        } else {
            block_light
        };

        // Exact Mojang Vanilla candle pillar coordinates (in 1/16 pixel units): (x0, z0, height)
        let layout: &[(f32, f32, f32)] = match count {
            1 => &[(7.0, 7.0, 6.0)],
            2 => &[(5.0, 7.0, 6.0), (9.0, 6.0, 5.0)],
            3 => &[(8.0, 6.0, 6.0), (5.0, 8.0, 5.0), (9.0, 9.0, 3.0)],
            _ => &[
                (9.0, 5.0, 6.0),
                (5.0, 6.0, 5.0),
                (8.0, 8.0, 5.0),
                (6.0, 9.0, 3.0),
            ],
        };
        for &(px0, pz0, ph) in layout {
            let min = [px0 / 16.0, 0.0, pz0 / 16.0];
            let max = [(px0 + 2.0) / 16.0, ph / 16.0, (pz0 + 2.0) / 16.0];
            emit_uv_cropped_box(
                verts, indices, x, y, z, props, min, max, 0, sky_light, eff_blk,
            );

            // Centered 1/16 wick on top of each candle (`lit=true` activates warm emissive micro-glow)
            let wmin = [(px0 + 0.5) / 16.0, ph / 16.0, (pz0 + 0.5) / 16.0];
            let wmax = [(px0 + 1.5) / 16.0, (ph + 1.0) / 16.0, (pz0 + 1.5) / 16.0];
            let wquads = non_cube::build_transformed_box_quads(
                wmin, wmax, [0.5; 3], 'y', 0.0, [0.0; 3], None,
            );
            emit_transformed_quads(
                verts,
                indices,
                x,
                y,
                z,
                props,
                &wquads,
                lit,
                if lit { 0x01 } else { 0 },
                sky_light,
                if lit { 15 } else { eff_blk },
            );
        }
        return;
    }

    // 2. Lanterns (`lantern` / `soul_lantern`): standing vs `hanging=true` with crossed chain hook.
    if (short == "lantern" || short == "soul_lantern") && props.state_properties.is_some() {
        let hanging = props.state_prop("hanging") == Some("true");
        let bloom_flag: u8 = if short == "soul_lantern" { 0x02 } else { 0x01 };
        let dy = if hanging { 1.0 / 16.0 } else { 0.0 };

        // Main lantern cage: 6/16 x 7/16 x 6/16 (`[5..11, dy..dy+7, 5..11]`)
        let body = non_cube::build_transformed_box_quads(
            [5.0 / 16.0, dy, 5.0 / 16.0],
            [11.0 / 16.0, dy + 7.0 / 16.0, 11.0 / 16.0],
            [0.5; 3],
            'y',
            0.0,
            [0.0; 3],
            None,
        );
        emit_transformed_quads(
            verts,
            indices,
            x,
            y,
            z,
            props,
            &body,
            true,
            bloom_flag,
            sky_light,
            block_light,
        );

        // Top iron cap: 4/16 x 2/16 x 4/16 (`[6..10, dy+7..dy+9, 6..10]`)
        let cap = non_cube::build_transformed_box_quads(
            [6.0 / 16.0, dy + 7.0 / 16.0, 6.0 / 16.0],
            [10.0 / 16.0, dy + 9.0 / 16.0, 10.0 / 16.0],
            [0.5; 3],
            'y',
            0.0,
            [0.0; 3],
            None,
        );
        emit_transformed_quads(
            verts,
            indices,
            x,
            y,
            z,
            props,
            &cap,
            false,
            0,
            sky_light,
            block_light,
        );

        if hanging {
            // Crossed iron chain hook from top of cap (10/16) up to ceiling (16/16)
            let hook = non_cube::build_chain_cross_quads('y', 10.0 / 16.0, 1.0, 0.0, 6.0 / 16.0);
            emit_transformed_quads(
                verts,
                indices,
                x,
                y,
                z,
                props,
                &hook,
                false,
                0,
                sky_light,
                block_light,
            );
        }
        return;
    }

    // 3. Compact 6/16 x 9/16 x 6/16 prism fallback (Flower Pot, Skull, Heavy Core, minimal test lantern)
    emit_uv_cropped_box(
        verts,
        indices,
        x,
        y,
        z,
        props,
        [5.0 / 16.0, 0.0, 5.0 / 16.0],
        [11.0 / 16.0, 9.0 / 16.0, 11.0 / 16.0],
        0,
        sky_light,
        block_light,
    );
}

/// Emit a single wall/surface-attached quad inset by unified `MICRO_NORMAL_OFFSET` (`1/32` block)
/// along its face normal to eliminate Z-fighting (ladders, vines, glow lichen, sculk vein, resin clump).
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_attached_surface_quad(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    attach_face: u8, // 0=North(-Z wall), 1=South(+Z wall), 2=West(-X wall), 3=East(+X wall), 4=Up(+Y ceil), 5=Down(-Y floor)
    double_sided: bool,
    sky_light: u8,
    block_light: u8,
) {
    let (tex_id, direct) = props.tile_for_face(0);
    let (flush_corners, normal, uvs): ([[f32; 3]; 4], [f32; 3], [[f32; 2]; 4]) = match attach_face {
        0 => (
            // Attached to North (-Z) wall, facing South (+Z)
            [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            [0.0, 0.0, 1.0],
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        1 => (
            // Attached to South (+Z) wall, facing North (-Z)
            [
                [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
            ],
            [0.0, 0.0, -1.0],
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        2 => (
            // Attached to West (-X) wall, facing East (+X)
            [
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 1.0],
            ],
            [1.0, 0.0, 0.0],
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        3 => (
            // Attached to East (+X) wall, facing West (-X)
            [
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
            ],
            [-1.0, 0.0, 0.0],
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        4 => (
            // Attached to Ceiling (+Y), facing Down (-Y)
            [
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            [0.0, -1.0, 0.0],
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        _ => (
            // Attached to Floor (-Y), facing Up (+Y)
            [
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
            ],
            [0.0, 1.0, 0.0],
            [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
        ),
    };

    let corners = [
        offset_pos_along_normal(flush_corners[0], normal, MICRO_NORMAL_OFFSET),
        offset_pos_along_normal(flush_corners[1], normal, MICRO_NORMAL_OFFSET),
        offset_pos_along_normal(flush_corners[2], normal, MICRO_NORMAL_OFFSET),
        offset_pos_along_normal(flush_corners[3], normal, MICRO_NORMAL_OFFSET),
    ];

    let base = verts.len() as u32;
    for i in 0..4 {
        verts.push(
            PackedVertex::from_model_vertex(
                [
                    x as f32 + corners[i][0],
                    y as f32 + corners[i][1],
                    z as f32 + corners[i][2],
                ],
                normal,
                uvs[i],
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

    if double_sided {
        let back_n = [-normal[0], -normal[1], -normal[2]];
        let back_base = verts.len() as u32;
        for i in [0usize, 3, 2, 1] {
            verts.push(
                PackedVertex::from_model_vertex(
                    [
                        x as f32 + corners[i][0],
                        y as f32 + corners[i][1],
                        z as f32 + corners[i][2],
                    ],
                    back_n,
                    uvs[i],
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
        indices.extend_from_slice(&[
            back_base,
            back_base + 1,
            back_base + 2,
            back_base,
            back_base + 2,
            back_base + 3,
        ]);
    }
}

#[inline]
fn connects_to_pane(world: &World, registry: &BlockRegistry, wx: i32, wy: i32, wz: i32) -> bool {
    let p = registry.get(world.get_block(wx, wy, wz));
    let short = p.name.strip_prefix("minecraft:").unwrap_or(&p.name);
    p.opaque || p.shape == BlockShape::Pane || short.ends_with("_wall")
}

/// W05: Emit 4-way dynamically connected Glass Panes / Stained Glass Panes / Iron Bars with exact
/// `2/16` centered `*_pane_top` rim UV, same-color translucent internal face culling, and `0.8/16`
/// wall-offset Ladders.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_pane_connected(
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
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);

    // Ladders attach to the opposite wall of `facing` with 0.8/16 inward offset (zero Z-fighting).
    if short == "ladder" {
        let attach_face: u8 = match props.state_prop("facing") {
            Some("south") => 0, // facing South -> attached to North (-Z) wall
            Some("north") => 1, // facing North -> attached to South (+Z) wall
            Some("east") => 2,  // facing East -> attached to West (-X) wall
            Some("west") => 3,  // facing West -> attached to East (+X) wall
            _ => match props.facing & 0x03 {
                1 => 0,
                0 => 1,
                2 => 2,
                _ => 3,
            },
        };
        emit_attached_surface_quad(
            verts,
            indices,
            x,
            y,
            z,
            props,
            attach_face,
            true,
            sky_light,
            block_light,
        );
        return;
    }

    // W06: Chains (`chain`, `iron_chain`, `*_chain`) use orthogonal double-sided cutout cross planes along X/Y/Z.
    if short == "chain" || short.ends_with("_chain") {
        let axis = match props.state_prop("axis") {
            Some("x") => 'x',
            Some("z") => 'z',
            _ => 'y',
        };
        let quads = non_cube::build_chain_cross_quads(axis, 0.0, 1.0, 0.0, 1.0);
        emit_transformed_quads(
            verts,
            indices,
            x,
            y,
            z,
            props,
            &quads,
            false,
            0,
            sky_light,
            block_light,
        );
        return;
    }

    let resolve_conn = |key: &str, nx: i32, nz: i32| -> bool {
        match props.state_prop(key) {
            Some("true") => true,
            Some("false") => false,
            _ => connects_to_pane(world, registry, nx, wy, nz),
        }
    };
    let conn_e = resolve_conn("east", wx + 1, wz);
    let conn_w = resolve_conn("west", wx - 1, wz);
    let conn_s = resolve_conn("south", wx, wz + 1);
    let conn_n = resolve_conn("north", wx, wz - 1);

    // For translucent stained glass panes, cull internal connecting faces between adjacent
    // same-color panes (and between the center post and attached arms) to prevent double-alpha ghosting.
    let cull_internal = props.is_translucent;
    let same_pane = |nx: i32, nz: i32| -> bool {
        cull_internal && registry.get(world.get_block(nx, wy, nz)).name == props.name
    };

    let mut post_skip: u8 = 0;
    if cull_internal {
        if conn_e {
            post_skip |= 1 << 0;
        }
        if conn_w {
            post_skip |= 1 << 1;
        }
        if conn_s {
            post_skip |= 1 << 4;
        }
        if conn_n {
            post_skip |= 1 << 5;
        }
    }

    // Full-height 2/16 x 2/16 center post (`7/16..9/16` = `0.4375..0.5625`).
    // Top/bottom faces use `props.tile_for_face(2/3)` (`*_pane_top`) with exact 2/16 centered UV.
    emit_uv_cropped_box(
        verts,
        indices,
        x,
        y,
        z,
        props,
        [7.0 / 16.0, 0.0, 7.0 / 16.0],
        [9.0 / 16.0, 1.0, 9.0 / 16.0],
        post_skip,
        sky_light,
        block_light,
    );

    if conn_e {
        let mut mask = if cull_internal { 1 << 1 } else { 0 }; // skip -X meeting center post
        if same_pane(wx + 1, wz) {
            mask |= 1 << 0; // skip +X meeting adjacent same-color stained glass pane
        }
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.5, 0.0, 7.0 / 16.0],
            [1.0, 1.0, 9.0 / 16.0],
            mask,
            sky_light,
            block_light,
        );
    }
    if conn_w {
        let mut mask = if cull_internal { 1 << 0 } else { 0 };
        if same_pane(wx - 1, wz) {
            mask |= 1 << 1;
        }
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 0.0, 7.0 / 16.0],
            [0.5, 1.0, 9.0 / 16.0],
            mask,
            sky_light,
            block_light,
        );
    }
    if conn_s {
        let mut mask = if cull_internal { 1 << 5 } else { 0 };
        if same_pane(wx, wz + 1) {
            mask |= 1 << 4;
        }
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [7.0 / 16.0, 0.0, 0.5],
            [9.0 / 16.0, 1.0, 1.0],
            mask,
            sky_light,
            block_light,
        );
    }
    if conn_n {
        let mut mask = if cull_internal { 1 << 4 } else { 0 };
        if same_pane(wx, wz - 1) {
            mask |= 1 << 5;
        }
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [7.0 / 16.0, 0.0, 0.0],
            [9.0 / 16.0, 1.0, 0.5],
            mask,
            sky_light,
            block_light,
        );
    }
}

