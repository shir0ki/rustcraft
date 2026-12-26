//! World loading & asset preparation progress overlay geometry.

use crate::font::{draw_text_centered, draw_text_fitted_left, draw_text_right, push_rect};
use rc_hud::HudVertex;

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
    push_rect(
        &mut out,
        card_x0 - bx,
        card_y0 - by,
        card_x1 + bx,
        card_y1 + by,
        [0.22, 0.26, 0.34, 0.96 * a],
    );
    push_rect(
        &mut out,
        card_x0,
        card_y0,
        card_x1,
        card_y1,
        [0.135, 0.155, 0.192, 0.98 * a],
    );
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
        (
            "1. 原版客户端材质与全景  (assets/minecraft.jar)",
            client_status,
        ),
        (
            "2. 本地 Java 单人服务端  (assets/server/server.jar)",
            server_status,
        ),
        (
            "3. 原版音效与背景音乐  (assets/sounds/music/)",
            audio_status,
        ),
    ];

    let mut ry = card_y1 - 0.27;
    for (label, (st_txt, st_col)) in rows {
        push_rect(
            &mut out,
            card_x0 + 0.045,
            ry - 0.052,
            card_x1 - 0.045,
            ry + 0.052,
            [0.105, 0.122, 0.155, 0.95 * a],
        );
        push_rect(
            &mut out,
            card_x0 + 0.045,
            ry - 0.052,
            card_x0 + 0.055,
            ry + 0.052,
            st_col,
        );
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
        draw_text_right(
            &mut out,
            st_txt,
            card_x1 - 0.075,
            ry,
            0.0050,
            safe_aspect,
            st_col,
        );
        ry -= 0.135;
    }

    // Overall HMCL progress bar
    let bar_x0 = card_x0 + 0.05;
    let bar_x1 = card_x1 - 0.05;
    let bar_y0 = card_y0 + 0.20;
    let bar_y1 = bar_y0 + 0.052;
    let bar_w = bar_x1 - bar_x0;

    draw_text_fitted_left(
        &mut out,
        stage,
        bar_x0,
        bar_y1 + 0.048,
        bar_w * 0.78,
        0.0056,
        safe_aspect,
        [0.94, 0.96, 0.99, a],
    );
    draw_text_right(
        &mut out,
        &format!("{:.0}%", p * 100.0),
        bar_x1,
        bar_y1 + 0.048,
        0.0058,
        safe_aspect,
        accent,
    );

    push_rect(
        &mut out,
        bar_x0 - bx,
        bar_y0 - by,
        bar_x1 + bx,
        bar_y1 + by,
        [0.26, 0.32, 0.42, 0.95 * a],
    );
    push_rect(
        &mut out,
        bar_x0,
        bar_y0,
        bar_x1,
        bar_y1,
        [0.08, 0.095, 0.125, 0.98 * a],
    );

    let fill_x1 = bar_x0 + bar_w * p;
    if p > 0.002 {
        push_rect(&mut out, bar_x0, bar_y0, fill_x1, bar_y1, accent);
        if !is_error {
            let sweep_phase = (elapsed_secs * 0.90).fract();
            let sweep_w = 0.16;
            let sx0 = (bar_x0 - sweep_w + sweep_phase * (bar_w + sweep_w * 2.0)).max(bar_x0);
            let sx1 = (sx0 + sweep_w).min(fill_x1);
            if sx1 > sx0 {
                push_rect(
                    &mut out,
                    sx0,
                    bar_y0,
                    sx1,
                    bar_y1,
                    [1.0, 1.0, 1.0, 0.24 * a],
                );
            }
        }
    }

    // Current file / error detail line
    let detail_col = if is_error {
        [0.98, 0.56, 0.56, a]
    } else {
        [0.68, 0.75, 0.84, 0.95 * a]
    };
    draw_text_fitted_left(
        &mut out,
        detail,
        bar_x0,
        bar_y0 - 0.065,
        bar_w,
        0.0048,
        safe_aspect,
        detail_col,
    );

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

