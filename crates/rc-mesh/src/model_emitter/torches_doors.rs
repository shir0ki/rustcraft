//! Torch, rod, candle, door, and wall shelf emitters.

use crate::non_cube;
use crate::section_builder::FACES;
use crate::vertex::{DEFAULT_VERTEX_BIOME_RGB, PackedVertex};
use super::{emit_transformed_quads, emit_uv_cropped_box};

/// Helper: rotate a 6-facing rod box authored for `facing=up` (+Y) onto any of the 6 cardinal directions.
#[inline]
pub(crate) fn rod_box_for_facing(
    min_up: [f32; 3],
    max_up: [f32; 3],
    facing: &str,
) -> ([f32; 3], [f32; 3]) {
    let [x0, y0, z0] = min_up;
    let [x1, y1, z1] = max_up;
    match facing {
        "down" => ([x0, 1.0 - y1, z0], [x1, 1.0 - y0, z1]),
        "north" => ([x0, z0, 1.0 - y1], [x1, z1, 1.0 - y0]),
        "south" => ([x0, z0, y0], [x1, z1, y1]),
        "east" => ([y0, x0, z0], [y1, x1, z1]),
        "west" => ([1.0 - y1, x0, z0], [1.0 - y0, x1, z1]),
        _ => (min_up, max_up), // "up"
    }
}

/// W06: Emit 22.5° tilted Wall Torches (`wall_torch` / `soul_wall_torch` / `redstone_wall_torch`),
/// Standing Torches with warm/soul/redstone emissive HDR bloom, and 6-facing End Rods & Lightning Rods.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_torch_column(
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

    // W07-A: Piston Head (`piston_head`): 6-facing T-shaped pusher (4/16 head plate + 4/16×12/16 shaft).
    if short == "piston_head" {
        let facing = props.state_prop("facing").unwrap_or("up");
        let is_short = props.state_prop("short") == Some("true");
        let (hmin, hmax) = rod_box_for_facing([0.0, 12.0 / 16.0, 0.0], [1.0, 1.0, 1.0], facing);
        let shaft_y0 = if is_short { 0.0 } else { -4.0 / 16.0 };
        let (smin, smax) = rod_box_for_facing(
            [6.0 / 16.0, shaft_y0, 6.0 / 16.0],
            [10.0 / 16.0, 12.0 / 16.0, 10.0 / 16.0],
            facing,
        );
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            hmin,
            hmax,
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
            smin,
            smax,
            0,
            sky_light,
            block_light,
        );
        return;
    }

    // W07-B: Lever (`face={floor,wall,ceiling}`, `facing`, `powered={false,true}` ±45° handle tilt).
    if short == "lever" {
        let face = props.state_prop("face").unwrap_or("wall");
        let facing = props.state_prop("facing").unwrap_or("north");
        let powered = props.state_prop("powered") == Some("true");

        let (bmin, bmax, h_pivot, h_axis, h_angle, h_shift) = match face {
            "floor" => {
                let along_x = matches!(facing, "east" | "west");
                let (min, max) = if along_x {
                    (
                        [4.0 / 16.0, 0.0, 5.0 / 16.0],
                        [12.0 / 16.0, 3.0 / 16.0, 11.0 / 16.0],
                    )
                } else {
                    (
                        [5.0 / 16.0, 0.0, 4.0 / 16.0],
                        [11.0 / 16.0, 3.0 / 16.0, 12.0 / 16.0],
                    )
                };
                let sign = if powered { 1.0 } else { -1.0 };
                let (ax, ang) = match facing {
                    "east" => ('z', -45.0 * sign),
                    "west" => ('z', 45.0 * sign),
                    "south" => ('x', 45.0 * sign),
                    _ => ('x', -45.0 * sign),
                };
                (min, max, [0.5, 2.0 / 16.0, 0.5], ax, ang, [0.0, 0.0, 0.0])
            }
            "ceiling" => {
                let along_x = matches!(facing, "east" | "west");
                let (min, max) = if along_x {
                    (
                        [4.0 / 16.0, 13.0 / 16.0, 5.0 / 16.0],
                        [12.0 / 16.0, 1.0, 11.0 / 16.0],
                    )
                } else {
                    (
                        [5.0 / 16.0, 13.0 / 16.0, 4.0 / 16.0],
                        [11.0 / 16.0, 1.0, 12.0 / 16.0],
                    )
                };
                let sign = if powered { 1.0 } else { -1.0 };
                let (ax, ang) = match facing {
                    "east" => ('z', 45.0 * sign),
                    "west" => ('z', -45.0 * sign),
                    "south" => ('x', -45.0 * sign),
                    _ => ('x', 45.0 * sign),
                };
                (min, max, [0.5, 14.0 / 16.0, 0.5], ax, ang, [0.0, 0.0, 0.0])
            }
            _ => {
                // Wall-mounted lever
                let (min, max, pivot, ax, base_ang, shift) = match facing {
                    "east" => (
                        [0.0, 4.0 / 16.0, 5.0 / 16.0],
                        [3.0 / 16.0, 12.0 / 16.0, 11.0 / 16.0],
                        [2.0 / 16.0, 0.5, 0.5],
                        'z',
                        if powered { -135.0 } else { -45.0 },
                        [-6.0 / 16.0, 6.0 / 16.0, 0.0],
                    ),
                    "west" => (
                        [13.0 / 16.0, 4.0 / 16.0, 5.0 / 16.0],
                        [1.0, 12.0 / 16.0, 11.0 / 16.0],
                        [14.0 / 16.0, 0.5, 0.5],
                        'z',
                        if powered { 135.0 } else { 45.0 },
                        [6.0 / 16.0, 6.0 / 16.0, 0.0],
                    ),
                    "south" => (
                        [5.0 / 16.0, 4.0 / 16.0, 0.0],
                        [11.0 / 16.0, 12.0 / 16.0, 3.0 / 16.0],
                        [0.5, 0.5, 2.0 / 16.0],
                        'x',
                        if powered { 135.0 } else { 45.0 },
                        [0.0, 6.0 / 16.0, -6.0 / 16.0],
                    ),
                    _ => (
                        [5.0 / 16.0, 4.0 / 16.0, 13.0 / 16.0],
                        [11.0 / 16.0, 12.0 / 16.0, 1.0],
                        [0.5, 0.5, 14.0 / 16.0],
                        'x',
                        if powered { -135.0 } else { -45.0 },
                        [0.0, 6.0 / 16.0, 6.0 / 16.0],
                    ),
                };
                (min, max, pivot, ax, base_ang, shift)
            }
        };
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

        let (hmin, hmax) = if face == "ceiling" {
            (
                [7.0 / 16.0, 4.0 / 16.0, 7.0 / 16.0],
                [9.0 / 16.0, 14.0 / 16.0, 9.0 / 16.0],
            )
        } else {
            (
                [7.0 / 16.0, 2.0 / 16.0, 7.0 / 16.0],
                [9.0 / 16.0, 12.0 / 16.0, 9.0 / 16.0],
            )
        };
        let handle_quads = non_cube::build_transformed_box_quads(
            hmin,
            hmax,
            if face == "wall" {
                [0.5, 2.0 / 16.0, 0.5]
            } else {
                h_pivot
            },
            h_axis,
            h_angle,
            h_shift,
            None,
        );
        emit_transformed_quads(
            verts,
            indices,
            x,
            y,
            z,
            props,
            &handle_quads,
            false,
            0,
            sky_light,
            block_light,
        );
        return;
    }

    // W07-C: Buttons (`*_button`): `face={floor,wall,ceiling}`, `powered=true` pressed to 1/16 height (else 2/16).
    if short.ends_with("_button") {
        let face = props.state_prop("face").unwrap_or("wall");
        let facing = props.state_prop("facing").unwrap_or("north");
        let powered = props.state_prop("powered") == Some("true");
        let depth = if powered { 1.0 / 16.0 } else { 2.0 / 16.0 };
        let (min, max) = match face {
            "floor" => {
                if matches!(facing, "east" | "west") {
                    (
                        [6.0 / 16.0, 0.0, 5.0 / 16.0],
                        [10.0 / 16.0, depth, 11.0 / 16.0],
                    )
                } else {
                    (
                        [5.0 / 16.0, 0.0, 6.0 / 16.0],
                        [11.0 / 16.0, depth, 10.0 / 16.0],
                    )
                }
            }
            "ceiling" => {
                if matches!(facing, "east" | "west") {
                    (
                        [6.0 / 16.0, 1.0 - depth, 5.0 / 16.0],
                        [10.0 / 16.0, 1.0, 11.0 / 16.0],
                    )
                } else {
                    (
                        [5.0 / 16.0, 1.0 - depth, 6.0 / 16.0],
                        [11.0 / 16.0, 1.0, 10.0 / 16.0],
                    )
                }
            }
            _ => match facing {
                "east" => (
                    [0.0, 6.0 / 16.0, 5.0 / 16.0],
                    [depth, 10.0 / 16.0, 11.0 / 16.0],
                ),
                "west" => (
                    [1.0 - depth, 6.0 / 16.0, 5.0 / 16.0],
                    [1.0, 10.0 / 16.0, 11.0 / 16.0],
                ),
                "south" => (
                    [5.0 / 16.0, 6.0 / 16.0, 0.0],
                    [11.0 / 16.0, 10.0 / 16.0, depth],
                ),
                _ => (
                    [5.0 / 16.0, 6.0 / 16.0, 1.0 - depth],
                    [11.0 / 16.0, 10.0 / 16.0, 1.0],
                ),
            },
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

    // 1. End Rod (`end_rod[facing=up/down/north/south/east/west]`): 4/16 base + 2/16×15/16 glowing rod.
    if short == "end_rod" {
        let facing = props.state_prop("facing").unwrap_or("up");
        let (bmin, bmax) = rod_box_for_facing(
            [6.0 / 16.0, 0.0, 6.0 / 16.0],
            [10.0 / 16.0, 1.0 / 16.0, 10.0 / 16.0],
            facing,
        );
        let (rmin, rmax) = rod_box_for_facing(
            [7.0 / 16.0, 1.0 / 16.0, 7.0 / 16.0],
            [9.0 / 16.0, 1.0, 9.0 / 16.0],
            facing,
        );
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
        let rquads =
            non_cube::build_transformed_box_quads(rmin, rmax, [0.5; 3], 'y', 0.0, [0.0; 3], None);
        emit_transformed_quads(
            verts,
            indices,
            x,
            y,
            z,
            props,
            &rquads,
            true,
            0x04,
            sky_light,
            block_light.max(14),
        );
        return;
    }

    // 2. Lightning Rod (`lightning_rod[facing=up/down/north/south/east/west]`): 2/16×12/16 shaft + 4/16×4/16 copper head.
    if short == "lightning_rod" {
        let facing = props.state_prop("facing").unwrap_or("up");
        let (smin, smax) = rod_box_for_facing(
            [7.0 / 16.0, 0.0, 7.0 / 16.0],
            [9.0 / 16.0, 12.0 / 16.0, 9.0 / 16.0],
            facing,
        );
        let (hmin, hmax) = rod_box_for_facing(
            [6.0 / 16.0, 12.0 / 16.0, 6.0 / 16.0],
            [10.0 / 16.0, 1.0, 10.0 / 16.0],
            facing,
        );
        let powered = props.state_prop("powered") == Some("true");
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
        let hquads =
            non_cube::build_transformed_box_quads(hmin, hmax, [0.5; 3], 'y', 0.0, [0.0; 3], None);
        emit_transformed_quads(
            verts,
            indices,
            x,
            y,
            z,
            props,
            &hquads,
            powered,
            if powered { 0x04 } else { 0 },
            sky_light,
            block_light,
        );
        return;
    }

    // 3. Wall Torches (`wall_torch`, `soul_wall_torch`, `redstone_wall_torch`): 22.5° wall tilt + emissive flame bloom.
    let is_lit = props.state_prop("lit") != Some("false");
    let bloom_flag: u8 = if !is_lit {
        0
    } else if short.contains("soul") {
        0x02 // Soul cyan HDR bloom
    } else if short.contains("redstone") {
        0x04 // Redstone subtle bloom
    } else {
        0x01 // Warm flame HDR bloom
    };

    if short.contains("wall_torch") {
        let facing = props
            .state_prop("facing")
            .unwrap_or(match props.facing & 0x03 {
                0 => "north",
                1 => "south",
                2 => "east",
                _ => "west",
            });
        let quads = non_cube::build_wall_torch_quads(facing);
        let (tex_id, direct) = props.tile_for_face(0);
        for q in &quads {
            // Flame tip (+Y top face) & upper stick sides get fullbright emissive + HDR bloom when lit
            let is_flame_face = is_lit && q.face_idx != 3;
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
                    if is_flame_face {
                        block_light.max(14)
                    } else {
                        block_light
                    },
                    DEFAULT_VERTEX_BIOME_RGB,
                    if is_flame_face { bloom_flag } else { 0 },
                )
                .with_props_flags(props);
                if is_flame_face {
                    v.word2 |= 1 << 27;
                } else if !is_lit {
                    v.word2 &= !(1 << 27);
                }
                verts.push(v);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        return;
    }

    // 4. Standing Torch (`torch`, `soul_torch`, `redstone_torch`, buttons): 2/16 x 10/16 x 2/16 centered column.
    let side_uv = [7.0 / 16.0, 6.0 / 16.0, 9.0 / 16.0, 1.0];
    let top_uv = [7.0 / 16.0, 6.0 / 16.0, 9.0 / 16.0, 8.0 / 16.0];
    let bot_uv = [7.0 / 16.0, 14.0 / 16.0, 9.0 / 16.0, 1.0];
    let quads = non_cube::build_transformed_box_quads(
        [7.0 / 16.0, 0.0, 7.0 / 16.0],
        [9.0 / 16.0, 10.0 / 16.0, 9.0 / 16.0],
        [0.5; 3],
        'y',
        0.0,
        [0.0; 3],
        Some([side_uv, side_uv, top_uv, bot_uv, side_uv, side_uv]),
    );
    emit_transformed_quads(
        verts,
        indices,
        x,
        y,
        z,
        props,
        &quads,
        is_lit && props.light_emission > 0,
        bloom_flag,
        sky_light,
        block_light,
    );
}

/// W05: Emit a 1:1 Vanilla 3/16 Door leaf resolving `facing`, `half={lower,upper}`,
/// `hinge={left,right}`, and `open={false,true}` with exact UV mirroring so double-door handles
/// always face the center seam. Cutout alpha-test flag is stamped via `with_props_flags`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_door(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    const T: f32 = 3.0 / 16.0;
    const CARDINAL_NORMALS: [[f32; 3]; 6] = [
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    let dir: u8 = match props.state_prop("facing") {
        Some("north") => 0,
        Some("south") => 1,
        Some("east") => 2,
        Some("west") => 3,
        _ => props.facing & 0x03,
    };
    let hinge_right = props.state_prop("hinge") == Some("right");
    let open = props.state_prop("open") == Some("true");

    // Vanilla Mojang door placement:
    // Closed: facing=east -> X[0..3/16], facing=west -> X[13/16..1],
    //         facing=south -> Z[0..3/16], facing=north -> Z[13/16..1].
    // Open: hinge=left swings +90° CW; hinge=right swings -90° CCW.
    let (min_pos, max_pos, spans_x): ([f32; 3], [f32; 3], bool) = match (dir, open, hinge_right) {
        // East (+X)
        (2, false, _) => ([0.0, 0.0, 0.0], [T, 1.0, 1.0], false),
        (2, true, false) => ([0.0, 0.0, 0.0], [1.0, 1.0, T], true),
        (2, true, true) => ([0.0, 0.0, 1.0 - T], [1.0, 1.0, 1.0], true),
        // West (-X)
        (3, false, _) => ([1.0 - T, 0.0, 0.0], [1.0, 1.0, 1.0], false),
        (3, true, false) => ([0.0, 0.0, 1.0 - T], [1.0, 1.0, 1.0], true),
        (3, true, true) => ([0.0, 0.0, 0.0], [1.0, 1.0, T], true),
        // South (+Z)
        (1, false, _) => ([0.0, 0.0, 0.0], [1.0, 1.0, T], true),
        (1, true, false) => ([1.0 - T, 0.0, 0.0], [1.0, 1.0, 1.0], false),
        (1, true, true) => ([0.0, 0.0, 0.0], [T, 1.0, 1.0], false),
        // North (-Z)
        (0, false, _) => ([0.0, 0.0, 1.0 - T], [1.0, 1.0, 1.0], true),
        (0, true, false) => ([0.0, 0.0, 0.0], [T, 1.0, 1.0], false),
        _ => ([1.0 - T, 0.0, 0.0], [1.0, 1.0, 1.0], false),
    };

    // Mirror U on the two broad leaf faces so the door handle stays opposite the hinge
    // (for double doors, left+right hinges mirror each other and handles meet in the center).
    let mirror_u = hinge_right ^ open;

    for (face_idx, face) in FACES.iter().enumerate() {
        let (tex_id, direct) = props.tile_for_face(face_idx);
        let normal = CARDINAL_NORMALS[face_idx];
        let is_broad_face = if spans_x {
            face_idx == 4 || face_idx == 5
        } else {
            face_idx == 0 || face_idx == 1
        };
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
            let (mut u, v) = match face_idx {
                0 => (1.0 - lz, 1.0 - ly),
                1 => (lz, 1.0 - ly),
                2 => (lx, lz),
                3 => (lx, 1.0 - lz),
                4 => (lx, 1.0 - ly),
                _ => (1.0 - lx, 1.0 - ly),
            };
            if is_broad_face && mirror_u {
                u = 1.0 - u;
            }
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

/// Emit a wall-attached horizontal shelf bracket (e.g. 26.4.1 `shelf_mushroom` on tree trunks).
/// Occupies y in [0.50, 0.6875] (`sub_mode = 5` adds +0.1875 Y) and half-depth attached to the trunk wall.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_wall_shelf(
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
                    let (vz, hz) = if corner[2] == 0 {
                        (z, true)
                    } else {
                        (z + 1, false)
                    };
                    (x + corner[0], false, vz, hz)
                }
                1 => {
                    // Facing South (+Z): attached to North (-Z) wall -> z in [0.0, 0.5]
                    let (vz, hz) = if corner[2] == 0 {
                        (z, false)
                    } else {
                        (z, true)
                    };
                    (x + corner[0], false, vz, hz)
                }
                2 => {
                    // Facing East (+X): attached to West (-X) wall -> x in [0.0, 0.5]
                    let (vx, hx) = if corner[0] == 0 {
                        (x, false)
                    } else {
                        (x, true)
                    };
                    (vx, hx, z + corner[2], false)
                }
                _ => {
                    // Facing West (-X): attached to East (+X) wall -> x in [0.5, 1.0]
                    let (vx, hx) = if corner[0] == 0 {
                        (x, true)
                    } else {
                        (x + 1, false)
                    };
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
