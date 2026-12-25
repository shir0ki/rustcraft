//! R58 (v58): Vanilla Statistics screen (`AwardStats`) with General / Blocks / Items / Mobs
//! category tabs, scrollable list, and scrollbar indicator.

use crate::assets::vanilla_ui_sprites::{
    draw_vanilla_button, draw_vanilla_list_row, draw_vanilla_panel, draw_vanilla_scrollbar,
};
use crate::inventory::HudSpriteTiles;
use crate::renderer::{HudTexVertex, HudVertex};
use crate::ui::font::{
    draw_text_centered, draw_text_fitted_centered, draw_text_fitted_left, draw_text_right,
    push_rect,
};
use crate::ui::theme::UiTheme;
use crate::ui::vanilla_modals::VanillaModalState;
use crate::ui::{UiAction, UiHitbox};

pub const STATISTICS_CATEGORIES: [&str; 4] = ["General", "Blocks", "Items", "Mobs"];
pub const STATISTICS_VISIBLE_ROWS: usize = 9;

fn category_index_for_stat(cat_id: i32) -> usize {
    match cat_id {
        0 => 1,     // Mined -> Blocks
        1..=5 => 2, // Crafted / Used / Broken / Picked Up / Dropped -> Items
        6..=7 => 3, // Killed / Killed By -> Mobs
        _ => 0,     // Custom (8) or general -> General
    }
}

fn format_stat_label(cat_id: i32, stat_id: i32) -> String {
    let prefix = match cat_id {
        0 => "Mined Block",
        1 => "Crafted Item",
        2 => "Used Item",
        3 => "Broken Item",
        4 => "Picked Up",
        5 => "Dropped",
        6 => "Killed Mob",
        7 => "Killed By",
        8 => "General Stat",
        _ => "Statistic",
    };
    format!("{prefix} #{stat_id}")
}

pub fn statistics_rows_for_category(
    modals: &VanillaModalState,
    category: usize,
) -> Vec<(String, i32)> {
    let mut rows: Vec<(String, i32)> = modals
        .typed_stats
        .iter()
        .filter(|&&(cat, _, _)| category_index_for_stat(cat) == (category % 4))
        .map(|&(cat, stat, val)| (format_stat_label(cat, stat), val))
        .collect();

    // Include legacy/local string stats under General (tab 0) if not already populated by typed_stats
    if (category % 4) == 0 {
        for (k, &v) in &modals.stats {
            if !k.starts_with("STAT_") {
                rows.push((k.clone(), v));
            }
        }
    }
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows
}

#[allow(clippy::too_many_arguments)]
pub fn append_statistics_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    modals: &VanillaModalState,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let py = 0.005_f32;
    let px = py / safe_aspect;
    let _ = theme;
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.03, 0.04, 0.06, 0.84]);

    let x0 = -0.80_f32;
    let x1 = 0.80_f32;
    let y0 = -0.76_f32;
    let y1 = 0.72_f32;
    draw_vanilla_panel(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites.popup_bg.as_ref().or(hud_sprites.social_bg.as_ref()),
        px,
        py,
        [0.15, 0.17, 0.21, 0.97],
        [0.06, 0.07, 0.09, 0.98],
    );

    draw_text_centered(
        top_out,
        &format!(
            "Statistics — {}",
            STATISTICS_CATEGORIES[modals.statistics_category % 4]
        ),
        0.0,
        y1 + 0.075,
        0.0056,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let mut hbs = Vec::with_capacity(8);

    // 4 category tabs
    let tab_y0 = y1 - 0.11;
    let tab_y1 = y1 - 0.02;
    let tab_gap = 0.02;
    let tab_w = (x1 - x0 - 0.06 - tab_gap * 3.0) / 4.0;
    for (ci, &label) in STATISTICS_CATEGORIES.iter().enumerate() {
        let tx0 = x0 + 0.03 + ci as f32 * (tab_w + tab_gap);
        let tx1 = tx0 + tab_w;
        let active = (modals.statistics_category % 4) == ci;
        let hovered = cursor_ndc.0 >= tx0
            && cursor_ndc.0 <= tx1
            && cursor_ndc.1 >= tab_y0
            && cursor_ndc.1 <= tab_y1;
        let tab_tint = if active {
            [0.84, 1.0, 0.90]
        } else {
            [0.88, 0.88, 0.92]
        };
        draw_vanilla_button(
            bg_out,
            tex_out,
            tx0,
            tab_y0,
            tx1,
            tab_y1,
            hud_sprites,
            active || hovered,
            false,
            px,
            tab_tint,
        );
        draw_text_fitted_centered(
            top_out,
            label,
            (tx0 + tx1) * 0.5,
            (tab_y0 + tab_y1) * 0.5,
            tab_w - 0.014,
            0.0046,
            safe_aspect,
            if active {
                [0.92, 1.0, 0.94, 1.0]
            } else {
                [0.84, 0.86, 0.90, 0.95]
            },
        );
        hbs.push(UiHitbox {
            x0: tx0,
            y0: tab_y0,
            x1: tx1,
            y1: tab_y1,
            action: UiAction::StatisticsSelectCategory(ci),
        });
    }

    // Scrollable list area
    let lx0 = x0 + 0.03;
    let lx1 = x1 - 0.05;
    let ly0 = y0 + 0.15;
    let ly1 = tab_y0 - 0.025;
    push_rect(bg_out, lx0, ly0, lx1, ly1, [0.09, 0.11, 0.14, 0.97]);

    let rows = statistics_rows_for_category(modals, modals.statistics_category);
    let max_scroll = rows.len().saturating_sub(STATISTICS_VISIBLE_ROWS);
    let scroll = modals.statistics_scroll.min(max_scroll);

    if rows.is_empty() {
        draw_text_centered(
            top_out,
            "No statistics recorded in this category yet.",
            (lx0 + lx1) * 0.5,
            (ly0 + ly1) * 0.5,
            0.0046,
            safe_aspect,
            [0.65, 0.70, 0.78, 0.92],
        );
    } else {
        let row_h = (ly1 - ly0 - 0.02) / STATISTICS_VISIBLE_ROWS as f32;
        for (vi, (name, val)) in rows
            .iter()
            .skip(scroll)
            .take(STATISTICS_VISIBLE_ROWS)
            .enumerate()
        {
            let ry1 = ly1 - 0.01 - vi as f32 * row_h;
            let ry0 = ry1 - row_h + 0.006;
            let (row_tint, row_bg) = if (scroll + vi) % 2 == 0 {
                ([0.82, 0.86, 0.90], [0.13, 0.15, 0.19, 0.92])
            } else {
                ([0.70, 0.74, 0.80], [0.10, 0.12, 0.16, 0.92])
            };
            draw_vanilla_list_row(
                bg_out,
                tex_out,
                lx0 + 0.008,
                ry0,
                lx1 - 0.008,
                ry1,
                hud_sprites,
                row_tint,
                px,
                py,
                row_bg,
            );
            let cy = (ry0 + ry1) * 0.5;
            draw_text_fitted_left(
                top_out,
                name,
                lx0 + 0.025,
                cy,
                (lx1 - lx0) * 0.68,
                0.0044,
                safe_aspect,
                [0.92, 0.94, 0.98, 1.0],
            );
            draw_text_right(
                top_out,
                &val.to_string(),
                lx1 - 0.025,
                cy,
                0.0044,
                safe_aspect,
                [0.52, 0.94, 0.68, 1.0],
            );
        }
    }

    // Vertical scrollbar on right edge
    if rows.len() > STATISTICS_VISIBLE_ROWS {
        let sb_x0 = lx1 + 0.008;
        let sb_x1 = x1 - 0.022;
        let track_h = (ly1 - ly0).max(0.05);
        let thumb_h = (track_h * (STATISTICS_VISIBLE_ROWS as f32 / rows.len() as f32)).max(0.055);
        let frac = scroll as f32 / max_scroll.max(1) as f32;
        let thumb_y1 = ly1 - frac * (track_h - thumb_h);
        let thumb_y0 = thumb_y1 - thumb_h;
        draw_vanilla_scrollbar(
            bg_out,
            tex_out,
            sb_x0,
            ly0,
            sb_x1,
            ly1,
            thumb_y0,
            thumb_y1,
            hud_sprites,
            px,
            py,
        );
    }

    // Done button
    let done_w = (0.44 / safe_aspect).clamp(0.28, 0.50);
    let done_x0 = -done_w * 0.5;
    let done_x1 = done_w * 0.5;
    let done_y0 = y0 + 0.025;
    let done_y1 = done_y0 + 0.09;
    let done_hov = cursor_ndc.0 >= done_x0
        && cursor_ndc.0 <= done_x1
        && cursor_ndc.1 >= done_y0
        && cursor_ndc.1 <= done_y1;
    draw_vanilla_button(
        bg_out,
        tex_out,
        done_x0,
        done_y0,
        done_x1,
        done_y1,
        hud_sprites,
        done_hov,
        false,
        px,
        [1.0, 1.0, 1.0],
    );
    draw_text_centered(
        top_out,
        "Done",
        (done_x0 + done_x1) * 0.5,
        (done_y0 + done_y1) * 0.5,
        0.0046,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    hbs.push(UiHitbox {
        x0: done_x0,
        y0: done_y0,
        x1: done_x1,
        y1: done_y1,
        action: UiAction::BackScreen,
    });
    hbs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::TiledGuiSprite;

    fn dummy_sprite() -> TiledGuiSprite {
        TiledGuiSprite {
            tiles: vec![1],
            cols: 1,
            rows: 1,
            width: 16,
            height: 16,
        }
    }

    #[test]
    fn statistics_screen_emits_vanilla_9slice_vertices_when_sprites_present() {
        let sprites = HudSpriteTiles {
            popup_bg: Some(dummy_sprite()),
            widget_button: Some(dummy_sprite()),
            widget_button_highlighted: Some(dummy_sprite()),
            widget_scroller_bg: Some(dummy_sprite()),
            widget_scroller: Some(dummy_sprite()),
            ..Default::default()
        };

        let mut modals = VanillaModalState::default();
        for i in 0..12 {
            modals.typed_stats.push((0, i, i * 3 + 1));
        }
        modals.statistics_category = 1;

        let mut bg = Vec::new();
        let mut tex = Vec::new();
        let mut top = Vec::new();
        let hbs = append_statistics_screen(
            &mut bg,
            &mut tex,
            &mut top,
            16.0 / 9.0,
            UiTheme::platform_default(),
            &sprites,
            &modals,
            (0.0, 0.0),
        );
        assert!(hbs.len() >= 5, "expected 4 category tabs + Done button");
        assert!(!tex.is_empty(), "expected vanilla 9-slice textured vertices");
    }
}
