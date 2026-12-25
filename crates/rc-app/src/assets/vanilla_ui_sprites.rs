//! Runtime vanilla 26.4.1 GUI sprite manifest and 9-slice / UV rendering helpers (Track E2).
//!
//! All sprites are extracted read-only at runtime from the user's official `minecraft.jar`
//! into `VanillaAtlas::gui_sprites` / `HudSpriteTiles` — zero copyrighted PNGs are bundled.
//! When running in placeholder mode (no JAR loaded), every helper gracefully falls back to
//! clean vanilla-proportioned shaded quads without panicking.

use crate::assets::TiledGuiSprite;
use crate::inventory::HudSpriteTiles;
use crate::renderer::{HudTexVertex, HudVertex};
use crate::renderer::{push_official_button_9slice, push_tex_rect_uv, push_tiled_gui_sprite};
use crate::ui::font::push_rect;

/// Canonical 26.4.1 official GUI sprite paths extracted at runtime from `minecraft.jar`.
#[allow(dead_code)]
pub const VANILLA_UI_SPRITE_MANIFEST: &[(&str, &str)] = &[
    // Widgets
    (
        "assets/minecraft/textures/gui/sprites/widget/button.png",
        "widget_button",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/button_highlighted.png",
        "widget_button_highlighted",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/button_disabled.png",
        "widget_button_disabled",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/slider.png",
        "widget_slider",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/slider_highlighted.png",
        "widget_slider_highlighted",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/slider_handle.png",
        "widget_slider_handle",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/slider_handle_highlighted.png",
        "widget_slider_handle_highlighted",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/text_field.png",
        "widget_text_field",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/text_field_highlighted.png",
        "widget_text_field_highlighted",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/scroller.png",
        "widget_scroller",
    ),
    (
        "assets/minecraft/textures/gui/sprites/widget/scroller_background.png",
        "widget_scroller_bg",
    ),
    // Containers & panels
    (
        "assets/minecraft/textures/gui/container/inventory.png",
        "inv_panel_survival",
    ),
    (
        "assets/minecraft/textures/gui/sprites/popup/background.png",
        "popup_bg",
    ),
    (
        "assets/minecraft/textures/gui/sprites/tooltip/background.png",
        "tooltip_bg",
    ),
    (
        "assets/minecraft/textures/gui/sprites/tooltip/frame.png",
        "tooltip_frame",
    ),
    // Advancements & Social
    (
        "assets/minecraft/textures/gui/advancements/window.png",
        "advancements_window",
    ),
    (
        "assets/minecraft/textures/gui/sprites/social_interactions/background.png",
        "social_bg",
    ),
    (
        "assets/minecraft/textures/gui/sprites/social_interactions/mute_button.png",
        "social_mute_btn",
    ),
    (
        "assets/minecraft/textures/gui/sprites/social_interactions/unmute_button.png",
        "social_unmute_btn",
    ),
];

/// Draw a sub-rectangle `(sx0..sx1, sy0..sy1)` (in sprite pixel coordinates) of a `TiledGuiSprite`
/// mapped into NDC `[x0..x1, y0..y1]`.
pub fn push_sprite_subrect(
    tex_out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    sprite: &TiledGuiSprite,
    sx0: f32,
    sy0: f32,
    sx1: f32,
    sy1: f32,
    tint: [f32; 3],
) {
    let sw = (sx1 - sx0).max(0.001);
    let sh = (sy1 - sy0).max(0.001);
    if sprite.width == 0 || sprite.height == 0 || sprite.tiles.is_empty() {
        return;
    }
    let col_start = (sx0 / 16.0).floor().max(0.0) as u32;
    let col_end = (sx1 / 16.0).ceil().min(sprite.cols as f32) as u32;
    let row_start = (sy0 / 16.0).floor().max(0.0) as u32;
    let row_end = (sy1 / 16.0).ceil().min(sprite.rows as f32) as u32;
    for tr in row_start..row_end {
        let ty0 = (tr * 16) as f32;
        let ty1 = ((tr + 1) * 16).min(sprite.height) as f32;
        let cy0 = ty0.max(sy0);
        let cy1 = ty1.min(sy1);
        if cy1 <= cy0 {
            continue;
        }
        let ny1 = y1 - ((cy0 - sy0) / sh) * (y1 - y0);
        let ny0 = y1 - ((cy1 - sy0) / sh) * (y1 - y0);
        let v0 = (cy0 - ty0) / 16.0;
        let v1 = (cy1 - ty0) / 16.0;
        for tc in col_start..col_end {
            let tx0 = (tc * 16) as f32;
            let tx1 = ((tc + 1) * 16).min(sprite.width) as f32;
            let cx0 = tx0.max(sx0);
            let cx1 = tx1.min(sx1);
            if cx1 <= cx0 {
                continue;
            }
            let Some(&tile_idx) = sprite.tiles.get((tr * sprite.cols + tc) as usize) else {
                continue;
            };
            let nx0 = x0 + ((cx0 - sx0) / sw) * (x1 - x0);
            let nx1 = x0 + ((cx1 - sx0) / sw) * (x1 - x0);
            let u0 = (cx0 - tx0) / 16.0;
            let u1 = (cx1 - tx0) / 16.0;
            push_tex_rect_uv(tex_out, nx0, ny0, nx1, ny1, u0, v0, u1, v1, tile_idx, tint);
        }
    }
}

/// True 9-slice renderer over an official `TiledGuiSprite`:
/// preserves crisp `border_px` corners and stretches the 4 edges + center cleanly.
#[allow(clippy::too_many_arguments)]
pub fn draw_vanilla_9slice(
    tex_out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    sprite: &TiledGuiSprite,
    border_px: f32,
    px: f32,
    py: f32,
    tint: [f32; 3],
) {
    let sw = sprite.width as f32;
    let sh = sprite.height as f32;
    if sw < 3.0 || sh < 3.0 || border_px <= 0.0 || x1 <= x0 || y1 <= y0 {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, sprite, tint);
        return;
    }
    let b = border_px.min(sw * 0.45).min(sh * 0.45);
    let bw = (b * px).min((x1 - x0) * 0.45);
    let bh = (b * py).min((y1 - y0) * 0.45);
    let xs = [x0, x0 + bw, x1 - bw, x1];
    let ys_top_down = [y1, y1 - bh, y0 + bh, y0];
    let sxs = [0.0, b, sw - b, sw];
    let sys = [0.0, b, sh - b, sh];

    for r in 0..3 {
        let ny1 = ys_top_down[r];
        let ny0 = ys_top_down[r + 1];
        if ny1 <= ny0 {
            continue;
        }
        for c in 0..3 {
            let nx0 = xs[c];
            let nx1 = xs[c + 1];
            if nx1 <= nx0 {
                continue;
            }
            push_sprite_subrect(
                tex_out,
                nx0,
                ny0,
                nx1,
                ny1,
                sprite,
                sxs[c],
                sys[r],
                sxs[c + 1],
                sys[r + 1],
                tint,
            );
        }
    }
}

/// Draw a vanilla 9-slice panel (`popup_bg`, `social_bg`, `advancements_window`, etc.),
/// gracefully falling back to a clean bordered box in placeholder mode.
#[allow(clippy::too_many_arguments)]
pub fn draw_vanilla_panel(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    sprite: Option<&TiledGuiSprite>,
    px: f32,
    py: f32,
    fallback_bg: [f32; 4],
    fallback_border: [f32; 4],
) {
    if let Some(spr) = sprite {
        draw_vanilla_9slice(tex_out, x0, y0, x1, y1, spr, 4.0, px, py, [1.0, 1.0, 1.0]);
    } else {
        let b = (1.5 * px).max(0.003);
        let by = (1.5 * py).max(0.003);
        push_rect(bg_out, x0 - b, y0 - by, x1 + b, y1 + by, fallback_border);
        push_rect(bg_out, x0, y0, x1, y1, fallback_bg);
    }
}

/// Draw an official vanilla button (`widget_button*` 9-slice) with placeholder fallback.
#[allow(clippy::too_many_arguments)]
pub fn draw_vanilla_button(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    hud_sprites: &HudSpriteTiles,
    hovered: bool,
    disabled: bool,
    px: f32,
    tint: [f32; 3],
) {
    let spr = if disabled {
        hud_sprites.widget_button_disabled.as_ref()
    } else if hovered {
        hud_sprites
            .widget_button_highlighted
            .as_ref()
            .or(hud_sprites.widget_button.as_ref())
    } else {
        hud_sprites.widget_button.as_ref()
    };
    if let Some(s) = spr {
        push_official_button_9slice(tex_out, x0, y0, x1, y1, s, px, tint);
    } else {
        let bg = if disabled {
            [0.20, 0.20, 0.22, 0.85]
        } else if hovered {
            [0.36 * tint[0], 0.42 * tint[1], 0.50 * tint[2], 0.94]
        } else {
            [0.26 * tint[0], 0.28 * tint[1], 0.32 * tint[2], 0.92]
        };
        push_rect(bg_out, x0, y0, x1, y1, bg);
    }
}

/// Draw an official vanilla text input field (`widget_text_field*`) with placeholder fallback.
#[allow(clippy::too_many_arguments)]
pub fn draw_vanilla_text_field(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    hud_sprites: &HudSpriteTiles,
    focused: bool,
    px: f32,
    py: f32,
) {
    let spr = if focused {
        hud_sprites
            .widget_text_field_highlighted
            .as_ref()
            .or(hud_sprites.widget_text_field.as_ref())
    } else {
        hud_sprites.widget_text_field.as_ref()
    };
    if let Some(s) = spr {
        draw_vanilla_9slice(tex_out, x0, y0, x1, y1, s, 2.0, px, py, [1.0, 1.0, 1.0]);
    } else {
        let border = if focused {
            [0.90, 0.92, 0.96, 0.95]
        } else {
            [0.45, 0.48, 0.52, 0.90]
        };
        push_rect(bg_out, x0 - px, y0 - py, x1 + px, y1 + py, border);
        push_rect(bg_out, x0, y0, x1, y1, [0.05, 0.06, 0.08, 0.95]);
    }
}

/// Draw an official vanilla tooltip/HUD bordered frame (`tooltip_bg` + `tooltip_frame`)
/// with graceful placeholder fallback (replaces raw `push_bordered_box` in `hud.rs`).
#[allow(clippy::too_many_arguments)]
pub fn draw_vanilla_tooltip_box(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    hud_sprites: &HudSpriteTiles,
    px: f32,
    py: f32,
    fallback_bg: [f32; 4],
    fallback_border: [f32; 4],
) {
    if let Some(bg_spr) = hud_sprites.tooltip_bg.as_ref() {
        draw_vanilla_9slice(tex_out, x0, y0, x1, y1, bg_spr, 3.0, px, py, [1.0; 3]);
        if let Some(frame_spr) = hud_sprites.tooltip_frame.as_ref() {
            draw_vanilla_9slice(tex_out, x0, y0, x1, y1, frame_spr, 3.0, px, py, [1.0; 3]);
        }
    } else {
        let bx = (px * 1.5).max(0.0025);
        let by = (py * 1.5).max(0.0025);
        push_rect(bg_out, x0 - bx, y0 - by, x1 + bx, y1 + by, fallback_border);
        push_rect(bg_out, x0, y0, x1, y1, fallback_bg);
    }
}

/// Draw an official vanilla scrollbar track + thumb (`widget_scroller_bg` + `widget_scroller`).
#[allow(clippy::too_many_arguments)]
pub fn draw_vanilla_scrollbar(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thumb_y0: f32,
    thumb_y1: f32,
    hud_sprites: &HudSpriteTiles,
    px: f32,
    py: f32,
) {
    if let Some(track) = hud_sprites.widget_scroller_bg.as_ref() {
        draw_vanilla_9slice(tex_out, x0, y0, x1, y1, track, 2.0, px, py, [1.0; 3]);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.06, 0.07, 0.09, 0.85]);
    }
    if let Some(thumb) = hud_sprites.widget_scroller.as_ref() {
        draw_vanilla_9slice(
            tex_out, x0, thumb_y0, x1, thumb_y1, thumb, 2.0, px, py, [1.0; 3],
        );
    } else {
        push_rect(bg_out, x0, thumb_y0, x1, thumb_y1, [0.58, 0.62, 0.68, 0.92]);
    }
}

/// Draw a vanilla list row using tinted `popup_bg` / `widget_button` or placeholder quad.
#[allow(clippy::too_many_arguments)]
pub fn draw_vanilla_list_row(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    hud_sprites: &HudSpriteTiles,
    tint: [f32; 3],
    px: f32,
    py: f32,
    fallback_bg: [f32; 4],
) {
    if let Some(spr) = hud_sprites
        .popup_bg
        .as_ref()
        .or(hud_sprites.widget_button.as_ref())
    {
        draw_vanilla_9slice(tex_out, x0, y0, x1, y1, spr, 3.0, px, py, tint);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, fallback_bg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_mode_vanilla_ui_helpers_render_without_panic() {
        let mut bg = Vec::new();
        let mut tex = Vec::new();
        let empty_sprites = HudSpriteTiles::default();

        draw_vanilla_panel(
            &mut bg,
            &mut tex,
            -0.5,
            -0.5,
            0.5,
            0.5,
            None,
            0.004,
            0.004,
            [0.1, 0.1, 0.1, 0.9],
            [0.4, 0.4, 0.4, 0.9],
        );
        draw_vanilla_button(
            &mut bg,
            &mut tex,
            -0.2,
            -0.1,
            0.2,
            0.0,
            &empty_sprites,
            true,
            false,
            0.004,
            [1.0; 3],
        );
        draw_vanilla_text_field(
            &mut bg,
            &mut tex,
            -0.3,
            0.1,
            0.3,
            0.2,
            &empty_sprites,
            true,
            0.004,
            0.004,
        );
        draw_vanilla_tooltip_box(
            &mut bg,
            &mut tex,
            -0.2,
            -0.2,
            0.2,
            0.2,
            &empty_sprites,
            0.004,
            0.004,
            [0.05, 0.02, 0.08, 0.94],
            [0.35, 0.15, 0.55, 0.94],
        );
        draw_vanilla_scrollbar(
            &mut bg,
            &mut tex,
            0.46,
            -0.4,
            0.48,
            0.4,
            0.0,
            0.2,
            &empty_sprites,
            0.004,
            0.004,
        );
        assert!(!bg.is_empty());
        assert!(tex.is_empty());
    }

    #[test]
    fn nine_slice_emits_textured_quads_when_sprite_present() {
        let mut tex = Vec::new();
        let spr = TiledGuiSprite {
            width: 32,
            height: 32,
            cols: 2,
            rows: 2,
            tiles: vec![1, 2, 3, 4],
        };
        draw_vanilla_9slice(
            &mut tex, -0.5, -0.5, 0.5, 0.5, &spr, 4.0, 0.004, 0.004, [1.0; 3],
        );
        assert!(!tex.is_empty());
        assert_eq!(tex.len() % 6, 0);
    }
}
