//! Pre-transformed rotated/tilted non-cube geometry builders (wall torches, chains, rails, lecterns).

/// W06: Pre-transformed local-space quad with arbitrary rotated normal and exact sub-texel UVs
/// (used by 22.5° tilted wall torches, 3-axis orthogonal cutout chains, and 6-facing rods).
#[derive(Copy, Clone, Debug)]
pub struct TransformedBoxQuad {
    pub corners: [[f32; 3]; 4],
    pub normal: [f32; 3],
    pub uvs: [[f32; 2]; 4],
    /// Cardinal face index (`0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z`) before rotation.
    pub face_idx: usize,
}

#[inline]
fn rotate_point_axis(p: [f32; 3], pivot: [f32; 3], axis: char, angle_rad: f32) -> [f32; 3] {
    let (s, c) = angle_rad.sin_cos();
    let x = p[0] - pivot[0];
    let y = p[1] - pivot[1];
    let z = p[2] - pivot[2];
    let (rx, ry, rz) = match axis {
        'x' | 'X' => (x, y * c - z * s, y * s + z * c),
        'y' | 'Y' => (x * c + z * s, y, -x * s + z * c),
        _ => (x * c - y * s, x * s + y * c, z),
    };
    [rx + pivot[0], ry + pivot[1], rz + pivot[2]]
}

#[inline]
fn rotate_normal_axis(n: [f32; 3], axis: char, angle_rad: f32) -> [f32; 3] {
    let r = rotate_point_axis(n, [0.0, 0.0, 0.0], axis, angle_rad);
    let len = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt().max(1e-6);
    [r[0] / len, r[1] / len, r[2] / len]
}

/// Build 6 quads for a local `[min..max]` cuboid, optionally rotated by `angle_deg` around `axis`
/// at `pivot` and then translated by `translate`. Uses Mojang pixel-proportional auto-UVs unless
/// `uv_override` supplies per-face `[u0, v0, u1, v1]` bounds.
pub fn build_transformed_box_quads(
    min: [f32; 3],
    max: [f32; 3],
    pivot: [f32; 3],
    axis: char,
    angle_deg: f32,
    translate: [f32; 3],
    uv_override: Option<[[f32; 4]; 6]>,
) -> Vec<TransformedBoxQuad> {
    // Winding matches `rc_mesh::FACES` (CCW outward):
    // 0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z
    const FACE_CORNERS: [[[u8; 3]; 4]; 6] = [
        [[1, 0, 1], [1, 0, 0], [1, 1, 0], [1, 1, 1]],
        [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
        [[0, 1, 1], [1, 1, 1], [1, 1, 0], [0, 1, 0]],
        [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
        [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
        [[1, 0, 0], [0, 0, 0], [0, 1, 0], [1, 1, 0]],
    ];
    const NORMALS: [[f32; 3]; 6] = [
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    let rad = angle_deg.to_radians();
    let do_rot = angle_deg.abs() > 1e-4;
    let mut out = Vec::with_capacity(6);

    for face_idx in 0..6 {
        let mut corners = [[0.0f32; 3]; 4];
        let mut uvs = [[0.0f32; 2]; 4];
        let ov = uv_override.map(|o| o[face_idx]);
        for (ci, c) in FACE_CORNERS[face_idx].iter().enumerate() {
            let lx = if c[0] == 0 { min[0] } else { max[0] };
            let ly = if c[1] == 0 { min[1] } else { max[1] };
            let lz = if c[2] == 0 { min[2] } else { max[2] };
            let mut p = [lx, ly, lz];
            if do_rot {
                p = rotate_point_axis(p, pivot, axis, rad);
            }
            corners[ci] = [
                p[0] + translate[0],
                p[1] + translate[1],
                p[2] + translate[2],
            ];
            uvs[ci] = if let Some([u0, v0, u1, v1]) = ov {
                match ci {
                    0 => [u0, v1],
                    1 => [u1, v1],
                    2 => [u1, v0],
                    _ => [u0, v0],
                }
            } else {
                let (u, v) = match face_idx {
                    0 => (1.0 - lz, 1.0 - ly),
                    1 => (lz, 1.0 - ly),
                    2 => (lx, lz),
                    3 => (lx, 1.0 - lz),
                    4 => (lx, 1.0 - ly),
                    _ => (1.0 - lx, 1.0 - ly),
                };
                [u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)]
            };
        }
        let normal = if do_rot {
            rotate_normal_axis(NORMALS[face_idx], axis, rad)
        } else {
            NORMALS[face_idx]
        };
        out.push(TransformedBoxQuad {
            corners,
            normal,
            uvs,
            face_idx,
        });
    }
    out
}

/// W06: Build exact Mojang 22.5° tilted wall torch geometry (`facing`: `"north"`, `"south"`, `"east"`, `"west"`).
pub fn build_wall_torch_quads(facing: &str) -> Vec<TransformedBoxQuad> {
    // Mojang torch texture UV: sides [7/16..9/16, 6/16..16/16], top flame [7/16..9/16, 6/16..8/16], bottom [7/16..9/16, 14/16..16/16]
    let side_uv = [7.0 / 16.0, 6.0 / 16.0, 9.0 / 16.0, 1.0];
    let top_uv = [7.0 / 16.0, 6.0 / 16.0, 9.0 / 16.0, 8.0 / 16.0];
    let bot_uv = [7.0 / 16.0, 14.0 / 16.0, 9.0 / 16.0, 1.0];
    let uvs = [side_uv, side_uv, top_uv, bot_uv, side_uv, side_uv];

    let min = [7.0 / 16.0, 3.5 / 16.0, 7.0 / 16.0];
    let max = [9.0 / 16.0, 13.5 / 16.0, 9.0 / 16.0];
    let pivot = [0.5, 3.5 / 16.0, 0.5];
    let wall_shift = 0.27f32;

    // `facing` is the direction the torch points AWAY from its supporting wall:
    // - east (+X): attached to West (-X) wall, top leans +X -> rotate Z by -22.5°
    // - west (-X): attached to East (+X) wall, top leans -X -> rotate Z by +22.5°
    // - south (+Z): attached to North (-Z) wall, top leans +Z -> rotate X by +22.5°
    // - north (-Z): attached to South (+Z) wall, top leans -Z -> rotate X by -22.5°
    let (axis, angle, translate) = match facing {
        "east" => ('z', -22.5, [-wall_shift, 0.0, 0.0]),
        "west" => ('z', 22.5, [wall_shift, 0.0, 0.0]),
        "south" => ('x', 22.5, [0.0, 0.0, -wall_shift]),
        _ => ('x', -22.5, [0.0, 0.0, wall_shift]),
    };

    build_transformed_box_quads(min, max, pivot, axis, angle, translate, Some(uvs))
}

/// W06: Build two orthogonal double-sided `cutout` cross planes for Vanilla Chains (`axis`: `'x'`, `'y'`, `'z'`)
/// or hanging lantern chain hooks (`y0..y1` vertical span).
pub fn build_chain_cross_quads(
    axis: char,
    span_min: f32,
    span_max: f32,
    uv_v0: f32,
    uv_v1: f32,
) -> Vec<TransformedBoxQuad> {
    let half_w = 1.5 / 16.0; // 3/16 wide chain link strip
    let c = 0.5f32;
    let d = half_w * std::f32::consts::FRAC_1_SQRT_2;
    let u0 = 0.0;
    let u1 = 3.0 / 16.0;

    // Two 45°-rotated orthogonal planes along Y, then permuted for X or Z axis.
    let plane_a = [
        [c - d, span_min, c - d],
        [c + d, span_min, c + d],
        [c + d, span_max, c + d],
        [c - d, span_max, c - d],
    ];
    let plane_b = [
        [c + d, span_min, c - d],
        [c - d, span_min, c + d],
        [c - d, span_max, c + d],
        [c + d, span_max, c - d],
    ];
    let n_a = [
        std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        -std::f32::consts::FRAC_1_SQRT_2,
    ];
    let n_b = [
        std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
    ];

    let map_axis = |p: [f32; 3]| -> [f32; 3] {
        match axis {
            'x' | 'X' => [p[1], p[0], p[2]],
            'z' | 'Z' => [p[0], p[2], p[1]],
            _ => p,
        }
    };
    let map_n = |n: [f32; 3]| -> [f32; 3] {
        match axis {
            'x' | 'X' => [n[1], n[0], n[2]],
            'z' | 'Z' => [n[0], n[2], n[1]],
            _ => n,
        }
    };

    let uvs = [[u0, uv_v1], [u1, uv_v1], [u1, uv_v0], [u0, uv_v0]];
    let mut out = Vec::with_capacity(4);
    for (pts, nrm) in [(plane_a, n_a), (plane_b, n_b)] {
        let mc = [
            map_axis(pts[0]),
            map_axis(pts[1]),
            map_axis(pts[2]),
            map_axis(pts[3]),
        ];
        let mn = map_n(nrm);
        out.push(TransformedBoxQuad {
            corners: mc,
            normal: mn,
            uvs,
            face_idx: 0,
        });
        out.push(TransformedBoxQuad {
            corners: [mc[1], mc[0], mc[3], mc[2]],
            normal: [-mn[0], -mn[1], -mn[2]],
            uvs: [uvs[1], uvs[0], uvs[3], uvs[2]],
            face_idx: 0,
        });
    }
    out
}

/// W08: Build a 1:1 Vanilla Minecart Rail quad supporting all 10 `shape` states:
/// `north_south`, `east_west`, 4 corners (`south_east`, `south_west`, `north_west`, `north_east`),
/// and 4 ascending 45° slopes (`ascending_east`, `ascending_west`, `ascending_north`, `ascending_south`
/// rising from `y = 1/16` to `y = 17/16`).
pub fn build_rail_quad(shape: &str) -> TransformedBoxQuad {
    const Y_LOW: f32 = 1.0 / 16.0;
    const Y_HIGH: f32 = 17.0 / 16.0;
    const S: f32 = std::f32::consts::FRAC_1_SQRT_2;

    // Corner order: [NW, SW, SE, NE] -> CCW looking from +Y
    let (corners, normal, uv_rot): ([[f32; 3]; 4], [f32; 3], u8) = match shape {
        "east_west" => (
            [
                [0.0, Y_LOW, 0.0],
                [0.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 0.0],
            ],
            [0.0, 1.0, 0.0],
            1,
        ),
        "south_east" => (
            [
                [0.0, Y_LOW, 0.0],
                [0.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 0.0],
            ],
            [0.0, 1.0, 0.0],
            0,
        ),
        "south_west" => (
            [
                [0.0, Y_LOW, 0.0],
                [0.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 0.0],
            ],
            [0.0, 1.0, 0.0],
            1,
        ),
        "north_west" => (
            [
                [0.0, Y_LOW, 0.0],
                [0.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 0.0],
            ],
            [0.0, 1.0, 0.0],
            2,
        ),
        "north_east" => (
            [
                [0.0, Y_LOW, 0.0],
                [0.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 0.0],
            ],
            [0.0, 1.0, 0.0],
            3,
        ),
        "ascending_east" => (
            [
                [0.0, Y_LOW, 0.0],
                [0.0, Y_LOW, 1.0],
                [1.0, Y_HIGH, 1.0],
                [1.0, Y_HIGH, 0.0],
            ],
            [-S, S, 0.0],
            1,
        ),
        "ascending_west" => (
            [
                [0.0, Y_HIGH, 0.0],
                [0.0, Y_HIGH, 1.0],
                [1.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 0.0],
            ],
            [S, S, 0.0],
            3,
        ),
        "ascending_north" => (
            [
                [0.0, Y_HIGH, 0.0],
                [0.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 1.0],
                [1.0, Y_HIGH, 0.0],
            ],
            [0.0, S, S],
            0,
        ),
        "ascending_south" => (
            [
                [0.0, Y_LOW, 0.0],
                [0.0, Y_HIGH, 1.0],
                [1.0, Y_HIGH, 1.0],
                [1.0, Y_LOW, 0.0],
            ],
            [0.0, S, -S],
            2,
        ),
        _ => (
            // north_south
            [
                [0.0, Y_LOW, 0.0],
                [0.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 1.0],
                [1.0, Y_LOW, 0.0],
            ],
            [0.0, 1.0, 0.0],
            0,
        ),
    };

    let base_uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
    let r = (uv_rot as usize) & 3;
    let uvs = [
        base_uv[r],
        base_uv[(r + 1) & 3],
        base_uv[(r + 2) & 3],
        base_uv[(r + 3) & 3],
    ];

    TransformedBoxQuad {
        corners,
        normal,
        uvs,
        face_idx: 2,
    }
}

/// W08: Build the 22.5° slanted Lectern reading desk rotated to `facing` (`north`/`south`/`east`/`west`).
pub fn build_lectern_desk_quads(facing: &str) -> Vec<TransformedBoxQuad> {
    let min = [0.0, 10.5 / 16.0, 1.5 / 16.0];
    let max = [1.0, 14.5 / 16.0, 14.5 / 16.0];
    let pivot = [0.5, 12.5 / 16.0, 0.5];
    let (axis, angle, rot_y) = match facing {
        "south" => ('x', 22.5, 0.0),
        "north" => ('x', -22.5, 0.0),
        "east" => ('z', -22.5, 90.0),
        _ => ('z', 22.5, -90.0),
    };
    let mut quads = build_transformed_box_quads(min, max, pivot, axis, angle, [0.0; 3], None);
    if rot_y != 0.0 {
        let rad = (rot_y as f32).to_radians();
        for q in &mut quads {
            for c in &mut q.corners {
                *c = rotate_point_axis(*c, pivot, 'y', rad);
            }
            q.normal = rotate_normal_axis(q.normal, 'y', rad);
        }
    }
    quads
}

// --- Flat layers, connected fences, rails, redstone & utility block emitters ---
