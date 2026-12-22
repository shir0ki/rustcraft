//! In-game HUD rendering: loading screen, 1:1 Survival vitals (hearts, armor, hunger,
//! air bubbles, XP bar, hotbar counts, mining progress), status effects, chat & F3 debug.

use crate::inventory::{ActiveEffect, GameMode, PlayerInventory};
use crate::renderer::{HotbarIcon, HudVertex};
use crate::ui::theme::UiTheme;
use crate::i18n;
use crate::ui::font::{
    draw_armor_9x9, draw_bubble_9x9, draw_heart_9x9, draw_hunger_9x9,
    draw_text_centered, draw_text_left, draw_text_right, push_rect,
};

#[allow(clippy::too_many_arguments)]
pub fn append_survival_hud(
    bg_out: &mut Vec<HudVertex>,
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

    // Compact mining progress bar directly below crosshair when holding left-click in Survival
    if break_progress > 0.01 {
        let bw = 0.11 / safe_aspect;
        let bh = 0.011;
        let y0 = -0.052;
        push_rect(top_out, -bw - 0.004 / safe_aspect, y0 - 0.003, bw + 0.004 / safe_aspect, y0 + bh + 0.003, [0.05, 0.06, 0.08, 0.85]);
        push_rect(top_out, -bw, y0, -bw + bw * 2.0 * break_progress.clamp(0.0, 1.0), y0 + bh, [0.95, 0.82, 0.28, 0.96]);
    }

    // Authentic 1:1 Vanilla Minecraft Java GUI Scale 3 (182x22 hotbar, 182x5 XP bar, 9x9 vitals @ 8px step)
    let gp = crate::ui::theme::VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;

    // Classic 9x9 white crosshair '+' centered on screen
    let ch_len = 5.0;
    push_rect(top_out, -ch_len * px, -0.5 * py, ch_len * px, 0.5 * py, [0.96, 0.96, 0.96, 0.85]);
    push_rect(top_out, -0.5 * px, -ch_len * py, 0.5 * px, ch_len * py, [0.96, 0.96, 0.96, 0.85]);

    let (start_x, bar_x1, base_y, bar_y1, slot_step, slot_h) = if theme == UiTheme::Java {
        crate::ui::theme::push_mc_hotbar(bg_out, top_out, safe_aspect, inv.selected_slot)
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
                let bx0 = sx + 2.0 * px;
                let bx1 = sx + slot_w - 2.0 * px;
                let by0 = sy + 2.0 * py;
                let by1 = by0 + 2.0 * py;
                push_rect(top_out, bx0, by0, bx1, by1, [0.0, 0.0, 0.0, 0.98]);
                let fill_x1 = bx0 + (bx1 - bx0) * frac.clamp(0.0, 1.0);
                push_rect(top_out, bx0, by0 + py, fill_x1, by1, dur_color(frac));
            }
        }
        if icon.count > 1 {
            let txt = format!("{}", icon.count);
            draw_text_right(top_out, &txt, sx + slot_w - 1.5 * px, sy + 2.8 * py, 0.0040, safe_aspect, [0.10, 0.10, 0.10, 0.95]);
            draw_text_right(top_out, &txt, sx + slot_w - 2.2 * px, sy + 3.4 * py, 0.0040, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
        }
    }

    // Off-hand slot (left of hotbar, shown when holding shield/torch/totem in off-hand)
    if let Some((_, count)) = offhand_slot {
        if count > 0 {
            let ox1 = start_x - 7.0 * px;
            let ox0 = ox1 - 22.0 * px;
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

    // Authentic 1:1 Vanilla 182×5 GUI-pixel XP Bar flush with Hotbar width
    let xp_y0 = bar_y1 + 3.0 * py;
    let xp_y1 = xp_y0 + 5.0 * py;
    // Outer 1px black border
    push_rect(bg_out, start_x, xp_y0, bar_x1, xp_y1, [0.0, 0.0, 0.0, 0.94]);
    // Dark green empty track (#2B491A)
    push_rect(bg_out, start_x + px, xp_y0 + py, bar_x1 - px, xp_y1 - py, [0.169, 0.286, 0.102, 0.94]);
    let inner_w = (bar_x1 - start_x) - 2.0 * px;
    let fill_w = inner_w * inv.xp_progress.clamp(0.0, 1.0);
    if fill_w > 0.0005 {
        // Bright Vanilla XP lime (#80FF20) with darker bottom pixel row (#4CA810)
        push_rect(bg_out, start_x + px, xp_y0 + py, start_x + px + fill_w, xp_y1 - py, [0.49, 0.96, 0.14, 0.99]);
        push_rect(bg_out, start_x + px, xp_y0 + py, start_x + px + fill_w, xp_y0 + 2.0 * py, [0.28, 0.64, 0.08, 0.98]);
    }
    // 18 subtle vertical tick notches
    for seg in 1..18 {
        let nx = start_x + px + inner_w * (seg as f32 / 18.0);
        push_rect(bg_out, nx, xp_y0 + py, nx + 0.8 * px, xp_y1 - py, [0.05, 0.10, 0.04, 0.55]);
    }
    if inv.xp_level > 0 {
        let lvl_txt = format!("{}", inv.xp_level);
        let ly = xp_y1 + 2.0 * py;
        crate::ui::font::draw_text_outlined_centered(
            top_out,
            &lvl_txt,
            0.0,
            ly,
            0.0056,
            safe_aspect,
            [0.50, 1.0, 0.125, 1.0],
            [0.0, 0.0, 0.0, 0.98],
        );
    }

    // Bedrock Edition top-left Position pill
    if theme == UiTheme::Bedrock {
        let pos_txt = format!("{}: {}, {}, {}", i18n::t("hud.position"), player_xyz[0], player_xyz[1], player_xyz[2]);
        let pill_y1 = if inv.mode == GameMode::Survival { 0.80 } else { 0.94 };
        let pill_y0 = pill_y1 - 0.056;
        push_rect(bg_out, -0.97, pill_y0, -0.44, pill_y1, [0.06, 0.08, 0.11, 0.68]);
        draw_text_left(top_out, &pos_txt, -0.945, (pill_y0 + pill_y1) * 0.5, 0.0046, safe_aspect, [0.96, 0.98, 1.0, 0.98]);
    }

    let mut top_bar_y = xp_y1 + 3.0 * py;
    if inv.mode == GameMode::Survival {
        // Exact Vanilla 9×9 GUI-pixel icons stepping every 8 GUI pixels (1px shared black outline -> 81px total!)
        let icon_h = 9.0 * py;
        let icon_w = 9.0 * px;
        let step_x = 8.0 * px;
        let (hearts_x0, vitals_y, hunger_right_edge, armor_dy) = match theme {
            UiTheme::Java => (start_x, xp_y1 + 3.0 * py, bar_x1, 10.0 * py),
            UiTheme::Bedrock => (-0.96, 0.91, 0.96, -(icon_h + 0.008)),
        };
        if theme == UiTheme::Java {
            top_bar_y = vitals_y + icon_h + 2.0 * py;
        }

        let hp_units = inv.health.round() as i32;
        for i in 0..10 {
            let hx = hearts_x0 + i as f32 * step_x;
            let state = (hp_units - i * 2).clamp(0, 2);
            draw_heart_9x9(bg_out, hx, vitals_y, icon_h, safe_aspect, state);
        }

        if inv.armor > 0 {
            let armor_y = vitals_y + armor_dy;
            if theme == UiTheme::Java {
                top_bar_y = armor_y + icon_h + 2.0 * py;
            }
            for i in 0..10 {
                let ax = hearts_x0 + i as f32 * step_x;
                let state = (inv.armor as i32 - i * 2).clamp(0, 2);
                draw_armor_9x9(bg_out, ax, armor_y, icon_h, safe_aspect, state);
            }
        }

        let hunger_units = inv.hunger.round() as i32;
        for i in 0..10 {
            let fx = hunger_right_edge - icon_w - i as f32 * step_x;
            let state = (hunger_units - i * 2).clamp(0, 2);
            draw_hunger_9x9(bg_out, fx, vitals_y, icon_h, safe_aspect, state);
        }

        if inv.air < 19.8 {
            let air_y = vitals_y + armor_dy;
            if theme == UiTheme::Java {
                top_bar_y = top_bar_y.max(air_y + icon_h + 2.0 * py);
            }
            let bubbles = (inv.air / 2.0).ceil() as i32;
            for i in 0..bubbles.clamp(0, 10) {
                let bx = hunger_right_edge - icon_w - i as f32 * step_x;
                draw_bubble_9x9(bg_out, bx, air_y, icon_h, safe_aspect);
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
            // Authentic Vanilla Aqua (#55FFFF) item title for enchanted items
            ([0.08, 0.25, 0.25, a * 0.90], [0.333, 1.0, 1.0, a])
        } else {
            ([0.04, 0.05, 0.07, a * 0.85], [0.96, 0.98, 1.0, a])
        };
        draw_text_centered(top_out, &name, 0.002, top_bar_y + 0.018, 0.0052, safe_aspect, shadow_col);
        draw_text_centered(top_out, &name, 0.0, top_bar_y + 0.020, 0.0052, safe_aspect, text_col);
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
    let mut out = Vec::with_capacity(4096);
    let safe_aspect = aspect.max(0.5);
    let p = progress.clamp(0.0, 1.0);
    let a = alpha.clamp(0.0, 1.0);

    push_rect(&mut out, -1.0, -1.0, 1.0, 1.0, [0.065, 0.078, 0.105, a]);
    push_rect(&mut out, -1.0, -0.35, 1.0, 0.35, [0.085, 0.105, 0.145, a]);
    push_rect(&mut out, -1.0, -0.02, 1.0, 0.02, [0.11, 0.24, 0.18, 0.28 * a]);

    let icon_y = 0.42;
    let icon_h = 0.16;
    let icon_w = icon_h / safe_aspect;
    push_rect(&mut out, -icon_w * 0.5, icon_y - icon_h * 0.5, icon_w * 0.5, icon_y + icon_h * 0.5, [0.39, 0.27, 0.17, a]);
    push_rect(&mut out, -icon_w * 0.5, icon_y + icon_h * 0.16, icon_w * 0.5, icon_y + icon_h * 0.5, [0.32, 0.72, 0.30, a]);
    push_rect(&mut out, -icon_w * 0.5, icon_y + icon_h * 0.42, icon_w * 0.5, icon_y + icon_h * 0.5, [0.48, 0.86, 0.40, a]);

    draw_text_centered(&mut out, "RUSTCRAFT", 0.0, 0.16, 0.022, safe_aspect, [0.95, 0.97, 0.99, a]);
    draw_text_centered(&mut out, "BSL SHADERS + MODULAR RUST WGPU FRONTEND", 0.0, 0.045, 0.0072, safe_aspect, [0.56, 0.65, 0.74, 0.9 * a]);

    let bar_w = 1.04_f32.min(1.65);
    let bar_h = 0.055;
    let bar_x0 = -bar_w * 0.5;
    let bar_x1 = bar_w * 0.5;
    let bar_y0 = -0.18;
    let bar_y1 = bar_y0 + bar_h;
    let border_y = 0.008;
    let border_x = border_y / safe_aspect;

    push_rect(&mut out, bar_x0 - border_x, bar_y0 - border_y, bar_x1 + border_x, bar_y1 + border_y, [0.30, 0.36, 0.44, 0.92 * a]);
    push_rect(&mut out, bar_x0, bar_y0, bar_x1, bar_y1, [0.09, 0.11, 0.14, 0.96 * a]);

    let fill_x1 = bar_x0 + (bar_x1 - bar_x0) * p;
    if p > 0.002 {
        push_rect(&mut out, bar_x0, bar_y0, fill_x1, bar_y1, [0.29, 0.76, 0.45, a]);
        let sweep_phase = (elapsed_secs * 0.85).fract();
        let sweep_w = 0.16;
        let sx0 = (bar_x0 - sweep_w + sweep_phase * (bar_w + sweep_w * 2.0)).max(bar_x0);
        let sx1 = (sx0 + sweep_w).min(fill_x1);
        if sx1 > sx0 {
            push_rect(&mut out, sx0, bar_y0, sx1, bar_y1, [0.85, 1.0, 0.88, 0.24 * a]);
        }
    }

    draw_text_left(&mut out, stage, bar_x0, bar_y1 + 0.055, 0.0085, safe_aspect, [0.90, 0.94, 0.98, a]);
    draw_text_right(&mut out, &format!("{:.0}%", p * 100.0), bar_x1, bar_y1 + 0.055, 0.0085, safe_aspect, [0.45, 0.90, 0.60, a]);
    draw_text_centered(&mut out, detail, 0.0, bar_y0 - 0.075, 0.007, safe_aspect, [0.62, 0.69, 0.78, 0.92 * a]);
    out
}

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
    let safe_aspect = aspect.max(0.5);
    let px_h = 0.0052;
    let line_h = px_h * 10.5;
    let left_x = -0.96;
    let box_w = if theme == UiTheme::Bedrock { 1.02 } else { 1.18 };
    // Java Edition: classic bottom-left chat; Bedrock Edition: upper-left chat (clear of touch stick)
    let base_y = if theme == UiTheme::Bedrock { 0.06 } else { -0.58 };

    let skip_n = if chat_open { chat_scroll } else { 0 };
    let visible: Vec<&(String, f32)> = messages
        .iter()
        .rev()
        .filter(|(_, alpha)| chat_open || *alpha > 0.02)
        .skip(skip_n)
        .take(8)
        .collect();

    if !visible.is_empty() {
        let total_h = visible.len() as f32 * line_h + 0.025;
        let bg_alpha = if chat_open { 0.62 } else { 0.38 };
        push_rect(out, left_x - 0.015, base_y, left_x + box_w, base_y + total_h, [0.05, 0.07, 0.10, bg_alpha]);
        for (idx, (msg, alpha)) in visible.iter().enumerate() {
            let a = if chat_open { 0.96 } else { *alpha };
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
            draw_text_left(out, &trimmed, left_x + 0.002 / safe_aspect, cy - 0.002, px_h, safe_aspect, [0.04, 0.04, 0.05, a * 0.85]);
            draw_text_left(out, &formatted, left_x, cy, px_h, safe_aspect, [0.96, 0.97, 0.99, a]);
        }
    }

    if chat_open {
        let in_y0 = base_y - 0.085;
        let in_y1 = base_y - 0.018;
        push_rect(out, left_x - 0.015, in_y0, left_x + box_w, in_y1, [0.06, 0.09, 0.13, 0.88]);
        push_rect(out, left_x - 0.015, in_y0, left_x + box_w, in_y0 + 0.004, [0.35, 0.82, 0.55, 0.95]);
        let cursor = if ((elapsed_secs * 2.5) as u32) % 2 == 0 { "_" } else { " " };
        let display = format!("> {chat_input}{cursor}");
        let trimmed: String = display.chars().rev().take(66).collect::<String>().chars().rev().collect();
        draw_text_left(out, &trimmed, left_x, (in_y0 + in_y1) * 0.5, px_h, safe_aspect, [0.95, 0.98, 0.96, 1.0]);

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

pub fn append_debug_hud(out: &mut Vec<HudVertex>, aspect: f32, lines: &[String], theme: UiTheme) {
    if lines.is_empty() {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let px_h = 0.0048;
    let line_h = px_h * 10.5;
    let left_x = -0.96;
    let top_y = 0.95;

    if theme == UiTheme::Java {
        // Authentic Vanilla Java tight per-line translucent grey-black backdrop strips
        let char_w = (px_h * 6.0) / safe_aspect;
        for (i, line) in lines.iter().enumerate() {
            let cy = top_y - 0.025 - i as f32 * line_h;
            let lw = (line.chars().count() as f32 * char_w + 0.018 / safe_aspect).min(1.90);
            push_rect(out, left_x - 0.008 / safe_aspect, cy - line_h * 0.46, left_x + lw, cy + line_h * 0.48, [0.10, 0.10, 0.12, 0.58]);
            let col = if i == 0 { [0.45, 0.96, 0.62, 0.98] } else { [0.90, 0.92, 0.95, 0.96] };
            draw_text_left(out, line, left_x, cy, px_h, safe_aspect, col);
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
