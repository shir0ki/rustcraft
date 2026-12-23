//! Vanilla Java Edition 1.12 -> 26.4.1 Options Sub-Screens & Functional Workstations:
//! - Skin Customization, Chat Settings, Accessibility Settings, Resource Packs,
//!   Online / Telemetry Options, Credits & Attribution, Open to LAN
//! - Workstations: Anvil, Enchanting Table, Stonecutter, Loom, Grindstone,
//!   Cartography Table, Beacon, and 1.21 Crafter (with toggleable disabled slots).

use crate::i18n;
use crate::inventory::HudSpriteTiles;
use crate::renderer::{HudTexVertex, HudVertex};
use crate::settings::SodiumVideoSettings;
use crate::ui::font::{draw_text_fitted_centered, draw_text_fitted_left, push_rect};
use crate::ui::theme::{
    ButtonStyle, UiTheme, VANILLA_GUI_PX, push_mc_26_3_menu_backdrop, push_mc_panel_9slice,
    push_mc_slot_18px,
};
use crate::ui::{ScreenState, UiAction, UiHitbox};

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
    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;
    let mut hitboxes = Vec::with_capacity(items.len() + 2);
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    push_mc_26_3_menu_backdrop(bg_out, 0.72, -0.68, gp);
    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    draw_text_fitted_centered(top_out, title, sh_x, 0.86 - sh_y, 1.20, 0.0068, safe_aspect, [0.14, 0.14, 0.14, 0.96]);
    draw_text_fitted_centered(top_out, title, 0.0, 0.86, 1.20, 0.0068, safe_aspect, [1.0, 1.0, 1.0, 1.0]);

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
            theme, bg_out, tex_out, top_out, &mut hitboxes,
            x0, y0, x1, y0 + bh, label, ButtonStyle::Normal, safe_aspect,
            is_hov(x0, y0, x1, y0 + bh), hud_sprites, act.clone(),
        );
    }

    let done_w = 200.0 * px;
    let done_y0 = -0.88;
    super::push_vanilla_button_9slice(
        theme, bg_out, tex_out, top_out, &mut hitboxes,
        -done_w * 0.5, done_y0, done_w * 0.5, done_y0 + 20.0 * py,
        &i18n::t("gui.done"), ButtonStyle::Normal, safe_aspect,
        is_hov(-done_w * 0.5, done_y0, done_w * 0.5, done_y0 + 20.0 * py),
        hud_sprites, UiAction::BackScreen,
    );
    hitboxes
}

#[allow(clippy::too_many_arguments)]
pub fn append_skin_customization_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &SodiumVideoSettings,
    main_hand_left: bool,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let on_off = |bit: u8| if (cfg.skin_layers_mask & (1 << bit)) != 0 { "开" } else { "关" };
    let items = vec![
        (format!("披风 (Cape): {}", on_off(0)), UiAction::SodiumClickOption(92)),
        (format!("外套 (Jacket): {}", on_off(1)), UiAction::SodiumClickOption(93)),
        (format!("左袖 (Left Sleeve): {}", on_off(2)), UiAction::SodiumClickOption(94)),
        (format!("右袖 (Right Sleeve): {}", on_off(3)), UiAction::SodiumClickOption(95)),
        (format!("左裤腿 (Left Pants): {}", on_off(4)), UiAction::SodiumClickOption(96)),
        (format!("右裤腿 (Right Pants): {}", on_off(5)), UiAction::SodiumClickOption(97)),
        (format!("帽子 (Hat): {}", on_off(6)), UiAction::SodiumClickOption(98)),
        (
            format!("主手 (Main Hand): {}", if main_hand_left { "左手" } else { "右手" }),
            UiAction::ControlsClickOption(4),
        ),
    ];
    render_two_col_options_page(bg_out, tex_out, top_out, aspect, "皮肤自定义", &items, theme, hud_sprites, cursor_ndc)
}

#[allow(clippy::too_many_arguments)]
pub fn append_chat_settings_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &SodiumVideoSettings,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let vis = match cfg.chat_visibility {
        0 => "全部显示",
        1 => "仅限指令",
        _ => "隐藏",
    };
    let items = vec![
        (format!("聊天显示: {vis}"), UiAction::SodiumClickOption(100)),
        (format!("聊天颜色: {}", if cfg.chat_colors { "开" } else { "关" }), UiAction::SodiumClickOption(101)),
        (format!("网页链接: {}", if cfg.chat_web_links { "开" } else { "关" }), UiAction::SodiumClickOption(102)),
        (format!("聊天文字不透明度: {}%", cfg.chat_text_opacity), UiAction::SodiumClickOption(103)),
        (format!("文本背景不透明度: {}%", cfg.text_bg_opacity), UiAction::SodiumClickOption(83)),
        (format!("聊天行距: {}%", cfg.chat_line_spacing), UiAction::SodiumClickOption(104)),
        (format!("聊天延迟: {:.1}s", cfg.chat_delay_tenths as f32 / 10.0), UiAction::SodiumClickOption(84)),
        (format!("指令建议: {}", if cfg.command_suggestions { "开" } else { "关" }), UiAction::SodiumClickOption(105)),
        (format!("精简调试信息: {}", if cfg.reduced_debug_info { "开" } else { "关" }), UiAction::SodiumClickOption(106)),
        (format!("背景作用域: {}", if cfg.text_bg_everywhere { "全局" } else { "仅聊天" }), UiAction::SodiumClickOption(107)),
    ];
    render_two_col_options_page(bg_out, tex_out, top_out, aspect, "聊天设置", &items, theme, hud_sprites, cursor_ndc)
}

#[allow(clippy::too_many_arguments)]
pub fn append_accessibility_settings_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &SodiumVideoSettings,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let nar = match cfg.narrator_mode {
        0 => "关",
        1 => "全部",
        2 => "仅聊天",
        _ => "仅系统",
    };
    let items = vec![
        (format!("旁白 (Narrator): {nar}"), UiAction::SodiumClickOption(86)),
        (format!("高对比度界面: {}", if cfg.high_contrast { "开" } else { "关" }), UiAction::SodiumClickOption(82)),
        (format!("菜单背景模糊: {}/10", cfg.menu_blur), UiAction::SodiumClickOption(77)),
        (format!("通知显示时长: {:.1}x", cfg.notification_time as f32 / 10.0), UiAction::SodiumClickOption(81)),
        (format!("画面扭曲效果: {}%", cfg.distortion_effects), UiAction::SodiumClickOption(108)),
        (format!("视场角效果 (FOV): {}%", cfg.fov_effects_scale), UiAction::SodiumClickOption(109)),
        (format!("黑暗脉动强度: {}%", cfg.darkness_pulsing), UiAction::SodiumClickOption(110)),
        (format!("受伤视角倾斜: {}%", cfg.damage_tilt), UiAction::SodiumClickOption(78)),
        (format!("附魔闪光速度: {}%", cfg.glint_speed), UiAction::SodiumClickOption(79)),
        (format!("附魔闪光强度: {}%", cfg.glint_strength), UiAction::SodiumClickOption(80)),
        (format!("隐藏天空闪光: {}", if cfg.hide_sky_flashes { "开" } else { "关" }), UiAction::SodiumClickOption(75)),
        (format!("单色加载徽标: {}", if cfg.monochrome_logo { "开" } else { "关" }), UiAction::SodiumClickOption(111)),
        (format!("隐藏标题标语: {}", if cfg.hide_splash_texts { "开" } else { "关" }), UiAction::SodiumClickOption(112)),
        (format!("矿车视角跟随: {}", if cfg.rotate_with_minecart { "开" } else { "关" }), UiAction::SodiumClickOption(113)),
    ];
    render_two_col_options_page(bg_out, tex_out, top_out, aspect, "辅助功能设置", &items, theme, hud_sprites, cursor_ndc)
}

#[allow(clippy::too_many_arguments)]
pub fn append_resource_packs_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;
    let mut hitboxes = Vec::new();
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    push_mc_26_3_menu_backdrop(bg_out, 0.72, -0.68, gp);
    draw_text_fitted_centered(top_out, "选择资源包 (Vanilla 26.4.1)", 0.0, 0.86, 1.30, 0.0068, safe_aspect, [1.0, 1.0, 1.0, 1.0]);

    // Left (Available) & Right (Selected) columns
    let col_w = 152.0 * px;
    let lx0 = -col_w - 8.0 * px;
    let rx0 = 8.0 * px;
    push_rect(bg_out, lx0, -0.58, lx0 + col_w, 0.62, [0.05, 0.05, 0.06, 0.78]);
    push_rect(bg_out, rx0, -0.58, rx0 + col_w, 0.62, [0.05, 0.05, 0.06, 0.78]);
    draw_text_fitted_centered(top_out, "可用资源包", lx0 + col_w * 0.5, 0.56, col_w, 0.0052, safe_aspect, [0.85, 0.85, 0.85, 1.0]);
    draw_text_fitted_centered(top_out, "已选资源包", rx0 + col_w * 0.5, 0.56, col_w, 0.0052, safe_aspect, [0.85, 0.85, 0.85, 1.0]);

    // Default Vanilla pack entry in Selected column
    push_rect(bg_out, rx0 + 4.0 * px, 0.30, rx0 + col_w - 4.0 * px, 0.48, [0.16, 0.24, 0.16, 0.90]);
    draw_text_fitted_left(top_out, "Default (Minecraft 26.4.1)", rx0 + 10.0 * px, 0.42, col_w - 16.0 * px, 0.0048, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
    draw_text_fitted_left(top_out, "官方默认纹理与方块/物品模型", rx0 + 10.0 * px, 0.35, col_w - 16.0 * px, 0.0040, safe_aspect, [0.72, 0.86, 0.72, 1.0]);

    // Programmer Art / High Contrast built-in packs in Available column
    push_rect(bg_out, lx0 + 4.0 * px, 0.30, lx0 + col_w - 4.0 * px, 0.48, [0.14, 0.14, 0.17, 0.86]);
    draw_text_fitted_left(top_out, "High Contrast (内置高对比度)", lx0 + 10.0 * px, 0.42, col_w - 16.0 * px, 0.0048, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
    draw_text_fitted_left(top_out, "1.19.4+ 官方高对比度 UI 主题", lx0 + 10.0 * px, 0.35, col_w - 16.0 * px, 0.0040, safe_aspect, [0.75, 0.75, 0.82, 1.0]);

    let done_w = 200.0 * px;
    let done_y0 = -0.88;
    super::push_vanilla_button_9slice(
        theme, bg_out, tex_out, top_out, &mut hitboxes,
        -done_w * 0.5, done_y0, done_w * 0.5, done_y0 + 20.0 * py,
        &i18n::t("gui.done"), ButtonStyle::Normal, safe_aspect,
        is_hov(-done_w * 0.5, done_y0, done_w * 0.5, done_y0 + 20.0 * py),
        hud_sprites, UiAction::BackScreen,
    );
    hitboxes
}

#[allow(clippy::too_many_arguments)]
pub fn append_online_telemetry_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &SodiumVideoSettings,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let diff = match cfg.difficulty {
        0 => "和平",
        1 => "简单",
        2 => "普通",
        _ => "困难",
    };
    let atk = match cfg.attack_indicator {
        0 => "关",
        1 => "准星",
        _ => "快捷栏",
    };
    let fps_idle = match cfg.reduce_fps_afk {
        0 => "关",
        1 => "最小化",
        _ => "挂机 (AFK)",
    };
    let items = vec![
        (format!("游戏难度: {diff}"), UiAction::SodiumClickOption(87)),
        (format!("锁定难度: {}", if cfg.difficulty_locked { "已锁定" } else { "未锁定" }), UiAction::SodiumClickOption(88)),
        (format!("攻击指示器 (1.9): {atk}"), UiAction::SodiumClickOption(89)),
        (format!("挂机降帧 (1.21.2): {fps_idle}"), UiAction::SodiumClickOption(90)),
        (format!("独占全屏 (26.3): {}", if cfg.exclusive_fullscreen { "开" } else { "关" }), UiAction::SodiumClickOption(91)),
        (format!("管理员物品栏 (1.19.3): {}", if cfg.operator_items_tab { "开" } else { "关" }), UiAction::SodiumClickOption(114)),
        (format!("名牌可视距离 (26.2): {} 格", cfg.name_tag_distance), UiAction::SodiumClickOption(85)),
        ("遥测数据: 仅基础本地诊断 (离线)".to_string(), UiAction::Noop),
    ];
    render_two_col_options_page(bg_out, tex_out, top_out, aspect, "在线、难度与遥测选项", &items, theme, hud_sprites, cursor_ndc)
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
        ("RustCraft 26.4.1 — Pure Rust + wgpu".to_string(), UiAction::Noop),
        ("Protocol 779 (Java Edition 1.0 -> 26.4.1)".to_string(), UiAction::Noop),
        ("开源许可: MIT / Apache-2.0".to_string(), UiAction::Noop),
        ("官方资产由用户本地游戏目录动态加载".to_string(), UiAction::Noop),
    ];
    render_two_col_options_page(bg_out, tex_out, top_out, aspect, "鸣谢与归属 (Credits & Attribution)", &items, theme, hud_sprites, cursor_ndc)
}

#[allow(clippy::too_many_arguments)]
pub fn append_open_to_lan_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    cfg: &SodiumVideoSettings,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let items = vec![
        ("其他玩家的游戏模式: 生存 / 创造".to_string(), UiAction::ToggleGamemode),
        (format!("允许作弊指令: {}", if cfg.operator_items_tab { "开" } else { "关" }), UiAction::SodiumClickOption(114)),
        ("局域网端口: 25565 (自动分配)".to_string(), UiAction::Noop),
        ("开启局域网世界 (返回游戏)".to_string(), UiAction::ResumeGame),
    ];
    render_two_col_options_page(bg_out, tex_out, top_out, aspect, "对局域网开放 (Open to LAN)", &items, theme, hud_sprites, cursor_ndc)
}

/// Vanilla 176x166 Workstation GUI for the 8 remaining functional blocks:
/// Anvil, Enchanting Table, Stonecutter, Loom, Grindstone, Cartography Table, Beacon, and 1.21 Crafter.
#[allow(clippy::too_many_arguments)]
pub fn append_extra_station_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    screen: ScreenState,
    crafter_disabled_mask: u16,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;
    let mut hitboxes = Vec::with_capacity(24);
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.62]);
    let pw = 176.0 * px;
    let ph = 152.0 * py;
    let x0 = -pw * 0.5;
    let x1 = pw * 0.5;
    let y0 = -ph * 0.5;
    let y1 = ph * 0.5;
    push_mc_panel_9slice(bg_out, x0, y0, x1, y1, gp, safe_aspect);

    let (title, subtitle, slots): (&str, &str, usize) = match screen {
        ScreenState::Anvil => ("铁砧 (修复与命名)", "输入槽 + 材料槽 -> 输出槽 | 经验消耗: 1 级", 3),
        ScreenState::EnchantingTable => ("附魔台 (Enchanting)", "Lv.1 锋利 I | Lv.2 效率 II | Lv.3 耐久 III", 2),
        ScreenState::Stonecutter => ("切石机 (Stonecutter)", "楼梯 / 台阶 / 墙 / 雕纹石砖 1:1 切分", 2),
        ScreenState::Loom => ("织布机 (Loom)", "旗帜 + 染料 + 图案模板 -> 自定义旗帜", 3),
        ScreenState::Grindstone => ("砂轮 (修复与祛魔)", "合并耐久或移除非诅咒附魔并返还经验", 3),
        ScreenState::CartographyTable => ("制图台 (Cartography)", "地图缩放 / 复制 / 玻璃板锁定", 3),
        ScreenState::Beacon => ("信标 (Beacon)", "主效果: 迅捷 / 急迫 / 抗性 / 跳跃 / 力量", 1),
        ScreenState::Crafter => ("合成器 (1.21 Crafter)", "3x3 自动红石合成网格 (点击槽位可禁用/启用)", 9),
        _ => ("工作台", "", 1),
    };

    let heading = [0.25, 0.25, 0.25, 1.0];
    draw_text_fitted_left(top_out, title, x0 + 8.0 * px, y1 - 12.0 * py, pw - 16.0 * px, 0.0054, safe_aspect, heading);
    draw_text_fitted_left(top_out, subtitle, x0 + 8.0 * px, y1 - 26.0 * py, pw - 16.0 * px, 0.0042, safe_aspect, [0.32, 0.32, 0.36, 1.0]);

    // Draw station slots & interactive Vanilla action buttons
    let slot_w = 18.0 * px;
    let slot_h = 18.0 * py;
    if slots == 9 {
        // 1.21 Crafter 3x3 interactive toggleable grid
        for r in 0..3 {
            for c in 0..3 {
                let idx = r * 3 + c;
                let disabled = (crafter_disabled_mask & (1u16 << idx)) != 0;
                let sx0 = x0 + (24.0 + c as f32 * 18.0) * px;
                let sy1 = y1 - (38.0 + r as f32 * 18.0) * py;
                let sy0 = sy1 - slot_h;
                push_mc_slot_18px(bg_out, sx0, sy0, sx0 + slot_w, sy1, gp, safe_aspect, false);
                if disabled {
                    push_rect(top_out, sx0 + 2.0 * px, sy0 + 2.0 * py, sx0 + slot_w - 2.0 * px, sy1 - 2.0 * py, [0.55, 0.14, 0.14, 0.72]);
                    draw_text_fitted_left(top_out, "X", sx0 + 5.5 * px, (sy0 + sy1) * 0.5, 10.0 * px, 0.0042, safe_aspect, [1.0, 0.85, 0.85, 1.0]);
                }
                hitboxes.push(UiHitbox {
                    x0: sx0, y0: sy0, x1: sx0 + slot_w, y1: sy1,
                    action: UiAction::StationAction(50 + idx as u8),
                });
            }
        }
        // Output slot + Pulse Craft button
        let ox0 = x0 + 116.0 * px;
        let oy1 = y1 - 56.0 * py;
        push_mc_slot_18px(bg_out, ox0, oy1 - slot_h, ox0 + slot_w, oy1, gp, safe_aspect, true);
        super::push_vanilla_button_9slice(
            theme, bg_out, tex_out, top_out, &mut hitboxes,
            x0 + 96.0 * px, y0 + 40.0 * py, x1 - 12.0 * px, y0 + 58.0 * py,
            "脉冲合成", ButtonStyle::Primary, safe_aspect,
            is_hov(x0 + 96.0 * px, y0 + 40.0 * py, x1 - 12.0 * px, y0 + 58.0 * py),
            hud_sprites, UiAction::StationAction(59),
        );
    } else {
        for i in 0..slots {
            let sx0 = x0 + (26.0 + i as f32 * 44.0) * px;
            let sy1 = y1 - 46.0 * py;
            push_mc_slot_18px(bg_out, sx0, sy1 - slot_h, sx0 + slot_w, sy1, gp, safe_aspect, i + 1 == slots);
        }
        // Station-specific interactive action buttons
        let actions: &[(&str, u8)] = match screen {
            ScreenState::Anvil => &[("修复手持工具 (-1 级经验)", 1)],
            ScreenState::EnchantingTable => &[("Lv.1 锋利", 10), ("Lv.2 效率", 11), ("Lv.3 耐久", 12)],
            ScreenState::Stonecutter => &[("石砖", 20), ("圆石台阶", 21), ("圆石墙", 22)],
            ScreenState::Loom => &[("斜条纹旗帜", 30), ("十字旗帜", 31), ("边框旗帜", 32)],
            ScreenState::Grindstone => &[("祛魔并返还经验", 2)],
            ScreenState::CartographyTable => &[("扩展地图", 35), ("复制地图", 36)],
            ScreenState::Beacon => &[("迅捷", 40), ("急迫", 41), ("生命恢复", 42), ("跳跃提升", 43)],
            _ => &[],
        };
        if !actions.is_empty() {
            let count = actions.len() as f32;
            let gap = 4.0 * px;
            let total_w = pw - 20.0 * px;
            let abw = (total_w - gap * (count - 1.0)) / count;
            let aby0 = y0 + 42.0 * py;
            let aby1 = aby0 + 20.0 * py;
            for (idx, (lbl, act_id)) in actions.iter().enumerate() {
                let ax0 = x0 + 10.0 * px + idx as f32 * (abw + gap);
                let ax1 = ax0 + abw;
                super::push_vanilla_button_9slice(
                    theme, bg_out, tex_out, top_out, &mut hitboxes,
                    ax0, aby0, ax1, aby1,
                    lbl, ButtonStyle::Normal, safe_aspect,
                    is_hov(ax0, aby0, ax1, aby1),
                    hud_sprites, UiAction::StationAction(*act_id),
                );
            }
        }
    }

    // Close button at bottom of panel
    let bw = 120.0 * px;
    let bh = 20.0 * py;
    let by0 = y0 + 12.0 * py;
    super::push_vanilla_button_9slice(
        theme, bg_out, tex_out, top_out, &mut hitboxes,
        -bw * 0.5, by0, bw * 0.5, by0 + bh,
        &i18n::t("gui.done"), ButtonStyle::Normal, safe_aspect,
        is_hov(-bw * 0.5, by0, bw * 0.5, by0 + bh),
        hud_sprites, UiAction::ResumeGame,
    );
    hitboxes
}

/// Official Minecraft Realms & Microsoft OAuth2 Login Screen (wired to `rc-auth` contracts).
#[allow(clippy::too_many_arguments)]
pub fn append_realms_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    modals: &crate::ui::vanilla_modals::VanillaModalState,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(16);
    let gp = VANILLA_GUI_PX;
    push_mc_26_3_menu_backdrop(bg_out, 0.76, -0.70, gp);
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
        format!("已登录正版账号: {}", modals.realms_session.username)
    } else {
        format!("当前离线会话: {} (未认证 Realms)", modals.realms_session.username)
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
        let prompt = format!("浏览器打开 {uri} 并输入设备码: {code}");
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

    // Realms list rows (up to 4 visible)
    let row_w = 240.0 * px;
    let row_h = 22.0 * py;
    if modals.realms_list.is_empty() {
        draw_text_fitted_centered(
            top_out,
            "暂无可用 Realm，请先登录 Microsoft 账号并刷新列表",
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

    // Action row: Microsoft Login + Refresh Realms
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
        "登录 Microsoft 正版账号",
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
        "刷新 Realms 列表",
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

    // Done / Back button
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
