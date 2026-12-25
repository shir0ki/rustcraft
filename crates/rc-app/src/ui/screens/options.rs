use crate::i18n;
use crate::renderer::{HudTexVertex, HudVertex};
use crate::assets::vanilla_ui_sprites::draw_vanilla_list_row;
use crate::ui::font::{
    draw_text_fitted_centered, draw_text_fitted_left, draw_text_right, push_rect,
};
use crate::ui::theme::{ButtonStyle, UiTheme, push_themed_button_ex, vanilla_gui_px};
use crate::ui::{UiAction, UiHitbox};

pub fn append_options_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    upscaler_label: &str,
    bloom_enabled: bool,
    music_enabled: bool,
    fov_deg: f32,
    mouse_sens: f32,
    gpu_label: &str,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let _ = (upscaler_label, bloom_enabled, gpu_label);
    let mut dummy_tex = Vec::new();
    let dummy_spr = crate::inventory::HudSpriteTiles::default();
    append_options_screen_ex(
        bg_out,
        &mut dummy_tex,
        top_out,
        aspect,
        shader_name,
        music_enabled,
        fov_deg,
        mouse_sens,
        theme,
        &dummy_spr,
        (-2.0, -2.0),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn append_options_screen_ex(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    music_enabled: bool,
    fov_deg: f32,
    mouse_sens: f32,
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(10);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    if theme == UiTheme::Bedrock {
        // Bedrock Edition Ore UI Categorized Settings Screen
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.192, 0.196, 0.200, 0.96]);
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
            "设置",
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
            UiAction::BackScreen,
        );

        // Left category sidebar
        let side_x1 = -0.34;
        push_rect(
            bg_out,
            -1.0,
            -1.0,
            side_x1,
            hdr_y0 - py,
            [0.155, 0.160, 0.165, 0.98],
        );
        push_rect(
            bg_out,
            side_x1,
            -1.0,
            side_x1 + px,
            hdr_y0 - py,
            [0.118, 0.118, 0.122, 1.0],
        );
        let cats = [
            ("通用与界面", true, UiAction::Noop),
            ("视频设置", false, UiAction::OpenVideoSettings),
            ("控制与镜头", false, UiAction::OpenControls),
            ("音频", false, UiAction::OpenMusicSounds),
            ("语言", false, UiAction::OpenLanguage),
            ("光影与资源包", false, UiAction::OpenShaderPacks),
        ];
        let mut cy = 0.58;
        for (lbl, active, act) in cats {
            let cy0 = cy - 20.0 * py;
            if active {
                push_rect(bg_out, -1.0, cy0, side_x1, cy, [0.24, 0.25, 0.26, 0.98]);
                push_rect(
                    bg_out,
                    -1.0,
                    cy0,
                    -1.0 + 3.0 * px,
                    cy,
                    [0.235, 0.522, 0.153, 1.0],
                );
            }
            draw_text_fitted_left(
                top_out,
                lbl,
                -0.94,
                (cy0 + cy) * 0.5,
                0.56,
                0.0052,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            hitboxes.push(UiHitbox {
                x0: -1.0,
                y0: cy0,
                x1: side_x1,
                y1: cy,
                action: act,
            });
            cy -= 22.0 * py;
        }

        // Right settings panel
        let rx0 = -0.26;
        let rx1 = 0.92;
        let bh = 21.0 * py;
        let gap = 5.5 * py;
        let mut y = 0.48;
        let fov_txt = format!("视场角 (FOV): {:.0}°", fov_deg);
        let sens_txt = format!("鼠标灵敏度: {:.1}x", mouse_sens);
        let mu_txt = format!("音乐与声音: {}", if music_enabled { "开" } else { "关" });
        let sh_txt = format!("光影预设: {shader_name}");
        let ui_txt = format!("界面风格: {} (点击切换)", theme.label());

        for (lbl, act) in [
            (fov_txt, UiAction::CycleFov),
            (sens_txt, UiAction::CycleSensitivity),
            (mu_txt, UiAction::ToggleMusic),
            ("视频设置...".to_owned(), UiAction::OpenVideoSettings),
            ("语言...".to_owned(), UiAction::OpenLanguage),
            (sh_txt, UiAction::OpenShaderPacks),
            (ui_txt, UiAction::ToggleUiTheme),
        ] {
            push_themed_button_ex(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                rx0,
                y,
                rx1,
                y + bh,
                &lbl,
                ButtonStyle::Normal,
                safe_aspect,
                is_hov(rx0, y, rx1, y + bh),
                act,
            );
            y -= bh + gap;
        }
        return hitboxes;
    }

    // Full Vanilla Minecraft Java Edition 26.4.1 Options Screen (12 controls + Done)
    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.68, gp, hud_sprites);

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    let title = i18n::t("menu.options").trim_end_matches("...").to_owned();
    draw_text_fitted_centered(
        top_out,
        &title,
        sh_x,
        0.86 - sh_y,
        1.10,
        0.0070,
        safe_aspect,
        [0.14, 0.14, 0.14, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        &title,
        0.0,
        0.86,
        1.10,
        0.0070,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let col_w = 150.0 * px;
    let gap_x = 8.0 * px;
    let bh = 20.0 * py;
    let gap_y = 4.0 * py;
    let lx0 = -gap_x * 0.5 - col_w;
    let lx1 = -gap_x * 0.5;
    let rx0 = gap_x * 0.5;
    let rx1 = gap_x * 0.5 + col_w;
    let mut y = 0.46;

    // Row 1: FOV Slider | Mouse Sensitivity Slider (1:1 Vanilla sliders)
    let fov_txt = if (fov_deg - 70.0).abs() < 0.5 {
        format!("{}: 正常", i18n::t("options.fov"))
    } else if fov_deg >= 134.5 {
        format!("{}: 广角 Pro (135°)", i18n::t("options.fov"))
    } else {
        format!("{}: {:.0}°", i18n::t("options.fov"), fov_deg)
    };
    let sens_txt = format!(
        "{}: {:.0}%",
        i18n::t("options.sensitivity"),
        mouse_sens * 100.0
    );
    super::audio_controls::push_vanilla_slider_btn(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        y,
        lx1,
        y + bh,
        &fov_txt,
        ((fov_deg - 50.0) / 85.0).clamp(0.0, 1.0),
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::CycleFov,
    );
    super::audio_controls::push_vanilla_slider_btn(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        rx0,
        y,
        rx1,
        y + bh,
        &sens_txt,
        ((mouse_sens - 0.2) / 2.8).clamp(0.0, 1.0),
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::CycleSensitivity,
    );
    y -= bh + gap_y + 4.0 * py;

    // Row 2: Skin Customization... | Music & Sounds
    let _ = music_enabled;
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
        "皮肤自定义...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::OpenSkinCustomization,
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
        "音乐和声音...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::OpenMusicSounds,
    );
    y -= bh + gap_y;

    // Row 3: Video Settings... | Controls...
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
        "视频设置...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::OpenVideoSettings,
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
        "控制...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::OpenControls,
    );
    y -= bh + gap_y;

    // Row 4: Language... | Chat Settings...
    let lang_txt = format!("{}...", i18n::t("options.language.title"));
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
        &lang_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::OpenLanguage,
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
        "聊天设置...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::OpenChatSettings,
    );
    y -= bh + gap_y;

    // Row 5: Resource Packs... | Accessibility Settings...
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
        "资源包...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::OpenResourcePacks,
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
        "辅助功能设置...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::OpenAccessibilitySettings,
    );
    y -= bh + gap_y;

    // Row 6: Vanilla Java 26.4.1 Telemetry Data... | Credits & Attribution...
    // (Shader Packs are accessed inside Video Settings -> WGSL Shaders tab)
    let _ = shader_name;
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
        "在线与遥测...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::OpenOnlineOptions,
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
        "鸣谢与归属...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::OpenCreditsAttribution,
    );

    // Footer: 200x20 Done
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

/// 1:1 Vanilla Minecraft Java Edition 26.3 Font Settings sub-screen (opened from Language -> Font Settings...).
pub fn append_font_settings_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    force_unicode: bool,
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

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.68, -0.62, gp, hud_sprites);
    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    let title = i18n::t("options.font_settings")
        .trim_end_matches("...")
        .to_owned();
    draw_text_fitted_centered(
        top_out,
        &title,
        sh_x,
        0.84 - sh_y,
        1.10,
        0.0070,
        safe_aspect,
        [0.14, 0.14, 0.14, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        &title,
        0.0,
        0.84,
        1.10,
        0.0070,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    // Authentic Vanilla Minecraft Java 26.4.1 Font Settings (2-column row: Force Unicode Font | Japanese Glyph Variants)
    let col_w = 150.0 * px;
    let gap_x = 8.0 * px;
    let bh = 20.0 * py;
    let lx0 = -gap_x * 0.5 - col_w;
    let lx1 = -gap_x * 0.5;
    let rx0 = gap_x * 0.5;
    let rx1 = gap_x * 0.5 + col_w;
    let y = 0.34;
    let uni_txt = format!(
        "强制使用 Unicode 字体: {}",
        if force_unicode {
            i18n::t("gui.on")
        } else {
            i18n::t("gui.off")
        }
    );
    let jp_txt = format!("日文字形变体: {}", i18n::t("gui.off"));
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
        &uni_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::ToggleForceUnicode,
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
        &jp_txt,
        ButtonStyle::Disabled,
        safe_aspect,
        false,
        hud_sprites,
        UiAction::Noop,
    );

    let hint = "关闭时优先使用经典像素方块字体，开启时强制使用统一字形。";
    draw_text_fitted_centered(
        top_out,
        hint,
        sh_x,
        0.14 - sh_y,
        1.40,
        0.0046,
        safe_aspect,
        [0.10, 0.10, 0.10, 0.94],
    );
    draw_text_fitted_centered(
        top_out,
        hint,
        0.0,
        0.14,
        1.40,
        0.0046,
        safe_aspect,
        [0.627, 0.627, 0.627, 1.0],
    );

    let done_w = 200.0 * px;
    let done_y0 = -0.84;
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

/// Authentic 1:1 Vanilla Minecraft Java Edition 26.3 Language Selection Screen
/// (Blurred panorama 3-zone overlay + 2px separators + 200x20 pure-black search box +
///  scrollable centered list with full-width black selected row + 6px scrollbar + disclaimer + Font Settings & Done).
pub fn append_language_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let mut dummy_tex = Vec::new();
    let dummy_spr = crate::inventory::HudSpriteTiles::default();
    append_language_screen_ex(
        bg_out,
        &mut dummy_tex,
        top_out,
        aspect,
        theme,
        "",
        0,
        &dummy_spr,
        (-2.0, -2.0),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn append_language_screen_ex(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    search_query: &str,
    scroll_offset: usize,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(16);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;

    let header_y = 0.54;
    let footer_y = -0.56;
    if theme == UiTheme::Java {
        super::push_vanilla_menu_backdrop(bg_out, tex_out, header_y, footer_y, gp, hud_sprites);
    } else {
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.06, 0.07, 0.10, 0.94]);
        super::push_vanilla_menu_backdrop(bg_out, tex_out, header_y, footer_y, gp, hud_sprites);
    }

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;

    // Header: centered white shadowed title "语言" + 200x20 pure-black focused search box
    let title = i18n::t("options.language.title");
    draw_text_fitted_centered(
        top_out,
        &title,
        sh_x,
        0.86 - sh_y,
        0.90,
        0.0066,
        safe_aspect,
        [0.14, 0.14, 0.14, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        &title,
        0.0,
        0.86,
        0.90,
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

    // Middle Scroll List: filtered languages, scrollable, 286px selected pure-black box
    let active_code = i18n::active_lang_code();
    let filtered = i18n::filter_languages(search_query);
    let row_w = 286.0 * px;
    let row_h = 16.5 * py;
    let max_visible = 8usize;
    let max_scroll = filtered.len().saturating_sub(max_visible);
    let start_idx = scroll_offset.min(max_scroll);
    let mut y = header_y - 2.5 * py - row_h;

    if filtered.is_empty() {
        draw_text_fitted_centered(
            top_out,
            "未找到匹配的语言",
            0.0,
            0.0,
            1.0,
            0.0052,
            safe_aspect,
            [0.72, 0.72, 0.76, 0.95],
        );
    } else {
        for &(orig_idx, lang) in filtered.iter().skip(start_idx).take(max_visible) {
            let selected = lang.code == active_code;
            let rx0 = -row_w * 0.5;
            let rx1 = row_w * 0.5;
            if selected {
                push_rect(
                    bg_out,
                    rx0 - px,
                    y - py,
                    rx1 + px,
                    y + row_h + py,
                    [0.92, 0.92, 0.92, 1.0],
                );
                draw_vanilla_list_row(
                    bg_out,
                    tex_out,
                    rx0,
                    y,
                    rx1,
                    y + row_h,
                    hud_sprites,
                    [0.90, 0.94, 1.0],
                    px,
                    py,
                    [0.0, 0.0, 0.0, 1.0],
                );
            } else {
                draw_vanilla_list_row(
                    bg_out,
                    tex_out,
                    rx0,
                    y,
                    rx1,
                    y + row_h,
                    hud_sprites,
                    [0.72, 0.74, 0.78],
                    px,
                    py,
                    [0.0, 0.0, 0.0, 0.24],
                );
            }
            let label = format!("{} ({})", lang.native_name, lang.region);
            let cy = y + row_h * 0.5 + 0.3 * py;
            draw_text_fitted_centered(
                top_out,
                &label,
                sh_x,
                cy - sh_y,
                row_w * 0.92,
                0.0052,
                safe_aspect,
                [0.12, 0.12, 0.12, 0.96],
            );
            draw_text_fitted_centered(
                top_out,
                &label,
                0.0,
                cy,
                row_w * 0.92,
                0.0052,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            hitboxes.push(UiHitbox {
                x0: rx0,
                y0: y,
                x1: rx1,
                y1: y + row_h,
                action: UiAction::SelectLanguage(orig_idx),
            });
            y -= row_h;
        }
    }

    // Right-edge 6px vertical scrollbar reflecting live scroll position
    let sb_x0 = row_w * 0.5 + 6.0 * px;
    let visible_frac = (max_visible as f32 / filtered.len().max(1) as f32).clamp(0.18, 0.85);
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

    // Footer: `#A0A0A0` shadowed disclaimer note + two 150x20 stone buttons (Font Settings... & Done)
    let note = i18n::t("options.language.note");
    draw_text_fitted_centered(
        top_out,
        &note,
        sh_x,
        -0.66 - sh_y,
        1.40,
        0.0046,
        safe_aspect,
        [0.10, 0.10, 0.10, 0.94],
    );
    draw_text_fitted_centered(
        top_out,
        &note,
        0.0,
        -0.66,
        1.40,
        0.0046,
        safe_aspect,
        [0.627, 0.627, 0.627, 1.0],
    );

    let btn_w = 150.0 * px;
    let btn_gap = 8.0 * px;
    let bh = 20.0 * py;
    let by0 = -0.90;
    let by1 = by0 + bh;
    let lx0 = -btn_gap * 0.5 - btn_w;
    let lx1 = -btn_gap * 0.5;
    let rx0 = btn_gap * 0.5;
    let rx1 = btn_gap * 0.5 + btn_w;

    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        by0,
        lx1,
        by1,
        &i18n::t("options.font_settings"),
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, by0, lx1, by1),
        hud_sprites,
        UiAction::OpenFontSettings,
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
        by1,
        &i18n::t("gui.done"),
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, by0, rx1, by1),
        hud_sprites,
        UiAction::BackScreen,
    );

    hitboxes
}

/// 1:1 Vanilla Minecraft Java Edition 26.3 Multiplayer Server List Screen.
#[allow(clippy::too_many_arguments)]
pub fn append_multiplayer_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    servers: &[crate::settings::ServerEntry],
    pinger: &crate::server_pinger::ServerPinger,
    active_edition: rc_proto::ServerEdition,
    selected_idx: usize,
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(16);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    let header_y = 0.68;
    let footer_y = -0.52;
    super::push_vanilla_menu_backdrop(bg_out, tex_out, header_y, footer_y, gp, hud_sprites);

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    let title = i18n::t("menu.multiplayer");
    draw_text_fitted_centered(
        top_out,
        &title,
        sh_x,
        0.84 - sh_y,
        1.10,
        0.0068,
        safe_aspect,
        [0.12, 0.12, 0.12, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        &title,
        0.0,
        0.84,
        1.10,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let matching: Vec<(usize, &crate::settings::ServerEntry)> = servers
        .iter()
        .enumerate()
        .filter(|(_, s)| s.edition == active_edition)
        .collect();

    let row_w = 280.0 * px;
    let row_h = 34.0 * py;
    let row_gap = 4.0 * py;
    let rx0 = -row_w * 0.5;
    let rx1 = row_w * 0.5;

    if matching.is_empty() {
        draw_text_fitted_centered(
            top_out,
            "暂无服务器",
            0.0,
            0.10,
            1.20,
            0.0054,
            safe_aspect,
            [0.76, 0.78, 0.82, 0.95],
        );
    } else {
        let mut y = header_y - 4.0 * py - row_h;
        for (list_pos, &(orig_idx, srv)) in matching.iter().take(4).enumerate() {
            let selected = selected_idx < matching.len() && list_pos == selected_idx;
            if selected {
                push_rect(
                    bg_out,
                    rx0 - px,
                    y - py,
                    rx1 + px,
                    y + row_h + py,
                    [0.92, 0.92, 0.92, 1.0],
                );
                draw_vanilla_list_row(
                    bg_out,
                    tex_out,
                    rx0,
                    y,
                    rx1,
                    y + row_h,
                    hud_sprites,
                    [0.92, 0.96, 1.0],
                    px,
                    py,
                    [0.0, 0.0, 0.0, 0.96],
                );
            } else {
                draw_vanilla_list_row(
                    bg_out,
                    tex_out,
                    rx0,
                    y,
                    rx1,
                    y + row_h,
                    hud_sprites,
                    [0.72, 0.74, 0.78],
                    px,
                    py,
                    [0.0, 0.0, 0.0, 0.34],
                );
            }
            // Official Vanilla server icon (`textures/misc/unknown_server.png`)
            let ic_x0 = rx0 + 4.0 * px;
            let ic_y0 = y + 4.0 * py;
            let ic_sz_x = 26.0 * px;
            let ic_sz_y = 26.0 * py;
            if let Some(spr) = hud_sprites
                .server_favicons
                .get(&orig_idx)
                .or(hud_sprites.unknown_server_icon.as_ref())
            {
                crate::renderer::push_tiled_gui_sprite(
                    tex_out,
                    ic_x0,
                    ic_y0,
                    ic_x0 + ic_sz_x,
                    ic_y0 + ic_sz_y,
                    spr,
                    [1.0; 3],
                );
            } else {
                push_rect(
                    bg_out,
                    ic_x0,
                    ic_y0,
                    ic_x0 + ic_sz_x,
                    ic_y0 + ic_sz_y,
                    [0.22, 0.24, 0.28, 0.96],
                );
            }

            let (status_tag, status_col) = match pinger.status(orig_idx) {
                Some(crate::server_pinger::ServerPingStatus::Online {
                    latency_ms,
                    online,
                    max,
                    ..
                }) => {
                    let col = if *latency_ms < 120 {
                        [0.34, 0.94, 0.44, 1.0]
                    } else if *latency_ms < 280 {
                        [0.96, 0.82, 0.24, 1.0]
                    } else {
                        [0.94, 0.32, 0.28, 1.0]
                    };
                    (format!("{online}/{max}  {latency_ms}ms"), col)
                }
                Some(crate::server_pinger::ServerPingStatus::Pinging) => {
                    ("连接中...".to_owned(), [0.72, 0.80, 0.90, 0.95])
                }
                Some(crate::server_pinger::ServerPingStatus::Offline(_)) => {
                    ("无法连接".to_owned(), [0.88, 0.32, 0.30, 0.96])
                }
                None => ("就绪".to_owned(), [0.68, 0.72, 0.78, 0.92]),
            };

            // Official Vanilla server list ping/status signal icon (`10x8` at top-right)
            let ping_spr = match pinger.status(orig_idx) {
                Some(crate::server_pinger::ServerPingStatus::Online { latency_ms, .. }) => {
                    if *latency_ms < 120 {
                        hud_sprites.server_ping_5.as_ref()
                    } else if *latency_ms < 280 {
                        hud_sprites.server_ping_3.as_ref()
                    } else {
                        hud_sprites.server_ping_1.as_ref()
                    }
                }
                Some(crate::server_pinger::ServerPingStatus::Pinging) => {
                    hud_sprites.server_pinging.as_ref()
                }
                Some(crate::server_pinger::ServerPingStatus::Offline(_)) => {
                    hud_sprites.server_unreachable.as_ref()
                }
                None => hud_sprites.server_pinging.as_ref(),
            };
            let ping_w = 10.0 * px;
            let ping_h = 8.0 * py;
            if let Some(spr) = ping_spr {
                crate::renderer::push_tiled_gui_sprite(
                    tex_out,
                    rx1 - 4.0 * px - ping_w,
                    y + 20.0 * py,
                    rx1 - 4.0 * px,
                    y + 20.0 * py + ping_h,
                    spr,
                    [1.0; 3],
                );
            }

            let tx = ic_x0 + ic_sz_x + 6.0 * px;
            draw_text_fitted_left(
                top_out,
                &srv.name,
                tx,
                y + 26.5 * py,
                row_w * 0.52,
                0.0050,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            if let Some(crate::server_pinger::ServerPingStatus::Online { motd_lines, .. }) =
                pinger.status(orig_idx)
            {
                if !motd_lines[0].is_empty() {
                    crate::ui::font::draw_styled_spans(
                        top_out,
                        &motd_lines[0],
                        tx,
                        y + 15.5 * py,
                        0.0038,
                        safe_aspect,
                        0.98,
                    );
                } else {
                    draw_text_fitted_left(
                        top_out,
                        &srv.address,
                        tx,
                        y + 15.5 * py,
                        row_w * 0.65,
                        0.0040,
                        safe_aspect,
                        [0.62, 0.64, 0.68, 0.98],
                    );
                }
                if !motd_lines[1].is_empty() {
                    crate::ui::font::draw_styled_spans(
                        top_out,
                        &motd_lines[1],
                        tx,
                        y + 6.5 * py,
                        0.0038,
                        safe_aspect,
                        0.96,
                    );
                }
            } else {
                draw_text_fitted_left(
                    top_out,
                    &srv.address,
                    tx,
                    y + 13.0 * py,
                    row_w * 0.65,
                    0.0042,
                    safe_aspect,
                    [0.62, 0.64, 0.68, 0.98],
                );
            }
            draw_text_right(
                top_out,
                &status_tag,
                rx1 - 6.0 * px - ping_w - 3.0 * px,
                y + 26.5 * py,
                0.0042,
                safe_aspect,
                status_col,
            );

            hitboxes.push(UiHitbox {
                x0: rx0,
                y0: y,
                x1: rx1,
                y1: y + row_h,
                action: UiAction::SelectServerRow(list_pos),
            });
            y -= row_h + row_gap;
        }
    }

    super::push_vanilla_scrollbar(
        bg_out,
        tex_out,
        rx1 + 6.0 * px,
        footer_y + 2.0 * py,
        header_y - 2.0 * py,
        0.0,
        0.72,
        gp,
        safe_aspect,
        hud_sprites,
    );

    // Authentic Vanilla Minecraft Java 2-row 7-button Multiplayer footer:
    // Row 1 (3 x 100x20): Join Server | Direct Connection | Add Server
    // Row 2 (4 x 74x20):  Edit | Delete | Refresh | Back
    let has_sel = selected_idx < matching.len();
    let sel_style = if has_sel {
        ButtonStyle::Normal
    } else {
        ButtonStyle::Disabled
    };
    let bh = 20.0 * py;
    let gap_x = 4.0 * px;
    let gap_y = 4.0 * py;
    let r1_w = 100.0 * px;
    let r1_total = 3.0 * r1_w + 2.0 * gap_x;
    let r1_x0 = -r1_total * 0.5;
    let r1_y0 = -0.70;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        r1_x0,
        r1_y0,
        r1_x0 + r1_w,
        r1_y0 + bh,
        "加入服务器",
        sel_style,
        safe_aspect,
        has_sel && is_hov(r1_x0, r1_y0, r1_x0 + r1_w, r1_y0 + bh),
        hud_sprites,
        if has_sel {
            UiAction::JoinSelectedServer
        } else {
            UiAction::Noop
        },
    );
    let r1_b2 = r1_x0 + r1_w + gap_x;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        r1_b2,
        r1_y0,
        r1_b2 + r1_w,
        r1_y0 + bh,
        "直接连接",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(r1_b2, r1_y0, r1_b2 + r1_w, r1_y0 + bh),
        hud_sprites,
        UiAction::OpenDirectConnect,
    );
    let r1_b3 = r1_b2 + r1_w + gap_x;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        r1_b3,
        r1_y0,
        r1_b3 + r1_w,
        r1_y0 + bh,
        "添加服务器",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(r1_b3, r1_y0, r1_b3 + r1_w, r1_y0 + bh),
        hud_sprites,
        UiAction::OpenAddServer,
    );

    let r2_w = 74.0 * px;
    let r2_total = 4.0 * r2_w + 3.0 * gap_x;
    let r2_x0 = -r2_total * 0.5;
    let r2_y0 = r1_y0 - bh - gap_y;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        r2_x0,
        r2_y0,
        r2_x0 + r2_w,
        r2_y0 + bh,
        "编辑",
        sel_style,
        safe_aspect,
        has_sel && is_hov(r2_x0, r2_y0, r2_x0 + r2_w, r2_y0 + bh),
        hud_sprites,
        if has_sel {
            UiAction::OpenEditServer
        } else {
            UiAction::Noop
        },
    );
    let r2_b2 = r2_x0 + r2_w + gap_x;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        r2_b2,
        r2_y0,
        r2_b2 + r2_w,
        r2_y0 + bh,
        "删除",
        sel_style,
        safe_aspect,
        has_sel && is_hov(r2_b2, r2_y0, r2_b2 + r2_w, r2_y0 + bh),
        hud_sprites,
        if has_sel {
            UiAction::DeleteSelectedServer
        } else {
            UiAction::Noop
        },
    );
    let r2_b3 = r2_b2 + r2_w + gap_x;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        r2_b3,
        r2_y0,
        r2_b3 + r2_w,
        r2_y0 + bh,
        "刷新",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(r2_b3, r2_y0, r2_b3 + r2_w, r2_y0 + bh),
        hud_sprites,
        UiAction::RefreshServers,
    );
    let r2_b4 = r2_b3 + r2_w + gap_x;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        r2_b4,
        r2_y0,
        r2_b4 + r2_w,
        r2_y0 + bh,
        "返回",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(r2_b4, r2_y0, r2_b4 + r2_w, r2_y0 + bh),
        hud_sprites,
        UiAction::OpenMainMenu,
    );

    hitboxes
}

/// 1:1 Vanilla 26.3 Shader Packs Selection Screen (blurred panorama + stone buttons + proper BackScreen).
pub fn append_shader_packs_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_packs: &[(String, String, bool)],
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(12);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    let header_y = 0.68;
    let footer_y = -0.56;
    super::push_vanilla_menu_backdrop(bg_out, tex_out, header_y, footer_y, gp, hud_sprites);

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    let title = i18n::t("menu.shaders");
    draw_text_fitted_centered(
        top_out,
        &title,
        sh_x,
        0.84 - sh_y,
        1.10,
        0.0068,
        safe_aspect,
        [0.12, 0.12, 0.12, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        &title,
        0.0,
        0.84,
        1.10,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let row_w = 240.0 * px;
    let row_h = 20.0 * py;
    let row_gap = 4.0 * py;
    let rx0 = -row_w * 0.5;
    let rx1 = row_w * 0.5;
    let mut y = header_y - 6.0 * py - row_h;
    let mut active_desc = "";

    for (idx, (name, desc, is_active)) in shader_packs.iter().enumerate().take(6) {
        if *is_active {
            active_desc = desc.as_str();
            push_rect(
                bg_out,
                rx0 - px,
                y - py,
                rx1 + px,
                y + row_h + py,
                [0.92, 0.92, 0.92, 1.0],
            );
            draw_vanilla_list_row(
                bg_out,
                tex_out,
                rx0,
                y,
                rx1,
                y + row_h,
                hud_sprites,
                [0.92, 0.98, 0.94],
                px,
                py,
                [0.0, 0.0, 0.0, 1.0],
            );
        } else {
            draw_vanilla_list_row(
                bg_out,
                tex_out,
                rx0,
                y,
                rx1,
                y + row_h,
                hud_sprites,
                [0.72, 0.74, 0.78],
                px,
                py,
                [0.0, 0.0, 0.0, 0.34],
            );
        }
        let label = if *is_active {
            format!("● {name}")
        } else {
            name.clone()
        };
        let cy = y + row_h * 0.5 + 0.3 * py;
        draw_text_fitted_centered(
            top_out,
            &label,
            sh_x,
            cy - sh_y,
            row_w * 0.92,
            0.0052,
            safe_aspect,
            [0.12, 0.12, 0.12, 0.96],
        );
        draw_text_fitted_centered(
            top_out,
            &label,
            0.0,
            cy,
            row_w * 0.92,
            0.0052,
            safe_aspect,
            if *is_active {
                [1.0, 1.0, 0.65, 1.0]
            } else {
                [1.0, 1.0, 1.0, 1.0]
            },
        );
        hitboxes.push(UiHitbox {
            x0: rx0,
            y0: y,
            x1: rx1,
            y1: y + row_h,
            action: UiAction::SelectShaderPack(idx),
        });
        y -= row_h + row_gap;
    }

    if !active_desc.is_empty() {
        draw_text_fitted_centered(
            top_out,
            active_desc,
            0.0,
            -0.66,
            1.45,
            0.0044,
            safe_aspect,
            [0.627, 0.627, 0.627, 1.0],
        );
    }

    let done_w = 200.0 * px;
    let bh = 20.0 * py;
    let by0 = -0.90;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        -done_w * 0.5,
        by0,
        done_w * 0.5,
        by0 + bh,
        &i18n::t("gui.done"),
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(-done_w * 0.5, by0, done_w * 0.5, by0 + bh),
        hud_sprites,
        UiAction::BackScreen,
    );

    hitboxes
}

/// Authentic Vanilla Java Edition Edit / Add Server Info screen.
#[allow(clippy::too_many_arguments)]
pub fn append_edit_server_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    server_name: &str,
    server_addr: &str,
    addr_focused: bool,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(6);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.68, gp, hud_sprites);
    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    draw_text_fitted_centered(
        top_out,
        "编辑服务器信息",
        sh_x,
        0.84 - sh_y,
        1.10,
        0.0068,
        safe_aspect,
        [0.12, 0.12, 0.12, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "编辑服务器信息",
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

    // Field 1: Server Name
    draw_text_fitted_left(
        top_out,
        "服务器名称",
        x0,
        0.44,
        bw,
        0.0050,
        safe_aspect,
        [0.68, 0.68, 0.68, 1.0],
    );
    let ny0 = 0.24;
    super::push_vanilla_text_field(
        bg_out,
        tex_out,
        top_out,
        x0,
        ny0,
        x1,
        ny0 + bh,
        server_name,
        !addr_focused,
        gp,
        safe_aspect,
        hud_sprites,
    );
    hitboxes.push(UiHitbox {
        x0,
        y0: ny0,
        x1,
        y1: ny0 + bh,
        action: UiAction::FocusServerName,
    });

    // Field 2: Server Address
    draw_text_fitted_left(
        top_out,
        "服务器地址 (host:port)",
        x0,
        0.10,
        bw,
        0.0050,
        safe_aspect,
        [0.68, 0.68, 0.68, 1.0],
    );
    let ay0 = -0.10;
    super::push_vanilla_text_field(
        bg_out,
        tex_out,
        top_out,
        x0,
        ay0,
        x1,
        ay0 + bh,
        server_addr,
        addr_focused,
        gp,
        safe_aspect,
        hud_sprites,
    );
    hitboxes.push(UiHitbox {
        x0,
        y0: ay0,
        x1,
        y1: ay0 + bh,
        action: UiAction::FocusServerAddr,
    });

    let can_save = !server_addr.trim().is_empty();
    let done_y0 = -0.52;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        done_y0,
        x1,
        done_y0 + bh,
        &i18n::t("gui.done"),
        if can_save {
            ButtonStyle::Normal
        } else {
            ButtonStyle::Disabled
        },
        safe_aspect,
        can_save && is_hov(x0, done_y0, x1, done_y0 + bh),
        hud_sprites,
        if can_save {
            UiAction::ConfirmEditServer
        } else {
            UiAction::Noop
        },
    );
    let cancel_y0 = done_y0 - bh - 6.0 * py;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        cancel_y0,
        x1,
        cancel_y0 + bh,
        "取消",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x0, cancel_y0, x1, cancel_y0 + bh),
        hud_sprites,
        UiAction::OpenMultiplayer,
    );
    hitboxes
}

/// Authentic Vanilla Java Edition Direct Connection screen.
#[allow(clippy::too_many_arguments)]
pub fn append_direct_connect_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    server_addr: &str,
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
    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    draw_text_fitted_centered(
        top_out,
        "直接连接",
        sh_x,
        0.84 - sh_y,
        1.10,
        0.0068,
        safe_aspect,
        [0.12, 0.12, 0.12, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "直接连接",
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
        "服务器地址 (host:port)",
        x0,
        0.24,
        bw,
        0.0050,
        safe_aspect,
        [0.68, 0.68, 0.68, 1.0],
    );
    let ay0 = 0.04;
    super::push_vanilla_text_field(
        bg_out,
        tex_out,
        top_out,
        x0,
        ay0,
        x1,
        ay0 + bh,
        server_addr,
        true,
        gp,
        safe_aspect,
        hud_sprites,
    );
    hitboxes.push(UiHitbox {
        x0,
        y0: ay0,
        x1,
        y1: ay0 + bh,
        action: UiAction::FocusServerAddr,
    });

    let can_join = !server_addr.trim().is_empty();
    let join_y0 = -0.44;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        join_y0,
        x1,
        join_y0 + bh,
        "加入服务器",
        if can_join {
            ButtonStyle::Normal
        } else {
            ButtonStyle::Disabled
        },
        safe_aspect,
        can_join && is_hov(x0, join_y0, x1, join_y0 + bh),
        hud_sprites,
        if can_join {
            UiAction::ConfirmDirectConnect
        } else {
            UiAction::Noop
        },
    );
    let cancel_y0 = join_y0 - bh - 6.0 * py;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        x0,
        cancel_y0,
        x1,
        cancel_y0 + bh,
        "取消",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(x0, cancel_y0, x1, cancel_y0 + bh),
        hud_sprites,
        UiAction::OpenMultiplayer,
    );
    hitboxes
}

/// F46 (v126): Visual highlight colors for duplicate keybind conflicts.
pub const KEYBIND_CONFLICT_BORDER_COLOR: [f32; 4] = [0.96, 0.24, 0.24, 0.98];
pub const KEYBIND_CONFLICT_FILL_COLOR: [f32; 4] = [0.46, 0.08, 0.08, 0.42];
pub const KEYBIND_CONFLICT_TEXT_COLOR: [f32; 4] = [1.0, 0.36, 0.36, 1.0];

/// F46 (v126): Draw a high-visibility crimson border and subtle fill around a duplicate keybind control.
pub fn push_keybind_conflict_highlight(
    bg_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    px: f32,
    py: f32,
) {
    let bx = 1.5 * px;
    let by = 1.5 * py;
    // Outer crimson border frame
    push_rect(
        bg_out,
        x0 - bx,
        y1,
        x1 + bx,
        y1 + by,
        KEYBIND_CONFLICT_BORDER_COLOR,
    );
    push_rect(
        bg_out,
        x0 - bx,
        y0 - by,
        x1 + bx,
        y0,
        KEYBIND_CONFLICT_BORDER_COLOR,
    );
    push_rect(bg_out, x0 - bx, y0, x0, y1, KEYBIND_CONFLICT_BORDER_COLOR);
    push_rect(bg_out, x1, y0, x1 + bx, y1, KEYBIND_CONFLICT_BORDER_COLOR);
    // Subtle translucent crimson backing
    push_rect(bg_out, x0, y0, x1, y1, KEYBIND_CONFLICT_FILL_COLOR);
}

/// F46 (v126): Draw a conflict warning banner above the keybind list when duplicate bindings exist.
pub fn push_keybind_conflict_banner(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    summary: &crate::input::keybinds::KeybindConflictSummary,
    header_y: f32,
    px: f32,
    py: f32,
    safe_aspect: f32,
) {
    let Some(banner_text) = summary.summary_banner_text() else {
        return;
    };
    let bw = 310.0 * px;
    let bx0 = -bw * 0.5;
    let bx1 = bw * 0.5;
    let by0 = header_y + 1.0 * py;
    let by1 = by0 + 13.0 * py;
    push_rect(
        bg_out,
        bx0 - px,
        by0 - py,
        bx1 + px,
        by1 + py,
        KEYBIND_CONFLICT_BORDER_COLOR,
    );
    push_rect(bg_out, bx0, by0, bx1, by1, [0.24, 0.05, 0.05, 0.94]);
    let cy = (by0 + by1) * 0.5;
    draw_text_fitted_centered(
        top_out,
        &banner_text,
        0.0,
        cy,
        bw * 0.94,
        0.0044,
        safe_aspect,
        [1.0, 0.78, 0.78, 1.0],
    );
}

/// F46 (v126): Render the keybind footer with a "恢复默认" button (enabled whenever any bind
/// is modified or duplicated) alongside the "完成" button.
#[allow(clippy::too_many_arguments)]
pub fn push_keybind_reset_defaults_footer(
    theme: UiTheme,
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    cfg: &crate::settings::ControlSettings,
    summary: &crate::input::keybinds::KeybindConflictSummary,
    px: f32,
    py: f32,
    safe_aspect: f32,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) {
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };
    let col_w = 150.0 * px;
    let gap_x = 8.0 * px;
    let foot_bh = 20.0 * py;
    let foot_y0 = -0.90;
    let flx0 = -gap_x * 0.5 - col_w;
    let flx1 = -gap_x * 0.5;
    let frx0 = gap_x * 0.5;
    let frx1 = gap_x * 0.5 + col_w;

    let has_conflicts = !summary.is_empty();
    let can_reset = cfg.modified_count() > 0 || has_conflicts;
    if has_conflicts {
        push_keybind_conflict_highlight(bg_out, flx0, foot_y0, flx1, foot_y0 + foot_bh, px, py);
    }
    let reset_label = if has_conflicts {
        "恢复默认（清除冲突）"
    } else {
        "恢复默认"
    };
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        hitboxes,
        flx0,
        foot_y0,
        flx1,
        foot_y0 + foot_bh,
        reset_label,
        if can_reset {
            ButtonStyle::Normal
        } else {
            ButtonStyle::Disabled
        },
        safe_aspect,
        can_reset && is_hov(flx0, foot_y0, flx1, foot_y0 + foot_bh),
        hud_sprites,
        if can_reset {
            UiAction::KeyBindResetAll
        } else {
            UiAction::Noop
        },
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        hitboxes,
        frx0,
        foot_y0,
        frx1,
        foot_y0 + foot_bh,
        "完成",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(frx0, foot_y0, frx1, foot_y0 + foot_bh),
        hud_sprites,
        UiAction::BackScreen,
    );
}

#[cfg(test)]
mod f46_options_keybind_ui_tests {
    use super::*;
    use crate::input::keybinds::detect_keybind_conflicts;
    use crate::settings::ControlSettings;

    #[test]
    fn f46_conflict_highlight_and_reset_default_button_emitted() {
        let mut cfg = ControlSettings::default();
        cfg.set_bind(4, Some("KeyW".to_owned()));
        let summary = detect_keybind_conflicts(&cfg);
        assert!(!summary.is_empty());

        let mut bg = Vec::new();
        let mut tex = Vec::new();
        let mut top = Vec::new();
        let mut hitboxes = Vec::new();
        let sprites = crate::inventory::HudSpriteTiles::default();

        push_keybind_conflict_banner(&mut bg, &mut top, &summary, 0.78, 0.004, 0.004, 1.77);
        assert!(
            !bg.is_empty(),
            "conflict banner should emit background quads"
        );
        assert!(!top.is_empty(), "conflict banner should emit warning text");

        push_keybind_reset_defaults_footer(
            UiTheme::Java,
            &mut bg,
            &mut tex,
            &mut top,
            &mut hitboxes,
            &cfg,
            &summary,
            0.004,
            0.004,
            1.77,
            &sprites,
            (-2.0, -2.0),
        );
        assert!(
            hitboxes
                .iter()
                .any(|h| matches!(h.action, UiAction::KeyBindResetAll)),
            "footer must expose active KeyBindResetAll button when conflicts exist"
        );
    }

    #[test]
    fn shader_pack_list_emits_vanilla_9slice_row_vertices() {
        use crate::assets::TiledGuiSprite;
        use crate::inventory::HudSpriteTiles;

        let spr = TiledGuiSprite {
            tiles: vec![1],
            cols: 1,
            rows: 1,
            width: 16,
            height: 16,
        };
        let sprites = HudSpriteTiles {
            popup_bg: Some(spr.clone()),
            widget_button: Some(spr),
            ..Default::default()
        };
        let packs = vec![
            ("Vanilla+".to_owned(), "Built-in PBR".to_owned(), true),
            ("Vibrant".to_owned(), "High contrast".to_owned(), false),
        ];
        let mut bg = Vec::new();
        let mut tex = Vec::new();
        let mut top = Vec::new();
        let hbs = append_shader_packs_screen(
            &mut bg,
            &mut tex,
            &mut top,
            16.0 / 9.0,
            &packs,
            UiTheme::platform_default(),
            &sprites,
            (0.0, 0.0),
        );
        assert!(hbs.len() >= 2);
        assert!(
            !tex.is_empty(),
            "expected vanilla 9-slice textured vertices for shader pack rows"
        );
    }
}
