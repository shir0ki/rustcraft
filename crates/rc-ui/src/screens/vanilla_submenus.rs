//! Vanilla Java Edition 1.12 -> 26.4.1 Options Sub-Screens & Functional Workstations:
//! - Skin Customization, Chat Settings, Accessibility Settings, Resource Packs,
//!   Online / Telemetry Options, Credits & Attribution, Open to LAN, Realms.
//!
//! R53 + R54: Uses strongly-typed `VideoOption` and full `i18n` localization.

use rc_config::i18n;
use rc_inventory::HudSpriteTiles;
use rc_hud::{HudTexVertex, HudVertex};
use rc_config::settings::{VideoOption, VideoSettings};
use crate::font::{draw_text_fitted_centered, draw_text_fitted_left, push_rect};
use crate::theme::{ButtonStyle, UiTheme, vanilla_gui_px};
use crate::{UiAction, UiHitbox};

fn render_two_col_options_page(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    title: &str,
    items: &[(String, UiAction)],
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let mut hitboxes = Vec::with_capacity(items.len() + 2);
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.68, gp, hud_sprites);
    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    draw_text_fitted_centered(
        top_out,
        title,
        sh_x,
        0.86 - sh_y,
        1.20,
        0.0068,
        safe_aspect,
        [0.14, 0.14, 0.14, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        title,
        0.0,
        0.86,
        1.20,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let col_w = 152.0 * px;
    let gap_x = 8.0 * px;
    let bh = 18.0 * py;
    let gap_y = 3.5 * py;
    let lx0 = -gap_x * 0.5 - col_w;
    let lx1 = -gap_x * 0.5;
    let rx0 = gap_x * 0.5;
    let rx1 = gap_x * 0.5 + col_w;
    let start_y = 0.54;

    for (idx, (label, act)) in items.iter().enumerate() {
        let row = idx / 2;
        let is_right = (idx % 2) == 1;
        let y0 = start_y - row as f32 * (bh + gap_y);
        if y0 < -0.64 {
            break;
        }
        let (x0, x1) = if is_right { (rx0, rx1) } else { (lx0, lx1) };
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
            label,
            ButtonStyle::Normal,
            safe_aspect,
            is_hov(x0, y0, x1, y0 + bh),
            hud_sprites,
            *act,
        );
    }

    let done_w = 200.0 * px;
    let done_y0 = -0.88;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        -done_w * 0.5,
        done_y0,
        done_w * 0.5,
        done_y0 + 20.0 * py,
        &i18n::t("gui.done"),
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(-done_w * 0.5, done_y0, done_w * 0.5, done_y0 + 20.0 * py),
        hud_sprites,
        UiAction::BackScreen,
    );
    hitboxes
}

#[allow(clippy::too_many_arguments)]
pub fn append_skin_customization_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &VideoSettings,
    main_hand_left: bool,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let on = i18n::t("gui.on");
    let off = i18n::t("gui.off");
    let on_off = |bit: u8| {
        if (cfg.skin_layers_mask & (1 << bit)) != 0 {
            on.as_str()
        } else {
            off.as_str()
        }
    };
    let hand = if main_hand_left {
        i18n::t("submenu.skin.hand_left")
    } else {
        i18n::t("submenu.skin.hand_right")
    };
    let items = vec![
        (
            format!("{}: {}", i18n::t("submenu.skin.cape"), on_off(0)),
            UiAction::VideoOption(VideoOption::SkinCape),
        ),
        (
            format!("{}: {}", i18n::t("submenu.skin.jacket"), on_off(1)),
            UiAction::VideoOption(VideoOption::SkinJacket),
        ),
        (
            format!("{}: {}", i18n::t("submenu.skin.left_sleeve"), on_off(2)),
            UiAction::VideoOption(VideoOption::SkinLeftSleeve),
        ),
        (
            format!("{}: {}", i18n::t("submenu.skin.right_sleeve"), on_off(3)),
            UiAction::VideoOption(VideoOption::SkinRightSleeve),
        ),
        (
            format!("{}: {}", i18n::t("submenu.skin.left_pants"), on_off(4)),
            UiAction::VideoOption(VideoOption::SkinLeftPants),
        ),
        (
            format!("{}: {}", i18n::t("submenu.skin.right_pants"), on_off(5)),
            UiAction::VideoOption(VideoOption::SkinRightPants),
        ),
        (
            format!("{}: {}", i18n::t("submenu.skin.hat"), on_off(6)),
            UiAction::VideoOption(VideoOption::SkinHat),
        ),
        (
            format!("{}: {hand}", i18n::t("submenu.skin.main_hand")),
            UiAction::ControlsClickOption(4),
        ),
    ];
    let title = i18n::t("submenu.skin.title");
    render_two_col_options_page(
        bg_out,
        tex_out,
        top_out,
        aspect,
        &title,
        &items,
        theme,
        hud_sprites,
        cursor_ndc,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn append_chat_settings_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &VideoSettings,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let on = i18n::t("gui.on");
    let off = i18n::t("gui.off");
    let flag = |b: bool| if b { on.as_str() } else { off.as_str() };
    let vis = match cfg.chat_visibility {
        0 => i18n::t("submenu.chat.vis.shown"),
        1 => i18n::t("submenu.chat.vis.commands"),
        _ => i18n::t("submenu.chat.vis.hidden"),
    };
    let bg_scope = if cfg.text_bg_everywhere {
        i18n::t("submenu.chat.bg_everywhere")
    } else {
        i18n::t("submenu.chat.bg_chat_only")
    };
    let items = vec![
        (
            format!("{}: {vis}", i18n::t("submenu.chat.vis")),
            UiAction::VideoOption(VideoOption::ChatVisibility),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.chat.colors"),
                flag(cfg.chat_colors)
            ),
            UiAction::VideoOption(VideoOption::ChatColors),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.chat.links"),
                flag(cfg.chat_web_links)
            ),
            UiAction::VideoOption(VideoOption::ChatWebLinks),
        ),
        (
            format!(
                "{}: {}%",
                i18n::t("submenu.chat.opacity"),
                cfg.chat_text_opacity
            ),
            UiAction::VideoOption(VideoOption::ChatTextOpacity),
        ),
        (
            format!(
                "{}: {}%",
                i18n::t("submenu.chat.bg_opacity"),
                cfg.text_bg_opacity
            ),
            UiAction::VideoOption(VideoOption::TextBgOpacity),
        ),
        (
            format!(
                "{}: {}%",
                i18n::t("submenu.chat.line_spacing"),
                cfg.chat_line_spacing
            ),
            UiAction::VideoOption(VideoOption::ChatLineSpacing),
        ),
        (
            format!(
                "{}: {:.1}s",
                i18n::t("submenu.chat.delay"),
                cfg.chat_delay_tenths as f32 / 10.0
            ),
            UiAction::VideoOption(VideoOption::ChatDelay),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.chat.suggestions"),
                flag(cfg.command_suggestions)
            ),
            UiAction::VideoOption(VideoOption::CommandSuggestions),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.chat.reduced_debug"),
                flag(cfg.reduced_debug_info)
            ),
            UiAction::VideoOption(VideoOption::ReducedDebugInfo),
        ),
        (
            format!("{}: {bg_scope}", i18n::t("submenu.chat.bg_scope")),
            UiAction::VideoOption(VideoOption::TextBgEverywhere),
        ),
    ];
    let title = i18n::t("submenu.chat.title");
    render_two_col_options_page(
        bg_out,
        tex_out,
        top_out,
        aspect,
        &title,
        &items,
        theme,
        hud_sprites,
        cursor_ndc,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn append_accessibility_settings_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &VideoSettings,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let on = i18n::t("gui.on");
    let off = i18n::t("gui.off");
    let flag = |b: bool| if b { on.as_str() } else { off.as_str() };
    let nar = match cfg.narrator_mode {
        0 => off.clone(),
        1 => i18n::t("submenu.access.narrator.all"),
        2 => i18n::t("submenu.access.narrator.chat"),
        _ => i18n::t("submenu.access.narrator.system"),
    };
    let items = vec![
        (
            format!("{}: {nar}", i18n::t("submenu.access.narrator")),
            UiAction::VideoOption(VideoOption::NarratorMode),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("video.opt.high_contrast"),
                flag(cfg.high_contrast)
            ),
            UiAction::VideoOption(VideoOption::HighContrast),
        ),
        (
            format!("{}: {}/10", i18n::t("video.opt.menu_blur"), cfg.menu_blur),
            UiAction::VideoOption(VideoOption::MenuBlur),
        ),
        (
            format!(
                "{}: {:.1}x",
                i18n::t("submenu.access.notify_time"),
                cfg.notification_time as f32 / 10.0
            ),
            UiAction::VideoOption(VideoOption::NotificationTime),
        ),
        (
            format!(
                "{}: {}%",
                i18n::t("submenu.access.distortion"),
                cfg.distortion_effects
            ),
            UiAction::VideoOption(VideoOption::DistortionEffects),
        ),
        (
            format!(
                "{}: {}%",
                i18n::t("submenu.access.fov_scale"),
                cfg.fov_effects_scale
            ),
            UiAction::VideoOption(VideoOption::FovEffectsScale),
        ),
        (
            format!(
                "{}: {}%",
                i18n::t("submenu.access.darkness"),
                cfg.darkness_pulsing
            ),
            UiAction::VideoOption(VideoOption::DarknessPulsing),
        ),
        (
            format!("{}: {}%", i18n::t("video.opt.damage_tilt"), cfg.damage_tilt),
            UiAction::VideoOption(VideoOption::DamageTilt),
        ),
        (
            format!(
                "{}: {}%",
                i18n::t("submenu.access.glint_speed"),
                cfg.glint_speed
            ),
            UiAction::VideoOption(VideoOption::GlintSpeed),
        ),
        (
            format!(
                "{}: {}%",
                i18n::t("submenu.access.glint_strength"),
                cfg.glint_strength
            ),
            UiAction::VideoOption(VideoOption::GlintStrength),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("video.opt.hide_sky_flashes"),
                flag(cfg.hide_sky_flashes)
            ),
            UiAction::VideoOption(VideoOption::HideSkyFlashes),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.access.mono_logo"),
                flag(cfg.monochrome_logo)
            ),
            UiAction::VideoOption(VideoOption::MonochromeLogo),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.access.hide_splash"),
                flag(cfg.hide_splash_texts)
            ),
            UiAction::VideoOption(VideoOption::HideSplashTexts),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.access.minecart_rot"),
                flag(cfg.rotate_with_minecart)
            ),
            UiAction::VideoOption(VideoOption::RotateWithMinecart),
        ),
    ];
    let title = i18n::t("submenu.access.title");
    render_two_col_options_page(
        bg_out,
        tex_out,
        top_out,
        aspect,
        &title,
        &items,
        theme,
        hud_sprites,
        cursor_ndc,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn append_resource_packs_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    scanned_packs: &[rc_assets::ScannedResourcePack],
    selected_ids: &[String],
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let mut hitboxes = Vec::with_capacity(32);
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.68, gp, hud_sprites);
    draw_text_fitted_centered(
        top_out,
        &i18n::t("submenu.rp.title"),
        0.0,
        0.86,
        1.45,
        0.0064,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        &i18n::t("submenu.rp.subtitle"),
        0.0,
        0.76,
        1.65,
        0.0040,
        safe_aspect,
        [0.78, 0.78, 0.82, 1.0],
    );

    let col_w = 162.0 * px;
    let lx0 = -col_w - 8.0 * px;
    let rx0 = 8.0 * px;
    let list_y0 = -0.62;
    let list_y1 = 0.66;
    push_rect(
        bg_out,
        lx0,
        list_y0,
        lx0 + col_w,
        list_y1,
        [0.05, 0.05, 0.06, 0.80],
    );
    push_rect(
        bg_out,
        rx0,
        list_y0,
        rx0 + col_w,
        list_y1,
        [0.05, 0.05, 0.06, 0.80],
    );
    draw_text_fitted_centered(
        top_out,
        &i18n::t("submenu.rp.available"),
        lx0 + col_w * 0.5,
        0.60,
        col_w,
        0.0050,
        safe_aspect,
        [0.92, 0.92, 0.92, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        &i18n::t("submenu.rp.selected"),
        rx0 + col_w * 0.5,
        0.60,
        col_w,
        0.0050,
        safe_aspect,
        [0.92, 0.92, 0.92, 1.0],
    );

    let row_h = 34.0 * py;
    let row_gap = 4.0 * py;
    let icon_w = 28.0 * px;
    let icon_h = 28.0 * py;

    let available: Vec<(usize, &rc_assets::ScannedResourcePack)> = scanned_packs
        .iter()
        .enumerate()
        .filter(|(_, p)| !selected_ids.contains(&p.id))
        .collect();
    if available.is_empty() {
        draw_text_fitted_centered(
            top_out,
            &i18n::t("submenu.rp.empty"),
            lx0 + col_w * 0.5,
            0.12,
            col_w - 12.0 * px,
            0.0040,
            safe_aspect,
            [0.62, 0.62, 0.66, 1.0],
        );
    } else {
        let incompat_lbl = i18n::t("submenu.rp.incompatible");
        for (i, &(scan_idx, pack)) in available.iter().take(5).enumerate() {
            let y1 = 0.52 - i as f32 * (row_h + row_gap);
            let y0 = y1 - row_h;
            let bx0 = lx0 + 4.0 * px;
            let bx1 = lx0 + col_w - 4.0 * px;
            let row_bg = if !pack.compatible {
                [0.28, 0.10, 0.10, 0.90]
            } else if is_hov(bx0, y0, bx1, y1) {
                [0.20, 0.22, 0.28, 0.92]
            } else {
                [0.13, 0.14, 0.17, 0.88]
            };
            push_rect(bg_out, bx0, y0, bx1, y1, row_bg);

            let ix0 = bx0 + 3.0 * px;
            let iy0 = (y0 + y1 - icon_h) * 0.5;
            if let Some(spr) = hud_sprites.pack_icons.get(&pack.id) {
                rc_hud::push_tiled_gui_sprite(
                    tex_out,
                    ix0,
                    iy0,
                    ix0 + icon_w,
                    iy0 + icon_h,
                    spr,
                    [1.0; 3],
                );
            } else {
                push_rect(
                    top_out,
                    ix0,
                    iy0,
                    ix0 + icon_w,
                    iy0 + icon_h,
                    [0.24, 0.26, 0.30, 0.95],
                );
                draw_text_fitted_centered(
                    top_out,
                    "ZIP",
                    ix0 + icon_w * 0.5,
                    (y0 + y1) * 0.5,
                    icon_w,
                    0.0036,
                    safe_aspect,
                    [0.85, 0.85, 0.90, 1.0],
                );
            }

            let tx0 = ix0 + icon_w + 5.0 * px;
            let btn_w = 16.0 * px;
            let text_max_w = (bx1 - btn_w - 6.0 * px - tx0).max(20.0 * px);
            let title_col = if pack.compatible {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [1.0, 0.45, 0.45, 1.0]
            };
            draw_text_fitted_left(
                top_out,
                &pack.title,
                tx0,
                y1 - 8.5 * py,
                text_max_w,
                0.0044,
                safe_aspect,
                title_col,
            );
            let desc_line = if pack.compatible {
                pack.description.clone()
            } else {
                format!(
                    "{incompat_lbl} (format {}) · {}",
                    pack.pack_format, pack.description
                )
            };
            let comp = rc_proto::text_component::parse_legacy_or_json_component(&desc_line);
            let spans =
                rc_proto::text_component::flatten_text_component(&comp, &rc_config::i18n::try_t);
            crate::font::draw_styled_spans(
                top_out,
                &spans,
                tx0,
                y0 + 9.0 * py,
                0.0035,
                safe_aspect,
                0.95,
            );

            let ax0 = bx1 - btn_w - 2.0 * px;
            let ax1 = bx1 - 2.0 * px;
            let ay0 = y0 + 6.0 * py;
            let ay1 = y1 - 6.0 * py;
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                ax0,
                ay0,
                ax1,
                ay1,
                ">",
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(ax0, ay0, ax1, ay1),
                hud_sprites,
                UiAction::ResourcePackSelect(scan_idx),
            );
        }
    }

    let enabled_fallback = i18n::t("submenu.rp.enabled_desc");
    let mut row_slot = 0usize;
    for (sel_idx, sel_id) in selected_ids.iter().enumerate().take(4) {
        let y1 = 0.52 - row_slot as f32 * (row_h + row_gap);
        let y0 = y1 - row_h;
        row_slot += 1;
        let bx0 = rx0 + 4.0 * px;
        let bx1 = rx0 + col_w - 4.0 * px;
        let pack_opt = scanned_packs.iter().find(|p| &p.id == sel_id);
        let compat = pack_opt.map(|p| p.compatible).unwrap_or(true);
        let row_bg = if !compat {
            [0.30, 0.11, 0.11, 0.92]
        } else {
            [0.14, 0.21, 0.17, 0.90]
        };
        push_rect(bg_out, bx0, y0, bx1, y1, row_bg);

        let arrow_w = 14.0 * px;
        let rem_x0 = bx0 + 2.0 * px;
        let rem_x1 = rem_x0 + arrow_w;
        super::push_vanilla_button_9slice(
            theme,
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            rem_x0,
            y0 + 6.0 * py,
            rem_x1,
            y1 - 6.0 * py,
            "<",
            ButtonStyle::Normal,
            safe_aspect,
            is_hov(rem_x0, y0 + 6.0 * py, rem_x1, y1 - 6.0 * py),
            hud_sprites,
            UiAction::ResourcePackUnselect(sel_idx),
        );
        let ud_x0 = rem_x1 + 2.0 * px;
        let ud_x1 = ud_x0 + arrow_w;
        let mid_y = (y0 + y1) * 0.5;
        super::push_vanilla_button_9slice(
            theme,
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            ud_x0,
            mid_y + 1.0 * py,
            ud_x1,
            y1 - 2.0 * py,
            "^",
            if sel_idx == 0 {
                ButtonStyle::Disabled
            } else {
                ButtonStyle::Normal
            },
            safe_aspect,
            is_hov(ud_x0, mid_y + 1.0 * py, ud_x1, y1 - 2.0 * py),
            hud_sprites,
            UiAction::ResourcePackMoveUp(sel_idx),
        );
        super::push_vanilla_button_9slice(
            theme,
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            ud_x0,
            y0 + 2.0 * py,
            ud_x1,
            mid_y - 1.0 * py,
            "v",
            if sel_idx + 1 >= selected_ids.len() {
                ButtonStyle::Disabled
            } else {
                ButtonStyle::Normal
            },
            safe_aspect,
            is_hov(ud_x0, y0 + 2.0 * py, ud_x1, mid_y - 1.0 * py),
            hud_sprites,
            UiAction::ResourcePackMoveDown(sel_idx),
        );

        let ix0 = ud_x1 + 4.0 * px;
        let iy0 = (y0 + y1 - icon_h) * 0.5;
        if let Some(spr) = hud_sprites.pack_icons.get(sel_id) {
            rc_hud::push_tiled_gui_sprite(
                tex_out,
                ix0,
                iy0,
                ix0 + icon_w,
                iy0 + icon_h,
                spr,
                [1.0; 3],
            );
        } else {
            push_rect(
                top_out,
                ix0,
                iy0,
                ix0 + icon_w,
                iy0 + icon_h,
                [0.22, 0.30, 0.24, 0.95],
            );
        }
        let tx0 = ix0 + icon_w + 4.0 * px;
        let text_max_w = (bx1 - 4.0 * px - tx0).max(20.0 * px);
        let title = pack_opt
            .map(|p| p.title.as_str())
            .unwrap_or(sel_id.as_str());
        let desc = pack_opt
            .map(|p| p.description.as_str())
            .unwrap_or(enabled_fallback.as_str());
        draw_text_fitted_left(
            top_out,
            title,
            tx0,
            y1 - 8.5 * py,
            text_max_w,
            0.0044,
            safe_aspect,
            if compat {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [1.0, 0.45, 0.45, 1.0]
            },
        );
        let comp = rc_proto::text_component::parse_legacy_or_json_component(desc);
        let spans = rc_proto::text_component::flatten_text_component(&comp, &rc_config::i18n::try_t);
        crate::font::draw_styled_spans(
            top_out,
            &spans,
            tx0,
            y0 + 9.0 * py,
            0.0035,
            safe_aspect,
            0.95,
        );
    }

    let dy1 = 0.52 - row_slot as f32 * (row_h + row_gap);
    let dy0 = dy1 - row_h;
    push_rect(
        bg_out,
        rx0 + 4.0 * px,
        dy0,
        rx0 + col_w - 4.0 * px,
        dy1,
        [0.16, 0.24, 0.16, 0.90],
    );
    draw_text_fitted_left(
        top_out,
        "Default (Minecraft 26.4.1)",
        rx0 + 10.0 * px,
        dy1 - 9.0 * py,
        col_w - 16.0 * px,
        0.0046,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    draw_text_fitted_left(
        top_out,
        &i18n::t("submenu.rp.default_desc"),
        rx0 + 10.0 * px,
        dy0 + 9.0 * py,
        col_w - 16.0 * px,
        0.0038,
        safe_aspect,
        [0.72, 0.86, 0.72, 1.0],
    );

    let done_w = 200.0 * px;
    let done_y0 = -0.88;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        -done_w * 0.5,
        done_y0,
        done_w * 0.5,
        done_y0 + 20.0 * py,
        &i18n::t("gui.done"),
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(-done_w * 0.5, done_y0, done_w * 0.5, done_y0 + 20.0 * py),
        hud_sprites,
        UiAction::ResourcePackApplyAndBack,
    );
    hitboxes
}

#[allow(clippy::too_many_arguments)]
pub fn append_online_telemetry_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &VideoSettings,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let on = i18n::t("gui.on");
    let off = i18n::t("gui.off");
    let flag = |b: bool| if b { on.as_str() } else { off.as_str() };
    let diff = match cfg.difficulty {
        0 => i18n::t("submenu.online.diff.peaceful"),
        1 => i18n::t("submenu.online.diff.easy"),
        2 => i18n::t("submenu.online.diff.normal"),
        _ => i18n::t("submenu.online.diff.hard"),
    };
    let atk = match cfg.attack_indicator {
        0 => off.clone(),
        1 => i18n::t("submenu.online.atk.crosshair"),
        _ => i18n::t("submenu.online.atk.hotbar"),
    };
    let fps_idle = match cfg.reduce_fps_afk {
        0 => off.clone(),
        1 => i18n::t("submenu.online.afk.minimized"),
        _ => i18n::t("submenu.online.afk.afk"),
    };
    let lock_val = if cfg.difficulty_locked {
        i18n::t("submenu.online.locked")
    } else {
        i18n::t("submenu.online.unlocked")
    };
    let items = vec![
        (
            format!("{}: {diff}", i18n::t("submenu.online.difficulty")),
            UiAction::VideoOption(VideoOption::Difficulty),
        ),
        (
            format!("{}: {lock_val}", i18n::t("submenu.online.diff_lock")),
            UiAction::VideoOption(VideoOption::DifficultyLocked),
        ),
        (
            format!("{}: {atk}", i18n::t("submenu.online.attack_ind")),
            UiAction::VideoOption(VideoOption::AttackIndicator),
        ),
        (
            format!("{}: {fps_idle}", i18n::t("submenu.online.afk_fps")),
            UiAction::VideoOption(VideoOption::ReduceFpsAfk),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.online.excl_fs"),
                flag(cfg.exclusive_fullscreen)
            ),
            UiAction::VideoOption(VideoOption::ExclusiveFullscreen),
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.online.op_tab"),
                flag(cfg.operator_items_tab)
            ),
            UiAction::VideoOption(VideoOption::OperatorItemsTab),
        ),
        (
            format!(
                "{}: {} {}",
                i18n::t("submenu.online.nametag_dist"),
                cfg.name_tag_distance,
                i18n::t("video.val.blocks")
            ),
            UiAction::VideoOption(VideoOption::NameTagDistance),
        ),
        (i18n::t("submenu.online.telemetry"), UiAction::Noop),
    ];
    let title = i18n::t("submenu.online.title");
    render_two_col_options_page(
        bg_out,
        tex_out,
        top_out,
        aspect,
        &title,
        &items,
        theme,
        hud_sprites,
        cursor_ndc,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn append_credits_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let items = vec![
        (
            "RustCraft 26.4.1 — Pure Rust + wgpu".to_string(),
            UiAction::Noop,
        ),
        (
            "Protocol 779 (Java Edition 1.0 -> 26.4.1)".to_string(),
            UiAction::Noop,
        ),
        (i18n::t("submenu.credits.license"), UiAction::Noop),
        (i18n::t("submenu.credits.assets"), UiAction::Noop),
    ];
    let title = i18n::t("submenu.credits.title");
    render_two_col_options_page(
        bg_out,
        tex_out,
        top_out,
        aspect,
        &title,
        &items,
        theme,
        hud_sprites,
        cursor_ndc,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn append_open_to_lan_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    modals: &crate::vanilla_modals::VanillaModalState,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let on = i18n::t("gui.on");
    let off = i18n::t("gui.off");
    let port_lbl = if modals.lan_port_preset == 0 {
        i18n::t("submenu.lan.port_auto")
    } else {
        format!(
            "{}: {}",
            i18n::t("submenu.lan.port_fixed"),
            modals.lan_port_preset
        )
    };
    let start_lbl = if let Some(p) = modals.lan_active_port {
        format!(
            "{}{p}{}",
            i18n::t("submenu.lan.active"),
            i18n::t("submenu.lan.rebroadcast")
        )
    } else {
        i18n::t("submenu.lan.start")
    };
    let items = vec![
        (
            format!(
                "{}: {}",
                i18n::t("submenu.lan.gamemode"),
                modals.lan_gamemode.label()
            ),
            UiAction::CycleLanGameMode,
        ),
        (
            format!(
                "{}: {}",
                i18n::t("submenu.lan.cheats"),
                if modals.lan_allow_cheats { &on } else { &off }
            ),
            UiAction::ToggleLanCheats,
        ),
        (port_lbl, UiAction::CycleLanPortPreset),
        (start_lbl, UiAction::StartLanWorld),
    ];
    let title = i18n::t("submenu.lan.title");
    render_two_col_options_page(
        bg_out,
        tex_out,
        top_out,
        aspect,
        &title,
        &items,
        theme,
        hud_sprites,
        cursor_ndc,
    )
}

/// Official Minecraft Realms & Microsoft OAuth2 Login Screen (wired to `rc-auth` contracts).
#[allow(clippy::too_many_arguments)]
pub fn append_realms_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    modals: &crate::vanilla_modals::VanillaModalState,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(16);
    let gp = vanilla_gui_px();
    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.76, -0.70, gp, hud_sprites);
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    draw_text_fitted_centered(
        top_out,
        "Minecraft Realms (26.4.1)",
        0.0,
        0.84,
        1.4,
        0.0060,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let acct_label = if modals.realms_session.is_online() {
        format!(
            "{}: {}",
            i18n::t("submenu.realms.logged_in"),
            modals.realms_session.username
        )
    } else {
        format!(
            "{}: {}",
            modals.realms_session.username,
            i18n::t("submenu.realms.offline")
        )
    };
    draw_text_fitted_centered(
        top_out,
        &acct_label,
        0.0,
        0.70,
        1.6,
        0.0046,
        safe_aspect,
        [0.85, 0.94, 1.0, 1.0],
    );
    draw_text_fitted_centered(
        top_out,
        &modals.realms_status,
        0.0,
        0.58,
        1.7,
        0.0042,
        safe_aspect,
        [0.95, 0.88, 0.56, 1.0],
    );

    if let Some((ref uri, ref code)) = modals.realms_device_code {
        let prompt = format!("{uri}  [{code}]  {}", i18n::t("submenu.realms.device_hint"));
        draw_text_fitted_centered(
            top_out,
            &prompt,
            0.0,
            0.46,
            1.7,
            0.0046,
            safe_aspect,
            [0.45, 0.98, 0.55, 1.0],
        );
    }

    let row_w = 240.0 * px;
    let row_h = 22.0 * py;
    if modals.realms_list.is_empty() {
        draw_text_fitted_centered(
            top_out,
            &i18n::t("submenu.realms.empty"),
            0.0,
            0.12,
            1.6,
            0.0042,
            safe_aspect,
            [0.72, 0.72, 0.72, 1.0],
        );
    } else {
        for (i, realm) in modals.realms_list.iter().take(4).enumerate() {
            let y1 = 0.34 - (i as f32) * (row_h + 6.0 * py);
            let y0 = y1 - row_h;
            let lbl = format!("{}  ({}:{})", realm.name, realm.host, realm.port);
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                -row_w * 0.5,
                y0,
                row_w * 0.5,
                y1,
                &lbl,
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(-row_w * 0.5, y0, row_w * 0.5, y1),
                hud_sprites,
                UiAction::ConnectRealm(i),
            );
        }
    }

    let bw = 150.0 * px;
    let bh = 20.0 * py;
    let gap = 8.0 * px;
    let act_y0 = -0.58;
    let lx0 = -bw - gap * 0.5;
    let rx0 = gap * 0.5;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        act_y0,
        lx0 + bw,
        act_y0 + bh,
        &i18n::t("submenu.realms.login"),
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, act_y0, lx0 + bw, act_y0 + bh),
        hud_sprites,
        UiAction::StartMicrosoftLogin,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        rx0,
        act_y0,
        rx0 + bw,
        act_y0 + bh,
        &i18n::t("submenu.realms.refresh"),
        if modals.realms_session.is_online() {
            ButtonStyle::Normal
        } else {
            ButtonStyle::Disabled
        },
        safe_aspect,
        is_hov(rx0, act_y0, rx0 + bw, act_y0 + bh),
        hud_sprites,
        UiAction::RefreshRealms,
    );

    if cfg!(all(feature = "dev-offline", not(feature = "release-strict"))) {
        let bypass_y0 = -0.69;
        let bypass_w = 200.0 * px;
        super::push_vanilla_button_9slice(
            theme,
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            -bypass_w * 0.5,
            bypass_y0,
            bypass_w * 0.5,
            bypass_y0 + bh,
            "跳过正版登录（临时开发绕过）",
            ButtonStyle::Normal,
            safe_aspect,
            is_hov(-bypass_w * 0.5, bypass_y0, bypass_w * 0.5, bypass_y0 + bh),
            hud_sprites,
            UiAction::BypassMicrosoftLogin,
        );
    }

    let done_w = 200.0 * px;
    let done_y0 = -0.80;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        -done_w * 0.5,
        done_y0,
        done_w * 0.5,
        done_y0 + bh,
        &i18n::t("gui.done"),
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(-done_w * 0.5, done_y0, done_w * 0.5, done_y0 + bh),
        hud_sprites,
        UiAction::BackScreen,
    );

    hitboxes
}
