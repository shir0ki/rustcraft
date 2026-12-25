use crate::i18n;
use crate::inventory::GameMode;
use crate::renderer::{
    HudTexVertex, HudVertex, push_official_button_9slice, push_tiled_gui_sprite,
};
use crate::ui::font::{
    draw_splash_text_angled, draw_text_fitted_centered, draw_text_fitted_left, draw_text_right,
    push_rect,
};
use crate::ui::theme::{ButtonStyle, UiTheme, push_themed_button_ex, vanilla_gui_px};
use crate::ui::{UiAction, UiHitbox};
use crate::weather::WeatherKind;

pub fn append_main_menu(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    mode: GameMode,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let mut dummy_tex = Vec::new();
    let dummy_spr = crate::inventory::HudSpriteTiles::default();
    append_main_menu_with_cursor(
        bg_out,
        &mut dummy_tex,
        top_out,
        aspect,
        shader_name,
        mode,
        theme,
        &dummy_spr,
        (-2.0, -2.0),
        false,
        0.0,
    )
}

/// 1:1 Minecraft Java Edition 26.3 Title Screen with cursor hover states.
pub fn append_main_menu_with_cursor(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    mode: GameMode,
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
    hide_splash_texts: bool,
    elapsed_secs: f32,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(16);

    let switch_lbl = format!("{}: {}", i18n::t("menu.ui_style"), theme.short_label());
    let mode_val = if mode == GameMode::Creative {
        i18n::t("gameMode.creative")
    } else {
        i18n::t("gameMode.survival")
    };
    let mode_txt = format!("{}: {mode_val}", i18n::t("menu.mode"));
    let shader_txt = format!("{}: {shader_name}", i18n::t("menu.shaders"));

    let is_hovered = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    match theme {
        UiTheme::Java => {
            // 1:1 Minecraft Java Edition 26.3 Title Screen:
            // Full-color crisp 3D voxel panorama shines through with ZERO dark dim overlay!

            let gp = vanilla_gui_px();
            let px = gp / safe_aspect;
            let py = gp;

            // 1. Official 26.4.1 `gui/title/minecraft.png` logo (256x64 GUI px, anchored at Vanilla top=30px)
            let logo_y1 = 1.0 - 24.0 * py;
            let logo_y0 = logo_y1 - 64.0 * py;
            if let Some(ref spr) = hud_sprites.title_minecraft {
                let lw = 256.0 * px;
                push_tiled_gui_sprite(
                    tex_out,
                    -lw * 0.5,
                    logo_y0,
                    lw * 0.5,
                    logo_y1,
                    spr,
                    [1.0; 3],
                );
            }

            // 2. Official 26.4.1 `gui/title/edition.png` tucked snugly right beneath MINECRAFT logo (exact Vanilla!)
            let ed_y1 = logo_y0 + 17.0 * py;
            let ed_y0 = ed_y1 - 14.0 * py;
            if let Some(ref spr) = hud_sprites.title_edition {
                let ew = 98.0 * px;
                push_tiled_gui_sprite(tex_out, -ew * 0.5, ed_y0, ew * 0.5, ed_y1, spr, [1.0; 3]);
            }

            // 3. -20 deg tilted pulsing bright yellow `#FFFF00` splash text from `texts/splashes.txt`
            if !hide_splash_texts {
                let fallback_splash = i18n::t("menu.splash");
                let splash_str = hud_sprites
                    .splash_text
                    .as_deref()
                    .unwrap_or(&fallback_splash);
                let pulse = 1.0 + 0.08 * (elapsed_secs * std::f32::consts::TAU * 0.95).sin().abs();
                draw_splash_text_angled(
                    top_out,
                    splash_str,
                    98.0 * px,
                    ed_y0 + 9.0 * py,
                    0.50,
                    0.0062 * pulse,
                    20.0,
                    safe_aspect,
                );
            }

            // 4. Official 26.4.1 textured stone button helper (`widget/button.png` & `button_highlighted.png`)
            let push_mm_btn = |bg_out: &mut Vec<HudVertex>,
                               tex_out: &mut Vec<HudTexVertex>,
                               top_out: &mut Vec<HudVertex>,
                               hitboxes: &mut Vec<UiHitbox>,
                               x0: f32,
                               y0: f32,
                               x1: f32,
                               y1: f32,
                               label: &str,
                               hovered: bool,
                               act: UiAction| {
                let spr_opt = if hovered {
                    hud_sprites
                        .widget_button_highlighted
                        .as_ref()
                        .or(hud_sprites.widget_button.as_ref())
                } else {
                    hud_sprites.widget_button.as_ref()
                };
                if let Some(spr) = spr_opt {
                    push_official_button_9slice(tex_out, x0, y0, x1, y1, spr, px, [1.0; 3]);
                    if !label.is_empty() {
                        let cx = (x0 + x1) * 0.5;
                        let cy = (y0 + y1) * 0.5;
                        let max_w = (x1 - x0) * 0.88;
                        let sh = [0.16, 0.16, 0.16, 1.0];
                        let fg = if hovered {
                            [1.0, 1.0, 0.63, 1.0]
                        } else {
                            [0.88, 0.88, 0.88, 1.0]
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
                        draw_text_fitted_centered(
                            top_out,
                            label,
                            cx,
                            cy,
                            max_w,
                            0.0056,
                            safe_aspect,
                            fg,
                        );
                    }
                    hitboxes.push(UiHitbox {
                        x0,
                        y0,
                        x1,
                        y1,
                        action: act,
                    });
                } else {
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
                        ButtonStyle::Normal,
                        safe_aspect,
                        hovered,
                        act,
                    );
                }
            };

            // Exact 1:1 Vanilla Minecraft Java Edition Title Screen button layout:
            // Row 1: Singleplayer (200x20)
            // Row 2: Multiplayer (200x20)
            // Row 3: Minecraft Realms (200x20)
            // (12px gap)
            // Row 4: [Language 20x20] [Options... 98x20] [Quit Game 98x20] [Accessibility 20x20]
            let bw = 200.0 * px;
            let half_w = 98.0 * px;
            let sq_w = 20.0 * px;
            let gap_x = 4.0 * px;
            let bh = 20.0 * py;
            let gap_y = 4.0 * py;
            let mut y = 0.02;

            // Row 1: Singleplayer (200x20)
            push_mm_btn(
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                &i18n::t("menu.singleplayer"),
                is_hovered(-bw * 0.5, y, bw * 0.5, y + bh),
                UiAction::PlaySingleplayer,
            );
            y -= bh + gap_y;

            // Row 2: Multiplayer (200x20)
            push_mm_btn(
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                &i18n::t("menu.multiplayer"),
                is_hovered(-bw * 0.5, y, bw * 0.5, y + bh),
                UiAction::OpenMultiplayer,
            );
            y -= bh + gap_y;

            // Row 3: Minecraft Realms (200x20)
            push_mm_btn(
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                &i18n::t("menu.realms"),
                is_hovered(-bw * 0.5, y, bw * 0.5, y + bh),
                UiAction::OpenRealms,
            );
            y -= bh + 12.0 * py;

            // Row 4: [Language 20x20] + 4px + [Options... 98x20] + 4px + [Quit Game 98x20] + 4px + [Accessibility 20x20]
            let opt_x0 = -bw * 0.5;
            let opt_x1 = opt_x0 + half_w;
            let quit_x0 = bw * 0.5 - half_w;
            let quit_x1 = bw * 0.5;
            let lang_x1 = opt_x0 - gap_x;
            let lang_x0 = lang_x1 - sq_w;
            let acc_x0 = quit_x1 + gap_x;
            let acc_x1 = acc_x0 + sq_w;

            // Language (left of Options)
            push_mm_btn(
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                lang_x0,
                y,
                lang_x1,
                y + bh,
                "",
                is_hovered(lang_x0, y, lang_x1, y + bh),
                UiAction::OpenLanguage,
            );
            if let Some(ref spr) = hud_sprites.icon_language {
                push_tiled_gui_sprite(
                    tex_out,
                    lang_x0 + 2.5 * px,
                    y + 2.5 * py,
                    lang_x1 - 2.5 * px,
                    y + bh - 2.5 * py,
                    spr,
                    [1.0; 3],
                );
            }

            // Options... & Quit Game
            push_mm_btn(
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                opt_x0,
                y,
                opt_x1,
                y + bh,
                &i18n::t("menu.options"),
                is_hovered(opt_x0, y, opt_x1, y + bh),
                UiAction::OpenOptions,
            );
            push_mm_btn(
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                quit_x0,
                y,
                quit_x1,
                y + bh,
                &i18n::t("menu.quit"),
                is_hovered(quit_x0, y, quit_x1, y + bh),
                UiAction::QuitGame,
            );

            // Accessibility (right of Quit Game)
            push_mm_btn(
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                acc_x0,
                y,
                acc_x1,
                y + bh,
                "",
                is_hovered(acc_x0, y, acc_x1, y + bh),
                UiAction::OpenOptions,
            );
            if let Some(ref spr) = hud_sprites.icon_accessibility {
                push_tiled_gui_sprite(
                    tex_out,
                    acc_x0 + 2.5 * px,
                    y + 2.5 * py,
                    acc_x1 - 2.5 * px,
                    y + bh - 2.5 * py,
                    spr,
                    [1.0; 3],
                );
            }

            // 5. Vanilla bottom-left version & bottom-right copyright line with crisp 1px drop shadow
            let sh_x = 0.85 * px;
            let sh_y = 0.85 * py;
            let ver_txt = format!("RustCraft {}", rc_data::VANILLA_VERSION);
            let copy_txt = i18n::t("menu.copyright");
            draw_text_fitted_left(
                top_out,
                &ver_txt,
                -0.975 + sh_x,
                -0.945 - sh_y,
                0.85,
                0.0048,
                safe_aspect,
                [0.10, 0.10, 0.10, 0.96],
            );
            draw_text_fitted_left(
                top_out,
                &ver_txt,
                -0.975,
                -0.945,
                0.85,
                0.0048,
                safe_aspect,
                [1.0, 1.0, 1.0, 0.99],
            );
            draw_text_right(
                top_out,
                &copy_txt,
                0.975 + sh_x,
                -0.945 - sh_y,
                0.0048,
                safe_aspect,
                [0.10, 0.10, 0.10, 0.96],
            );
            draw_text_right(
                top_out,
                &copy_txt,
                0.975,
                -0.945,
                0.0048,
                safe_aspect,
                [1.0, 1.0, 1.0, 0.99],
            );
        }
        UiTheme::Bedrock => {
            // Authentic Minecraft Bedrock Edition (Ore UI) Title Screen:
            // Full-color panorama + official MINECRAFT logo (no JAVA EDITION subtitle) + splash +
            // center-stacked Ore UI buttons (Play emerald CTA, Settings, Marketplace) +
            // right-side Steve 3D character preview & Dressing Room button!
            let _ = (&mode_txt, &shader_txt);
            let gp = vanilla_gui_px();
            let px = gp / safe_aspect;
            let py = gp;

            // 1. Official MINECRAFT title logo (no "JAVA EDITION" subtitle in Bedrock!)
            let logo_y1 = 1.0 - 22.0 * py;
            let logo_y0 = logo_y1 - 64.0 * py;
            if let Some(ref spr) = hud_sprites.title_minecraft {
                let lw = 256.0 * px;
                push_tiled_gui_sprite(
                    tex_out,
                    -lw * 0.5,
                    logo_y0,
                    lw * 0.5,
                    logo_y1,
                    spr,
                    [1.0; 3],
                );
            }
            if !hide_splash_texts {
                let fallback_splash = i18n::t("menu.splash");
                let splash_str = hud_sprites
                    .splash_text
                    .as_deref()
                    .unwrap_or(&fallback_splash);
                let pulse = 1.0 + 0.08 * (elapsed_secs * std::f32::consts::TAU * 0.95).sin().abs();
                draw_splash_text_angled(
                    top_out,
                    splash_str,
                    98.0 * px,
                    logo_y0 + 20.0 * py,
                    0.50,
                    0.0062 * pulse,
                    20.0,
                    safe_aspect,
                );
            }

            // 2. Center-stacked Bedrock Ore UI buttons
            let bw = 152.0 * px;
            let bh = 26.0 * py;
            let gap = 6.0 * py;
            let mut y = -0.02;

            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                "游戏",
                ButtonStyle::Primary,
                safe_aspect,
                is_hovered(-bw * 0.5, y, bw * 0.5, y + bh),
                UiAction::PlaySingleplayer,
            );
            y -= bh + gap;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                "设置",
                ButtonStyle::Normal,
                safe_aspect,
                is_hovered(-bw * 0.5, y, bw * 0.5, y + bh),
                UiAction::OpenOptions,
            );
            y -= bh + gap;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                "市场",
                ButtonStyle::Disabled,
                safe_aspect,
                false,
                UiAction::Noop,
            );

            // 3. Right-side Bedrock Steve character preview + nametag + Dressing Room button
            let char_cx = 154.0 * px;
            let char_base_y = -0.34;
            let ux = 3.2 * px;
            let uy = 3.2 * py;
            super::push_official_steve_doll(tex_out, hud_sprites, char_cx, char_base_y, ux, uy);

            // Translucent dark Bedrock nametag pill above Steve's head
            let tag_y0 = char_base_y + 33.5 * uy;
            let tag_y1 = tag_y0 + 13.0 * py;
            let tag_hw = 28.0 * px;
            push_rect(
                bg_out,
                char_cx - tag_hw,
                tag_y0,
                char_cx + tag_hw,
                tag_y1,
                [0.0, 0.0, 0.0, 0.52],
            );
            draw_text_fitted_centered(
                top_out,
                "Steve",
                char_cx,
                (tag_y0 + tag_y1) * 0.5,
                tag_hw * 1.8,
                0.0052,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );

            // Dressing Room button right beneath Steve
            let dr_w = 88.0 * px;
            let dr_h = 22.0 * py;
            let dr_y0 = char_base_y - dr_h - 6.0 * py;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                char_cx - dr_w * 0.5,
                dr_y0,
                char_cx + dr_w * 0.5,
                dr_y0 + dr_h,
                "更衣室",
                ButtonStyle::Disabled,
                safe_aspect,
                false,
                UiAction::Noop,
            );

            // 4. Bottom-left compact theme switch + bottom copyright / version strip
            let sw_w = 84.0 * px;
            let sw_h = 20.0 * py;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                -0.96,
                -0.82,
                -0.96 + sw_w,
                -0.82 + sw_h,
                &switch_lbl,
                ButtonStyle::Normal,
                safe_aspect,
                is_hovered(-0.96, -0.82, -0.96 + sw_w, -0.82 + sw_h),
                UiAction::ToggleUiTheme,
            );

            let sh_x = 0.85 * px;
            let sh_y = 0.85 * py;
            let ver_txt = format!("RustCraft {}", rc_data::VANILLA_VERSION);
            let copy_txt = i18n::t("menu.copyright");
            draw_text_fitted_left(
                top_out,
                &ver_txt,
                -0.975 + sh_x,
                -0.945 - sh_y,
                0.60,
                0.0046,
                safe_aspect,
                [0.10, 0.10, 0.10, 0.96],
            );
            draw_text_fitted_left(
                top_out,
                &ver_txt,
                -0.975,
                -0.945,
                0.60,
                0.0046,
                safe_aspect,
                [1.0, 1.0, 1.0, 0.98],
            );
            draw_text_right(
                top_out,
                &copy_txt,
                0.975 + sh_x,
                -0.945 - sh_y,
                0.0046,
                safe_aspect,
                [0.10, 0.10, 0.10, 0.96],
            );
            draw_text_right(
                top_out,
                &copy_txt,
                0.975,
                -0.945,
                0.0046,
                safe_aspect,
                [1.0, 1.0, 1.0, 0.98],
            );
        }
    }

    hitboxes
}

pub fn append_pause_menu(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    mode: GameMode,
    weather: WeatherKind,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let mut dummy_tex = Vec::new();
    let dummy_spr = crate::inventory::HudSpriteTiles::default();
    append_pause_menu_with_cursor(
        bg_out,
        &mut dummy_tex,
        top_out,
        aspect,
        shader_name,
        mode,
        weather,
        theme,
        &dummy_spr,
        (-2.0, -2.0),
        None,
    )
}

/// 1:1 Vanilla Minecraft Java Edition 26.3 Game Menu (Pause Screen).
#[allow(clippy::too_many_arguments)]
pub fn append_pause_menu_with_cursor(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    mode: GameMode,
    weather: WeatherKind,
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
    now_playing: Option<&str>,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(10);
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    match theme {
        UiTheme::Java => {
            // Crisp translucent dark overlay over live 3D world
            push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.56]);
            let gp = vanilla_gui_px();
            let px = gp / safe_aspect;
            let py = gp;
            let sh_x = 0.85 * px;
            let sh_y = 0.85 * py;
            // 1.21.6 Music Toast / Pause Menu top-left Now Playing label
            if let Some(track) = now_playing {
                let note = format!("♪ Now Playing: {track}");
                let pill_w = ((note.chars().count() as f32) * 5.2 + 14.0) * px;
                let px0 = -1.0 + 8.0 * px;
                let py1 = 1.0 - 8.0 * py;
                let py0 = py1 - 16.0 * py;
                push_rect(
                    bg_out,
                    px0,
                    py0,
                    (px0 + pill_w).min(0.45),
                    py1,
                    [0.06, 0.07, 0.10, 0.72],
                );
                draw_text_fitted_left(
                    top_out,
                    &note,
                    px0 + 6.0 * px,
                    (py0 + py1) * 0.5,
                    (pill_w - 10.0 * px).max(0.05),
                    0.0040,
                    safe_aspect,
                    [0.92, 0.96, 1.0, 0.98],
                );
            }
            let title = i18n::t("menu.game");
            draw_text_fitted_centered(
                top_out,
                &title,
                sh_x,
                0.52 - sh_y,
                0.90,
                0.0068,
                safe_aspect,
                [0.12, 0.12, 0.12, 0.96],
            );
            draw_text_fitted_centered(
                top_out,
                &title,
                0.0,
                0.52,
                0.90,
                0.0068,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );

            // Exact Vanilla Minecraft Java Edition 26.4.1 Game Menu (5 rows):
            // Row 1: Back to Game (204x20)
            // Row 2: Advancements (98x20) | Statistics (98x20)
            // Row 3: Give Feedback (98x20) | Report Bugs (98x20)
            // Row 4: Options... (98x20) | Open to LAN (98x20)
            // Row 5: Save and Quit to Title (204x20)
            let bw = 204.0 * px;
            let half_w = 98.0 * px;
            let bh = 20.0 * py;
            let gap_y = 4.0 * py;
            let mut y = 0.28;

            // Row 1: Back to Game (204x20)
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                &i18n::t("menu.returnToGame"),
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(-bw * 0.5, y, bw * 0.5, y + bh),
                hud_sprites,
                UiAction::ResumeGame,
            );
            y -= bh + gap_y;

            let lx0 = -bw * 0.5;
            let lx1 = lx0 + half_w;
            let rx0 = bw * 0.5 - half_w;
            let rx1 = bw * 0.5;

            // Row 2: Advancements (98x20) | Statistics (98x20)
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                lx0,
                y,
                lx1,
                y + bh,
                "进度",
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(lx0, y, lx1, y + bh),
                hud_sprites,
                UiAction::OpenAdvancementsModal,
            );
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                rx0,
                y,
                rx1,
                y + bh,
                "统计信息",
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(rx0, y, rx1, y + bh),
                hud_sprites,
                UiAction::OpenStatisticsModal,
            );
            y -= bh + gap_y;

            // Row 3: Server Links (204x20, N27 v196)
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                "服务器链接",
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(-bw * 0.5, y, bw * 0.5, y + bh),
                hud_sprites,
                UiAction::OpenServerLinksModal,
            );
            y -= bh + gap_y;

            // Row 4: Options... (98x20) | Open to LAN (98x20)
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                lx0,
                y,
                lx1,
                y + bh,
                &i18n::t("menu.options"),
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(lx0, y, lx1, y + bh),
                hud_sprites,
                UiAction::OpenOptions,
            );
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                rx0,
                y,
                rx1,
                y + bh,
                "对局域网开放",
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(rx0, y, rx1, y + bh),
                hud_sprites,
                UiAction::OpenToLan,
            );
            y -= bh + gap_y;

            // Row 5: Save and Quit to Title (204x20)
            super::push_vanilla_button_9slice(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                -bw * 0.5,
                y,
                bw * 0.5,
                y + bh,
                &i18n::t("menu.returnToMenu"),
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(-bw * 0.5, y, bw * 0.5, y + bh),
                hud_sprites,
                UiAction::OpenMainMenu,
            );
        }
        UiTheme::Bedrock => {
            // Authentic Bedrock Edition Ore UI Pause Menu:
            // Left Ore UI dark slate menu card (Resume Game emerald CTA, Settings, Marketplace, Achievements, Feedback, Save & Quit)
            // + Right Player/World card with Steve character preview & Dressing Room!
            let _ = (shader_name, mode, weather);
            let gp = vanilla_gui_px();
            let px = gp / safe_aspect;
            let py = gp;

            push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.48]);

            // Left menu panel (#313233 body + #48494A header + #1E1E1F border)
            let px0 = -188.0 * px;
            let px1 = -18.0 * px;
            let py0 = -0.78;
            let py1 = 0.78;
            push_rect(
                bg_out,
                px0 - px,
                py0 - py,
                px1 + px,
                py1 + py,
                [0.118, 0.118, 0.122, 0.98],
            );
            push_rect(bg_out, px0, py0, px1, py1, [0.192, 0.196, 0.200, 0.96]);
            push_rect(
                bg_out,
                px0,
                py1 - 24.0 * py,
                px1,
                py1,
                [0.282, 0.286, 0.290, 0.98],
            );
            push_rect(
                bg_out,
                px0,
                py1 - 25.0 * py,
                px1,
                py1 - 24.0 * py,
                [0.118, 0.118, 0.122, 1.0],
            );
            draw_text_fitted_centered(
                top_out,
                "游戏菜单",
                (px0 + px1) * 0.5,
                py1 - 12.0 * py,
                (px1 - px0) * 0.85,
                0.0064,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );

            let bx0 = px0 + 12.0 * px;
            let bx1 = px1 - 12.0 * px;
            let bh = 20.0 * py;
            let gap = 4.8 * py;
            let mut y = py1 - 30.0 * py - bh;

            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                bx0,
                y,
                bx1,
                y + bh,
                "继续游戏",
                ButtonStyle::Primary,
                safe_aspect,
                is_hov(bx0, y, bx1, y + bh),
                UiAction::ResumeGame,
            );
            y -= bh + gap;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                bx0,
                y,
                bx1,
                y + bh,
                "设置",
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(bx0, y, bx1, y + bh),
                UiAction::OpenOptions,
            );
            y -= bh + gap;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                bx0,
                y,
                bx1,
                y + bh,
                "市场",
                ButtonStyle::Disabled,
                safe_aspect,
                false,
                UiAction::Noop,
            );
            y -= bh + gap;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                bx0,
                y,
                bx1,
                y + bh,
                "成就",
                ButtonStyle::Disabled,
                safe_aspect,
                false,
                UiAction::Noop,
            );
            y -= bh + gap;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                bx0,
                y,
                bx1,
                y + bh,
                "反馈",
                ButtonStyle::Disabled,
                safe_aspect,
                false,
                UiAction::Noop,
            );
            y -= bh + gap;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                bx0,
                y,
                bx1,
                y + bh,
                "保存并退出",
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(bx0, y, bx1, y + bh),
                UiAction::OpenMainMenu,
            );

            // Right player & world roster card (#313233 body + #48494A header)
            let rx0 = 18.0 * px;
            let rx1 = 188.0 * px;
            push_rect(
                bg_out,
                rx0 - px,
                py0 - py,
                rx1 + px,
                py1 + py,
                [0.118, 0.118, 0.122, 0.98],
            );
            push_rect(bg_out, rx0, py0, rx1, py1, [0.192, 0.196, 0.200, 0.96]);
            push_rect(
                bg_out,
                rx0,
                py1 - 24.0 * py,
                rx1,
                py1,
                [0.282, 0.286, 0.290, 0.98],
            );
            push_rect(
                bg_out,
                rx0,
                py1 - 25.0 * py,
                rx1,
                py1 - 24.0 * py,
                [0.118, 0.118, 0.122, 1.0],
            );
            draw_text_fitted_centered(
                top_out,
                "成员 (1/8)",
                (rx0 + rx1) * 0.5,
                py1 - 12.0 * py,
                (rx1 - rx0) * 0.85,
                0.0060,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );

            // Player row inside right card
            let prow_y1 = py1 - 30.0 * py;
            let prow_y0 = prow_y1 - 24.0 * py;
            push_rect(
                bg_out,
                rx0 + 10.0 * px,
                prow_y0,
                rx1 - 10.0 * px,
                prow_y1,
                [0.24, 0.245, 0.25, 0.96],
            );
            draw_text_fitted_left(
                top_out,
                "Steve (房主)",
                rx0 + 18.0 * px,
                (prow_y0 + prow_y1) * 0.5,
                (rx1 - rx0) * 0.78,
                0.0052,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );

            // Center Steve character preview inside right card
            let char_cx = (rx0 + rx1) * 0.5;
            let char_base_y = py0 + 38.0 * py;
            super::push_official_steve_doll(
                tex_out,
                hud_sprites,
                char_cx,
                char_base_y,
                2.7 * px,
                2.7 * py,
            );

            let dr_x0 = rx0 + 28.0 * px;
            let dr_x1 = rx1 - 28.0 * px;
            let dr_y0 = py0 + 10.0 * py;
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                dr_x0,
                dr_y0,
                dr_x1,
                dr_y0 + 20.0 * py,
                "更衣室",
                ButtonStyle::Disabled,
                safe_aspect,
                false,
                UiAction::Noop,
            );
        }
    }

    hitboxes
}

/// N59 (v228): Render the Main Menu top-right corner player avatar (`entity/steve_head`),
/// official 26.4.1 `widget/button` pill, username, and expandable multi-account quick switcher.
#[allow(clippy::too_many_arguments)]
pub fn append_main_menu_account_badge(
    _bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    modals: &crate::ui::vanilla_modals::VanillaModalState,
    active_username: &str,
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

    let online = modals.realms_session.is_online();
    let display_name = if online {
        modals.realms_session.username.as_str()
    } else {
        active_username
    };

    // Compact 78x18 GUI-px badge anchored in top-right corner:
    // At 1280x720 (gui_w=426), x0 = +135px stays strictly right of `title/minecraft.png` (+128px)!
    let pill_w = 78.0 * px;
    let pill_h = 18.0 * py;
    let x1 = 0.985;
    let x0 = x1 - pill_w;
    let y1 = 0.975;
    let y0 = y1 - pill_h;
    let hov = is_hov(x0, y0, x1, y1);

    let btn_spr = if hov {
        hud_sprites
            .widget_button_highlighted
            .as_ref()
            .or(hud_sprites.widget_button.as_ref())
    } else {
        hud_sprites.widget_button.as_ref()
    };
    if let Some(spr) = btn_spr {
        push_official_button_9slice(tex_out, x0, y0, x1, y1, spr, px, [1.0; 3]);
    } else {
        push_rect(
            top_out,
            x0 - px,
            y0 - py,
            x1 + px,
            y1 + py,
            if hov {
                [1.0, 1.0, 1.0, 0.98]
            } else {
                [0.24, 0.27, 0.34, 0.96]
            },
        );
        push_rect(top_out, x0, y0, x1, y1, [0.08, 0.09, 0.12, 0.96]);
    }

    // Real official 26.4.1 Steve head texture (`entity/steve_head`) from `minecraft.jar`
    let av_x0 = x0 + 3.0 * px;
    let av_y0 = y0 + 3.0 * py;
    let av_x1 = av_x0 + 12.0 * px;
    let av_y1 = av_y0 + 12.0 * py;
    if let Some(head_tile) = hud_sprites.steve_head {
        crate::renderer::push_tex_rect(tex_out, av_x0, av_y0, av_x1, av_y1, head_tile, [1.0; 3]);
    } else {
        push_rect(top_out, av_x0, av_y0, av_x1, av_y1, [0.76, 0.58, 0.44, 1.0]);
    }
    // Status dot: green = Microsoft online, gray = Offline
    let dot_col = if online {
        [0.24, 0.85, 0.36, 1.0]
    } else {
        [0.72, 0.74, 0.78, 1.0]
    };
    push_rect(
        top_out,
        av_x1 - 3.0 * px,
        av_y0,
        av_x1 + 0.5 * px,
        av_y0 + 3.5 * py,
        dot_col,
    );

    let tx = av_x1 + 4.0 * px;
    let tw = (x1 - tx) - 3.0 * px;
    draw_text_fitted_left(
        top_out,
        display_name,
        tx,
        y0 + 12.0 * py,
        tw,
        0.0038,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    let sub = if online { "正版 ▾" } else { "离线 ▾" };
    draw_text_fitted_left(
        top_out,
        sub,
        tx,
        y0 + 5.0 * py,
        tw,
        0.0030,
        safe_aspect,
        dot_col,
    );

    hitboxes.push(UiHitbox {
        x0,
        y0,
        x1,
        y1,
        action: UiAction::ToggleAccountSwitcher,
    });

    if modals.account_switcher_open {
        let row_h = 18.0 * py;
        let pop_w = 132.0 * px;
        let px0 = x1 - pop_w;
        let px1 = x1;
        let mut py_top = y0 - 4.0 * py;
        let total_rows = modals.saved_accounts.len().min(4) + 2;
        let pop_h = total_rows as f32 * (row_h + 2.0 * py) + 6.0 * py;
        push_rect(
            top_out,
            px0 - px,
            py_top - pop_h - py,
            px1 + px,
            py_top + py,
            [0.42, 0.46, 0.56, 0.98],
        );
        push_rect(
            top_out,
            px0,
            py_top - pop_h,
            px1,
            py_top,
            [0.09, 0.10, 0.13, 0.98],
        );
        py_top -= 3.0 * py;

        for (i, acc) in modals.saved_accounts.iter().take(4).enumerate() {
            let ry1 = py_top;
            let ry0 = ry1 - row_h;
            let is_active = modals.active_account_uuid.as_deref() == Some(acc.uuid.as_str());
            let r_hov = is_hov(px0 + 3.0 * px, ry0, px1 - 3.0 * px, ry1);
            let bg = if is_active {
                [0.16, 0.34, 0.22, 0.98]
            } else if r_hov {
                [0.20, 0.24, 0.32, 0.98]
            } else {
                [0.14, 0.16, 0.20, 0.96]
            };
            push_rect(top_out, px0 + 3.0 * px, ry0, px1 - 3.0 * px, ry1, bg);
            let lbl = if is_active {
                format!("● {}", acc.username)
            } else {
                format!("○ {}", acc.username)
            };
            draw_text_fitted_left(
                top_out,
                &lbl,
                px0 + 7.0 * px,
                (ry0 + ry1) * 0.5,
                pop_w - 14.0 * px,
                0.0040,
                safe_aspect,
                [0.95, 0.98, 1.0, 1.0],
            );
            hitboxes.push(UiHitbox {
                x0: px0 + 3.0 * px,
                y0: ry0,
                x1: px1 - 3.0 * px,
                y1: ry1,
                action: UiAction::SwitchAccountByIndex(i),
            });
            py_top = ry0 - 2.0 * py;
        }

        // Add / Login Microsoft account button
        let ry1 = py_top;
        let ry0 = ry1 - row_h;
        let hov_add = is_hov(px0 + 3.0 * px, ry0, px1 - 3.0 * px, ry1);
        push_rect(
            top_out,
            px0 + 3.0 * px,
            ry0,
            px1 - 3.0 * px,
            ry1,
            if hov_add {
                [0.20, 0.42, 0.26, 0.98]
            } else {
                [0.14, 0.30, 0.18, 0.96]
            },
        );
        draw_text_fitted_centered(
            top_out,
            "+ 登录 / 添加正版账号",
            (px0 + px1) * 0.5,
            (ry0 + ry1) * 0.5,
            pop_w - 10.0 * px,
            0.0040,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: px0 + 3.0 * px,
            y0: ry0,
            x1: px1 - 3.0 * px,
            y1: ry1,
            action: UiAction::StartMicrosoftLogin,
        });
        py_top = ry0 - 2.0 * py;

        // Clear all local tokens button
        let cy1 = py_top;
        let cy0 = cy1 - row_h;
        let hov_clr = is_hov(px0 + 3.0 * px, cy0, px1 - 3.0 * px, cy1);
        push_rect(
            top_out,
            px0 + 3.0 * px,
            cy0,
            px1 - 3.0 * px,
            cy1,
            if hov_clr {
                [0.55, 0.18, 0.18, 0.98]
            } else {
                [0.38, 0.14, 0.14, 0.96]
            },
        );
        draw_text_fitted_centered(
            top_out,
            "清除全部本地令牌",
            (px0 + px1) * 0.5,
            (cy0 + cy1) * 0.5,
            pop_w - 10.0 * px,
            0.0040,
            safe_aspect,
            [1.0, 0.92, 0.92, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: px0 + 3.0 * px,
            y0: cy0,
            x1: px1 - 3.0 * px,
            y1: cy1,
            action: UiAction::ClearAllAuthTokens,
        });
    }

    hitboxes
}
