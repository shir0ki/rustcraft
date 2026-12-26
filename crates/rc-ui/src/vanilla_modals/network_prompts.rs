//! Network modal overlays (server links, resource pack prompt, disconnect, chat URL confirmation).


use rc_proto::ServerEdition;

use super::{ResourcePackPromptState, VanillaModalState};
use rc_hud::vanilla_ui_sprites::{draw_vanilla_button, draw_vanilla_panel};
use rc_inventory::HudSpriteTiles;
use rc_hud::{
    HudTexVertex, HudVertex, push_official_button_9slice, push_tiled_gui_sprite,
};
use crate::font::{
    draw_text_centered, draw_text_fitted_centered, draw_text_fitted_left, push_rect,
};
use crate::theme::vanilla_gui_px;
use crate::{UiAction, UiHitbox};

/// N27 (v196): Draw the Pause Menu secondary "Server Links" viewer panel (`ServerLinks`).
pub fn draw_server_links_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    aspect: f32,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let mut hitboxes = Vec::with_capacity(state.server_links.len() + 2);
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.64]);

    let (x0, y0, x1, y1) = (-0.64, -0.62, 0.64, 0.64);
    draw_vanilla_panel(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites.popup_bg.as_ref(),
        px,
        py,
        [0.14, 0.15, 0.18, 0.96],
        [0.04, 0.04, 0.06, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "服务器链接 (Server Links)",
        0.0,
        y1 - 0.08,
        1.12,
        0.0076,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    if state.server_links.is_empty() {
        draw_text_fitted_centered(
            top_out,
            "当前服务器未下发 ServerLinks 链接。",
            0.0,
            0.06,
            1.08,
            0.0058,
            safe_aspect,
            [0.72, 0.74, 0.78, 0.95],
        );
    } else {
        let mut y = y1 - 0.20;
        for (idx, (label, url)) in state.server_links.iter().take(7).enumerate() {
            let ry0 = y - 0.105;
            let ry1 = y;
            push_rect(
                bg_out,
                x0 + 0.04,
                ry0,
                x1 - 0.04,
                ry1,
                [0.22, 0.24, 0.30, 0.94],
            );
            draw_text_fitted_left(
                top_out,
                label,
                x0 + 0.06,
                ry1 - 0.032,
                (x1 - x0) - 0.12,
                0.0054,
                safe_aspect,
                [1.0, 0.96, 0.78, 1.0],
            );
            draw_text_fitted_left(
                top_out,
                url,
                x0 + 0.06,
                ry0 + 0.028,
                (x1 - x0) - 0.12,
                0.0044,
                safe_aspect,
                [0.56, 0.78, 1.0, 0.96],
            );
            hitboxes.push(UiHitbox {
                x0: x0 + 0.04,
                y0: ry0,
                x1: x1 - 0.04,
                y1: ry1,
                action: UiAction::CopyServerLink(idx),
            });
            y -= 0.12;
        }
    }

    let (bx0, by0, bx1, by1) = (-0.22, y0 + 0.04, 0.22, y0 + 0.14);
    draw_vanilla_button(bg_out, tex_out, bx0, by0, bx1, by1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
    draw_text_fitted_centered(
        top_out,
        "返回",
        0.0,
        (by0 + by1) * 0.5,
        0.38,
        0.0062,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    hitboxes.push(UiHitbox {
        x0: bx0,
        y0: by0,
        x1: bx1,
        y1: by1,
        action: UiAction::CloseServerLinksModal,
    });
    hitboxes
}

/// N28 (v197): Draw the Server Resource Pack confirmation modal (Accept / Decline).
pub fn draw_resource_pack_prompt_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &ResourcePackPromptState,
    aspect: f32,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let mut hitboxes = Vec::with_capacity(2);
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.68]);

    let (x0, y0, x1, y1) = (-0.64, -0.44, 0.64, 0.46);
    draw_vanilla_panel(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites.popup_bg.as_ref(),
        px,
        py,
        [0.14, 0.15, 0.18, 0.96],
        [0.04, 0.04, 0.06, 0.96],
    );

    let title = if state.forced {
        "服务器要求使用自定义资源包（必选）"
    } else {
        "服务器推荐使用自定义资源包"
    };
    let title_col = if state.forced {
        [1.0, 0.55, 0.45, 1.0]
    } else {
        [1.0, 0.94, 0.60, 1.0]
    };
    draw_text_fitted_centered(
        top_out,
        title,
        0.0,
        y1 - 0.09,
        1.16,
        0.0068,
        safe_aspect,
        title_col,
    );

    let desc = state
        .prompt
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("是否下载并应用此服务器推送的资源包？");
    draw_text_fitted_centered(
        top_out,
        desc,
        0.0,
        0.16,
        1.14,
        0.0052,
        safe_aspect,
        [0.94, 0.94, 0.96, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        &state.url,
        0.0,
        0.05,
        1.12,
        0.0040,
        safe_aspect,
        [0.60, 0.78, 0.98, 0.95],
    );
    if !state.hash.trim().is_empty() {
        let short_hash: String = state.hash.trim().chars().take(16).collect();
        let hash_lbl = format!("SHA-1 校验: {short_hash}...");
        draw_text_fitted_centered(
            top_out,
            &hash_lbl,
            0.0,
            -0.01,
            1.12,
            0.0038,
            safe_aspect,
            [0.72, 0.84, 0.72, 0.92],
        );
    }

    if state.forced {
        draw_text_fitted_centered(
            top_out,
            "注意：拒绝此必选资源包将立即断开服务器连接。",
            0.0,
            -0.08,
            1.12,
            0.0046,
            safe_aspect,
            [1.0, 0.62, 0.52, 1.0],
        );
    }

    let (ay0, ay1) = (y0 + 0.06, y0 + 0.18);
    let (ax0, ax1) = (-0.54, -0.04);
    draw_vanilla_button(bg_out, tex_out, ax0, ay0, ax1, ay1, hud_sprites, false, false, px, [0.88, 1.0, 0.90]);
    draw_text_fitted_centered(
        top_out,
        "接受并应用",
        (ax0 + ax1) * 0.5,
        (ay0 + ay1) * 0.5,
        0.46,
        0.0056,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    hitboxes.push(UiHitbox {
        x0: ax0,
        y0: ay0,
        x1: ax1,
        y1: ay1,
        action: UiAction::AcceptServerResourcePack,
    });

    let (dx0, dx1) = (0.04, 0.54);
    let decline_bg: [f32; 4] = if state.forced {
        [0.56, 0.20, 0.20, 0.96]
    } else {
        [0.34, 0.36, 0.40, 0.96]
    };
    let decline_lbl = if state.forced {
        "拒绝并断开连接"
    } else {
        "拒绝"
    };
    draw_vanilla_button(bg_out, tex_out, dx0, ay0, dx1, ay1, hud_sprites, false, false, px, [(decline_bg[0] + 0.5).min(1.0), (decline_bg[1] + 0.5).min(1.0), (decline_bg[2] + 0.5).min(1.0)]);
    draw_text_fitted_centered(
        top_out,
        decline_lbl,
        (dx0 + dx1) * 0.5,
        (ay0 + ay1) * 0.5,
        0.46,
        0.0056,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    hitboxes.push(UiHitbox {
        x0: dx0,
        y0: ay0,
        x1: dx1,
        y1: ay1,
        action: UiAction::DeclineServerResourcePack,
    });

    hitboxes
}

/// N29 (v198): Draw the Disconnected Screen with `v89` `TextComponent` kick reason rendering
/// and clickable 「重新连接」 / 「返回服务器列表」 buttons.
pub fn draw_disconnected_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    reason: &str,
    spans: Option<&[rc_proto::text_component::StyledTextSpan]>,
    edition: ServerEdition,
    aspect: f32,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let accent = if edition == ServerEdition::Bedrock {
        [0.22, 0.85, 0.45, 1.0]
    } else {
        [1.0, 0.92, 0.55, 1.0]
    };
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.05, 0.04, 0.05, 0.86]);

    let x0 = -0.62;
    let x1 = 0.62;
    let y0 = -0.40;
    let y1 = 0.42;
    if let Some(spr) = hud_sprites.popup_bg.as_ref() {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0; 3]);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.10, 0.11, 0.14, 0.95]);
    }

    draw_text_centered(
        top_out,
        "连接已断开",
        0.0,
        0.28,
        0.0056,
        safe_aspect,
        [1.0, 0.45, 0.45, 1.0],
    );

    // Render kick reason using `v89` TextComponent rich spans with multi-line wrapping.
    let fallback_spans;
    let render_spans: &[rc_proto::text_component::StyledTextSpan] = match spans {
        Some(s) if !s.is_empty() => s,
        _ => {
            let comp = rc_proto::text_component::parse_legacy_or_json_component(reason);
            fallback_spans =
                rc_proto::text_component::flatten_text_component(&comp, &rc_config::i18n::try_t);
            &fallback_spans
        }
    };
    let wrapped = crate::font::wrap_styled_spans_ndc(render_spans, 1.08, 0.0038, safe_aspect);
    if wrapped.is_empty() {
        draw_text_fitted_centered(
            top_out,
            reason,
            0.0,
            0.08,
            1.08,
            0.0038,
            safe_aspect,
            [0.95, 0.95, 0.95, 1.0],
        );
    } else {
        let mut ly = 0.14_f32;
        for line in wrapped.iter().take(4) {
            crate::font::draw_styled_spans_centered(
                top_out,
                line,
                0.0,
                ly,
                0.0038,
                safe_aspect,
                1.0,
            );
            ly -= 0.062;
        }
    }

    let px = vanilla_gui_px() / safe_aspect;
    let btn_y0 = -0.28;
    let btn_y1 = -0.15;
    if let Some(btn_spr) = hud_sprites.widget_button.as_ref() {
        push_official_button_9slice(tex_out, -0.54, btn_y0, -0.04, btn_y1, btn_spr, px, [1.0; 3]);
        push_official_button_9slice(tex_out, 0.04, btn_y0, 0.54, btn_y1, btn_spr, px, [1.0; 3]);
    } else {
        push_rect(
            bg_out,
            -0.54,
            btn_y0,
            -0.04,
            btn_y1,
            [0.22, 0.24, 0.28, 0.95],
        );
        push_rect(bg_out, 0.04, btn_y0, 0.54, btn_y1, [0.22, 0.24, 0.28, 0.95]);
    }
    let btn_cy = (btn_y0 + btn_y1) * 0.5;
    draw_text_centered(
        top_out,
        "重新连接",
        -0.29,
        btn_cy,
        0.0040,
        safe_aspect,
        accent,
    );
    draw_text_centered(
        top_out,
        "返回服务器列表",
        0.29,
        btn_cy,
        0.0040,
        safe_aspect,
        [0.95, 0.95, 0.95, 1.0],
    );

    vec![
        UiHitbox {
            x0: -0.54,
            y0: btn_y0,
            x1: -0.04,
            y1: btn_y1,
            action: UiAction::ReconnectServer,
        },
        UiHitbox {
            x0: 0.04,
            y0: btn_y0,
            x1: 0.54,
            y1: btn_y1,
            action: UiAction::OpenMultiplayer,
        },
    ]
}


/// R57 (v57): Vanilla external link confirmation modal triggered by chat `ClickEvent::OpenUrl`.
pub fn draw_chat_url_confirm_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    url: &str,
    aspect: f32,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.03, 0.05, 0.76]);
    let w = (0.98 / safe_aspect).clamp(0.76, 1.28);
    let h = 0.44;
    let x0 = -w * 0.5;
    let x1 = w * 0.5;
    let y0 = -h * 0.5;
    let y1 = h * 0.5;
    draw_vanilla_panel(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites.popup_bg.as_ref(),
        px,
        py,
        [0.14, 0.16, 0.21, 0.97],
        [0.04, 0.05, 0.08, 0.96],
    );
    push_rect(bg_out, x0, y1 - 0.006, x1, y1, [0.42, 0.64, 0.96, 0.95]);

    draw_text_centered(
        top_out,
        "Are you sure you want to open this link?",
        0.0,
        y1 - 0.075,
        0.0056,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        url,
        0.0,
        y1 - 0.155,
        w - 0.08,
        0.0046,
        safe_aspect,
        [0.45, 0.85, 1.0, 1.0],
    );
    draw_text_centered(
        top_out,
        "Never open links from people you don't trust!",
        0.0,
        y1 - 0.225,
        0.0040,
        safe_aspect,
        [0.98, 0.68, 0.40, 0.95],
    );

    let mut hbs = Vec::with_capacity(3);
    let gap = 0.022;
    let bw = (w - 0.08 - gap * 2.0) / 3.0;
    let by0 = y0 + 0.045;
    let by1 = by0 + 0.085;
    let btns = [
        (
            "Yes",
            UiAction::ChatConfirmOpenUrl,
            [0.22, 0.56, 0.34, 0.95],
        ),
        (
            "Copy to Clipboard",
            UiAction::ChatCopyPendingUrl,
            [0.26, 0.34, 0.48, 0.95],
        ),
        ("No", UiAction::ChatCancelOpenUrl, [0.54, 0.22, 0.22, 0.95]),
    ];
    for (i, (label, action, col)) in btns.into_iter().enumerate() {
        let bx0 = x0 + 0.04 + i as f32 * (bw + gap);
        let bx1 = bx0 + bw;
        draw_vanilla_button(bg_out, tex_out, bx0, by0, bx1, by1, hud_sprites, false, false, px, [col[0] + 0.45, col[1] + 0.45, col[2] + 0.45]);
        draw_text_fitted_centered(
            top_out,
            label,
            (bx0 + bx1) * 0.5,
            (by0 + by1) * 0.5,
            bw - 0.016,
            0.0044,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hbs.push(UiHitbox {
            x0: bx0,
            y0: by0,
            x1: bx1,
            y1: by1,
            action,
        });
    }
    hbs
}

