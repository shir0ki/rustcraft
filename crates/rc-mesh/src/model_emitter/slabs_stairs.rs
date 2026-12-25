//! Vanilla Slab and Stair emitters (including corner inner/outer shapes).

use super::emit_uv_cropped_box;
use crate::vertex::PackedVertex;

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_slab(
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
    let (y0, y1) = match props.state_prop("type") {
        Some("double") => (0.0, 1.0),
        Some("top") => (0.5, 1.0),
        Some("bottom") => (0.0, 0.5),
        _ if is_top => (0.5, 1.0),
        _ => (0.0, 0.5),
    };
    emit_uv_cropped_box(
        verts,
        indices,
        x,
        y,
        z,
        props,
        [0.0, y0, 0.0],
        [1.0, y1, 1.0],
        0,
        sky_light,
        block_light,
    );
}

#[inline]
pub(crate) fn dot_axis(corner: &[u32; 3], axis: [i32; 3]) -> i32 {
    corner[0] as i32 * axis[0] + corner[1] as i32 * axis[1] + corner[2] as i32 * axis[2]
}

/// W04: Emit a 1:1 Vanilla Stair supporting all 40 blockstate combinations:
/// `facing={north,south,east,west}`, `half={bottom,top}`, and
/// `shape={straight,inner_left,inner_right,outer_left,outer_right}` with exact UV cropping.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_stair(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
) {
    let dir: u8 = match props.state_prop("facing") {
        Some("north") => 0,
        Some("south") => 1,
        Some("east") => 2,
        Some("west") => 3,
        _ => props.facing & 0x03,
    };
    let upside_down = match props.state_prop("half") {
        Some("top") => true,
        Some("bottom") => false,
        _ => (props.facing & 0x04) != 0,
    };
    let shape = props.state_prop("shape").unwrap_or("straight");

    // 1. Base full half-slab (bottom for normal stairs, top for upside-down stairs)
    let (base_y0, base_y1) = if upside_down { (0.5, 1.0) } else { (0.0, 0.5) };
    emit_uv_cropped_box(
        verts,
        indices,
        x,
        y,
        z,
        props,
        [0.0, base_y0, 0.0],
        [1.0, base_y1, 1.0],
        0,
        sky_light,
        block_light,
    );

    // 2. Step layer (`[0.5..1.0]` for bottom stairs, `[0.0..0.5]` for top stairs)
    // Skip the face flush with the base slab (`+Y`=bit 2 for upside-down, `-Y`=bit 3 for normal).
    let (step_y0, step_y1) = if upside_down { (0.0, 0.5) } else { (0.5, 1.0) };
    let skip_touching: u8 = if upside_down { 1 << 2 } else { 1 << 3 };

    // Up to 2 XZ sub-boxes cover straight (1), outer_* (1 octant), and inner_* (back half + corner octant).
    // Quadrant bounds: NW=[0..0.5,0..0.5], NE=[0.5..1,0..0.5], SW=[0..0.5,0.5..1], SE=[0.5..1,0.5..1].
    let boxes: (([f32; 4], u8), Option<([f32; 4], u8)>) = match (dir, shape) {
        // North (-Z): back = z in 0..0.5; left = West (-X), right = East (+X)
        (0, "outer_left") => (([0.0, 0.5, 0.0, 0.5], skip_touching), None),
        (0, "outer_right") => (([0.5, 1.0, 0.0, 0.5], skip_touching), None),
        (0, "inner_left") => (
            ([0.0, 1.0, 0.0, 0.5], skip_touching),
            Some(([0.0, 0.5, 0.5, 1.0], skip_touching | (1 << 5))), // skip -Z flush with back half
        ),
        (0, "inner_right") => (
            ([0.0, 1.0, 0.0, 0.5], skip_touching),
            Some(([0.5, 1.0, 0.5, 1.0], skip_touching | (1 << 5))),
        ),
        (0, _) => (([0.0, 1.0, 0.0, 0.5], skip_touching), None),

        // South (+Z): back = z in 0.5..1.0; left = East (+X), right = West (-X)
        (1, "outer_left") => (([0.5, 1.0, 0.5, 1.0], skip_touching), None),
        (1, "outer_right") => (([0.0, 0.5, 0.5, 1.0], skip_touching), None),
        (1, "inner_left") => (
            ([0.0, 1.0, 0.5, 1.0], skip_touching),
            Some(([0.5, 1.0, 0.0, 0.5], skip_touching | (1 << 4))), // skip +Z flush with back half
        ),
        (1, "inner_right") => (
            ([0.0, 1.0, 0.5, 1.0], skip_touching),
            Some(([0.0, 0.5, 0.0, 0.5], skip_touching | (1 << 4))),
        ),
        (1, _) => (([0.0, 1.0, 0.5, 1.0], skip_touching), None),

        // East (+X): back = x in 0.5..1.0; left = North (-Z), right = South (+Z)
        (2, "outer_left") => (([0.5, 1.0, 0.0, 0.5], skip_touching), None),
        (2, "outer_right") => (([0.5, 1.0, 0.5, 1.0], skip_touching), None),
        (2, "inner_left") => (
            ([0.5, 1.0, 0.0, 1.0], skip_touching),
            Some(([0.0, 0.5, 0.0, 0.5], skip_touching | (1 << 0))), // skip +X flush with back half
        ),
        (2, "inner_right") => (
            ([0.5, 1.0, 0.0, 1.0], skip_touching),
            Some(([0.0, 0.5, 0.5, 1.0], skip_touching | (1 << 0))),
        ),
        (2, _) => (([0.5, 1.0, 0.0, 1.0], skip_touching), None),

        // West (-X): back = x in 0..0.5; left = South (+Z), right = North (-Z)
        (3, "outer_left") => (([0.0, 0.5, 0.5, 1.0], skip_touching), None),
        (3, "outer_right") => (([0.0, 0.5, 0.0, 0.5], skip_touching), None),
        (3, "inner_left") => (
            ([0.0, 0.5, 0.0, 1.0], skip_touching),
            Some(([0.5, 1.0, 0.5, 1.0], skip_touching | (1 << 1))), // skip -X flush with back half
        ),
        (3, "inner_right") => (
            ([0.0, 0.5, 0.0, 1.0], skip_touching),
            Some(([0.5, 1.0, 0.0, 0.5], skip_touching | (1 << 1))),
        ),
        _ => (([0.0, 0.5, 0.0, 1.0], skip_touching), None),
    };

    let ([x0, x1, z0, z1], mask0) = boxes.0;
    emit_uv_cropped_box(
        verts,
        indices,
        x,
        y,
        z,
        props,
        [x0, step_y0, z0],
        [x1, step_y1, z1],
        mask0,
        sky_light,
        block_light,
    );
    if let Some(([x0, x1, z0, z1], mask1)) = boxes.1 {
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [x0, step_y0, z0],
            [x1, step_y1, z1],
            mask1,
            sky_light,
            block_light,
        );
    }
}

