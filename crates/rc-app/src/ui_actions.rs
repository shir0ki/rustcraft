//! UI navigation stack & screen/button action dispatcher for `App`.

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
            StartupWizardAction::StartOnlineDownload { mirror_url } => {
                if self.active_mojang_session().is_none() {
                    self.modern_startup_state.downloading = false;
                    self.modern_startup_state.status_text =
                        "在线下载官方资源需先完成 Microsoft 正版登录验证；请先登录正版账号，或只读复用本机已安装的启动器资源。"
                            .to_owned();
                    self.modern_startup_state.show_login_card = true;
                    self.modern_startup_state.login.ms_login_expanded = true;
                    self.set_toast("在线下载需先登录 Microsoft 正版账号");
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
                self.modern_startup_state.status_text = if mirror.is_empty() {
                    "正在连接 Mojang 官方源下载缺失资源（已通过正版授权验证）...".to_owned()
                } else {
                    format!("正在通过镜像 {mirror} 下载缺失资源（已通过正版授权验证）...")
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

    /// Shader pack selection, toggle & per-option controls.
    fn handle_shader_control_action(&mut self, action: UiAction) -> Option<UiAction> {
        match action {
            UiAction::OpenShaderPacks => {
                self.push_screen(ScreenState::ShaderPacks);
            }
            UiAction::SelectShaderPack(idx) => {
                if let Some(pack) = self.shaders.select_index(idx) {
                    if !pack.id().eq_ignore_ascii_case("vanilla") {
                        self.last_shader_pack_id = pack.id().to_owned();
                    }
                    self.shader_options_page = 0;
                    self.apply_active_shader();
                }
            }
            UiAction::ToggleShaders => {
                let is_vanilla = self.shaders.active().id().eq_ignore_ascii_case("vanilla");
                if is_vanilla {
                    let target = self.last_shader_pack_id.clone();
                    if self.shaders.select_by_id(&target).is_none() {
                        let _ = self.shaders.select_index(1);
                    }
                } else {
                    self.last_shader_pack_id = self.shaders.active().id().to_owned();
                    let _ = self.shaders.select_by_id("vanilla");
                }
                self.apply_active_shader();
                self.persist_settings();
            }
            UiAction::OpenShaderFolder => {
                let dir = self.save_path.with_file_name("shaderpacks");
                let _ = std::fs::create_dir_all(&dir);
                self.set_toast(format!("光影目录: {}", dir.display()));
                self.push_chat(format!("SHADERPACKS DIR: {}", dir.display()));
            }
            UiAction::ShaderOptionStep(opt_idx, dir) => {
                use rc_data::shader_pack_meta::{ShaderOptionKind, ShaderOptionValue};
                let pack_id = self.shaders.active().id().to_owned();
                let meta = self.shaders.active().meta();
                if let Some(def) = meta.options.get(opt_idx) {
                    let cur_vals = self.settings.shader_option_values(&pack_id);
                    let cur = cur_vals.resolve_sanitized(def);
                    let entry = self.settings.shader_option_values_mut(&pack_id);
                    match (&def.kind, cur) {
                        (ShaderOptionKind::Toggle { .. }, ShaderOptionValue::Bool(b)) => {
                            entry.set_bool(&def.name, !b);
                        }
                        (ShaderOptionKind::Enum { choices, .. }, ShaderOptionValue::Enum(c)) => {
                            if !choices.is_empty() {
                                let i = choices.iter().position(|x| x == &c).unwrap_or(0);
                                let next = if dir < 0 {
                                    (i + choices.len() - 1) % choices.len()
                                } else {
                                    (i + 1) % choices.len()
                                };
                                entry.set_enum(&def.name, choices[next].clone());
                            }
                        }
                        (
                            ShaderOptionKind::IntRange { min, max, step, .. },
                            ShaderOptionValue::Int(v),
                        ) => {
                            let st = (*step).max(1);
                            let next = (v + (dir as i32) * st).clamp(*min, *max);
                            entry.set_int(&def.name, next);
                        }
                        (
                            ShaderOptionKind::FloatRange { min, max, step, .. },
                            ShaderOptionValue::Float(v),
                        ) => {
                            let st = if *step > 0.0 {
                                *step
                            } else {
                                ((*max - *min) / 10.0).max(0.05)
                            };
                            let raw = (v + (dir as f32) * st).clamp(*min, *max);
                            let rounded = (raw * 100.0).round() / 100.0;
                            entry.set_float(&def.name, rounded.clamp(*min, *max));
                        }
                        _ => {}
                    }
                    self.apply_active_shader();
                }
            }
            UiAction::ShaderOptionsPage(delta) => {
                let total = self
                    .shaders
                    .active()
                    .meta()
                    .options
                    .len()
                    .div_ceil(7)
                    .max(1);
                if delta < 0 {
                    self.shader_options_page = self.shader_options_page.saturating_sub(1);
                } else {
                    self.shader_options_page = (self.shader_options_page + 1).min(total - 1);
                }
            }
            UiAction::ShaderOptionsReset => {
                let pack_id = self.shaders.active().id().to_owned();
                self.settings.reset_shader_options(&pack_id);
                self.apply_active_shader();
                self.set_toast("当前光影包选项已恢复默认");
            }
            other => return Some(other),
        }
        None
    }

    /// Video settings, resolution/upscaler, bloom, FOV, fonts & resource pack stack actions.
    fn handle_video_settings_action(&mut self, action: UiAction) -> Option<UiAction> {
        match action {
            UiAction::ToggleBloom => {
                self.bloom_enabled = !self.bloom_enabled;
                self.persist_settings();
                self.set_toast(format!(
                    "泛光 (Bloom): {}",
                    if self.bloom_enabled { "开" } else { "关" }
                ));
            }
            UiAction::VideoSelectTab(_tab) => {
                // Legacy tab state migrated to modern_video (MERGE-GATE HOOK: frame_render.rs:1130-1131).
            }
            UiAction::VideoOption(opt) => {
                self.settings.video.apply_option(opt);
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
            }
            UiAction::VideoDragSlider { .. } | UiAction::AudioDragSlider { .. } => {}
            UiAction::VideoResetDefaults => {
                self.settings.video = crate::settings::VideoSettings::default();
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
                self.set_toast("视频设置已重置为默认值");
            }
            UiAction::VideoApply => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
                self.set_toast("视频与光影设置已应用并保存");
            }
            UiAction::ToggleUiTheme => {
                self.edition_state.toggle();
                self.ui_theme = self.edition_state.ui_theme();
                self.settings.ui_theme = self.ui_theme.as_cfg_str().to_owned();
                self.settings.save(&self.config_path);
            }
            UiAction::CycleUpscaler => {
                self.upscaler = self.upscaler.cycle();
                if let Some(r) = self.renderer.as_mut() {
                    r.set_upscaler(self.upscaler);
                }
                self.persist_settings();
                self.set_toast(format!("Upscaler -> {}", self.upscaler.label()));
            }
            UiAction::OpenResourcePacks => {
                let rp_dir = self.resource_packs_dir();
                let _ = std::fs::create_dir_all(&rp_dir);
                self.scanned_resource_packs = crate::assets::scan_resource_packs_dir(&rp_dir);
                self.resource_packs_snapshot = self.settings.selected_resource_packs.clone();
                self.push_screen(ScreenState::ResourcePacks);
            }
            UiAction::ResourcePackSelect(scan_idx) => {
                if let Some(pack) = self.scanned_resource_packs.get(scan_idx) {
                    if !self.settings.selected_resource_packs.contains(&pack.id) {
                        self.settings
                            .selected_resource_packs
                            .insert(0, pack.id.clone());
                    }
                }
            }
            UiAction::ResourcePackUnselect(sel_idx) => {
                if sel_idx < self.settings.selected_resource_packs.len() {
                    self.settings.selected_resource_packs.remove(sel_idx);
                }
            }
            UiAction::ResourcePackMoveUp(idx) => {
                if idx > 0 && idx < self.settings.selected_resource_packs.len() {
                    self.settings.selected_resource_packs.swap(idx - 1, idx);
                }
            }
            UiAction::ResourcePackMoveDown(idx) => {
                if idx + 1 < self.settings.selected_resource_packs.len() {
                    self.settings.selected_resource_packs.swap(idx, idx + 1);
                }
            }
            UiAction::ResourcePackApplyAndBack => {
                let changed = self.settings.selected_resource_packs != self.resource_packs_snapshot;
                self.pop_screen();
                if changed {
                    self.settings.save(&self.config_path);
                    let count = self.settings.selected_resource_packs.len();
                    let msg = if count == 0 {
                        "已切换回默认原版资源包".to_owned()
                    } else {
                        format!("正在后台重载 {count} 个资源包...")
                    };
                    self.spawn_async_atlas_reload(None, None, msg);
                }
            }
            UiAction::OpenVideoSettings => {
                self.push_screen(ScreenState::VideoSettings);
            }
            UiAction::OpenFontSettings => self.push_screen(ScreenState::FontSettings),
            UiAction::ToggleForceUnicode => {
                self.force_unicode_font = !self.force_unicode_font;
                self.set_toast(format!(
                    "强制使用 Unicode 字体: {}",
                    if self.force_unicode_font {
                        "开"
                    } else {
                        "关"
                    }
                ));
            }
            UiAction::CycleFov => {
                self.fov_deg = if self.fov_deg < 70.0 {
                    70.0
                } else if self.fov_deg < 80.0 {
                    80.0
                } else if self.fov_deg < 90.0 {
                    90.0
                } else if self.fov_deg < 100.0 {
                    100.0
                } else if self.fov_deg < 110.0 {
                    110.0
                } else if self.fov_deg < 125.0 {
                    125.0
                } else if self.fov_deg < 135.0 {
                    135.0
                } else {
                    70.0
                };
                self.camera.fov_radians = self.fov_deg.to_radians();
                self.persist_settings();
                self.set_toast(format!("FOV -> {:.0} deg", self.fov_deg));
            }
            other => return Some(other),
        }
        None
    }

    /// Multiplayer server list, direct connect, LAN, Realms, auth switcher & server pack actions.
    fn handle_multiplayer_action(
        &mut self,
        action: UiAction,
        event_loop: &ActiveEventLoop,
    ) -> Option<UiAction> {
        match action {
            UiAction::OpenRealms => {
                self.audio.play(SoundEvent::UiClick);
                self.push_screen(ScreenState::Realms);
            }
            UiAction::StartMicrosoftLogin => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.realms_auth_step = Some(rc_auth::AuthStep::DeviceCodeOAuth);
                self.vanilla_modals.realms_device_code = None;
                self.vanilla_modals.realms_status =
                    "正在启动 Microsoft OAuth2 设备码登录...".to_owned();
                let cache_path = self
                    .config_path
                    .with_file_name("rustcraft_auth_session.json");
                self.auth_worker.start_microsoft_login(cache_path);
                self.set_toast("已启动 Microsoft 正版登录");
            }
            UiAction::RefreshRealms => {
                self.audio.play(SoundEvent::UiClick);
                if !self.vanilla_modals.realms_session.is_online() {
                    self.set_toast("请先登录 Microsoft 正版账号");
                } else {
                    self.vanilla_modals.realms_auth_step =
                        Some(rc_auth::AuthStep::ResolveRealmAddress);
                    self.vanilla_modals.realms_status =
                        "正在向官方 Realms API 刷新列表...".to_owned();
                    self.auth_worker
                        .refresh_realms(self.vanilla_modals.realms_session.clone());
                }
            }
            UiAction::ConnectRealm(idx) => {
                if let Some(realm) = self.vanilla_modals.realms_list.get(idx).cloned() {
                    self.audio.play(SoundEvent::UiClick);
                    if realm.host.starts_with("realm#") {
                        self.auth_worker.resolve_realm_join(
                            self.vanilla_modals.realms_session.clone(),
                            realm.realm_id,
                            realm.name.clone(),
                        );
                        self.set_toast(format!("正在解析 Realm 地址: {}", realm.name));
                    } else {
                        self.clear_session_data(true);
                        self.net = Some(NetBridge::spawn(
                            realm.host.clone(),
                            realm.port,
                            self.vanilla_modals.realms_session.username.clone(),
                            None,
                            rc_proto::ServerEdition::Java,
                        ));
                        self.set_screen(ScreenState::InGame);
                        self.set_toast(format!("正在连接 Realm: {}", realm.name));
                    }
                }
            }
            UiAction::OpenMultiplayer => {
                self.selected_server_idx = usize::MAX;
                self.vanilla_modals.disconnected_reason = None;
                self.nav_stack.clear();
                self.refresh_server_pings();
                self.set_screen(ScreenState::Multiplayer);
            }
            UiAction::SelectServerRow(pos) => {
                if self.selected_server_idx == pos {
                    let matching: Vec<usize> = self
                        .settings
                        .servers
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| s.edition == self.edition_state.edition)
                        .map(|(i, _)| i)
                        .collect();
                    if let Some(&orig_idx) = matching.get(pos) {
                        self.handle_ui_action(UiAction::ConnectServer(orig_idx), event_loop);
                    }
                } else {
                    self.selected_server_idx = pos;
                }
            }
            UiAction::JoinSelectedServer => {
                let matching: Vec<usize> = self
                    .settings
                    .servers
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.edition == self.edition_state.edition)
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&orig_idx) = matching.get(self.selected_server_idx) {
                    self.handle_ui_action(UiAction::ConnectServer(orig_idx), event_loop);
                }
            }
            UiAction::OpenAddServer => {
                self.server_form_editing_idx = None;
                self.server_form_name = "Minecraft 服务器".to_owned();
                self.server_form_addr = "127.0.0.1:25565".to_owned();
                self.server_form_addr_focused = true;
                self.set_screen(ScreenState::EditServer);
            }
            UiAction::OpenEditServer => {
                let matching: Vec<usize> = self
                    .settings
                    .servers
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.edition == self.edition_state.edition)
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&orig_idx) = matching.get(self.selected_server_idx) {
                    if let Some(srv) = self.settings.servers.get(orig_idx) {
                        self.server_form_editing_idx = Some(orig_idx);
                        self.server_form_name = srv.name.clone();
                        self.server_form_addr = srv.address.clone();
                        self.server_form_addr_focused = true;
                        self.set_screen(ScreenState::EditServer);
                    }
                }
            }
            UiAction::OpenDirectConnect => {
                if self.server_form_addr.trim().is_empty() {
                    self.server_form_addr = "127.0.0.1:25565".to_owned();
                }
                self.server_form_addr_focused = true;
                self.set_screen(ScreenState::DirectConnect);
            }
            UiAction::FocusServerName => {
                self.server_form_addr_focused = false;
            }
            UiAction::FocusServerAddr => {
                self.server_form_addr_focused = true;
            }
            UiAction::ConfirmEditServer => {
                let addr = self.server_form_addr.trim().to_owned();
                if !addr.is_empty() {
                    let name = if self.server_form_name.trim().is_empty() {
                        addr.clone()
                    } else {
                        self.server_form_name.trim().to_owned()
                    };
                    if let Some(orig_idx) = self.server_form_editing_idx.take() {
                        if let Some(srv) = self.settings.servers.get_mut(orig_idx) {
                            srv.name = name;
                            srv.address = addr;
                        }
                    } else {
                        self.settings.servers.push(crate::settings::ServerEntry {
                            name,
                            address: addr,
                            username: self.active_username.clone(),
                            edition: self.edition_state.edition,
                        });
                    }
                    self.settings.save(&self.config_path);
                    self.refresh_server_pings();
                    self.set_screen(ScreenState::Multiplayer);
                }
            }
            UiAction::ConfirmDirectConnect => {
                let addr = self.server_form_addr.trim().to_owned();
                if !addr.is_empty() {
                    let (host, explicit_port) = commands::parse_host_port_explicit(&addr);
                    let display_port = explicit_port.unwrap_or(
                        if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                            19132
                        } else {
                            25565
                        },
                    );
                    self.vanilla_modals.direct_host = host.to_owned();
                    self.vanilla_modals.direct_port = display_port;
                    self.vanilla_modals.direct_explicit_port = explicit_port;
                    self.vanilla_modals.direct_edition = self.edition_state.edition;
                    self.vanilla_modals.disconnected_reason = None;
                    self.vanilla_modals.disconnected_spans = None;
                    self.mp_hud.clear_server_state();
                    self.entities.clear();
                    self.connecting_mp_name = Some(format!("直接连接 ({host}:{display_port})"));
                    self.connecting_mp_status = format!("正在连接至 {host}:{display_port} ...");
                    self.net = Some(NetBridge::spawn_with_explicit_port(
                        host.to_owned(),
                        explicit_port,
                        self.active_username.clone(),
                        None,
                        self.edition_state.edition,
                        std::collections::HashMap::new(),
                        self.active_mojang_session(),
                    ));
                    self.set_screen(ScreenState::ConnectingLocalServer);
                }
            }
            UiAction::DirectConnectLocal => {
                self.vanilla_modals.disconnected_reason = None;
                self.mp_hud.clear_server_state();
                self.entities.clear();
                self.connecting_mp_name = Some("直接连接 (127.0.0.1:25565)".to_owned());
                self.connecting_mp_status = "正在连接至 127.0.0.1:25565 ...".to_owned();
                self.net = Some(NetBridge::spawn_with_session(
                    "127.0.0.1".to_owned(),
                    25565,
                    self.active_username.clone(),
                    None,
                    self.edition_state.edition,
                    std::collections::HashMap::new(),
                    self.active_mojang_session(),
                ));
                self.set_screen(ScreenState::ConnectingLocalServer);
            }
            UiAction::AddDefaultServer => {
                let n = self.settings.servers.len() + 1;
                self.settings.servers.push(crate::settings::ServerEntry {
                    name: format!("Minecraft 服务器 #{n}"),
                    address: "127.0.0.1:25565".to_owned(),
                    username: self.active_username.clone(),
                    edition: self.edition_state.edition,
                });
                self.settings.save(&self.config_path);
                self.refresh_server_pings();
            }
            UiAction::DeleteSelectedServer => {
                let matching: Vec<usize> = self
                    .settings
                    .servers
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.edition == self.edition_state.edition)
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&orig_idx) = matching.get(self.selected_server_idx) {
                    self.settings.servers.remove(orig_idx);
                    self.selected_server_idx = usize::MAX;
                    self.settings.save(&self.config_path);
                    self.refresh_server_pings();
                }
            }
            UiAction::RefreshServers => {
                self.refresh_server_pings();
                self.set_toast("Pinging servers...".to_owned());
            }
            UiAction::ConnectServer(idx) => {
                if let Some(srv) = self.settings.servers.get(idx).cloned() {
                    let (host, explicit_port) = commands::parse_host_port_explicit(&srv.address);
                    let display_port = explicit_port.unwrap_or(
                        if srv.edition == rc_proto::ServerEdition::Bedrock {
                            19132
                        } else {
                            25565
                        },
                    );
                    self.edition_state.switch_to(srv.edition);
                    self.ui_theme = self.edition_state.ui_theme();
                    self.active_username = srv.username.clone();
                    self.vanilla_modals.direct_host = host.to_owned();
                    self.vanilla_modals.direct_port = display_port;
                    self.vanilla_modals.direct_explicit_port = explicit_port;
                    self.vanilla_modals.direct_edition = srv.edition;
                    self.mp_hud.clear_server_state();
                    self.entities.clear();
                    self.vanilla_modals.disconnected_reason = None;
                    self.vanilla_modals.disconnected_spans = None;
                    self.connecting_mp_name =
                        Some(format!("{} ({}:{})", srv.name, host, display_port));
                    self.connecting_mp_status = format!("正在连接至 {host}:{display_port} ...");
                    self.push_chat(format!(
                        "CONNECTING TO {} ({}:{})...",
                        srv.name, host, display_port
                    ));
                    self.net = Some(NetBridge::spawn_with_explicit_port(
                        host.to_owned(),
                        explicit_port,
                        srv.username,
                        None,
                        srv.edition,
                        std::collections::HashMap::new(),
                        self.active_mojang_session(),
                    ));
                    self.set_screen(ScreenState::ConnectingLocalServer);
                }
            }
            UiAction::OpenOnlineOptions => self.push_screen(ScreenState::OnlineOptions),
            UiAction::OpenToLan => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.vanilla_modals.lan_active_port =
                        self.local_server.as_ref().and_then(|s| s.lan_port());
                }
                #[cfg(not(feature = "offline-sandbox"))]
                {
                    self.vanilla_modals.lan_active_port = None;
                }
                self.push_screen(ScreenState::OpenToLan);
            }
            UiAction::CycleLanGameMode => {
                self.vanilla_modals.lan_gamemode = self.vanilla_modals.lan_gamemode.cycle();
            }
            UiAction::ToggleLanCheats => {
                self.vanilla_modals.lan_allow_cheats = !self.vanilla_modals.lan_allow_cheats;
            }
            UiAction::CycleLanPortPreset => {
                self.vanilla_modals.lan_port_preset = match self.vanilla_modals.lan_port_preset {
                    0 => 25565,
                    25565 => 25566,
                    _ => 0,
                };
            }
            UiAction::StartLanWorld => {
                #[cfg(feature = "offline-sandbox")]
                {
                    let gm = self.vanilla_modals.lan_gamemode;
                    let cheats = self.vanilla_modals.lan_allow_cheats;
                    let req_port = (self.vanilla_modals.lan_port_preset > 0)
                        .then_some(self.vanilla_modals.lan_port_preset);
                    let host_player = self.active_username.clone();
                    if let Some(srv) = self.local_server.as_mut() {
                        match srv.open_to_lan(&host_player, gm, cheats, req_port) {
                            Ok(port) => {
                                self.vanilla_modals.lan_active_port = Some(port);
                                let msg = format!(
                                    "已在局域网开放本地世界，端口: {port} (224.0.2.60:4445 广播中)"
                                );
                                self.push_chat(msg.clone());
                                self.set_toast(msg);
                                self.set_screen(ScreenState::InGame);
                            }
                            Err(e) => self.set_toast(e),
                        }
                    } else {
                        self.set_toast("当前未运行本地 Java 单人服务端，无法对局域网开放");
                    }
                }
                #[cfg(not(feature = "offline-sandbox"))]
                {
                    self.set_toast("纯前端模式未内置本地单人服务端，无法对局域网开放");
                }
            }
            // N54 (v223): Visual Asset Setup Wizard actions
            UiAction::RetryAssetSync => {
                self.vanilla_modals.wizard_failed = false;
                self.vanilla_modals.wizard_error = None;
                self.vanilla_modals.wizard_stage = "RETRYING SYNC".to_owned();
                self.vanilla_modals.wizard_detail = "正在重新拉取缺失资源...".to_owned();
                self.spawn_loader();
            }
            UiAction::ToggleWizardProxyEditor => {
                self.vanilla_modals.wizard_proxy_open = !self.vanilla_modals.wizard_proxy_open;
                if self.vanilla_modals.wizard_proxy_open {
                    self.vanilla_modals.wizard_proxy_mode = self.settings.http_proxy_mode.clone();
                    self.vanilla_modals.wizard_proxy_url = self.settings.http_proxy_url.clone();
                }
            }
            UiAction::CycleWizardProxyMode => {
                self.vanilla_modals.wizard_proxy_mode =
                    match self.vanilla_modals.wizard_proxy_mode.as_str() {
                        "auto" => "manual".to_owned(),
                        "manual" => "direct".to_owned(),
                        _ => "auto".to_owned(),
                    };
            }
            UiAction::ApplyWizardProxyAndRetry => {
                self.settings.http_proxy_mode = self.vanilla_modals.wizard_proxy_mode.clone();
                self.settings.http_proxy_url =
                    self.vanilla_modals.wizard_proxy_url.trim().to_owned();
                crate::assets::source::set_configured_proxy_override(
                    self.settings.proxy_override(),
                );
                self.settings.save(&self.config_path);
                self.vanilla_modals.wizard_proxy_open = false;
                self.vanilla_modals.wizard_failed = false;
                self.vanilla_modals.wizard_error = None;
                self.spawn_loader();
            }
            // N59 (v228): Main menu corner multi-account switcher & clear all tokens
            UiAction::ToggleAccountSwitcher => {
                self.vanilla_modals.account_switcher_open =
                    !self.vanilla_modals.account_switcher_open;
            }
            UiAction::SwitchAccountByIndex(idx) => {
                self.vanilla_modals.account_switcher_open = false;
                if let Some(acc) = self.vanilla_modals.saved_accounts.get(idx).cloned() {
                    let cache_path = self
                        .config_path
                        .with_file_name("rustcraft_auth_session.json");
                    self.auth_worker.switch_account(cache_path, acc.uuid);
                    self.set_toast(format!("正在切换账号: {}", acc.username));
                }
            }
            UiAction::ClearAllAuthTokens => {
                self.vanilla_modals.account_switcher_open = false;
                let cache_path = self
                    .config_path
                    .with_file_name("rustcraft_auth_session.json");
                self.auth_worker.clear_all_tokens(cache_path);
                self.vanilla_modals.realms_session = rc_auth::GameSession::offline_dev("Steve");
                self.active_username = "Steve".to_owned();
                self.set_toast("已清除全部本地正版令牌并切换回离线模式");
            }
            UiAction::OpenServerLinksModal => {
                self.vanilla_modals.server_links = self
                    .registry_store
                    .server_links
                    .iter()
                    .map(|e| (e.label.clone(), e.url.clone()))
                    .collect();
                self.vanilla_modals.server_links_open = true;
            }
            UiAction::CloseServerLinksModal => {
                self.vanilla_modals.server_links_open = false;
            }
            UiAction::ChatConfirmOpenUrl => {
                if let Some(url) = self.vanilla_modals.pending_chat_url.take() {
                    if let Some(safe_url) = validate_safe_external_url(&url) {
                        if open_external_url(safe_url) {
                            self.set_toast(format!("Opening link: {safe_url}"));
                        } else {
                            self.set_toast("Failed to open external link".to_owned());
                        }
                    } else {
                        self.set_toast("Blocked unsafe URL".to_owned());
                    }
                }
            }
            UiAction::ChatCopyPendingUrl => {
                if let Some(url) = self.vanilla_modals.pending_chat_url.take() {
                    let _ = crate::platform::clipboard_write(&url);
                    self.set_toast("Copied link to clipboard".to_owned());
                }
            }
            UiAction::ChatCancelOpenUrl => {
                self.vanilla_modals.pending_chat_url = None;
            }
            UiAction::AcceptServerResourcePack => {
                if let Some(prompt) = self.vanilla_modals.resource_pack_prompt.take() {
                    if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(prompt.uuid, 3); // ACCEPTED
                    }
                    self.net_cache.request_resource_pack(
                        prompt.uuid,
                        prompt.url.clone(),
                        prompt.hash,
                    );
                    self.push_chat(format!("[ResourcePack] 已接受资源包: {}", prompt.url));
                    self.set_toast("正在下载/校验服务端资源包...");
                }
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::DeclineServerResourcePack => {
                if let Some(prompt) = self.vanilla_modals.resource_pack_prompt.take() {
                    if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(prompt.uuid, 1); // DECLINED
                    }
                    if prompt.forced {
                        self.net = None;
                        self.net_protocol = None;
                        self.clear_session_data(false);
                        self.block_predictions.clear();
                        let msg = "已拒绝服务器必选资源包，连接已断开。".to_owned();
                        self.vanilla_modals.disconnected_reason = Some(msg.clone());
                        self.vanilla_modals.disconnected_spans = None;
                        self.screen = ScreenState::Multiplayer;
                        self.set_cursor_grab(false);
                        self.set_toast(msg);
                    } else {
                        self.push_chat("[ResourcePack] 已拒绝可选资源包");
                        self.set_cursor_grab(self.screen.captures_cursor());
                    }
                }
            }
            UiAction::ReconnectServer => {
                self.vanilla_modals.disconnected_reason = None;
                self.vanilla_modals.disconnected_spans = None;
                let host = self.vanilla_modals.direct_host.clone();
                let explicit_port = self.vanilla_modals.direct_explicit_port;
                let display_port = explicit_port.unwrap_or(self.vanilla_modals.direct_port);
                let ed = self.vanilla_modals.direct_edition;
                self.edition_state.switch_to(ed);
                self.ui_theme = self.edition_state.ui_theme();
                self.mp_hud.clear_server_state();
                self.entities.clear();
                self.connecting_mp_name = Some(format!("重新连接 ({host}:{display_port})"));
                self.connecting_mp_status = format!("正在重新连接至 {host}:{display_port} ...");
                self.net = Some(NetBridge::spawn_with_explicit_port(
                    host,
                    explicit_port,
                    self.active_username.clone(),
                    None,
                    ed,
                    std::collections::HashMap::new(),
                    self.active_mojang_session(),
                ));
                self.set_screen(ScreenState::ConnectingLocalServer);
            }
            UiAction::CopyServerLink(idx) => {
                if let Some((label, url)) = self.vanilla_modals.server_links.get(idx).cloned() {
                    self.push_chat(format!("[服务器链接] {label}: {url}"));
                    self.set_toast(format!("已输出链接: {label}"));
                }
            }
            UiAction::SocialSetBlockedFilter(blocked_only) => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.social_blocked_only = blocked_only;
            }
            UiAction::CommandBlockCycleMode => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.cmd_block_mode = (self.vanilla_modals.cmd_block_mode + 1) % 3;
            }
            UiAction::CommandBlockToggleConditional => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.cmd_block_conditional =
                    !self.vanilla_modals.cmd_block_conditional;
            }
            UiAction::CommandBlockToggleAlwaysActive => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.cmd_block_always_active =
                    !self.vanilla_modals.cmd_block_always_active;
            }
            UiAction::CommandBlockToggleTrackOutput => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.cmd_block_track_output =
                    !self.vanilla_modals.cmd_block_track_output;
            }
            UiAction::CommandBlockCommit => {
                self.audio.play(SoundEvent::UiClick);
                let pos = self.vanilla_modals.cmd_block_pos;
                if let Some(net) = &self.net {
                    net.send_set_command_block(
                        pos[0],
                        pos[1],
                        pos[2],
                        self.vanilla_modals.cmd_block_command.clone(),
                        self.vanilla_modals.cmd_block_mode,
                        self.vanilla_modals.cmd_block_track_output,
                        self.vanilla_modals.cmd_block_conditional,
                        self.vanilla_modals.cmd_block_always_active,
                    );
                }
                self.block_entities.command_blocks.insert(
                    pos,
                    crate::block_entities::CommandBlockData {
                        command: self.vanilla_modals.cmd_block_command.clone(),
                        mode: self.vanilla_modals.cmd_block_mode.clamp(0, 2),
                        conditional: self.vanilla_modals.cmd_block_conditional,
                        always_active: self.vanilla_modals.cmd_block_always_active,
                        track_output: self.vanilla_modals.cmd_block_track_output,
                        last_output: self.vanilla_modals.cmd_block_last_output.clone(),
                    },
                );
                self.vanilla_modals.cmd_block_open = false;
                self.set_cursor_grab(true);
                self.set_toast("已发送命令方块更新");
            }
            UiAction::CommandBlockCancel => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.cmd_block_open = false;
                self.set_cursor_grab(true);
            }
            UiAction::StructureBlockCycleMode => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.struct_block_mode =
                    (self.vanilla_modals.struct_block_mode + 1) % 4;
            }
            UiAction::StructureBlockCycleRotation => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.struct_block_rotation =
                    (self.vanilla_modals.struct_block_rotation + 1) % 4;
            }
            UiAction::StructureBlockCycleMirror => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.struct_block_mirror =
                    (self.vanilla_modals.struct_block_mirror + 1) % 3;
            }
            UiAction::StructureBlockToggleIgnoreEntities => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.struct_block_ignore_entities =
                    !self.vanilla_modals.struct_block_ignore_entities;
            }
            UiAction::StructureBlockToggleShowBounds => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.struct_block_show_bounds =
                    !self.vanilla_modals.struct_block_show_bounds;
            }
            UiAction::StructureBlockCommit(update_type) => {
                self.audio.play(SoundEvent::UiClick);
                let payload = self
                    .vanilla_modals
                    .build_structure_block_update(update_type);
                let sb_pos = [payload.x, payload.y, payload.z];
                self.block_entities.structure_blocks.insert(
                    sb_pos,
                    crate::block_entities::StructureBlockData {
                        name: payload.name.clone(),
                        mode: payload.mode,
                        offset: payload.offset,
                        size: payload.size,
                        mirror: payload.mirror,
                        rotation: payload.rotation,
                        metadata: payload.metadata.clone(),
                        integrity: payload.integrity,
                        seed: payload.seed,
                        ignore_entities: payload.ignore_entities,
                        show_air: payload.show_air,
                        show_bounds: payload.show_bounding_box,
                        strict: payload.strict,
                    },
                );
                if let Some(net) = &self.net {
                    net.send_set_structure_block(payload);
                }
                self.vanilla_modals.struct_block_open = false;
                self.set_cursor_grab(true);
                self.set_toast("已发送结构方块更新");
            }
            UiAction::StructureBlockCancel => {
                self.audio.play(SoundEvent::UiClick);
                self.vanilla_modals.struct_block_open = false;
                self.set_cursor_grab(true);
            }
            UiAction::ToggleMutePlayer(name_hash) => {
                self.audio.play(SoundEvent::UiClick);
                let matched = self
                    .mp_hud
                    .players
                    .values()
                    .find(|p| crate::ui::vanilla_modals::player_name_hash(&p.name) == name_hash)
                    .map(|p| p.name.clone())
                    .or_else(|| {
                        self.vanilla_modals
                            .muted_players
                            .iter()
                            .find(|name| {
                                crate::ui::vanilla_modals::player_name_hash(name) == name_hash
                            })
                            .cloned()
                    });
                if let Some(name) = matched {
                    let muted = self.vanilla_modals.toggle_mute(&name);
                    if let Some((&uuid, _)) = self
                        .mp_hud
                        .players
                        .iter()
                        .find(|(_, info)| info.name.eq_ignore_ascii_case(&name))
                    {
                        if muted {
                            self.vanilla_modals.muted_uuids.insert(uuid);
                        } else {
                            self.vanilla_modals.muted_uuids.remove(&uuid);
                        }
                    }
                    let mut persisted: Vec<String> =
                        self.vanilla_modals.muted_players.iter().cloned().collect();
                    persisted.sort_by_key(|n| n.to_ascii_lowercase());
                    self.settings.muted_players = persisted;
                    let mut persisted_uuids: Vec<[u8; 16]> =
                        self.vanilla_modals.muted_uuids.iter().copied().collect();
                    persisted_uuids.sort_unstable();
                    self.settings.muted_uuids = persisted_uuids;
                    self.settings.save(&self.config_path);
                    self.set_toast(if muted {
                        format!("已屏蔽玩家聊天: {name}")
                    } else {
                        format!("已解除屏蔽: {name}")
                    });
                }
            }
            UiAction::SocialScroll(delta) => {
                let online_names: Vec<String> = self
                    .mp_hud
                    .players
                    .values()
                    .map(|p| p.name.clone())
                    .collect();
                let total = crate::ui::screens::social::filter_social_players(
                    &online_names,
                    &self.vanilla_modals.muted_players,
                    &self.vanilla_modals.social_search,
                    self.vanilla_modals.social_blocked_only,
                )
                .len();
                self.vanilla_modals.scroll_social(delta, total);
            }
            other => return Some(other),
        }
        None
    }

    /// Menu navigation, singleplayer worlds, controls/audio, inventory, stations, books & signs.
    fn handle_menu_nav_action(&mut self, action: UiAction, event_loop: &ActiveEventLoop) {
        match action {
            UiAction::PlaySingleplayer => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                    self.world_search.clear();
                    self.world_scroll = 0;
                    if self.selected_world_idx >= self.local_worlds.len() {
                        self.selected_world_idx = 0;
                    }
                }
                self.nav_stack.clear();
                self.set_screen(ScreenState::SingleplayerWorlds);
            }
            UiAction::OpenCreateWorld => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.create_world_draft = local_server::LocalWorldConfig::default();
                    self.create_world_seed_focused = false;
                    self.set_screen(ScreenState::CreateWorld);
                }
            }
            UiAction::SelectWorldRow(_idx) =>
            {
                #[cfg(feature = "offline-sandbox")]
                if _idx < self.local_worlds.len() {
                    self.selected_world_idx = _idx;
                }
            }
            UiAction::PlaySelectedWorld => {
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    self.launch_local_java_world(world.config);
                } else {
                    self.create_world_draft = local_server::LocalWorldConfig::default();
                    self.create_world_seed_focused = false;
                    self.set_screen(ScreenState::CreateWorld);
                }
            }
            UiAction::DeleteSelectedWorld => {
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx) {
                    self.pending_delete_world = Some(world.config.display_name.clone());
                }
            }
            UiAction::ConfirmDeleteWorld => {
                self.pending_delete_world = None;
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    match local_server::delete_local_world(
                        &self.assets_root,
                        &world.config.folder_name,
                    ) {
                        Ok(()) => {
                            self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                            if self.selected_world_idx >= self.local_worlds.len()
                                && self.selected_world_idx > 0
                            {
                                self.selected_world_idx -= 1;
                            }
                            self.set_toast(format!("已删除世界: {}", world.config.display_name));
                        }
                        Err(e) => self.set_toast(e),
                    }
                }
            }
            UiAction::CancelDeleteWorld => {
                self.pending_delete_world = None;
            }
            UiAction::CycleNewWorldGameMode => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.create_world_draft.gamemode = self.create_world_draft.gamemode.cycle();
                }
            }
            UiAction::CycleNewWorldDifficulty => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.create_world_draft.difficulty = self.create_world_draft.difficulty.cycle();
                }
            }
            UiAction::ToggleNewWorldCheats => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.create_world_draft.allow_cheats = !self.create_world_draft.allow_cheats;
                }
            }
            UiAction::FocusNewWorldName => {
                self.create_world_seed_focused = false;
            }
            UiAction::FocusNewWorldSeed => {
                self.create_world_seed_focused = true;
            }
            UiAction::ConfirmCreateWorld => {
                #[cfg(feature = "offline-sandbox")]
                {
                    let worlds_dir = self.assets_root.join("server").join("worlds");
                    let mut cfg = self.create_world_draft.clone();
                    if cfg.display_name.trim().is_empty() {
                        cfg.display_name = "新的世界".to_owned();
                    }
                    cfg.folder_name =
                        local_server::sanitize_world_folder(&cfg.display_name, &worlds_dir);
                    self.launch_local_java_world(cfg);
                }
            }
            UiAction::CancelLocalServer => {
                if self.connecting_mp_name.take().is_some() {
                    self.connecting_mp_status.clear();
                    self.net = None;
                    self.set_screen(ScreenState::Multiplayer);
                } else {
                    self.stop_local_singleplayer_backend();
                    #[cfg(feature = "offline-sandbox")]
                    {
                        self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                    }
                    self.set_screen(ScreenState::SingleplayerWorlds);
                }
            }
            UiAction::ResumeGame => self.set_screen(ScreenState::InGame),
            UiAction::OpenMainMenu => {
                self.stop_local_singleplayer_backend();
                self.nav_stack.clear();
                self.set_screen(ScreenState::MainMenu);
            }
            UiAction::BackScreen => {
                self.pop_screen();
            }
            UiAction::Noop => {}
            UiAction::QuitGame => {
                self.stop_local_singleplayer_backend();
                event_loop.exit();
            }
            UiAction::OpenMusicSounds => {
                self.push_screen(ScreenState::MusicSounds);
            }
            UiAction::OpenControls => {
                self.keybind_listening = None;
                self.push_screen(ScreenState::Controls);
            }
            UiAction::OpenMouseSettings => {
                self.push_screen(ScreenState::MouseSettings);
            }
            UiAction::OpenKeyBinds => {
                self.keybind_listening = None;
                self.push_screen(ScreenState::KeyBinds);
            }
            UiAction::AudioClickOption(opt_id) => {
                self.settings.audio.apply_option_click(opt_id);
                self.audio.apply_settings(&self.settings.audio);
                if opt_id == 12 {
                    self.audio.reload_device();
                    self.set_toast("音频输出设备已热重载");
                }
                self.subtitles.enabled = self.settings.audio.show_subtitles;
                self.persist_settings();
            }
            UiAction::AudioResetDefaults => {
                self.settings.audio = crate::settings::AudioSettings::default();
                self.audio.apply_settings(&self.settings.audio);
                self.subtitles.enabled = self.settings.audio.show_subtitles;
                self.persist_settings();
                self.set_toast("音频与 3D 音效设置已重置为默认");
            }
            UiAction::ControlsClickOption(opt_id) => {
                self.settings.controls.apply_option_click(opt_id);
                if !self.settings.controls.sneak_toggle {
                    self.sneak_toggled_on = false;
                }
                if !self.settings.controls.sprint_toggle {
                    self.sprint_toggled_on = false;
                }
                self.persist_settings();
            }
            UiAction::KeyBindStartCapture(idx) => {
                let i = idx as usize;
                if self.keybind_listening == Some(i) {
                    self.keybind_listening = None;
                } else if i < crate::settings::KEYBIND_COUNT {
                    self.keybind_listening = Some(i);
                }
            }
            UiAction::KeyBindResetOne(idx) => {
                self.keybind_listening = None;
                self.settings.controls.reset_one(idx as usize);
                self.persist_settings();
            }
            UiAction::KeyBindResetAll => {
                self.keybind_listening = None;
                self.settings.controls.reset_all();
                self.persist_settings();
                self.set_toast("所有按键绑定已重置为默认");
            }
            UiAction::KeyBindScroll(delta) => {
                let max_scroll = (crate::settings::KEYBIND_COUNT + 4).saturating_sub(8);
                if delta < 0 {
                    self.keybind_scroll = self.keybind_scroll.saturating_sub((-delta) as usize);
                } else {
                    self.keybind_scroll = (self.keybind_scroll + delta as usize).min(max_scroll);
                }
            }
            UiAction::DestroyHeldItem => {
                if self.net.is_some() {
                    if self.inventory.cursor_item.is_some() {
                        self.dispatch_container_click(-999, 0, 0);
                    } else if let Some(net) = self.net.as_ref() {
                        net.send_drop_item(true);
                    }
                } else if self.inventory.cursor_item.take().is_some() {
                    self.set_toast("已销毁手持物品".to_owned());
                } else {
                    let slot = self.inventory.selected_slot;
                    if self.inventory.hotbar[slot].take().is_some() {
                        self.set_toast("已销毁快捷栏物品".to_owned());
                    }
                }
            }
            UiAction::ToggleRecipeBook => {
                self.inventory.recipe_book_panel.open = !self.inventory.recipe_book_panel.open;
                if !self.inventory.recipe_book_panel.open {
                    self.inventory.recipe_book_panel.search_focused = false;
                }
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.recipe_book.open = self.inventory.recipe_book_panel.open;
                    if !self.recipe_book.open {
                        self.recipe_book.search_focused = false;
                    }
                }
                let tx = self.inventory.prepare_recipe_book_settings_tx(
                    self.inventory.recipe_book_panel.open,
                    self.inventory.recipe_book_panel.craftable_only,
                );
                if let Some(net) = self.net.as_ref() {
                    net.send_recipe_book_change_settings(tx.book_id, tx.open, tx.filtered);
                }
                self.set_toast(if self.inventory.recipe_book_panel.open {
                    "配方书: 开"
                } else {
                    "配方书: 关"
                });
            }
            UiAction::RecipeBookCategory(idx) => {
                #[cfg(feature = "bedrock-experimental")]
                if let Some(&cat) = ui::bedrock_recipe_book::RecipeCategory::ALL.get(idx) {
                    self.recipe_book.category = cat;
                    self.recipe_book.cursor = 0;
                    self.recipe_book.search_focused = false;
                }
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = idx;
            }
            UiAction::RecipeBookToggleCraftable => {
                self.inventory.recipe_book_panel.craftable_only =
                    !self.inventory.recipe_book_panel.craftable_only;
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.recipe_book.craftable_only =
                        self.inventory.recipe_book_panel.craftable_only;
                    self.recipe_book.cursor = 0;
                }
                let tx = self.inventory.prepare_recipe_book_settings_tx(
                    self.inventory.recipe_book_panel.open,
                    self.inventory.recipe_book_panel.craftable_only,
                );
                if let Some(net) = self.net.as_ref() {
                    net.send_recipe_book_change_settings(tx.book_id, tx.open, tx.filtered);
                }
                self.set_toast(if self.inventory.recipe_book_panel.craftable_only {
                    "配方筛选: 仅显示可合成"
                } else {
                    "配方筛选: 显示全部"
                });
            }
            UiAction::RecipeBookFocusSearch => {
                self.inventory.recipe_book_panel.search_focused = true;
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.recipe_book.search_focused = true;
                }
            }
            UiAction::PlaceServerRecipe {
                recipe_id,
                craft_idx,
                make_all,
            } => {
                if let Some(net) = self.net.as_ref() {
                    let wid = self.inventory.current_window_id();
                    net.send_place_recipe(wid, recipe_id, make_all);
                    self.set_toast(if make_all {
                        format!("已请求一键摆放全部配方 #{recipe_id}")
                    } else {
                        format!("已请求摆放配方 #{recipe_id}")
                    });
                } else if let Some(ci) = craft_idx {
                    let res = if make_all {
                        self.inventory.craft_recipe_all(ci)
                    } else {
                        self.inventory.craft_recipe(ci)
                    };
                    if let Some(msg) = res {
                        self.set_toast(msg.clone());
                        self.push_chat(msg);
                        self.held_label_timer = Instant::now();
                    } else {
                        self.set_toast("合成材料不足");
                    }
                }
            }
            UiAction::CraftRecipeAll(r_idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_place_recipe(self.inventory.current_window_id(), r_idx as i32, true);
                    self.set_toast("Sent recipe request to server");
                } else if let Some(msg) = self.inventory.craft_recipe_all(r_idx) {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.held_label_timer = Instant::now();
                } else {
                    self.set_toast("Missing crafting ingredients");
                }
            }
            UiAction::SplitHotbarSlot(slot) => {
                let proto_slot = self
                    .protocol_slot_for_action(UiAction::SelectHotbarSlot(slot))
                    .unwrap_or((36 + slot) as i16);
                self.dispatch_container_click(proto_slot, 1, 0);
                #[cfg(feature = "bedrock-experimental")]
                if let Some(net) = self.net.as_ref() {
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(
                            self.inventory.current_state_id(),
                            slot as u8,
                            (slot as u8 + 9) % 36,
                            1,
                        );
                    }
                }
            }
            UiAction::QuickMoveHotbarSlot(slot) => {
                let proto_slot = self
                    .protocol_slot_for_action(UiAction::SelectHotbarSlot(slot))
                    .unwrap_or((36 + slot) as i16);
                self.dispatch_container_click(proto_slot, 0, 1);
                #[cfg(feature = "bedrock-experimental")]
                if let Some(net) = self.net.as_ref() {
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(
                            self.inventory.current_state_id(),
                            slot as u8,
                            (slot as u8 + 9) % 36,
                            64,
                        );
                    }
                }
            }
            UiAction::ClickStorageSlot(slot) => {
                let shift = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                let proto_slot = self
                    .protocol_slot_for_action(UiAction::ClickStorageSlot(slot))
                    .unwrap_or((9 + slot) as i16);
                self.dispatch_container_click(proto_slot, 0, if shift { 1 } else { 0 });
                #[cfg(feature = "bedrock-experimental")]
                if let Some(net) = self.net.as_ref() {
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(
                            self.inventory.current_state_id(),
                            (9 + slot) as u8,
                            (slot % 9) as u8,
                            64,
                        );
                    }
                }
            }
            UiAction::ClickArmorSlot(row) => {
                let shift = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                if let Some(proto_slot) =
                    self.protocol_slot_for_action(UiAction::ClickArmorSlot(row))
                {
                    self.dispatch_container_click(proto_slot, 0, if shift { 1 } else { 0 });
                }
            }
            UiAction::ClickOffhandSlot => {
                let shift = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                if let Some(proto_slot) = self.protocol_slot_for_action(UiAction::ClickOffhandSlot)
                {
                    self.dispatch_container_click(proto_slot, 0, if shift { 1 } else { 0 });
                }
            }
            UiAction::ExecuteTrade(idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_select_trade(idx as i32);
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast(format!("SENT TRADE #{} TO SERVER", idx + 1));
                } else if let Some(msg) = self.inventory.execute_villager_trade(idx) {
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                } else {
                    self.set_toast("NOT ENOUGH ITEMS TO TRADE!");
                }
            }
            UiAction::BrewPotion(idx) => {
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(
                        wid,
                        self.remote_window_state_id,
                        (idx as i16).clamp(0, 3),
                        0,
                        0,
                    );
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast("SENT BREWING REQUEST TO SERVER");
                } else if let Some(msg) = self.inventory.brew_potion(idx) {
                    self.audio.play(SoundEvent::Drink);
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                } else {
                    self.set_toast("NEED BLAZE POWDER + REAGENT!");
                }
            }
            UiAction::Respawn => {
                if let Some(net) = self.net.as_ref() {
                    net.send_respawn();
                } else {
                    let [sx, sy, sz] = self.spawn_point;
                    self.player = PlayerState::spawn_at(SimVec3::new(sx, sy, sz));
                    self.camera.pos = Vec3::new(sx as f32, sy as f32 + 1.62, sz as f32);
                }
                self.inventory.health = 20.0;
                self.inventory.hunger = 20.0;
                self.inventory.saturation = 5.0;
                self.inventory.air = 20.0;
                self.damage_flash = 0.0;
                self.set_screen(ScreenState::InGame);
                self.set_toast("Respawned".to_owned());
            }
            UiAction::ToggleGamemode => self.toggle_gamemode(),
            UiAction::CycleWeather => {
                if self.net.is_none() {
                    let w = self.weather.cycle();
                    self.set_toast(format!("Weather -> {}", w.label()));
                } else {
                    self.set_toast("天气由服务器权威控制".to_owned());
                }
            }
            UiAction::SaveWorld => self.save_world(),
            UiAction::SelectTab(tab) => {
                self.inventory.active_tab = tab;
                self.inventory.creative_scroll_row = 0;
            }
            UiAction::EquipCatalogItem(cat_idx) => {
                if self.net.is_none() {
                    self.inventory.equip_catalog_item(cat_idx);
                    self.held_label_timer = Instant::now();
                } else {
                    self.set_toast("联机物品栏由服务器权威控制".to_owned());
                }
            }
            UiAction::SelectHotbarSlot(slot) => {
                if matches!(
                    self.screen,
                    ScreenState::Inventory
                        | ScreenState::CraftingTable
                        | ScreenState::Furnace
                        | ScreenState::Chest
                ) {
                    let proto_slot = self
                        .protocol_slot_for_action(UiAction::SelectHotbarSlot(slot))
                        .unwrap_or((36 + slot) as i16);
                    self.dispatch_container_click(proto_slot, 0, 0);
                } else {
                    self.inventory.selected_slot = slot;
                }
                self.held_label_timer = Instant::now();
            }
            UiAction::CraftRecipe(r_idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_place_recipe(self.remote_window_id.unwrap_or(0), r_idx as i32, false);
                } else if let Some(msg) = self.inventory.craft_recipe(r_idx) {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.held_label_timer = Instant::now();
                } else {
                    self.set_toast("Missing crafting ingredients");
                }
            }
            UiAction::FurnaceLoadInput => {
                if self.net.is_some() {
                    let hotbar_slot = self.inventory.selected_slot;
                    let proto_slot = self
                        .protocol_slot_for_action(UiAction::SelectHotbarSlot(hotbar_slot))
                        .unwrap_or((30 + hotbar_slot) as i16);
                    self.dispatch_container_click(proto_slot, 0, 1);
                } else if let Some(msg) = self.inventory.furnace_load_input_from_selected() {
                    self.set_toast(msg);
                } else {
                    self.set_toast("Hold Raw Iron, Raw Gold, Sand, or Cobble to smelt");
                }
            }
            UiAction::FurnaceLoadFuel => {
                if self.net.is_some() {
                    let hotbar_slot = self.inventory.selected_slot;
                    let proto_slot = self
                        .protocol_slot_for_action(UiAction::SelectHotbarSlot(hotbar_slot))
                        .unwrap_or((30 + hotbar_slot) as i16);
                    self.dispatch_container_click(proto_slot, 0, 1);
                } else if let Some(msg) = self.inventory.furnace_load_fuel() {
                    self.set_toast(msg);
                } else {
                    self.set_toast("No Coal, Logs, Planks, or Sticks for fuel");
                }
            }
            UiAction::FurnaceTakeOutput => {
                if self.net.is_some() {
                    self.dispatch_container_click(2, 0, 1);
                } else if let Some(msg) = self.inventory.furnace_take_output() {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                }
            }
            UiAction::OpenOptions => self.push_screen(ScreenState::Options),
            UiAction::OpenSkinCustomization => self.push_screen(ScreenState::SkinCustomization),
            UiAction::OpenChatSettings => self.push_screen(ScreenState::ChatSettings),
            UiAction::OpenAccessibilitySettings => {
                self.push_screen(ScreenState::AccessibilitySettings)
            }
            UiAction::OpenCreditsAttribution => self.push_screen(ScreenState::CreditsAttribution),
            // N57 (v226): Singleplayer World Manager actions
            UiAction::OpenEditWorld => {
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    self.vanilla_modals.edit_world_folder = world.config.folder_name;
                    self.vanilla_modals.edit_world_name = world.config.display_name;
                    self.vanilla_modals.edit_world_status.clear();
                    self.set_screen(ScreenState::EditWorld);
                }
            }
            UiAction::SaveEditWorldName => {
                #[cfg(feature = "offline-sandbox")]
                {
                    let folder = self.vanilla_modals.edit_world_folder.clone();
                    let name = self.vanilla_modals.edit_world_name.clone();
                    match local_server::rename_local_world(&self.assets_root, &folder, &name) {
                        Ok(()) => {
                            self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                            self.set_toast(format!("已重命名世界为: {name}"));
                            self.set_screen(ScreenState::SingleplayerWorlds);
                        }
                        Err(e) => {
                            self.vanilla_modals.edit_world_status = e.clone();
                            self.set_toast(e);
                        }
                    }
                }
            }
            UiAction::BackupSelectedWorld => {
                #[cfg(feature = "offline-sandbox")]
                {
                    let folder = self.vanilla_modals.edit_world_folder.clone();
                    match local_server::backup_local_world(&self.assets_root, &folder) {
                        Ok((path, bytes)) => {
                            let kb = bytes as f64 / 1024.0;
                            let msg = format!(
                                "备份已保存: {} ({:.1} KB)",
                                path.file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("backup.zip"),
                                kb
                            );
                            self.vanilla_modals.edit_world_status = msg.clone();
                            self.set_toast(msg);
                        }
                        Err(e) => {
                            self.vanilla_modals.edit_world_status = e.clone();
                            self.set_toast(e);
                        }
                    }
                }
            }
            UiAction::OpenSelectedWorldFolder => {
                let folder = self.vanilla_modals.edit_world_folder.clone();
                let dir = self.assets_root.join("server").join("worlds").join(folder);
                match crate::platform::open_directory_in_file_manager(&dir) {
                    Ok(()) => {
                        self.vanilla_modals.edit_world_status = "已打开世界文件夹".to_owned();
                    }
                    Err(e) => {
                        self.vanilla_modals.edit_world_status = e.clone();
                        self.set_toast(e);
                    }
                }
            }
            UiAction::RecreateSelectedWorld => {
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    let worlds_dir = self.assets_root.join("server").join("worlds");
                    self.create_world_draft =
                        local_server::recreate_local_world_config(&world.config, &worlds_dir);
                    self.create_world_seed_focused = false;
                    self.set_screen(ScreenState::CreateWorld);
                    self.set_toast("已复用原世界种子与规则，确认即可创建新世界");
                }
            }
            UiAction::OpenAdvancementsModal => {
                self.vanilla_modals.advancements_open = false;
                self.vanilla_modals.advancements_pan = [0.0, 0.0];
                self.vanilla_modals.advancements_dragging = false;
                self.push_screen(ScreenState::Advancements);
            }
            UiAction::OpenStatisticsModal => {
                self.vanilla_modals.advancements_open = false;
                self.vanilla_modals.statistics_scroll = 0;
                self.push_screen(ScreenState::Statistics);
            }
            UiAction::AdvancementsSelectTab(ti) => {
                self.vanilla_modals.advancements_tab = ti % 5;
                self.vanilla_modals.advancements_pan = [0.0, 0.0];
            }
            UiAction::StatisticsSelectCategory(ci) => {
                self.vanilla_modals.statistics_category = ci % 4;
                self.vanilla_modals.statistics_scroll = 0;
            }
            UiAction::SignSelectLine(line_idx) => {
                self.vanilla_modals.sign_active_line = line_idx.min(3);
            }
            UiAction::SignDone => {
                if self.vanilla_modals.sign_editor_open {
                    if let Some(net) = &self.net {
                        let p = self.vanilla_modals.sign_pos;
                        net.send_sign_update(
                            p[0],
                            p[1],
                            p[2],
                            self.vanilla_modals.sign_is_front,
                            self.vanilla_modals.sign_lines.clone(),
                        );
                    }
                    self.vanilla_modals.sign_editor_open = false;
                    self.set_cursor_grab(self.screen.captures_cursor());
                }
            }
            UiAction::BookPrevPage => {
                self.vanilla_modals.book_page_idx =
                    self.vanilla_modals.book_page_idx.saturating_sub(1);
            }
            UiAction::BookNextPage => {
                let max_p = self.vanilla_modals.book_pages.len().saturating_sub(1);
                self.vanilla_modals.book_page_idx =
                    (self.vanilla_modals.book_page_idx + 1).min(max_p);
            }
            UiAction::BookSetPage(p_idx) => {
                let max_p = self.vanilla_modals.book_pages.len().saturating_sub(1);
                self.vanilla_modals.book_page_idx = p_idx.min(max_p);
            }
            UiAction::BookClickCommand(cidx) => {
                let raw_page = self
                    .vanilla_modals
                    .book_pages
                    .get(self.vanilla_modals.book_page_idx)
                    .map(|s| s.as_str())
                    .unwrap_or("");
                if let Some(cmd) = ui::vanilla_modals::extract_book_page_command_at(raw_page, cidx)
                {
                    let clean = cmd.strip_prefix('/').unwrap_or(&cmd);
                    if let Some(net) = &self.net {
                        net.send_chat(format!("/{clean}"));
                    }
                    self.push_chat(format!("[书本指令] /{clean}"));
                }
                self.vanilla_modals.book_open = false;
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::BookAddPage => {
                if self.vanilla_modals.book_editable && self.vanilla_modals.book_pages.len() < 100 {
                    self.vanilla_modals.book_pages.push(String::new());
                    self.vanilla_modals.book_page_idx = self.vanilla_modals.book_pages.len() - 1;
                }
            }
            UiAction::BookStartSign => {
                if self.vanilla_modals.book_editable {
                    self.vanilla_modals.book_signing = true;
                }
            }
            UiAction::BookSignCancel => {
                self.vanilla_modals.book_signing = false;
            }
            UiAction::BookSignConfirm => {
                if self.vanilla_modals.book_editable {
                    let title = if self.vanilla_modals.book_title.trim().is_empty() {
                        "未命名成书".to_owned()
                    } else {
                        self.vanilla_modals.book_title.trim().to_owned()
                    };
                    if let Some(net) = &self.net {
                        net.send_edit_book(
                            self.vanilla_modals.book_slot,
                            self.vanilla_modals.book_pages.clone(),
                            Some(title.clone()),
                        );
                    }
                    self.vanilla_modals.book_signing = false;
                    self.vanilla_modals.book_editable = false;
                    self.vanilla_modals.book_open = false;
                    self.set_cursor_grab(self.screen.captures_cursor());
                    self.set_toast(format!("已署名成书: {title}"));
                }
            }
            UiAction::BookSaveDone => {
                if self.vanilla_modals.book_editable {
                    if let Some(net) = &self.net {
                        net.send_edit_book(
                            self.vanilla_modals.book_slot,
                            self.vanilla_modals.book_pages.clone(),
                            None,
                        );
                    }
                }
                self.vanilla_modals.book_open = false;
                self.vanilla_modals.book_signing = false;
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::BookClose => {
                if let Some(wid) = self.vanilla_modals.book_lectern_window_id.take() {
                    if let Some(net) = &self.net {
                        net.send_container_close(wid);
                    }
                }
                self.vanilla_modals.book_open = false;
                self.vanilla_modals.book_signing = false;
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::LecternTakeBook => {
                if let Some(wid) = self.vanilla_modals.book_lectern_window_id.take() {
                    if let Some(net) = &self.net {
                        net.send_container_button_click(wid, 3);
                    }
                }
                self.vanilla_modals.book_open = false;
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::OpenLanguage => {
                self.language_search.clear();
                self.language_scroll = 0;
                self.push_screen(ScreenState::Language);
            }
            UiAction::SelectLanguage(idx) => {
                if let Some(lang) = crate::i18n::SUPPORTED_LANGUAGES.get(idx) {
                    let _ = crate::i18n::reload_global_vanilla_base(&self.assets_root, lang.code);
                    if let Some(ref jar_path) = self.launch.jar_override {
                        let _ = crate::i18n::overlay_from_zip(jar_path);
                    }
                    self.sync_client_information_to_server();
                    self.persist_settings();
                    self.set_toast(format!(
                        "{}: {}",
                        crate::i18n::t("options.language.title"),
                        lang.native_name
                    ));
                }
            }
            UiAction::CycleSensitivity => {
                self.mouse_sens = if self.mouse_sens < 0.8 {
                    1.0
                } else if self.mouse_sens < 1.3 {
                    1.5
                } else {
                    0.6
                };
                self.persist_settings();
                self.set_toast(format!("Sensitivity -> {:.1}x", self.mouse_sens));
            }
            UiAction::ToggleMusic => {
                let on = self.audio.toggle_music();
                self.persist_settings();
                self.set_toast(format!("Music: {}", if on { "ON" } else { "PAUSED" }));
            }
            UiAction::ChestTakeSlot(idx) => {
                let quick_move = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                if self.inventory.active_container.is_some() || self.net.is_some() {
                    self.dispatch_container_click(idx as i16, 0, if quick_move { 1 } else { 0 });
                } else if let Some(msg) = self.chests.take_slot(idx, &mut self.inventory) {
                    self.set_toast(msg);
                }
            }
            UiAction::ContainerSlotClick(idx) => {
                let quick_move = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                if self.inventory.active_container.is_some() || self.net.is_some() {
                    self.dispatch_container_click(idx as i16, 0, if quick_move { 1 } else { 0 });
                }
            }
            UiAction::ChestStoreHeld => {
                if self.net.is_some() {
                    let hotbar_slot = self.inventory.selected_slot;
                    if let Some(proto_slot) =
                        self.protocol_slot_for_action(UiAction::SelectHotbarSlot(hotbar_slot))
                    {
                        self.dispatch_container_click(proto_slot, 0, 1);
                    }
                } else if let Some(msg) = self.chests.store_selected(&mut self.inventory) {
                    self.set_toast(msg);
                } else {
                    self.set_toast("Select a hotbar item or free a chest slot");
                }
            }
            UiAction::StationAction(act_id) => {
                self.audio.play(SoundEvent::UiClick);
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(1);
                    match act_id {
                        1 => {
                            let rename = if !self.vanilla_modals.anvil_rename.is_empty() {
                                self.vanilla_modals.anvil_rename.clone()
                            } else {
                                self.inventory.selected_item_name().to_owned()
                            };
                            net.send_rename_item(rename.clone());
                            net.send_container_click(wid, self.remote_window_state_id, 2, 0, 0);
                            self.set_toast(format!("已发送铁砧操作至服务端: {rename}"));
                        }
                        2 => {
                            net.send_container_click(wid, self.remote_window_state_id, 2, 0, 0);
                            self.set_toast("已发送砂轮操作至服务端");
                        }
                        10..=12 => {
                            let btn = act_id - 10;
                            net.send_container_button_click(wid, btn);
                            self.set_toast(format!("已发送附魔选项 #{} 至服务端", btn + 1));
                        }
                        20..=22 => {
                            let btn = act_id - 20;
                            net.send_container_button_click(wid, btn);
                            self.set_toast(format!("已发送切石机配方 #{} 至服务端", btn + 1));
                        }
                        30..=32 => {
                            let btn = act_id - 30;
                            net.send_container_button_click(wid, btn);
                            self.set_toast(format!("已发送织布机图案 #{} 至服务端", btn + 1));
                        }
                        40..=43 => {
                            // Official Java 26.4.1 `minecraft:mob_effect` registry IDs (0-based)
                            let (eff_id, lbl) = match act_id {
                                40 => (0, "迅捷"),
                                41 => (2, "急迫"),
                                42 => (9, "生命恢复"),
                                _ => (7, "跳跃提升"),
                            };
                            net.send_set_beacon(Some(eff_id), None);
                            self.set_toast(format!("已发送信标主效果至服务端: {lbl}"));
                        }
                        50..=58 => {
                            let slot = (act_id - 50) as usize;
                            if let Some(tx) = self.inventory.toggle_crafter_slot_tx(slot) {
                                net.send_container_slot_state_changed(
                                    tx.slot_id,
                                    tx.window_id,
                                    tx.enabled,
                                );
                                self.set_toast(format!(
                                    "合成器槽位 {} 已{}",
                                    slot + 1,
                                    if tx.enabled { "启用" } else { "锁定" }
                                ));
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                match act_id {
                    1 => {
                        if let Some(msg) = self.inventory.anvil_repair_selected() {
                            self.set_toast(msg);
                        } else {
                            self.set_toast("请手持工具并确保至少有 1 级经验");
                        }
                    }
                    2 => {
                        if let Some(msg) = self.inventory.grindstone_disenchant() {
                            self.set_toast(msg);
                        } else {
                            self.set_toast("当前没有可祛除的附魔");
                        }
                    }
                    10..=12 => {
                        let tier = act_id - 9;
                        if let Some(msg) = self.inventory.enchant_tier(tier) {
                            self.set_toast(msg);
                        } else {
                            self.set_toast(format!(
                                "经验或青金石不足：需要 {tier} 级经验与 {tier} 个青金石"
                            ));
                        }
                    }
                    20..=22 => {
                        let target = match act_id {
                            20 => "stone_bricks",
                            21 => "cobblestone_slab",
                            _ => "cobblestone_wall",
                        };
                        if let Some(msg) = self.inventory.stonecut_variant(target) {
                            self.set_toast(msg);
                        } else {
                            self.set_toast("背包中缺少石头或圆石");
                        }
                    }
                    30..=32 => {
                        let pat = match act_id {
                            30 => "斜条纹",
                            31 => "十字",
                            _ => "边框",
                        };
                        self.set_toast(format!("织布机已应用旗帜图案: {pat}"));
                    }
                    35 => self.set_toast("制图台：地图比例尺已扩展 (Zoom Out)"),
                    36 => self.set_toast("制图台：已复制当前地图"),
                    40..=43 => {
                        let (kind, lbl) = match act_id {
                            40 => (crate::inventory::StatusEffectKind::Speed, "迅捷 I"),
                            41 => (crate::inventory::StatusEffectKind::Haste, "急迫 I"),
                            42 => (
                                crate::inventory::StatusEffectKind::Regeneration,
                                "生命恢复 I",
                            ),
                            _ => (crate::inventory::StatusEffectKind::JumpBoost, "跳跃提升 I"),
                        };
                        if let Some(bpos) = self.block_entities.active_beacon_pos {
                            self.block_entities.set_beacon_primary_effect(bpos, kind);
                        }
                        self.inventory.add_effect(kind, 180.0);
                        self.set_toast(format!("信标主效果已切换: {lbl}"));
                    }
                    50..=58 => {
                        let slot = (act_id - 50) as usize;
                        if let Some(tx) = self.inventory.toggle_crafter_slot_tx(slot) {
                            if let Some(net) = self.net.as_ref() {
                                net.send_container_slot_state_changed(
                                    tx.slot_id,
                                    tx.window_id,
                                    tx.enabled,
                                );
                            }
                            self.set_toast(format!(
                                "合成器槽位 {} 已{}",
                                slot + 1,
                                if tx.enabled { "启用" } else { "锁定" }
                            ));
                        }
                    }
                    59 => {
                        let active = 9 - self.inventory.crafter_disabled_mask.count_ones();
                        self.set_toast(format!("1.21 合成器已触发脉冲合成 (启用槽位: {active}/9)"));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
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
