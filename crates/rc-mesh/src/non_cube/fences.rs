//! Connected Fence, Wall, and Fence Gate emitters.

use crate::model_emitter::{emit_uv_cropped_box, mojang_plant_xz_offset};
use crate::vertex::{DEFAULT_VERTEX_BIOME_RGB, PackedVertex};
use rc_world::{BlockRegistry, BlockShape, BlockTint, World};


/// Emit a centered 4/16 Vanilla Fence post (`0.375..0.625`) with exact UV cropping.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_fence(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    emit_uv_cropped_box(
        verts,
        indices,
        x,
        y,
        z,
        props,
        [0.375, 0.0, 0.375],
        [0.625, 1.0, 0.625],
        0,
        sky_light,
        block_light,
    );
}

#[inline]
fn connects_to_fence(world: &World, registry: &BlockRegistry, wx: i32, wy: i32, wz: i32) -> bool {
    let p = registry.get(world.get_block(wx, wy, wz));
    p.opaque || p.shape == BlockShape::Fence
}

/// W04: Emit UV-cropped Vanilla Fence, Wall (`up`, `north/south/east/west={none,low,tall}`),
/// or Fence Gate (`facing`, `open=true/false`, `in_wall=true` -3/16 drop).
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_fence_connected(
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

    // W09-A: Bamboo (`age=0..1` stalk width + Mojang XZ jitter + `leaves={none,small,large}`)
    if short == "bamboo" {
        let (ox, oz) = mojang_plant_xz_offset(wx, wz);
        let half_w = if props.state_prop("age") == Some("1") {
            1.5 / 16.0
        } else {
            1.0 / 16.0
        };
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [0.5 - half_w + ox, 0.0, 0.5 - half_w + oz],
            [0.5 + half_w + ox, 1.0, 0.5 + half_w + oz],
            0,
            sky_light,
            block_light,
        );
        let leaves = props.state_prop("leaves").unwrap_or("none");
        if leaves == "small" || leaves == "large" {
            let (leaf_tile, leaf_dir) = props.tile_for_face(2);
            let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
            let p1 = [
                [ox, 0.0, oz],
                [1.0 + ox, 0.0, 1.0 + oz],
                [1.0 + ox, 1.0, 1.0 + oz],
                [ox, 1.0, oz],
            ];
            let p2 = [
                [1.0 + ox, 0.0, oz],
                [ox, 0.0, 1.0 + oz],
                [ox, 1.0, 1.0 + oz],
                [1.0 + ox, 1.0, oz],
            ];
            for pts in [p1, p2] {
                for rev in [false, true] {
                    let b = verts.len() as u32;
                    let ord = if rev { [1usize, 0, 3, 2] } else { [0, 1, 2, 3] };
                    for i in ord {
                        verts.push(
                            PackedVertex::from_model_vertex(
                                [
                                    x as f32 + pts[i][0],
                                    y as f32 + pts[i][1],
                                    z as f32 + pts[i][2],
                                ],
                                [0.0, 1.0, 0.0],
                                uvs[i],
                                3,
                                leaf_tile,
                                leaf_dir,
                                BlockTint::None,
                                sky_light,
                                block_light,
                                DEFAULT_VERTEX_BIOME_RGB,
                                0,
                            )
                            .with_raw_mat_flags(false, true, false, true),
                        );
                    }
                    indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
                }
            }
        }
        return;
    }

    // W09-B: Chorus Plant (6-way branch connectivity: center 8/16 core + up to 6 branch stubs)
    if short == "chorus_plant" {
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [4.0 / 16.0, 4.0 / 16.0, 4.0 / 16.0],
            [12.0 / 16.0, 12.0 / 16.0, 12.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        let chorus_dirs: [(&str, i32, i32, i32, [f32; 3], [f32; 3]); 6] = [
            (
                "east",
                1,
                0,
                0,
                [12.0 / 16.0, 4.0 / 16.0, 4.0 / 16.0],
                [1.0, 12.0 / 16.0, 12.0 / 16.0],
            ),
            (
                "west",
                -1,
                0,
                0,
                [0.0, 4.0 / 16.0, 4.0 / 16.0],
                [4.0 / 16.0, 12.0 / 16.0, 12.0 / 16.0],
            ),
            (
                "up",
                0,
                1,
                0,
                [4.0 / 16.0, 12.0 / 16.0, 4.0 / 16.0],
                [12.0 / 16.0, 1.0, 12.0 / 16.0],
            ),
            (
                "down",
                0,
                -1,
                0,
                [4.0 / 16.0, 0.0, 4.0 / 16.0],
                [12.0 / 16.0, 4.0 / 16.0, 12.0 / 16.0],
            ),
            (
                "south",
                0,
                0,
                1,
                [4.0 / 16.0, 4.0 / 16.0, 12.0 / 16.0],
                [12.0 / 16.0, 12.0 / 16.0, 1.0],
            ),
            (
                "north",
                0,
                0,
                -1,
                [4.0 / 16.0, 4.0 / 16.0, 0.0],
                [12.0 / 16.0, 12.0 / 16.0, 4.0 / 16.0],
            ),
        ];
        for (key, dx, dy, dz, bmin, bmax) in chorus_dirs {
            let conn = match props.state_prop(key) {
                Some("true") => true,
                Some("false") => false,
                _ => {
                    let np = registry.get(world.get_block(wx + dx, wy + dy, wz + dz));
                    let ns = np.name.strip_prefix("minecraft:").unwrap_or(&np.name);
                    matches!(ns, "chorus_plant" | "chorus_flower" | "end_stone")
                }
            };
            if conn {
                emit_uv_cropped_box(
                    verts,
                    indices,
                    x,
                    y,
                    z,
                    props,
                    bmin,
                    bmax,
                    0,
                    sky_light,
                    block_light,
                );
            }
        }
        return;
    }

    // 1. Fence Gates: two 2/16 posts + closed bars or swung-open leaves; `in_wall=true` drops by 3/16.
    if short.ends_with("_fence_gate") {
        let dir: u8 = match props.state_prop("facing") {
            Some("north") => 0,
            Some("south") => 1,
            Some("east") => 2,
            Some("west") => 3,
            _ => props.facing & 0x03,
        };
        let open = props.state_prop("open") == Some("true");
        let in_wall = props.state_prop("in_wall") == Some("true");
        let dy: f32 = if in_wall { -3.0 / 16.0 } else { 0.0 };
        let post_y0 = (5.0 / 16.0 + dy).max(0.0);
        let post_y1 = 1.0 + dy;
        let low_y0 = (6.0 / 16.0 + dy).max(0.0);
        let low_y1 = 9.0 / 16.0 + dy;
        let high_y0 = 12.0 / 16.0 + dy;
        let high_y1 = 15.0 / 16.0 + dy;

        let span_x = dir == 0 || dir == 1; // north/south facing spans X
        if span_x {
            // Left & right side posts at X=[0..2/16] and [14/16..16/16], Z=[7/16..9/16]
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [0.0, post_y0, 7.0 / 16.0],
                [2.0 / 16.0, post_y1, 9.0 / 16.0],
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
                [14.0 / 16.0, post_y0, 7.0 / 16.0],
                [1.0, post_y1, 9.0 / 16.0],
                0,
                sky_light,
                block_light,
            );
            if open {
                // Leaves swing open along facing direction (-Z for north, +Z for south)
                let (lz0, lz1) = if dir == 0 {
                    (1.0 / 16.0, 7.0 / 16.0)
                } else {
                    (9.0 / 16.0, 15.0 / 16.0)
                };
                emit_uv_cropped_box(
                    verts,
                    indices,
                    x,
                    y,
                    z,
                    props,
                    [0.0, low_y0, lz0],
                    [2.0 / 16.0, high_y1, lz1],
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
                    [14.0 / 16.0, low_y0, lz0],
                    [1.0, high_y1, lz1],
                    0,
                    sky_light,
                    block_light,
                );
            } else {
                // Closed horizontal bars + center stile
                emit_uv_cropped_box(
                    verts,
                    indices,
                    x,
                    y,
                    z,
                    props,
                    [2.0 / 16.0, low_y0, 7.0 / 16.0],
                    [14.0 / 16.0, low_y1, 9.0 / 16.0],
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
                    [2.0 / 16.0, high_y0, 7.0 / 16.0],
                    [14.0 / 16.0, high_y1, 9.0 / 16.0],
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
                    [6.0 / 16.0, low_y1, 7.0 / 16.0],
                    [10.0 / 16.0, high_y0, 9.0 / 16.0],
                    0,
                    sky_light,
                    block_light,
                );
            }
        } else {
            // East/west facing spans Z
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [7.0 / 16.0, post_y0, 0.0],
                [9.0 / 16.0, post_y1, 2.0 / 16.0],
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
                [7.0 / 16.0, post_y0, 14.0 / 16.0],
                [9.0 / 16.0, post_y1, 1.0],
                0,
                sky_light,
                block_light,
            );
            if open {
                // Leaves swing open along facing direction (+X for east, -X for west)
                let (lx0, lx1) = if dir == 2 {
                    (9.0 / 16.0, 15.0 / 16.0)
                } else {
                    (1.0 / 16.0, 7.0 / 16.0)
                };
                emit_uv_cropped_box(
                    verts,
                    indices,
                    x,
                    y,
                    z,
                    props,
                    [lx0, low_y0, 0.0],
                    [lx1, high_y1, 2.0 / 16.0],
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
                    [lx0, low_y0, 14.0 / 16.0],
                    [lx1, high_y1, 1.0],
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
                    [7.0 / 16.0, low_y0, 2.0 / 16.0],
                    [9.0 / 16.0, low_y1, 14.0 / 16.0],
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
                    [7.0 / 16.0, high_y0, 2.0 / 16.0],
                    [9.0 / 16.0, high_y1, 14.0 / 16.0],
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
                    [7.0 / 16.0, low_y1, 6.0 / 16.0],
                    [9.0 / 16.0, high_y0, 10.0 / 16.0],
                    0,
                    sky_light,
                    block_light,
                );
            }
        }
        return;
    }

    // 2. Walls: 8/16 center post (`up=true`) + 6/16 arms (`low`=14/16, `tall`=16/16).
    if short.ends_with("_wall") {
        let has_up = props.state_prop("up").map(|v| v == "true").unwrap_or(true);
        if has_up {
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [4.0 / 16.0, 0.0, 4.0 / 16.0],
                [12.0 / 16.0, 1.0, 12.0 / 16.0],
                0,
                sky_light,
                block_light,
            );
        }
        let wall_dirs: [(&str, i32, i32, [f32; 2], [f32; 2]); 4] = [
            ("east", 1, 0, [0.5, 1.0], [5.0 / 16.0, 11.0 / 16.0]),
            ("west", -1, 0, [0.0, 0.5], [5.0 / 16.0, 11.0 / 16.0]),
            ("south", 0, 1, [5.0 / 16.0, 11.0 / 16.0], [0.5, 1.0]),
            ("north", 0, -1, [5.0 / 16.0, 11.0 / 16.0], [0.0, 0.5]),
        ];
        for (dir_key, dx, dz, xb, zb) in wall_dirs {
            let arm_height = match props.state_prop(dir_key) {
                Some("tall") => Some(1.0f32),
                Some("low") => Some(14.0 / 16.0),
                Some("none") => None,
                _ => {
                    if connects_to_fence(world, registry, wx + dx, wy, wz + dz) {
                        Some(14.0 / 16.0)
                    } else {
                        None
                    }
                }
            };
            if let Some(h) = arm_height {
                emit_uv_cropped_box(
                    verts,
                    indices,
                    x,
                    y,
                    z,
                    props,
                    [xb[0], 0.0, zb[0]],
                    [xb[1], h, zb[1]],
                    0,
                    sky_light,
                    block_light,
                );
            }
        }
        return;
    }

    // 3. Fences: 4/16 center post + lower (0.25..0.4375) and upper (0.75..0.9375) 2/16 rails.
    emit_fence(verts, indices, x, y, z, props, sky_light, block_light);

    let fence_dirs: [(&str, i32, i32, [f32; 2], [f32; 2]); 4] = [
        ("east", 1, 0, [0.5, 1.0], [7.0 / 16.0, 9.0 / 16.0]),
        ("west", -1, 0, [0.0, 0.5], [7.0 / 16.0, 9.0 / 16.0]),
        ("south", 0, 1, [7.0 / 16.0, 9.0 / 16.0], [0.5, 1.0]),
        ("north", 0, -1, [7.0 / 16.0, 9.0 / 16.0], [0.0, 0.5]),
    ];

    for (dir_key, dx, dz, xb, zb) in fence_dirs {
        let connected = match props.state_prop(dir_key) {
            Some("true") => true,
            Some("false") => false,
            _ => connects_to_fence(world, registry, wx + dx, wy, wz + dz),
        };
        if !connected {
            continue;
        }
        for (ry0, ry1) in [(0.25f32, 0.4375f32), (0.75f32, 0.9375f32)] {
            emit_uv_cropped_box(
                verts,
                indices,
                x,
                y,
                z,
                props,
                [xb[0], ry0, zb[0]],
                [xb[1], ry1, zb[1]],
                0,
                sky_light,
                block_light,
            );
        }
    }
}
