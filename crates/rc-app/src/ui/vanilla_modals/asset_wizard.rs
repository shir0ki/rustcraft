//! Vanilla Asset Setup Wizard screen.

#![allow(dead_code)]

use super::VanillaModalState;
use crate::inventory::HudSpriteTiles;
use crate::renderer::{HudTexVertex, HudVertex, push_official_button_9slice};
use crate::ui::font::{draw_text_fitted_centered, draw_text_fitted_left, push_rect};
use crate::ui::theme::vanilla_gui_px;
use crate::ui::{UiAction, UiHitbox};

/// N54 (v223): First-launch visual asset download wizard with progress bar, `(current / total)`,
/// live speed `XX.X MB/s`, ETA seconds, inline proxy config, and retry button.
#[allow(clippy::too_many_arguments)]
pub fn append_asset_setup_wizard_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    modals: &VanillaModalState,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(8);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    // Deep Mojang-inspired dark slate backdrop
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.07, 0.08, 0.11, 0.98]);
    let panel_hw = 175.0 * px;
    let panel_hh = 115.0 * py;
    push_rect(
        bg_out,
        -panel_hw - px,
        -panel_hh - py,
        panel_hw + px,
        panel_hh + py,
        [0.24, 0.28, 0.36, 0.95],
    );
    push_rect(
        bg_out,
        -panel_hw,
        -panel_hh,
        panel_hw,
        panel_hh,
        [0.11, 0.13, 0.17, 0.98],
    );

    draw_text_fitted_centered(
        top_out,
        "RustCraft 26.4.1 资源同步向导",
        0.0,
        panel_hh - 18.0 * py,
        panel_hw * 1.85,
        0.0064,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        &modals.wizard_stage,
        0.0,
        panel_hh - 36.0 * py,
        panel_hw * 1.80,
        0.0048,
        safe_aspect,
        if modals.wizard_failed {
            [1.0, 0.45, 0.45, 1.0]
        } else {
            [0.55, 0.85, 1.0, 1.0]
        },
    );

    // Progress bar
    let bar_hw = 148.0 * px;
    let bar_y1 = panel_hh - 48.0 * py;
    let bar_y0 = bar_y1 - 12.0 * py;
    push_rect(
        bg_out,
        -bar_hw - px,
        bar_y0 - py,
        bar_hw + px,
        bar_y1 + py,
        [0.35, 0.38, 0.45, 1.0],
    );
    push_rect(
        bg_out,
        -bar_hw,
        bar_y0,
        bar_hw,
        bar_y1,
        [0.05, 0.06, 0.08, 1.0],
    );
    let fill_frac = modals.wizard_progress.clamp(0.0, 1.0);
    let fill_col = if modals.wizard_failed {
        [0.85, 0.25, 0.25, 1.0]
    } else {
        [0.25, 0.78, 0.35, 1.0]
    };
    push_rect(
        bg_out,
        -bar_hw,
        bar_y0,
        -bar_hw + (bar_hw * 2.0) * fill_frac,
        bar_y1,
        fill_col,
    );

    let eta_str = modals
        .wizard_eta_secs
        .map(|s| format!("剩余 {s} 秒"))
        .unwrap_or_else(|| "计算中...".to_owned());
    let stats_line = if modals.wizard_total > 0 {
        format!(
            "({} / {})  |  {:.1} MB/s  |  {}",
            modals.wizard_current, modals.wizard_total, modals.wizard_speed_mbps, eta_str
        )
    } else {
        modals.wizard_detail.clone()
    };
    draw_text_fitted_centered(
        top_out,
        &stats_line,
        0.0,
        bar_y0 - 12.0 * py,
        panel_hw * 1.85,
        0.0044,
        safe_aspect,
        [0.88, 0.91, 0.96, 0.98],
    );

    if let Some(ref err) = modals.wizard_error {
        draw_text_fitted_centered(
            top_out,
            err,
            0.0,
            bar_y0 - 28.0 * py,
            panel_hw * 1.85,
            0.0040,
            safe_aspect,
            [1.0, 0.55, 0.50, 1.0],
        );
    }

    let push_btn = |bg_out: &mut Vec<HudVertex>,
                    tex_out: &mut Vec<HudTexVertex>,
                    top_out: &mut Vec<HudVertex>,
                    hitboxes: &mut Vec<UiHitbox>,
                    x0: f32,
                    y0: f32,
                    x1: f32,
                    y1: f32,
                    label: &str,
                    act: UiAction| {
        let hov = is_hov(x0, y0, x1, y1);
        let spr = if hov {
            hud_sprites
                .widget_button_highlighted
                .as_ref()
                .or(hud_sprites.widget_button.as_ref())
        } else {
            hud_sprites.widget_button.as_ref()
        };
        if let Some(sp) = spr {
            push_official_button_9slice(tex_out, x0, y0, x1, y1, sp, px, [1.0; 3]);
        } else {
            let bg = if hov {
                [0.30, 0.36, 0.46, 0.98]
            } else {
                [0.20, 0.24, 0.31, 0.96]
            };
            push_rect(bg_out, x0, y0, x1, y1, bg);
        }
        draw_text_fitted_centered(
            top_out,
            label,
            (x0 + x1) * 0.5,
            (y0 + y1) * 0.5,
            (x1 - x0) * 0.90,
            0.0048,
            safe_aspect,
            if hov {
                [1.0, 1.0, 0.65, 1.0]
            } else {
                [0.95, 0.96, 0.98, 1.0]
            },
        );
        hitboxes.push(UiHitbox {
            x0,
            y0,
            x1,
            y1,
            action: act,
        });
    };

    let bh = 20.0 * py;
    if modals.wizard_proxy_open {
        let mode_lbl = format!("代理模式: {}", modals.wizard_proxy_mode);
        let py_row = -panel_hh + 44.0 * py;
        push_btn(
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            -bar_hw,
            py_row,
            -4.0 * px,
            py_row + bh,
            &mode_lbl,
            UiAction::CycleWizardProxyMode,
        );
        let url_hint = if modals.wizard_proxy_url.is_empty() {
            "地址: (直接键入 127.0.0.1:7890)".to_owned()
        } else {
            format!("地址: {}", modals.wizard_proxy_url)
        };
        push_rect(
            bg_out,
            4.0 * px,
            py_row,
            bar_hw,
            py_row + bh,
            [0.04, 0.05, 0.07, 0.98],
        );
        draw_text_fitted_left(
            top_out,
            &url_hint,
            8.0 * px,
            py_row + bh * 0.5,
            bar_hw - 12.0 * px,
            0.0042,
            safe_aspect,
            [0.92, 0.96, 1.0, 1.0],
        );

        let by0 = -panel_hh + 14.0 * py;
        push_btn(
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            -bar_hw,
            by0,
            -4.0 * px,
            by0 + bh,
            "保存代理并重试",
            UiAction::ApplyWizardProxyAndRetry,
        );
        push_btn(
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            4.0 * px,
            by0,
            bar_hw,
            by0 + bh,
            "关闭代理设置",
            UiAction::ToggleWizardProxyEditor,
        );
    } else {
        let by0 = -panel_hh + 18.0 * py;
        push_btn(
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            -bar_hw,
            by0,
            -4.0 * px,
            by0 + bh,
            "配置网络代理",
            UiAction::ToggleWizardProxyEditor,
        );
        push_btn(
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            4.0 * px,
            by0,
            bar_hw,
            by0 + bh,
            "重试失败项",
            UiAction::RetryAssetSync,
        );
    }

    hitboxes
}

