//! Vanilla item tooltips, advancements overlay, and handheld map preview.


use rc_proto::ServerEdition;

use super::VanillaModalState;
use rc_inventory::HudSpriteTiles;
use rc_hud::{HudTexVertex, HudVertex, push_tiled_gui_sprite};
use crate::font::{draw_text_centered, draw_text_left, push_rect};

/// Vanilla Item Tooltip with purple border, durability bar (green->yellow->red), and enchantment glint.
pub fn draw_vanilla_item_tooltip(
    verts: &mut Vec<HudVertex>,
    nx: f32,
    ny: f32,
    name: &str,
    lore: &[&str],
    durability_frac: Option<f32>,
    enchanted: bool,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = 0.0042;
    let lines = 1 + lore.len() + usize::from(durability_frac.is_some());
    let max_chars = lore
        .iter()
        .map(|s| s.chars().count())
        .fold(name.chars().count(), usize::max)
        .max(10);
    let w = (max_chars as f32 * px * 5.8 + 0.036).min(0.72);
    let h = lines as f32 * 0.036 + 0.028;
    let x0 = (nx + 0.02).clamp(-0.98, 0.98 - w);
    let y0 = (ny - h - 0.01).clamp(-0.96, 0.96 - h);

    // Classic Vanilla dark purple tooltip box
    push_rect(
        verts,
        x0 - 0.004,
        y0 - 0.004,
        x0 + w + 0.004,
        y0 + h + 0.004,
        [0.06, 0.0, 0.10, 0.94],
    );
    let border = if enchanted {
        [0.68, 0.35, 1.0, 0.95]
    } else {
        [0.31, 0.0, 0.62, 0.95]
    };
    push_rect(
        verts,
        x0 - 0.002,
        y0 - 0.002,
        x0 + w + 0.002,
        y0 + h + 0.002,
        border,
    );
    push_rect(verts, x0, y0, x0 + w, y0 + h, [0.07, 0.01, 0.11, 0.96]);

    let title_color = if enchanted {
        [0.38, 1.0, 1.0, 1.0]
    } else {
        [1.0, 1.0, 1.0, 1.0]
    };
    let mut ty = y0 + h - 0.028;
    draw_text_left(verts, name, x0 + 0.014, ty, px, safe_aspect, title_color);
    for line in lore {
        ty -= 0.032;
        draw_text_left(
            verts,
            line,
            x0 + 0.014,
            ty,
            px * 0.88,
            safe_aspect,
            [0.72, 0.68, 0.82, 1.0],
        );
    }
    if let Some(frac) = durability_frac {
        let f = if frac.is_finite() {
            frac.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bar_y = y0 + 0.012;
        let bar_w = w - 0.028;
        push_rect(
            verts,
            x0 + 0.014,
            bar_y,
            x0 + 0.014 + bar_w,
            bar_y + 0.010,
            [0.05, 0.05, 0.05, 1.0],
        );
        let bar_col = [1.0 - f, f, 0.08, 1.0];
        push_rect(
            verts,
            x0 + 0.014,
            bar_y,
            x0 + 0.014 + bar_w * f,
            bar_y + 0.010,
            bar_col,
        );
    }
}

/// Draw the `L` Advancements Tree & Statistics overlay using the official 26.4.1 `advancements/window.png` frame.
pub fn draw_advancements_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    edition: ServerEdition,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.66]);

    // Official `advancements/window.png` is 252x140 GUI pixels; shifted up slightly so footer clears HUD bars.
    let panel_h = 1.12_f32;
    let panel_w = (panel_h * (252.0 / 140.0) / safe_aspect).min(1.60);
    let cy = 0.09_f32;
    let x0 = -panel_w * 0.5;
    let x1 = panel_w * 0.5;
    let y0 = cy - panel_h * 0.5;
    let y1 = cy + panel_h * 0.5;

    // Dark recessed stone-slate canvas behind the transparent cutout of `advancements/window.png`
    push_rect(
        bg_out,
        x0 + panel_w * 0.032,
        y0 + panel_h * 0.060,
        x1 - panel_w * 0.032,
        y1 - panel_h * 0.125,
        [0.11, 0.12, 0.15, 0.96],
    );
    if let Some(spr) = hud_sprites.advancements_window.as_ref() {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0; 3]);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.12, 0.13, 0.16, 0.96]);
    }

    // 1.12 Vanilla 5-Tab Advancements bar (remembers last selected tab; cycle via [TAB])
    const ADV_TABS: [&str; 5] = ["Minecraft", "冒险", "下界", "末地", "农牧"];
    let active_tab = state.advancements_tab % ADV_TABS.len();
    let tab_w = (panel_w * 0.88) / ADV_TABS.len() as f32;
    let tab_h = 0.072;
    let tab_y0 = y1 + 0.004;
    for (ti, tab_name) in ADV_TABS.iter().enumerate() {
        let tx0 = x0 + panel_w * 0.06 + ti as f32 * tab_w;
        let tx1 = tx0 + tab_w - 0.012;
        let is_sel = ti == active_tab;
        let bg = if is_sel {
            [0.22, 0.36, 0.24, 0.96]
        } else {
            [0.12, 0.13, 0.17, 0.86]
        };
        let fg = if is_sel {
            [1.0, 0.94, 0.45, 1.0]
        } else {
            [0.76, 0.80, 0.86, 0.92]
        };
        push_rect(bg_out, tx0, tab_y0, tx1, tab_y0 + tab_h, bg);
        draw_text_centered(
            top_out,
            tab_name,
            (tx0 + tx1) * 0.5,
            tab_y0 + tab_h * 0.48,
            0.0034,
            safe_aspect,
            fg,
        );
    }

    let title = match edition {
        ServerEdition::Java => format!("进度 - {} [TAB切换 / L关闭]", ADV_TABS[active_tab]),
        ServerEdition::Bedrock => format!("成就 - {} [TAB切换 / L关闭]", ADV_TABS[active_tab]),
    };
    let title_color = if hud_sprites.advancements_window.is_some() {
        [0.25, 0.25, 0.25, 1.0]
    } else {
        [1.0, 0.88, 0.35, 1.0]
    };
    draw_text_left(
        top_out,
        &title,
        x0 + panel_w * 0.04,
        y1 - panel_h * 0.068,
        0.0042,
        safe_aspect,
        title_color,
    );

    let inner_x0 = x0 + panel_w * 0.055;
    let mid_x = (x0 + x1) * 0.5;
    let header_y = y1 - panel_h * 0.21;

    // Left column: Advancements tree nodes
    draw_text_left(
        top_out,
        "已解锁进度",
        inner_x0,
        header_y,
        0.0040,
        safe_aspect,
        [1.0, 0.90, 0.42, 1.0],
    );
    if state.unlocked_advancements.is_empty() {
        draw_text_left(
            top_out,
            "暂无进度 - 探索世界以解锁",
            inner_x0,
            header_y - 0.10,
            0.0036,
            safe_aspect,
            [0.68, 0.72, 0.78, 1.0],
        );
    } else {
        for (i, (_, adv_title)) in state.unlocked_advancements.iter().take(8).enumerate() {
            let y = header_y - 0.10 - i as f32 * 0.095;
            push_rect(
                top_out,
                inner_x0 - 0.01,
                y - 0.025,
                mid_x - 0.03,
                y + 0.045,
                [0.12, 0.30, 0.16, 0.88],
            );
            draw_text_left(
                top_out,
                adv_title,
                inner_x0 + 0.01,
                y + 0.006,
                0.0036,
                safe_aspect,
                [1.0, 0.94, 0.48, 1.0],
            );
        }
    }

    // Right column: Vanilla Statistics (`AwardStats`)
    let col2_x = mid_x + 0.03;
    draw_text_left(
        top_out,
        "服务器统计",
        col2_x,
        header_y,
        0.0040,
        safe_aspect,
        [0.76, 0.88, 1.0, 1.0],
    );
    if state.stats.is_empty() {
        draw_text_left(
            top_out,
            "等待统计数据同步...",
            col2_x,
            header_y - 0.10,
            0.0036,
            safe_aspect,
            [0.68, 0.72, 0.78, 1.0],
        );
    } else {
        for (i, (k, v)) in state.stats.iter().take(10).enumerate() {
            let y = header_y - 0.10 - i as f32 * 0.075;
            let row = format!("{k}: {v}");
            draw_text_left(
                top_out,
                &row,
                col2_x,
                y,
                0.0034,
                safe_aspect,
                [0.92, 0.94, 0.98, 1.0],
            );
        }
    }

    draw_text_centered(
        top_out,
        "按 [L] 或 [ESC] 关闭",
        0.0,
        y0 - 0.06,
        0.0036,
        safe_aspect,
        [0.86, 0.88, 0.92, 0.96],
    );
}


/// Draw a compact handheld 128x128 Map Item preview in the bottom-right corner when active.
pub fn draw_handheld_map_preview(
    verts: &mut Vec<HudVertex>,
    colors_16x16: &[[f32; 4]],
    map_id: i32,
    aspect: f32,
) {
    if colors_16x16.len() < 256 {
        return;
    }
    let size_y = 0.44;
    let size_x = size_y / aspect.max(0.5);
    let x0 = 0.95 - size_x;
    let y0 = -0.78;
    // Parchment border
    push_rect(
        verts,
        x0 - 0.015,
        y0 - 0.015,
        x0 + size_x + 0.015,
        y0 + size_y + 0.015,
        [0.76, 0.66, 0.48, 0.96],
    );
    let cell_x = size_x / 16.0;
    let cell_y = size_y / 16.0;
    for gy in 0..16 {
        for gx in 0..16 {
            let col = colors_16x16[gy * 16 + gx];
            if col[3] > 0.05 {
                let cx0 = x0 + gx as f32 * cell_x;
                let cy0 = y0 + (15 - gy) as f32 * cell_y;
                push_rect(verts, cx0, cy0, cx0 + cell_x, cy0 + cell_y, col);
            }
        }
    }
    draw_text_left(
        verts,
        &format!("地图 #{map_id}"),
        x0,
        y0 + size_y + 0.025,
        0.0034,
        aspect,
        [0.96, 0.92, 0.80, 1.0],
    );
}

