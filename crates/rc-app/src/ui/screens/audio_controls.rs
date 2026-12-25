//! Vanilla Minecraft Java Edition 26.4.1 Music & Sounds (3D Spatial / HRTF Audio),
//! Controls, Mouse Settings, and interactive Key Binds screens.

use crate::renderer::{HudTexVertex, HudVertex};
use crate::settings::{
    AudioSettings, ControlSettings, KEYBIND_COUNT, KEYBIND_DEFS, bind_name_display_zh,
};
use crate::ui::font::{draw_text_fitted_centered, draw_text_fitted_left, push_rect};
use crate::ui::theme::{ButtonStyle, UiTheme, vanilla_gui_px};
use crate::ui::{UiAction, UiHitbox};

pub(super) fn push_vanilla_slider_btn(
    theme: UiTheme,
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    label: &str,
    frac: f32,
    aspect: f32,
    hovered: bool,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    action: UiAction,
) {
    // Official 26.4.1 Vanilla Minecraft slider (`widget/slider.png` + `widget/slider_handle.png`)
    let _ = theme;
    let gp = vanilla_gui_px();
    let px = gp / aspect.max(0.5);
    let py = gp;
    let tx0 = x0 + px;
    let tx1 = x1 - px;
    let f = frac.clamp(0.0, 1.0);
    let knob_w = (8.0 * px).min((tx1 - tx0) * 0.20);
    let kx0 = tx0 + ((tx1 - tx0) - knob_w) * f;
    let kx1 = kx0 + knob_w;

    let track_spr = if hovered {
        hud_sprites
            .widget_slider_highlighted
            .as_ref()
            .or(hud_sprites.widget_slider.as_ref())
    } else {
        hud_sprites.widget_slider.as_ref()
    };
    let handle_spr = if hovered {
        hud_sprites
            .widget_slider_handle_highlighted
            .as_ref()
            .or(hud_sprites.widget_slider_handle.as_ref())
    } else {
        hud_sprites.widget_slider_handle.as_ref()
    };

    if let (Some(t_spr), Some(h_spr)) = (track_spr, handle_spr) {
        crate::renderer::push_official_button_9slice(tex_out, x0, y0, x1, y1, t_spr, px, [1.0; 3]);
        crate::renderer::push_official_button_9slice(
            tex_out, kx0, y0, kx1, y1, h_spr, px, [1.0; 3],
        );
    } else {
        let border_col = if hovered {
            [1.0, 1.0, 1.0, 1.0]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        let ty0 = y0 + py;
        let ty1 = y1 - py;
        push_rect(bg_out, x0, y0, x1, y1, border_col);
        push_rect(bg_out, tx0, ty0, tx1, ty1, [0.23, 0.23, 0.23, 0.95]);
        push_rect(bg_out, kx0 - px, y0, kx1 + px, y1, border_col);
        push_rect(
            bg_out,
            kx0,
            ty0,
            kx1,
            ty1,
            if hovered {
                [0.58, 0.58, 0.58, 1.0]
            } else {
                [0.49, 0.49, 0.49, 1.0]
            },
        );
    }

    let drag_action = match action {
        UiAction::AudioClickOption(id) if id <= 9 || id == 13 => UiAction::AudioDragSlider {
            opt_id: id,
            track_x0: tx0,
            track_x1: tx1,
        },
        other => other,
    };
    hitboxes.push(UiHitbox {
        x0,
        y0,
        x1,
        y1,
        action: drag_action,
    });

    // Centered crisp label with Vanilla drop shadow
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let max_w = (x1 - x0 - 0.024).max(0.05);
    let fg = if hovered {
        [1.0, 1.0, 1.0, 1.0]
    } else {
        [0.94, 0.94, 0.94, 1.0]
    };
    draw_text_fitted_centered(
        top_out,
        label,
        cx + 0.0022,
        cy - 0.0032,
        max_w,
        0.0050,
        aspect,
        [0.08, 0.08, 0.08, 0.92],
    );
    draw_text_fitted_centered(top_out, label, cx, cy, max_w, 0.0050, aspect, fg);
}

/// Vanilla Minecraft Java Edition Music & Sounds + 3D Directional Audio (HRTF) screen.
#[allow(clippy::too_many_arguments)]
pub fn append_music_sounds_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &AudioSettings,
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(20);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.78, -0.74, gp, hud_sprites);

    // Header title
    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    draw_text_fitted_centered(
        top_out,
        "音乐和声音",
        sh_x,
        0.89 - sh_y,
        1.10,
        0.0068,
        safe_aspect,
        [0.14, 0.14, 0.14, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "音乐和声音",
        0.0,
        0.89,
        1.10,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let col_w = 152.0 * px;
    let gap_x = 8.0 * px;
    let full_w = col_w * 2.0 + gap_x;
    let bh = 15.2 * py;
    let gap_y = 2.6 * py;
    let lx0 = -full_w * 0.5;
    let lx1 = -gap_x * 0.5;
    let rx0 = gap_x * 0.5;
    let rx1 = full_w * 0.5;

    let mut y = 0.63;
    let mut hovered_tip: Option<&'static str> = None;

    let fmt_vol = |name: &str, v: u8| -> String {
        if v == 0 {
            format!("{name}: 关")
        } else {
            format!("{name}: {v}%")
        }
    };

    // Row 0 (Full width): Master Volume
    let hov_master = is_hov(lx0, y, rx1, y + bh);
    if hov_master {
        hovered_tip = Some("主音量控制游戏内所有声音通道的总输出倍率 (点击按 10% 步进调节)");
    }
    push_vanilla_slider_btn(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        y,
        rx1,
        y + bh,
        &fmt_vol("主音量", cfg.master),
        cfg.master as f32 / 100.0,
        safe_aspect,
        hov_master,
        hud_sprites,
        UiAction::AudioClickOption(0),
    );
    y -= bh + gap_y;

    // Rows 1..=5: 9 Vanilla sound categories + Show Subtitles
    let pairs: [(&str, u8, u8, &'static str, &str, u8, u8, &'static str); 5] = [
        (
            "音乐",
            cfg.music,
            1,
            "控制背景音乐 (C418 / 原版曲目) 音量",
            "唱片机/音符盒",
            cfg.records,
            2,
            "控制唱片机与音符盒的演奏音量",
        ),
        (
            "天气",
            cfg.weather,
            3,
            "控制下雨、雷暴等天气环境音效音量",
            "方块",
            cfg.blocks,
            4,
            "控制破坏、放置、箱子开关等方块交互音效",
        ),
        (
            "敌对生物",
            cfg.hostile,
            5,
            "控制僵尸、骷髅、苦力怕等敌对生物音效",
            "友好生物",
            cfg.neutral,
            6,
            "控制动物、村民等友好与中立生物音效",
        ),
        (
            "玩家",
            cfg.players,
            7,
            "控制脚步声、进食、受伤、升级与溅水声",
            "环境/氛围",
            cfg.ambient,
            8,
            "控制洞穴低鸣、水下环境与下界氛围音效",
        ),
        (
            "语音/旁白",
            cfg.voice,
            9,
            "控制辅助朗读与语音提示通道音量",
            "SUBTITLES",
            0,
            11,
            "在屏幕右下角显示实时声音字幕与方向箭头 (< / >)",
        ),
    ];

    for (ln, lv, lid, ltip, rn, rv, rid, rtip) in pairs {
        let hl = is_hov(lx0, y, lx1, y + bh);
        if hl {
            hovered_tip = Some(ltip);
        }
        push_vanilla_slider_btn(
            theme,
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            lx0,
            y,
            lx1,
            y + bh,
            &fmt_vol(ln, lv),
            lv as f32 / 100.0,
            safe_aspect,
            hl,
            hud_sprites,
            UiAction::AudioClickOption(lid),
        );

        let hr = is_hov(rx0, y, rx1, y + bh);
        if hr {
            hovered_tip = Some(rtip);
        }
        if rn == "SUBTITLES" {
            let sub_txt = format!("显示字幕: {}", if cfg.show_subtitles { "开" } else { "关" });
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
                &sub_txt,
                ButtonStyle::Normal,
                safe_aspect,
                hr,
                hud_sprites,
                UiAction::AudioClickOption(rid),
            );
        } else {
            push_vanilla_slider_btn(
                theme,
                bg_out,
                tex_out,
                top_out,
                &mut hitboxes,
                rx0,
                y,
                rx1,
                y + bh,
                &fmt_vol(rn, rv),
                rv as f32 / 100.0,
                safe_aspect,
                hr,
                hud_sprites,
                UiAction::AudioClickOption(rid),
            );
        }
        y -= bh + gap_y;
    }

    // Row 5.5 (1.21.6): UI Volume | Music Frequency
    let h_ui = is_hov(lx0, y, lx1, y + bh);
    if h_ui {
        hovered_tip = Some("控制按钮点击与界面交互音效音量 (1.21.6 新增 UI 声道)");
    }
    push_vanilla_slider_btn(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        y,
        lx1,
        y + bh,
        &fmt_vol("界面/UI", cfg.ui_volume),
        cfg.ui_volume as f32 / 100.0,
        safe_aspect,
        h_ui,
        hud_sprites,
        UiAction::AudioClickOption(13),
    );
    let h_freq = is_hov(rx0, y, rx1, y + bh);
    if h_freq {
        hovered_tip = Some("控制背景音乐的播放频率：频繁 / 默认 / 稀疏 (1.21.6)");
    }
    let freq_txt = format!("音乐频率: {}", cfg.music_frequency_label());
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
        &freq_txt,
        ButtonStyle::Normal,
        safe_aspect,
        h_freq,
        hud_sprites,
        UiAction::AudioClickOption(14),
    );
    y -= bh + gap_y;

    // Row 6: Audio Device | Directional Audio (3D Sound / HRTF)
    let h_dev = is_hov(lx0, y, lx1, y + bh);
    if h_dev {
        hovered_tip =
            Some("切换音频输出设备配置：系统默认 / 立体声耳机 (增强 3D 声场) / 桌面扬声器");
    }
    let dev_txt = format!("设备: {}", cfg.device_label());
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
        &dev_txt,
        ButtonStyle::Normal,
        safe_aspect,
        h_dev,
        hud_sprites,
        UiAction::AudioClickOption(12),
    );

    let h_3d = is_hov(rx0, y, rx1, y + bh);
    if h_3d {
        hovered_tip = Some(
            "定向音频 (3D 音效 / HRTF)：启用基于双耳定位与距离衰减的 3D 空间声场，佩戴耳机效果最佳",
        );
    }
    let dir_txt = format!(
        "定向音频 (3D 音效): {}",
        if cfg.directional_audio { "开" } else { "关" }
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
        &dir_txt,
        if cfg.directional_audio {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Normal
        },
        safe_aspect,
        h_3d,
        hud_sprites,
        UiAction::AudioClickOption(10),
    );

    // Live Vanilla 3D Audio / Hover Tooltip Info Box
    let info_y0 = -0.71;
    let info_y1 = -0.55;
    push_rect(bg_out, lx0, info_y0, rx1, info_y1, [0.06, 0.08, 0.11, 0.86]);
    let accent = if cfg.directional_audio {
        [0.35, 0.86, 0.68, 0.90]
    } else {
        [0.55, 0.60, 0.68, 0.70]
    };
    push_rect(bg_out, lx0, info_y0, lx0 + 0.008, info_y1, accent);
    let default_tip = if cfg.directional_audio {
        "3D 定向音频 (HRTF) 已启用：世界音效将按方块坐标、玩家朝向与 16 格衰减半径实时进行左右声道空间定位"
    } else {
        "3D 定向音频已关闭：世界音效仅按距离衰减播放（建议佩戴耳机时开启定向音频以获得立体空间感）"
    };
    let tip = hovered_tip.unwrap_or(default_tip);
    draw_text_fitted_left(
        top_out,
        tip,
        lx0 + 0.022,
        (info_y0 + info_y1) * 0.5,
        (rx1 - lx0 - 0.04).max(0.2),
        0.0044,
        safe_aspect,
        [0.86, 0.94, 0.90, 0.98],
    );

    // Footer: Reset Defaults | Done
    let foot_y0 = -0.90;
    let foot_bh = 19.0 * py;
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        foot_y0,
        lx1,
        foot_y0 + foot_bh,
        "重置默认音频",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, foot_y0, lx1, foot_y0 + foot_bh),
        hud_sprites,
        UiAction::AudioResetDefaults,
    );
    super::push_vanilla_button_9slice(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        rx0,
        foot_y0,
        rx1,
        foot_y0 + foot_bh,
        "完成",
        ButtonStyle::Primary,
        safe_aspect,
        is_hov(rx0, foot_y0, rx1, foot_y0 + foot_bh),
        hud_sprites,
        UiAction::BackScreen,
    );

    hitboxes
}

/// Vanilla Minecraft Java Edition Controls hub screen.
#[allow(clippy::too_many_arguments)]
pub fn append_controls_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &ControlSettings,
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

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.68, gp, hud_sprites);

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    draw_text_fitted_centered(
        top_out,
        "控制",
        sh_x,
        0.86 - sh_y,
        1.10,
        0.0070,
        safe_aspect,
        [0.14, 0.14, 0.14, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "控制",
        0.0,
        0.86,
        1.10,
        0.0070,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let col_w = 152.0 * px;
    let gap_x = 8.0 * px;
    let bh = 20.0 * py;
    let gap_y = 5.0 * py;
    let lx0 = -gap_x * 0.5 - col_w;
    let lx1 = -gap_x * 0.5;
    let rx0 = gap_x * 0.5;
    let rx1 = gap_x * 0.5 + col_w;
    let mut y = 0.44;

    // Row 1: Mouse Settings... | Key Binds...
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
        "鼠标设置...",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::OpenMouseSettings,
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
        "按键绑定...",
        ButtonStyle::Primary,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::OpenKeyBinds,
    );
    y -= bh + gap_y + 4.0 * py;

    // Row 2: Sneak (Hold/Toggle) | Sprint (Hold/Toggle)
    let sneak_txt = format!("潜行: {}", if cfg.sneak_toggle { "切换" } else { "按住" });
    let sprint_txt = format!(
        "疾跑: {}",
        if cfg.sprint_toggle {
            "切换"
        } else {
            "按住"
        }
    );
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
        &sneak_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(0),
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
        &sprint_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(1),
    );
    y -= bh + gap_y;

    // Row 3: Auto-Jump | Operator Items Tab
    let aj_txt = format!("自动跳跃: {}", if cfg.auto_jump { "开" } else { "关" });
    let op_txt = format!(
        "管理员物品栏标签: {}",
        if cfg.operator_items_tab { "开" } else { "关" }
    );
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
        &aj_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(2),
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
        &op_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(3),
    );
    y -= bh + gap_y;

    // Row 4: 1.9 Main Hand (Right / Left)
    let hand_txt = format!(
        "主手: {}",
        if cfg.main_hand_left {
            "左手"
        } else {
            "右手"
        }
    );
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
        &hand_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(4),
    );

    // Summary status card
    let info_y0 = -0.58;
    let info_y1 = -0.40;
    push_rect(bg_out, lx0, info_y0, rx1, info_y1, [0.06, 0.08, 0.11, 0.84]);
    push_rect(
        bg_out,
        lx0,
        info_y0,
        lx0 + 0.008,
        info_y1,
        [0.40, 0.72, 0.96, 0.90],
    );
    let summary = format!(
        "当前输入状态: 鼠标灵敏度 {:.1}x · 反转鼠标 {} · 自定义按键 {} 项",
        mouse_sens,
        if cfg.invert_mouse { "开" } else { "关" },
        cfg.modified_count()
    );
    draw_text_fitted_left(
        top_out,
        &summary,
        lx0 + 0.022,
        (info_y0 + info_y1) * 0.5,
        (rx1 - lx0 - 0.04).max(0.2),
        0.0046,
        safe_aspect,
        [0.86, 0.92, 0.98, 0.96],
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
        done_y0 + bh,
        "完成",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(-done_w * 0.5, done_y0, done_w * 0.5, done_y0 + bh),
        hud_sprites,
        UiAction::BackScreen,
    );

    hitboxes
}

/// Vanilla Minecraft Java Edition Mouse Settings sub-screen.
#[allow(clippy::too_many_arguments)]
pub fn append_mouse_settings_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &ControlSettings,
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

    super::push_vanilla_menu_backdrop(bg_out, tex_out, 0.72, -0.68, gp, hud_sprites);

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    draw_text_fitted_centered(
        top_out,
        "鼠标设置",
        sh_x,
        0.86 - sh_y,
        1.10,
        0.0070,
        safe_aspect,
        [0.14, 0.14, 0.14, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "鼠标设置",
        0.0,
        0.86,
        1.10,
        0.0070,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let col_w = 152.0 * px;
    let gap_x = 8.0 * px;
    let bh = 20.0 * py;
    let gap_y = 5.0 * py;
    let lx0 = -gap_x * 0.5 - col_w;
    let lx1 = -gap_x * 0.5;
    let rx0 = gap_x * 0.5;
    let rx1 = gap_x * 0.5 + col_w;
    let mut y = 0.44;

    // Row 1: Mouse Sensitivity | Invert Mouse
    let sens_txt = format!("灵敏度: {:.0}%", mouse_sens * 100.0);
    push_vanilla_slider_btn(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        y,
        lx1,
        y + bh,
        &sens_txt,
        ((mouse_sens - 0.2) / 2.8).clamp(0.0, 1.0),
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::CycleSensitivity,
    );
    let inv_txt = format!("反转鼠标: {}", if cfg.invert_mouse { "开" } else { "关" });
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
        &inv_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(10),
    );
    y -= bh + gap_y;

    // Row 2: Scroll Sensitivity | Discrete Scrolling
    let sc_txt = format!("滚轮灵敏度: {}%", cfg.scroll_sensitivity);
    push_vanilla_slider_btn(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        lx0,
        y,
        lx1,
        y + bh,
        &sc_txt,
        ((cfg.scroll_sensitivity as f32 - 50.0) / 150.0).clamp(0.0, 1.0),
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(11),
    );
    let ds_txt = format!(
        "离散滚动: {}",
        if cfg.discrete_scrolling { "开" } else { "关" }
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
        &ds_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(12),
    );
    y -= bh + gap_y;

    // Row 3: Touchscreen Mode | Raw Input
    let ts_txt = format!(
        "触屏模式: {}",
        if cfg.touchscreen_mode { "开" } else { "关" }
    );
    let ri_txt = format!("原始输入: {}", if cfg.raw_input { "开" } else { "关" });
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
        &ts_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(13),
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
        &ri_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(rx0, y, rx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(14),
    );
    y -= bh + gap_y;

    // Row 4: Allow Cursor Changes
    let ac_txt = format!(
        "允许光标变化: {}",
        if cfg.allow_cursor_changes {
            "开"
        } else {
            "关"
        }
    );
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
        &ac_txt,
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(lx0, y, lx1, y + bh),
        hud_sprites,
        UiAction::ControlsClickOption(15),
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
        done_y0 + bh,
        "完成",
        ButtonStyle::Normal,
        safe_aspect,
        is_hov(-done_w * 0.5, done_y0, done_w * 0.5, done_y0 + bh),
        hud_sprites,
        UiAction::BackScreen,
    );

    hitboxes
}

/// 1:1 Vanilla Minecraft Java Edition Key Binds screen (`KeyBindsScreen` / `KeyBindsList`):
/// clean recessed list without per-row boxes, disabled/enabled 9-slice Reset buttons,
/// authentic 6px vertical Vanilla scrollbar (mouse wheel + track click), red conflict highlights,
/// and Vanilla Reset All / Done footer.
#[allow(clippy::too_many_arguments)]
pub fn append_key_binds_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &ControlSettings,
    scroll_offset: usize,
    listening_idx: Option<usize>,
    theme: UiTheme,
    hud_sprites: &crate::inventory::HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(32);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    let header_y = 0.78;
    let footer_y = -0.74;
    super::push_vanilla_menu_backdrop(bg_out, tex_out, header_y, footer_y, gp, hud_sprites);

    // Vanilla centered title + F46 duplicate keybind conflict banner
    let conflict_summary = crate::input::keybinds::detect_keybind_conflicts(cfg);
    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    let title_y = if conflict_summary.is_empty() {
        0.89
    } else {
        0.93
    };
    draw_text_fitted_centered(
        top_out,
        "按键绑定",
        sh_x,
        title_y - sh_y,
        1.10,
        0.0068,
        safe_aspect,
        [0.14, 0.14, 0.14, 0.96],
    );
    draw_text_fitted_centered(
        top_out,
        "按键绑定",
        0.0,
        title_y,
        1.10,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    super::options::push_keybind_conflict_banner(
        bg_out,
        top_out,
        &conflict_summary,
        header_y,
        px,
        py,
        safe_aspect,
    );

    #[derive(Copy, Clone)]
    enum Row {
        Header(&'static str),
        Bind(usize),
    }
    let mut rows: Vec<Row> = Vec::with_capacity(KEYBIND_COUNT + 4);
    let mut last_cat = "";
    for (i, def) in KEYBIND_DEFS.iter().enumerate() {
        if def.category != last_cat {
            rows.push(Row::Header(def.category));
            last_cat = def.category;
        }
        rows.push(Row::Bind(i));
    }

    let visible_rows = 8usize;
    let max_scroll = rows.len().saturating_sub(visible_rows);
    let start = scroll_offset.min(max_scroll);
    let end = (start + visible_rows).min(rows.len());

    // Exact Vanilla KeyBindsList geometry (310px centered width, 75x20 key button + 50x20 reset button)
    let list_w = 310.0 * px;
    let list_x0 = -list_w * 0.5;
    let list_x1 = list_w * 0.5;
    let reset_w = 50.0 * px;
    let key_w = 75.0 * px;
    let btn_gap = 5.0 * px;
    let bh = 18.0 * py;
    let reset_btn_x1 = list_x1;
    let reset_btn_x0 = reset_btn_x1 - reset_w;
    let bind_btn_x1 = reset_btn_x0 - btn_gap;
    let bind_btn_x0 = bind_btn_x1 - key_w;

    let row_step = 22.0 * py;
    let mut y_top = header_y - 6.0 * py;

    for row in &rows[start..end] {
        let y0 = y_top - bh;
        let y1 = y_top;
        let cy = (y0 + y1) * 0.5;
        match *row {
            Row::Header(cat) => {
                // Clean Vanilla centered white category title (no box background)
                draw_text_fitted_centered(
                    top_out,
                    cat,
                    sh_x,
                    cy - sh_y,
                    list_w * 0.85,
                    0.0056,
                    safe_aspect,
                    [0.14, 0.14, 0.14, 0.96],
                );
                draw_text_fitted_centered(
                    top_out,
                    cat,
                    0.0,
                    cy,
                    list_w * 0.85,
                    0.0056,
                    safe_aspect,
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
            Row::Bind(idx) => {
                let def = &KEYBIND_DEFS[idx];
                let is_listening = listening_idx == Some(idx);
                let conflict = conflict_summary.has_conflict(idx);
                let is_def = cfg.is_default(idx);

                // F46: Highlight duplicate keybind rows & key button with crimson border/backing
                if conflict && !is_listening {
                    super::options::push_keybind_conflict_highlight(
                        bg_out,
                        bind_btn_x0,
                        y0,
                        bind_btn_x1,
                        y1,
                        px,
                        py,
                    );
                }

                // Action name (left-aligned crisp white, or warm red on conflict)
                let label_max_w = (bind_btn_x0 - list_x0 - 8.0 * px).max(0.10);
                let label_col = if conflict {
                    [1.0, 0.62, 0.62, 1.0]
                } else {
                    [0.96, 0.96, 0.96, 1.0]
                };
                draw_text_fitted_left(
                    top_out,
                    def.label,
                    list_x0 + sh_x,
                    cy - sh_y,
                    label_max_w,
                    0.0052,
                    safe_aspect,
                    [0.14, 0.14, 0.14, 0.95],
                );
                draw_text_fitted_left(
                    top_out,
                    def.label,
                    list_x0,
                    cy,
                    label_max_w,
                    0.0052,
                    safe_aspect,
                    label_col,
                );

                // Key bind button (75x20 Vanilla 9-slice)
                let base_key = bind_name_display_zh(cfg.bind_of(idx));
                let key_label = if is_listening {
                    format!("> {base_key} <")
                } else if conflict {
                    format!("! {base_key}")
                } else {
                    base_key
                };
                let hov_bind = is_hov(bind_btn_x0, y0, bind_btn_x1, y1);
                super::push_vanilla_button_9slice(
                    theme,
                    bg_out,
                    tex_out,
                    top_out,
                    &mut hitboxes,
                    bind_btn_x0,
                    y0,
                    bind_btn_x1,
                    y1,
                    "",
                    ButtonStyle::Normal,
                    safe_aspect,
                    hov_bind || is_listening,
                    hud_sprites,
                    UiAction::KeyBindStartCapture(idx as u8),
                );
                let key_col = if is_listening {
                    [1.0, 1.0, 0.33, 1.0]
                } else if conflict {
                    super::options::KEYBIND_CONFLICT_TEXT_COLOR
                } else if cfg.bind_of(idx).is_none() {
                    [0.65, 0.65, 0.65, 1.0]
                } else if hov_bind {
                    [1.0, 1.0, 0.63, 1.0]
                } else {
                    [0.95, 0.95, 0.95, 1.0]
                };
                let kcx = (bind_btn_x0 + bind_btn_x1) * 0.5;
                let k_max_w = (bind_btn_x1 - bind_btn_x0) * 0.88;
                draw_text_fitted_centered(
                    top_out,
                    &key_label,
                    kcx + sh_x,
                    cy - sh_y,
                    k_max_w,
                    0.0052,
                    safe_aspect,
                    [0.14, 0.14, 0.14, 0.95],
                );
                draw_text_fitted_centered(
                    top_out,
                    &key_label,
                    kcx,
                    cy,
                    k_max_w,
                    0.0052,
                    safe_aspect,
                    key_col,
                );

                // Per-row Reset button (50x20 Vanilla 9-slice, Disabled when already default)
                let hov_rst = is_hov(reset_btn_x0, y0, reset_btn_x1, y1);
                super::push_vanilla_button_9slice(
                    theme,
                    bg_out,
                    tex_out,
                    top_out,
                    &mut hitboxes,
                    reset_btn_x0,
                    y0,
                    reset_btn_x1,
                    y1,
                    "重置",
                    if is_def {
                        ButtonStyle::Disabled
                    } else {
                        ButtonStyle::Normal
                    },
                    safe_aspect,
                    hov_rst && !is_def,
                    hud_sprites,
                    if is_def {
                        UiAction::Noop
                    } else {
                        UiAction::KeyBindResetOne(idx as u8)
                    },
                );
            }
        }
        y_top -= row_step;
    }

    // Authentic 1:1 Vanilla 6px vertical scrollbar right beside the list
    let sb_x0 = list_x1 + 8.0 * px;
    let sb_x1 = sb_x0 + 6.0 * px;
    let sb_y0 = footer_y + 2.0 * py;
    let sb_y1 = header_y - 2.0 * py;
    let visible_frac = (visible_rows as f32 / rows.len().max(1) as f32).clamp(0.15, 0.90);
    let scroll_frac = if max_scroll == 0 {
        0.0
    } else {
        start as f32 / max_scroll as f32
    };
    super::push_vanilla_scrollbar(
        bg_out,
        tex_out,
        sb_x0,
        sb_y0,
        sb_y1,
        scroll_frac,
        visible_frac,
        gp,
        safe_aspect,
        hud_sprites,
    );

    // Make the scrollbar track directly clickable (upper half scrolls up, lower half scrolls down)
    let sb_mid = (sb_y0 + sb_y1) * 0.5;
    hitboxes.push(UiHitbox {
        x0: sb_x0 - 2.0 * px,
        y0: sb_mid,
        x1: sb_x1 + 2.0 * px,
        y1: sb_y1,
        action: UiAction::KeyBindScroll(-3),
    });
    hitboxes.push(UiHitbox {
        x0: sb_x0 - 2.0 * px,
        y0: sb_y0,
        x1: sb_x1 + 2.0 * px,
        y1: sb_mid,
        action: UiAction::KeyBindScroll(3),
    });

    // F46: Footer with "恢复默认" (highlights when conflicts exist) | "完成"
    super::options::push_keybind_reset_defaults_footer(
        theme,
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        cfg,
        &conflict_summary,
        px,
        py,
        safe_aspect,
        hud_sprites,
        cursor_ndc,
    );

    hitboxes
}
