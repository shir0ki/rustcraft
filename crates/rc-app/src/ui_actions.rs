//! UI navigation stack & screen/button action dispatcher for `App`.

use super::*;

impl App {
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
        match action {
            UiAction::PlaySingleplayer => {
                self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                self.world_search.clear();
                self.world_scroll = 0;
                if self.selected_world_idx >= self.local_worlds.len() {
                    self.selected_world_idx = 0;
                }
                self.nav_stack.clear();
                self.set_screen(ScreenState::SingleplayerWorlds);
            }
            UiAction::OpenCreateWorld => {
                self.create_world_draft = local_server::LocalWorldConfig::default();
                self.create_world_seed_focused = false;
                self.set_screen(ScreenState::CreateWorld);
            }
            UiAction::SelectWorldRow(idx) => {
                if idx < self.local_worlds.len() {
                    self.selected_world_idx = idx;
                }
            }
            UiAction::PlaySelectedWorld => {
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    self.launch_local_java_world(world.config);
                } else {
                    self.create_world_draft = local_server::LocalWorldConfig::default();
                    self.create_world_seed_focused = false;
                    self.set_screen(ScreenState::CreateWorld);
                }
            }
            UiAction::DeleteSelectedWorld => {
                if let Some(world) = self.local_worlds.get(self.selected_world_idx) {
                    self.pending_delete_world = Some(world.config.display_name.clone());
                }
            }
            UiAction::ConfirmDeleteWorld => {
                self.pending_delete_world = None;
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    match local_server::delete_local_world(&self.assets_root, &world.config.folder_name) {
                        Ok(()) => {
                            self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                            if self.selected_world_idx >= self.local_worlds.len() && self.selected_world_idx > 0 {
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
                self.create_world_draft.gamemode = self.create_world_draft.gamemode.cycle();
            }
            UiAction::CycleNewWorldDifficulty => {
                self.create_world_draft.difficulty = self.create_world_draft.difficulty.cycle();
            }
            UiAction::ToggleNewWorldCheats => {
                self.create_world_draft.allow_cheats = !self.create_world_draft.allow_cheats;
            }
            UiAction::FocusNewWorldName => {
                self.create_world_seed_focused = false;
            }
            UiAction::FocusNewWorldSeed => {
                self.create_world_seed_focused = true;
            }
            UiAction::ConfirmCreateWorld => {
                let worlds_dir = self.assets_root.join("server").join("worlds");
                let mut cfg = self.create_world_draft.clone();
                if cfg.display_name.trim().is_empty() {
                    cfg.display_name = "新的世界".to_owned();
                }
                cfg.folder_name = local_server::sanitize_world_folder(&cfg.display_name, &worlds_dir);
                self.launch_local_java_world(cfg);
            }
            UiAction::CancelLocalServer => {
                if self.connecting_mp_name.take().is_some() {
                    self.connecting_mp_status.clear();
                    self.net = None;
                    self.set_screen(ScreenState::Multiplayer);
                } else {
                    self.stop_local_singleplayer_backend();
                    self.local_worlds = local_server::list_local_worlds(&self.assets_root);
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
                let cache_path = self.config_path.with_file_name("rustcraft_auth_session.json");
                self.auth_worker.start_microsoft_login(cache_path);
                self.set_toast("已启动 Microsoft 正版登录");
            }
            UiAction::RefreshRealms => {
                self.audio.play(SoundEvent::UiClick);
                if !self.vanilla_modals.realms_session.is_online() {
                    self.set_toast("请先登录 Microsoft 正版账号");
                } else {
                    self.vanilla_modals.realms_auth_step = Some(rc_auth::AuthStep::ResolveRealmAddress);
                    self.vanilla_modals.realms_status = "正在向官方 Realms API 刷新列表...".to_owned();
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
            UiAction::QuitGame => {
                self.stop_local_singleplayer_backend();
                event_loop.exit();
            }
            UiAction::OpenShaderPacks => {
                self.sodium_video_tab = 7;
                self.push_screen(ScreenState::VideoSettings);
            }
            UiAction::SelectShaderPack(idx) => {
                if let Some(pack) = self.shaders.select_index(idx) {
                    if !pack.id().eq_ignore_ascii_case("vanilla") {
                        self.last_iris_shader_id = pack.id().to_owned();
                    }
                    self.apply_active_shader();
                }
            }
            #[cfg(feature = "optifine")]
            UiAction::OpenOptiFine => self.set_screen(ScreenState::OptiFine),
            #[cfg(feature = "optifine")]
            UiAction::OptiFine(of_action) => {
                if let Some(next_page) = self.optifine.config.apply_action(of_action) {
                    self.optifine.active_page = next_page;
                } else {
                    self.optifine.save();
                }
            }
            UiAction::ToggleBloom => {
                self.bloom_enabled = !self.bloom_enabled;
                self.persist_settings();
                self.set_toast(format!("泛光 (Bloom): {}", if self.bloom_enabled { "开" } else { "关" }));
            }
            UiAction::SodiumSelectTab(tab) => {
                self.sodium_video_tab = tab.min(7);
            }
            UiAction::SodiumClickOption(opt_id) => {
                self.settings.video.apply_option_click(opt_id);
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
            }
            UiAction::SodiumResetDefaults => {
                self.settings.video = crate::settings::SodiumVideoSettings::default();
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
                self.set_toast("Sodium 视频设置已重置为默认值");
            }
            UiAction::SodiumApply => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
                self.set_toast("Sodium + Iris 视频设置已应用并保存");
            }
            UiAction::IrisToggleShaders => {
                let is_vanilla = self.shaders.active().id().eq_ignore_ascii_case("vanilla");
                if is_vanilla {
                    let target = self.last_iris_shader_id.clone();
                    if self.shaders.select_by_id(&target).is_none() {
                        let _ = self.shaders.select_index(1);
                    }
                } else {
                    self.last_iris_shader_id = self.shaders.active().id().to_owned();
                    let _ = self.shaders.select_by_id("vanilla");
                }
                self.apply_active_shader();
                self.persist_settings();
            }
            UiAction::IrisOpenShaderFolder => {
                let dir = self.save_path.with_file_name("shaderpacks");
                let _ = std::fs::create_dir_all(&dir);
                self.set_toast(format!("光影目录: {}", dir.display()));
                self.push_chat(format!("IRIS SHADERPACKS DIR: {}", dir.display()));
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
                    let (host, port) = parse_host_port(&addr);
                    self.vanilla_modals.disconnected_reason = None;
                    self.mp_hud.clear_server_state();
                    self.entities.clear();
                    self.connecting_mp_name = Some(format!("直接连接 ({host}:{port})"));
                    self.connecting_mp_status = format!("正在连接至 {host}:{port} ...");
                    self.net = Some(NetBridge::spawn_with_session(
                        host.to_owned(),
                        port,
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
            UiAction::DestroyHeldItem => {
                if self.inventory.cursor_item.take().is_some() {
                    self.set_toast("已销毁手持物品".to_owned());
                } else {
                    let slot = self.inventory.selected_slot;
                    if self.inventory.hotbar[slot].take().is_some() {
                        self.set_toast("已销毁快捷栏物品".to_owned());
                    }
                }
            }
            UiAction::RefreshServers => {
                self.refresh_server_pings();
                self.set_toast("Pinging servers...".to_owned());
            }
            UiAction::ToggleRecipeBook => {
                self.recipe_book.open = !self.recipe_book.open;
                self.set_toast(if self.recipe_book.open { "Recipe Book: ON" } else { "Recipe Book: OFF" });
            }
            UiAction::RecipeBookCategory(idx) => {
                if let Some(&cat) = ui::bedrock_recipe_book::RecipeCategory::ALL.get(idx) {
                    self.recipe_book.category = cat;
                    self.recipe_book.cursor = 0;
                }
            }
            UiAction::RecipeBookToggleCraftable => {
                self.recipe_book.craftable_only = !self.recipe_book.craftable_only;
                self.recipe_book.cursor = 0;
                self.set_toast(if self.recipe_book.craftable_only { "Recipes: Craftable Only" } else { "Recipes: Show All" });
            }
            UiAction::CraftRecipeAll(r_idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_place_recipe(self.remote_window_id.unwrap_or(0), r_idx as i32, true);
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
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(wid, self.remote_window_state_id, (36 + slot) as i16, 1, 0);
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(self.remote_window_state_id, slot as u8, (slot as u8 + 9) % 36, 1);
                    }
                } else if let Some(msg) = self.inventory.cursor_click_hotbar(slot, true) {
                    self.set_toast(msg);
                }
            }
            UiAction::QuickMoveHotbarSlot(slot) => {
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(wid, self.remote_window_state_id, (36 + slot) as i16, 0, 1);
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(self.remote_window_state_id, slot as u8, (slot as u8 + 9) % 36, 64);
                    }
                } else if let Some(msg) = self.inventory.quick_move_hotbar_to_storage(slot) {
                    self.set_toast(msg);
                }
            }
            UiAction::ClickStorageSlot(slot) => {
                let shift = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(wid, self.remote_window_state_id, (9 + slot) as i16, 0, if shift { 1 } else { 0 });
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(self.remote_window_state_id, (9 + slot) as u8, (slot % 9) as u8, 64);
                    }
                } else if let Some(msg) = self.inventory.cursor_click_storage(slot, false, shift) {
                    self.set_toast(msg);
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
                    net.send_container_click(wid, self.remote_window_state_id, (idx as i16).clamp(0, 3), 0, 0);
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
            UiAction::ConnectServer(idx) => {
                if let Some(srv) = self.settings.servers.get(idx).cloned() {
                    let (host, port) = parse_host_port(&srv.address);
                    self.edition_state.switch_to(srv.edition);
                    self.ui_theme = self.edition_state.ui_theme();
                    self.active_username = srv.username.clone();
                    self.mp_hud.clear_server_state();
                    self.entities.clear();
                    self.vanilla_modals.disconnected_reason = None;
                    self.connecting_mp_name = Some(format!("{} ({}:{})", srv.name, host, port));
                    self.connecting_mp_status = format!("正在连接至 {host}:{port} ...");
                    self.push_chat(format!("CONNECTING TO {} ({}:{})...", srv.name, host, port));
                    self.net = Some(NetBridge::spawn_with_session(
                        host.to_owned(),
                        port,
                        srv.username,
                        None,
                        srv.edition,
                        std::collections::HashMap::new(),
                        self.active_mojang_session(),
                    ));
                    self.set_screen(ScreenState::ConnectingLocalServer);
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
                let w = self.weather.cycle();
                self.set_toast(format!("Weather -> {}", w.label()));
            }
            UiAction::SaveWorld => self.save_world(),
            UiAction::SelectTab(tab) => {
                self.inventory.active_tab = tab;
                self.inventory.creative_scroll_row = 0;
            }
            UiAction::EquipCatalogItem(cat_idx) => {
                self.inventory.equip_catalog_item(cat_idx);
                self.held_label_timer = Instant::now();
            }
            UiAction::SelectHotbarSlot(slot) => {
                if matches!(
                    self.screen,
                    ScreenState::Inventory
                        | ScreenState::CraftingTable
                        | ScreenState::Furnace
                        | ScreenState::Chest
                ) {
                    if let Some(net) = self.net.as_ref() {
                        let wid = self.remote_window_id.unwrap_or(0);
                        net.send_container_click(wid, self.remote_window_state_id, (36 + slot) as i16, 0, 0);
                    } else if let Some(msg) = self.inventory.cursor_click_hotbar(slot, false) {
                        self.set_toast(msg);
                    }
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
                if let Some(msg) = self.inventory.furnace_load_input_from_selected() {
                    self.set_toast(msg);
                } else {
                    self.set_toast("Hold Raw Iron, Raw Gold, Sand, or Cobble to smelt");
                }
            }
            UiAction::FurnaceLoadFuel => {
                if let Some(msg) = self.inventory.furnace_load_fuel() {
                    self.set_toast(msg);
                } else {
                    self.set_toast("No Coal, Logs, Planks, or Sticks for fuel");
                }
            }
            UiAction::FurnaceTakeOutput => {
                if let Some(msg) = self.inventory.furnace_take_output() {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                }
            }
            UiAction::OpenOptions => self.push_screen(ScreenState::Options),
            UiAction::OpenSkinCustomization => self.push_screen(ScreenState::SkinCustomization),
            UiAction::OpenChatSettings => self.push_screen(ScreenState::ChatSettings),
            UiAction::OpenAccessibilitySettings => self.push_screen(ScreenState::AccessibilitySettings),
            UiAction::OpenResourcePacks => self.push_screen(ScreenState::ResourcePacks),
            UiAction::OpenOnlineOptions => self.push_screen(ScreenState::OnlineOptions),
            UiAction::OpenCreditsAttribution => self.push_screen(ScreenState::CreditsAttribution),
            UiAction::OpenToLan => self.push_screen(ScreenState::OpenToLan),
            UiAction::OpenAdvancementsModal => {
                self.vanilla_modals.advancements_open = true;
                self.set_screen(ScreenState::InGame);
            }
            UiAction::OpenStatisticsModal => {
                self.vanilla_modals.advancements_open = true;
                self.set_screen(ScreenState::InGame);
            }
            UiAction::OpenVideoSettings => self.push_screen(ScreenState::VideoSettings),
            UiAction::OpenFontSettings => self.push_screen(ScreenState::FontSettings),
            UiAction::ToggleForceUnicode => {
                self.force_unicode_font = !self.force_unicode_font;
                self.set_toast(format!(
                    "强制使用 Unicode 字体: {}",
                    if self.force_unicode_font { "开" } else { "关" }
                ));
            }
            UiAction::OpenLanguage => {
                self.language_search.clear();
                self.language_scroll = 0;
                self.push_screen(ScreenState::Language);
            }
            UiAction::SelectLanguage(idx) => {
                if let Some(lang) = crate::i18n::SUPPORTED_LANGUAGES.get(idx) {
                    crate::i18n::set_language(lang.code);
                    self.persist_settings();
                    self.set_toast(format!("{}: {}", crate::i18n::t("options.language.title"), lang.native_name));
                }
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
                if let (Some(wid), Some(net)) = (self.remote_window_id, self.net.as_ref()) {
                    let quick_move = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
                    net.send_container_click(wid, self.remote_window_state_id, idx as i16, 0, if quick_move { 1 } else { 0 });
                }
                if let Some(msg) = self.chests.take_slot(idx, &mut self.inventory) {
                    self.set_toast(msg);
                }
            }
            UiAction::ChestStoreHeld => {
                if let Some(msg) = self.chests.store_selected(&mut self.inventory) {
                    self.set_toast(msg);
                } else {
                    self.set_toast("Select a hotbar item or free a chest slot");
                }
            }
            UiAction::ToggleMutePlayer(name_hash) => {
                self.audio.play(SoundEvent::UiClick);
                let matched = self
                    .mp_hud
                    .players
                    .values()
                    .find(|p| crate::ui::vanilla_modals::player_name_hash(&p.name) == name_hash)
                    .map(|p| p.name.clone());
                if let Some(name) = matched {
                    let muted = self.vanilla_modals.toggle_mute(&name);
                    self.set_toast(if muted {
                        format!("Muted player: {name}")
                    } else {
                        format!("Unmuted player: {name}")
                    });
                }
            }
            UiAction::StationAction(act_id) => {
                self.audio.play(SoundEvent::UiClick);
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(1);
                    match act_id {
                        1 => {
                            let rename = self.inventory.selected_item_name().to_owned();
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
                            let slot = (act_id - 50) as i16;
                            net.send_container_click(wid, self.remote_window_state_id, slot, 0, 0);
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
                            self.set_toast(format!("经验或青金石不足：需要 {tier} 级经验与 {tier} 个青金石"));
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
                        let pat = match act_id { 30 => "斜条纹", 31 => "十字", _ => "边框" };
                        self.set_toast(format!("织布机已应用旗帜图案: {pat}"));
                    }
                    35 => self.set_toast("制图台：地图比例尺已扩展 (Zoom Out)"),
                    36 => self.set_toast("制图台：已复制当前地图"),
                    40..=43 => {
                        let (kind, lbl) = match act_id {
                            40 => (crate::inventory::StatusEffectKind::Speed, "迅捷 I"),
                            41 => (crate::inventory::StatusEffectKind::Haste, "急迫 I"),
                            42 => (crate::inventory::StatusEffectKind::Regeneration, "生命恢复 I"),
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
                        let disabled = self.inventory.toggle_crafter_slot(slot);
                        self.set_toast(format!("合成器槽位 {} 已{}", slot + 1, if disabled { "禁用" } else { "启用" }));
                    }
                    59 => {
                        let active = 9 - self.inventory.crafter_disabled_mask.count_ones();
                        self.set_toast(format!("1.21 合成器已触发脉冲合成 (启用槽位: {active}/9)"));
                    }
                    _ => {}
                }
            }
        }
    }
}
