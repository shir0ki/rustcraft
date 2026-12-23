//! Vanilla 1:1 3D extruded pixel item mesh generator (aligned with Mojang `ItemModelGenerator`)
//! and first-person / third-person display & animation transform helpers.
//!
//! Converts any power-of-two `W×H` RGBA8 item texture into a watertight 1-pixel-thick
//! 3D voxel mesh using greedy 2D face merging on front/back faces and 1D strip merging
//! on opaque-to-transparent boundary edges (zero internal faces, zero cracks).

use std::f32::consts::PI;

/// Minimum alpha value (`>= 128`) considered opaque during item extrusion.
pub const OPAQUE_ALPHA_THRESHOLD: u8 = 128;

/// Maximum supported texture dimension per axis for 3D item extrusion.
pub const MAX_ITEM_TEXTURE_DIM: u32 = 256;

/// Single textured quad in a 3D extruded item mesh (unit `[0.0, 1.0]` item space).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ItemMeshQuad {
    /// Four corners in counter-clockwise outward winding order.
    pub positions: [[f32; 3]; 4],
    /// Unit outward face normal.
    pub normal: [f32; 3],
    /// Normalized `[0.0, 1.0]` UV coordinates matching `positions`.
    pub uvs: [[f32; 2]; 4],
}

/// Vanilla item model display category.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ItemDisplayKind {
    /// Standard flat item (ingots, food, potions, dust).
    Generated,
    /// Diagonal tool/weapon grip (swords, pickaxes, axes, shovels, hoes, torches).
    Handheld,
    /// Full 3D block item held in hand.
    Block,
}

/// Rendering perspective for [`ItemDisplayTransform`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ItemViewContext {
    FirstPersonRight,
    FirstPersonLeft,
    ThirdPersonRight,
    ThirdPersonLeft,
    Gui,
    Ground,
}

/// Active first-person / third-person hand animation state.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ItemUseAction {
    None,
    /// Attack/interact swing progress in `[0.0, 1.0]`.
    Swing(f32),
    /// Shield/sword blocking blend in `[0.0, 1.0]`.
    Block(f32),
    /// Bow/crossbow pull charge in `[0.0, 1.0]`.
    BowDraw(f32),
    /// Eating/drinking oscillation progress in `[0.0, 1.0]`.
    Eat(f32),
}

/// Affine TRS display transform matching Vanilla `item/*.json` `display` blocks.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ItemDisplayTransform {
    /// Translation in block units.
    pub translation: [f32; 3],
    /// Euler XYZ rotation in degrees.
    pub rotation_deg: [f32; 3],
    /// Per-axis scale.
    pub scale: [f32; 3],
}

#[inline]
fn clean_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// Extrude a power-of-two `width × height` RGBA8 item texture into a greedy-merged
/// 3D voxel mesh of [`ItemMeshQuad`]s.
///
/// - Transparent textures produce an empty `Vec`.
/// - Non-power-of-two, zero, oversized (`> 256`), or mismatched-length buffers return `Err`.
pub fn extrude_item_texture_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<ItemMeshQuad>, String> {
    if width == 0 || height == 0 {
        return Err("item texture dimensions must be non-zero".to_owned());
    }
    if !width.is_power_of_two() || !height.is_power_of_two() {
        return Err(format!(
            "item texture dimensions {width}x{height} must be powers of two"
        ));
    }
    if width > MAX_ITEM_TEXTURE_DIM || height > MAX_ITEM_TEXTURE_DIM {
        return Err(format!(
            "item texture dimensions {width}x{height} exceed max {MAX_ITEM_TEXTURE_DIM}"
        ));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "item texture byte length overflow".to_owned())?;
    if rgba.len() != expected {
        return Err(format!(
            "expected {expected} RGBA bytes for {width}x{height} item texture, got {}",
            rgba.len()
        ));
    }

    let w = width as usize;
    let h = height as usize;
    let mut opaque = vec![false; w * h];
    let mut any_opaque = false;
    for i in 0..(w * h) {
        if rgba[i * 4 + 3] >= OPAQUE_ALPHA_THRESHOLD {
            opaque[i] = true;
            any_opaque = true;
        }
    }
    if !any_opaque {
        return Ok(Vec::new());
    }

    let wf = width as f32;
    let hf = height as f32;
    let thickness = 1.0 / (width.max(height) as f32);
    let z0 = 0.5 - thickness * 0.5;
    let z1 = 0.5 + thickness * 0.5;

    let is_opaque = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            false
        } else {
            opaque[y as usize * w + x as usize]
        }
    };

    let mut quads = Vec::new();

    // 1. Greedy 2D rectangle merging for Front (+Z) and Back (-Z) faces
    let mut visited = vec![false; w * h];
    for py in 0..h {
        for px in 0..w {
            let idx = py * w + px;
            if !opaque[idx] || visited[idx] {
                continue;
            }
            // Extend maximally right
            let mut x_end = px + 1;
            while x_end < w && opaque[py * w + x_end] && !visited[py * w + x_end] {
                x_end += 1;
            }
            // Extend maximally down while entire span [px, x_end) is opaque & unvisited
            let mut y_end = py + 1;
            'rows: while y_end < h {
                for x in px..x_end {
                    let ridx = y_end * w + x;
                    if !opaque[ridx] || visited[ridx] {
                        break 'rows;
                    }
                }
                y_end += 1;
            }
            for y in py..y_end {
                for x in px..x_end {
                    visited[y * w + x] = true;
                }
            }

            let fx0 = px as f32 / wf;
            let fx1 = x_end as f32 / wf;
            // Image py=0 is top (y=1.0), py=h is bottom (y=0.0)
            let fy_top = 1.0 - (py as f32 / hf);
            let fy_bot = 1.0 - (y_end as f32 / hf);
            let u0 = fx0;
            let u1 = fx1;
            let v_top = py as f32 / hf;
            let v_bot = y_end as f32 / hf;

            // Front (+Z): CCW outward
            quads.push(ItemMeshQuad {
                positions: [
                    [fx0, fy_bot, z1],
                    [fx1, fy_bot, z1],
                    [fx1, fy_top, z1],
                    [fx0, fy_top, z1],
                ],
                normal: [0.0, 0.0, 1.0],
                uvs: [[u0, v_bot], [u1, v_bot], [u1, v_top], [u0, v_top]],
            });
            // Back (-Z): CCW outward
            quads.push(ItemMeshQuad {
                positions: [
                    [fx1, fy_bot, z0],
                    [fx0, fy_bot, z0],
                    [fx0, fy_top, z0],
                    [fx1, fy_top, z0],
                ],
                normal: [0.0, 0.0, -1.0],
                uvs: [[u1, v_bot], [u0, v_bot], [u0, v_top], [u1, v_top]],
            });
        }
    }

    // 2. Greedy 1D strip merging for Up (+Y) and Down (-Y) boundary faces
    for py in 0..h {
        let fy_top = 1.0 - (py as f32 / hf);
        let fy_bot = 1.0 - ((py + 1) as f32 / hf);
        let v0 = py as f32 / hf;
        let v1 = (py + 1) as f32 / hf;

        // Up (+Y) edges: opaque at (px, py) and transparent at (px, py - 1)
        let mut px = 0;
        while px < w {
            if is_opaque(px as isize, py as isize) && !is_opaque(px as isize, py as isize - 1) {
                let start = px;
                while px < w
                    && is_opaque(px as isize, py as isize)
                    && !is_opaque(px as isize, py as isize - 1)
                {
                    px += 1;
                }
                let fx0 = start as f32 / wf;
                let fx1 = px as f32 / wf;
                quads.push(ItemMeshQuad {
                    positions: [
                        [fx0, fy_top, z1],
                        [fx1, fy_top, z1],
                        [fx1, fy_top, z0],
                        [fx0, fy_top, z0],
                    ],
                    normal: [0.0, 1.0, 0.0],
                    uvs: [[fx0, v0], [fx1, v0], [fx1, v1], [fx0, v1]],
                });
            } else {
                px += 1;
            }
        }

        // Down (-Y) edges: opaque at (px, py) and transparent at (px, py + 1)
        let mut px = 0;
        while px < w {
            if is_opaque(px as isize, py as isize) && !is_opaque(px as isize, py as isize + 1) {
                let start = px;
                while px < w
                    && is_opaque(px as isize, py as isize)
                    && !is_opaque(px as isize, py as isize + 1)
                {
                    px += 1;
                }
                let fx0 = start as f32 / wf;
                let fx1 = px as f32 / wf;
                quads.push(ItemMeshQuad {
                    positions: [
                        [fx0, fy_bot, z0],
                        [fx1, fy_bot, z0],
                        [fx1, fy_bot, z1],
                        [fx0, fy_bot, z1],
                    ],
                    normal: [0.0, -1.0, 0.0],
                    uvs: [[fx0, v1], [fx1, v1], [fx1, v0], [fx0, v0]],
                });
            } else {
                px += 1;
            }
        }
    }

    // 3. Greedy 1D strip merging for Left (-X) and Right (+X) boundary faces
    for px in 0..w {
        let fx_left = px as f32 / wf;
        let fx_right = (px + 1) as f32 / wf;
        let u0 = fx_left;
        let u1 = fx_right;

        // Left (-X) edges: opaque at (px, py) and transparent at (px - 1, py)
        let mut py = 0;
        while py < h {
            if is_opaque(px as isize, py as isize) && !is_opaque(px as isize - 1, py as isize) {
                let start = py;
                while py < h
                    && is_opaque(px as isize, py as isize)
                    && !is_opaque(px as isize - 1, py as isize)
                {
                    py += 1;
                }
                let fy_top = 1.0 - (start as f32 / hf);
                let fy_bot = 1.0 - (py as f32 / hf);
                let v_top = start as f32 / hf;
                let v_bot = py as f32 / hf;
                quads.push(ItemMeshQuad {
                    positions: [
                        [fx_left, fy_bot, z0],
                        [fx_left, fy_bot, z1],
                        [fx_left, fy_top, z1],
                        [fx_left, fy_top, z0],
                    ],
                    normal: [-1.0, 0.0, 0.0],
                    uvs: [[u0, v_bot], [u1, v_bot], [u1, v_top], [u0, v_top]],
                });
            } else {
                py += 1;
            }
        }

        // Right (+X) edges: opaque at (px, py) and transparent at (px + 1, py)
        let mut py = 0;
        while py < h {
            if is_opaque(px as isize, py as isize) && !is_opaque(px as isize + 1, py as isize) {
                let start = py;
                while py < h
                    && is_opaque(px as isize, py as isize)
                    && !is_opaque(px as isize + 1, py as isize)
                {
                    py += 1;
                }
                let fy_top = 1.0 - (start as f32 / hf);
                let fy_bot = 1.0 - (py as f32 / hf);
                let v_top = start as f32 / hf;
                let v_bot = py as f32 / hf;
                quads.push(ItemMeshQuad {
                    positions: [
                        [fx_right, fy_bot, z1],
                        [fx_right, fy_bot, z0],
                        [fx_right, fy_top, z0],
                        [fx_right, fy_top, z1],
                    ],
                    normal: [1.0, 0.0, 0.0],
                    uvs: [[u0, v_bot], [u1, v_bot], [u1, v_top], [u0, v_top]],
                });
            } else {
                py += 1;
            }
        }
    }

    Ok(quads)
}

/// Compute the Vanilla display transform (TRS) for an item kind, view context, and use animation.
pub fn compute_item_display_transform(
    kind: ItemDisplayKind,
    view: ItemViewContext,
    action: ItemUseAction,
) -> ItemDisplayTransform {
    let mut t = match (kind, view) {
        (ItemDisplayKind::Generated, ItemViewContext::FirstPersonRight) => ItemDisplayTransform {
            translation: [0.070, 0.200, 0.070],
            rotation_deg: [0.0, -90.0, 25.0],
            scale: [0.68, 0.68, 0.68],
        },
        (ItemDisplayKind::Generated, ItemViewContext::FirstPersonLeft) => ItemDisplayTransform {
            translation: [-0.070, 0.200, 0.070],
            rotation_deg: [0.0, 90.0, -25.0],
            scale: [0.68, 0.68, 0.68],
        },
        (ItemDisplayKind::Generated, ItemViewContext::ThirdPersonRight) => ItemDisplayTransform {
            translation: [0.0, 0.1875, 0.0625],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [0.55, 0.55, 0.55],
        },
        (ItemDisplayKind::Generated, ItemViewContext::ThirdPersonLeft) => ItemDisplayTransform {
            translation: [0.0, 0.1875, 0.0625],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [0.55, 0.55, 0.55],
        },
        (ItemDisplayKind::Handheld, ItemViewContext::FirstPersonRight) => ItemDisplayTransform {
            translation: [0.070, 0.200, 0.070],
            rotation_deg: [0.0, -90.0, 25.0],
            scale: [0.68, 0.68, 0.68],
        },
        (ItemDisplayKind::Handheld, ItemViewContext::FirstPersonLeft) => ItemDisplayTransform {
            translation: [-0.070, 0.200, 0.070],
            rotation_deg: [0.0, 90.0, -25.0],
            scale: [0.68, 0.68, 0.68],
        },
        (ItemDisplayKind::Handheld, ItemViewContext::ThirdPersonRight) => ItemDisplayTransform {
            translation: [0.0, 0.25, 0.03125],
            rotation_deg: [0.0, -90.0, 55.0],
            scale: [0.85, 0.85, 0.85],
        },
        (ItemDisplayKind::Handheld, ItemViewContext::ThirdPersonLeft) => ItemDisplayTransform {
            translation: [0.0, 0.25, 0.03125],
            rotation_deg: [0.0, 90.0, -55.0],
            scale: [0.85, 0.85, 0.85],
        },
        (ItemDisplayKind::Block, ItemViewContext::FirstPersonRight) => ItemDisplayTransform {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 45.0, 0.0],
            scale: [0.40, 0.40, 0.40],
        },
        (ItemDisplayKind::Block, ItemViewContext::FirstPersonLeft) => ItemDisplayTransform {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 225.0, 0.0],
            scale: [0.40, 0.40, 0.40],
        },
        (ItemDisplayKind::Block, ItemViewContext::ThirdPersonRight | ItemViewContext::ThirdPersonLeft) => {
            ItemDisplayTransform {
                translation: [0.0, 0.15625, 0.0],
                rotation_deg: [75.0, 45.0, 0.0],
                scale: [0.375, 0.375, 0.375],
            }
        }
        (ItemDisplayKind::Block, ItemViewContext::Gui) => ItemDisplayTransform {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [30.0, 225.0, 0.0],
            scale: [0.625, 0.625, 0.625],
        },
        (_, ItemViewContext::Gui) => ItemDisplayTransform {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
        },
        (_, ItemViewContext::Ground) => ItemDisplayTransform {
            translation: [0.0, 0.125, 0.0],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [0.5, 0.5, 0.5],
        },
    };

    let side_sign = match view {
        ItemViewContext::FirstPersonLeft | ItemViewContext::ThirdPersonLeft => -1.0,
        _ => 1.0,
    };

    match action {
        ItemUseAction::None => {}
        ItemUseAction::Swing(raw_p) => {
            let p = clean_f32(raw_p).clamp(0.0, 1.0);
            let s1 = (p * p * PI).sin();
            let s2 = (p.sqrt() * PI).sin();
            t.translation[0] -= side_sign * 0.4 * s2;
            t.translation[1] += 0.2 * (p.sqrt() * PI * 2.0).sin();
            t.translation[2] -= 0.2 * (p * PI).sin();
            t.rotation_deg[0] -= s2 * 80.0;
            t.rotation_deg[1] += side_sign * (-20.0 * s1);
            t.rotation_deg[2] += side_sign * (-20.0 * s2);
        }
        ItemUseAction::Block(raw_p) => {
            let p = clean_f32(raw_p).clamp(0.0, 1.0);
            t.translation[0] -= side_sign * 0.12 * p;
            t.translation[1] += 0.06 * p;
            t.rotation_deg[0] -= 35.0 * p;
            t.rotation_deg[1] += side_sign * 40.0 * p;
            t.rotation_deg[2] += side_sign * 20.0 * p;
        }
        ItemUseAction::BowDraw(raw_p) => {
            let p = clean_f32(raw_p).clamp(0.0, 1.0);
            t.translation[2] += 0.12 * p;
            t.rotation_deg[0] -= 12.0 * p;
            t.scale[2] *= 1.0 + 0.10 * p;
        }
        ItemUseAction::Eat(raw_p) => {
            let p = clean_f32(raw_p).clamp(0.0, 1.0);
            let bob = (p * PI * 6.0).sin().abs() * 0.06;
            t.translation[0] -= side_sign * 0.18;
            t.translation[1] += 0.10 + bob;
            t.rotation_deg[0] += 15.0 + bob * 120.0;
            t.rotation_deg[1] += side_sign * 30.0;
        }
    }

    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn set_px(buf: &mut [u8], w: usize, x: usize, y: usize, a: u8) {
        let i = (y * w + x) * 4;
        buf[i] = 255;
        buf[i + 1] = 200;
        buf[i + 2] = 100;
        buf[i + 3] = a;
    }

    #[test]
    fn transparent_texture_emits_zero_quads_and_invalid_dims_error() {
        let empty = vec![0u8; 16 * 16 * 4];
        assert!(extrude_item_texture_rgba(16, 16, &empty).unwrap().is_empty());

        assert!(extrude_item_texture_rgba(0, 16, &[]).is_err());
        assert!(extrude_item_texture_rgba(12, 16, &[0u8; 12 * 16 * 4]).is_err());
        assert!(extrude_item_texture_rgba(16, 16, &[0u8; 10]).is_err());
    }

    #[test]
    fn single_pixel_emits_exact_6_watertight_quads_with_outward_winding() {
        let mut buf = vec![0u8; 16 * 16 * 4];
        set_px(&mut buf, 16, 5, 7, 255);
        let quads = extrude_item_texture_rgba(16, 16, &buf).unwrap();
        assert_eq!(quads.len(), 6);
        for q in &quads {
            let c = cross(sub(q.positions[1], q.positions[0]), sub(q.positions[2], q.positions[0]));
            assert!(dot(c, q.normal) > 0.0, "winding mismatch for normal {:?}", q.normal);
            for uv in &q.uvs {
                assert!((0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]));
            }
        }
    }

    #[test]
    fn solid_2x2_block_greedily_merges_to_6_quads_and_l_shape_has_exact_edges() {
        // 2x2 solid block inside 4x4 texture -> 1 front + 1 back + 4 merged side strips = 6 quads
        let mut solid = vec![0u8; 4 * 4 * 4];
        for y in 1..=2 {
            for x in 1..=2 {
                set_px(&mut solid, 4, x, y, 255);
            }
        }
        let solid_quads = extrude_item_texture_rgba(4, 4, &solid).unwrap();
        assert_eq!(solid_quads.len(), 6);

        // L-shape: (1,1), (1,2), (2,2) inside 4x4 texture
        // Front/Back greedy rects: 2 rects * 2 sides = 4 quads
        // Side edges:
        //   +Y: (1,1) [1 strip] + (2,2) [1 strip] = 2
        //   -Y: (1,2)..(2,2) [1 merged strip] = 1
        //   -X: (1,1)..(1,2) [1 merged strip] = 1
        //   +X: (1,1) [1 strip] + (2,2) [1 strip] = 2
        // Total = 4 + 6 = 10 quads
        let mut l_buf = vec![0u8; 4 * 4 * 4];
        set_px(&mut l_buf, 4, 1, 1, 255);
        set_px(&mut l_buf, 4, 1, 2, 255);
        set_px(&mut l_buf, 4, 2, 2, 255);
        let l_quads = extrude_item_texture_rgba(4, 4, &l_buf).unwrap();
        assert_eq!(l_quads.len(), 10);

        let count_normal = |n: [f32; 3]| l_quads.iter().filter(|q| q.normal == n).count();
        assert_eq!(count_normal([0.0, 0.0, 1.0]), 2);
        assert_eq!(count_normal([0.0, 0.0, -1.0]), 2);
        assert_eq!(count_normal([0.0, 1.0, 0.0]), 2);
        assert_eq!(count_normal([0.0, -1.0, 0.0]), 1);
        assert_eq!(count_normal([-1.0, 0.0, 0.0]), 1);
        assert_eq!(count_normal([1.0, 0.0, 0.0]), 2);
    }

    #[test]
    fn display_transforms_produce_finite_trs_for_all_actions() {
        for kind in [ItemDisplayKind::Generated, ItemDisplayKind::Handheld, ItemDisplayKind::Block] {
            for action in [
                ItemUseAction::None,
                ItemUseAction::Swing(0.5),
                ItemUseAction::Block(1.0),
                ItemUseAction::BowDraw(0.75),
                ItemUseAction::Eat(0.3),
                ItemUseAction::Swing(f32::NAN),
            ] {
                let tr = compute_item_display_transform(kind, ItemViewContext::FirstPersonRight, action);
                assert!(tr.translation.iter().all(|v| v.is_finite()));
                assert!(tr.rotation_deg.iter().all(|v| v.is_finite()));
                assert!(tr.scale.iter().all(|v| v.is_finite() && *v > 0.0));
            }
        }
    }
}
