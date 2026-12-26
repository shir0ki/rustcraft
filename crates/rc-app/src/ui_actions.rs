//! UI navigation stack & screen/button action dispatcher for `App`.

mod menu_nav;
mod multiplayer;
mod settings;

use super::*;

impl App {
    /// N23: Transmit a prepared `ContainerClickTx` (`changed_slots` + `carried` `HashedStack`s) over `NetBridge`.
    pub(crate) fn send_click_tx(&self, tx: crate::inventory::ContainerClickTx) {
        if let Some(net) = self.net.as_ref() {
            net.send_container_click_ex(
                tx.window_id,
                tx.state_id,
                tx.slot,
                tx.button,
                tx.mode,
                tx.changed_slots,
                tx.carried,
            );
        }
    }

    /// N22 + N23: Execute a container click locally for instant prediction and send `HashedStack` delta.
    pub(crate) fn dispatch_container_click(&mut self, slot: i16, button: i8, mode: i32) {
        let tx = self
            .inventory
            .execute_container_click(slot, button, mode, &mut self.offhand_slot);
        self.local_chest_elytra_intact = self.inventory.armor_stacks[1].as_ref().is_some_and(|s| {
            let is_elytra = self.inventory.catalog[s.catalog_idx].id == "elytra";
            let intact = s
                .components
                .as_ref()
                .is_none_or(|c| match (c.damage, c.max_damage) {
                    (Some(dmg), Some(max_d)) => dmg < max_d.saturating_sub(1),
                    _ => true,
                });
            is_elytra && intact
        });
        self.send_click_tx(tx);
    }

    /// Map a UI slot hitbox action to its exact Java protocol slot index in the currently open window.
    pub(crate) fn protocol_slot_for_action(&self, action: UiAction) -> Option<i16> {
        let offset = self
            .inventory
            .active_container
            .as_ref()
            .map(|c| c.container_slot_count() as i16);
        match action {
            UiAction::ClickArmorSlot(r) if offset.is_none() && r < 4 => Some(5 + r as i16),
            UiAction::ClickOffhandSlot if offset.is_none() => Some(45),
            UiAction::ClickStorageSlot(s) if s < 27 => {
                Some(offset.map_or(9 + s as i16, |n| n + s as i16))
            }
            UiAction::SelectHotbarSlot(s) if s < 9 => {
                Some(offset.map_or(36 + s as i16, |n| n + 27 + s as i16))
            }
            UiAction::ChestTakeSlot(idx) | UiAction::ContainerSlotClick(idx) => Some(idx as i16),
            UiAction::FurnaceLoadInput if self.screen == ScreenState::Furnace => Some(0),
            UiAction::FurnaceLoadFuel if self.screen == ScreenState::Furnace => Some(1),
            UiAction::FurnaceTakeOutput if self.screen == ScreenState::Furnace => Some(2),
            _ => None,
        }
    }

    pub(crate) fn push_screen(&mut self, next: ScreenState) {
        if self.screen != next {
            self.nav_stack.push(self.screen);
            self.set_screen(next);
        }
    }

    pub(crate) fn pop_screen(&mut self) {
        let prev = self.nav_stack.pop().unwrap_or(ScreenState::MainMenu);
        self.set_screen(prev);
    }

    pub(crate) fn handle_ui_action(&mut self, action: UiAction, event_loop: &ActiveEventLoop) {
        self.audio.play(SoundEvent::UiClick);
        if let Some(action) = self.handle_shader_control_action(action) {
            if let Some(action) = self.handle_video_settings_action(action) {
                if let Some(action) = self.handle_multiplayer_action(action, event_loop) {
                    self.handle_menu_nav_action(action, event_loop);
                }
            }
        }
    }

    /// Re-scan shader pack directories/`*.zip` archives and hot-reload the active shader pack.
    /// Exposed for upcoming egui shader settings controls and keybind shortcuts.
    /// Dispatch actions emitted by `modern_video::show_modern_shader_panel`.
    pub(crate) fn handle_modern_shader_action(
        &mut self,
        action: crate::ui::modern_video::ShaderUiAction,
    ) {
        use crate::ui::modern_video::ShaderUiAction;
        match action {
            ShaderUiAction::None => {}
            ShaderUiAction::ReloadPacks => self.reload_shader_packs(),
            ShaderUiAction::ClearFallbackNotice => self.shaders.clear_fallback_summary(),
            ShaderUiAction::SelectPack(idx) => {
                if let Some(pack) = self.shaders.select_index(idx) {
                    if !pack.id().eq_ignore_ascii_case("vanilla") {
                        self.last_shader_pack_id = pack.id().to_owned();
                    }
                    self.apply_active_shader();
                }
            }
            ShaderUiAction::SetOption {
                pack_id,
                key,
                value,
            } => {
                self.shaders.set_pack_option(&pack_id, &key, value.clone());
                self.settings
                    .shader_options
                    .entry(pack_id)
                    .or_default()
                    .overrides
                    .insert(key, value);
                self.persist_settings();
                self.apply_active_shader();
            }
        }
    }

    /// Dispatch asset mirror / custom source path updates from modern video settings (Wave 1 Merge Gate).
    pub(crate) fn handle_modern_asset_source_action(
        &mut self,
        action: crate::ui::modern_video::AssetSourceUiAction,
    ) {
        use crate::ui::modern_video::AssetSourceUiAction;
        match action {
            AssetSourceUiAction::None => {}
            AssetSourceUiAction::ApplyMirror { mirror_url } => {
                let trimmed = mirror_url.trim().to_owned();
                crate::assets::source::set_configured_asset_mirror(if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.clone())
                });
                self.modern_startup_state.mirror_url = trimmed.clone();
                self.settings.asset_mirror_url = trimmed.clone();
                self.persist_settings();
                if trimmed.is_empty() {
                    self.set_toast("已切换为 Mojang 官方资源源");
                } else {
                    self.set_toast(format!("已应用资源镜像：{trimmed}"));
                }
            }
            AssetSourceUiAction::ApplyCustomPath { path } => {
                let normalized = crate::assets::source::normalize_user_path_input(&path);
                let pb = PathBuf::from(&normalized);
                if normalized.is_empty() {
                    crate::assets::source::set_configured_custom_asset_source(None);
                    self.settings.custom_asset_source.clear();
                    self.persist_settings();
                    self.modern_video_state.asset_status = "已清除自定义资源路径".to_owned();
                    self.set_toast("已清除自定义资源路径");
                } else if !pb.exists() {
                    self.modern_video_state.asset_status = format!("路径不存在：{normalized}");
                } else if let Some(jar) = crate::assets::source::discover_client_jar_in_path(&pb) {
                    crate::assets::source::set_configured_custom_asset_source(Some(pb.clone()));
                    self.settings.custom_asset_source = pb.to_string_lossy().into_owned();
                    self.launch.jar_override = Some(jar.clone());
                    self.persist_settings();
                    let _ = crate::i18n::overlay_from_zip(&jar);
                    self.modern_video_state.asset_status =
                        format!("已应用本地资源：{}", jar.display());
                    self.spawn_async_atlas_reload(
                        None,
                        None,
                        format!("已切换本地资源: {}", jar.display()),
                    );
                } else {
                    self.modern_video_state.asset_status =
                        format!("未找到客户端 JAR：{normalized}");
                }
            }
        }
    }

    /// Dispatch offline/Microsoft login card actions from `modern_startup::show_offline_login_card` (Wave 1 Merge Gate).
    pub(crate) fn handle_modern_login_action(
        &mut self,
        action: crate::ui::modern_startup::LoginCardAction,
    ) {
        use crate::ui::modern_startup::LoginCardAction;
        match action {
            LoginCardAction::None => {}
            LoginCardAction::EnterOffline { username } => {
                let name = if username.trim().is_empty() {
                    "Steve".to_owned()
                } else {
                    username.trim().to_owned()
                };
                self.vanilla_modals.realms_session = rc_auth::GameSession::offline_dev(&name);
                self.active_username = name.clone();
                self.modern_startup_state.login.status_text = format!("已切换离线测试昵称：{name}");
                self.modern_startup_state.show_login_card = false;
                self.set_toast(format!("已切换离线昵称：{name}"));
            }
            LoginCardAction::BypassMicrosoftLogin { username } => {
                let name = if username.trim().is_empty() {
                    "Steve".to_owned()
                } else {
                    username.trim().to_owned()
                };
                if cfg!(all(feature = "dev-offline", not(feature = "release-strict"))) {
                    self.dev_auth_bypass = true;
                }
                self.vanilla_modals.realms_session = rc_auth::GameSession::offline_dev(&name);
                self.active_username = name.clone();
                self.modern_startup_state.login.status_text =
                    format!("已开启临时正版登录绕过（dev-offline）：{name}");
                self.modern_startup_state.status_text =
                    format!("已跳过正版登录验证（临时开发绕过，当前昵称：{name}），可直接下载资源或进入游戏。");
                self.modern_startup_state.show_login_card = false;
                self.set_toast(format!("已绕过正版登录（开发模式）：{name}"));
            }
            LoginCardAction::SwitchAccount { uuid } => {
                let cache_path = self
                    .config_path
                    .with_file_name("rustcraft_auth_session.json");
                self.auth_worker.switch_account(cache_path, uuid);
                self.modern_startup_state.login.status_text = "正在切换已保存账号...".to_owned();
                self.set_toast("正在切换账号");
            }
            LoginCardAction::ClearSavedAccounts => {
                let cache_path = self
                    .config_path
                    .with_file_name("rustcraft_auth_session.json");
                self.auth_worker.clear_all_tokens(cache_path);
                self.vanilla_modals.realms_session = rc_auth::GameSession::offline_dev("Steve");
                self.active_username = "Steve".to_owned();
                self.modern_startup_state.login.saved_accounts.clear();
                self.modern_startup_state.login.active_uuid = None;
                self.modern_startup_state.login.status_text =
                    "已清除全部本地正版令牌并切回离线模式".to_owned();
                self.set_toast("已清除全部本地正版令牌");
            }
            LoginCardAction::StartMicrosoftLogin => {
                let cache_path = self
                    .config_path
                    .with_file_name("rustcraft_auth_session.json");
                self.auth_worker.start_microsoft_login(cache_path);
                self.modern_startup_state.login.status_text =
                    "正在启动 Microsoft OAuth2 设备码登录...".to_owned();
                self.set_toast("已启动 Microsoft 正版登录");
            }
        }
    }

    /// Dispatch actions emitted by `modern_startup::show_startup_wizard_card`.
    pub(crate) fn handle_modern_startup_action(
        &mut self,
        action: crate::ui::modern_startup::StartupWizardAction,
    ) {
        use crate::ui::modern_startup::StartupWizardAction;
        match action {
            StartupWizardAction::None => {}
            StartupWizardAction::SkipWithPlaceholders => {
                self.modern_startup_state.downloading = false;
                self.modern_startup_state.status_text =
                    "已跳过下载，使用基础占位纹理进入主菜单。".to_owned();
                if self.loading.is_some() {
                    self.spawn_placeholder_loader();
                } else {
                    self.set_screen(ScreenState::MainMenu);
                }
                self.set_toast("已使用基础占位纹理进入主菜单");
            }
            StartupWizardAction::UseLocalPath(raw_path) => {
                let normalized = crate::assets::source::normalize_user_path_input(&raw_path);
                let path = PathBuf::from(&normalized);
                if normalized.is_empty() || !path.exists() {
                    self.modern_startup_state.status_text = format!("路径不存在：{normalized}");
                } else if let Some(jar) = crate::assets::source::discover_client_jar_in_path(&path)
                {
                    crate::assets::source::set_configured_custom_asset_source(Some(path.clone()));
                    self.launch.jar_override = Some(jar.clone());
                    let _ = crate::i18n::overlay_from_zip(&jar);
                    self.modern_startup_state.downloading = false;
                    self.modern_startup_state.status_text =
                        format!("已识别本地客户端 JAR：{}", jar.display());
                    if self.loading.is_some() {
                        self.spawn_loader_with_options(false, true);
                    } else {
                        let mut new_audio = SoundEngine::init();
                        new_audio.apply_settings(&self.settings.audio);
                        if !self.settings.music_enabled && new_audio.music_enabled {
                            new_audio.toggle_music();
                        }
                        self.audio = new_audio;
                        self.spawn_async_atlas_reload(
                            None,
                            None,
                            format!("已复用本地资源: {}", jar.display()),
                        );
                        self.set_screen(ScreenState::MainMenu);
                    }
                    self.set_toast(format!("已复用本地资源: {}", jar.display()));
                } else {
                    self.modern_startup_state.status_text = format!(
                        "该路径下未找到 Minecraft 客户端 JAR（支持 .minecraft、启动器根目录、versions/<版本> 文件夹或任意 *.jar）：{normalized}"
                    );
                }
            }
            StartupWizardAction::BypassLoginAndDownload { mirror_url } => {
                if cfg!(all(feature = "dev-offline", not(feature = "release-strict"))) {
                    self.dev_auth_bypass = true;
                }
                self.handle_modern_startup_action(StartupWizardAction::StartOnlineDownload {
                    mirror_url,
                });
            }
            StartupWizardAction::StartOnlineDownload { mirror_url } => {
                if !self.has_verified_license_or_bypass() {
                    self.modern_startup_state.downloading = false;
                    self.modern_startup_state.status_text =
                        "在线下载官方资源需先完成 Microsoft 正版登录验证；请先登录正版账号、点此处的临时开发绕过，或只读复用本机已安装的启动器资源。"
                            .to_owned();
                    self.modern_startup_state.show_login_card = true;
                    self.modern_startup_state.login.ms_login_expanded = true;
                    self.set_toast("在线下载需先登录 Microsoft 正版账号（或使用临时开发绕过）");
                    return;
                }
                let mirror = mirror_url.trim().to_owned();
                crate::assets::source::set_configured_asset_mirror(if mirror.is_empty() {
                    None
                } else {
                    Some(mirror.clone())
                });
                crate::assets::source::reset_asset_download_cancel();
                self.modern_startup_state.downloading = true;
                self.modern_startup_state.progress = 0.02;
                let auth_tag = if self.active_mojang_session().is_some() {
                    "已通过正版授权验证"
                } else {
                    "已启用临时开发绕过"
                };
                self.modern_startup_state.status_text = if mirror.is_empty() {
                    format!("正在连接 Mojang 官方源下载缺失资源（{auth_tag}）...")
                } else {
                    format!("正在通过镜像 {mirror} 下载缺失资源（{auth_tag}）...")
                };
                self.spawn_loader_with_options(true, false);
            }
            StartupWizardAction::CancelOnlineDownload => {
                crate::assets::source::request_cancel_asset_download();
                self.modern_startup_state.downloading = false;
                self.modern_startup_state.status_text = "已取消在线下载。".to_owned();
                self.set_toast("已取消资源下载");
            }
        }
    }

    pub(crate) fn reload_shader_packs(&mut self) {
        let prev_id = self.shaders.active().id().to_owned();
        let shaderpacks_dir = self.save_path.with_file_name("shaderpacks");
        let shaders_dir = self.save_path.with_file_name("shaders");
        if let Err(err) = std::fs::create_dir_all(&shaderpacks_dir) {
            log::warn!(
                "[shaders] failed to ensure shaderpacks directory '{}': {err}",
                shaderpacks_dir.display()
            );
        }
        let dirs = [shaderpacks_dir.as_path(), shaders_dir.as_path()];
        self.shaders = crate::shaders::ShaderRegistry::discover(&dirs, &prev_id);
        self.shader_options_page = 0;
        self.apply_active_shader();
        let active_name = self.shaders.active().display_name().to_owned();
        let total = self.shaders.packs().len();
        if let Some(summary) = self.shaders.last_fallback_summary() {
            self.set_toast(summary.to_owned());
        } else {
            self.set_toast(format!("光影包已重载 ({total} 个) | 当前: {active_name}"));
        }
        self.push_chat(format!(
            "[shaders] hot-reloaded {total} pack(s), active='{active_name}'"
        ));
    }

}

/// Strictly validate an external chat URL before passing it to the OS shell handler.
/// Only `http://` and `https://` URLs with a non-empty host are accepted, and any
/// whitespace, control character, or shell metacharacter is rejected.
pub(crate) fn validate_safe_external_url(raw: &str) -> Option<&str> {
    let url = raw.trim();
    if url.is_empty() || url.len() > 2048 {
        return None;
    }
    let rest = if url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://") {
        &url[8..]
    } else if url.len() >= 7 && url[..7].eq_ignore_ascii_case("http://") {
        &url[7..]
    } else {
        return None;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.starts_with(':') || authority.starts_with('@') {
        return None;
    }
    if url.chars().any(|c| {
        c.is_whitespace()
            || c.is_control()
            || matches!(c, '&' | '|' | '^' | '"' | '%' | '<' | '>' | '`' | '$')
    }) {
        return None;
    }
    Some(url)
}

#[cfg(target_os = "windows")]
fn open_external_url(url: &str) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    const SW_SHOWNORMAL: i32 = 1;
    let op: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let file: Vec<u16> = OsStr::new(url).encode_wide().chain(Some(0)).collect();
    // SAFETY: `op` and `file` are null-terminated UTF-16 buffers that outlive the call;
    // unused pointer arguments are null per Win32 ShellExecuteW documentation.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result > 32
}

#[cfg(target_os = "macos")]
fn open_external_url(url: &str) -> bool {
    std::process::Command::new("open").arg(url).spawn().is_ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_external_url(url: &str) -> bool {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod url_safety_tests {
    use super::validate_safe_external_url;

    #[test]
    fn allows_valid_http_and_https_urls() {
        assert_eq!(
            validate_safe_external_url("https://example.com/wiki?page=1#top"),
            Some("https://example.com/wiki?page=1#top")
        );
        assert_eq!(
            validate_safe_external_url("  HTTP://localhost:8080/status  "),
            Some("HTTP://localhost:8080/status")
        );
    }

    #[test]
    fn rejects_disallowed_schemes_and_empty_hosts() {
        for bad in [
            "",
            "   ",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://example.com/a",
            "data:text/html,<h1>hi</h1>",
            "https://",
            "http:///path",
            "https://@evil.com",
            "https://:443/path",
        ] {
            assert_eq!(
                validate_safe_external_url(bad),
                None,
                "should reject {bad:?}"
            );
        }
    }

    #[test]
    fn rejects_shell_metacharacters_whitespace_and_control_chars() {
        for bad in [
            "https://example.com/a&calc.exe",
            "https://example.com/a|whoami",
            "https://example.com/a^b",
            "https://example.com/\"quote\"",
            "https://example.com/%COMSPEC%",
            "https://example.com/<script>",
            "https://example.com/`id`",
            "https://example.com/$HOME",
            "https://example.com/hello world",
            "https://example.com/a\r\nb",
            "https://example.com/a\0b",
            "https://example.com/a\tb",
        ] {
            assert_eq!(
                validate_safe_external_url(bad),
                None,
                "should reject {bad:?}"
            );
        }
    }
}
