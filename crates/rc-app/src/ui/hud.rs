//! In-game HUD rendering: loading screen, 1:1 Survival vitals (hearts, armor, hunger,
//! air bubbles, XP bar, hotbar counts, mining progress), status effects, chat & F3 debug.

use crate::inventory::{ActiveEffect, GameMode, PlayerInventory};
use crate::renderer::{HotbarIcon, HudTexVertex, HudVertex, push_tex_rect_uv, push_tiled_gui_sprite, push_tiled_gui_sprite_clipped_x};
use crate::ui::theme::UiTheme;
use crate::i18n;
use crate::ui::font::{
    draw_armor_9x9, draw_bubble_9x9, draw_heart_9x9_tinted, draw_hunger_9x9,
    draw_text_centered, draw_text_fitted_left, draw_text_left, draw_text_right, push_rect,
};

#[allow(clippy::too_many_arguments)]
pub fn append_survival_hud(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    hotbar_icons: &[HotbarIcon],
    held_label_alpha: f32,
    damage_flash: f32,
    underwater: bool,
    in_lava: bool,
    blindness_strength: f32,
    sleeping_fade: f32,
    break_progress: f32,
    theme: UiTheme,
    player_xyz: [i32; 3],
    offhand_slot: Option<(i32, i32)>,
    main_hand_left: bool,
    freeze_progress: f32,
    elapsed_secs: f32,
) {
    let safe_aspect = aspect.max(0.5);

    if underwater {
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.05, 0.24, 0.48, 0.22]);
    } else if in_lava {
        // Authentic Vanilla 20 Hz discrete-frame pixelated fire tongues across bottom ~42% of screen
        push_rect(bg_out, -1.0, -1.0, 1.0, -0.35, [0.88, 0.24, 0.02, 0.22]);
        let tick = (elapsed_secs * 20.0).floor() as u32;
        let cols = 16usize;
        let cw = 2.0 / cols as f32;
        for c in 0..cols {
            let x0 = -1.0 + c as f32 * cw;
            let x1 = x0 + cw;
            // Twin Vanilla flame peaks on left & right halves with deterministic 20 Hz pixel flicker
            let twin = ((c as f32 / cols as f32) * std::f32::consts::TAU).sin().abs();
            let h_seed = ((tick.wrapping_mul(31) ^ (c as u32).wrapping_mul(17)) % 7) as f32 / 6.0;
            let outer_h = 0.34 + twin * 0.30 + h_seed * 0.16;
            let mid_h = outer_h * 0.68;
            let core_h = outer_h * 0.36;
            push_rect(bg_out, x0, -1.0, x1, -1.0 + outer_h, [0.95, 0.34, 0.04, 0.72]);
            push_rect(bg_out, x0, -1.0, x1, -1.0 + mid_h, [0.99, 0.58, 0.08, 0.78]);
            push_rect(bg_out, x0, -1.0, x1, -1.0 + core_h, [1.0, 0.88, 0.26, 0.82]);
        }
    }
    if blindness_strength > 0.01 {
        let a = (blindness_strength * 0.78).clamp(0.0, 0.85);
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.02, 0.03, a]);
    }
    if sleeping_fade > 0.01 {
        let sa = sleeping_fade.clamp(0.0, 0.78);
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.03, 0.08, sa]);
        // Classic Vanilla stone-framed "LEAVE BED" button centered above hotbar
        let bw = (0.64 / safe_aspect).clamp(0.36, 0.56);
        let bh = 0.082;
        let bx0 = -bw * 0.5;
        let bx1 = bw * 0.5;
        let by0 = -0.68;
        let by1 = by0 + bh;
        push_rect(top_out, bx0 - 0.005 / safe_aspect, by0 - 0.005, bx1 + 0.005 / safe_aspect, by1 + 0.005, [0.05, 0.05, 0.06, 0.96]);
        push_rect(top_out, bx0, by0, bx1, by1, [0.46, 0.46, 0.48, 0.96]);
        push_rect(top_out, bx0, by1 - 0.004, bx1, by1, [0.68, 0.68, 0.70, 0.96]);
        push_rect(top_out, bx0, by0, bx1, by0 + 0.004, [0.28, 0.28, 0.30, 0.96]);
        draw_text_centered(top_out, &i18n::t("hud.leaveBed"), 0.0, (by0 + by1) * 0.5, 0.0048, safe_aspect, [0.98, 0.98, 0.98, 1.0]);
    }

    if damage_flash > 0.01 {
        let a = (damage_flash * 0.42).clamp(0.0, 0.45);
        push_rect(bg_out, -1.0, 0.88, 1.0, 1.0, [0.88, 0.10, 0.08, a]);
        push_rect(bg_out, -1.0, -1.0, 1.0, -0.88, [0.88, 0.10, 0.08, a]);
        push_rect(bg_out, -1.0, -0.88, -0.92, 0.88, [0.88, 0.10, 0.08, a]);
        push_rect(bg_out, 0.92, -0.88, 1.0, 0.88, [0.88, 0.10, 0.08, a]);
    }

    // Vanilla renders block-breaking progress via destroy_stage_0..9.png on the block face (no yellow HUD bar).
    let _ = break_progress;

    // Authentic 1:1 Vanilla Minecraft Java GUI Scale 3 (182x22 hotbar, 182x5 XP bar, 9x9 vitals @ 8px step)
    let gp = crate::ui::theme::VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;

    // Crosshair is rendered with Vanilla OneMinusDst inversion in `renderer.rs`

    let (start_x, bar_x1, base_y, bar_y1, slot_step, slot_h) = if theme == UiTheme::Java {
        if let (Some(hb_spr), Some(sel_spr)) = (&inv.hud_sprites.hotbar, &inv.hud_sprites.hotbar_selection) {
            let bar_w = 182.0 * px;
            let bar_h = 22.0 * py;
            let bar_x0 = -bar_w * 0.5;
            let bar_x1 = bar_w * 0.5;
            let bar_y0 = -1.0 + 1.0 * py;
            let bar_y1 = bar_y0 + bar_h;
            let slot_step = 20.0 * px;
            // Splice real 26.4.1 `hotbar.png` at index 0 so it renders BEHIND item icons!
            let mut hb_bg = Vec::with_capacity(hb_spr.tiles.len() * 6);
            push_tiled_gui_sprite(&mut hb_bg, bar_x0, bar_y0, bar_x1, bar_y1, hb_spr, [1.0; 3]);
            tex_out.splice(0..0, hb_bg);
            // Render real 26.4.1 `hotbar_selection.png` (24x23) ON TOP of hotbar
            let sel = inv.selected_slot.min(8);
            let sel_x0 = bar_x0 - px + sel as f32 * slot_step;
            let sel_y0 = bar_y0 - py;
            push_tiled_gui_sprite(tex_out, sel_x0, sel_y0, sel_x0 + 24.0 * px, sel_y0 + 23.0 * py, sel_spr, [1.0; 3]);
            (bar_x0, bar_x1, bar_y0, bar_y1, slot_step, 20.0 * py)
        } else {
            crate::ui::theme::push_mc_hotbar(bg_out, top_out, safe_aspect, inv.selected_slot)
        }
    } else {
        let n = hotbar_icons.len().max(1);
        let sh = 0.095;
        let sw = sh / safe_aspect;
        let gap = sw * 0.14;
        let tw = n as f32 * sw + (n - 1) as f32 * gap;
        let sx = -tw * 0.5;
        let by = -0.92;
        (sx, sx + tw, by, by + sh, sw + gap, sh)
    };
    let slot_w = if theme == UiTheme::Java { 20.0 * px } else { slot_h / safe_aspect };

    let dur_color = |frac: f32| -> [f32; 4] {
        let f = frac.clamp(0.0, 1.0);
        if f >= 0.5 {
            let t = (f - 0.5) * 2.0;
            [0.98 - t * 0.82, 0.92 + t * 0.04, 0.12, 1.0]
        } else {
            let t = f * 2.0;
            [0.98, 0.16 + t * 0.76, 0.12, 1.0]
        }
    };

    for (i, icon) in hotbar_icons.iter().enumerate() {
        if !icon.occupied {
            continue;
        }
        let sx = start_x + if theme == UiTheme::Java { px } else { 0.0 } + i as f32 * slot_step;
        let sy = base_y + if theme == UiTheme::Java { py } else { 0.0 };
        if let Some(frac) = icon.durability {
            if frac < 0.999 {
                let bx0 = sx + 3.5 * px;
                let bx1 = sx + slot_w - 3.5 * px;
                let by0 = sy + 2.0 * py;
                let by1 = by0 + 2.0 * py;
                push_rect(top_out, bx0, by0, bx1, by1, [0.0, 0.0, 0.0, 0.98]);
                let fill_x1 = bx0 + (bx1 - bx0) * frac.clamp(0.0, 1.0);
                push_rect(top_out, bx0, by0 + py, fill_x1, by1, dur_color(frac));
            }
        }
        if icon.count > 1 {
            let txt = format!("{}", icon.count);
            draw_text_right(top_out, &txt, sx + slot_w - 2.0 * px, sy + 3.6 * py, 0.0044, safe_aspect, [0.12, 0.12, 0.12, 0.98]);
            draw_text_right(top_out, &txt, sx + slot_w - 2.7 * px, sy + 4.3 * py, 0.0044, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
        }
    }

    // Off-hand slot: mirrors to right of hotbar when Main Hand = Left (1.9 Vanilla parity)
    if let Some((_, count)) = offhand_slot {
        if count > 0 {
            let (ox0, ox1) = if main_hand_left {
                let x0 = bar_x1 + 7.0 * px;
                (x0, x0 + 22.0 * px)
            } else {
                let x1 = start_x - 7.0 * px;
                (x1 - 22.0 * px, x1)
            };
            let oy0 = base_y;
            let oy1 = bar_y1;
            push_rect(bg_out, ox0, oy0, ox1, oy1, [0.0, 0.0, 0.0, 0.85]);
            push_rect(bg_out, ox0 + px, oy0 + py, ox1 - px, oy1 - py, [0.42, 0.42, 0.43, 0.84]);
            push_rect(bg_out, ox0 + 2.0 * px, oy0 + 2.0 * py, ox1 - 2.0 * px, oy1 - 2.0 * py, [0.11, 0.11, 0.12, 0.72]);
            if let Some(frac) = inv.offhand_durability {
                if frac < 0.999 {
                    let bx0 = ox0 + 3.0 * px;
                    let bx1 = ox1 - 3.0 * px;
                    let by0 = oy0 + 3.0 * py;
                    let by1 = by0 + 2.0 * py;
                    push_rect(top_out, bx0, by0, bx1, by1, [0.0, 0.0, 0.0, 0.98]);
                    let fill_x1 = bx0 + (bx1 - bx0) * frac.clamp(0.0, 1.0);
                    push_rect(top_out, bx0, by0 + py, fill_x1, by1, dur_color(frac));
                }
            }
            if count > 1 {
                let txt = format!("{count}");
                draw_text_right(top_out, &txt, ox1 - 2.5 * px, oy0 + 3.2 * py, 0.0040, safe_aspect, [0.10, 0.10, 0.10, 0.95]);
                draw_text_right(top_out, &txt, ox1 - 3.2 * px, oy0 + 3.8 * py, 0.0040, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
            }
        }
    }

    // Bedrock Edition top-left Position pill
    if theme == UiTheme::Bedrock {
        let pos_txt = format!("{}: {}, {}, {}", i18n::t("hud.position"), player_xyz[0], player_xyz[1], player_xyz[2]);
        let pill_y1 = if inv.mode == GameMode::Survival {
            if inv.has_effect(crate::inventory::StatusEffectKind::Absorption) && inv.armor > 0 {
                0.72
            } else {
                0.80
            }
        } else {
            0.94
        };
        let pill_y0 = pill_y1 - 0.056;
        push_rect(bg_out, -0.97, pill_y0, -0.44, pill_y1, [0.06, 0.08, 0.11, 0.68]);
        draw_text_left(top_out, &pos_txt, -0.945, (pill_y0 + pill_y1) * 0.5, 0.0046, safe_aspect, [0.96, 0.98, 1.0, 0.98]);
    }

    let mut top_bar_y = bar_y1 + 4.0 * py;
    if inv.mode == GameMode::Survival {
        // Authentic 1:1 Vanilla 182×5 GUI-pixel XP Bar flush with Hotbar width (Survival only!)
        let xp_y0 = bar_y1 + 1.0 * py;
        let xp_y1 = xp_y0 + 5.0 * py;
        if let (Some(xp_bg), Some(xp_fg)) = (&inv.hud_sprites.xp_bg, &inv.hud_sprites.xp_progress) {
            push_tiled_gui_sprite(tex_out, start_x, xp_y0, bar_x1, xp_y1, xp_bg, [1.0; 3]);
            push_tiled_gui_sprite_clipped_x(tex_out, start_x, xp_y0, bar_x1, xp_y1, xp_fg, inv.xp_progress, [1.0; 3]);
        } else {
            // Procedural fallback when minecraft.jar is not present
            push_rect(bg_out, start_x, xp_y0, bar_x1, xp_y1, [0.0, 0.0, 0.0, 0.94]);
            push_rect(bg_out, start_x + px, xp_y0 + py, bar_x1 - px, xp_y1 - py, [0.133, 0.188, 0.169, 0.96]);
            let inner_w = (bar_x1 - start_x) - 2.0 * px;
            let fill_w = inner_w * inv.xp_progress.clamp(0.0, 1.0);
            if fill_w > 0.0005 {
                push_rect(bg_out, start_x + px, xp_y0 + py, start_x + px + fill_w, xp_y1 - py, [0.502, 1.0, 0.125, 0.99]);
                push_rect(bg_out, start_x + px, xp_y0 + py, start_x + px + fill_w, xp_y0 + 2.0 * py, [0.298, 0.659, 0.063, 0.99]);
            }
        }
        if inv.xp_level > 0 {
            let lvl_txt = format!("{}", inv.xp_level);
            // Nestled right above XP bar center (slightly overlapping top edge, matching Vanilla!)
            let ly = xp_y1 + 1.0 * py;
            crate::ui::font::draw_text_outlined_centered(
                top_out,
                &lvl_txt,
                0.0,
                ly,
                0.0054,
                safe_aspect,
                [0.502, 1.0, 0.125, 1.0],
                [0.0, 0.0, 0.0, 0.98],
            );
        }

        // Exact Vanilla 9×9 GUI-pixel icons stepping every 8 GUI pixels (1px shared black outline -> 81px total!)
        let icon_h = 9.0 * py;
        let icon_w = 9.0 * px;
        let step_x = 8.0 * px;
        let (hearts_x0, vitals_y, hunger_right_edge, armor_dy) = match theme {
            UiTheme::Java => (start_x, xp_y1 + 2.0 * py, bar_x1, 10.0 * py),
            UiTheme::Bedrock => (-0.96, 0.91, 0.96, -(icon_h + 0.008)),
        };
        if theme == UiTheme::Java {
            top_bar_y = vitals_y + icon_h + 2.0 * py;
        }
        let uv9 = 9.0 / 16.0;
        let hs = &inv.hud_sprites;

        let hp_units = inv.health.round() as i32;
        let heart_tint = if freeze_progress > 0.05 {
            [0.42, 0.86, 1.0] // 1.17 Powder Snow Freezing icy-cyan hearts
        } else if inv.has_effect(crate::inventory::StatusEffectKind::Wither) {
            [0.18, 0.14, 0.14] // Vanilla Wither charcoal-black hearts
        } else if inv.has_effect(crate::inventory::StatusEffectKind::Poison) {
            [0.58, 0.84, 0.24] // Vanilla Poison olive-green hearts
        } else {
            [1.0; 3]
        };
        let jitter_tick = (elapsed_secs * 20.0) as i32;
        for i in 0..10 {
            let hx = hearts_x0 + i as f32 * step_x;
            // Authentic Vanilla <= 2 hearts (±1 GUI px) vertical heartbeat jitter
            let jy = if inv.health <= 4.0 && ((jitter_tick + i * 7) % 3 == 0) {
                py * if (jitter_tick + i) % 2 == 0 { 1.0 } else { -1.0 }
            } else {
                0.0
            };
            let hy = vitals_y + jy;
            let state = (hp_units - i * 2).clamp(0, 2);
            if let (Some(c_tile), Some(f_tile), Some(h_tile)) = (hs.heart_container, hs.heart_full, hs.heart_half) {
                push_tex_rect_uv(tex_out, hx, hy, hx + icon_w, hy + icon_h, 0.0, 0.0, uv9, uv9, c_tile, [1.0; 3]);
                if state >= 2 {
                    push_tex_rect_uv(tex_out, hx, hy, hx + icon_w, hy + icon_h, 0.0, 0.0, uv9, uv9, f_tile, heart_tint);
                } else if state == 1 {
                    push_tex_rect_uv(tex_out, hx, hy, hx + icon_w, hy + icon_h, 0.0, 0.0, uv9, uv9, h_tile, heart_tint);
                }
            } else {
                draw_heart_9x9_tinted(bg_out, hx, hy, icon_h, safe_aspect, state, heart_tint);
            }
        }

        let has_absorption = inv.has_effect(crate::inventory::StatusEffectKind::Absorption);
        let mut left_stack_y = vitals_y;
        if has_absorption {
            let abs_y = left_stack_y + armor_dy;
            left_stack_y = abs_y;
            if theme == UiTheme::Java {
                top_bar_y = top_bar_y.max(abs_y + icon_h + 2.0 * py);
            }
            let abs_tint = [1.0, 0.85, 0.12];
            for i in 0..2 {
                let ax = hearts_x0 + i as f32 * step_x;
                if let (Some(c_tile), Some(f_tile)) = (hs.heart_container, hs.heart_full) {
                    push_tex_rect_uv(tex_out, ax, abs_y, ax + icon_w, abs_y + icon_h, 0.0, 0.0, uv9, uv9, c_tile, [1.0; 3]);
                    push_tex_rect_uv(tex_out, ax, abs_y, ax + icon_w, abs_y + icon_h, 0.0, 0.0, uv9, uv9, f_tile, abs_tint);
                } else {
                    draw_heart_9x9_tinted(bg_out, ax, abs_y, icon_h, safe_aspect, 2, abs_tint);
                }
            }
        }

        if inv.armor > 0 {
            let armor_y = left_stack_y + armor_dy;
            if theme == UiTheme::Java {
                top_bar_y = armor_y + icon_h + 2.0 * py;
            }
            for i in 0..10 {
                let ax = hearts_x0 + i as f32 * step_x;
                let state = (inv.armor as i32 - i * 2).clamp(0, 2);
                if let (Some(e_tile), Some(h_tile), Some(f_tile)) = (hs.armor_empty, hs.armor_half, hs.armor_full) {
                    let tile = if state >= 2 { f_tile } else if state == 1 { h_tile } else { e_tile };
                    push_tex_rect_uv(tex_out, ax, armor_y, ax + icon_w, armor_y + icon_h, 0.0, 0.0, uv9, uv9, tile, [1.0; 3]);
                } else {
                    draw_armor_9x9(bg_out, ax, armor_y, icon_h, safe_aspect, state);
                }
            }
        }

        let hunger_units = inv.hunger.round() as i32;
        for i in 0..10 {
            let fx = hunger_right_edge - icon_w - i as f32 * step_x;
            let state = (hunger_units - i * 2).clamp(0, 2);
            if let (Some(e_tile), Some(h_tile), Some(f_tile)) = (hs.food_empty, hs.food_half, hs.food_full) {
                push_tex_rect_uv(tex_out, fx, vitals_y, fx + icon_w, vitals_y + icon_h, 0.0, 0.0, uv9, uv9, e_tile, [1.0; 3]);
                if state >= 2 {
                    push_tex_rect_uv(tex_out, fx, vitals_y, fx + icon_w, vitals_y + icon_h, 0.0, 0.0, uv9, uv9, f_tile, [1.0; 3]);
                } else if state == 1 {
                    push_tex_rect_uv(tex_out, fx, vitals_y, fx + icon_w, vitals_y + icon_h, 0.0, 0.0, uv9, uv9, h_tile, [1.0; 3]);
                }
            } else {
                draw_hunger_9x9(bg_out, fx, vitals_y, icon_h, safe_aspect, state);
            }
        }

        if inv.air < 19.8 {
            let air_y = vitals_y + armor_dy;
            if theme == UiTheme::Java {
                top_bar_y = top_bar_y.max(air_y + icon_h + 2.0 * py);
            }
            // 1.21.2 Air Bubbles UI: full bubbles + empty bubble outlines + drowning vertical wobble
            let full_bubbles = (inv.air / 2.0).ceil().clamp(0.0, 10.0) as i32;
            let drowning = inv.air <= 4.0;
            for i in 0..10 {
                let bx = hunger_right_edge - icon_w - i as f32 * step_x;
                let wobble_y = if drowning || (i == full_bubbles - 1 && (inv.air % 2.0) < 0.6) {
                    (elapsed_secs * 18.0 + i as f32 * 1.9).sin() * 0.85 * py
                } else {
                    0.0
                };
                let by = air_y + wobble_y;
                if i < full_bubbles {
                    if let Some(a_tile) = hs.air {
                        push_tex_rect_uv(tex_out, bx, by, bx + icon_w, by + icon_h, 0.0, 0.0, uv9, uv9, a_tile, [1.0; 3]);
                    } else {
                        draw_bubble_9x9(bg_out, bx, by, icon_h, safe_aspect);
                    }
                } else {
                    // Empty air bubble state introduced in 1.21.2
                    if let Some(a_tile) = hs.air {
                        push_tex_rect_uv(tex_out, bx, by, bx + icon_w, by + icon_h, 0.0, 0.0, uv9, uv9, a_tile, [0.22, 0.30, 0.38]);
                    } else {
                        let pw = icon_h / safe_aspect / 9.0;
                        let ph = icon_h / 9.0;
                        push_rect(bg_out, bx + 2.0 * pw, by + 2.0 * ph, bx + 7.0 * pw, by + 7.0 * ph, [0.12, 0.22, 0.32, 0.45]);
                    }
                }
            }
        }
    }

    if held_label_alpha > 0.02 {
        let name = crate::i18n::localize_item_name(inv.selected_item_name());
        let a = held_label_alpha.clamp(0.0, 1.0);
        let has_ench = inv.armor_loadout.sharpness > 0
            || inv.armor_loadout.efficiency > 0
            || inv.armor_loadout.power > 0
            || inv.armor_loadout.unbreaking > 0;
        let is_enchanted = has_ench
            && inv.selected_item().map(|d| d.is_tool_shape).unwrap_or(false);
        let (shadow_col, text_col) = if is_enchanted {
            // Authentic Vanilla Aqua (#55FFFF) item title with crisp dark drop shadow
            ([0.05, 0.18, 0.18, a * 0.98], [0.333, 1.0, 1.0, a])
        } else {
            ([0.04, 0.04, 0.05, a * 0.98], [1.0, 1.0, 1.0, a])
        };
        let hy = top_bar_y + 6.0 * py;
        draw_text_centered(top_out, &name, 1.0 * px, hy - 1.0 * py, 0.0052, safe_aspect, shadow_col);
        draw_text_centered(top_out, &name, 0.0, hy, 0.0052, safe_aspect, text_col);
    }
}

/// 1.21.6 "Chase the Skies" Multiplayer Player Locator Bar (renders over the XP bar slot
/// when non-sneaking remote players are present, showing 120-deg directional color markers + up/down arrows).
#[allow(clippy::too_many_arguments)]
pub fn append_locator_bar(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    cam_pos: [f32; 3],
    cam_yaw: f32,
    nametags: &[crate::ui::nametags::NametagEntry],
) {
    if theme != UiTheme::Java || nametags.is_empty() {
        return;
    }
    let visible: Vec<&crate::ui::nametags::NametagEntry> = nametags
        .iter()
        .filter(|t| {
            if t.sneaking || t.label.is_empty() {
                return false;
            }
            let dx = t.world_pos[0] - cam_pos[0];
            let dz = t.world_pos[2] - cam_pos[2];
            dx * dx + dz * dz >= 0.25
        })
        .collect();
    if visible.is_empty() {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let gui_h = 280.0f32;
    let py = 2.0 / gui_h;
    let px = py / safe_aspect;
    let bar_w = 182.0 * px;
    let start_x = -bar_w * 0.5;
    let bar_x1 = start_x + bar_w;
    let bar_y1 = -1.0 + 22.0 * py;
    let loc_y0 = bar_y1 + 1.0 * py;
    let loc_y1 = loc_y0 + 5.0 * py;

    // Dark translucent Locator Bar track + subtle center tick
    push_rect(bg_out, start_x, loc_y0, bar_x1, loc_y1, [0.04, 0.05, 0.07, 0.86]);
    push_rect(bg_out, start_x + px, loc_y0 + py, bar_x1 - px, loc_y1 - py, [0.16, 0.18, 0.22, 0.82]);
    let center_x = (start_x + bar_x1) * 0.5;
    push_rect(top_out, center_x - 0.5 * px, loc_y0, center_x + 0.5 * px, loc_y1, [0.75, 0.78, 0.84, 0.45]);

    let fwd_x = cam_yaw.cos();
    let fwd_z = cam_yaw.sin();
    let half_fov = std::f32::consts::FRAC_PI_3; // 60 deg half-angle -> 120 deg Locator Bar FOV

    for tag in visible {
        let dx = tag.world_pos[0] - cam_pos[0];
        let dy = tag.world_pos[1] - cam_pos[1];
        let dz = tag.world_pos[2] - cam_pos[2];
        let dist = (dx * dx + dz * dz).sqrt();
        let cross = fwd_x * dz - fwd_z * dx;
        let dot = fwd_x * dx + fwd_z * dz;
        let rel_angle = cross.atan2(dot);
        let norm = (rel_angle / half_fov).clamp(-1.0, 1.0);
        let mx = center_x + norm * (bar_w * 0.47);
        let my = (loc_y0 + loc_y1) * 0.5;

        let mut h = 2166136261u32;
        for b in tag.label.bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(16777619);
        }
        let r = 0.35 + ((h & 0xFF) as f32 / 255.0) * 0.65;
        let g = 0.35 + (((h >> 8) & 0xFF) as f32 / 255.0) * 0.65;
        let b = 0.35 + (((h >> 16) & 0xFF) as f32 / 255.0) * 0.65;

        let sz = if dist < 32.0 {
            2.6
        } else if dist < 96.0 {
            2.0
        } else if dist < 180.0 {
            1.5
        } else {
            1.1
        };
        push_rect(top_out, mx - (sz + 0.6) * px, my - (sz + 0.6) * py, mx + (sz + 0.6) * px, my + (sz + 0.6) * py, [0.0, 0.0, 0.0, 0.92]);
        push_rect(top_out, mx - sz * px, my - sz * py, mx + sz * px, my + sz * py, [r, g, b, 1.0]);

        if dy > 10.0 {
            push_rect(top_out, mx - 1.2 * px, loc_y1 + 0.6 * py, mx + 1.2 * px, loc_y1 + 2.0 * py, [r, g, b, 0.95]);
        } else if dy < -10.0 {
            push_rect(top_out, mx - 1.2 * px, loc_y0 - 2.0 * py, mx + 1.2 * px, loc_y0 - 0.6 * py, [r, g, b, 0.95]);
        }
    }
}

pub fn append_status_effects(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    effects: &[ActiveEffect],
    elapsed_secs: f32,
    theme: UiTheme,
) {
    if effects.is_empty() {
        return;
    }
    let safe_aspect = aspect.max(0.5);

    if theme == UiTheme::Java {
        // Authentic Vanilla Java top-right 24x24 square stone-framed status effect badges (+ <10s blink)
        let tile_h = 0.105;
        let tile_w = tile_h / safe_aspect;
        let gap_x = tile_w * 0.16;
        let top_y = 0.96;
        let mut right_x = 0.97;

        for eff in effects {
            let blink = if eff.remaining_secs < 10.0 {
                0.35 + 0.65 * (elapsed_secs * 6.5).sin().abs()
            } else {
                1.0
            };
            let x1 = right_x;
            let x0 = x1 - tile_w;
            let y1 = top_y;
            let y0 = y1 - tile_h;
            let bx = 0.004 / safe_aspect;
            let by = 0.004;
            let col = eff.kind.color();

            // Stone-framed dark square badge
            push_rect(bg_out, x0 - bx, y0 - by, x1 + bx, y1 + by, [0.46, 0.46, 0.48, 0.92 * blink]);
            push_rect(bg_out, x0, y0, x1, y1, [0.13, 0.13, 0.15, 0.92 * blink]);
            // Centered colored effect emblem
            let em_x = tile_w * 0.24;
            let em_y = tile_h * 0.26;
            push_rect(top_out, x0 + em_x, y0 + em_y + tile_h * 0.06, x1 - em_x, y1 - em_y * 0.75, [col[0], col[1], col[2], 0.96 * blink]);
            let abbr: String = eff.kind.label().chars().take(2).collect();
            draw_text_centered(top_out, &abbr, (x0 + x1) * 0.5, (y0 + y1) * 0.5 + tile_h * 0.04, 0.0034, safe_aspect, [0.06, 0.06, 0.08, 0.95 * blink]);

            let secs = eff.remaining_secs.ceil().max(0.0) as u32;
            let timer = format!("{}:{:02}", secs / 60, secs % 60);
            draw_text_centered(top_out, &timer, (x0 + x1) * 0.5, y0 - 0.016, 0.0032, safe_aspect, [0.95, 0.96, 0.98, 0.95 * blink]);
            right_x -= tile_w + gap_x;
        }
        return;
    }

    let card_w = 0.42;
    let card_h = 0.064;
    let right_x = 0.97;
    let mut top_y = 0.95;

    for eff in effects {
        let y0 = top_y - card_h;
        let x0 = right_x - card_w;
        let col = eff.kind.color();
        push_rect(bg_out, x0, y0, right_x, top_y, [0.06, 0.08, 0.12, 0.78]);
        push_rect(bg_out, x0, y0, x0 + 0.012 / safe_aspect, top_y, [col[0], col[1], col[2], 0.98]);

        let secs = eff.remaining_secs.ceil().max(0.0) as u32;
        let timer = format!("{}:{:02}", secs / 60, secs % 60);
        draw_text_left(top_out, eff.kind.label(), x0 + 0.024 / safe_aspect, (y0 + top_y) * 0.5, 0.0046, safe_aspect, [0.94, 0.96, 0.99, 0.98]);
        draw_text_right(top_out, &timer, right_x - 0.018 / safe_aspect, (y0 + top_y) * 0.5, 0.0046, safe_aspect, [col[0], col[1], col[2], 1.0]);
        top_y -= card_h + 0.014;
    }
}

pub fn build_loading_geometry(
    aspect: f32,
    progress: f32,
    stage: &str,
    detail: &str,
    elapsed_secs: f32,
    alpha: f32,
) -> Vec<HudVertex> {
    let mut out = Vec::with_capacity(6144);
    let safe_aspect = aspect.max(0.5);
    let p = progress.clamp(0.0, 1.0);
    let a = alpha.clamp(0.0, 1.0);
    let is_error = stage.contains("FAILED") || stage.contains("失败") || stage.contains("ERROR");

    // HMCL-style clean dark slate background (never reveals any fake game world)
    push_rect(&mut out, -1.0, -1.0, 1.0, 1.0, [0.095, 0.110, 0.138, a]);
    push_rect(&mut out, -1.0, 0.78, 1.0, 1.0, [0.070, 0.082, 0.106, a]);

    // Centered HMCL download status card
    let card_w = 1.24_f32.min(1.82);
    let card_x0 = -card_w * 0.5;
    let card_x1 = card_w * 0.5;
    let card_y0 = -0.58;
    let card_y1 = 0.62;
    let bx = 0.005 / safe_aspect;
    let by = 0.005;

    let accent = if is_error {
        [0.92, 0.28, 0.28, a]
    } else if p >= 0.99 {
        [0.24, 0.80, 0.46, a]
    } else {
        [0.24, 0.56, 0.96, a]
    };

    // Card outer border + body + top accent bar
    push_rect(&mut out, card_x0 - bx, card_y0 - by, card_x1 + bx, card_y1 + by, [0.22, 0.26, 0.34, 0.96 * a]);
    push_rect(&mut out, card_x0, card_y0, card_x1, card_y1, [0.135, 0.155, 0.192, 0.98 * a]);
    push_rect(&mut out, card_x0, card_y1 - 0.018, card_x1, card_y1, accent);

    // Header title + subtitle
    draw_text_fitted_left(
        &mut out,
        "RustCraft 资源完整性检测与自动下载",
        card_x0 + 0.05,
        card_y1 - 0.09,
        card_w - 0.10,
        0.0076,
        safe_aspect,
        [0.96, 0.98, 1.0, a],
    );
    draw_text_fitted_left(
        &mut out,
        "统一目录 assets/  |  官方 Mojang 清单 + SHA-1 / SHA-256 校验",
        card_x0 + 0.05,
        card_y1 - 0.175,
        card_w - 0.10,
        0.0046,
        safe_aspect,
        [0.60, 0.68, 0.78, 0.94 * a],
    );

    // 3 Unified Asset Module Status Rows (HMCL task checklist)
    let client_status = if is_error && p < 0.14 {
        ("失败", [0.95, 0.36, 0.36, a])
    } else if p >= 0.14 {
        ("已完成", [0.34, 0.86, 0.52, a])
    } else if stage.contains("TEXTURE") || stage.contains("MANIFEST") {
        ("下载中...", [0.38, 0.72, 1.0, a])
    } else {
        ("等待中", [0.58, 0.64, 0.72, a])
    };

    let server_status = if is_error && (0.14..0.22).contains(&p) {
        ("失败", [0.95, 0.36, 0.36, a])
    } else if p >= 0.22 {
        ("已完成", [0.34, 0.86, 0.52, a])
    } else if stage.contains("SERVER") {
        ("下载中...", [0.38, 0.72, 1.0, a])
    } else {
        ("等待中", [0.58, 0.64, 0.72, a])
    };

    let audio_status = if is_error && p >= 0.22 {
        ("失败", [0.95, 0.36, 0.36, a])
    } else if p >= 0.30 {
        ("已完成", [0.34, 0.86, 0.52, a])
    } else if stage.contains("AUDIO") {
        ("下载中...", [0.38, 0.72, 1.0, a])
    } else {
        ("等待中", [0.58, 0.64, 0.72, a])
    };

    let rows: [(&str, (&str, [f32; 4])); 3] = [
        ("1. 原版客户端材质与全景  (assets/minecraft.jar)", client_status),
        ("2. 本地 Java 单人服务端  (assets/server/server.jar)", server_status),
        ("3. 原版音效与背景音乐  (assets/sounds/music/)", audio_status),
    ];

    let mut ry = card_y1 - 0.27;
    for (label, (st_txt, st_col)) in rows {
        push_rect(&mut out, card_x0 + 0.045, ry - 0.052, card_x1 - 0.045, ry + 0.052, [0.105, 0.122, 0.155, 0.95 * a]);
        push_rect(&mut out, card_x0 + 0.045, ry - 0.052, card_x0 + 0.055, ry + 0.052, st_col);
        draw_text_fitted_left(
            &mut out,
            label,
            card_x0 + 0.08,
            ry,
            card_w - 0.34,
            0.0052,
            safe_aspect,
            [0.90, 0.93, 0.97, a],
        );
        draw_text_right(&mut out, st_txt, card_x1 - 0.075, ry, 0.0050, safe_aspect, st_col);
        ry -= 0.135;
    }

    // Overall HMCL progress bar
    let bar_x0 = card_x0 + 0.05;
    let bar_x1 = card_x1 - 0.05;
    let bar_y0 = card_y0 + 0.20;
    let bar_y1 = bar_y0 + 0.052;
    let bar_w = bar_x1 - bar_x0;

    draw_text_fitted_left(&mut out, stage, bar_x0, bar_y1 + 0.048, bar_w * 0.78, 0.0056, safe_aspect, [0.94, 0.96, 0.99, a]);
    draw_text_right(&mut out, &format!("{:.0}%", p * 100.0), bar_x1, bar_y1 + 0.048, 0.0058, safe_aspect, accent);

    push_rect(&mut out, bar_x0 - bx, bar_y0 - by, bar_x1 + bx, bar_y1 + by, [0.26, 0.32, 0.42, 0.95 * a]);
    push_rect(&mut out, bar_x0, bar_y0, bar_x1, bar_y1, [0.08, 0.095, 0.125, 0.98 * a]);

    let fill_x1 = bar_x0 + bar_w * p;
    if p > 0.002 {
        push_rect(&mut out, bar_x0, bar_y0, fill_x1, bar_y1, accent);
        if !is_error {
            let sweep_phase = (elapsed_secs * 0.90).fract();
            let sweep_w = 0.16;
            let sx0 = (bar_x0 - sweep_w + sweep_phase * (bar_w + sweep_w * 2.0)).max(bar_x0);
            let sx1 = (sx0 + sweep_w).min(fill_x1);
            if sx1 > sx0 {
                push_rect(&mut out, sx0, bar_y0, sx1, bar_y1, [1.0, 1.0, 1.0, 0.24 * a]);
            }
        }
    }

    // Current file / error detail line
    let detail_col = if is_error {
        [0.98, 0.56, 0.56, a]
    } else {
        [0.68, 0.75, 0.84, 0.95 * a]
    };
    draw_text_fitted_left(&mut out, detail, bar_x0, bar_y0 - 0.065, bar_w, 0.0048, safe_aspect, detail_col);

    if is_error {
        draw_text_centered(
            &mut out,
            "按 R 键重新下载  |  按 ESC 退出  (支持设置 HTTPS_PROXY / RUSTCRAFT_PROXY 代理)",
            0.0,
            card_y0 + 0.055,
            0.0048,
            safe_aspect,
            [1.0, 0.86, 0.45, a],
        );
    } else {
        draw_text_centered(
            &mut out,
            "资源未就绪前不会加载游戏窗口，下载并校验完成后自动进入主菜单",
            0.0,
            card_y0 + 0.055,
            0.0045,
            safe_aspect,
            [0.54, 0.62, 0.72, 0.92 * a],
        );
    }

    out
}

/// Runtime chat appearance & filtering configuration from Vanilla Chat Settings.
#[derive(Copy, Clone, Debug)]
pub struct ChatRenderConfig {
    /// `0 = Shown`, `1 = Commands Only`, `2 = Hidden`
    pub visibility: u8,
    /// `10..=100`%
    pub text_opacity: u8,
    /// `0..=100`%
    pub bg_opacity: u8,
    /// `0..=100`%
    pub line_spacing: u8,
}

impl Default for ChatRenderConfig {
    fn default() -> Self {
        Self { visibility: 0, text_opacity: 100, bg_opacity: 50, line_spacing: 0 }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn append_chat_overlay(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    messages: &[(String, f32)],
    chat_open: bool,
    chat_input: &str,
    chat_suggestions: &[String],
    chat_suggestion_idx: usize,
    chat_scroll: usize,
    elapsed_secs: f32,
    theme: UiTheme,
) {
    append_chat_overlay_configured(
        out, aspect, messages, chat_open, chat_input, chat_suggestions,
        chat_suggestion_idx, chat_scroll, elapsed_secs, theme, ChatRenderConfig::default(),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn append_chat_overlay_configured(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    messages: &[(String, f32)],
    chat_open: bool,
    chat_input: &str,
    chat_suggestions: &[String],
    chat_suggestion_idx: usize,
    chat_scroll: usize,
    elapsed_secs: f32,
    theme: UiTheme,
    cfg: ChatRenderConfig,
) {
    if cfg.visibility == 2 && !chat_open {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let px_h = 0.0052;
    let spacing_mult = 1.0 + (cfg.line_spacing.min(100) as f32 / 100.0) * 0.65;
    let line_h = px_h * 10.5 * spacing_mult;
    let left_x = -0.96;
    let box_w = if theme == UiTheme::Bedrock { 1.02 } else { 0.92 };
    // Java Edition: classic bottom-left chat; Bedrock Edition: upper-left chat (clear of touch stick)
    let base_y = if theme == UiTheme::Bedrock { 0.06 } else { -0.58 };

    let skip_n = if chat_open { chat_scroll } else { 0 };
    let visible: Vec<&(String, f32)> = messages
        .iter()
        .rev()
        .filter(|(msg, alpha)| {
            if !(chat_open || *alpha > 0.02) {
                return false;
            }
            if cfg.visibility == 1 && !chat_open {
                !msg.trim_start().starts_with('<')
            } else {
                true
            }
        })
        .skip(skip_n)
        .take(8)
        .collect();

    let text_alpha_scale = (cfg.text_opacity.clamp(10, 100) as f32) / 100.0;
    let bg_alpha_scale = (cfg.bg_opacity.min(100) as f32) / 100.0;

    if !visible.is_empty() {
        let total_h = visible.len() as f32 * line_h + 0.025;
        let bg_alpha = (if chat_open { 0.85 } else { 0.72 }) * bg_alpha_scale;
        if bg_alpha > 0.01 {
            push_rect(out, left_x - 0.015, base_y, left_x + box_w, base_y + total_h, [0.0, 0.0, 0.0, bg_alpha]);
        }
        for (idx, (msg, alpha)) in visible.iter().enumerate() {
            let a = (if chat_open { 0.96 } else { *alpha }) * text_alpha_scale;
            let cy = base_y + 0.016 + idx as f32 * line_h + line_h * 0.35;
            let trimmed: String = msg.chars().take(66).collect();
            // Highlight Vanilla Advancement brackets [Stone Age] in bright green (§a)
            let formatted = if !trimmed.contains('§')
                && (trimmed.to_ascii_lowercase().contains("advancement")
                    || trimmed.to_ascii_lowercase().contains("achievement"))
            {
                if let (Some(l), Some(r)) = (trimmed.find('['), trimmed.rfind(']')) {
                    if r > l {
                        format!("{}§a{}§r{}", &trimmed[..l], &trimmed[l..=r], &trimmed[r + 1..])
                    } else {
                        trimmed.clone()
                    }
                } else {
                    trimmed.clone()
                }
            } else {
                trimmed.clone()
            };
            // 1.19.1 Chat Trust Status 2px left-edge colored indicator bar
            let trust_col = if trimmed.contains("[Not Secure]") || trimmed.contains("Modified") {
                [0.95, 0.62, 0.18, a]
            } else if trimmed.starts_with('<') {
                [0.28, 0.76, 0.98, a]
            } else {
                [0.56, 0.60, 0.66, a * 0.88]
            };
            push_rect(out, left_x - 0.015, cy - line_h * 0.42, left_x - 0.009, cy + line_h * 0.42, trust_col);
            draw_text_left(out, &trimmed, left_x + 0.002 / safe_aspect, cy - 0.002, px_h, safe_aspect, [0.04, 0.04, 0.05, a * 0.85]);
            draw_text_left(out, &formatted, left_x, cy, px_h, safe_aspect, [0.96, 0.97, 0.99, a]);
        }
        // 1.19.1 Right-edge chat scrollbar when chat is open & history exceeds visible rows
        if chat_open && messages.len() > 8 {
            let max_scroll = messages.len().saturating_sub(8) as f32;
            let frac = (chat_scroll as f32 / max_scroll.max(1.0)).clamp(0.0, 1.0);
            let track_x0 = left_x + box_w - 0.012;
            let track_x1 = left_x + box_w - 0.003;
            push_rect(out, track_x0, base_y + 0.006, track_x1, base_y + total_h - 0.006, [0.18, 0.20, 0.24, 0.72]);
            let thumb_h = ((8.0 / messages.len() as f32) * (total_h - 0.016)).max(0.035);
            let thumb_y0 = base_y + 0.008 + frac * ((total_h - 0.016) - thumb_h).max(0.0);
            push_rect(out, track_x0, thumb_y0, track_x1, thumb_y0 + thumb_h, [0.76, 0.82, 0.90, 0.92]);
        }
    }

    if chat_open {
        let in_y0 = base_y - 0.085;
        let in_y1 = base_y - 0.018;
        push_rect(out, left_x - 0.015, in_y0, left_x + box_w, in_y1, [0.06, 0.09, 0.13, 0.88]);
        push_rect(out, left_x - 0.015, in_y0, left_x + box_w, in_y0 + 0.004, [0.35, 0.82, 0.55, 0.95]);
        let cursor = if ((elapsed_secs * 2.5) as u32) % 2 == 0 { "_" } else { " " };
        let raw_trimmed: String = chat_input.chars().rev().take(62).collect::<String>().chars().rev().collect();
        let display = if raw_trimmed.starts_with('/') {
            format!("§7> {}§r{cursor}", format_brigadier_command(&raw_trimmed))
        } else {
            format!("> {raw_trimmed}{cursor}")
        };
        draw_text_left(out, &display, left_x, (in_y0 + in_y1) * 0.5, px_h, safe_aspect, [0.95, 0.98, 0.96, 1.0]);

        // Java-style Tab-Completion popup above chat input
        if !chat_suggestions.is_empty() {
            let max_show = chat_suggestions.len().min(6);
            let sug_h = max_show as f32 * line_h + 0.02;
            let sug_y0 = in_y1 + 0.008;
            let sug_y1 = sug_y0 + sug_h;
            let sug_w = 0.62;
            push_rect(out, left_x - 0.015, sug_y0, left_x + sug_w, sug_y1, [0.04, 0.05, 0.08, 0.92]);
            push_rect(out, left_x - 0.015, sug_y1 - 0.004, left_x + sug_w, sug_y1, [0.42, 0.85, 0.58, 0.90]);
            for (i, s) in chat_suggestions.iter().take(max_show).enumerate() {
                let row_y = sug_y0 + 0.014 + i as f32 * line_h + line_h * 0.35;
                let selected = i == (chat_suggestion_idx % max_show);
                if selected {
                    push_rect(out, left_x - 0.010, row_y - line_h * 0.42, left_x + sug_w - 0.005, row_y + line_h * 0.42, [0.22, 0.48, 0.34, 0.65]);
                }
                let col = if selected { [0.98, 0.96, 0.48, 1.0] } else { [0.85, 0.90, 0.94, 0.92] };
                let label: String = s.chars().take(34).collect();
                draw_text_left(out, &label, left_x, row_y, px_h * 0.92, safe_aspect, col);
            }
        }
    }
}

pub fn append_debug_hud(out: &mut Vec<HudVertex>, aspect: f32, lines: &[String], theme: UiTheme, right_top_offset: f32) {
    if lines.is_empty() {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let px_h = 0.0048;
    let line_h = px_h * 10.5;
    let left_x = -0.96;
    let top_y = 0.95;

    if theme == UiTheme::Java {
        // Authentic Vanilla Java dual-column F3 overlay (left column + right-aligned "R|" hardware/chunk column)
        let char_w = (px_h * 6.0) / safe_aspect;
        let pad_x = 0.008 / safe_aspect;
        let mut left_idx = 0usize;
        let mut right_idx = 0usize;
        for line in lines {
            if let Some(r_text) = line.strip_prefix("R|") {
                let r_char_w = (px_h * 5.2) / safe_aspect;
                let cy = (top_y - right_top_offset) - 0.025 - right_idx as f32 * line_h;
                let lw = (r_text.chars().count() as f32 * r_char_w + pad_x * 2.0).min(0.95);
                let rx1 = 0.975;
                let rx0 = rx1 - lw;
                push_rect(out, rx0, cy - line_h * 0.46, rx1, cy + line_h * 0.48, [0.10, 0.10, 0.12, 0.58]);
                let col = if right_idx == 0 { [0.96, 0.96, 0.98, 0.98] } else { [0.88, 0.91, 0.95, 0.95] };
                draw_text_left(out, r_text, rx0 + pad_x, cy, px_h, safe_aspect, col);
                right_idx += 1;
            } else {
                let cy = top_y - 0.025 - left_idx as f32 * line_h;
                let lw = (line.chars().count() as f32 * char_w + pad_x * 2.0).min(1.25);
                push_rect(out, left_x - pad_x, cy - line_h * 0.46, left_x + lw, cy + line_h * 0.48, [0.10, 0.10, 0.12, 0.58]);
                let col = if left_idx == 0 { [0.45, 0.96, 0.62, 0.98] } else { [0.90, 0.92, 0.95, 0.96] };
                draw_text_left(out, line, left_x, cy, px_h, safe_aspect, col);
                left_idx += 1;
            }
        }
        return;
    }

    let box_h = lines.len() as f32 * line_h + 0.03;
    let box_w = 1.18;
    push_rect(out, left_x - 0.015, top_y - box_h, left_x + box_w, top_y + 0.01, [0.05, 0.07, 0.10, 0.62]);
    for (i, line) in lines.iter().enumerate() {
        let cy = top_y - 0.025 - i as f32 * line_h;
        let col = if i == 0 { [0.45, 0.92, 0.62, 0.98] } else { [0.88, 0.92, 0.96, 0.94] };
        draw_text_left(out, line, left_x, cy, px_h, safe_aspect, col);
    }
}

/// 1.13 Brigadier command syntax highlighter: colors valid command roots gray/white,
/// arguments by Brigadier slot palette (§b/§e/§a/§d/§6), and unknown commands red (§c).
pub fn format_brigadier_command(input: &str) -> String {
    let Some(rest) = input.strip_prefix('/') else {
        return input.to_owned();
    };
    const KNOWN_CMDS: &[&str] = &[
        "help", "tp", "teleport", "gamemode", "time", "weather", "give", "setblock", "fill",
        "summon", "kill", "effect", "clear", "xp", "experience", "seed", "locate", "gamerule",
        "difficulty", "spawnpoint", "setworldspawn", "say", "msg", "tell", "w", "me", "list",
        "ban", "kick", "op", "deop", "whitelist", "stop", "save-all", "reload", "waypoint",
        "dialog", "tick", "fly", "speed", "locatebiome", "enchant", "advancement", "recipe",
        "scoreboard", "team", "worldborder", "title", "playsound", "particle", "data",
    ];
    const ARG_COLORS: [&str; 5] = ["§b", "§e", "§a", "§d", "§6"];
    let mut out = String::with_capacity(input.len() + 24);
    out.push_str("§7/");
    let mut first = true;
    let mut arg_idx = 0usize;
    let mut cmd_valid = true;
    for (idx, part) in rest.split(' ').enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        if first {
            first = false;
            let lc = part.to_ascii_lowercase();
            cmd_valid = lc.is_empty() || KNOWN_CMDS.iter().any(|&c| c == lc || c.starts_with(&lc));
            if cmd_valid {
                out.push_str("§f");
            } else {
                out.push_str("§c");
            }
            out.push_str(part);
        } else {
            if !cmd_valid {
                out.push_str("§c");
            } else {
                out.push_str(ARG_COLORS[arg_idx % ARG_COLORS.len()]);
                arg_idx += 1;
            }
            out.push_str(part);
        }
    }
    out
}

#[cfg(test)]
mod brigadier_tests {
    use super::format_brigadier_command;

    #[test]
    fn brigadier_highlights_known_and_unknown_commands() {
        let ok = format_brigadier_command("/tp @s 0 64 0");
        assert!(ok.contains("§ftp"));
        assert!(ok.contains("§b@s"));
        assert!(ok.contains("§e0"));
        let bad = format_brigadier_command("/notarealcmd 123");
        assert!(bad.contains("§cnotarealcmd"));
    }
}

#[cfg(test)]
mod v68_chat_tests {
    use super::*;

    #[test]
    fn chat_visibility_hidden_and_commands_only_filter() {
        let msgs = vec![
            ("<Steve> hello".to_owned(), 1.0),
            ("[System] Saved".to_owned(), 1.0),
        ];
        let mut v_hidden = Vec::new();
        append_chat_overlay_configured(
            &mut v_hidden, 16.0 / 9.0, &msgs, false, "", &[], 0, 0, 1.0, UiTheme::Java,
            ChatRenderConfig { visibility: 2, ..Default::default() },
        );
        assert!(v_hidden.is_empty());

        let mut v_cmd = Vec::new();
        append_chat_overlay_configured(
            &mut v_cmd, 16.0 / 9.0, &msgs, false, "", &[], 0, 0, 1.0, UiTheme::Java,
            ChatRenderConfig { visibility: 1, ..Default::default() },
        );
        let mut v_all = Vec::new();
        append_chat_overlay_configured(
            &mut v_all, 16.0 / 9.0, &msgs, false, "", &[], 0, 0, 1.0, UiTheme::Java,
            ChatRenderConfig { visibility: 0, ..Default::default() },
        );
        assert!(!v_cmd.is_empty());
        assert!(v_cmd.len() < v_all.len());
    }
}
