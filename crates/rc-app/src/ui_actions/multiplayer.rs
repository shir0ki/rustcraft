//! Multiplayer, realm, direct-connect & chat URL UI action handlers.

use super::{open_external_url, validate_safe_external_url};
use super::super::*;

impl App {
    pub(super) fn handle_multiplayer_action(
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
            UiAction::BypassMicrosoftLogin => {
                self.audio.play(SoundEvent::UiClick);
                if cfg!(all(feature = "dev-offline", not(feature = "release-strict"))) {
                    self.dev_auth_bypass = true;
                    let name = if self.active_username.trim().is_empty() {
                        "Steve".to_owned()
                    } else {
                        self.active_username.clone()
                    };
                    self.vanilla_modals.realms_session = rc_auth::GameSession::offline_dev(&name);
                    self.vanilla_modals.realms_auth_step = None;
                    self.vanilla_modals.realms_status =
                        format!("已启用临时正版登录绕过（dev-offline，昵称：{name}）");
                    self.set_toast(format!("已绕过正版登录（开发模式）：{name}"));
                    self.set_screen(ScreenState::MainMenu);
                } else {
                    self.set_toast("当前为 release-strict 构建，不支持绕过正版登录");
                }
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

}
