//! Modular interactive UI screens (Minecraft Java Edition 26.4.1 official sprite pipeline).

mod audio_controls;
mod inventory;
pub mod vanilla_submenus;
pub use inventory::find_magnetic_hitbox;
pub use inventory::paperdoll_rect_ndc;
pub mod advancements;
mod main_menu;
mod options;
mod singleplayer;
pub mod social;
mod stations;
pub mod statistics;

pub use audio_controls::{
    append_controls_screen, append_key_binds_screen, append_mouse_settings_screen,
    append_music_sounds_screen,
};
pub use inventory::{append_inventory_screen, append_inventory_screen_with_tooltips};
pub use main_menu::{
    append_main_menu, append_main_menu_account_badge, append_main_menu_with_cursor,
    append_pause_menu, append_pause_menu_with_cursor,
};
pub use options::{
    append_direct_connect_screen, append_edit_server_screen, append_font_settings_screen,
    append_language_screen, append_language_screen_ex, append_multiplayer_screen,
    append_options_screen, append_options_screen_ex, append_shader_packs_screen,
};
pub use singleplayer::append_connecting_local_server_screen;
#[cfg(not(feature = "offline-sandbox"))]
pub use singleplayer::append_singleplayer_frontend_notice_screen;
#[cfg(feature = "offline-sandbox")]
pub use singleplayer::{
    append_create_world_screen, append_edit_world_screen, append_singleplayer_worlds_screen,
};
pub use stations::{
    append_brewing_stand_screen, append_chest_screen, append_crafting_table_screen,
    append_extra_station_screen, append_furnace_screen, append_smithing_table_screen,
    append_villager_trade_screen,
};

use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_fitted_centered, push_rect};
use crate::ui::{UiAction, UiHitbox};

pub(super) fn maybe_push_slot_hover(
    top_out: &mut Vec<HudVertex>,
    cursor_ndc: (f32, f32),
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) {
    if cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1 {
        push_rect(top_out, x0, y0, x1, y1, [1.0, 1.0, 1.0, 0.42]);
    }
}

pub(super) fn push_java_bevel_panel(
    bg_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    safe_aspect: f32,
) {
    let bx = 0.006 / safe_aspect;
    let by = 0.006;
    push_rect(
        bg_out,
        x0 - bx,
        y0 - by,
        x1 + bx,
        y1 + by,
        [0.02, 0.02, 0.02, 0.98],
    );
    push_rect(bg_out, x0, y0, x1, y1, [0.776, 0.776, 0.776, 0.98]);
    push_rect(bg_out, x0, y1 - by, x1, y1, [1.0, 1.0, 1.0, 0.95]);
    push_rect(bg_out, x0, y0, x0 + bx, y1, [1.0, 1.0, 1.0, 0.95]);
    push_rect(bg_out, x0, y0, x1, y0 + by, [0.333, 0.333, 0.333, 0.96]);
    push_rect(bg_out, x1 - bx, y0, x1, y1, [0.333, 0.333, 0.333, 0.96]);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_vanilla_button_9slice(
    theme: crate::ui::theme::UiTheme,
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<crate::renderer::HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    label: &str,
    style: crate::ui::theme::ButtonStyle,
    safe_aspect: f32,
    hovered: bool,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    action: UiAction,
) {
    use crate::ui::theme::{ButtonStyle, UiTheme, push_themed_button_ex, vanilla_gui_px};
    if theme == UiTheme::Java {
        let is_disabled = style == ButtonStyle::Disabled;
        let spr_opt = if is_disabled {
            hud_sprites
                .widget_button_disabled
                .as_ref()
                .or(hud_sprites.widget_button.as_ref())
        } else if hovered {
            hud_sprites
                .widget_button_highlighted
                .as_ref()
                .or(hud_sprites.widget_button.as_ref())
        } else {
            hud_sprites.widget_button.as_ref()
        };
        if let Some(spr) = spr_opt {
            let gp = vanilla_gui_px();
            let px = gp / safe_aspect;
            let py = gp;
            let tint = if is_disabled && hud_sprites.widget_button_disabled.is_none() {
                [0.50, 0.50, 0.50]
            } else {
                [1.0; 3]
            };
            crate::renderer::push_official_button_9slice(tex_out, x0, y0, x1, y1, spr, px, tint);
            if !label.is_empty() {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5;
                let max_w = (x1 - x0) * 0.88;
                let sh = [0.14, 0.14, 0.14, 1.0];
                let fg = if is_disabled {
                    [0.627, 0.627, 0.627, 1.0]
                } else if hovered {
                    [1.0, 1.0, 0.63, 1.0]
                } else {
                    [0.92, 0.92, 0.92, 1.0]
                };
                draw_text_fitted_centered(
                    top_out,
                    label,
                    cx + 1.0 * px,
                    cy - 1.0 * py,
                    max_w,
                    0.0056,
                    safe_aspect,
                    sh,
                );
                draw_text_fitted_centered(top_out, label, cx, cy, max_w, 0.0056, safe_aspect, fg);
            }
            if !is_disabled {
                hitboxes.push(UiHitbox {
                    x0,
                    y0,
                    x1,
                    y1,
                    action,
                });
            }
            return;
        }
    }
    push_themed_button_ex(
        theme,
        bg_out,
        top_out,
        hitboxes,
        x0,
        y0,
        x1,
        y1,
        label,
        style,
        safe_aspect,
        hovered,
        action,
    );
}

/// Official 26.4.1 menu backdrop using real `header_separator.png` & `footer_separator.png` sprites
/// from `minecraft.jar` over the blurred 3D panorama (falls back to flat separator lines only if unloaded).
pub(crate) fn push_vanilla_menu_backdrop(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<crate::renderer::HudTexVertex>,
    header_y: f32,
    footer_y: f32,
    gui_px: f32,
    hud_sprites: &crate::inventory::HudSpriteTiles,
) {
    push_rect(bg_out, -1.0, header_y, 1.0, 1.0, [0.0, 0.0, 0.0, 0.42]);
    push_rect(bg_out, -1.0, footer_y, 1.0, header_y, [0.0, 0.0, 0.0, 0.62]);
    push_rect(bg_out, -1.0, -1.0, 1.0, footer_y, [0.0, 0.0, 0.0, 0.42]);

    if let Some(ref spr) = hud_sprites.header_separator {
        crate::renderer::push_tiled_gui_sprite(
            tex_out,
            -1.0,
            header_y,
            1.0,
            header_y + 2.0 * gui_px,
            spr,
            [1.0; 3],
        );
    } else {
        crate::ui::theme::push_mc_horizontal_separator(bg_out, header_y, gui_px, true);
    }
    if let Some(ref spr) = hud_sprites.footer_separator {
        crate::renderer::push_tiled_gui_sprite(
            tex_out,
            -1.0,
            footer_y - 2.0 * gui_px,
            1.0,
            footer_y,
            spr,
            [1.0; 3],
        );
    } else {
        crate::ui::theme::push_mc_horizontal_separator(bg_out, footer_y, gui_px, false);
    }
}

/// Official 26.4.1 text/search input box using `widget/text_field.png` & `text_field_highlighted.png`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_vanilla_text_field(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<crate::renderer::HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    query: &str,
    focused: bool,
    gui_px: f32,
    aspect: f32,
    hud_sprites: &crate::inventory::HudSpriteTiles,
) {
    let spr_opt = if focused {
        hud_sprites
            .widget_text_field_highlighted
            .as_ref()
            .or(hud_sprites.widget_text_field.as_ref())
    } else {
        hud_sprites.widget_text_field.as_ref()
    };
    if let Some(spr) = spr_opt {
        let safe_aspect = aspect.max(0.5);
        let px = gui_px / safe_aspect;
        let py = gui_px;
        crate::renderer::push_official_button_9slice(tex_out, x0, y0, x1, y1, spr, px, [1.0; 3]);
        let text_x = x0 + 5.0 * px;
        let text_cy = (y0 + y1) * 0.5 + 0.3 * py;
        let max_w = ((x1 - x0) - 10.0 * px).max(0.02);
        let fh = ((y1 - y0) * 0.255).clamp(0.0046, 0.0070);
        if query.is_empty() {
            if focused {
                let cur_x0 = x0 + 6.0 * px;
                let cur_x1 = cur_x0 + 6.0 * px;
                let cur_y0 = y0 + 7.2 * py;
                let cur_y1 = cur_y0 + 1.5 * py;
                push_rect(
                    top_out,
                    cur_x0,
                    cur_y0,
                    cur_x1,
                    cur_y1,
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
        } else {
            let display = if focused {
                format!("{query}_")
            } else {
                query.to_owned()
            };
            crate::ui::font::draw_text_fitted_left(
                top_out,
                &display,
                text_x,
                text_cy,
                max_w,
                fh,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    } else {
        crate::ui::theme::push_mc_search_box(
            bg_out, top_out, x0, y0, x1, y1, query, focused, gui_px, aspect,
        );
    }
}

/// Official 26.4.1 vertical scrollbar using `widget/scroller_background.png` & `widget/scroller.png`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_vanilla_scrollbar(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<crate::renderer::HudTexVertex>,
    x0: f32,
    y0: f32,
    y1: f32,
    thumb_top_frac: f32,
    thumb_len_frac: f32,
    gui_px: f32,
    aspect: f32,
    hud_sprites: &crate::inventory::HudSpriteTiles,
) {
    if let Some(ref thumb_spr) = hud_sprites.widget_scroller {
        let safe_aspect = aspect.max(0.5);
        let px = gui_px / safe_aspect;
        let py = gui_px;
        let x1 = x0 + 6.0 * px;
        if let Some(ref track_spr) = hud_sprites.widget_scroller_bg {
            crate::renderer::push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, track_spr, [1.0; 3]);
        } else {
            push_rect(bg_out, x0, y0, x1, y1, [0.0, 0.0, 0.0, 0.92]);
        }
        let track_h = (y1 - y0).max(8.0 * py);
        let frac_h = thumb_len_frac.clamp(0.12, 1.0);
        let thumb_h = (track_h * frac_h).max(12.0 * py).min(track_h);
        let max_travel = (track_h - thumb_h).max(0.0);
        let ty1 = y1 - max_travel * thumb_top_frac.clamp(0.0, 1.0);
        let ty0 = ty1 - thumb_h;
        crate::renderer::push_tiled_gui_sprite(tex_out, x0, ty0, x1, ty1, thumb_spr, [1.0; 3]);
    } else {
        crate::ui::theme::push_mc_scrollbar(
            bg_out,
            x0,
            y0,
            y1,
            thumb_top_frac,
            thumb_len_frac,
            gui_px,
            aspect,
        );
    }
}

/// Renders the official 26.4.1 Steve character (head 8x8, body 8x12, arms 4x12, legs 4x12)
/// centered horizontally at `cx` with feet at `base_y`.
pub(super) fn push_official_steve_doll(
    tex_out: &mut Vec<crate::renderer::HudTexVertex>,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cx: f32,
    base_y: f32,
    ux: f32,
    uy: f32,
) -> bool {
    let (Some(head), Some(body), Some(arm), Some(leg)) = (
        hud_sprites.steve_head,
        hud_sprites.steve_body,
        hud_sprites.steve_arm,
        hud_sprites.steve_leg,
    ) else {
        return false;
    };
    use crate::renderer::push_tex_rect;
    let leg_h = 12.0 * uy;
    let leg_w = 4.0 * ux;
    push_tex_rect(
        tex_out,
        cx - leg_w,
        base_y,
        cx,
        base_y + leg_h,
        leg,
        [0.96; 3],
    );
    push_tex_rect(
        tex_out,
        cx,
        base_y,
        cx + leg_w,
        base_y + leg_h,
        leg,
        [0.88; 3],
    );

    let body_y0 = base_y + leg_h;
    let body_y1 = body_y0 + 12.0 * uy;
    let body_hw = 4.0 * ux;
    push_tex_rect(
        tex_out,
        cx - body_hw,
        body_y0,
        cx + body_hw,
        body_y1,
        body,
        [1.0; 3],
    );

    let arm_w = 4.0 * ux;
    push_tex_rect(
        tex_out,
        cx - body_hw - arm_w,
        body_y0,
        cx - body_hw,
        body_y1,
        arm,
        [0.94; 3],
    );
    push_tex_rect(
        tex_out,
        cx + body_hw,
        body_y0,
        cx + body_hw + arm_w,
        body_y1,
        arm,
        [0.88; 3],
    );

    let head_hw = 4.0 * ux;
    let head_h = 8.0 * uy;
    push_tex_rect(
        tex_out,
        cx - head_hw,
        body_y1,
        cx + head_hw,
        body_y1 + head_h,
        head,
        [1.0; 3],
    );
    true
}

pub use vanilla_submenus::{
    append_accessibility_settings_screen, append_chat_settings_screen, append_credits_screen,
    append_online_telemetry_screen, append_open_to_lan_screen, append_realms_screen,
    append_resource_packs_screen, append_skin_customization_screen,
};
