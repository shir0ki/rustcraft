//! Minimal dark `egui` Video Settings page (F08 / v88).
//!
//! Layout:
//! - Left 160px navigation sidebar
//! - Right `ScrollArea` with grouped rounded cards + live search box
//! - Draggable sliders, rounded pill toggle switches, and hover tooltips

use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Vec2};

use crate::settings::VideoSettings;
use crate::ui::modern_ui::{ACCENT_EMERALD, BG_PRIMARY, BG_SURFACE, BORDER_SUBTLE};

pub const SIDEBAR_WIDTH_PX: f32 = 160.0;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum VideoSettingsTab {
    General,
    Quality,
    Performance,
    Animations,
    Advanced,
    Shaders,
    Assets,
}

impl VideoSettingsTab {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Quality,
        Self::Performance,
        Self::Animations,
        Self::Advanced,
        Self::Shaders,
        Self::Assets,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "常规",
            Self::Quality => "画质",
            Self::Performance => "性能",
            Self::Animations => "动画",
            Self::Advanced => "高级",
            Self::Shaders => "光影",
            Self::Assets => "资源源",
        }
    }
}

/// Action emitted by the modern `egui` shader panel (F09 / v89 + Track D1).
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderUiAction {
    None,
    SelectPack(usize),
    ReloadPacks,
    ClearFallbackNotice,
    SetOption {
        pack_id: String,
        key: String,
        value: rc_data::shader_pack_meta::ShaderOptionValue,
    },
}

/// Action emitted by the "资源源与镜像配置" tab in modern video settings (Track D1).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssetSourceUiAction {
    None,
    ApplyMirror { mirror_url: String },
    ApplyCustomPath { path: String },
}

/// Granular change flags so non-VSync video settings trigger their respective runtime updates.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VideoChangeFlags {
    pub vsync_changed: bool,
    pub gui_scale_changed: bool,
    pub render_distance_changed: bool,
    pub mipmap_changed: bool,
}

/// Render shader pack list, compatibility preflight badges (`compat_reports`),
/// fallback banner (`last_fallback_summary`), and active pack dynamic option overview.
pub fn show_modern_shader_panel(
    ui: &mut egui::Ui,
    shaders: &mut crate::shaders::ShaderRegistry,
) -> ShaderUiAction {
    let mut action = ShaderUiAction::None;

    if let Some(summary) = shaders.last_fallback_summary() {
        Frame::NONE
            .fill(egui::Color32::from_rgb(0x3A, 0x26, 0x18))
            .stroke(Stroke::new(
                1.0_f32,
                egui::Color32::from_rgb(0xE0, 0x91, 0x45),
            ))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(summary).color(egui::Color32::from_rgb(0xFF, 0xD2, 0xA6)),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("关闭").clicked() {
                            action = ShaderUiAction::ClearFallbackNotice;
                        }
                    });
                });
            });
        ui.add_space(8.0);
    }

    group_card(ui, "光影包列表与兼容预检", |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("共 {} 个光影包", shaders.packs().len())).size(12.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("重载光影包").clicked() {
                    action = ShaderUiAction::ReloadPacks;
                }
            });
        });
        ui.add_space(6.0);

        let reports = shaders.compat_reports();
        let active_idx = shaders.active_idx();
        for (idx, pack) in shaders.packs().iter().enumerate() {
            let report = reports.iter().find(|r| r.pack_id == pack.id());
            let (badge_text, badge_color, tip) = match report {
                Some(r) => {
                    let (lbl, col) = match r.status {
                        rc_shader_compat::ShaderCompatStatus::Compatible => {
                            ("兼容", ACCENT_EMERALD)
                        }
                        rc_shader_compat::ShaderCompatStatus::Degraded => {
                            ("降级", egui::Color32::from_rgb(0xE0, 0xA5, 0x45))
                        }
                        rc_shader_compat::ShaderCompatStatus::Unsupported => {
                            ("不支持", egui::Color32::from_rgb(0xE0, 0x5A, 0x5A))
                        }
                    };
                    let tip = format!(
                        "{}\nPass 数: {} | 降级特性: {} | 问题数: {}",
                        pack.description(),
                        r.passes_detected,
                        if r.degraded_features.is_empty() {
                            "无".to_owned()
                        } else {
                            r.degraded_features.join(", ")
                        },
                        r.issues.len()
                    );
                    (lbl, col, tip)
                }
                None => ("内置", ACCENT_EMERALD, pack.description().to_owned()),
            };

            let selected = idx == active_idx;
            let row = ui.horizontal(|ui| {
                if ui
                    .selectable_label(selected, RichText::new(pack.display_name()).strong())
                    .clicked()
                {
                    action = ShaderUiAction::SelectPack(idx);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(badge_text).size(11.5).color(badge_color));
                });
            });
            row.response.on_hover_text(tip);
        }
    });

    let active_pack_id = shaders.active().id().to_owned();
    let active_meta = shaders.active().meta().clone();
    let current_vals = shaders
        .pack_options(&active_pack_id)
        .cloned()
        .unwrap_or_default();
    group_card(ui, "当前光影动态选项", |ui| {
        if active_meta.options.is_empty() {
            ui.label(
                RichText::new("当前光影包未声明可调选项。")
                    .size(12.0)
                    .color(egui::Color32::from_rgb(0x8E, 0x97, 0xA8)),
            );
        } else {
            use rc_data::shader_pack_meta::{ShaderOptionKind, ShaderOptionValue};
            for opt in &active_meta.options {
                let resolved = current_vals.resolve_sanitized(opt);
                let row = ui.horizontal(|ui| {
                    ui.label(RichText::new(&opt.label).size(12.5));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &opt.kind {
                        ShaderOptionKind::Toggle { .. } => {
                            let mut val = matches!(resolved, ShaderOptionValue::Bool(true));
                            if rounded_toggle(ui, &mut val).changed() {
                                let new_val = ShaderOptionValue::Bool(val);
                                shaders.set_pack_option(
                                    &active_pack_id,
                                    &opt.name,
                                    new_val.clone(),
                                );
                                action = ShaderUiAction::SetOption {
                                    pack_id: active_pack_id.clone(),
                                    key: opt.name.clone(),
                                    value: new_val,
                                };
                            }
                        }
                        ShaderOptionKind::IntRange { min, max, step, .. } => {
                            let mut val = match resolved {
                                ShaderOptionValue::Int(v) => v,
                                _ => *min,
                            };
                            let (lo, hi) = if min <= max {
                                (*min, *max)
                            } else {
                                (*max, *min)
                            };
                            let step_f = (*step).max(1) as f64;
                            if ui
                                .add(egui::Slider::new(&mut val, lo..=hi).step_by(step_f))
                                .changed()
                            {
                                let new_val = ShaderOptionValue::Int(val);
                                shaders.set_pack_option(
                                    &active_pack_id,
                                    &opt.name,
                                    new_val.clone(),
                                );
                                action = ShaderUiAction::SetOption {
                                    pack_id: active_pack_id.clone(),
                                    key: opt.name.clone(),
                                    value: new_val,
                                };
                            }
                        }
                        ShaderOptionKind::FloatRange { min, max, step, .. } => {
                            let mut val = match resolved {
                                ShaderOptionValue::Float(v) => v,
                                _ => *min,
                            };
                            let (lo, hi) = if min <= max {
                                (*min, *max)
                            } else {
                                (*max, *min)
                            };
                            let mut slider = egui::Slider::new(&mut val, lo..=hi);
                            if step.is_finite() && *step > 0.0 {
                                slider = slider.step_by(*step as f64);
                            }
                            if ui.add(slider).changed() {
                                let new_val = ShaderOptionValue::Float(val);
                                shaders.set_pack_option(
                                    &active_pack_id,
                                    &opt.name,
                                    new_val.clone(),
                                );
                                action = ShaderUiAction::SetOption {
                                    pack_id: active_pack_id.clone(),
                                    key: opt.name.clone(),
                                    value: new_val,
                                };
                            }
                        }
                        ShaderOptionKind::Enum { choices, .. } => {
                            let mut selected = match resolved {
                                ShaderOptionValue::Enum(s) => s,
                                _ => choices.first().cloned().unwrap_or_default(),
                            };
                            let before = selected.clone();
                            egui::ComboBox::from_id_salt((&active_pack_id, &opt.name))
                                .selected_text(&selected)
                                .show_ui(ui, |ui| {
                                    for choice in choices {
                                        ui.selectable_value(&mut selected, choice.clone(), choice);
                                    }
                                });
                            if selected != before {
                                let new_val = ShaderOptionValue::Enum(selected);
                                shaders.set_pack_option(
                                    &active_pack_id,
                                    &opt.name,
                                    new_val.clone(),
                                );
                                action = ShaderUiAction::SetOption {
                                    pack_id: active_pack_id.clone(),
                                    key: opt.name.clone(),
                                    value: new_val,
                                };
                            }
                        }
                    });
                });
                row.response
                    .on_hover_text(format!("{} ({:?})", opt.name, opt.kind));
            }
        }
    });

    action
}

#[derive(Clone, Debug)]
pub struct ModernVideoState {
    pub active_tab: VideoSettingsTab,
    pub search_query: String,
    pub mirror_url: String,
    pub custom_asset_path: String,
    pub asset_status: String,
}

impl Default for ModernVideoState {
    fn default() -> Self {
        Self {
            active_tab: VideoSettingsTab::General,
            search_query: String::new(),
            mirror_url: crate::assets::source::asset_mirror_base().unwrap_or_default(),
            custom_asset_path: crate::assets::source::configured_custom_asset_source()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            asset_status: String::new(),
        }
    }
}

/// Draw a rounded pill toggle switch (`#4CC38A` when enabled).
fn rounded_toggle(ui: &mut egui::Ui, value: &mut bool) -> egui::Response {
    let desired_size = Vec2::new(38.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *value);
        let radius = rect.height() * 0.5;
        let bg = if *value {
            ACCENT_EMERALD
        } else {
            BORDER_SUBTLE
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius as u8), bg);
        let circle_x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        let center = egui::pos2(circle_x, rect.center().y);
        ui.painter().circle_filled(
            center,
            radius - 2.5,
            egui::Color32::from_rgb(0xF2, 0xF5, 0xFA),
        );
    }
    response
}

fn matches_search(query: &str, label: &str, tooltip: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    label.to_ascii_lowercase().contains(&q) || tooltip.to_ascii_lowercase().contains(&q)
}

fn setting_row_toggle(
    ui: &mut egui::Ui,
    query: &str,
    label: &str,
    tooltip: &str,
    value: &mut bool,
) -> bool {
    if !matches_search(query, label, tooltip) {
        return false;
    }
    let mut changed = false;
    let resp = ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if rounded_toggle(ui, value).changed() {
                changed = true;
            }
        });
    });
    resp.response.on_hover_text(tooltip);
    changed
}

fn setting_row_slider_u8(
    ui: &mut egui::Ui,
    query: &str,
    label: &str,
    tooltip: &str,
    value: &mut u8,
    range: std::ops::RangeInclusive<u8>,
    suffix: &str,
) -> bool {
    if !matches_search(query, label, tooltip) {
        return false;
    }
    let mut changed = false;
    let resp = ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(egui::Slider::new(value, range).suffix(suffix))
                .changed()
            {
                changed = true;
            }
        });
    });
    resp.response.on_hover_text(tooltip);
    changed
}

fn setting_row_slider_u16(
    ui: &mut egui::Ui,
    query: &str,
    label: &str,
    tooltip: &str,
    value: &mut u16,
    range: std::ops::RangeInclusive<u16>,
    suffix: &str,
) -> bool {
    if !matches_search(query, label, tooltip) {
        return false;
    }
    let mut changed = false;
    let resp = ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(egui::Slider::new(value, range).suffix(suffix))
                .changed()
            {
                changed = true;
            }
        });
    });
    resp.response.on_hover_text(tooltip);
    changed
}

fn group_card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::NONE
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(13.5).strong());
            ui.add_space(6.0);
            add_contents(ui);
        });
    ui.add_space(10.0);
}

/// Outcome emitted per frame by the combined minimal-dark Video & Shaders `egui` screen.
#[derive(Clone, Debug, PartialEq)]
pub struct ModernVideoOutcome {
    pub settings_changed: bool,
    pub change_flags: VideoChangeFlags,
    pub shader_action: ShaderUiAction,
    pub asset_action: AssetSourceUiAction,
    pub close_requested: bool,
}

/// Render the minimal-dark Video Settings & Shaders page (including `Shaders` tab and Back button).
pub fn show_modern_video_and_shaders(
    ctx: &egui::Context,
    state: &mut ModernVideoState,
    video: &mut VideoSettings,
    shaders: &mut crate::shaders::ShaderRegistry,
) -> ModernVideoOutcome {
    let mut changed = false;
    let mut shader_action = ShaderUiAction::None;
    let mut asset_action = AssetSourceUiAction::None;
    let mut close_requested = false;
    let prev_vsync = video.vsync;
    let prev_gui_scale = video.gui_scale;
    let prev_render_distance = video.render_distance;
    let prev_mipmap_levels = video.mipmap_levels;

    egui::SidePanel::left("modern_video_nav")
        .exact_width(SIDEBAR_WIDTH_PX)
        .resizable(false)
        .frame(
            Frame::NONE
                .fill(BG_PRIMARY)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .inner_margin(Margin::same(12)),
        )
        .show(ctx, |ui| {
            ui.label(RichText::new("视频与光影").size(16.0).strong());
            ui.add_space(8.0);
            for tab in VideoSettingsTab::ALL {
                let selected = state.active_tab == tab;
                let btn = egui::Button::new(RichText::new(tab.label()).size(13.5))
                    .fill(if selected {
                        ACCENT_EMERALD.gamma_multiply(0.22)
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .stroke(if selected {
                        Stroke::new(1.0_f32, ACCENT_EMERALD)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(6));
                if ui.add_sized([ui.available_width(), 32.0], btn).clicked() {
                    state.active_tab = tab;
                }
            }

            ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                let done_btn = egui::Button::new(
                    RichText::new("完成并返回")
                        .size(13.5)
                        .strong()
                        .color(egui::Color32::from_rgb(0x0D, 0x1A, 0x14)),
                )
                .fill(ACCENT_EMERALD)
                .corner_radius(CornerRadius::same(6));
                if ui
                    .add_sized([ui.available_width(), 34.0], done_btn)
                    .clicked()
                {
                    close_requested = true;
                }
            });
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close_requested = true;
    }

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(BG_PRIMARY).inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [ui.available_width(), 30.0],
                    egui::TextEdit::singleline(&mut state.search_query).hint_text("搜索设置项..."),
                );
            });
            ui.add_space(12.0);

            let searching = !state.search_query.trim().is_empty();
            let q = state.search_query.clone();

            egui::ScrollArea::vertical().show(ui, |ui| {
                if state.active_tab == VideoSettingsTab::Shaders {
                    shader_action = show_modern_shader_panel(ui, shaders);
                }

                if searching || state.active_tab == VideoSettingsTab::General {
                    group_card(ui, "常规显示", |ui| {
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "渲染距离",
                            "控制可见区块半径（4–24 区块）。",
                            &mut video.render_distance,
                            4..=24,
                            " 区块",
                        );
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "模拟距离",
                            "控制实体与方块刻更新半径（5–16 区块）。",
                            &mut video.simulation_distance,
                            5..=16,
                            " 区块",
                        );
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "亮度",
                            "调整环境 Gamma 亮度（0–100%）。",
                            &mut video.brightness,
                            0..=100,
                            "%",
                        );
                        changed |= setting_row_slider_u16(
                            ui,
                            &q,
                            "最大帧率",
                            "260 表示无限制。",
                            &mut video.max_fps,
                            30..=260,
                            " FPS",
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "垂直同步 (VSync)",
                            "将帧率锁定至显示器刷新率以消除撕裂。",
                            &mut video.vsync,
                        );
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "界面缩放 (GUI Scale)",
                            "0 表示自动缩放，1–4 为固定整数倍缩放。",
                            &mut video.gui_scale,
                            0..=4,
                            "",
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "视场角效果",
                            "疾跑或使用速度药水时动态缩放 FOV。",
                            &mut video.fov_effects,
                        );
                    });
                }

                if searching || state.active_tab == VideoSettingsTab::Quality {
                    group_card(ui, "画质与纹理", |ui| {
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "平滑光照",
                            "启用顶点环境光遮蔽（AO）平滑过渡。",
                            &mut video.smooth_lighting,
                        );
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "Mipmap 级别",
                            "减少远处高频纹理闪烁（0–4）。",
                            &mut video.mipmap_levels,
                            0..=4,
                            "",
                        );
                    });
                }

                if searching || state.active_tab == VideoSettingsTab::Performance {
                    group_card(ui, "性能优化", |ui| {
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "延迟区块更新",
                            "将非紧急网格重建分散到后续帧以稳定帧时间。",
                            &mut video.defer_chunk_updates,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "方块面剔除",
                            "剔除相邻不透明方块之间的隐藏面。",
                            &mut video.use_block_face_culling,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "雾效遮挡剔除",
                            "跳过完全被雾遮蔽的远距离区块。",
                            &mut video.use_fog_occlusion,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "实体视锥剔除",
                            "跳过视野外或不可见的实体绘制。",
                            &mut video.use_entity_culling,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "仅更新可见动态贴图",
                            "减少水/岩浆等动态纹理每帧上传开销。",
                            &mut video.animate_only_visible_textures,
                        );
                    });
                }

                if searching || state.active_tab == VideoSettingsTab::Animations {
                    group_card(ui, "动画开关", |ui| {
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "总动画开关",
                            "控制所有动态方块与环境纹理动画。",
                            &mut video.anim_all,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "水面动画",
                            "启用流动与静止水面帧动画。",
                            &mut video.anim_water,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "传送门动画",
                            "启用下界传送门粒子纹理动画。",
                            &mut video.anim_portal,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "火焰动画",
                            "启用火焰与灵魂火动态纹理。",
                            &mut video.anim_fire,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "植被风吹摆动",
                            "启用树叶与草丛顶点微风摆动。",
                            &mut video.anim_foliage_wind,
                        );
                    });
                }

                if searching || state.active_tab == VideoSettingsTab::Advanced {
                    group_card(ui, "高级图形管线", |ui| {
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "CPU 预渲染帧上限",
                            "控制 CPU 领先 GPU 的最大队列深度（0–6）。",
                            &mut video.cpu_render_ahead_limit,
                            0..=6,
                            "",
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "直接内存访问",
                            "允许使用映射缓冲快速上传区块顶点数据。",
                            &mut video.allow_direct_memory_access,
                        );
                    });
                }
                if searching || state.active_tab == VideoSettingsTab::Assets {
                    group_card(ui, "资源源与镜像配置", |ui| {
                        ui.label(
                            RichText::new(
                                "配置在线资源下载镜像基地址（留空默认 Mojang 官方源）或只读复用本机启动器客户端 JAR。",
                            )
                            .size(12.0)
                            .color(egui::Color32::from_rgb(0x9A, 0xA3, 0xB5)),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("镜像源快捷切换：");
                            if ui.small_button("Mojang 官方源").clicked() {
                                state.mirror_url.clear();
                                state.asset_status = "已切换为 Mojang 官方源".to_owned();
                                asset_action = AssetSourceUiAction::ApplyMirror {
                                    mirror_url: String::new(),
                                };
                            }
                            if ui.small_button("BMCLAPI 镜像").clicked() {
                                state.mirror_url = "https://bmclapi2.bangbang93.com".to_owned();
                                state.asset_status = "已切换为 BMCLAPI 镜像".to_owned();
                                asset_action = AssetSourceUiAction::ApplyMirror {
                                    mirror_url: state.mirror_url.clone(),
                                };
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [(ui.available_width() - 96.0).max(120.0), 28.0],
                                egui::TextEdit::singleline(&mut state.mirror_url)
                                    .hint_text("留空使用官方源，或输入自定义镜像 URL"),
                            );
                            if ui.add_sized([88.0, 28.0], egui::Button::new("保存镜像")).clicked() {
                                let url = state.mirror_url.trim().to_owned();
                                state.asset_status = if url.is_empty() {
                                    "已保存为 Mojang 官方源".to_owned()
                                } else {
                                    format!("已保存镜像：{url}")
                                };
                                asset_action = AssetSourceUiAction::ApplyMirror { mirror_url: url };
                            }
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [(ui.available_width() - 96.0).max(120.0), 28.0],
                                egui::TextEdit::singleline(&mut state.custom_asset_path)
                                    .hint_text("本地 .minecraft / 启动器目录 / client.jar 路径"),
                            );
                            if ui.add_sized([88.0, 28.0], egui::Button::new("应用路径")).clicked() {
                                let p = state.custom_asset_path.trim().to_owned();
                                asset_action = AssetSourceUiAction::ApplyCustomPath { path: p };
                            }
                        });
                        if !state.asset_status.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&state.asset_status)
                                    .size(11.5)
                                    .color(ACCENT_EMERALD),
                            );
                        }
                    });
                }
            });
        });

    let change_flags = VideoChangeFlags {
        vsync_changed: video.vsync != prev_vsync,
        gui_scale_changed: video.gui_scale != prev_gui_scale,
        render_distance_changed: video.render_distance != prev_render_distance,
        mipmap_changed: video.mipmap_levels != prev_mipmap_levels,
    };

    ModernVideoOutcome {
        settings_changed: changed,
        change_flags,
        shader_action,
        asset_action,
        close_requested,
    }
}

/// Render the minimal-dark Video Settings page.
/// Returns `true` if any setting value was modified this frame.
#[allow(dead_code)]
pub fn show_modern_video_settings(
    ctx: &egui::Context,
    state: &mut ModernVideoState,
    video: &mut VideoSettings,
) -> bool {
    let mut changed = false;

    egui::SidePanel::left("modern_video_nav")
        .exact_width(SIDEBAR_WIDTH_PX)
        .resizable(false)
        .frame(
            Frame::NONE
                .fill(BG_PRIMARY)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .inner_margin(Margin::same(12)),
        )
        .show(ctx, |ui| {
            ui.label(RichText::new("视频设置").size(16.0).strong());
            ui.add_space(8.0);
            for tab in VideoSettingsTab::ALL {
                let selected = state.active_tab == tab;
                let btn = egui::Button::new(RichText::new(tab.label()).size(13.5))
                    .fill(if selected {
                        ACCENT_EMERALD.gamma_multiply(0.22)
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .stroke(if selected {
                        Stroke::new(1.0_f32, ACCENT_EMERALD)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(6));
                if ui.add_sized([ui.available_width(), 32.0], btn).clicked() {
                    state.active_tab = tab;
                }
            }
        });

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(BG_PRIMARY).inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [ui.available_width(), 30.0],
                    egui::TextEdit::singleline(&mut state.search_query).hint_text("搜索设置项..."),
                );
            });
            ui.add_space(12.0);

            let searching = !state.search_query.trim().is_empty();
            let q = state.search_query.clone();

            egui::ScrollArea::vertical().show(ui, |ui| {
                if searching || state.active_tab == VideoSettingsTab::General {
                    group_card(ui, "常规显示", |ui| {
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "渲染距离",
                            "控制可见区块半径（4–24 区块）。",
                            &mut video.render_distance,
                            4..=24,
                            " 区块",
                        );
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "模拟距离",
                            "控制实体与方块刻更新半径（5–16 区块）。",
                            &mut video.simulation_distance,
                            5..=16,
                            " 区块",
                        );
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "亮度",
                            "调整环境 Gamma 亮度（0–100%）。",
                            &mut video.brightness,
                            0..=100,
                            "%",
                        );
                        changed |= setting_row_slider_u16(
                            ui,
                            &q,
                            "最大帧率",
                            "260 表示无限制。",
                            &mut video.max_fps,
                            30..=260,
                            " FPS",
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "垂直同步 (VSync)",
                            "将帧率锁定至显示器刷新率以消除撕裂。",
                            &mut video.vsync,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "视场角效果",
                            "疾跑或使用速度药水时动态缩放 FOV。",
                            &mut video.fov_effects,
                        );
                    });
                }

                if searching || state.active_tab == VideoSettingsTab::Quality {
                    group_card(ui, "画质与纹理", |ui| {
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "平滑光照",
                            "启用顶点环境光遮蔽（AO）平滑过渡。",
                            &mut video.smooth_lighting,
                        );
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "Mipmap 级别",
                            "减少远处高频纹理闪烁（0–4）。",
                            &mut video.mipmap_levels,
                            0..=4,
                            "",
                        );
                    });
                }

                if searching || state.active_tab == VideoSettingsTab::Performance {
                    group_card(ui, "性能优化", |ui| {
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "延迟区块更新",
                            "将非紧急网格重建分散到后续帧以稳定帧时间。",
                            &mut video.defer_chunk_updates,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "方块面剔除",
                            "剔除相邻不透明方块之间的隐藏面。",
                            &mut video.use_block_face_culling,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "雾效遮挡剔除",
                            "跳过完全被雾遮蔽的远距离区块。",
                            &mut video.use_fog_occlusion,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "实体视锥剔除",
                            "跳过视野外或不可见的实体绘制。",
                            &mut video.use_entity_culling,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "仅更新可见动态贴图",
                            "减少水/岩浆等动态纹理每帧上传开销。",
                            &mut video.animate_only_visible_textures,
                        );
                    });
                }

                if searching || state.active_tab == VideoSettingsTab::Animations {
                    group_card(ui, "动画开关", |ui| {
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "总动画开关",
                            "控制所有动态方块与环境纹理动画。",
                            &mut video.anim_all,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "水面动画",
                            "启用流动与静止水面帧动画。",
                            &mut video.anim_water,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "传送门动画",
                            "启用下界传送门粒子纹理动画。",
                            &mut video.anim_portal,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "火焰动画",
                            "启用火焰与灵魂火动态纹理。",
                            &mut video.anim_fire,
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "植被风吹摆动",
                            "启用树叶与草丛顶点微风摆动。",
                            &mut video.anim_foliage_wind,
                        );
                    });
                }

                if searching || state.active_tab == VideoSettingsTab::Advanced {
                    group_card(ui, "高级图形管线", |ui| {
                        changed |= setting_row_slider_u8(
                            ui,
                            &q,
                            "CPU 预渲染帧上限",
                            "控制 CPU 领先 GPU 的最大队列深度（0–6）。",
                            &mut video.cpu_render_ahead_limit,
                            0..=6,
                            "",
                        );
                        changed |= setting_row_toggle(
                            ui,
                            &q,
                            "直接内存访问",
                            "允许使用映射缓冲快速上传区块顶点数据。",
                            &mut video.allow_direct_memory_access,
                        );
                    });
                }
            });
        });

    changed
}

#[cfg(test)]
mod modern_video_action_tests {
    use super::{ShaderUiAction, VideoChangeFlags};
    use crate::shaders::ShaderRegistry;
    use rc_data::shader_pack_meta::ShaderOptionValue;

    #[test]
    fn shader_ui_set_option_updates_registry_and_bumps_version() {
        let mut reg = ShaderRegistry::discover(&[], "vanilla");
        let pack_id = reg.active().id().to_owned();
        let before_ver = reg.options_version();
        let act = ShaderUiAction::SetOption {
            pack_id: pack_id.clone(),
            key: "BLOOM_STRENGTH".to_owned(),
            value: ShaderOptionValue::Float(1.25),
        };
        if let ShaderUiAction::SetOption {
            pack_id,
            key,
            value,
        } = act
        {
            reg.set_pack_option(&pack_id, &key, value.clone());
            assert_eq!(reg.options_version(), before_ver + 1);
            let stored = reg
                .pack_options(&pack_id)
                .and_then(|v| v.overrides.get(&key));
            assert_eq!(stored, Some(&ShaderOptionValue::Float(1.25)));
        } else {
            panic!("expected SetOption");
        }
        let flags = VideoChangeFlags {
            vsync_changed: false,
            gui_scale_changed: true,
            render_distance_changed: true,
            mipmap_changed: false,
        };
        assert!(flags.gui_scale_changed && flags.render_distance_changed);
    }
}
