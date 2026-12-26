//! In-game HUD rendering: 1:1 Survival vitals (hearts, armor, hunger, air bubbles, XP bar,
//! hotbar counts, mining progress), locator bar, status effects, plus re-exported loading,
//! chat, and debug/performance HUD submodules.

mod chat;
mod debug_perf;
mod loading;

pub use chat::{
    ChatLineView, ChatRenderConfig, append_chat_overlay, append_chat_overlay_configured,
    append_chat_overlay_interactive, format_brigadier_command,
};
pub use debug_perf::{
    append_attack_indicator, append_debug_hud, append_frame_oscilloscope_hud,
    append_perf_hud_overlay, append_subtitles_hud,
};
pub use loading::build_loading_geometry;

use rc_config::i18n;
use rc_inventory::{ActiveEffect, GameMode, PlayerInventory};
use rc_hud::{
    HotbarIcon, HudTexVertex, HudVertex, push_tex_rect_uv, push_tiled_gui_sprite,
    push_tiled_gui_sprite_clipped_x,
};
use crate::font::{
    draw_armor_9x9, draw_bubble_9x9, draw_heart_9x9_tinted, draw_hunger_9x9, draw_text_centered,
    draw_text_left, draw_text_right, push_rect,
};
use crate::theme::UiTheme;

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
    portal_intensity: f32,
    darkness_pulse: f32,
    fire_tiles: [u32; 2],
) {
    let safe_aspect = aspect.max(0.5);

    if underwater {
        // W56: Low-alpha underwater caustic veil with slow diagonal drift
        let drift_x = (elapsed_secs * 0.35).sin() * 0.08;
        let drift_y = (elapsed_secs * 0.27).cos() * 0.06;
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.04, 0.22, 0.46, 0.20]);
        for band in 0..4 {
            let off = -1.0 + band as f32 * 0.55 + drift_x;
            push_rect(
                bg_out,
                off,
                -1.0 + drift_y,
                off + 0.16,
                1.0,
                [0.16, 0.48, 0.72, 0.055],
            );
        }
    } else if in_lava {
        // Authentic Vanilla first-person fire curtains using official `block/fire_0`/`block/fire_1`
        // atlas tiles when loaded, falling back cleanly to 20 Hz pixelated flame tongues.
        if fire_tiles[0] > 0 {
            push_rect(bg_out, -1.0, -1.0, 1.0, -0.35, [0.88, 0.24, 0.02, 0.22]);
            let bob = (elapsed_secs * 6.0).sin() * 0.03;
            for side_i in 0..2usize {
                let tile = if fire_tiles[side_i] > 0 {
                    fire_tiles[side_i]
                } else {
                    fire_tiles[0]
                };
                let x0 = if side_i == 0 { -1.02 } else { -0.18 };
                let x1 = if side_i == 0 { 0.18 } else { 1.02 };
                let y0 = -1.04;
                let y1 = -0.06 + if side_i == 0 { bob } else { -bob };
                let u0 = if side_i == 0 { 0.0 } else { 1.0 };
                let u1 = 1.0 - u0;
                let tint = [1.0, 0.96, 0.90, 0.88];
                let q = [
                    HudTexVertex { pos: [x0, y0], uv: [u0, 1.0], tile_idx: tile, _pad: 0, tint },
                    HudTexVertex { pos: [x1, y0], uv: [u1, 1.0], tile_idx: tile, _pad: 0, tint },
                    HudTexVertex { pos: [x1, y1], uv: [u1, 0.0], tile_idx: tile, _pad: 0, tint },
                    HudTexVertex { pos: [x0, y1], uv: [u0, 0.0], tile_idx: tile, _pad: 0, tint },
                ];
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    tex_out.push(q[idx]);
                }
            }
        } else {
        // Fallback 20 Hz discrete-frame pixelated fire tongues across bottom ~42% of screen
        push_rect(bg_out, -1.0, -1.0, 1.0, -0.35, [0.88, 0.24, 0.02, 0.22]);
        let tick = (elapsed_secs * 20.0).floor() as u32;
        let cols = 16usize;
        let cw = 2.0 / cols as f32;
        for c in 0..cols {
            let x0 = -1.0 + c as f32 * cw;
            let x1 = x0 + cw;
            // Twin Vanilla flame peaks on left & right halves with deterministic 20 Hz pixel flicker
            let twin = ((c as f32 / cols as f32) * std::f32::consts::TAU)
                .sin()
                .abs();
            let h_seed = ((tick.wrapping_mul(31) ^ (c as u32).wrapping_mul(17)) % 7) as f32 / 6.0;
            let outer_h = 0.34 + twin * 0.30 + h_seed * 0.16;
            let mid_h = outer_h * 0.68;
            let core_h = outer_h * 0.36;
            push_rect(
                bg_out,
                x0,
                -1.0,
                x1,
                -1.0 + outer_h,
                [0.95, 0.34, 0.04, 0.72],
            );
            push_rect(bg_out, x0, -1.0, x1, -1.0 + mid_h, [0.99, 0.58, 0.08, 0.78]);
            push_rect(bg_out, x0, -1.0, x1, -1.0 + core_h, [1.0, 0.88, 0.26, 0.82]);
        }
        }
    }
    // W58: Rotating/scaling translucent purple Nether portal veil overlay
    if portal_intensity > 0.01 {
        let pa = (portal_intensity * 0.34).clamp(0.0, 0.38);
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.46, 0.09, 0.82, pa * 0.65]);
        let pulse = 0.85 + 0.15 * (elapsed_secs * 2.2).sin();
        for ring in 0..3 {
            let phase = elapsed_secs * 1.4 + ring as f32 * 2.094;
            let ox = phase.cos() * 0.18 * portal_intensity;
            let oy = phase.sin() * 0.14 * portal_intensity;
            let sz = (0.55 + ring as f32 * 0.22) * pulse;
            push_rect(
                bg_out,
                (-sz + ox).clamp(-1.0, 1.0),
                (-sz * 0.75 + oy).clamp(-1.0, 1.0),
                (sz + ox).clamp(-1.0, 1.0),
                (sz * 0.75 + oy).clamp(-1.0, 1.0),
                [0.64, 0.20, 0.94, pa * 0.22],
            );
        }
    }
    if blindness_strength > 0.01 {
        // Post-process applies the tight ~5-block black sphere; HUD adds gentle edge veil
        let a = (blindness_strength * 0.32).clamp(0.0, 0.36);
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.01, 0.01, 0.015, a]);
    }
    if darkness_pulse > 0.01 {
        let da = (darkness_pulse * 0.22).clamp(0.0, 0.26);
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.006, 0.012, 0.018, da]);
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
        let bed_px = crate::theme::vanilla_gui_px() / safe_aspect;
        rc_hud::vanilla_ui_sprites::draw_vanilla_button(
            bg_out,
            tex_out,
            bx0,
            by0,
            bx1,
            by1,
            &inv.hud_sprites,
            false,
            false,
            bed_px,
            [1.0, 1.0, 1.0],
        );
        draw_text_centered(
            top_out,
            &i18n::t("hud.leaveBed"),
            0.0,
            (by0 + by1) * 0.5,
            0.0048,
            safe_aspect,
            [0.98, 0.98, 0.98, 1.0],
        );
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
    let gp = crate::theme::vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;

    // Crosshair is rendered with Vanilla OneMinusDst inversion in `renderer.rs`

    let (start_x, bar_x1, base_y, bar_y1, slot_step, slot_h) = if theme == UiTheme::Java {
        if let (Some(hb_spr), Some(sel_spr)) =
            (&inv.hud_sprites.hotbar, &inv.hud_sprites.hotbar_selection)
        {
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
            push_tiled_gui_sprite(
                tex_out,
                sel_x0,
                sel_y0,
                sel_x0 + 24.0 * px,
                sel_y0 + 23.0 * py,
                sel_spr,
                [1.0; 3],
            );
            (bar_x0, bar_x1, bar_y0, bar_y1, slot_step, 20.0 * py)
        } else {
            crate::theme::push_mc_hotbar(bg_out, top_out, safe_aspect, inv.selected_slot)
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
    let slot_w = if theme == UiTheme::Java {
        20.0 * px
    } else {
        slot_h / safe_aspect
    };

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
        // W64: Item Cooldown white sweep curtain (`SetCooldown` 0x17)
        if let Some(stack) = inv.hotbar.get(i).and_then(|s| s.as_ref()) {
            if let Some(def) = inv.catalog.get(stack.catalog_idx) {
                if let Some(cd_frac) = inv.item_cooldown_fraction(def.id) {
                    let ix0 = sx + 2.0 * px;
                    let ix1 = sx + slot_w - 2.0 * px;
                    let iy0 = sy + 2.0 * py;
                    let iy1 = sy + slot_h - 2.0 * py;
                    let sweep_h = (iy1 - iy0) * cd_frac;
                    if sweep_h > 0.0005 {
                        push_rect(top_out, ix0, iy0, ix1, iy0 + sweep_h, [1.0, 1.0, 1.0, 0.48]);
                    }
                }
            }
        }
        // W64: Exact Vanilla HSV durability bar
        let dur_info = inv
            .hotbar
            .get(i)
            .and_then(|s| s.as_ref())
            .and_then(|st| st.durability_bar())
            .or_else(|| {
                let frac = icon.durability?.clamp(0.0, 1.0);
                if frac >= 0.999 {
                    return None;
                }
                let dmg = ((1.0 - frac) * 1000.0).round() as i32;
                rc_proto::item_components::durability_bar_color(dmg.max(1), 1000)
            });
        if let Some((rem, rgb)) = dur_info {
            let bx0 = sx + 3.5 * px;
            let bx1 = sx + slot_w - 3.5 * px;
            let by0 = sy + 2.0 * py;
            let by1 = by0 + 2.0 * py;
            push_rect(top_out, bx0, by0, bx1, by1, [0.0, 0.0, 0.0, 0.98]);
            let fill_x1 = bx0 + (bx1 - bx0) * rem.clamp(0.0, 1.0);
            let col = [
                rgb[0] as f32 / 255.0,
                rgb[1] as f32 / 255.0,
                rgb[2] as f32 / 255.0,
                1.0,
            ];
            push_rect(top_out, bx0, by0 + py, fill_x1, by1, col);
        }
        if icon.count > 1 {
            let txt = format!("{}", icon.count);
            draw_text_right(
                top_out,
                &txt,
                sx + slot_w - 2.0 * px,
                sy + 3.6 * py,
                0.0044,
                safe_aspect,
                [0.12, 0.12, 0.12, 0.98],
            );
            draw_text_right(
                top_out,
                &txt,
                sx + slot_w - 2.7 * px,
                sy + 4.3 * py,
                0.0044,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    }

    // Off-hand slot: mirrors to right of hotbar when Main Hand = Left (1.9 Vanilla parity)
    if let Some((count, _)) = offhand_slot {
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
            push_rect(
                bg_out,
                ox0 + px,
                oy0 + py,
                ox1 - px,
                oy1 - py,
                [0.42, 0.42, 0.43, 0.84],
            );
            push_rect(
                bg_out,
                ox0 + 2.0 * px,
                oy0 + 2.0 * py,
                ox1 - 2.0 * px,
                oy1 - 2.0 * py,
                [0.11, 0.11, 0.12, 0.72],
            );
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
                draw_text_right(
                    top_out,
                    &txt,
                    ox1 - 2.5 * px,
                    oy0 + 3.2 * py,
                    0.0040,
                    safe_aspect,
                    [0.10, 0.10, 0.10, 0.95],
                );
                draw_text_right(
                    top_out,
                    &txt,
                    ox1 - 3.2 * px,
                    oy0 + 3.8 * py,
                    0.0040,
                    safe_aspect,
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
        }
    }

    // Bedrock Edition top-left Position pill
    if theme == UiTheme::Bedrock {
        let pos_txt = format!(
            "{}: {}, {}, {}",
            i18n::t("hud.position"),
            player_xyz[0],
            player_xyz[1],
            player_xyz[2]
        );
        let pill_y1 = if inv.mode == GameMode::Survival {
            if inv.has_effect(rc_inventory::StatusEffectKind::Absorption) && inv.armor > 0 {
                0.72
            } else {
                0.80
            }
        } else {
            0.94
        };
        let pill_y0 = pill_y1 - 0.056;
        push_rect(
            bg_out,
            -0.97,
            pill_y0,
            -0.44,
            pill_y1,
            [0.06, 0.08, 0.11, 0.68],
        );
        draw_text_left(
            top_out,
            &pos_txt,
            -0.945,
            (pill_y0 + pill_y1) * 0.5,
            0.0046,
            safe_aspect,
            [0.96, 0.98, 1.0, 0.98],
        );
    }

    let mut top_bar_y = bar_y1 + 4.0 * py;
    if inv.mode == GameMode::Survival {
        // Authentic 1:1 Vanilla 182×5 GUI-pixel Horse Jump Bar (when charging) or XP Bar
        let xp_y0 = bar_y1 + 1.0 * py;
        let xp_y1 = xp_y0 + 5.0 * py;
        let show_jump_bar = inv.horse_jump_charge > 0.005;
        if show_jump_bar {
            let j_frac = inv.horse_jump_charge.clamp(0.0, 1.0);
            if let (Some(j_bg), Some(j_fg)) = (
                &inv.hud_sprites.jump_bar_bg,
                &inv.hud_sprites.jump_bar_progress,
            ) {
                push_tiled_gui_sprite(tex_out, start_x, xp_y0, bar_x1, xp_y1, j_bg, [1.0; 3]);
                push_tiled_gui_sprite_clipped_x(
                    tex_out, start_x, xp_y0, bar_x1, xp_y1, j_fg, j_frac, [1.0; 3],
                );
            } else {
                push_rect(bg_out, start_x, xp_y0, bar_x1, xp_y1, [0.0, 0.0, 0.0, 0.94]);
                push_rect(
                    bg_out,
                    start_x + px,
                    xp_y0 + py,
                    start_x + px + ((bar_x1 - start_x) - 2.0 * px) * j_frac,
                    xp_y1 - py,
                    [0.95, 0.62, 0.14, 1.0],
                );
            }
        } else {
            if let (Some(xp_bg), Some(xp_fg)) =
                (&inv.hud_sprites.xp_bg, &inv.hud_sprites.xp_progress)
            {
                push_tiled_gui_sprite(tex_out, start_x, xp_y0, bar_x1, xp_y1, xp_bg, [1.0; 3]);
                push_tiled_gui_sprite_clipped_x(
                    tex_out,
                    start_x,
                    xp_y0,
                    bar_x1,
                    xp_y1,
                    xp_fg,
                    inv.xp_progress,
                    [1.0; 3],
                );
            } else {
                push_rect(bg_out, start_x, xp_y0, bar_x1, xp_y1, [0.0, 0.0, 0.0, 0.94]);
                push_rect(
                    bg_out,
                    start_x + px,
                    xp_y0 + py,
                    bar_x1 - px,
                    xp_y1 - py,
                    [0.133, 0.188, 0.169, 0.96],
                );
                let inner_w = (bar_x1 - start_x) - 2.0 * px;
                let fill_w = inner_w * inv.xp_progress.clamp(0.0, 1.0);
                if fill_w > 0.0005 {
                    push_rect(
                        bg_out,
                        start_x + px,
                        xp_y0 + py,
                        start_x + px + fill_w,
                        xp_y1 - py,
                        [0.502, 1.0, 0.125, 0.99],
                    );
                    push_rect(
                        bg_out,
                        start_x + px,
                        xp_y0 + py,
                        start_x + px + fill_w,
                        xp_y0 + 2.0 * py,
                        [0.298, 0.659, 0.063, 0.99],
                    );
                }
            }
            if inv.xp_level > 0 {
                let lvl_txt = format!("{}", inv.xp_level);
                let ly = xp_y1 + 1.0 * py;
                crate::font::draw_text_outlined_centered(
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
        let is_hardcore = inv.is_hardcore;
        let is_frozen = freeze_progress > 0.15;
        let is_wither = inv.has_effect(rc_inventory::StatusEffectKind::Wither);
        let is_poison = inv.has_effect(rc_inventory::StatusEffectKind::Poison);
        let is_regen = inv.has_effect(rc_inventory::StatusEffectKind::Regeneration);
        let tick20 = (elapsed_secs * 20.0) as i32;
        let blink_white = damage_flash > 0.05 && (tick20 / 2) % 2 == 0;
        let regen_wave_idx = if is_regen { tick20 % 25 } else { -1 };

        let container_tile = if is_hardcore {
            if blink_white {
                hs.heart_container_hardcore_blinking
                    .or(hs.heart_container_blinking)
                    .or(hs.heart_container_hardcore)
                    .or(hs.heart_container)
            } else {
                hs.heart_container_hardcore.or(hs.heart_container)
            }
        } else if blink_white {
            hs.heart_container_blinking.or(hs.heart_container)
        } else {
            hs.heart_container
        };

        let (f_tile_opt, h_tile_opt, fallback_tint) = if is_frozen {
            (
                if is_hardcore {
                    hs.heart_frozen_hardcore_full
                } else {
                    hs.heart_frozen_full
                }
                .or(hs.heart_full),
                if is_hardcore {
                    hs.heart_frozen_hardcore_half
                } else {
                    hs.heart_frozen_half
                }
                .or(hs.heart_half),
                [0.42, 0.86, 1.0],
            )
        } else if is_wither {
            (
                if is_hardcore {
                    hs.heart_withered_hardcore_full
                } else {
                    hs.heart_withered_full
                }
                .or(hs.heart_full),
                if is_hardcore {
                    hs.heart_withered_hardcore_half
                } else {
                    hs.heart_withered_half
                }
                .or(hs.heart_half),
                [0.18, 0.14, 0.14],
            )
        } else if is_poison {
            (
                if is_hardcore {
                    hs.heart_poisoned_hardcore_full
                } else {
                    hs.heart_poisoned_full
                }
                .or(hs.heart_full),
                if is_hardcore {
                    hs.heart_poisoned_hardcore_half
                } else {
                    hs.heart_poisoned_half
                }
                .or(hs.heart_half),
                [0.58, 0.84, 0.24],
            )
        } else {
            let f = if is_hardcore {
                hs.heart_hardcore_full.or(hs.heart_full)
            } else if blink_white {
                hs.heart_full_blinking.or(hs.heart_full)
            } else {
                hs.heart_full
            };
            let h = if is_hardcore {
                hs.heart_hardcore_half.or(hs.heart_half)
            } else if blink_white {
                hs.heart_half_blinking.or(hs.heart_half)
            } else {
                hs.heart_half
            };
            (f, h, [1.0; 3])
        };
        let has_dedicated_status_sprite = (is_frozen && hs.heart_frozen_full.is_some())
            || (is_wither && hs.heart_withered_full.is_some())
            || (is_poison && hs.heart_poisoned_full.is_some());
        let sprite_tint = if has_dedicated_status_sprite {
            [1.0; 3]
        } else {
            fallback_tint
        };

        for i in 0..10 {
            let hx = hearts_x0 + i as f32 * step_x;
            // Vanilla <= 4 HP random ±1px vertical heartbeat jitter
            let low_hp_jitter = if inv.health <= 4.0 {
                let h = ((tick20.wrapping_mul(31) ^ i32::wrapping_mul(i, 17)).abs()) % 3;
                match h {
                    0 => -py,
                    2 => py,
                    _ => 0.0,
                }
            } else {
                0.0
            };
            // Vanilla Regeneration left-to-right per-heart upward wave bounce (+2 GUI px)
            let regen_lift = if i == regen_wave_idx { 2.0 * py } else { 0.0 };
            let hy = vitals_y + low_hp_jitter + regen_lift;
            let state = (hp_units - i * 2).clamp(0, 2);
            if let (Some(c_tile), Some(f_tile), Some(h_tile)) =
                (container_tile, f_tile_opt, h_tile_opt)
            {
                push_tex_rect_uv(
                    tex_out,
                    hx,
                    hy,
                    hx + icon_w,
                    hy + icon_h,
                    0.0,
                    0.0,
                    uv9,
                    uv9,
                    c_tile,
                    [1.0; 3],
                );
                if state >= 2 {
                    push_tex_rect_uv(
                        tex_out,
                        hx,
                        hy,
                        hx + icon_w,
                        hy + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        f_tile,
                        sprite_tint,
                    );
                } else if state == 1 {
                    push_tex_rect_uv(
                        tex_out,
                        hx,
                        hy,
                        hx + icon_w,
                        hy + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        h_tile,
                        sprite_tint,
                    );
                }
            } else {
                draw_heart_9x9_tinted(bg_out, hx, hy, icon_h, safe_aspect, state, fallback_tint);
            }
        }

        let has_absorption = inv.has_effect(rc_inventory::StatusEffectKind::Absorption);
        let mut left_stack_y = vitals_y;
        if has_absorption {
            let abs_y = left_stack_y + armor_dy;
            left_stack_y = abs_y;
            if theme == UiTheme::Java {
                top_bar_y = top_bar_y.max(abs_y + icon_h + 2.0 * py);
            }
            let abs_full = if is_hardcore {
                hs.heart_absorbing_hardcore_full.or(hs.heart_absorbing_full)
            } else {
                hs.heart_absorbing_full
            };
            let abs_use_tint = if abs_full.is_some() {
                [1.0; 3]
            } else {
                [1.0, 0.85, 0.12]
            };
            for i in 0..2 {
                let ax = hearts_x0 + i as f32 * step_x;
                if let (Some(c_tile), Some(f_tile)) = (container_tile, abs_full.or(hs.heart_full)) {
                    push_tex_rect_uv(
                        tex_out,
                        ax,
                        abs_y,
                        ax + icon_w,
                        abs_y + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        c_tile,
                        [1.0; 3],
                    );
                    push_tex_rect_uv(
                        tex_out,
                        ax,
                        abs_y,
                        ax + icon_w,
                        abs_y + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        f_tile,
                        abs_use_tint,
                    );
                } else {
                    draw_heart_9x9_tinted(
                        bg_out,
                        ax,
                        abs_y,
                        icon_h,
                        safe_aspect,
                        2,
                        [1.0, 0.85, 0.12],
                    );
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
                if let (Some(e_tile), Some(h_tile), Some(f_tile)) =
                    (hs.armor_empty, hs.armor_half, hs.armor_full)
                {
                    let tile = if state >= 2 {
                        f_tile
                    } else if state == 1 {
                        h_tile
                    } else {
                        e_tile
                    };
                    push_tex_rect_uv(
                        tex_out,
                        ax,
                        armor_y,
                        ax + icon_w,
                        armor_y + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        tile,
                        [1.0; 3],
                    );
                } else {
                    draw_armor_9x9(bg_out, ax, armor_y, icon_h, safe_aspect, state);
                }
            }
        }

        // Right-side Food / Hunger bar (switches to green rotten-flesh sprites under Hunger effect!)
        let mut right_stack_y = vitals_y;
        let has_hunger_effect = inv.has_effect(rc_inventory::StatusEffectKind::Hunger);
        let food_e = if has_hunger_effect {
            hs.food_empty_hunger.or(hs.food_empty)
        } else {
            hs.food_empty
        };
        let food_h = if has_hunger_effect {
            hs.food_half_hunger.or(hs.food_half)
        } else {
            hs.food_half
        };
        let food_f = if has_hunger_effect {
            hs.food_full_hunger.or(hs.food_full)
        } else {
            hs.food_full
        };
        let food_tint = if has_hunger_effect && hs.food_full_hunger.is_none() {
            [0.52, 0.85, 0.32]
        } else {
            [1.0; 3]
        };
        let hunger_units = inv.hunger.round() as i32;
        for i in 0..10 {
            let fx = hunger_right_edge - icon_w - i as f32 * step_x;
            let fy_wobble = if inv.hunger <= 6.0 && ((tick20 + i * 5) % 4 == 0) {
                py * if (tick20 + i) % 2 == 0 { 1.0 } else { -1.0 }
            } else {
                0.0
            };
            let fy = vitals_y + fy_wobble;
            let state = (hunger_units - i * 2).clamp(0, 2);
            if let (Some(e_tile), Some(h_tile), Some(f_tile)) = (food_e, food_h, food_f) {
                push_tex_rect_uv(
                    tex_out,
                    fx,
                    fy,
                    fx + icon_w,
                    fy + icon_h,
                    0.0,
                    0.0,
                    uv9,
                    uv9,
                    e_tile,
                    food_tint,
                );
                if state >= 2 {
                    push_tex_rect_uv(
                        tex_out,
                        fx,
                        fy,
                        fx + icon_w,
                        fy + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        f_tile,
                        food_tint,
                    );
                } else if state == 1 {
                    push_tex_rect_uv(
                        tex_out,
                        fx,
                        fy,
                        fx + icon_w,
                        fy + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        h_tile,
                        food_tint,
                    );
                }
            } else {
                draw_hunger_9x9(bg_out, fx, fy, icon_h, safe_aspect, state);
            }
        }

        // W66: Mount / Vehicle orange health hearts (`vehicle_container`, `vehicle_full`, `vehicle_half`)
        if let Some((m_hp, m_max)) = inv.mount_health {
            let total_hearts = ((m_max.ceil() as i32).clamp(2, 60) + 1) / 2;
            let m_units = m_hp.round() as i32;
            let rows = (total_hearts + 9) / 10;
            for r in 0..rows {
                let my = right_stack_y + armor_dy;
                right_stack_y = my;
                if theme == UiTheme::Java {
                    top_bar_y = top_bar_y.max(my + icon_h + 2.0 * py);
                }
                let count_in_row = (total_hearts - r * 10).min(10);
                for i in 0..count_in_row {
                    let idx = r * 10 + i;
                    let mx = hunger_right_edge - icon_w - i as f32 * step_x;
                    let state = (m_units - idx * 2).clamp(0, 2);
                    if let (Some(c_tile), Some(f_tile), Some(h_tile)) = (
                        hs.heart_vehicle_container.or(hs.heart_container),
                        hs.heart_vehicle_full.or(hs.heart_full),
                        hs.heart_vehicle_half.or(hs.heart_half),
                    ) {
                        let vtint = if hs.heart_vehicle_full.is_some() {
                            [1.0; 3]
                        } else {
                            [0.95, 0.48, 0.16]
                        };
                        push_tex_rect_uv(
                            tex_out,
                            mx,
                            my,
                            mx + icon_w,
                            my + icon_h,
                            0.0,
                            0.0,
                            uv9,
                            uv9,
                            c_tile,
                            [1.0; 3],
                        );
                        if state >= 2 {
                            push_tex_rect_uv(
                                tex_out,
                                mx,
                                my,
                                mx + icon_w,
                                my + icon_h,
                                0.0,
                                0.0,
                                uv9,
                                uv9,
                                f_tile,
                                vtint,
                            );
                        } else if state == 1 {
                            push_tex_rect_uv(
                                tex_out,
                                mx,
                                my,
                                mx + icon_w,
                                my + icon_h,
                                0.0,
                                0.0,
                                uv9,
                                uv9,
                                h_tile,
                                vtint,
                            );
                        }
                    } else {
                        draw_heart_9x9_tinted(
                            bg_out,
                            mx,
                            my,
                            icon_h,
                            safe_aspect,
                            state,
                            [0.95, 0.48, 0.16],
                        );
                    }
                }
            }
        }

        if inv.air < 19.8 {
            let air_y = right_stack_y + armor_dy;
            if theme == UiTheme::Java {
                top_bar_y = top_bar_y.max(air_y + icon_h + 2.0 * py);
            }
            // 26.4.1 Air Bubbles UI: full `air.png` + popping `air_bursting.png` + `air_empty.png`
            let full_bubbles = (inv.air / 2.0).floor().clamp(0.0, 10.0) as i32;
            let partial = inv.air - (full_bubbles as f32 * 2.0);
            let has_bursting = partial > 0.05 && partial < 1.95 && full_bubbles < 10;
            let drowning = inv.air <= 4.0;
            for i in 0..10 {
                let bx = hunger_right_edge - icon_w - i as f32 * step_x;
                let wobble_y = if drowning || (has_bursting && i == full_bubbles) {
                    (elapsed_secs * 18.0 + i as f32 * 1.9).sin() * 0.85 * py
                } else {
                    0.0
                };
                let by = air_y + wobble_y;
                if i < full_bubbles {
                    if let Some(a_tile) = hs.air {
                        push_tex_rect_uv(
                            tex_out,
                            bx,
                            by,
                            bx + icon_w,
                            by + icon_h,
                            0.0,
                            0.0,
                            uv9,
                            uv9,
                            a_tile,
                            [1.0; 3],
                        );
                    } else {
                        draw_bubble_9x9(bg_out, bx, by, icon_h, safe_aspect);
                    }
                } else if has_bursting && i == full_bubbles {
                    if let Some(b_tile) = hs.air_bursting.or(hs.air) {
                        push_tex_rect_uv(
                            tex_out,
                            bx,
                            by,
                            bx + icon_w,
                            by + icon_h,
                            0.0,
                            0.0,
                            uv9,
                            uv9,
                            b_tile,
                            [1.0; 3],
                        );
                    } else {
                        draw_bubble_9x9(bg_out, bx, by, icon_h, safe_aspect);
                    }
                } else if let Some(e_tile) = hs.air_empty {
                    push_tex_rect_uv(
                        tex_out,
                        bx,
                        by,
                        bx + icon_w,
                        by + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        e_tile,
                        [1.0; 3],
                    );
                } else if let Some(a_tile) = hs.air {
                    push_tex_rect_uv(
                        tex_out,
                        bx,
                        by,
                        bx + icon_w,
                        by + icon_h,
                        0.0,
                        0.0,
                        uv9,
                        uv9,
                        a_tile,
                        [0.22, 0.30, 0.38],
                    );
                } else {
                    let pw = icon_h / safe_aspect / 9.0;
                    let ph = icon_h / 9.0;
                    push_rect(
                        bg_out,
                        bx + 2.0 * pw,
                        by + 2.0 * ph,
                        bx + 7.0 * pw,
                        by + 7.0 * ph,
                        [0.12, 0.22, 0.32, 0.45],
                    );
                }
            }
        }
    }

    if held_label_alpha > 0.02 {
        let name = rc_config::i18n::localize_item_name(inv.selected_item_name());
        let a = held_label_alpha.clamp(0.0, 1.0);
        let has_ench = inv.armor_loadout.sharpness > 0
            || inv.armor_loadout.efficiency > 0
            || inv.armor_loadout.power > 0
            || inv.armor_loadout.unbreaking > 0;
        let is_enchanted = has_ench
            && inv
                .selected_item()
                .map(|d| d.is_tool_shape)
                .unwrap_or(false);
        let (shadow_col, text_col) = if is_enchanted {
            // Authentic Vanilla Aqua (#55FFFF) item title with crisp dark drop shadow
            ([0.05, 0.18, 0.18, a * 0.98], [0.333, 1.0, 1.0, a])
        } else {
            ([0.04, 0.04, 0.05, a * 0.98], [1.0, 1.0, 1.0, a])
        };
        let hy = top_bar_y + 6.0 * py;
        draw_text_centered(
            top_out,
            &name,
            1.0 * px,
            hy - 1.0 * py,
            0.0052,
            safe_aspect,
            shadow_col,
        );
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
    nametags: &[crate::nametags::NametagEntry],
) {
    if theme != UiTheme::Java || nametags.is_empty() {
        return;
    }
    let visible: Vec<&crate::nametags::NametagEntry> = nametags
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
    push_rect(
        bg_out,
        start_x,
        loc_y0,
        bar_x1,
        loc_y1,
        [0.04, 0.05, 0.07, 0.86],
    );
    push_rect(
        bg_out,
        start_x + px,
        loc_y0 + py,
        bar_x1 - px,
        loc_y1 - py,
        [0.16, 0.18, 0.22, 0.82],
    );
    let center_x = (start_x + bar_x1) * 0.5;
    push_rect(
        top_out,
        center_x - 0.5 * px,
        loc_y0,
        center_x + 0.5 * px,
        loc_y1,
        [0.75, 0.78, 0.84, 0.45],
    );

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
        push_rect(
            top_out,
            mx - (sz + 0.6) * px,
            my - (sz + 0.6) * py,
            mx + (sz + 0.6) * px,
            my + (sz + 0.6) * py,
            [0.0, 0.0, 0.0, 0.92],
        );
        push_rect(
            top_out,
            mx - sz * px,
            my - sz * py,
            mx + sz * px,
            my + sz * py,
            [r, g, b, 1.0],
        );

        if dy > 10.0 {
            push_rect(
                top_out,
                mx - 1.2 * px,
                loc_y1 + 0.6 * py,
                mx + 1.2 * px,
                loc_y1 + 2.0 * py,
                [r, g, b, 0.95],
            );
        } else if dy < -10.0 {
            push_rect(
                top_out,
                mx - 1.2 * px,
                loc_y0 - 2.0 * py,
                mx + 1.2 * px,
                loc_y0 - 0.6 * py,
                [r, g, b, 0.95],
            );
        }
    }
}

fn status_effect_sprite_key(kind: rc_inventory::StatusEffectKind) -> &'static str {
    use rc_inventory::StatusEffectKind;
    match kind {
        StatusEffectKind::Speed => "speed",
        StatusEffectKind::JumpBoost => "jump_boost",
        StatusEffectKind::NightVision => "night_vision",
        StatusEffectKind::Regeneration => "regeneration",
        StatusEffectKind::WaterBreathing => "water_breathing",
        StatusEffectKind::Haste => "haste",
        StatusEffectKind::FireResistance => "fire_resistance",
        StatusEffectKind::Poison => "poison",
        StatusEffectKind::Wither => "wither",
        StatusEffectKind::Absorption => "absorption",
        StatusEffectKind::Hunger => "hunger",
    }
}

pub fn append_status_effects(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    effects: &[ActiveEffect],
    hs: &rc_inventory::HudSpriteTiles,
    elapsed_secs: f32,
    theme: UiTheme,
) {
    if effects.is_empty() {
        return;
    }
    let safe_aspect = aspect.max(0.5);

    if theme == UiTheme::Java {
        // W66: Authentic Vanilla 26.4.1 top-right 24×24 status effect badges
        // (`hud/effect_background.png` & beacon `hud/effect_background_ambient.png` + 18×18 `mob_effect/*.png`)
        let py = crate::theme::vanilla_gui_px();
        let px = py / safe_aspect;
        let tile_w = 24.0 * px;
        let tile_h = 24.0 * py;
        let gap_x = 1.0 * px;
        let top_y = 1.0 - 2.0 * py;
        let mut right_x = 1.0 - 2.0 * px;

        for eff in effects {
            // Exact Vanilla cosine blink reminder when remaining_secs < 10.0s
            let blink = if eff.remaining_secs < 10.0 {
                let rem_ticks = (eff.remaining_secs * 20.0).max(0.0);
                let wave = (elapsed_secs * std::f32::consts::TAU * 1.5).cos().abs();
                (0.25 + 0.75 * wave).clamp(0.25, 1.0)
                    * (0.4 + 0.6 * (rem_ticks / 200.0).clamp(0.0, 1.0)).max(0.45)
            } else {
                1.0
            };
            let x1 = right_x;
            let x0 = x1 - tile_w;
            let y1 = top_y;
            let y0 = y1 - tile_h;
            let col = eff.kind.color();
            let sprite_key = status_effect_sprite_key(eff.kind);

            let bg_spr = if eff.ambient {
                hs.effect_bg_ambient.as_ref().or(hs.effect_bg.as_ref())
            } else {
                hs.effect_bg.as_ref()
            };
            if let Some(bg) = bg_spr {
                push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, bg, [blink, blink, blink]);
            } else {
                let frame_col = if eff.ambient {
                    [0.24, 0.56, 0.88, 0.92 * blink]
                } else {
                    [0.46, 0.46, 0.48, 0.92 * blink]
                };
                push_rect(bg_out, x0, y0, x1, y1, frame_col);
                push_rect(
                    bg_out,
                    x0 + px,
                    y0 + py,
                    x1 - px,
                    y1 - py,
                    [0.13, 0.13, 0.15, 0.92 * blink],
                );
            }

            if let Some(icon_spr) = hs.mob_effect_icons.get(sprite_key) {
                let ix0 = x0 + 3.0 * px;
                let iy0 = y0 + 3.0 * py;
                let ix1 = x1 - 3.0 * px;
                let iy1 = y1 - 3.0 * py;
                push_tiled_gui_sprite(tex_out, ix0, iy0, ix1, iy1, icon_spr, [blink, blink, blink]);
            } else {
                let em_x = 5.0 * px;
                let em_y = 5.0 * py;
                push_rect(
                    top_out,
                    x0 + em_x,
                    y0 + em_y,
                    x1 - em_x,
                    y1 - em_y,
                    [col[0], col[1], col[2], 0.96 * blink],
                );
                let abbr: String = eff.kind.label().chars().take(2).collect();
                draw_text_centered(
                    top_out,
                    &abbr,
                    (x0 + x1) * 0.5,
                    (y0 + y1) * 0.5,
                    0.0034,
                    safe_aspect,
                    [0.06, 0.06, 0.08, 0.95 * blink],
                );
            }

            let secs = eff.remaining_secs.ceil().max(0.0) as u32;
            let timer = format!("{}:{:02}", secs / 60, secs % 60);
            draw_text_centered(
                top_out,
                &timer,
                (x0 + x1) * 0.5,
                y0 - 4.0 * py,
                0.0032,
                safe_aspect,
                [0.95, 0.96, 0.98, 0.95 * blink],
            );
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
        push_rect(
            bg_out,
            x0,
            y0,
            x0 + 0.012 / safe_aspect,
            top_y,
            [col[0], col[1], col[2], 0.98],
        );

        let secs = eff.remaining_secs.ceil().max(0.0) as u32;
        let timer = format!("{}:{:02}", secs / 60, secs % 60);
        draw_text_left(
            top_out,
            eff.kind.label(),
            x0 + 0.024 / safe_aspect,
            (y0 + top_y) * 0.5,
            0.0046,
            safe_aspect,
            [0.94, 0.96, 0.99, 0.98],
        );
        draw_text_right(
            top_out,
            &timer,
            right_x - 0.018 / safe_aspect,
            (y0 + top_y) * 0.5,
            0.0046,
            safe_aspect,
            [col[0], col[1], col[2], 1.0],
        );
        top_y -= card_h + 0.014;
    }
}

