#[cfg(feature = "offline-sandbox")]
use crate::renderer::push_isometric_block_icon;
use crate::renderer::{HudTexVertex, HudVertex};
#[cfg(feature = "offline-sandbox")]
use crate::ui::font::draw_text_fitted_left;
use crate::ui::font::{draw_text_fitted_centered, push_rect};
#[cfg(feature = "offline-sandbox")]
use crate::ui::theme::push_themed_button_ex;
use crate::ui::theme::{ButtonStyle, UiTheme, vanilla_gui_px};
use crate::ui::{UiAction, UiHitbox};

#[cfg(feature = "offline-sandbox")]
#[allow(clippy::too_many_arguments)]
pub fn append_singleplayer_worlds_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    worlds: &[crate::local_server::LocalWorldSummary],
    selected_idx: usize,
    search_query: &str,
    scroll_offset: usize,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    pending_delete_world: Option<&str>,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(24);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    if let Some(world_name) = pending_delete_world {
        // Authentic 1:1 Vanilla Minecraft ConfirmScreen (full dimmed panorama backdrop + official 9-slice buttons)
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.02, 0.03, 0.68]);
        draw_text_fitted_centered(
            top_out,
            "你确定要删除这个世界吗？",
            0.0,
            0.22,
            1.40,
            0.0068,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        let warn = format!("“{world_name}”将会永久消失！（真的很久！）");
        draw_text_fitted_centered(
            top_out,
            &warn,
            0.0,
            0.08,
            1.50,
            0.0050,
            safe_aspect,
            [0.92, 0.92, 0.92, 0.98],
        );

        let bh = 20.0 * py;
        let btn_w = 150.0 * px;
        let gap = 10.0 * px;
        let by0 = -0.18;
        let del_x0 = -gap * 0.5 - btn_w;
        let del_x1 = -gap * 0.5;
        let can_x0 = gap * 0.5;
        let can_x1 = gap * 0.5 + btn_w;

        super::push_vanilla_button_9slice(
            theme,
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            del_x0,
            by0,
            del_x1,
            by0 + bh,
            "删除",
            ButtonStyle::Danger,
            safe_aspect,
            is_hov(del_x0, by0, del_x1, by0 + bh),
            hud_sprites,
            UiAction::ConfirmDeleteWorld,
        );
        super::push_vanilla_button_9slice(
            theme,
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            can_x0,
            by0,
            can_x1,
            by0 + bh,
            "取消",
            ButtonStyle::Normal,
            safe_aspect,
            is_hov(can_x0, by0, can_x1, by0 + bh),
            hud_sprites,
            UiAction::CancelDeleteWorld,
        );
        return hitboxes;
    }

    if theme == UiTheme::Bedrock {
        // Authentic Bedrock Edition Ore UI "Play" (游戏) Worlds Screen
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.192, 0.196, 0.200, 0.94]);

        // Top Ore UI Header Bar (#48494A)
        let hdr_y0 = 0.74;
        push_rect(bg_out, -1.0, hdr_y0, 1.0, 1.0, [0.282, 0.286, 0.290, 0.99]);
        push_rect(
            bg_out,
            -1.0,
            hdr_y0 - py,
            1.0,
            hdr_y0,
            [0.118, 0.118, 0.122, 1.0],
        );
        draw_text_fitted_centered(
            top_out,
            "游戏",
            0.0,
            0.87,
            0.80,
            0.0072,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        push_themed_button_ex(
            theme,
            bg_out,
            top_out,
            &mut hitboxes,
            -0.96,
            0.78,
            -0.82,
            0.96,
            "返回",
            ButtonStyle::Normal,
            safe_aspect,
            is_hov(-0.96, 0.78, -0.82, 0.96),
            UiAction::OpenMainMenu,
        );

        // Ore UI 3-Tab Strip: 世界 | Realms | 服务器
        let tab_y0 = 0.56;
        let tab_y1 = hdr_y0 - py;
        let tab_w = 0.62;
        let tabs = [
            (format!("世界 ({})", worlds.len()), true, UiAction::Noop),
            ("Realms".to_owned(), false, UiAction::OpenRealms),
            ("服务器".to_owned(), false, UiAction::OpenMultiplayer),
        ];
        for (i, (label, active, act)) in tabs.into_iter().enumerate() {
            let tx0 = -tab_w * 1.5 + i as f32 * tab_w;
            let tx1 = tx0 + tab_w;
            let bg = if active {
                [0.24, 0.245, 0.25, 0.98]
            } else {
                [0.18, 0.185, 0.19, 0.96]
            };
            push_rect(bg_out, tx0, tab_y0, tx1, tab_y1, bg);
            push_rect(
                bg_out,
                tx1 - px,
                tab_y0,
                tx1,
                tab_y1,
                [0.118, 0.118, 0.122, 1.0],
            );
            if active {
                push_rect(
                    bg_out,
                    tx0,
                    tab_y0,
                    tx1,
                    tab_y0 + 3.0 * py,
                    [0.235, 0.522, 0.153, 1.0],
                );
            }
            let fg = if active {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [0.72, 0.73, 0.76, 1.0]
            };
            draw_text_fitted_centered(
                top_out,
                &label,
                (tx0 + tx1) * 0.5,
                (tab_y0 + tab_y1) * 0.5,
                tab_w * 0.86,
                0.0056,
                safe_aspect,
                fg,
            );
            hitboxes.push(UiHitbox {
                x0: tx0,
                y0: tab_y0,
                x1: tx1,
                y1: tab_y1,
                action: act,
            });
        }
        push_rect(
            bg_out,
            -1.0,
            tab_y0 - py,
            1.0,
            tab_y0,
            [0.118, 0.118, 0.122, 1.0],
        );

        // Centered Ore UI content column
        let cx0 = -0.78;
        let cx1 = 0.78;

        // Primary Emerald CTA: Create New World
        let cta_y1 = 0.48;
        let cta_y0 = cta_y1 - 24.0 * py;
        push_themed_button_ex(
            theme,
            bg_out,
            top_out,
            &mut hitboxes,
            cx0,
            cta_y0,
            cx1,
            cta_y1,
            "创建新的世界",
            ButtonStyle::Primary,
            safe_aspect,
            is_hov(cx0, cta_y0, cx1, cta_y1),
            UiAction::OpenCreateWorld,
        );

        // World cards
        let card_h = 36.0 * py;
        let card_gap = 6.0 * py;
        let mut y = cta_y0 - 10.0 * py - card_h;
        for (idx, w) in worlds.iter().take(4).enumerate() {
            let selected = idx == selected_idx;
            let border = if selected {
                [0.365, 0.675, 0.265, 1.0]
            } else {
                [0.118, 0.118, 0.122, 1.0]
            };
            let fill = if selected {
                [0.27, 0.29, 0.27, 0.98]
            } else {
                [0.255, 0.260, 0.265, 0.98]
            };
            push_rect(bg_out, cx0 - px, y - py, cx1 + px, y + card_h + py, border);
            push_rect(bg_out, cx0, y, cx1, y + card_h, fill);

            // 30x30 framed Grass Block thumbnail
            let ic_x0 = cx0 + 5.0 * px;
            let ic_y0 = y + 3.0 * py;
            let ic_w = 30.0 * px;
            let ic_h = 30.0 * py;
            push_rect(
                bg_out,
                ic_x0,
                ic_y0,
                ic_x0 + ic_w,
                ic_y0 + ic_h,
                [0.12, 0.13, 0.15, 0.98],
            );
            if let Some(grass_faces) = hud_sprites.grass_block_faces {
                push_isometric_block_icon(
                    tex_out,
                    ic_x0 + 3.0 * px,
                    ic_y0 + 3.0 * py,
                    ic_x0 + ic_w - 3.0 * px,
                    ic_y0 + ic_h - 3.0 * py,
                    grass_faces,
                    0,
                );
            }

            let edit_w = 42.0 * px;
            let edit_x0 = cx1 - edit_w - 6.0 * px;
            let edit_x1 = cx1 - 6.0 * px;
            let edit_y0 = y + 7.0 * py;
            let edit_y1 = y + card_h - 7.0 * py;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                edit_x0,
                edit_y0,
                edit_x1,
                edit_y1,
                "编辑",
                ButtonStyle::Disabled,
                safe_aspect,
                false,
                UiAction::Noop,
            );

            let tx = ic_x0 + ic_w + 8.0 * px;
            let max_tw = (edit_x0 - tx) - 6.0 * px;
            draw_text_fitted_left(
                top_out,
                &w.config.display_name,
                tx,
                y + 24.5 * py,
                max_tw,
                0.0058,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            let sub = format!(
                "{}模式  •  难度: {}  •  v{}",
                w.config.gamemode.label(),
                w.config.difficulty.label(),
                rc_data::VANILLA_VERSION
            );
            draw_text_fitted_left(
                top_out,
                &sub,
                tx,
                y + 11.5 * py,
                max_tw,
                0.0044,
                safe_aspect,
                [0.74, 0.76, 0.80, 0.98],
            );

            hitboxes.push(UiHitbox {
                x0: cx0,
                y0: y,
                x1: edit_x0 - 2.0 * px,
                y1: y + card_h,
                action: UiAction::PlaySelectedWorld,
            });
            y -= card_h + card_gap;
        }

        return hitboxes;
    }

    // Exact Vanilla Minecraft Java Edition 26.4.1 Select World Screen
    let header_y = 0.54;
    let footer_y = -0.52;
    super::push_vanilla_menu_backdrop(bg_out, tex_out, header_y, footer_y, gp, hud_sprites);

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;

    // Header: Title "选择世界" + 200x20 pure-black world search box
    draw_text_fitted_centered(
        top_out,
        "选择世界",
        sh_x,
        0.86 - sh_y,
        1.10,
        0.0066,
        safe_aspect,
        [0.12, 0.12, 0.12, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "选择世界",
        0.0,
        0.86,
        1.10,
        0.0066,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let search_w = 200.0 * px;
    let search_h = 20.0 * py;
    let search_y0 = 0.60;
    super::push_vanilla_text_field(
        bg_out,
        tex_out,
        top_out,
        -search_w * 0.5,
        search_y0,
        search_w * 0.5,
        search_y0 + search_h,
        search_query,
        true,
        gp,
        safe_aspect,
        hud_sprites,
    );

    let q = search_query.trim().to_ascii_lowercase();
    let filtered: Vec<(usize, &crate::local_server::LocalWorldSummary)> = worlds
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            q.is_empty()
                || w.config.display_name.to_ascii_lowercase().contains(&q)
                || w.config.folder_name.to_ascii_lowercase().contains(&q)
        })
        .collect();

    // Vanilla 270px wide world rows, 36px tall with 32x32 icon & 3 lines of text
    let row_w = 270.0 * px;
    let row_h = 36.0 * py;
    let row_gap = 2.0 * py;
    let max_visible = 3usize;
    let max_scroll = filtered.len().saturating_sub(max_visible);
    let start_idx = scroll_offset.min(max_scroll);
    let rx0 = -row_w * 0.5;
    let rx1 = row_w * 0.5;

    if filtered.is_empty() {
        let empty_msg = if worlds.is_empty() {
            "暂无世界 — 点击下方“创建新的世界”"
        } else {
            "未找到匹配的世界"
        };
        draw_text_fitted_centered(
            top_out,
            empty_msg,
            0.0,
            0.04,
            1.40,
            0.0052,
            safe_aspect,
            [0.76, 0.78, 0.82, 0.96],
        );
    } else {
        let mut y = header_y - 3.0 * py - row_h;
        for &(orig_idx, w) in filtered.iter().skip(start_idx).take(max_visible) {
            let selected = orig_idx == selected_idx;
            if selected {
                push_rect(
                    bg_out,
                    rx0 - px,
                    y - py,
                    rx1 + px,
                    y + row_h + py,
                    [0.88, 0.88, 0.88, 1.0],
                );
                push_rect(bg_out, rx0, y, rx1, y + row_h, [0.0, 0.0, 0.0, 0.96]);
            }
            // 32x32 Vanilla world icon
            let ic_x0 = rx0 + 2.0 * px;
            let ic_y0 = y + 2.0 * py;
            let ic_sz_x = 32.0 * px;
            let ic_sz_y = 32.0 * py;
            push_rect(
                bg_out,
                ic_x0,
                ic_y0,
                ic_x0 + ic_sz_x,
                ic_y0 + ic_sz_y,
                [0.10, 0.12, 0.15, 0.94],
            );
            if let Some(grass_faces) = hud_sprites.grass_block_faces {
                let pad_x = 3.0 * px;
                let pad_y = 3.0 * py;
                push_isometric_block_icon(
                    tex_out,
                    ic_x0 + pad_x,
                    ic_y0 + pad_y,
                    ic_x0 + ic_sz_x - pad_x,
                    ic_y0 + ic_sz_y - pad_y,
                    grass_faces,
                    0,
                );
            }
            // Subtle play overlay on selected world icon
            if selected {
                push_rect(
                    top_out,
                    ic_x0,
                    ic_y0,
                    ic_x0 + ic_sz_x,
                    ic_y0 + ic_sz_y,
                    [0.60, 0.60, 0.60, 0.22],
                );
                draw_text_fitted_centered(
                    top_out,
                    "▶",
                    ic_x0 + ic_sz_x * 0.54,
                    ic_y0 + ic_sz_y * 0.5,
                    ic_sz_x * 0.55,
                    0.0072,
                    safe_aspect,
                    [1.0, 1.0, 1.0, 0.90],
                );
            }

            // 3-line Vanilla world entry typography
            let tx = ic_x0 + ic_sz_x + 5.0 * px;
            let max_tw = (rx1 - tx) - 4.0 * px;
            draw_text_fitted_left(
                top_out,
                &w.config.display_name,
                tx + sh_x,
                y + 28.0 * py - sh_y,
                max_tw,
                0.0054,
                safe_aspect,
                [0.10, 0.10, 0.10, 0.96],
            );
            draw_text_fitted_left(
                top_out,
                &w.config.display_name,
                tx,
                y + 28.0 * py,
                max_tw,
                0.0054,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );

            let icon_mark = if w.has_icon_png { " [封面]" } else { "" };
            let line2 = format!("{} ({}){}", w.config.folder_name, w.last_played, icon_mark);
            draw_text_fitted_left(
                top_out,
                &line2,
                tx,
                y + 17.5 * py,
                max_tw,
                0.0044,
                safe_aspect,
                [0.502, 0.502, 0.502, 1.0],
            );

            let cheats_str = if w.config.allow_cheats {
                "，作弊"
            } else {
                ""
            };
            let line3 = format!(
                "{}模式{}，版本: {}",
                w.config.gamemode.label(),
                cheats_str,
                w.version
            );
            draw_text_fitted_left(
                top_out,
                &line3,
                tx,
                y + 7.5 * py,
                max_tw,
                0.0044,
                safe_aspect,
                [0.502, 0.502, 0.502, 1.0],
            );

            hitboxes.push(UiHitbox {
                x0: rx0,
                y0: y,
                x1: rx1,
                y1: y + row_h,
                action: UiAction::SelectWorldRow(orig_idx),
            });
            y -= row_h + row_gap;
        }
    }

    // Right-edge 6px vertical scrollbar
    let sb_x0 = rx1 + 6.0 * px;
    let visible_frac = (max_visible as f32 / filtered.len().max(1) as f32).clamp(0.22, 0.85);
    let scroll_frac = if max_scroll == 0 {
        0.0
    } else {
        start_idx as f32 / max_scroll as f32
    };
    super::push_vanilla_scrollbar(
        bg_out,
        tex_out,
        sb_x0,
        footer_y + 2.0 * py,
        header_y - 2.0 * py,
        scroll_frac,
        visible_frac,
        gp,
        safe_aspect,
        hud_sprites,
    );

    // Exact Vanilla 2-row / 6-button footer (total width 308px):
    // Row 1: Play Selected World (150x20) | Create New World (150x20)
    // Row 2: Edit (72x20) | Delete (72x20) | Re-Create (72x20) | Cancel (72x20)
    let has_selection = !worlds.is_empty() && selected_idx < worlds.len();
    let sel_style = if has_selection {
        ButtonStyle::Normal
    } else {
        ButtonStyle::Disabled
    };
    let big_w = 150.0 * px;
    let gap_mid = 8.0 * px;
    let bh = 20.0 * py;
    let lx0 = -gap_mid * 0.5 - big_w;
    let lx1 = -gap_mid * 0.5;
    let rx0_b = gap_mid * 0.5;
    let rx1_b = gap_mid * 0.5 + big_w;

    let row1_y = -0.71;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        row1_y,
        lx1,
        row1_y + bh,
        "进入选中的世界",
        sel_style,
        safe_aspect,
        is_hov(lx0, row1_y, lx1, row1_y + bh),
        hud_sprites,
        UiAction::PlaySelectedWorld,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        rx0_b,
        row1_y,
        rx1_b,
        row1_y + bh,
        "创建新的世界",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0_b, row1_y, rx1_b, row1_y + bh),
        hud_sprites,
        UiAction::OpenCreateWorld,
    );

    let row2_y = -0.92;
    let sm_w = 72.0 * px;
    let sm_gap = 6.0 * px;
    let b0_x0 = lx0;
    let b0_x1 = b0_x0 + sm_w;
    let b1_x0 = b0_x1 + sm_gap;
    let b1_x1 = b1_x0 + sm_w;
    let b2_x0 = rx0_b;
    let b2_x1 = b2_x0 + sm_w;
    let b3_x0 = b2_x1 + sm_gap;
    let b3_x1 = b3_x0 + sm_w;

    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        b0_x0,
        row2_y,
        b0_x1,
        row2_y + bh,
        "编辑",
        sel_style,
        safe_aspect,
        is_hov(b0_x0, row2_y, b0_x1, row2_y + bh),
        hud_sprites,
        UiAction::OpenEditWorld,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        b1_x0,
        row2_y,
        b1_x1,
        row2_y + bh,
        "删除",
        sel_style,
        safe_aspect,
        is_hov(b1_x0, row2_y, b1_x1, row2_y + bh),
        hud_sprites,
        UiAction::DeleteSelectedWorld,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        b2_x0,
        row2_y,
        b2_x1,
        row2_y + bh,
        "重建",
        sel_style,
        safe_aspect,
        is_hov(b2_x0, row2_y, b2_x1, row2_y + bh),
        hud_sprites,
        UiAction::RecreateSelectedWorld,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        b3_x0,
        row2_y,
        b3_x1,
        row2_y + bh,
        "取消",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(b3_x0, row2_y, b3_x1, row2_y + bh),
        hud_sprites,
        UiAction::OpenMainMenu,
    );

    hitboxes
}

/// 1:1 Vanilla Minecraft Java 26.3 "Create New World" screen bound directly to local Java `server.jar`.
#[cfg(feature = "offline-sandbox")]
#[allow(clippy::too_many_arguments)]
pub fn append_create_world_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    draft: &crate::local_server::LocalWorldConfig,
    seed_focused: bool,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(16);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;

    let header_y = 0.68;
    let footer_y = -0.58;
    super::push_vanilla_menu_backdrop(bg_out, tex_out, header_y, footer_y, gp, hud_sprites);

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    // Title
    draw_text_fitted_centered(
        top_out,
        "创建新的世界",
        sh_x,
        0.84 - sh_y,
        1.20,
        0.0068,
        safe_aspect,
        [0.12, 0.12, 0.12, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "创建新的世界",
        0.0,
        0.84,
        1.20,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let bw = 210.0 * px;
    let bh = 20.0 * py;
    let x0 = -bw * 0.5;
    let x1 = bw * 0.5;

    // 1. World Name Input Box
    draw_text_fitted_left(
        top_out,
        "世界名称",
        x0,
        0.56,
        bw,
        0.0050,
        safe_aspect,
        [0.80, 0.82, 0.86, 1.0],
    );
    let name_y0 = 0.34;
    super::push_vanilla_text_field(
        bg_out,
        tex_out,
        top_out,
        x0,
        name_y0,
        x1,
        name_y0 + bh,
        &draft.display_name,
        !seed_focused,
        gp,
        safe_aspect,
        hud_sprites,
    );
    hitboxes.push(UiHitbox {
        x0,
        y0: name_y0,
        x1,
        y1: name_y0 + bh,
        action: UiAction::FocusNewWorldName,
    });

    // 2. Game Mode toggle button
    let gm_y0 = 0.10;
    let gm_lbl = format!("游戏模式: {}", draft.gamemode.label());
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        gm_y0,
        x1,
        gm_y0 + bh,
        &gm_lbl,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x0, gm_y0, x1, gm_y0 + bh),
        hud_sprites,
        UiAction::CycleNewWorldGameMode,
    );

    // 3. Difficulty + Allow Commands row
    let row3_y0 = -0.14;
    let half_w = 102.0 * px;
    let diff_lbl = format!("难度: {}", draft.difficulty.label());
    let cheats_lbl = format!("允许命令: {}", if draft.allow_cheats { "开" } else { "关" });
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        row3_y0,
        x0 + half_w,
        row3_y0 + bh,
        &diff_lbl,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x0, row3_y0, x0 + half_w, row3_y0 + bh),
        hud_sprites,
        UiAction::CycleNewWorldDifficulty,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x1 - half_w,
        row3_y0,
        x1,
        row3_y0 + bh,
        &cheats_lbl,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x1 - half_w, row3_y0, x1, row3_y0 + bh),
        hud_sprites,
        UiAction::ToggleNewWorldCheats,
    );

    // 4. World Seed Input Box (optional)
    draw_text_fitted_left(
        top_out,
        "世界种子 (留空则由 Java 服务端随机生成)",
        x0,
        -0.24,
        bw * 1.4,
        0.0046,
        safe_aspect,
        [0.75, 0.78, 0.82, 1.0],
    );
    let seed_y0 = -0.46;
    super::push_vanilla_text_field(
        bg_out,
        tex_out,
        top_out,
        x0,
        seed_y0,
        x1,
        seed_y0 + bh,
        &draft.seed,
        seed_focused,
        gp,
        safe_aspect,
        hud_sprites,
    );
    hitboxes.push(UiHitbox {
        x0,
        y0: seed_y0,
        x1,
        y1: seed_y0 + bh,
        action: UiAction::FocusNewWorldSeed,
    });
    draw_text_fitted_centered(
        top_out,
        "Tab 切换输入框 | 支持中文输入法 | Ctrl/Cmd+C/V 复制粘贴",
        0.0,
        seed_y0 - 0.055,
        1.5,
        0.0036,
        safe_aspect,
        [0.72, 0.78, 0.84, 0.90],
    );

    // Footer: Create New World + Cancel
    let btn_w = 150.0 * px;
    let gap_x = 8.0 * px;
    let by0 = -0.84;
    let lx0 = -gap_x * 0.5 - btn_w;
    let lx1 = -gap_x * 0.5;
    let rx0 = gap_x * 0.5;
    let rx1 = gap_x * 0.5 + btn_w;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        by0,
        lx1,
        by0 + bh,
        "创建新的世界",
        ButtonStyle::Primary,
        safe_aspect,
        is_hov(lx0, by0, lx1, by0 + bh),
        hud_sprites,
        UiAction::ConfirmCreateWorld,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        rx0,
        by0,
        rx1,
        by0 + bh,
        "取消",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, by0, rx1, by0 + bh),
        hud_sprites,
        UiAction::PlaySingleplayer,
    );

    hitboxes
}

/// Vanilla-style screen shown while booting the local Java singleplayer server & generating the world.
pub fn append_connecting_local_server_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    world_name: &str,
    status_line: &str,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(4);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.58, gp, hud_sprites);

    let title = format!("正在启动本地 Java 服务端: {world_name}");
    draw_text_fitted_centered(
        top_out,
        &title,
        0.0,
        0.24,
        1.50,
        0.0066,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        status_line,
        0.0,
        0.08,
        1.60,
        0.0048,
        safe_aspect,
        [0.76, 0.84, 0.94, 0.96],
    );
    #[cfg(feature = "offline-sandbox")]
    let local_pct = crate::local_server::parse_spawn_progress_pct(status_line);
    #[cfg(not(feature = "offline-sandbox"))]
    let local_pct: Option<u8> = None;
    if let Some(pct) = local_pct.or_else(|| {
        status_line
            .split("正在生成出生点区域:")
            .nth(1)
            .and_then(|t| t.trim().split('%').next())
            .and_then(|n| n.parse::<u8>().ok())
    }) {
        let bar_hw = 120.0 * px;
        let by0 = -0.08;
        let by1 = by0 + 10.0 * py;
        push_rect(
            bg_out,
            -bar_hw - px,
            by0 - py,
            bar_hw + px,
            by1 + py,
            [0.45, 0.50, 0.58, 1.0],
        );
        push_rect(bg_out, -bar_hw, by0, bar_hw, by1, [0.06, 0.08, 0.10, 1.0]);
        push_rect(
            bg_out,
            -bar_hw,
            by0,
            -bar_hw + (bar_hw * 2.0) * (pct.min(100) as f32 / 100.0),
            by1,
            [0.28, 0.82, 0.36, 1.0],
        );
    }

    let bw = 150.0 * px;
    let bh = 20.0 * py;
    let x0 = -bw * 0.5;
    let x1 = bw * 0.5;
    let y0 = -0.32;
    let hov =
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y0 + bh;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        y0,
        x1,
        y0 + bh,
        "取消",
        ButtonStyle::Normal,
        safe_aspect,
        hov,
        hud_sprites,
        UiAction::CancelLocalServer,
    );
    hitboxes
}

/// N57 (v226): Singleplayer "Edit World" screen supporting Rename, ZIP Backup, and Open World Folder.
#[cfg(feature = "offline-sandbox")]
#[allow(clippy::too_many_arguments)]
pub fn append_edit_world_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    modals: &crate::ui::vanilla_modals::VanillaModalState,
    hud_sprites: &crate::inventory::HudSpriteTiles,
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

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.64, gp, hud_sprites);
    draw_text_fitted_centered(
        top_out,
        "编辑世界",
        0.0,
        0.84,
        1.10,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let bw = 200.0 * px;
    let bh = 20.0 * py;
    let x0 = -bw * 0.5;
    let x1 = bw * 0.5;

    draw_text_fitted_left(
        top_out,
        "世界名称 (直接输入修改)",
        x0,
        0.58,
        bw,
        0.0046,
        safe_aspect,
        [0.80, 0.84, 0.90, 1.0],
    );
    let name_y0 = 0.36;
    super::push_vanilla_text_field(
        bg_out,
        tex_out,
        top_out,
        x0,
        name_y0,
        x1,
        name_y0 + bh,
        &modals.edit_world_name,
        true,
        gp,
        safe_aspect,
        hud_sprites,
    );

    let mut y = 0.12;
    let gap = 6.0 * py;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        y,
        x1,
        y + bh,
        "打开世界文件夹",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x0, y, x1, y + bh),
        hud_sprites,
        UiAction::OpenSelectedWorldFolder,
    );
    y -= bh + gap;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        y,
        x1,
        y + bh,
        "制作备份 (backups/*.zip)",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x0, y, x1, y + bh),
        hud_sprites,
        UiAction::BackupSelectedWorld,
    );
    y -= bh + gap;
    if !modals.edit_world_status.is_empty() {
        draw_text_fitted_centered(
            top_out,
            &modals.edit_world_status,
            0.0,
            y + 6.0 * py,
            1.60,
            0.0044,
            safe_aspect,
            [0.65, 0.95, 0.72, 1.0],
        );
    }

    let half_w = 96.0 * px;
    let fy0 = -0.82;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        fy0,
        x0 + half_w,
        fy0 + bh,
        "保存",
        ButtonStyle::Primary,
        safe_aspect,
        is_hov(x0, fy0, x0 + half_w, fy0 + bh),
        hud_sprites,
        UiAction::SaveEditWorldName,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x1 - half_w,
        fy0,
        x1,
        fy0 + bh,
        "取消",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x1 - half_w, fy0, x1, fy0 + bh),
        hud_sprites,
        UiAction::PlaySingleplayer,
    );

    hitboxes
}

#[cfg(not(feature = "offline-sandbox"))]
#[allow(clippy::too_many_arguments)]
pub fn append_singleplayer_frontend_notice_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(4);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.68, gp, hud_sprites);
    draw_text_fitted_centered(
        top_out,
        "单人游戏（纯前端模式）",
        0.0,
        0.84,
        1.55,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        "当前默认构建为纯粹的 Java 26.4.1 联机前端",
        0.0,
        0.24,
        1.55,
        0.0056,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        "请前往「多人游戏」连接本地官方服务端 Sidecar (127.0.0.1:25565) 或远程服务器",
        0.0,
        0.10,
        1.75,
        0.0044,
        safe_aspect,
        [0.86, 0.90, 0.96, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "如需内置离线沙盒，请使用 --features offline-sandbox 重新构建",
        0.0,
        -0.02,
        1.75,
        0.0040,
        safe_aspect,
        [0.68, 0.72, 0.78, 0.92],
    );

    let bh = 20.0 * py;
    let bw = 150.0 * px;
    let gap = 10.0 * px;
    let by0 = -0.28;
    let mp_x0 = -gap * 0.5 - bw;
    let mp_x1 = -gap * 0.5;
    let back_x0 = gap * 0.5;
    let back_x1 = gap * 0.5 + bw;

    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        mp_x0,
        by0,
        mp_x1,
        by0 + bh,
        "前往多人游戏",
        ButtonStyle::Primary,
        safe_aspect,
        is_hov(mp_x0, by0, mp_x1, by0 + bh),
        hud_sprites,
        UiAction::OpenMultiplayer,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        back_x0,
        by0,
        back_x1,
        by0 + bh,
        "返回标题画面",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(back_x0, by0, back_x1, by0 + bh),
        hud_sprites,
        UiAction::OpenMainMenu,
    );

    hitboxes
}
