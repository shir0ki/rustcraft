//! Flat-layer and cutout non-cube block emitters (rails, carpets, snow, torches, chains, crops, etc.).

use super::{build_rail_quad, build_transformed_box_quads};
use crate::model_emitter::{
    emit_attached_surface_quad, emit_transformed_quads, emit_uv_cropped_box,
};
use crate::section_builder::FACES;
use crate::vertex::{DEFAULT_VERTEX_BIOME_RGB, PackedVertex};
use rc_world::BlockTint;

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_flat_layer(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    emit_flat_layer_at(
        verts,
        indices,
        x,
        y,
        z,
        x as i32,
        z as i32,
        props,
        sky_light,
        block_light,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_flat_layer_at(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    wx: i32,
    wz: i32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);

    // W09: Lily Pad: deterministic 90° rotation from world (wx, wz) + biome foliage tinting
    if short == "lily_pad" {
        let h = (wx as i64).wrapping_mul(3_129_871) ^ (wz as i64).wrapping_mul(116_129_781);
        let rot = ((h >> 16) & 3) as usize;
        let base_uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let uvs = [
            base_uv[rot],
            base_uv[(rot + 1) & 3],
            base_uv[(rot + 2) & 3],
            base_uv[(rot + 3) & 3],
        ];
        let (tex_id, direct) = props.tile_for_face(2);
        let ly = 0.25 / 16.0;
        let corners = [
            [0.0, ly, 0.0],
            [0.0, ly, 1.0],
            [1.0, ly, 1.0],
            [1.0, ly, 0.0],
        ];
        let base = verts.len() as u32;
        for i in 0..4 {
            let mut v = PackedVertex::from_model_vertex(
                [
                    x as f32 + corners[i][0],
                    y as f32 + corners[i][1],
                    z as f32 + corners[i][2],
                ],
                [0.0, 1.0, 0.0],
                uvs[i],
                3,
                tex_id,
                direct,
                BlockTint::Foliage,
                sky_light,
                block_light,
                DEFAULT_VERTEX_BIOME_RGB,
                0,
            )
            .with_props_flags(props);
            v.word2 |= 1 << 30;
            verts.push(v);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        return;
    }

    // W07-1: Redstone Wire (`north/south/east/west={none,side,up}`, `power=0..15`)
    // Exact Mojang power curve (#4B0000 -> #FF3200) baked into per-vertex `word3` RGB + subtle glow.
    if short == "redstone_wire" {
        let power: u8 = props
            .state_prop("power")
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0)
            .min(15);
        let (rr, gg, bb): (u8, u8, u8) = if power == 0 {
            (0x4B, 0x00, 0x00)
        } else {
            let f = power as f32 / 15.0;
            let r = ((f * 0.6 + 0.4).clamp(0.0, 1.0) * 255.0).round() as u8;
            let g = ((f * f * 0.7 - 0.5).max(0.0).clamp(0.0, 1.0) * 255.0).round() as u8;
            let b = ((f * f * 0.6 - 0.7).max(0.0).clamp(0.0, 1.0) * 255.0).round() as u8;
            (r, g, b)
        };
        // shader.wgsl unpacks word3 as R=bits 0..7, G=bits 8..15, B=bits 16..23
        let wire_rgb: u32 = (rr as u32) | ((gg as u32) << 8) | ((bb as u32) << 16);
        let glowing = power >= 8;
        let extra = if glowing { 0x08u8 } else { 0u8 };
        let eff_blk = if glowing {
            block_light.max(power / 2)
        } else {
            block_light
        };

        let n_conn = props.state_prop("north").unwrap_or("none");
        let s_conn = props.state_prop("south").unwrap_or("none");
        let e_conn = props.state_prop("east").unwrap_or("none");
        let w_conn = props.state_prop("west").unwrap_or("none");

        let (dot_tile, dot_direct) = props.tile_for_face(2);
        let (line_tile, line_direct) = props.tile_for_face(0);
        let y_wire = 0.015f32;

        let push_wire_quad = |verts: &mut Vec<PackedVertex>,
                              indices: &mut Vec<u32>,
                              corners: [[f32; 3]; 4],
                              normal: [f32; 3],
                              uvs: [[f32; 2]; 4],
                              tile_id: u16,
                              direct: bool| {
            let base = verts.len() as u32;
            for i in 0..4 {
                let mut v = PackedVertex::from_model_vertex(
                    [
                        x as f32 + corners[i][0],
                        y as f32 + corners[i][1],
                        z as f32 + corners[i][2],
                    ],
                    normal,
                    uvs[i],
                    3,
                    tile_id,
                    direct,
                    BlockTint::None,
                    sky_light,
                    eff_blk,
                    wire_rgb,
                    extra,
                )
                .with_props_flags(props);
                if glowing {
                    v.word2 |= 1 << 27;
                }
                verts.push(v);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        };

        // Always emit center dot at junctions or isolated dust
        let has_ns = n_conn != "none" || s_conn != "none";
        let has_ew = e_conn != "none" || w_conn != "none";
        if (!has_ns && !has_ew) || (has_ns && has_ew) {
            push_wire_quad(
                verts,
                indices,
                [
                    [0.0, y_wire, 0.0],
                    [0.0, y_wire, 1.0],
                    [1.0, y_wire, 1.0],
                    [1.0, y_wire, 0.0],
                ],
                [0.0, 1.0, 0.0],
                [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
                dot_tile,
                dot_direct,
            );
        }

        // Horizontal line arms (north=-Z, south=+Z, east=+X, west=-X) + vertical climbing wire when `up`
        const WALL_EPS: f32 = 0.8 / 16.0;
        if n_conn != "none" {
            push_wire_quad(
                verts,
                indices,
                [
                    [0.0, y_wire, 0.0],
                    [0.0, y_wire, 0.5],
                    [1.0, y_wire, 0.5],
                    [1.0, y_wire, 0.0],
                ],
                [0.0, 1.0, 0.0],
                [[0.0, 0.0], [0.0, 0.5], [1.0, 0.5], [1.0, 0.0]],
                line_tile,
                line_direct,
            );
            if n_conn == "up" {
                push_wire_quad(
                    verts,
                    indices,
                    [
                        [0.0, 0.0, WALL_EPS],
                        [1.0, 0.0, WALL_EPS],
                        [1.0, 1.0, WALL_EPS],
                        [0.0, 1.0, WALL_EPS],
                    ],
                    [0.0, 0.0, 1.0],
                    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                    line_tile,
                    line_direct,
                );
            }
        }
        if s_conn != "none" {
            push_wire_quad(
                verts,
                indices,
                [
                    [0.0, y_wire, 0.5],
                    [0.0, y_wire, 1.0],
                    [1.0, y_wire, 1.0],
                    [1.0, y_wire, 0.5],
                ],
                [0.0, 1.0, 0.0],
                [[0.0, 0.5], [0.0, 1.0], [1.0, 1.0], [1.0, 0.5]],
                line_tile,
                line_direct,
            );
            if s_conn == "up" {
                push_wire_quad(
                    verts,
                    indices,
                    [
                        [1.0, 0.0, 1.0 - WALL_EPS],
                        [0.0, 0.0, 1.0 - WALL_EPS],
                        [0.0, 1.0, 1.0 - WALL_EPS],
                        [1.0, 1.0, 1.0 - WALL_EPS],
                    ],
                    [0.0, 0.0, -1.0],
                    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                    line_tile,
                    line_direct,
                );
            }
        }
        if e_conn != "none" {
            push_wire_quad(
                verts,
                indices,
                [
                    [0.5, y_wire, 0.0],
                    [0.5, y_wire, 1.0],
                    [1.0, y_wire, 1.0],
                    [1.0, y_wire, 0.0],
                ],
                [0.0, 1.0, 0.0],
                [[0.0, 0.5], [1.0, 0.5], [1.0, 1.0], [0.0, 1.0]],
                line_tile,
                line_direct,
            );
            if e_conn == "up" {
                push_wire_quad(
                    verts,
                    indices,
                    [
                        [1.0 - WALL_EPS, 0.0, 0.0],
                        [1.0 - WALL_EPS, 0.0, 1.0],
                        [1.0 - WALL_EPS, 1.0, 1.0],
                        [1.0 - WALL_EPS, 1.0, 0.0],
                    ],
                    [-1.0, 0.0, 0.0],
                    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                    line_tile,
                    line_direct,
                );
            }
        }
        if w_conn != "none" {
            push_wire_quad(
                verts,
                indices,
                [
                    [0.0, y_wire, 0.0],
                    [0.0, y_wire, 1.0],
                    [0.5, y_wire, 1.0],
                    [0.5, y_wire, 0.0],
                ],
                [0.0, 1.0, 0.0],
                [[0.0, 0.0], [1.0, 0.0], [1.0, 0.5], [0.0, 0.5]],
                line_tile,
                line_direct,
            );
            if w_conn == "up" {
                push_wire_quad(
                    verts,
                    indices,
                    [
                        [WALL_EPS, 0.0, 1.0],
                        [WALL_EPS, 0.0, 0.0],
                        [WALL_EPS, 1.0, 0.0],
                        [WALL_EPS, 1.0, 1.0],
                    ],
                    [1.0, 0.0, 0.0],
                    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                    line_tile,
                    line_direct,
                );
            }
        }
        return;
    }

    // W07-2: Repeater & Comparator (`2/16` stone base + directional arrow top + dynamic redstone torch pins)
    if short == "repeater" || short == "comparator" {
        let facing = props.state_prop("facing").unwrap_or("north");
        let powered = props.state_prop("powered") == Some("true");
        let rot_y_deg: f32 = match facing {
            "east" => -90.0,
            "south" => 180.0,
            "west" => 90.0,
            _ => 0.0, // north
        };
        let base_quads = build_transformed_box_quads(
            [0.0, 0.0, 0.0],
            [1.0, 2.0 / 16.0, 1.0],
            [0.5, 0.0, 0.5],
            'y',
            rot_y_deg,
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
            &base_quads,
            false,
            0,
            sky_light,
            block_light,
        );

        // Emit dynamic redstone torch pins (`props.tile_for_face(3)` carries redstone_torch / redstone_torch_off)
        let (torch_tile, torch_direct) = props.tile_for_face(3);
        let emit_pin = |verts: &mut Vec<PackedVertex>,
                        indices: &mut Vec<u32>,
                        px0: f32,
                        pz0: f32,
                        py1: f32,
                        lit: bool| {
            let side_uv = [7.0 / 16.0, 6.0 / 16.0, 9.0 / 16.0, 11.0 / 16.0];
            let top_uv = [7.0 / 16.0, 6.0 / 16.0, 9.0 / 16.0, 8.0 / 16.0];
            let quads = build_transformed_box_quads(
                [px0 / 16.0, 2.0 / 16.0, pz0 / 16.0],
                [(px0 + 2.0) / 16.0, py1 / 16.0, (pz0 + 2.0) / 16.0],
                [0.5, 0.0, 0.5],
                'y',
                rot_y_deg,
                [0.0; 3],
                Some([side_uv, side_uv, top_uv, top_uv, side_uv, side_uv]),
            );
            for q in &quads {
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
                        torch_tile,
                        torch_direct,
                        BlockTint::None,
                        sky_light,
                        if lit { block_light.max(9) } else { block_light },
                        DEFAULT_VERTEX_BIOME_RGB,
                        if lit { 0x08 } else { 0 },
                    )
                    .with_props_flags(props);
                    if lit {
                        v.word2 |= 1 << 27;
                    }
                    verts.push(v);
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        };

        if short == "repeater" {
            let delay: u32 = props
                .state_prop("delay")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(1)
                .clamp(1, 4);
            // Fixed output torch at front (z=2..4) + movable delay torch (z=6..12)
            emit_pin(verts, indices, 7.0, 2.0, 7.0, powered);
            let delay_z = 6.0 + ((delay - 1) as f32) * 2.0;
            emit_pin(verts, indices, 7.0, delay_z, 7.0, powered);
        } else {
            let subtract = props.state_prop("mode") == Some("subtract");
            // Two rear input torches + front subtract/compare torch
            emit_pin(verts, indices, 4.0, 11.0, 7.0, powered);
            emit_pin(verts, indices, 10.0, 11.0, 7.0, powered);
            emit_pin(
                verts,
                indices,
                7.0,
                2.0,
                if subtract { 7.0 } else { 5.0 },
                subtract,
            );
        }
        return;
    }

    // W07-3: Pressure Plates (`*_pressure_plate`): `powered=true` pressed down to 0.5/16 (else 1/16)
    if short.ends_with("_pressure_plate") {
        let powered = props.state_prop("powered") == Some("true")
            || props
                .state_prop("power")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0)
                > 0;
        let h = if powered { 0.5 / 16.0 } else { 1.0 / 16.0 };
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [1.0 / 16.0, 0.0, 1.0 / 16.0],
            [15.0 / 16.0, h, 15.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        return;
    }

    // 1. Multi-layer Snow (`layers=1..8`): height = layers * 2/16, side UV strictly cropped to `layers * 2` px.
    if short == "snow" {
        let layers: u32 = props
            .state_prop("layers")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .clamp(1, 8);
        let h = (layers as f32) * (2.0 / 16.0);
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 0.0, 0.0],
            [1.0, h, 1.0],
            0,
            sky_light,
            block_light,
        );
        return;
    }

    // 2. Carpets: 1/16 thick 3D cuboid with 1-pixel cropped side edges.
    if short.ends_with("_carpet") {
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 0.0, 0.0],
            [1.0, 1.0 / 16.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        return;
    }

    // 3. Multi-face surface attachments: Vine, Glow Lichen, Sculk Vein, Resin Clump (`0.8/16` inward offset).
    if matches!(short, "vine" | "glow_lichen" | "sculk_vein" | "resin_clump") {
        let faces: [(&str, u8); 6] = [
            ("north", 0),
            ("south", 1),
            ("west", 2),
            ("east", 3),
            ("up", 4),
            ("down", 5),
        ];
        let mut emitted = false;
        for (key, face_id) in faces {
            if props.state_prop(key) == Some("true") {
                emit_attached_surface_quad(
                    verts,
                    indices,
                    x,
                    y,
                    z,
                    props,
                    face_id,
                    true,
                    sky_light,
                    block_light,
                );
                emitted = true;
            }
        }
        if !emitted {
            // Fallback if no directional bit is set in minimal test states
            let default_face = if short == "vine" { 0 } else { 5 };
            emit_attached_surface_quad(
                verts,
                indices,
                x,
                y,
                z,
                props,
                default_face,
                true,
                sky_light,
                block_light,
            );
        }
        return;
    }

    // W08: Rails (`rail`, `powered_rail`, `detector_rail`, `activator_rail`):
    // All 10 shapes (straight, 4 corners, 4 ascending 45° slopes rising to y=17/16) + `powered=true` highlight.
    if short.ends_with("rail") {
        let shape = props.state_prop("shape").unwrap_or("north_south");
        let powered = props.state_prop("powered") == Some("true");
        let is_corner = matches!(
            shape,
            "south_east" | "south_west" | "north_west" | "north_east"
        );
        let (tex_id, direct) = if short == "rail" && is_corner {
            props.tile_for_face(0)
        } else {
            props.tile_for_face(2)
        };
        let q = build_rail_quad(shape);
        let extra: u8 = if powered { 0x08 } else { 0 };
        let eff_blk = if powered {
            block_light.max(7)
        } else {
            block_light
        };

        // Top face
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
                BlockTint::None,
                sky_light,
                eff_blk,
                DEFAULT_VERTEX_BIOME_RGB,
                extra,
            )
            .with_props_flags(props);
            if powered {
                v.word2 |= 1 << 27;
            }
            verts.push(v);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

        // Underside face for clean visibility on 45° ascending slopes
        let back_base = verts.len() as u32;
        let back_n = [-q.normal[0], -q.normal[1], -q.normal[2]];
        for i in [0usize, 3, 2, 1] {
            let mut v = PackedVertex::from_model_vertex(
                [
                    x as f32 + q.corners[i][0],
                    y as f32 + q.corners[i][1],
                    z as f32 + q.corners[i][2],
                ],
                back_n,
                q.uvs[i],
                3,
                tex_id,
                direct,
                BlockTint::None,
                sky_light,
                eff_blk,
                DEFAULT_VERTEX_BIOME_RGB,
                extra,
            )
            .with_props_flags(props);
            if powered {
                v.word2 |= 1 << 27;
            }
            verts.push(v);
        }
        indices.extend_from_slice(&[
            back_base,
            back_base + 1,
            back_base + 2,
            back_base,
            back_base + 2,
            back_base + 3,
        ]);
        return;
    }

    // 4. Flat 1/16 layer (redstone wire, rail, pressure plate, lily pad, etc.)
    let (tex_id, direct) = props.tile_for_face(2);
    let base = verts.len() as u32;
    for (c_idx, corner) in FACES[2].corners.iter().enumerate() {
        verts.push(
            PackedVertex::pack_sub(
                x + corner[0],
                y,
                z + corner[2],
                2,
                3,
                c_idx as u32,
                tex_id,
                direct,
                props.tint,
                false,
                false,
                false,
                1, // +0.0625 Y
                sky_light,
                block_light,
            )
            .with_props_flags(props),
        );
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}
