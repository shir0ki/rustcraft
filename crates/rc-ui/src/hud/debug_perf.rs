//! F3 debug HUD, attack indicator, frame oscilloscope, subtitles & perf overlays.

use crate::font::{draw_text_left, draw_text_right, push_rect};
use crate::theme::UiTheme;
use rc_hud::{HudTexVertex, HudVertex, push_tiled_gui_sprite, push_tiled_gui_sprite_clipped_x};
use rc_inventory::PlayerInventory;


pub fn append_debug_hud(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    lines: &[String],
    theme: UiTheme,
    right_top_offset: f32,
) {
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
                push_rect(
                    out,
                    rx0,
                    cy - line_h * 0.46,
                    rx1,
                    cy + line_h * 0.48,
                    [0.10, 0.10, 0.12, 0.58],
                );
                let col = if right_idx == 0 {
                    [0.96, 0.96, 0.98, 0.98]
                } else {
                    [0.88, 0.91, 0.95, 0.95]
                };
                draw_text_left(out, r_text, rx0 + pad_x, cy, px_h, safe_aspect, col);
                right_idx += 1;
            } else {
                let cy = top_y - 0.025 - left_idx as f32 * line_h;
                let lw = (line.chars().count() as f32 * char_w + pad_x * 2.0).min(1.25);
                push_rect(
                    out,
                    left_x - pad_x,
                    cy - line_h * 0.46,
                    left_x + lw,
                    cy + line_h * 0.48,
                    [0.10, 0.10, 0.12, 0.58],
                );
                let col = if left_idx == 0 {
                    [0.45, 0.96, 0.62, 0.98]
                } else {
                    [0.90, 0.92, 0.95, 0.96]
                };
                draw_text_left(out, line, left_x, cy, px_h, safe_aspect, col);
                left_idx += 1;
            }
        }
        return;
    }

    let box_h = lines.len() as f32 * line_h + 0.03;
    let box_w = 1.18;
    push_rect(
        out,
        left_x - 0.015,
        top_y - box_h,
        left_x + box_w,
        top_y + 0.01,
        [0.05, 0.07, 0.10, 0.62],
    );
    for (i, line) in lines.iter().enumerate() {
        let cy = top_y - 0.025 - i as f32 * line_h;
        let col = if i == 0 {
            [0.45, 0.92, 0.62, 0.98]
        } else {
            [0.88, 0.92, 0.96, 0.94]
        };
        draw_text_left(out, line, left_x, cy, px_h, safe_aspect, col);
    }
}

/// 1.13 Brigadier command syntax highlighter: colors valid command roots gray/white,

#[allow(clippy::too_many_arguments)]
pub fn append_attack_indicator(
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    inv: &PlayerInventory,
    charge_frac: f32,
    target_entity_in_range: bool,
    mode: u8,
    aspect: f32,
    main_hand_left: bool,
) {
    if mode == 0 {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let py = crate::theme::vanilla_gui_px();
    let px = py / safe_aspect;
    let frac = charge_frac.clamp(0.0, 1.0);

    if mode == 2 {
        // Hotbar mode: 18×18 vertical sword-charge gauge right beside the 182px hotbar
        if frac >= 0.995 {
            return;
        }
        let bar_half = 91.0 * px;
        let x0 = if main_hand_left {
            -bar_half - 24.0 * px
        } else {
            bar_half + 6.0 * px
        };
        let x1 = x0 + 18.0 * px;
        let y0 = -1.0 + 3.0 * py;
        let y1 = y0 + 18.0 * py;
        if let (Some(bg), Some(fg)) = (
            &inv.hud_sprites.hotbar_attack_bg,
            &inv.hud_sprites.hotbar_attack_progress,
        ) {
            push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, bg, [1.0; 3]);
            rc_hud::push_tiled_gui_sprite_clipped_y(
                tex_out, x0, y0, x1, y1, fg, frac, [1.0; 3],
            );
        } else {
            push_rect(top_out, x0, y0, x1, y1, [0.08, 0.08, 0.08, 0.72]);
            let fill_y1 = (y0 + 2.0 * py + (y1 - y0 - 4.0 * py) * frac).max(y0 + 2.0 * py);
            push_rect(
                top_out,
                x0 + 2.0 * px,
                y0 + 2.0 * py,
                x1 - 2.0 * px,
                fill_y1,
                [0.95, 0.96, 0.98, 0.94],
            );
        }
        return;
    }

    // Mode 1: Crosshair mode (centered right beneath the 9×9 crosshair)
    if frac < 0.995 {
        let w = 16.0 * px;
        let h = 4.0 * py;
        let x0 = -w * 0.5;
        let x1 = w * 0.5;
        let y1 = -7.0 * py;
        let y0 = y1 - h;
        if let (Some(bg), Some(fg)) = (
            &inv.hud_sprites.crosshair_attack_bg,
            &inv.hud_sprites.crosshair_attack_progress,
        ) {
            push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, bg, [1.0; 3]);
            push_tiled_gui_sprite_clipped_x(tex_out, x0, y0, x1, y1, fg, frac, [1.0; 3]);
        } else {
            push_rect(top_out, x0, y0, x1, y1, [0.08, 0.08, 0.08, 0.78]);
            push_rect(
                top_out,
                x0 + px,
                y0 + py,
                x0 + px + (w - 2.0 * px) * frac,
                y1 - py,
                [0.96, 0.97, 1.0, 0.94],
            );
        }
    } else if target_entity_in_range {
        // Full-charge small sword/plus emblem below crosshair when aiming at a live target
        let w = 16.0 * px;
        let h = 16.0 * py;
        let x0 = -w * 0.5;
        let x1 = w * 0.5;
        let y1 = -7.0 * py;
        let y0 = y1 - h;
        if let Some(ref full_spr) = inv.hud_sprites.crosshair_attack_full {
            push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, full_spr, [1.0; 3]);
        } else {
            // Crisp Vanilla-style white full-charge sword-cross indicator
            let cx = 0.0_f32;
            let cy = -11.0 * py;
            let white = [1.0, 1.0, 1.0, 0.92];
            push_rect(
                top_out,
                cx - 4.0 * px,
                cy - 0.5 * py,
                cx + 4.0 * px,
                cy + 0.5 * py,
                white,
            );
            push_rect(
                top_out,
                cx - 0.5 * px,
                cy - 3.5 * py,
                cx + 0.5 * px,
                cy + 3.5 * py,
                white,
            );
        }
    }
}


/// R69 (v69): Bottom-left F3 / Alt+F3 120-frame performance profiler with `<8.3ms` green,
/// `8.3..16.6ms` yellow, `>16.6ms` red bars, `16.6ms (60 FPS)` & `8.3ms (120 FPS)` dashed
/// reference lines, plus live `1% Low FPS`, Draw Calls, Visible Sections, `GpuArena` VRAM
/// utilization, and background mesh queue depth.
pub fn append_frame_oscilloscope_hud(
    verts: &mut Vec<HudVertex>,
    aspect: f32,
    ring: &rc_platform::debug_overlays::FrameMetricsRing,
    show_f3: bool,
) {
    if !ring.visible && !show_f3 {
        return;
    }
    let aspect = aspect.max(0.5);
    let x0 = -0.985f32;
    let y0 = -0.975f32;
    let width = 0.82f32;
    let height = 0.37f32;
    let x1 = x0 + width;
    let y1 = y0 + height;

    // Panel backdrop & border
    push_rect(verts, x0, y0, x1, y1, [0.04, 0.05, 0.07, 0.82]);
    push_rect(verts, x0, y1 - 0.004, x1, y1, [0.35, 0.42, 0.52, 0.85]);

    // Chart area inside the panel
    let chart_x0 = x0 + 0.012;
    let chart_x1 = x1 - 0.012;
    let chart_y0 = y0 + 0.014;
    let chart_y1 = y1 - 0.104;
    let chart_w = chart_x1 - chart_x0;
    let chart_h = chart_y1 - chart_y0;
    let max_ms = 33.33f32; // Full bar height = 30 FPS (33.33ms)

    push_rect(
        verts,
        chart_x0,
        chart_y0,
        chart_x1,
        chart_y1,
        [0.02, 0.025, 0.035, 0.68],
    );

    // 120 vertical columns (oldest on left, newest on right)
    let cap = rc_platform::debug_overlays::FRAME_METRICS_CAPACITY;
    let col_w = chart_w / (cap as f32);
    let len = ring.len();
    let offset = cap.saturating_sub(len);
    for i in 0..len {
        let ms = ring.total_ms_at(i);
        let frac = (ms / max_ms).clamp(0.015, 1.0);
        let bx0 = chart_x0 + ((offset + i) as f32) * col_w;
        let bx1 = bx0 + col_w * 0.88;
        let by1 = chart_y0 + frac * chart_h;
        let color = if ms < 8.3 {
            [0.18, 0.88, 0.34, 0.92] // < 8.3ms (120+ FPS): green
        } else if ms <= 16.6 {
            [0.95, 0.82, 0.18, 0.92] // 8.3..16.6ms (60..120 FPS): yellow
        } else {
            [0.95, 0.22, 0.18, 0.94] // > 16.6ms (< 60 FPS): red
        };
        push_rect(verts, bx0, chart_y0, bx1, by1, color);
    }

    // Dashed reference lines: 16.6ms (60 FPS) & 8.3ms (120 FPS)
    let dash_count = 32usize;
    let dash_step = chart_w / (dash_count as f32);
    for (ref_ms, ref_col) in [
        (16.6f32, [0.95, 0.85, 0.25, 0.88]),
        (8.3f32, [0.30, 0.92, 0.62, 0.88]),
    ] {
        let ry = chart_y0 + (ref_ms / max_ms).clamp(0.0, 1.0) * chart_h;
        for d in 0..dash_count {
            if d % 2 == 0 {
                let dx0 = chart_x0 + (d as f32) * dash_step;
                let dx1 = (dx0 + dash_step * 0.72).min(chart_x1);
                push_rect(verts, dx0, ry - 0.0018, dx1, ry + 0.0018, ref_col);
            }
        }
    }

    // Labels for reference lines
    let ref_y60 = chart_y0 + (16.6 / max_ms) * chart_h;
    let ref_y120 = chart_y0 + (8.3 / max_ms) * chart_h;
    draw_text_right(
        verts,
        "16.6ms / 60FPS",
        chart_x1 - 0.006,
        ref_y60 + 0.011,
        0.0025,
        aspect,
        [0.98, 0.90, 0.35, 0.95],
    );
    draw_text_right(
        verts,
        "8.3ms / 120FPS",
        chart_x1 - 0.006,
        ref_y120 + 0.011,
        0.0025,
        aspect,
        [0.40, 0.98, 0.72, 0.95],
    );

    // Header telemetry text: AVG / 1% Low FPS, 4-stage pipeline, Draw Calls, Sections, GpuArena, MeshQ
    let avg_fps = ring.avg_fps();
    let low_fps = ring.one_percent_low_fps();
    let (tot_ms, net_sim, mesh_up, build_ms, gpu_ms) = ring.latest_breakdown();
    let snap = ring.snapshot;
    let line1 = format!(
        "F3 PROFILER  AVG {:.0} FPS | 1% LOW {:.0} FPS | {:.2} ms",
        avg_fps, low_fps, tot_ms
    );
    let line2 = format!(
        "Draws: {} | Sections: {}/{} | Arena: {:.1}/{:.1} MiB ({:.0}%) | MeshQ: {}",
        snap.draw_calls,
        snap.visible_sections,
        snap.total_sections,
        snap.arena_used_mib(),
        snap.arena_capacity_mib(),
        snap.arena_utilization_pct(),
        snap.mesh_queue_depth
    );
    let line3 = format!(
        "Net+Sim {:.2}ms | Mesh {:.2}ms | Build {:.2}ms | GPU {:.2}ms",
        net_sim, mesh_up, build_ms, gpu_ms
    );
    draw_text_left(
        verts,
        &line1,
        x0 + 0.014,
        y1 - 0.024,
        0.0029,
        aspect,
        [0.95, 0.97, 1.0, 0.98],
    );
    draw_text_left(
        verts,
        &line2,
        x0 + 0.014,
        y1 - 0.052,
        0.0025,
        aspect,
        [0.70, 0.94, 0.82, 0.96],
    );
    draw_text_left(
        verts,
        &line3,
        x0 + 0.014,
        y1 - 0.079,
        0.0024,
        aspect,
        [0.76, 0.85, 0.95, 0.94],
    );
}

/// N38 (v207): Render Java-exclusive directional accessibility subtitles panel (`±25°` angle).
pub fn append_subtitles_hud(
    out: &mut Vec<HudVertex>,
    subtitles: &crate::subtitles::SubtitleOverlayState,
    aspect: f32,
    gui_scale: u8,
    listener_pos: [f32; 3],
    listener_right: [f32; 3],
    listener_forward: [f32; 3],
) {
    subtitles.append_hud(out, aspect, gui_scale, listener_pos, listener_right, listener_forward);
}

/// Compact in-game FPS / coordinates HUD pill (Track E2: vanilla tooltip 9-slice frame).
#[allow(clippy::too_many_arguments)]
pub fn append_perf_hud_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &rc_inventory::HudSpriteTiles,
    aspect: f32,
    cfg: &rc_config::settings::VideoSettings,
    fps: f32,
    pos: [f64; 3],
) {
    if !cfg.show_fps && !cfg.show_coords {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let gp = crate::theme::vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;

    let text = match (cfg.show_fps, cfg.show_coords) {
        (true, true) => format!(
            "{:.0} FPS  |  X: {:.0}, Y: {:.0}, Z: {:.0}",
            fps.max(1.0),
            pos[0],
            pos[1],
            pos[2]
        ),
        (true, false) => format!("{:.0} FPS", fps.max(1.0)),
        (false, true) => format!("X: {:.0}, Y: {:.0}, Z: {:.0}", pos[0], pos[1], pos[2]),
        (false, false) => return,
    };

    let x0 = -0.985;
    let y1 = 0.975;
    let h = 0.068;
    let y0 = y1 - h;
    let est_w = (text.chars().count() as f32 * 0.0175 + 0.045).clamp(0.16, 0.72);
    let x1 = x0 + est_w;

    rc_hud::vanilla_ui_sprites::draw_vanilla_tooltip_box(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites,
        px,
        py,
        [0.04, 0.05, 0.07, 0.72],
        [0.33, 0.90, 0.76, 0.45],
    );
    crate::font::draw_text_fitted_left(
        top_out,
        &text,
        x0 + 0.018,
        (y0 + y1) * 0.5,
        est_w - 0.03,
        0.0048,
        safe_aspect,
        [0.95, 0.97, 1.0, 1.0],
    );
}

