//! Pure-CPU 2D HUD, isometric block icon, 9-slice GUI sprite, touch overlay, and wireframe geometry builders.

use rc_mesh::PackedVertex;
use rc_world::SectionPos;

use super::types::{
    DrawIndexedIndirect, GpuPackedVertex, GpuSectionInstance, HotbarIcon, HudTexVertex, HudVertex,
    LineVertex, OffhandRenderInfo,
};

pub(super) fn append_voxel_outline_lines(
    out: &mut Vec<LineVertex>,
    blk: [i32; 3],
    boxes: &[[f32; 6]],
) {
    let eps = 0.0025;
    let start_idx = out.len();
    for aabb in boxes {
        let segs = build_box_lines(
            blk[0] as f32 + aabb[0] - eps,
            blk[1] as f32 + aabb[1] - eps,
            blk[2] as f32 + aabb[2] - eps,
            blk[0] as f32 + aabb[3] + eps,
            blk[1] as f32 + aabb[4] + eps,
            blk[2] as f32 + aabb[5] + eps,
        );
        for pair in segs.chunks_exact(2) {
            let a = pair[0].pos;
            let b = pair[1].pos;
            // Deduplicate identical edges shared by adjacent sub-boxes in multi-box VoxelShapes
            let dup = out[start_idx..].chunks_exact(2).any(|prev| {
                let p0 = prev[0].pos;
                let p1 = prev[1].pos;
                let eq = |u: [f32; 3], v: [f32; 3]| {
                    (u[0] - v[0]).abs() < 1e-4
                        && (u[1] - v[1]).abs() < 1e-4
                        && (u[2] - v[2]).abs() < 1e-4
                };
                (eq(p0, a) && eq(p1, b)) || (eq(p0, b) && eq(p1, a))
            });
            if !dup {
                out.push(pair[0]);
                out.push(pair[1]);
            }
        }
    }
}

pub(super) fn build_box_lines(
    x0: f32,
    y0: f32,
    z0: f32,
    x1: f32,
    y1: f32,
    z1: f32,
) -> [LineVertex; 24] {
    let v = |x, y, z| LineVertex {
        pos: [x, y, z],
        color: [0.0, 0.0, 0.0, 0.58],
    };
    [
        v(x0, y0, z0),
        v(x1, y0, z0),
        v(x1, y0, z0),
        v(x1, y0, z1),
        v(x1, y0, z1),
        v(x0, y0, z1),
        v(x0, y0, z1),
        v(x0, y0, z0),
        v(x0, y1, z0),
        v(x1, y1, z0),
        v(x1, y1, z0),
        v(x1, y1, z1),
        v(x1, y1, z1),
        v(x0, y1, z1),
        v(x0, y1, z1),
        v(x0, y1, z0),
        v(x0, y0, z0),
        v(x0, y1, z0),
        v(x1, y0, z0),
        v(x1, y1, z0),
        v(x1, y0, z1),
        v(x1, y1, z1),
        v(x0, y0, z1),
        v(x0, y1, z1),
    ]
}

pub(super) fn push_rect(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: [f32; 4],
) {
    let v = |x, y| HudVertex {
        pos: [x, y],
        color,
        uv: [-1.0, -1.0],
    };
    out.extend_from_slice(&[
        v(x0, y0),
        v(x1, y0),
        v(x1, y1),
        v(x0, y0),
        v(x1, y1),
        v(x0, y1),
    ]);
}

pub(crate) fn push_tex_rect(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    tile_idx: u32,
    tint: [f32; 3],
) {
    let t = [tint[0], tint[1], tint[2], 1.0];
    let v = |x, y, u, vv| HudTexVertex {
        pos: [x, y],
        uv: [u, vv],
        tile_idx,
        _pad: 0,
        tint: t,
    };
    out.extend_from_slice(&[
        v(x0, y0, 0.0, 1.0),
        v(x1, y0, 1.0, 1.0),
        v(x1, y1, 1.0, 0.0),
        v(x0, y0, 0.0, 1.0),
        v(x1, y1, 1.0, 0.0),
        v(x0, y1, 0.0, 0.0),
    ]);
}

/// Renders a full Minecraft block as a 1:1 Vanilla 3D isometric voxel cube
/// (Top face lit 1.00, Left face shaded 0.80, Right face shaded 0.60) using 3
/// textured parallelogram quads (18 vertices) in `HudTexVertex`.
pub fn push_tex_rect_uv(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    tile_idx: u32,
    tint: [f32; 3],
) {
    let t = [tint[0], tint[1], tint[2], 1.0];
    let v = |x, y, u, vv| HudTexVertex {
        pos: [x, y],
        uv: [u, vv],
        tile_idx,
        _pad: 0,
        tint: t,
    };
    out.extend_from_slice(&[
        v(x0, y0, u0, v1),
        v(x1, y0, u1, v1),
        v(x1, y1, u1, v0),
        v(x0, y0, u0, v1),
        v(x1, y1, u1, v0),
        v(x0, y1, u0, v0),
    ]);
}

/// Renders a multi-tile official GUI sprite (e.g. `hotbar.png` 182x22, `hotbar_selection.png` 24x23)
/// sliced into 16x16 tiles inside `VanillaAtlas`, clipped horizontally to `0.0..clip_frac_x`.
pub fn push_tiled_gui_sprite_clipped_x(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    sprite: &crate::assets::TiledGuiSprite,
    clip_frac_x: f32,
    tint: [f32; 3],
) {
    let frac = clip_frac_x.clamp(0.0, 1.0);
    if frac <= 0.0005 || sprite.width == 0 || sprite.height == 0 {
        return;
    }
    let total_w = sprite.width as f32;
    let total_h = sprite.height as f32;
    let clip_px_x = total_w * frac;
    let dx = (x1 - x0) / total_w;
    let dy = (y1 - y0) / total_h;
    let ts = crate::assets::TILE_SIZE as f32;

    for tr in 0..sprite.rows {
        let py0_src = (tr * crate::assets::TILE_SIZE) as f32;
        let py1_src = (py0_src + ts).min(total_h);
        let tile_h = py1_src - py0_src;
        if tile_h <= 0.0 {
            continue;
        }
        // In NDC, y1 is TOP (py0_src = 0), y0 is BOTTOM (py1_src = total_h)
        let qy1 = y1 - py0_src * dy;
        let qy0 = y1 - py1_src * dy;
        let v0 = 0.0;
        let v1 = tile_h / ts;

        for tc in 0..sprite.cols {
            let px0_src = (tc * crate::assets::TILE_SIZE) as f32;
            if px0_src >= clip_px_x {
                break;
            }
            let px1_src = (px0_src + ts).min(total_w).min(clip_px_x);
            let tile_w = px1_src - px0_src;
            if tile_w <= 0.0 {
                continue;
            }
            let qx0 = x0 + px0_src * dx;
            let qx1 = x0 + px1_src * dx;
            let u0 = 0.0;
            let u1 = tile_w / ts;
            let tile_idx = sprite.tiles[(tr * sprite.cols + tc) as usize];
            push_tex_rect_uv(out, qx0, qy0, qx1, qy1, u0, v0, u1, v1, tile_idx, tint);
        }
    }
}

pub fn push_tiled_gui_sprite(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    sprite: &crate::assets::TiledGuiSprite,
    tint: [f32; 3],
) {
    push_tiled_gui_sprite_clipped_x(out, x0, y0, x1, y1, sprite, 1.0, tint);
}

/// Renders an official Minecraft 26.4.1 GUI button (`widget/button*.png`, 200x20) using true
/// horizontal 3-part 9-slice scaling: unstretched 3px left cap + clipped center body + unstretched
/// 3px right cap, so 20px icon buttons, 98px half-buttons, 150px option buttons, and 200px full
/// buttons all preserve razor-sharp Vanilla pixel borders without distortion.
pub fn push_official_button_9slice(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    sprite: &crate::assets::TiledGuiSprite,
    px: f32,
    tint: [f32; 3],
) {
    if sprite.width < 8 || sprite.height == 0 || x1 <= x0 || y1 <= y0 {
        return;
    }
    let total_w = sprite.width as f32;
    let total_h = sprite.height as f32;
    let ts = crate::assets::TILE_SIZE as f32;
    let dst_w = x1 - x0;
    let cap_px = 3.0_f32;
    let cap_ndc = (cap_px * px).min(dst_w * 0.45);
    let dy = (y1 - y0) / total_h;

    // Helper: draw a horizontal source slice [src_x0..src_x1] mapped to [dst_x0..dst_x1]
    let mut emit_slice = |src_x0: f32, src_x1: f32, dst_x0: f32, dst_x1: f32| {
        if src_x1 <= src_x0 + 0.001 || dst_x1 <= dst_x0 + 0.0001 {
            return;
        }
        let scale_x = (dst_x1 - dst_x0) / (src_x1 - src_x0);
        for tr in 0..sprite.rows {
            let py0_src = (tr * crate::assets::TILE_SIZE) as f32;
            let py1_src = (py0_src + ts).min(total_h);
            let tile_h = py1_src - py0_src;
            if tile_h <= 0.0 {
                continue;
            }
            let qy1 = y1 - py0_src * dy;
            let qy0 = y1 - py1_src * dy;
            let v0 = 0.0;
            let v1 = tile_h / ts;

            for tc in 0..sprite.cols {
                let tx0 = (tc * crate::assets::TILE_SIZE) as f32;
                let tx1 = (tx0 + ts).min(total_w);
                let sx0 = src_x0.max(tx0);
                let sx1 = src_x1.min(tx1);
                if sx1 <= sx0 {
                    continue;
                }
                let qx0 = dst_x0 + (sx0 - src_x0) * scale_x;
                let qx1 = dst_x0 + (sx1 - src_x0) * scale_x;
                let u0 = (sx0 - tx0) / ts;
                let u1 = (sx1 - tx0) / ts;
                let tile_idx = sprite.tiles[(tr * sprite.cols + tc) as usize];
                push_tex_rect_uv(out, qx0, qy0, qx1, qy1, u0, v0, u1, v1, tile_idx, tint);
            }
        }
    };

    // 1. Left 3px cap (src 0..3)
    emit_slice(0.0, cap_px, x0, x0 + cap_ndc);
    // 2. Center body (src 3..(3 + inner_src_w) mapped to [x0+cap_ndc .. x1-cap_ndc])
    let mid_dst_w = (dst_w - 2.0 * cap_ndc).max(0.0);
    let inner_src_avail = (total_w - 2.0 * cap_px).max(1.0);
    let mid_src_w = (mid_dst_w / px.max(1e-5)).clamp(1.0, inner_src_avail);
    emit_slice(cap_px, cap_px + mid_src_w, x0 + cap_ndc, x1 - cap_ndc);
    // 3. Right 3px cap (src (total_w - 3)..total_w)
    emit_slice(total_w - cap_px, total_w, x1 - cap_ndc, x1);
}

pub fn push_isometric_block_icon(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    faces: crate::inventory::BlockIconFaces,
    enchant_flag: u32,
) {
    if let Some([u0, v0, u1, v1]) = faces.gui_icon_uv {
        let tile_idx = 0x4000_0000 | enchant_flag;
        push_tex_rect_uv(
            out,
            x0,
            y0,
            x1,
            y1,
            u0,
            v0,
            u1,
            v1,
            tile_idx,
            [1.0, 1.0, 1.0],
        );
        return;
    }
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let rx = (x1 - x0) * 0.433;
    let ry = (y1 - y0) * 0.49;
    let hr = faces.height_ratio.clamp(0.25, 1.0);
    // Exact symmetric 30° orthographic isometric cube (or partial-height slab / enchanting table)
    let bot_y = cy - ry;
    let top_y = bot_y + ry * hr; // front-center height above bot_front
    let side_h = ry * hr;

    let bot_front = [cx, bot_y];
    let bot_left = [cx - rx, bot_y + 0.5 * ry];
    let bot_right = [cx + rx, bot_y + 0.5 * ry];
    let center = [cx, top_y];
    let top_left = [cx - rx, bot_y + 0.5 * ry + side_h];
    let top_right = [cx + rx, bot_y + 0.5 * ry + side_h];
    let top_back = [cx, bot_y + ry + side_h];

    let push_quad = |out: &mut Vec<HudTexVertex>,
                     p_tl: [f32; 2],
                     p_tr: [f32; 2],
                     p_br: [f32; 2],
                     p_bl: [f32; 2],
                     tile_idx: u32,
                     tint: [f32; 3],
                     v_top: f32| {
        let t = [tint[0], tint[1], tint[2], 1.0];
        let v = |p: [f32; 2], u: f32, vv: f32| HudTexVertex {
            pos: p,
            uv: [u, vv],
            tile_idx,
            _pad: 0,
            tint: t,
        };
        out.extend_from_slice(&[
            v(p_bl, 0.0, 1.0),
            v(p_br, 1.0, 1.0),
            v(p_tr, 1.0, v_top),
            v(p_bl, 0.0, 1.0),
            v(p_tr, 1.0, v_top),
            v(p_tl, 0.0, v_top),
        ]);
    };

    let side_v_top = (1.0 - hr).clamp(0.0, 0.75);

    // 1. Top face (brightest: 1.00)
    push_quad(
        out,
        top_back,
        top_right,
        center,
        top_left,
        faces.top_tile | enchant_flag,
        faces.top_tint,
        0.0,
    );
    // 2. Front-Left face (medium shading: 0.80)
    let left_tint = [
        faces.side_tint[0] * 0.80,
        faces.side_tint[1] * 0.80,
        faces.side_tint[2] * 0.80,
    ];
    push_quad(
        out,
        top_left,
        center,
        bot_front,
        bot_left,
        faces.left_tile | enchant_flag,
        left_tint,
        side_v_top,
    );
    // 3. Front-Right face (shadow side: 0.60)
    let right_tint = [
        faces.side_tint[0] * 0.60,
        faces.side_tint[1] * 0.60,
        faces.side_tint[2] * 0.60,
    ];
    push_quad(
        out,
        center,
        top_right,
        bot_right,
        bot_front,
        faces.right_tile | enchant_flag,
        right_tint,
        side_v_top,
    );
}

/// Renders any inventory item: 3D isometric voxel cube for full blocks,
/// or crisp 2D sprite for tools, food, torches, flowers, and materials.
pub fn push_inventory_item_icon(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    inv: &crate::inventory::PlayerInventory,
    catalog_idx: usize,
    enchanted: bool,
) {
    push_inventory_item_icon_with_components(
        out,
        x0,
        y0,
        x1,
        y1,
        inv,
        catalog_idx,
        None,
        enchanted,
    );
}

/// W65: Render an `ItemStack` with full component-aware two-layer (`layer0` + `layer1`) tinting
/// for potions, tipped arrows, dyed leather armor, and firework stars.
pub fn push_inventory_stack_icon(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    inv: &crate::inventory::PlayerInventory,
    stack: &crate::inventory::ItemStack,
    enchanted: bool,
) {
    push_inventory_item_icon_with_components(
        out,
        x0,
        y0,
        x1,
        y1,
        inv,
        stack.catalog_idx,
        stack.components.as_ref(),
        enchanted,
    );
}

fn push_inventory_item_icon_with_components(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    inv: &crate::inventory::PlayerInventory,
    catalog_idx: usize,
    components: Option<&rc_proto::item_components::ItemDisplayComponents>,
    enchanted: bool,
) {
    let enchant_flag = if enchanted { 0x8000_0000 } else { 0 };
    if let Some(faces) = inv.block_icon_faces(catalog_idx) {
        push_isometric_block_icon(out, x0, y0, x1, y1, faces, enchant_flag);
    } else {
        let layers = inv.item_icon_layers(catalog_idx, components);
        push_tex_rect(
            out,
            x0,
            y0,
            x1,
            y1,
            layers.layer0_tile | enchant_flag,
            layers.layer0_tint,
        );
        if let Some((l1_tile, l1_tint)) = layers.layer1 {
            push_tex_rect(out, x0, y0, x1, y1, l1_tile | enchant_flag, l1_tint);
        }
    }
}

pub(super) fn append_hud_geometry(
    xhair_out: &mut Vec<HudVertex>,
    out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    aspect: f32,
    selected_slot: usize,
    hotbar_icons: &[HotbarIcon],
    offhand_hud: Option<OffhandRenderInfo>,
    show_crosshair: bool,
    theme: crate::ui::theme::UiTheme,
) {
    let safe_aspect = aspect.max(0.5);

    if show_crosshair {
        let gp = crate::ui::theme::vanilla_gui_px();
        let px = gp / safe_aspect;
        let py = gp;
        // Classic 9x9 Vanilla inverted crosshair (OneMinusDst / OneMinusSrc blend)
        let white = [1.0, 1.0, 1.0, 1.0];
        push_rect(xhair_out, -4.5 * px, -0.5 * py, 4.5 * px, 0.5 * py, white);
        push_rect(xhair_out, -0.5 * px, -4.5 * py, 0.5 * px, 4.5 * py, white);
    }

    if theme == crate::ui::theme::UiTheme::Java {
        // Exact 1:1 Vanilla Java 182×22 hotbar item icon placement (background is drawn by `push_mc_hotbar`)
        let gp = crate::ui::theme::vanilla_gui_px();
        let px = gp / safe_aspect;
        let py = gp;
        let bar_x0 = -(182.0 * px) * 0.5;
        let bar_y0 = -1.0 + 1.0 * py;
        let slot_step = 20.0 * px;

        for (i, icon) in hotbar_icons.iter().enumerate().take(9) {
            if !icon.occupied {
                continue;
            }
            let pop = icon.pop_scale.max(0.0);
            let lift_y = 2.0 * py * pop;
            let extra = 1.5 * pop;
            // Exact 16×16 GUI-pixel icon centered inside each 20×20 slot (+3px from bar edge)
            let ix0 = bar_x0 + 3.0 * px + i as f32 * slot_step - extra * px;
            let iy0 = bar_y0 + 3.0 * py + lift_y - extra * py * 0.5;
            let ix1 = ix0 + (16.0 + extra * 2.0) * px;
            let iy1 = iy0 + (16.0 + extra * 2.0) * py;
            let enchant_flag = if icon.enchanted { 0x8000_0000 } else { 0 };
            if let Some(faces) = icon.block_faces {
                push_isometric_block_icon(tex_out, ix0, iy0, ix1, iy1, faces, enchant_flag);
            } else {
                push_tex_rect(
                    tex_out,
                    ix0,
                    iy0,
                    ix1,
                    iy1,
                    icon.tile_idx | enchant_flag,
                    icon.tint,
                );
                if let Some((ov_tile, ov_tint)) = icon.overlay_tile {
                    push_tex_rect(tex_out, ix0, iy0, ix1, iy1, ov_tile | enchant_flag, ov_tint);
                }
            }
        }

        // Java off-hand slot 16×16 icon (sits left of hotbar with 7px gap)
        if let Some(oh) = offhand_hud {
            let ox1 = bar_x0 - 7.0 * px;
            let ox0 = ox1 - 22.0 * px;
            let packed_tile = oh.tile_idx | if oh.enchanted { 0x8000_0000 } else { 0 };
            push_tex_rect(
                tex_out,
                ox0 + 3.0 * px,
                bar_y0 + 3.0 * py,
                ox0 + 19.0 * px,
                bar_y0 + 19.0 * py,
                packed_tile,
                oh.tint,
            );
        }

        return;
    }

    let n = hotbar_icons.len().max(1);
    let slot_h = 0.095;
    let slot_w = slot_h / safe_aspect;
    let gap = slot_w * 0.14;
    let total_w = n as f32 * slot_w + (n - 1) as f32 * gap;
    let start_x = -total_w * 0.5;
    let base_y = -0.92;

    let pad_x = gap * 0.8;
    let pad_y = slot_h * 0.14;
    push_rect(
        out,
        start_x - pad_x,
        base_y - pad_y,
        start_x + total_w + pad_x,
        base_y + slot_h + pad_y,
        [0.08, 0.09, 0.11, 0.72],
    );

    for (i, icon) in hotbar_icons.iter().enumerate() {
        let sx = start_x + i as f32 * (slot_w + gap);
        let border_col = if i == selected_slot {
            [1.0, 1.0, 1.0, 0.98]
        } else {
            [0.32, 0.34, 0.39, 0.70]
        };
        let b = if i == selected_slot { 0.008 } else { 0.003 };
        let bx = b / safe_aspect;
        push_rect(
            out,
            sx - bx,
            base_y - b,
            sx + slot_w + bx,
            base_y + slot_h + b,
            border_col,
        );
        push_rect(
            out,
            sx,
            base_y,
            sx + slot_w,
            base_y + slot_h,
            [0.16, 0.18, 0.21, 0.88],
        );
        if icon.occupied {
            let pop = icon.pop_scale.max(0.0);
            let lift_y = slot_h * 0.22 * pop;
            let extra_h = slot_h * 0.18 * pop;
            let extra_w = extra_h / safe_aspect;
            let inset_y = slot_h * 0.10;
            let inset_x = inset_y / safe_aspect;
            let enchant_flag = if icon.enchanted { 0x8000_0000 } else { 0 };
            let ix0 = sx + inset_x - extra_w * 0.5;
            let iy0 = base_y + inset_y + lift_y - extra_h * 0.25;
            let ix1 = sx + slot_w - inset_x + extra_w * 0.5;
            let iy1 = base_y + slot_h - inset_y + lift_y + extra_h * 0.75;
            if let Some(faces) = icon.block_faces {
                push_isometric_block_icon(tex_out, ix0, iy0, ix1, iy1, faces, enchant_flag);
            } else {
                push_tex_rect(
                    tex_out,
                    ix0,
                    iy0,
                    ix1,
                    iy1,
                    icon.tile_idx | enchant_flag,
                    icon.tint,
                );
                if let Some((ov_tile, ov_tint)) = icon.overlay_tile {
                    push_tex_rect(tex_out, ix0, iy0, ix1, iy1, ov_tile | enchant_flag, ov_tint);
                }
            }
        }
    }
}

pub(super) fn append_touch_hud(
    bg_out: &mut Vec<HudVertex>,
    text_out: &mut Vec<HudVertex>,
    th: &crate::touch::TouchHudSnapshot,
    w: f32,
    h: f32,
    aspect: f32,
) {
    let to_ndc = |px: f32, py: f32| -> (f32, f32) { ((px / w) * 2.0 - 1.0, 1.0 - (py / h) * 2.0) };

    // 1. Virtual analog thumbstick base + knob
    let [cx, cy] = th.stick_center;
    let r = th.stick_radius;
    let (bx0, by1) = to_ndc(cx - r, cy - r);
    let (bx1, by0) = to_ndc(cx + r, cy + r);
    let base_alpha = if th.stick_active { 0.42 } else { 0.24 };
    push_rect(bg_out, bx0, by0, bx1, by1, [0.10, 0.12, 0.16, base_alpha]);
    let pad = 3.0;
    let (ix0, iy1) = to_ndc(cx - r + pad, cy - r + pad);
    let (ix1, iy0) = to_ndc(cx + r - pad, cy + r - pad);
    push_rect(
        bg_out,
        ix0,
        iy0,
        ix1,
        iy1,
        [0.85, 0.90, 0.96, base_alpha * 0.45],
    );

    let [kx, ky] = th.stick_knob;
    let kr = r * 0.40;
    let (kx0, ky1) = to_ndc(kx - kr, ky - kr);
    let (kx1, ky0) = to_ndc(kx + kr, ky + kr);
    let knob_col = if th.stick_active {
        [0.95, 0.97, 1.0, 0.78]
    } else {
        [0.82, 0.86, 0.92, 0.45]
    };
    push_rect(bg_out, kx0, ky0, kx1, ky1, knob_col);

    // 2. Bedrock-style translucent touch action buttons
    for btn in &th.buttons {
        let [x0, y0, x1, y1] = btn.rect;
        let (nx0, ny1) = to_ndc(x0, y0);
        let (nx1, ny0) = to_ndc(x1, y1);
        let fill = if btn.pressed {
            [0.32, 0.68, 0.96, 0.62]
        } else {
            [0.10, 0.12, 0.16, 0.42]
        };
        let border = if btn.pressed {
            [0.95, 0.98, 1.0, 0.90]
        } else {
            [0.72, 0.78, 0.86, 0.55]
        };
        let b_px = 2.0;
        let (ox0, oy1) = to_ndc(x0 - b_px, y0 - b_px);
        let (ox1, oy0) = to_ndc(x1 + b_px, y1 + b_px);
        push_rect(bg_out, ox0, oy0, ox1, oy1, border);
        push_rect(bg_out, nx0, ny0, nx1, ny1, fill);

        let mid_x = (nx0 + nx1) * 0.5;
        let mid_y = (ny0 + ny1) * 0.5 - 0.014;
        crate::ui::font::draw_text_centered(
            text_out,
            btn.kind.label(),
            mid_x,
            mid_y,
            0.0055,
            aspect,
            [1.0, 1.0, 1.0, 0.92],
        );
    }
}

#[allow(dead_code)]
pub(super) fn append_batch(
    pos: SectionPos,
    inst: GpuSectionInstance,
    verts: Vec<PackedVertex>,
    indices: Vec<u32>,
    out_verts: &mut Vec<GpuPackedVertex>,
    out_indices: &mut Vec<u32>,
    out_instances: &mut Vec<GpuSectionInstance>,
    out_draws: &mut Vec<DrawIndexedIndirect>,
    out_positions: &mut Vec<SectionPos>,
) {
    if indices.is_empty() || verts.is_empty() {
        return;
    }
    let base_vertex = out_verts.len() as i32;
    let first_index = out_indices.len() as u32;
    let first_instance = out_instances.len() as u32;
    let index_count = indices.len() as u32;

    out_verts.extend(verts.into_iter().map(|v| GpuPackedVertex {
        word0: v.word0,
        word1: v.word1,
        word2: v.word2,
        word3: v.word3,
    }));
    out_indices.extend(indices);
    out_instances.push(inst);
    out_draws.push(DrawIndexedIndirect {
        index_count,
        instance_count: 1,
        first_index,
        base_vertex,
        first_instance,
    });
    out_positions.push(pos);
}

/// Flag on `HudTexVertex::tile_idx` instructing `hud_tex_fs` to sample `entity_atlas_tex`.
pub const HUD_TEX_ENTITY_ATLAS_FLAG: u32 = 0x2000_0000;

/// Emits a textured quad sampling a sub-rectangle `(sx, sy, sw, sh)` in canonical `(tex_w, tex_h)`
/// pixel coordinates from a packed `EntityAtlasRect` inside `entity_atlas_tex` (used for Tab-list
/// 8x8 player skin face + 8x8 hat layer avatars).
#[allow(clippy::too_many_arguments)]
pub fn push_entity_atlas_subrect(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    rect: crate::assets::EntityAtlasRect,
    atlas_w: u32,
    atlas_h: u32,
    sub_px: (f32, f32, f32, f32),
    tex_dims: (f32, f32),
    tint: [f32; 4],
) {
    let aw = atlas_w.max(1) as f32;
    let ah = atlas_h.max(1) as f32;
    let (sx, sy, sw, sh) = sub_px;
    let (tw, th) = (tex_dims.0.max(1.0), tex_dims.1.max(1.0));
    let u0 = (rect.px_x as f32 + (sx / tw) * rect.px_w as f32) / aw;
    let v0 = (rect.px_y as f32 + (sy / th) * rect.px_h as f32) / ah;
    let u1 = (rect.px_x as f32 + ((sx + sw) / tw) * rect.px_w as f32) / aw;
    let v1 = (rect.px_y as f32 + ((sy + sh) / th) * rect.px_h as f32) / ah;
    let v = |x, y, u, vv| HudTexVertex {
        pos: [x, y],
        uv: [u, vv],
        tile_idx: HUD_TEX_ENTITY_ATLAS_FLAG,
        _pad: 0,
        tint,
    };
    out.extend_from_slice(&[
        v(x0, y0, u0, v1),
        v(x1, y0, u1, v1),
        v(x1, y1, u1, v0),
        v(x0, y0, u0, v1),
        v(x1, y1, u1, v0),
        v(x0, y1, u0, v0),
    ]);
}

/// Draw a `TiledGuiSprite` clipped vertically from the bottom up to `fill_frac` (`0.0..=1.0`),
/// used for the Hotbar Attack Indicator vertical charge sprite (`hotbar_attack_indicator_progress.png`).
pub fn push_tiled_gui_sprite_clipped_y(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    sprite: &crate::assets::TiledGuiSprite,
    fill_frac: f32,
    tint: [f32; 3],
) {
    let f = fill_frac.clamp(0.0, 1.0);
    if f <= 0.001 || sprite.width == 0 || sprite.height == 0 {
        return;
    }
    let total_w = sprite.width as f32;
    let total_h = sprite.height as f32;
    let clip_top_px = total_h * (1.0 - f);
    let dx = (x1 - x0) / total_w;
    let dy = (y1 - y0) / total_h;
    let ts = crate::assets::TILE_SIZE as f32;

    for tr in 0..sprite.rows {
        let py0_tile = (tr * crate::assets::TILE_SIZE) as f32;
        let py1_tile = (py0_tile + ts).min(total_h);
        if py1_tile <= clip_top_px {
            continue;
        }
        let py0_src = py0_tile.max(clip_top_px);
        let py1_src = py1_tile;
        if py1_src <= py0_src {
            continue;
        }
        let qy1 = y1 - py0_src * dy;
        let qy0 = y1 - py1_src * dy;
        let v0 = (py0_src - py0_tile) / ts;
        let v1 = (py1_src - py0_tile) / ts;

        for tc in 0..sprite.cols {
            let px0_src = (tc * crate::assets::TILE_SIZE) as f32;
            let px1_src = (px0_src + ts).min(total_w);
            if px1_src <= px0_src {
                continue;
            }
            let qx0 = x0 + px0_src * dx;
            let qx1 = x0 + px1_src * dx;
            let u1 = (px1_src - px0_src) / ts;
            let tile_idx = sprite.tiles[(tr * sprite.cols + tc) as usize];
            push_tex_rect_uv(out, qx0, qy0, qx1, qy1, 0.0, v0, u1, v1, tile_idx, tint);
        }
    }
}

pub fn push_tiled_gui_sprite_clipped_y_top_down(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    sprite: &crate::assets::TiledGuiSprite,
    fill_frac: f32,
    tint: [f32; 3],
) {
    let f = fill_frac.clamp(0.0, 1.0);
    if f <= 0.001 || sprite.width == 0 || sprite.height == 0 {
        return;
    }
    let total_w = sprite.width as f32;
    let total_h = sprite.height as f32;
    let clip_bot_px = total_h * f;
    let dx = (x1 - x0) / total_w;
    let dy = (y1 - y0) / total_h;
    let ts = crate::assets::TILE_SIZE as f32;

    for tr in 0..sprite.rows {
        let py0_tile = (tr * crate::assets::TILE_SIZE) as f32;
        if py0_tile >= clip_bot_px {
            break;
        }
        let py1_src = (py0_tile + ts).min(total_h).min(clip_bot_px);
        if py1_src <= py0_tile {
            continue;
        }
        let qy1 = y1 - py0_tile * dy;
        let qy0 = y1 - py1_src * dy;
        let v1 = (py1_src - py0_tile) / ts;

        for tc in 0..sprite.cols {
            let px0_src = (tc * crate::assets::TILE_SIZE) as f32;
            let px1_src = (px0_src + ts).min(total_w);
            if px1_src <= px0_src {
                continue;
            }
            let qx0 = x0 + px0_src * dx;
            let qx1 = x0 + px1_src * dx;
            let u1 = (px1_src - px0_src) / ts;
            let tile_idx = sprite.tiles[(tr * sprite.cols + tc) as usize];
            push_tex_rect_uv(out, qx0, qy0, qx1, qy1, 0.0, 0.0, u1, v1, tile_idx, tint);
        }
    }
}
