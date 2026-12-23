//! Vanilla 1:1 3D geometry generators for core Minecraft block entities:
//! Chest (Single / Double / Ender / Copper), Bed, Sign & Hanging Sign,
//! Enchanting Table floating book, Shulker Box, and Campfire logs.
//!
//! All dimensions follow Vanilla's exact `1/16`-block pixel grid with outward
//! counter-clockwise winding and normalized `[0.0, 1.0]` texture UVs.

use std::f32::consts::{FRAC_PI_2, PI};

const PX: f32 = 1.0 / 16.0;

/// Cardinal horizontal facing for directional block entities.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum BlockFacing {
    /// Facing `-Z` (default north).
    North,
    /// Facing `+X`.
    East,
    /// Facing `+Z` (default south).
    South,
    /// Facing `-X`.
    West,
}

impl BlockFacing {
    /// Y-axis rotation in radians rotating canonical South (`+Z`) forward to this facing.
    #[inline]
    pub fn yaw_from_south_rad(self) -> f32 {
        match self {
            Self::South => 0.0,
            Self::East => FRAC_PI_2,
            Self::North => PI,
            Self::West => -FRAC_PI_2,
        }
    }
}

/// Semantic sub-part tag on emitted [`BlockEntityQuad`]s.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum BlockEntityPart {
    ChestBase,
    ChestLid,
    ChestLatch,
    BedFrame,
    BedMattress,
    BedPillow,
    BedLeg,
    SignBoard,
    SignPost,
    SignChain,
    BookCoverLeft,
    BookCoverRight,
    BookSpine,
    BookPage,
    ShulkerBase,
    ShulkerLid,
    CampfireLog,
}

/// Textured 3D quad in block-local coordinates (`[0.0, 1.0]` per block).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlockEntityQuad {
    /// Four corners in counter-clockwise outward winding order.
    pub positions: [[f32; 3]; 4],
    /// Unit outward face normal.
    pub normal: [f32; 3],
    /// Normalized `[0.0, 1.0]` UV coordinates matching `positions`.
    pub uvs: [[f32; 2]; 4],
    pub part: BlockEntityPart,
}

/// Chest model variant.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ChestKind {
    Single,
    DoubleLeft,
    DoubleRight,
    Ender,
    Copper,
}

/// Sign mounting variant.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum SignKind {
    Standing,
    Wall,
    CeilingHanging,
    WallHanging,
}

#[inline]
fn clean_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

#[inline]
fn rotate_x(v: [f32; 3], rad: f32) -> [f32; 3] {
    let (s, c) = rad.sin_cos();
    [v[0], v[1] * c - v[2] * s, v[1] * s + v[2] * c]
}

#[inline]
fn rotate_y(v: [f32; 3], rad: f32) -> [f32; 3] {
    let (s, c) = rad.sin_cos();
    [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c]
}

#[inline]
fn rotate_z(v: [f32; 3], rad: f32) -> [f32; 3] {
    let (s, c) = rad.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]]
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-6 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

struct BoxSpec {
    /// Min corner `[x, y, z]` in pixels (before local pivot rotation).
    min_px: [f32; 3],
    /// Dimensions `[dx, dy, dz]` in pixels.
    size_px: [f32; 3],
    /// Pivot in pixels for local rotation `(rot_x, rot_y, rot_z)`.
    pivot_px: [f32; 3],
    /// Local Euler XYZ rotation in radians around `pivot_px`.
    local_rot: [f32; 3],
    /// Top-left `(u, v)` UV box-net origin in texture pixels.
    uv_origin: [u16; 2],
    tex_w: u16,
    tex_h: u16,
    part: BlockEntityPart,
}

fn emit_box(out: &mut Vec<BlockEntityQuad>, spec: &BoxSpec, block_yaw_rad: f32) {
    let [x0, y0, z0] = spec.min_px;
    let [dx, dy, dz] = spec.size_px;
    let [x1, y1, z1] = [x0 + dx, y0 + dy, z0 + dz];
    let [px, py, pz] = spec.pivot_px;
    let [rx, ry, rz] = spec.local_rot;
    let tw = spec.tex_w.max(1) as f32;
    let th = spec.tex_h.max(1) as f32;
    let u = spec.uv_origin[0] as f32;
    let v = spec.uv_origin[1] as f32;

    let uv_rect = |pu0: f32, pv0: f32, pu1: f32, pv1: f32| -> [[f32; 2]; 4] {
        let u0 = (pu0 / tw).clamp(0.0, 1.0);
        let u1 = (pu1 / tw).clamp(0.0, 1.0);
        let v0 = (pv0 / th).clamp(0.0, 1.0);
        let v1 = (pv1 / th).clamp(0.0, 1.0);
        [[u0, v1], [u1, v1], [u1, v0], [u0, v0]]
    };

    let faces: [([[f32; 3]; 4], [f32; 3], [[f32; 2]; 4]); 6] = [
        // Front (+Z)
        (
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [0.0, 0.0, 1.0],
            uv_rect(u + dz, v + dz, u + dz + dx, v + dz + dy),
        ),
        // Back (-Z)
        (
            [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
            [0.0, 0.0, -1.0],
            uv_rect(u + dz + dx + dz, v + dz, u + dz + dx + dz + dx, v + dz + dy),
        ),
        // Right (+X)
        (
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            [1.0, 0.0, 0.0],
            uv_rect(u + dz + dx, v + dz, u + dz + dx + dz, v + dz + dy),
        ),
        // Left (-X)
        (
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [-1.0, 0.0, 0.0],
            uv_rect(u, v + dz, u + dz, v + dz + dy),
        ),
        // Top (+Y)
        (
            [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
            [0.0, 1.0, 0.0],
            uv_rect(u + dz, v, u + dz + dx, v + dz),
        ),
        // Bottom (-Y)
        (
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [0.0, -1.0, 0.0],
            uv_rect(u + dz + dx, v, u + dz + dx + dx, v + dz),
        ),
    ];

    for (corners, raw_n, uvs) in faces {
        let mut positions = [[0.0f32; 3]; 4];
        for (i, c) in corners.iter().enumerate() {
            let rel = [c[0] - px, c[1] - py, c[2] - pz];
            let r1 = rotate_z(rotate_y(rotate_x(rel, rx), ry), rz);
            let shifted = [r1[0] + px - 8.0, r1[1] + py, r1[2] + pz - 8.0];
            let world_px = rotate_y(shifted, block_yaw_rad);
            positions[i] = [
                (world_px[0] + 8.0) * PX,
                world_px[1] * PX,
                (world_px[2] + 8.0) * PX,
            ];
        }
        let n1 = rotate_z(rotate_y(rotate_x(raw_n, rx), ry), rz);
        let normal = normalize3(rotate_y(n1, block_yaw_rad));
        out.push(BlockEntityQuad {
            positions,
            normal,
            uvs,
            part: spec.part,
        });
    }
}

/// Build Vanilla Chest / Double Chest / Ender Chest / Copper Chest 3D geometry.
///
/// - `open_progress` in `[0.0, 1.0]` rotates the lid and front latch smoothly from `0°` to `90°`
///   around the rear hinge edge (`y = 9/16`, `z = 1/16` in South facing).
pub fn build_chest_mesh(
    kind: ChestKind,
    facing: BlockFacing,
    open_progress: f32,
) -> Vec<BlockEntityQuad> {
    let open = clean_f32(open_progress).clamp(0.0, 1.0);
    // Negative X rotation around rear hinge (z = 1) lifts the front (+Z) edge upward into +Y.
    let lid_angle = -open * FRAC_PI_2;
    let yaw = facing.yaw_from_south_rad();

    let (x0, width, latch_x, latch_w) = match kind {
        ChestKind::Single | ChestKind::Ender | ChestKind::Copper => (1.0, 14.0, 7.0, 2.0),
        ChestKind::DoubleLeft => (1.0, 15.0, 15.0, 1.0),
        ChestKind::DoubleRight => (0.0, 15.0, 0.0, 1.0),
    };

    let mut out = Vec::with_capacity(18);
    // Base: 14x10x14 (or 15x10x14 for double half)
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [x0, 0.0, 1.0],
            size_px: [width, 10.0, 14.0],
            pivot_px: [8.0, 0.0, 8.0],
            local_rot: [0.0, 0.0, 0.0],
            uv_origin: [0, 19],
            tex_w: 64,
            tex_h: 64,
            part: BlockEntityPart::ChestBase,
        },
        yaw,
    );
    // Lid: 14x5x14 rotating around rear hinge (y=9, z=1)
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [x0, 9.0, 1.0],
            size_px: [width, 5.0, 14.0],
            pivot_px: [8.0, 9.0, 1.0],
            local_rot: [lid_angle, 0.0, 0.0],
            uv_origin: [0, 0],
            tex_w: 64,
            tex_h: 64,
            part: BlockEntityPart::ChestLid,
        },
        yaw,
    );
    // Front latch: 2x4x1 rotating with the lid around the same hinge
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [latch_x, 7.0, 15.0],
            size_px: [latch_w, 4.0, 1.0],
            pivot_px: [8.0, 9.0, 1.0],
            local_rot: [lid_angle, 0.0, 0.0],
            uv_origin: [56, 0],
            tex_w: 64,
            tex_h: 64,
            part: BlockEntityPart::ChestLatch,
        },
        yaw,
    );
    out
}

/// Build Vanilla two-block Bed 3D geometry (wood frame, mattress, pillow, and 4 corner legs).
///
/// Head block sits in `[0..1]` and foot block extends 1 block forward along `facing`.
pub fn build_bed_mesh(facing: BlockFacing) -> Vec<BlockEntityQuad> {
    let yaw = facing.yaw_from_south_rad();
    let mut out = Vec::with_capacity(42);

    // Head + Foot wooden frame (two 16x3x16 boxes so each fits cleanly in 64x64 UV net)
    for (z_start, uv_v) in [(0.0, 0u16), (16.0, 22u16)] {
        emit_box(
            &mut out,
            &BoxSpec {
                min_px: [0.0, 3.0, z_start],
                size_px: [16.0, 3.0, 16.0],
                pivot_px: [8.0, 0.0, 8.0],
                local_rot: [0.0, 0.0, 0.0],
                uv_origin: [0, uv_v],
                tex_w: 64,
                tex_h: 64,
                part: BlockEntityPart::BedFrame,
            },
            yaw,
        );
        emit_box(
            &mut out,
            &BoxSpec {
                min_px: [0.0, 6.0, z_start],
                size_px: [16.0, 3.0, 16.0],
                pivot_px: [8.0, 0.0, 8.0],
                local_rot: [0.0, 0.0, 0.0],
                uv_origin: [0, uv_v],
                tex_w: 64,
                tex_h: 64,
                part: BlockEntityPart::BedMattress,
            },
            yaw,
        );
    }

    // Pillow at head end (y = 9..11)
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [2.0, 9.0, 1.0],
            size_px: [12.0, 2.0, 7.0],
            pivot_px: [8.0, 0.0, 8.0],
            local_rot: [0.0, 0.0, 0.0],
            uv_origin: [0, 44],
            tex_w: 64,
            tex_h: 64,
            part: BlockEntityPart::BedPillow,
        },
        yaw,
    );

    // Four 3x3x3 corner legs (y = 0..3)
    for (lx, lz, uv_x) in [
        (0.0, 0.0, 50u16),
        (13.0, 0.0, 50u16),
        (0.0, 29.0, 50u16),
        (13.0, 29.0, 50u16),
    ] {
        emit_box(
            &mut out,
            &BoxSpec {
                min_px: [lx, 0.0, lz],
                size_px: [3.0, 3.0, 3.0],
                pivot_px: [8.0, 0.0, 8.0],
                local_rot: [0.0, 0.0, 0.0],
                uv_origin: [uv_x, 0],
                tex_w: 64,
                tex_h: 64,
                part: BlockEntityPart::BedLeg,
            },
            yaw,
        );
    }

    out
}

/// Build Vanilla Standing Sign, Wall Sign, Ceiling Hanging Sign, or Wall Hanging Sign geometry.
pub fn build_sign_mesh(kind: SignKind, yaw_rad: f32) -> Vec<BlockEntityQuad> {
    let yaw = clean_f32(yaw_rad);
    let mut out = Vec::with_capacity(24);
    match kind {
        SignKind::Standing => {
            // Board: 24x12x2 px centered at y=14..26
            emit_box(
                &mut out,
                &BoxSpec {
                    min_px: [-4.0, 14.0, 7.0],
                    size_px: [24.0, 12.0, 2.0],
                    pivot_px: [8.0, 0.0, 8.0],
                    local_rot: [0.0, 0.0, 0.0],
                    uv_origin: [0, 0],
                    tex_w: 64,
                    tex_h: 32,
                    part: BlockEntityPart::SignBoard,
                },
                yaw,
            );
            // Post: 2x14x2 px
            emit_box(
                &mut out,
                &BoxSpec {
                    min_px: [7.0, 0.0, 7.0],
                    size_px: [2.0, 14.0, 2.0],
                    pivot_px: [8.0, 0.0, 8.0],
                    local_rot: [0.0, 0.0, 0.0],
                    uv_origin: [0, 14],
                    tex_w: 64,
                    tex_h: 32,
                    part: BlockEntityPart::SignPost,
                },
                yaw,
            );
        }
        SignKind::Wall => {
            // Wall-mounted board flush at z=0..2, y=4..16
            emit_box(
                &mut out,
                &BoxSpec {
                    min_px: [-4.0, 4.0, 0.0],
                    size_px: [24.0, 12.0, 2.0],
                    pivot_px: [8.0, 0.0, 8.0],
                    local_rot: [0.0, 0.0, 0.0],
                    uv_origin: [0, 0],
                    tex_w: 64,
                    tex_h: 32,
                    part: BlockEntityPart::SignBoard,
                },
                yaw,
            );
        }
        SignKind::CeilingHanging | SignKind::WallHanging => {
            // Hanging plank: 14x10x2 px at y=0..10
            emit_box(
                &mut out,
                &BoxSpec {
                    min_px: [1.0, 0.0, 7.0],
                    size_px: [14.0, 10.0, 2.0],
                    pivot_px: [8.0, 0.0, 8.0],
                    local_rot: [0.0, 0.0, 0.0],
                    uv_origin: [0, 12],
                    tex_w: 64,
                    tex_h: 32,
                    part: BlockEntityPart::SignBoard,
                },
                yaw,
            );
            // Two iron hanging chains: 1x6x1 px at y=10..16
            for cx in [3.0, 12.0] {
                emit_box(
                    &mut out,
                    &BoxSpec {
                        min_px: [cx, 10.0, 7.5],
                        size_px: [1.0, 6.0, 1.0],
                        pivot_px: [8.0, 0.0, 8.0],
                        local_rot: [0.0, 0.0, 0.0],
                        uv_origin: [36, 0],
                        tex_w: 64,
                        tex_h: 32,
                        part: BlockEntityPart::SignChain,
                    },
                    yaw,
                );
            }
            if matches!(kind, SignKind::WallHanging) {
                // Top crossbar: 16x2x2 px at y=14..16
                emit_box(
                    &mut out,
                    &BoxSpec {
                        min_px: [0.0, 14.0, 7.0],
                        size_px: [16.0, 2.0, 2.0],
                        pivot_px: [8.0, 0.0, 8.0],
                        local_rot: [0.0, 0.0, 0.0],
                        uv_origin: [0, 0],
                        tex_w: 64,
                        tex_h: 32,
                        part: BlockEntityPart::SignPost,
                    },
                    yaw,
                );
            }
        }
    }
    out
}

/// Build Vanilla Enchanting Table floating book geometry.
///
/// - `hover_y`: vertical hover offset in blocks (added above the table top at `y = 0.75`).
/// - `yaw_rad`: facing yaw toward the nearest player.
/// - `page_open`: book opening progress in `[0.0, 1.0]`.
pub fn build_enchanting_book_mesh(
    hover_y: f32,
    yaw_rad: f32,
    page_open: f32,
) -> Vec<BlockEntityQuad> {
    let base_y_px = (0.75 + clean_f32(hover_y)) * 16.0;
    let yaw = clean_f32(yaw_rad);
    let open = clean_f32(page_open).clamp(0.0, 1.0);
    // Cover swing angle around Z from 0 (vertical closed) to ~1.15 rad (open V-shape)
    let wing_angle = open * 1.15;

    let mut out = Vec::with_capacity(30);
    // Spine: 2x1x10 px centered at (8, base_y, 8) -> UV u=36..60, v=16..27
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [7.0, base_y_px, 3.0],
            size_px: [2.0, 1.0, 10.0],
            pivot_px: [8.0, base_y_px, 8.0],
            local_rot: [0.0, 0.0, 0.0],
            uv_origin: [36, 16],
            tex_w: 64,
            tex_h: 32,
            part: BlockEntityPart::BookSpine,
        },
        yaw,
    );
    // Left cover (hinged at x=7) -> UV u=0..22, v=0..16
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [6.0, base_y_px, 3.0],
            size_px: [1.0, 6.0, 10.0],
            pivot_px: [7.0, base_y_px, 8.0],
            local_rot: [0.0, 0.0, wing_angle],
            uv_origin: [0, 0],
            tex_w: 64,
            tex_h: 32,
            part: BlockEntityPart::BookCoverLeft,
        },
        yaw,
    );
    // Right cover (hinged at x=9) -> UV u=22..44, v=0..16
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [9.0, base_y_px, 3.0],
            size_px: [1.0, 6.0, 10.0],
            pivot_px: [9.0, base_y_px, 8.0],
            local_rot: [0.0, 0.0, -wing_angle],
            uv_origin: [22, 0],
            tex_w: 64,
            tex_h: 32,
            part: BlockEntityPart::BookCoverRight,
        },
        yaw,
    );
    // Left & Right page blocks hinged at center crease x=8.0
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [7.0, base_y_px + 0.5, 4.0],
            size_px: [1.0, 5.0, 8.0],
            pivot_px: [8.0, base_y_px, 8.0],
            local_rot: [0.0, 0.0, wing_angle * 0.85],
            uv_origin: [0, 16],
            tex_w: 64,
            tex_h: 32,
            part: BlockEntityPart::BookPage,
        },
        yaw,
    );
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [8.0, base_y_px + 0.5, 4.0],
            size_px: [1.0, 5.0, 8.0],
            pivot_px: [8.0, base_y_px, 8.0],
            local_rot: [0.0, 0.0, -wing_angle * 0.85],
            uv_origin: [18, 16],
            tex_w: 64,
            tex_h: 32,
            part: BlockEntityPart::BookPage,
        },
        yaw,
    );
    out
}

/// Build Vanilla Shulker Box geometry with animated lid lift (`+0.5` blocks) and `90°` twist.
pub fn build_shulker_box_mesh(facing: BlockFacing, open_progress: f32) -> Vec<BlockEntityQuad> {
    let open = clean_f32(open_progress).clamp(0.0, 1.0);
    let yaw = facing.yaw_from_south_rad();
    let lift_px = open * 8.0;
    let spin_rad = open * FRAC_PI_2;

    let mut out = Vec::with_capacity(12);
    // Base shell: 16x8x16 px at y=0..8
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [0.0, 0.0, 0.0],
            size_px: [16.0, 8.0, 16.0],
            pivot_px: [8.0, 0.0, 8.0],
            local_rot: [0.0, 0.0, 0.0],
            uv_origin: [0, 28],
            tex_w: 64,
            tex_h: 64,
            part: BlockEntityPart::ShulkerBase,
        },
        yaw,
    );
    // Lid shell: 16x12x16 px lifting by up to 8 px and twisting 90 deg
    emit_box(
        &mut out,
        &BoxSpec {
            min_px: [0.0, 4.0 + lift_px, 0.0],
            size_px: [16.0, 12.0, 16.0],
            pivot_px: [8.0, 4.0 + lift_px, 8.0],
            local_rot: [0.0, spin_rad, 0.0],
            uv_origin: [0, 0],
            tex_w: 64,
            tex_h: 64,
            part: BlockEntityPart::ShulkerLid,
        },
        yaw,
    );
    out
}

/// Build Vanilla Campfire 4 interlocking log geometry (`4×4×16` px logs).
pub fn build_campfire_mesh(facing: BlockFacing) -> Vec<BlockEntityQuad> {
    let yaw = facing.yaw_from_south_rad();
    let mut out = Vec::with_capacity(24);

    // 2 lower logs running along Z (y = 0..4)
    for lx in [1.0, 11.0] {
        emit_box(
            &mut out,
            &BoxSpec {
                min_px: [lx, 0.0, 0.0],
                size_px: [4.0, 4.0, 16.0],
                pivot_px: [8.0, 0.0, 8.0],
                local_rot: [0.0, 0.0, 0.0],
                uv_origin: [0, 0],
                tex_w: 40,
                tex_h: 20,
                part: BlockEntityPart::CampfireLog,
            },
            yaw,
        );
    }
    // 2 upper logs running along X (y = 3..7)
    for lz in [1.0, 11.0] {
        emit_box(
            &mut out,
            &BoxSpec {
                min_px: [0.0, 3.0, lz],
                size_px: [16.0, 4.0, 4.0],
                pivot_px: [8.0, 0.0, 8.0],
                local_rot: [0.0, 0.0, 0.0],
                uv_origin: [0, 0],
                tex_w: 40,
                tex_h: 20,
                part: BlockEntityPart::CampfireLog,
            },
            yaw,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_quads(quads: &[BlockEntityQuad]) {
        assert!(!quads.is_empty());
        for q in quads {
            for p in &q.positions {
                assert!(p.iter().all(|c| c.is_finite()), "non-finite pos: {p:?}");
            }
            let nlen = (q.normal[0].powi(2) + q.normal[1].powi(2) + q.normal[2].powi(2)).sqrt();
            assert!((nlen - 1.0).abs() < 1e-4, "non-unit normal: {:?}", q.normal);
            for uv in &q.uvs {
                assert!(
                    uv[0].is_finite()
                        && uv[1].is_finite()
                        && (0.0..=1.0).contains(&uv[0])
                        && (0.0..=1.0).contains(&uv[1]),
                    "UV out of [0,1]: {uv:?}"
                );
            }
        }
    }

    #[test]
    fn chest_lid_hinge_opens_from_0_to_90_degrees_accurately() {
        let closed = build_chest_mesh(ChestKind::Single, BlockFacing::South, 0.0);
        let opened = build_chest_mesh(ChestKind::Single, BlockFacing::South, 1.0);
        assert_eq!(closed.len(), 18);
        assert_eq!(opened.len(), 18);
        assert_valid_quads(&closed);
        assert_valid_quads(&opened);

        let max_y = |qs: &[BlockEntityQuad], part: BlockEntityPart| {
            qs.iter()
                .filter(|q| q.part == part)
                .flat_map(|q| q.positions.iter().map(|p| p[1]))
                .fold(f32::NEG_INFINITY, f32::max)
        };
        // Closed lid top is 14/16 = 0.875; fully open (90 deg around hinge y=9/16) lifts front edge (dz=14px) to (9+14)/16 = 1.4375
        assert!((max_y(&closed, BlockEntityPart::ChestLid) - 14.0 / 16.0).abs() < 1e-4);
        assert!((max_y(&opened, BlockEntityPart::ChestLid) - 23.0 / 16.0).abs() < 1e-4);
    }

    #[test]
    fn bed_generates_valid_2_block_bounds_across_all_4_facings() {
        for facing in [
            BlockFacing::North,
            BlockFacing::East,
            BlockFacing::South,
            BlockFacing::West,
        ] {
            let bed = build_bed_mesh(facing);
            assert_valid_quads(&bed);
            let min_x = bed.iter().flat_map(|q| q.positions.iter().map(|p| p[0])).fold(f32::INFINITY, f32::min);
            let max_x = bed.iter().flat_map(|q| q.positions.iter().map(|p| p[0])).fold(f32::NEG_INFINITY, f32::max);
            let min_z = bed.iter().flat_map(|q| q.positions.iter().map(|p| p[2])).fold(f32::INFINITY, f32::min);
            let max_z = bed.iter().flat_map(|q| q.positions.iter().map(|p| p[2])).fold(f32::NEG_INFINITY, f32::max);
            match facing {
                BlockFacing::South => assert!((max_z - 2.0).abs() < 1e-4 && (max_x - 1.0).abs() < 1e-4),
                BlockFacing::North => assert!((min_z + 1.0).abs() < 1e-4 && (max_x - 1.0).abs() < 1e-4),
                BlockFacing::East => assert!((max_x - 2.0).abs() < 1e-4 && (max_z - 1.0).abs() < 1e-4),
                BlockFacing::West => assert!((min_x + 1.0).abs() < 1e-4 && (max_z - 1.0).abs() < 1e-4),
            }
        }
    }

    #[test]
    fn sign_enchanting_book_shulker_and_campfire_are_finite_and_in_uv_range() {
        for kind in [
            SignKind::Standing,
            SignKind::Wall,
            SignKind::CeilingHanging,
            SignKind::WallHanging,
        ] {
            assert_valid_quads(&build_sign_mesh(kind, 0.75));
        }

        let book_nan = build_enchanting_book_mesh(f32::NAN, f32::INFINITY, 0.8);
        assert_valid_quads(&book_nan);

        let shulker_closed = build_shulker_box_mesh(BlockFacing::North, 0.0);
        let shulker_open = build_shulker_box_mesh(BlockFacing::North, 1.0);
        assert_valid_quads(&shulker_closed);
        assert_valid_quads(&shulker_open);
        let lid_top_closed = shulker_closed
            .iter()
            .filter(|q| q.part == BlockEntityPart::ShulkerLid)
            .flat_map(|q| q.positions.iter().map(|p| p[1]))
            .fold(f32::NEG_INFINITY, f32::max);
        let lid_top_open = shulker_open
            .iter()
            .filter(|q| q.part == BlockEntityPart::ShulkerLid)
            .flat_map(|q| q.positions.iter().map(|p| p[1]))
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((lid_top_closed - 1.0).abs() < 1e-4);
        assert!((lid_top_open - 1.5).abs() < 1e-4);

        let campfire = build_campfire_mesh(BlockFacing::East);
        assert_eq!(campfire.len(), 24);
        assert_valid_quads(&campfire);
    }
}
