//! Minimal dark `egui` Startup Resource Wizard (F06 / v86).
//!
//! Renders a centered 480px rounded card with:
//! - Read-only list of discovered local Minecraft versions / launcher directories
//! - Custom path input (`.minecraft` directory or client `.jar`)
//! - Primary action button: 「跳过下载，使用基础纹理进入」
//! - Collapsible optional online download section (collapsed by default) with mirror URL & cancel

use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, Stroke};

use crate::modern_ui::{ACCENT_EMERALD, BG_PRIMARY, BG_SURFACE, BORDER_SUBTLE};

pub const CARD_WIDTH_PX: f32 = 480.0;

/// User action emitted by the startup resource wizard card.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartupWizardAction {
    None,
    UseLocalPath(String),
    SkipWithPlaceholders,
    StartOnlineDownload { mirror_url: String },
    /// Temporary dev-only bypass (`dev-offline` && `!release-strict`) to skip Microsoft login gate.
    BypassLoginAndDownload { mirror_url: String },
    CancelOnlineDownload,
}

/// Persistent UI state for the `egui` startup resource wizard card.
#[derive(Clone, Debug)]
pub struct ModernStartupState {
    pub local_versions: Vec<String>,
    pub selected_version: Option<usize>,
    pub custom_path: String,
    pub mirror_url: String,
    pub download_expanded: bool,
    pub downloading: bool,
    pub progress: f32,
    pub status_text: String,
    pub show_login_card: bool,
    pub login: ModernLoginState,
}

impl Default for ModernStartupState {
    fn default() -> Self {
        let local_versions = rc_assets::source::discover_launcher_minecraft_dirs()
            .into_iter()
            .map(|p| p.display().to_string())
            .collect();
        let mirror_url = rc_assets::source::asset_mirror_base().unwrap_or_default();
        Self {
            local_versions,
            selected_version: None,
            custom_path: String::new(),
            mirror_url,
            download_expanded: true,
            downloading: false,
            progress: 0.0,
            status_text: "只读复用本机启动器资源无需登录；在线下载官方缺失资源需先完成 Microsoft 正版登录验证。".to_owned(),
            show_login_card: false,
            login: ModernLoginState::default(),
        }
    }
}

/// Render the centered 480px rounded startup resource wizard card.
pub fn show_startup_wizard_card(
    ctx: &egui::Context,
    state: &mut ModernStartupState,
) -> StartupWizardAction {
    let mut action = StartupWizardAction::None;

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(egui::Color32::from_rgba_unmultiplied(0x0C, 0x0E, 0x13, 220)))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let top_pad = ((ui.available_height() - 560.0) * 0.5).max(20.0);
                    ui.add_space(top_pad);
                    ui.vertical_centered(|ui| {
                        Frame::NONE
                            .fill(BG_PRIMARY)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(24))
                            .show(ui, |ui| {
                                ui.set_width(CARD_WIDTH_PX);
                                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                    ui.spacing_mut().item_spacing.y = 10.0;

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("RustCraft 资源向导")
                                    .size(20.0)
                                    .strong(),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("账号 / 登录").clicked() {
                                    state.show_login_card = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new("只读复用本机已安装的官方/第三方启动器资源（PCL2 / HMCL / BakaXL / Prism / MultiMC / Modrinth / .minecraft / client.jar），或在完成 Microsoft 正版登录后在线下载。")
                                .size(12.5)
                                .color(egui::Color32::from_rgb(0x9A, 0xA3, 0xB5)),
                        );

                        ui.separator();

                        // 1. Discovered local versions / directories
                        ui.label(RichText::new("本地已发现目录").size(13.0).strong());
                        Frame::NONE
                            .fill(BG_SURFACE)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                if state.local_versions.is_empty() {
                                    ui.label(
                                        RichText::new("未自动发现本地启动器目录，可手动填写路径或跳过。")
                                            .size(12.0)
                                            .color(egui::Color32::from_rgb(0x88, 0x91, 0xA3)),
                                    );
                                } else {
                                    egui::ScrollArea::vertical()
                                        .max_height(120.0)
                                        .show(ui, |ui| {
                                            for (idx, path) in state.local_versions.iter().enumerate() {
                                                let selected = state.selected_version == Some(idx);
                                                if ui.selectable_label(selected, path).clicked() {
                                                    state.selected_version = Some(idx);
                                                    state.custom_path = path.clone();
                                                }
                                            }
                                        });
                                }
                            });

                        // 2. Manual path input
                        ui.label(RichText::new("自定义路径（启动器根目录、.minecraft、版本文件夹或 *.jar）").size(13.0).strong());
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [CARD_WIDTH_PX - 104.0, 30.0],
                                egui::TextEdit::singleline(&mut state.custom_path)
                                    .hint_text("例如：D:\\PCL2\\.minecraft 或 26.4.1.jar（支持带引号粘贴）"),
                            );
                            if ui.add_sized([92.0, 30.0], egui::Button::new("应用路径")).clicked() {
                                let trimmed = state.custom_path.trim().to_owned();
                                if !trimmed.is_empty() {
                                    action = StartupWizardAction::UseLocalPath(trimmed);
                                }
                            }
                        });

                        // 3. Online download section (requires verified Microsoft license)
                        egui::CollapsingHeader::new("在线下载缺失资源（需 Microsoft 正版验证，自动走系统代理）")
                            .default_open(state.download_expanded)
                            .show(ui, |ui| {
                                state.download_expanded = true;
                                ui.label(RichText::new("镜像基地址（可选，留空默认官方源；如 https://bmclapi2.bangbang93.com）").size(12.0));
                                ui.add_sized(
                                    [ui.available_width(), 28.0],
                                    egui::TextEdit::singleline(&mut state.mirror_url)
                                        .hint_text("留空使用 Mojang 官方源"),
                                );
                                if state.downloading {
                                    ui.add(egui::ProgressBar::new(state.progress.clamp(0.0, 1.0)).show_percentage());
                                    if ui.button("取消下载").clicked() {
                                        rc_assets::source::request_cancel_asset_download();
                                        state.downloading = false;
                                        action = StartupWizardAction::CancelOnlineDownload;
                                    }
                                } else {
                                    let dl_btn = egui::Button::new(
                                        RichText::new("开始在线下载缺失资源")
                                            .size(14.0)
                                            .strong()
                                            .color(egui::Color32::from_rgb(0x0D, 0x1A, 0x14)),
                                    )
                                    .fill(ACCENT_EMERALD)
                                    .corner_radius(CornerRadius::same(8));
                                    if ui.add_sized([ui.available_width(), 36.0], dl_btn).clicked() {
                                        rc_assets::source::reset_asset_download_cancel();
                                        state.downloading = true;
                                        action = StartupWizardAction::StartOnlineDownload {
                                            mirror_url: state.mirror_url.trim().to_owned(),
                                        };
                                    }
                                    if cfg!(all(feature = "dev-offline", not(feature = "release-strict"))) {
                                        if ui
                                            .add_sized(
                                                [ui.available_width(), 30.0],
                                                egui::Button::new("跳过正版登录直接下载（临时开发绕过）"),
                                            )
                                            .clicked()
                                        {
                                            rc_assets::source::reset_asset_download_cancel();
                                            state.downloading = true;
                                            action = StartupWizardAction::BypassLoginAndDownload {
                                                mirror_url: state.mirror_url.trim().to_owned(),
                                            };
                                        }
                                    }
                                }
                            });

                        // 4. Secondary action: skip download and enter with placeholder textures
                        if ui
                            .add_sized(
                                [CARD_WIDTH_PX, 32.0],
                                egui::Button::new("跳过下载，使用基础占位纹理进入"),
                            )
                            .clicked()
                        {
                            action = StartupWizardAction::SkipWithPlaceholders;
                        }

                        if !state.status_text.is_empty() {
                            ui.label(
                                RichText::new(&state.status_text)
                                    .size(11.5)
                                    .color(egui::Color32::from_rgb(0x8E, 0x97, 0xA8)),
                            );
                        }
                                });
                            });
                    });
                    ui.add_space(20.0);
                });
        });

    action
}

/// User action emitted by the minimal-dark offline login card (F07 / v87).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LoginCardAction {
    None,
    EnterOffline { username: String },
    /// Temporary dev-only bypass (`dev-offline` && `!release-strict`) to skip Microsoft login gate.
    BypassMicrosoftLogin { username: String },
    SwitchAccount { uuid: String },
    ClearSavedAccounts,
    StartMicrosoftLogin,
}

/// State for the minimal-dark offline login card with `AccountStore` history switching.
#[derive(Clone, Debug)]
pub struct ModernLoginState {
    pub offline_username: String,
    pub saved_accounts: Vec<rc_auth::session::CachedAuthSession>,
    pub active_uuid: Option<String>,
    pub ms_login_expanded: bool,
    pub status_text: String,
}

impl Default for ModernLoginState {
    fn default() -> Self {
        Self {
            offline_username: "Steve".to_owned(),
            saved_accounts: Vec::new(),
            active_uuid: None,
            ms_login_expanded: false,
            status_text: if cfg!(all(
                feature = "dev-offline",
                not(feature = "release-strict")
            )) {
                "当前构建默认启用 dev-offline 离线测试模式。".to_owned()
            } else {
                "当前构建为 release-strict 模式，请使用 Microsoft 正版登录。".to_owned()
            },
        }
    }
}

/// Render the minimal-dark offline login card.
/// Default path is offline username input + `AccountStore` history switcher;
/// Microsoft OAuth login is collapsed into a secondary entry so it never blocks offline testing.
pub fn show_offline_login_card(
    ctx: &egui::Context,
    state: &mut ModernLoginState,
) -> LoginCardAction {
    let mut action = LoginCardAction::None;
    let offline_allowed = cfg!(all(
        feature = "dev-offline",
        not(feature = "release-strict")
    ));

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(egui::Color32::from_rgba_unmultiplied(0x0C, 0x0E, 0x13, 220)))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let top_pad = ((ui.available_height() - 420.0) * 0.5).max(20.0);
                    ui.add_space(top_pad);
                    ui.vertical_centered(|ui| {
                        Frame::NONE
                            .fill(BG_PRIMARY)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(24))
                            .show(ui, |ui| {
                                ui.set_width(CARD_WIDTH_PX);
                                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                    ui.spacing_mut().item_spacing.y = 10.0;

                        ui.label(RichText::new("账号与登录").size(20.0).strong());

                        // 1. Default offline username input (primary non-blocking flow)
                        ui.label(RichText::new("离线测试昵称（dev-offline）").size(13.0).strong());
                        ui.add_enabled_ui(offline_allowed, |ui| {
                            ui.add_sized(
                                [CARD_WIDTH_PX, 32.0],
                                egui::TextEdit::singleline(&mut state.offline_username)
                                    .hint_text("输入离线昵称，例如 Steve"),
                            );
                            let enter_btn = egui::Button::new(
                                RichText::new("以离线昵称进入")
                                    .size(14.0)
                                    .strong()
                                    .color(egui::Color32::from_rgb(0x0D, 0x1A, 0x14)),
                            )
                            .fill(ACCENT_EMERALD)
                            .corner_radius(CornerRadius::same(8));
                            if ui.add_sized([CARD_WIDTH_PX, 38.0], enter_btn).clicked() {
                                let name = state.offline_username.trim();
                                let final_name = if name.is_empty() { "Steve" } else { name };
                                action = LoginCardAction::EnterOffline {
                                    username: final_name.to_owned(),
                                };
                            }
                        });

                        // 2. AccountStore history switcher
                        if !state.saved_accounts.is_empty() {
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("历史账号（AccountStore）").size(13.0).strong());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("清除全部").clicked() {
                                        action = LoginCardAction::ClearSavedAccounts;
                                    }
                                });
                            });
                            Frame::NONE
                                .fill(BG_SURFACE)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    egui::ScrollArea::vertical()
                                        .max_height(110.0)
                                        .show(ui, |ui| {
                                            for acc in &state.saved_accounts {
                                                let active = state.active_uuid.as_deref()
                                                    == Some(acc.uuid.as_str());
                                                let label = if active {
                                                    format!("● {} (当前)", acc.username)
                                                } else {
                                                    format!("○ {}", acc.username)
                                                };
                                                if ui.selectable_label(active, label).clicked() {
                                                    state.active_uuid = Some(acc.uuid.clone());
                                                    action = LoginCardAction::SwitchAccount {
                                                        uuid: acc.uuid.clone(),
                                                    };
                                                }
                                            }
                                        });
                                });
                        }

                        ui.separator();

                        // 3. Secondary collapsed Microsoft login entry (never blocks offline testing)
                        egui::CollapsingHeader::new("Microsoft 正版登录（次级入口，可选）")
                            .default_open(state.ms_login_expanded)
                            .show(ui, |ui| {
                                state.ms_login_expanded = true;
                                ui.label(
                                    RichText::new("仅在需要连接正版验证服务器或 Realms 时使用；需自行配置 RUSTCRAFT_MS_CLIENT_ID。")
                                        .size(12.0)
                                        .color(egui::Color32::from_rgb(0x9A, 0xA3, 0xB5)),
                                );
                                ui.horizontal(|ui| {
                                    if ui.button("发起设备码登录").clicked() {
                                        action = LoginCardAction::StartMicrosoftLogin;
                                    }
                                    if offline_allowed
                                        && ui.button("跳过正版登录（临时开发绕过）").clicked()
                                    {
                                        let name = state.offline_username.trim();
                                        let final_name =
                                            if name.is_empty() { "Steve" } else { name };
                                        action = LoginCardAction::BypassMicrosoftLogin {
                                            username: final_name.to_owned(),
                                        };
                                    }
                                });
                            });

                        if !state.status_text.is_empty() {
                            ui.label(
                                RichText::new(&state.status_text)
                                    .size(11.5)
                                    .color(egui::Color32::from_rgb(0x8E, 0x97, 0xA8)),
                            );
                        }
                                });
                            });
                    });
                    ui.add_space(20.0);
                });
        });

    action
}

/// Unified startup state-machine entry point (Track D1):
/// renders either the resource setup wizard or the offline/Microsoft login card (`show_offline_login_card`)
/// with a non-blocking toggle between them.
pub fn show_startup_or_login_card(
    ctx: &egui::Context,
    state: &mut ModernStartupState,
) -> (StartupWizardAction, LoginCardAction) {
    if state.show_login_card {
        let mut back_clicked = false;
        egui::TopBottomPanel::top("modern_login_nav_bar")
            .frame(Frame::NONE.inner_margin(Margin::same(10)))
            .show(ctx, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("返回资源向导").clicked() {
                        back_clicked = true;
                    }
                });
            });
        let login_action = show_offline_login_card(ctx, &mut state.login);
        if back_clicked {
            state.show_login_card = false;
        }
        (StartupWizardAction::None, login_action)
    } else {
        let wizard_action = show_startup_wizard_card(ctx, state);
        (wizard_action, LoginCardAction::None)
    }
}
