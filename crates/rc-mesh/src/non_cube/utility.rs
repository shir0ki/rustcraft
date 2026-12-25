//! Multi-box utility block emitters (farmland, enchanting table, anvil, cauldron, campfire, trapdoor, etc.).

use super::{
    build_chain_cross_quads, build_lectern_desk_quads, build_transformed_box_quads,
};
use crate::model_emitter::{
    emit_transformed_quads, emit_uv_cropped_box, rod_box_for_facing,
};
use crate::section_builder::FACES;
use crate::vertex::{DEFAULT_VERTEX_BIOME_RGB, PackedVertex};
use rc_world::{BlockShape, BlockTint};

/// Emit distinct multi-box shapes for utility blocks (`enchanting_table`, `anvil`,
/// `cauldron`, `campfire`/`soul_campfire`, and `*_trapdoor`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_utility_block(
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
    if short == "farmland" || short == "dirt_path" {
        // W09: Farmland & Dirt Path: exact 15/16 (0.9375) recessed top surface
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 0.0, 0.0],
            [1.0, 15.0 / 16.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        return;
    }
    if short == "cocoa" {
        // W09: 3-stage hanging Cocoa pod (`age=0..2`) attached 1/16 inward from jungle log face
        let age: u8 = props
            .state_prop("age")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
            .min(2);
        let facing = props.state_prop("facing").unwrap_or("north");
        let (w, h): (f32, f32) = match age {
            0 => (4.0 / 16.0, 5.0 / 16.0),
            1 => (6.0 / 16.0, 7.0 / 16.0),
            _ => (8.0 / 16.0, 9.0 / 16.0),
        };
        let y1 = 12.0 / 16.0;
        let y0 = y1 - h;
        let gap = 1.0 / 16.0;
        let (min, max) = match facing {
            "south" => (
                [0.5 - w * 0.5, y0, 1.0 - gap - w],
                [0.5 + w * 0.5, y1, 1.0 - gap],
            ),
            "east" => (
                [1.0 - gap - w, y0, 0.5 - w * 0.5],
                [1.0 - gap, y1, 0.5 + w * 0.5],
            ),
            "west" => ([gap, y0, 0.5 - w * 0.5], [gap + w, y1, 0.5 + w * 0.5]),
            _ => ([0.5 - w * 0.5, y0, gap], [0.5 + w * 0.5, y1, gap + w]),
        };
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            min,
            max,
            0,
            sky_light,
            block_light,
        );
        return;
    }
    if short == "scaffolding" {
        // W09: Scaffolding: 2/16 open-mesh cutout top deck + 4 corner 2/16 bamboo legs (+ bottom deck when bottom=true)
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 14.0 / 16.0, 0.0],
            [1.0, 1.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        for (lx0, lx1) in [(0.0, 2.0 / 16.0), (14.0 / 16.0, 1.0)] {
            for (lz0, lz1) in [(0.0, 2.0 / 16.0), (14.0 / 16.0, 1.0)] {
                emit_uv_cropped_box(
                    verts,
                    indices,
                    x,
                    y,
                    z,
                    props,
                    [lx0, 0.0, lz0],
                    [lx1, 14.0 / 16.0, lz1],
                    0,
                    sky_light,
                    block_light,
                );
            }
        }
        if props.state_prop("bottom") == Some("true") {
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [0.0, 0.0, 0.0],
                [1.0, 2.0 / 16.0, 1.0],
                0,
                sky_light,
                block_light,
            );
        }
        return;
    }
    if short == "piston" || short == "sticky_piston" {
        // W07-4a: Extended piston recessed 12/16 body along 6-way `facing` (leaves 4/16 front slot)
        let facing = props.state_prop("facing").unwrap_or("up");
        let (min, max) = rod_box_for_facing([0.0, 0.0, 0.0], [1.0, 12.0 / 16.0, 1.0], facing);
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            min,
            max,
            0,
            sky_light,
            block_light,
        );
        return;
    }
    if short == "hopper" {
        // W07-4b: 3-stage Hopper funnel: top basin (10..16/16), mid cone (4..10/16), directional spout
        let facing = props.state_prop("facing").unwrap_or("down");
        // Top rim: floor at 10..11/16 + 4 outer walls (2/16 thick)
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 10.0 / 16.0, 0.0],
            [1.0, 11.0 / 16.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 11.0 / 16.0, 0.0],
            [1.0, 1.0, 2.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 11.0 / 16.0, 14.0 / 16.0],
            [1.0, 1.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 11.0 / 16.0, 2.0 / 16.0],
            [2.0 / 16.0, 1.0, 14.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [14.0 / 16.0, 11.0 / 16.0, 2.0 / 16.0],
            [1.0, 1.0, 14.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        // Middle tapered cone: 8/16 x 6/16 x 8/16
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [4.0 / 16.0, 4.0 / 16.0, 4.0 / 16.0],
            [12.0 / 16.0, 10.0 / 16.0, 12.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        // Output spout: straight down or bent laterally toward north/south/east/west
        let (smin, smax) = match facing {
            "north" => (
                [6.0 / 16.0, 4.0 / 16.0, 0.0],
                [10.0 / 16.0, 8.0 / 16.0, 4.0 / 16.0],
            ),
            "south" => (
                [6.0 / 16.0, 4.0 / 16.0, 12.0 / 16.0],
                [10.0 / 16.0, 8.0 / 16.0, 1.0],
            ),
            "west" => (
                [0.0, 4.0 / 16.0, 6.0 / 16.0],
                [4.0 / 16.0, 8.0 / 16.0, 10.0 / 16.0],
            ),
            "east" => (
                [12.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0],
                [1.0, 8.0 / 16.0, 10.0 / 16.0],
            ),
            _ => (
                [6.0 / 16.0, 0.0, 6.0 / 16.0],
                [10.0 / 16.0, 4.0 / 16.0, 10.0 / 16.0],
            ),
        };
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            smin,
            smax,
            0,
            sky_light,
            block_light,
        );
        return;
    }
    if short == "enchanting_table" {
        // Exact 3/4-height table: y in [0.0, 0.75] (bottom sub=0, top half_y=true + sub=11)
        for (face_idx, face) in FACES.iter().enumerate() {
            let (tex_id, direct) = props.tile_for_face(face_idx);
            let base = verts.len() as u32;
            for (c_idx, corner) in face.corners.iter().enumerate() {
                let (hy, sub) = if corner[1] == 0 {
                    (false, 0u32)
                } else {
                    (true, 11u32)
                };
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
        // W08: 3-tier I-beam Anvil (base + narrow waist + wide top head) rotated 90° by `facing` (72 verts).
        let facing = props.state_prop("facing").unwrap_or("north");
        let along_z = matches!(facing, "east" | "west");
        let (base_min, base_max) = (
            [2.0 / 16.0, 0.0, 2.0 / 16.0],
            [14.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0],
        );
        let (neck_min, neck_max) = if along_z {
            (
                [6.0 / 16.0, 4.0 / 16.0, 4.0 / 16.0],
                [10.0 / 16.0, 10.0 / 16.0, 12.0 / 16.0],
            )
        } else {
            (
                [4.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0],
                [12.0 / 16.0, 10.0 / 16.0, 10.0 / 16.0],
            )
        };
        let (head_min, head_max) = if along_z {
            ([3.0 / 16.0, 10.0 / 16.0, 0.0], [13.0 / 16.0, 1.0, 1.0])
        } else {
            ([0.0, 10.0 / 16.0, 3.0 / 16.0], [1.0, 1.0, 13.0 / 16.0])
        };
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            base_min,
            base_max,
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            neck_min,
            neck_max,
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            head_min,
            head_max,
            0,
            sky_light,
            block_light,
        );
    } else if matches!(
        short,
        "cauldron" | "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron"
    ) {
        // W08: Hollow Cauldron basin (floor + 4 walls = 120 verts) + 4 corner feet & variable liquid level when filled/stated.
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [2.0 / 16.0, 3.0 / 16.0, 2.0 / 16.0],
            [14.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 3.0 / 16.0, 0.0],
            [1.0, 1.0, 2.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 3.0 / 16.0, 14.0 / 16.0],
            [1.0, 1.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 3.0 / 16.0, 2.0 / 16.0],
            [2.0 / 16.0, 1.0, 14.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [14.0 / 16.0, 3.0 / 16.0, 2.0 / 16.0],
            [1.0, 1.0, 14.0 / 16.0],
            0,
            sky_light,
            block_light,
        );

        let is_filled = short != "cauldron";
        if is_filled || props.state_properties.is_some() {
            // 4 corner legs (`y: 0..3/16`)
            for (fx0, fx1) in [(0.0, 4.0 / 16.0), (12.0 / 16.0, 1.0)] {
                for (fz0, fz1) in [(0.0, 4.0 / 16.0), (12.0 / 16.0, 1.0)] {
                    emit_uv_cropped_box(
                        verts,
                        indices,
                        x,
                        y,
                        z,
                        props,
                        [fx0, 0.0, fz0],
                        [fx1, 3.0 / 16.0, fz1],
                        0,
                        sky_light,
                        block_light,
                    );
                }
            }
        }

        if is_filled {
            let level: u32 = props
                .state_prop("level")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(3)
                .clamp(1, 3);
            let fill_y = if short == "lava_cauldron" {
                15.0 / 16.0
            } else {
                (6.0 + (level as f32) * 3.0) / 16.0 // level 1->9/16, 2->12/16, 3->15/16
            };
            let (tint, rgb, emissive, extra, blk_l) = match short {
                "water_cauldron" => (
                    BlockTint::Water,
                    DEFAULT_VERTEX_BIOME_RGB,
                    false,
                    0u8,
                    block_light,
                ),
                "lava_cauldron" => (BlockTint::None, 0x0024_68FF, true, 0x01u8, 15u8),
                _ => (BlockTint::None, 0x00FF_FFFF, false, 0u8, block_light),
            };
            let (tex_id, direct) = props.tile_for_face(2);
            let base = verts.len() as u32;
            let corners = [
                [2.0 / 16.0, fill_y, 2.0 / 16.0],
                [2.0 / 16.0, fill_y, 14.0 / 16.0],
                [14.0 / 16.0, fill_y, 14.0 / 16.0],
                [14.0 / 16.0, fill_y, 2.0 / 16.0],
            ];
            let uvs = [
                [2.0 / 16.0, 2.0 / 16.0],
                [2.0 / 16.0, 14.0 / 16.0],
                [14.0 / 16.0, 14.0 / 16.0],
                [14.0 / 16.0, 2.0 / 16.0],
            ];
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
                    tint,
                    sky_light,
                    blk_l,
                    rgb,
                    extra,
                )
                .with_props_flags(props);
                if emissive {
                    v.word2 |= 1 << 27;
                }
                verts.push(v);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    } else if short == "brewing_stand" {
        // W08: Brewing Stand: 3 cobblestone base pads + central blaze rod + `has_bottle_0..2` cutout plates.
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [1.0 / 16.0, 0.0, 5.0 / 16.0],
            [7.0 / 16.0, 2.0 / 16.0, 11.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [9.0 / 16.0, 0.0, 1.0 / 16.0],
            [15.0 / 16.0, 2.0 / 16.0, 7.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [9.0 / 16.0, 0.0, 9.0 / 16.0],
            [15.0 / 16.0, 2.0 / 16.0, 15.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        // Central blaze rod
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [7.0 / 16.0, 0.0, 7.0 / 16.0],
            [9.0 / 16.0, 14.0 / 16.0, 9.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        // 3 bottle holder arms (`has_bottle_0..2`)
        let bottle_angles: [(&str, f32); 3] = [
            ("has_bottle_0", 0.0),
            ("has_bottle_1", 120.0),
            ("has_bottle_2", 240.0),
        ];
        for (key, ang) in bottle_angles {
            if props.state_prop(key) == Some("true") {
                let arm = build_transformed_box_quads(
                    [9.0 / 16.0, 2.0 / 16.0, 7.5 / 16.0],
                    [15.0 / 16.0, 12.0 / 16.0, 8.5 / 16.0],
                    [0.5, 0.5, 0.5],
                    'y',
                    ang,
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
                    &arm,
                    false,
                    0,
                    sky_light,
                    block_light,
                );
            }
        }
    } else if short == "stonecutter" {
        // W08: Stonecutter: 9/16 stone base + vertical circular sawblade cutout oriented by `facing`.
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 0.0, 0.0],
            [1.0, 9.0 / 16.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        let facing = props.state_prop("facing").unwrap_or("north");
        let saw_along_z = matches!(facing, "east" | "west");
        let (tex_id, direct) = props.tile_for_face(0);
        let (corners, normal) = if saw_along_z {
            (
                [
                    [0.5, 9.0 / 16.0, 1.0 / 16.0],
                    [0.5, 9.0 / 16.0, 15.0 / 16.0],
                    [0.5, 1.0, 15.0 / 16.0],
                    [0.5, 1.0, 1.0 / 16.0],
                ],
                [1.0, 0.0, 0.0],
            )
        } else {
            (
                [
                    [1.0 / 16.0, 9.0 / 16.0, 0.5],
                    [15.0 / 16.0, 9.0 / 16.0, 0.5],
                    [15.0 / 16.0, 1.0, 0.5],
                    [1.0 / 16.0, 1.0, 0.5],
                ],
                [0.0, 0.0, 1.0],
            )
        };
        let uvs = [[0.0, 0.5], [1.0, 0.5], [1.0, 0.0], [0.0, 0.0]];
        for rev in [false, true] {
            let base = verts.len() as u32;
            let n = if rev {
                [-normal[0], -normal[1], -normal[2]]
            } else {
                normal
            };
            let order = if rev { [0usize, 3, 2, 1] } else { [0, 1, 2, 3] };
            for i in order {
                let mut v = PackedVertex::from_model_vertex(
                    [
                        x as f32 + corners[i][0],
                        y as f32 + corners[i][1],
                        z as f32 + corners[i][2],
                    ],
                    n,
                    uvs[i],
                    3,
                    tex_id,
                    direct,
                    BlockTint::None,
                    sky_light,
                    block_light,
                    DEFAULT_VERTEX_BIOME_RGB,
                    0,
                )
                .with_props_flags(props);
                v.word2 |= 1 << 30; // cutout sawblade
                verts.push(v);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    } else if short == "grindstone" {
        // W08: Grindstone: twin support legs + central stone grinding wheel.
        let facing = props.state_prop("facing").unwrap_or("north");
        let along_x = matches!(facing, "east" | "west");
        if along_x {
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [6.0 / 16.0, 0.0, 2.0 / 16.0],
                [10.0 / 16.0, 7.0 / 16.0, 4.0 / 16.0],
                0,
                sky_light,
                block_light,
            );
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [6.0 / 16.0, 0.0, 12.0 / 16.0],
                [10.0 / 16.0, 7.0 / 16.0, 14.0 / 16.0],
                0,
                sky_light,
                block_light,
            );
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [2.0 / 16.0, 4.0 / 16.0, 4.0 / 16.0],
                [14.0 / 16.0, 1.0, 12.0 / 16.0],
                0,
                sky_light,
                block_light,
            );
        } else {
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [2.0 / 16.0, 0.0, 6.0 / 16.0],
                [4.0 / 16.0, 7.0 / 16.0, 10.0 / 16.0],
                0,
                sky_light,
                block_light,
            );
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [12.0 / 16.0, 0.0, 6.0 / 16.0],
                [14.0 / 16.0, 7.0 / 16.0, 10.0 / 16.0],
                0,
                sky_light,
                block_light,
            );
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [4.0 / 16.0, 4.0 / 16.0, 2.0 / 16.0],
                [12.0 / 16.0, 1.0, 14.0 / 16.0],
                0,
                sky_light,
                block_light,
            );
        }
    } else if short == "lectern" {
        // W08: Lectern: base plinth + central pedestal + 22.5° slanted reading desk.
        let facing = props.state_prop("facing").unwrap_or("north");
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 0.0, 0.0],
            [1.0, 2.0 / 16.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [4.0 / 16.0, 2.0 / 16.0, 4.0 / 16.0],
            [12.0 / 16.0, 13.0 / 16.0, 12.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        let desk = build_lectern_desk_quads(facing);
        emit_transformed_quads(
            verts,
            indices,
            x,
            y,
            z,
            props,
            &desk,
            false,
            0,
            sky_light,
            block_light,
        );
    } else if matches!(short, "campfire" | "soul_campfire") {
        // W08: Campfire: 4 interlocking crossed logs + `lit=true` center crossed flame cutout with HDR bloom.
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 0.0, 1.0 / 16.0],
            [1.0, 4.0 / 16.0, 5.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.0, 0.0, 11.0 / 16.0],
            [1.0, 4.0 / 16.0, 15.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [1.0 / 16.0, 3.0 / 16.0, 0.0],
            [5.0 / 16.0, 7.0 / 16.0, 1.0],
            0,
            sky_light,
            block_light,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [11.0 / 16.0, 3.0 / 16.0, 0.0],
            [15.0 / 16.0, 7.0 / 16.0, 1.0],
            0,
            sky_light,
            block_light,
        );

        let lit = props.state_prop("lit") != Some("false");
        if lit {
            let bloom_flag: u8 = if short == "soul_campfire" { 0x02 } else { 0x01 };
            let flame = build_chain_cross_quads('y', 1.0 / 16.0, 1.0, 0.0, 1.0);
            emit_transformed_quads(
                verts, indices, x, y, z, props, &flame, true, bloom_flag, sky_light, 15,
            );
        }
    } else {
        // W05: Trapdoor (`facing`, `half={bottom,top}`, `open={false,true}`), exact 3/16 thickness + UV.
        const T: f32 = 3.0 / 16.0;
        let dir: u8 = match props.state_prop("facing") {
            Some("north") => 0,
            Some("south") => 1,
            Some("east") => 2,
            Some("west") => 3,
            _ => props.facing & 0x03,
        };
        let is_top = match props.state_prop("half") {
            Some("top") => true,
            Some("bottom") => false,
            _ => props.shape == BlockShape::SlabTop,
        };
        let open = props.state_prop("open") == Some("true");

        let (min_pos, max_pos) = if open {
            // Open trapdoor stands vertically against the wall behind `facing`
            match dir {
                0 => ([0.0, 0.0, 1.0 - T], [1.0, 1.0, 1.0]), // facing North -> South (+Z) wall
                1 => ([0.0, 0.0, 0.0], [1.0, 1.0, T]),       // facing South -> North (-Z) wall
                2 => ([0.0, 0.0, 0.0], [T, 1.0, 1.0]),       // facing East -> West (-X) wall
                _ => ([1.0 - T, 0.0, 0.0], [1.0, 1.0, 1.0]), // facing West -> East (+X) wall
            }
        } else if is_top {
            ([0.0, 1.0 - T, 0.0], [1.0, 1.0, 1.0])
        } else {
            ([0.0, 0.0, 0.0], [1.0, T, 1.0])
        };

        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            min_pos,
            max_pos,
            0,
            sky_light,
            block_light,
        );
    }
}
