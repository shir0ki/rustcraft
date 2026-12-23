//! Keyboard, mouse, scroll, touch, focus, and IME window input dispatcher for `App`.

use super::*;

impl App {
    pub(crate) fn handle_input_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(ls) = self.loading.as_ref() {
                    if ls.failed && event.state == ElementState::Pressed {
                        if let PhysicalKey::Code(code) = event.physical_key {
                            if code == KeyCode::KeyR {
                                self.spawn_loader();
                            } else if code == KeyCode::Escape {
                                event_loop.exit();
                            }
                        }
                    }
                    return;
                }

                if self.screen == ScreenState::KeyBinds {
                    if let Some(target_idx) = self.keybind_listening {
                        if event.state == ElementState::Pressed {
                            if let PhysicalKey::Code(code) = event.physical_key {
                                if code == KeyCode::Escape {
                                    self.settings.controls.set_bind(target_idx, None);
                                } else if let Some(name) = crate::settings::keycode_to_bind_name(code) {
                                    self.settings.controls.set_bind(target_idx, Some(name));
                                }
                                self.keybind_listening = None;
                                self.audio.play(SoundEvent::UiClick);
                                self.persist_settings();
                            }
                        }
                        return;
                    }
                }
                if self.screen == ScreenState::InGame && event.state == ElementState::Pressed && !event.repeat {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        if self.settings.controls.sneak_toggle && self.settings.controls.matches_keycode(5, code) {
                            self.sneak_toggled_on = !self.sneak_toggled_on;
                        }
                        if self.settings.controls.sprint_toggle && self.settings.controls.matches_keycode(6, code) {
                            self.sprint_toggled_on = !self.sprint_toggled_on;
                        }
                    }
                }
                if matches!(self.screen, ScreenState::EditServer | ScreenState::DirectConnect) {
                    if event.state == ElementState::Pressed {
                        match &event.logical_key {
                            Key::Named(NamedKey::Escape) => {
                                self.set_screen(ScreenState::Multiplayer);
                            }
                            Key::Named(NamedKey::Tab) => {
                                if self.screen == ScreenState::EditServer {
                                    self.server_form_addr_focused = !self.server_form_addr_focused;
                                }
                            }
                            Key::Named(NamedKey::Enter) => {
                                let act = if self.screen == ScreenState::EditServer {
                                    UiAction::ConfirmEditServer
                                } else {
                                    UiAction::ConfirmDirectConnect
                                };
                                self.handle_ui_action(act, event_loop);
                            }
                            Key::Named(NamedKey::Backspace) => {
                                if self.screen == ScreenState::DirectConnect || self.server_form_addr_focused {
                                    self.server_form_addr.pop();
                                } else {
                                    self.server_form_name.pop();
                                }
                            }
                            Key::Character(txt) => {
                                let target = if self.screen == ScreenState::DirectConnect || self.server_form_addr_focused {
                                    &mut self.server_form_addr
                                } else {
                                    &mut self.server_form_name
                                };
                                for ch in txt.chars() {
                                    if !ch.is_control() && target.len() < 96 {
                                        target.push(ch);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    return;
                }
                if self.screen == ScreenState::CreateWorld {
                    if event.state == ElementState::Pressed {
                        match &event.logical_key {
                            Key::Named(NamedKey::Escape) => {
                                self.set_screen(ScreenState::SingleplayerWorlds);
                            }
                            Key::Named(NamedKey::Tab) => {
                                self.create_world_seed_focused = !self.create_world_seed_focused;
                            }
                            Key::Named(NamedKey::Enter) => {
                                self.handle_ui_action(UiAction::ConfirmCreateWorld, event_loop);
                            }
                            Key::Named(NamedKey::Backspace) => {
                                if self.create_world_seed_focused {
                                    self.create_world_draft.seed.pop();
                                } else {
                                    self.create_world_draft.display_name.pop();
                                }
                            }
                            Key::Named(NamedKey::Space) => {
                                if !self.create_world_seed_focused && self.create_world_draft.display_name.len() < 40 {
                                    self.create_world_draft.display_name.push(' ');
                                }
                            }
                            Key::Character(txt) => {
                                for ch in txt.chars() {
                                    if !ch.is_control() {
                                        if self.create_world_seed_focused {
                                            if self.create_world_draft.seed.len() < 32 {
                                                self.create_world_draft.seed.push(ch);
                                            }
                                        } else if self.create_world_draft.display_name.len() < 40 {
                                            self.create_world_draft.display_name.push(ch);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    return;
                }

                if self.screen == ScreenState::Language {
                    if event.state == ElementState::Pressed {
                        match &event.logical_key {
                            Key::Named(NamedKey::Escape) => {
                                self.pop_screen();
                                self.audio.play(SoundEvent::UiClick);
                            }
                            Key::Named(NamedKey::Backspace) => {
                                self.language_search.pop();
                                self.language_scroll = 0;
                            }
                            Key::Named(NamedKey::Space) => {
                                if self.language_search.len() < 32 {
                                    self.language_search.push(' ');
                                    self.language_scroll = 0;
                                }
                            }
                            Key::Character(txt) => {
                                for ch in txt.chars() {
                                    if !ch.is_control() && self.language_search.len() < 32 {
                                        self.language_search.push(ch);
                                        self.language_scroll = 0;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    return;
                }

                if self.screen == ScreenState::SingleplayerWorlds {
                    if event.state == ElementState::Pressed {
                        match &event.logical_key {
                            Key::Named(NamedKey::Escape) => {
                                if self.pending_delete_world.is_some() {
                                    self.pending_delete_world = None;
                                } else {
                                    self.set_screen(ScreenState::MainMenu);
                                }
                                self.audio.play(SoundEvent::UiClick);
                            }
                            Key::Named(NamedKey::Backspace) => {
                                self.world_search.pop();
                                self.world_scroll = 0;
                            }
                            Key::Named(NamedKey::Space) => {
                                if self.world_search.len() < 32 {
                                    self.world_search.push(' ');
                                    self.world_scroll = 0;
                                }
                            }
                            Key::Character(txt) => {
                                for ch in txt.chars() {
                                    if !ch.is_control() && self.world_search.len() < 32 {
                                        self.world_search.push(ch);
                                        self.world_scroll = 0;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    return;
                }

                if self.screen == ScreenState::Chat {
                    if event.state == ElementState::Pressed {
                        match &event.logical_key {
                            Key::Named(NamedKey::Escape) => {
                                // 1.21.9 Vanilla Chat Drafts: preserve unsent chat_input when closing via Esc
                                self.chat_suggestions.clear();
                                self.chat_sent_cursor = None;
                                self.set_screen(ScreenState::InGame);
                            }
                            Key::Named(NamedKey::Enter) => {
                                let line = std::mem::take(&mut self.chat_input);
                                self.chat_suggestions.clear();
                                self.chat_sent_cursor = None;
                                if !line.trim().is_empty() {
                                    self.chat_sent_history.push(line.clone());
                                    if self.chat_sent_history.len() > 64 {
                                        self.chat_sent_history.remove(0);
                                    }
                                }
                                self.set_screen(ScreenState::InGame);
                                self.execute_chat_line(line);
                            }
                            Key::Named(NamedKey::ArrowUp) => {
                                if !self.chat_sent_history.is_empty() {
                                    let next = match self.chat_sent_cursor {
                                        None => self.chat_sent_history.len() - 1,
                                        Some(i) => i.saturating_sub(1),
                                    };
                                    self.chat_sent_cursor = Some(next);
                                    self.chat_input = self.chat_sent_history[next].clone();
                                    self.chat_suggestions.clear();
                                }
                            }
                            Key::Named(NamedKey::PageUp) => {
                                self.chat_scroll = (self.chat_scroll + 4).min(self.chat_history.len().saturating_sub(1));
                            }
                            Key::Named(NamedKey::PageDown) => {
                                self.chat_scroll = self.chat_scroll.saturating_sub(4);
                            }
                            Key::Named(NamedKey::ArrowDown) => {
                                if let Some(i) = self.chat_sent_cursor {
                                    if i + 1 < self.chat_sent_history.len() {
                                        let next = i + 1;
                                        self.chat_sent_cursor = Some(next);
                                        self.chat_input = self.chat_sent_history[next].clone();
                                    } else {
                                        self.chat_sent_cursor = None;
                                        self.chat_input.clear();
                                    }
                                    self.chat_suggestions.clear();
                                }
                            }
                            Key::Named(NamedKey::Tab) => {
                                if !self.chat_suggestions.is_empty() {
                                    let pick = self.chat_suggestions[self.chat_suggestion_idx % self.chat_suggestions.len()].clone();
                                    if let Some(space_pos) = self.chat_input.rfind(' ') {
                                        self.chat_input.truncate(space_pos + 1);
                                        self.chat_input.push_str(&pick);
                                    } else if self.chat_input.starts_with('/') && !pick.starts_with('/') {
                                        self.chat_input = format!("/{pick}");
                                    } else {
                                        self.chat_input = pick;
                                    }
                                    self.chat_suggestion_idx = (self.chat_suggestion_idx + 1) % self.chat_suggestions.len();
                                } else if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                    if let Some(net) = self.net.as_ref() {
                                        self.chat_suggest_seq = self.chat_suggest_seq.wrapping_add(1);
                                        net.send_command_suggest(self.chat_suggest_seq, self.chat_input.clone());
                                    } else if self.chat_input.starts_with('/') {
                                        let prefix = self.chat_input.trim_start_matches('/').to_ascii_lowercase();
                                        let cmds = ["gamemode", "time", "weather", "tp", "give", "clear", "kill", "help", "seed"];
                                        self.chat_suggestions = cmds
                                            .iter()
                                            .filter(|c| c.starts_with(&prefix))
                                            .map(|c| (*c).to_owned())
                                            .collect();
                                        self.chat_suggestion_idx = 0;
                                    }
                                }
                            }
                            Key::Named(NamedKey::Backspace) => {
                                self.chat_input.pop();
                                self.chat_suggestions.clear();
                            }
                            Key::Named(NamedKey::Space) => {
                                if self.chat_input.chars().count() < 256 {
                                    self.chat_input.push(' ');
                                    self.chat_suggestions.clear();
                                }
                            }
                            Key::Character(txt) => {
                                for ch in txt.chars() {
                                    if !ch.is_control() && self.chat_input.chars().count() < 256 {
                                        self.chat_input.push(ch);
                                    }
                                }
                                self.chat_suggestions.clear();
                            }
                            _ => {}
                        }
                    }
                    return;
                }

                if self.vanilla_modals.sign_editor_open {
                    if event.state == ElementState::Pressed {
                        match &event.logical_key {
                            Key::Named(NamedKey::Space) => {
                                let line = &mut self.vanilla_modals.sign_lines[self.vanilla_modals.sign_active_line.min(3)];
                                if line.chars().count() < 15 {
                                    line.push(' ');
                                }
                                return;
                            }
                            Key::Character(txt) => {
                                let line = &mut self.vanilla_modals.sign_lines[self.vanilla_modals.sign_active_line.min(3)];
                                for ch in txt.chars() {
                                    if !ch.is_control() && line.chars().count() < 15 {
                                        line.push(ch);
                                    }
                                }
                                return;
                            }
                            _ => {}
                        }
                    }
                }

                if self.screen == ScreenState::Anvil {
                    if event.state == ElementState::Pressed {
                        match &event.logical_key {
                            Key::Named(NamedKey::Backspace) => {
                                self.vanilla_modals.anvil_rename.pop();
                                return;
                            }
                            Key::Named(NamedKey::Space) => {
                                if self.vanilla_modals.anvil_rename.chars().count() < 50 {
                                    self.vanilla_modals.anvil_rename.push(' ');
                                }
                                return;
                            }
                            Key::Character(txt) => {
                                for ch in txt.chars() {
                                    if !ch.is_control() && self.vanilla_modals.anvil_rename.chars().count() < 50 {
                                        self.vanilla_modals.anvil_rename.push(ch);
                                    }
                                }
                                return;
                            }
                            _ => {}
                        }
                    }
                }

                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            if code == KeyCode::Escape {
                                match self.screen {
                                    ScreenState::InGame => {
                                        self.set_screen(ScreenState::PauseMenu);
                                        self.audio.play(SoundEvent::UiClick);
                                    }
                                    ScreenState::PauseMenu
                                    | ScreenState::Inventory
                                    | ScreenState::CraftingTable
                                    | ScreenState::Furnace
                                    | ScreenState::Chest
                                    | ScreenState::VillagerTrade
                                    | ScreenState::BrewingStand
                                    | ScreenState::SmithingTable => {
                                        self.set_screen(ScreenState::InGame);
                                        self.audio.play(SoundEvent::UiClick);
                                    }
                                    ScreenState::Options
                                    | ScreenState::VideoSettings | ScreenState::MusicSounds | ScreenState::Controls | ScreenState::MouseSettings | ScreenState::KeyBinds
                                    | ScreenState::FontSettings
                                    | ScreenState::Language
                                    | ScreenState::ShaderPacks => {
                                        self.pop_screen();
                                        self.audio.play(SoundEvent::UiClick);
                                    }
                                    #[cfg(feature = "optifine")]
                                    ScreenState::OptiFine => self.set_screen(ScreenState::InGame),
                                    ScreenState::Multiplayer => {
                                        if self.vanilla_modals.disconnected_reason.is_some() {
                                            self.vanilla_modals.disconnected_reason = None;
                                        } else {
                                            self.set_screen(ScreenState::MainMenu);
                                        }
                                    }
                                    ScreenState::SingleplayerWorlds => self.set_screen(ScreenState::MainMenu),
                                    ScreenState::CreateWorld => self.set_screen(ScreenState::SingleplayerWorlds),
                                    ScreenState::EditServer | ScreenState::DirectConnect => self.set_screen(ScreenState::Multiplayer),
                                    ScreenState::ConnectingLocalServer => {
                                        self.stop_local_singleplayer_backend();
                                        self.set_screen(ScreenState::SingleplayerWorlds);
                                    }
                                    ScreenState::MainMenu => event_loop.exit(),
                                    ScreenState::Chat
                                    | ScreenState::Anvil
                                    | ScreenState::EnchantingTable
                                    | ScreenState::Stonecutter
                                    | ScreenState::Loom
                                    | ScreenState::Grindstone
                                    | ScreenState::CartographyTable
                                    | ScreenState::Beacon
                                    | ScreenState::Crafter => self.set_screen(ScreenState::InGame),
                                    ScreenState::SkinCustomization
                                    | ScreenState::ChatSettings
                                    | ScreenState::AccessibilitySettings
                                    | ScreenState::ResourcePacks
                                    | ScreenState::OnlineOptions
                                    | ScreenState::CreditsAttribution
                                    | ScreenState::OpenToLan
                                    | ScreenState::Realms => {
                                        self.pop_screen();
                                        self.audio.play(SoundEvent::UiClick);
                                    }
                                    ScreenState::Dead => {}
                                }
                                return;
                            }
                            if !event.repeat && self.loading.is_none() {
                                // Dynamic custom KeyBinds dispatch (all 24 actions from Controls -> Key Binds)
                                let f3_chord = self.keys.contains(&KeyCode::F3) && !self.settings.controls.matches_keycode(18, code);
                                if !f3_chord {
                                    if self.screen == ScreenState::InGame && self.settings.controls.matches_keycode(4, code) {
                                        let now = self.start_time.elapsed().as_secs_f32();
                                        if (self.inventory.mode == GameMode::Creative || self.may_fly_server)
                                            && now - self.last_jump_tap_secs <= 0.30
                                        {
                                            self.fly_mode = !self.fly_mode;
                                            if let Some(net) = self.net.as_ref() {
                                                net.send_player_abilities(self.fly_mode);
                                            }
                                            self.last_jump_tap_secs = -10.0;
                                        } else {
                                            self.last_jump_tap_secs = now;
                                        }
                                    }
                                    if self.settings.controls.matches_keycode(11, code) {
                                        match self.screen {
                                            ScreenState::InGame => {
                                                self.set_screen(ScreenState::Inventory);
                                                self.audio.play(SoundEvent::UiClick);
                                            }
                                            ScreenState::Inventory
                                            | ScreenState::CraftingTable
                                            | ScreenState::Furnace
                                            | ScreenState::Chest
                                            | ScreenState::VillagerTrade
                                            | ScreenState::BrewingStand
                                            | ScreenState::SmithingTable => {
                                                self.set_screen(ScreenState::InGame);
                                                self.audio.play(SoundEvent::UiClick);
                                            }
                                            _ => {}
                                        }
                                        return;
                                    }
                                    if self.screen == ScreenState::InGame && self.settings.controls.matches_keycode(14, code) {
                                        // 1.21.9 Vanilla Chat Drafts: restore any unsent draft when reopening chat
                                        self.set_screen(ScreenState::Chat);
                                        return;
                                    }
                                    if self.screen == ScreenState::InGame && self.settings.controls.matches_keycode(10, code) {
                                        let entire_stack = self.keys.contains(&KeyCode::ControlLeft) || self.keys.contains(&KeyCode::ControlRight);
                                        if let Some(net) = self.net.as_ref() {
                                            net.send_drop_item(entire_stack);
                                        } else if let Some((item_id, qty, col)) = self.inventory.drop_selected(entire_stack) {
                                            let drop_pos = self.camera.pos + self.camera.forward() * 1.4;
                                            self.drops.spawn(drop_pos, item_id, qty, col);
                                            self.audio.play(SoundEvent::UiClick);
                                        }
                                        self.hand_swing = 0.5;
                                        return;
                                    }
                                    if self.screen == ScreenState::InGame && self.settings.controls.matches_keycode(12, code) {
                                        if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                            if let Some(net) = self.net.as_ref() {
                                                net.send_swap_offhand();
                                            }
                                            if self.net.is_none() {
                                                self.inventory.swap_selected_with_offhand(&mut self.offhand_slot);
                                                self.held_label_timer = Instant::now();
                                            }
                                            self.hand_swing = 0.6;
                                        }
                                        return;
                                    }
                                    if self.settings.controls.matches_keycode(15, code) {
                                        let dir = self.save_path.parent().unwrap_or(std::path::Path::new(".")).join("screenshots");
                                        if let Some(renderer) = self.renderer.as_mut() {
                                            renderer.request_screenshot(dir);
                                        }
                                        return;
                                    }
                                    if self.screen == ScreenState::InGame && self.settings.controls.matches_keycode(16, code) {
                                        self.camera.perspective = self.camera.perspective.cycle();
                                        return;
                                    }
                                    if self.screen == ScreenState::InGame && self.settings.controls.matches_keycode(17, code) {
                                        self.hide_hud = !self.hide_hud;
                                        return;
                                    }
                                    if self.settings.controls.matches_keycode(18, code) {
                                        self.show_debug_hud = !self.show_debug_hud;
                                        return;
                                    }
                                    if self.settings.controls.matches_keycode(19, code) {
                                        self.handle_ui_action(UiAction::IrisToggleShaders, event_loop);
                                        return;
                                    }
                                    if self.settings.controls.matches_keycode(20, code) {
                                        if self.net.is_none() || self.may_fly_server {
                                            self.fly_mode = !self.fly_mode;
                                            if let Some(net) = self.net.as_ref() {
                                                net.send_player_abilities(self.fly_mode);
                                            }
                                        }
                                        return;
                                    }
                                    if self.settings.controls.matches_keycode(21, code) {
                                        let w = self.weather.cycle();
                                        self.push_chat(format!("WEATHER: {}", w.label()));
                                        return;
                                    }
                                    if self.settings.controls.matches_keycode(22, code) {
                                        self.toggle_gamemode();
                                        return;
                                    }
                                    if self.settings.controls.matches_keycode(23, code) {
                                        let _ = self.audio.toggle_music();
                                        return;
                                    }
                                }
                                match code {

                                    KeyCode::Enter if self.screen == ScreenState::InGame => {
                                        self.set_screen(ScreenState::Chat);
                                        return;
                                    }
                                    KeyCode::Slash if self.screen == ScreenState::InGame => {
                                        self.chat_input = "/".to_owned();
                                        self.set_screen(ScreenState::Chat);
                                        return;
                                    }
                                    KeyCode::KeyB if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.debug_hitboxes = !self.debug_hitboxes;
                                        self.push_chat(format!("[Debug]: Hitboxes: {}", if self.debug_hitboxes { "shown" } else { "hidden" }));
                                    }
                                    KeyCode::KeyG if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.debug_chunk_borders = !self.debug_chunk_borders;
                                        self.push_chat(format!("[Debug]: Chunk borders: {}", if self.debug_chunk_borders { "shown" } else { "hidden" }));
                                    }
                                    KeyCode::KeyA if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.mesh_cache.clear();
                                        self.push_chat("[Debug]: Reloaded all chunks".to_owned());
                                    }
                                    KeyCode::KeyT if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.spawn_async_atlas_reload(
                                            self.net_cache.active_server_pack.clone(),
                                            None,
                                            "资源包已重载".to_owned(),
                                        );
                                        self.push_chat("[Debug]: Reloading resource packs in background...".to_owned());
                                    }
                                    KeyCode::KeyS if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.subtitles.enabled = !self.subtitles.enabled;
                                        self.settings.audio.show_subtitles = self.subtitles.enabled;
                                        self.push_chat(format!("[Debug]: Subtitles: {}", if self.subtitles.enabled { "ON" } else { "OFF" }));
                                    }
                                    KeyCode::KeyC if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        let p = self.player.pos;
                                        let yaw_deg = self.camera.yaw.to_degrees();
                                        let pitch_deg = self.camera.pitch.to_degrees();
                                        self.push_chat(format!("[Debug]: /tp @s {:.2} {:.2} {:.2} {:.1} {:.1}", p.x, p.y, p.z, yaw_deg, pitch_deg));
                                    }
                                    KeyCode::KeyV if self.keys.contains(&KeyCode::F3) => {
                                        // 1.21.6: F3 + V prints client-side version info in chat
                                        self.push_chat(format!(
                                            "[Debug]: RustCraft {} (Protocol {}, wgpu 24)",
                                            rc_data::VANILLA_VERSION,
                                            rc_data::DEFAULT_PROTOCOL_VERSION
                                        ));
                                    }
                                    KeyCode::F4 if self.keys.contains(&KeyCode::F3) => {
                                        self.debug_tools.cycle_wheel();
                                    }
                                    KeyCode::KeyH if self.keys.contains(&KeyCode::F3) => {
                                        self.debug_tools.advanced_tooltips_f3h = !self.debug_tools.advanced_tooltips_f3h;
                                        self.push_chat(format!(
                                            "[Debug]: Advanced tooltips: {}",
                                            if self.debug_tools.advanced_tooltips_f3h { "shown" } else { "hidden" }
                                        ));
                                    }
                                    KeyCode::F6 if self.keys.contains(&KeyCode::F3) => {
                                        // 26.3: F3 + F6 cycles independent F3 debug overlay GUI scale
                                        self.settings.video.apply_option_click(70);
                                        let lbl = match self.settings.video.debug_gui_scale {
                                            0 => "Auto",
                                            1 => "Unchanged",
                                            2 => "2x",
                                            3 => "3x",
                                            _ => "4x",
                                        };
                                        self.push_chat(format!("[Debug]: Debug GUI Scale: {lbl}"));
                                    }
                                    KeyCode::KeyB if self.keys.contains(&KeyCode::ControlLeft) || self.keys.contains(&KeyCode::ControlRight) => {
                                        // 1.12: Ctrl + B toggles Narrator (Off / All / Chat / System)
                                        self.settings.video.apply_option_click(86);
                                        let lbl = match self.settings.video.narrator_mode {
                                            0 => "OFF",
                                            1 => "ALL",
                                            2 => "CHAT",
                                            _ => "SYSTEM",
                                        };
                                        self.set_toast(&format!("NARRATOR: {lbl}"));
                                    }
                                    KeyCode::KeyI if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        let cp = self.camera.pos; let cf = self.camera.forward();
                                        if let Some(hit) = rc_sim::raycast_block(&self.world, &self.registry, rc_sim::Vec3::new(cp.x as f64, cp.y as f64, cp.z as f64), rc_sim::Vec3::new(cf.x as f64, cf.y as f64, cf.z as f64), 6.0) {
                                            let blk = self.world.get_block(hit.block[0], hit.block[1], hit.block[2]);
                                            let name = &self.registry.get(blk).name;
                                            self.push_chat(format!("[Debug]: /setblock {} {} {} {}", hit.block[0], hit.block[1], hit.block[2], name));
                                        } else {
                                            self.push_chat("[Debug]: No target block in reach".to_owned());
                                        }
                                    }
                                    KeyCode::KeyQ if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.push_chat("F3+1 Pie | F3+2 FPS | F3+3 Net | F3+A Chunks | F3+B Hitboxes | F3+C Coords | F3+D Clear | F3+G Borders | F3+H Tooltips | F3+I Inspect | F3+N Mode | F3+T Packs".to_owned());
                                    }
                                    KeyCode::KeyD if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.chat_history.clear();
                                        self.chat_scroll = 0;
                                        self.set_toast("Cleared Chat History");
                                    }

                                    KeyCode::KeyB if self.screen == ScreenState::InGame && self.edition_state.edition == rc_proto::ServerEdition::Bedrock => {
                                        self.bedrock_native.emote_wheel_open = !self.bedrock_native.emote_wheel_open;
                                    }
                                    #[cfg(feature = "optifine")]
                                    KeyCode::KeyC if self.screen == ScreenState::InGame => {
                                        self.optifine.zooming = true;
                                    }
                                    KeyCode::F6 => self.save_world(),
                                    KeyCode::F7 if self.inventory.mode == GameMode::Creative => {
                                        let next_dim = match self.dimension {
                                            Dimension::Overworld => Dimension::Nether,
                                            Dimension::Nether => Dimension::TheEnd,
                                            Dimension::TheEnd => Dimension::Overworld,
                                        };
                                        self.switch_dimension(next_dim);
                                    }
                                    KeyCode::KeyL if self.screen == ScreenState::InGame => {
                                        self.vanilla_modals.advancements_open = !self.vanilla_modals.advancements_open;
                                        self.vanilla_modals.social_open = false;
                                    }
                                    KeyCode::Tab if self.screen == ScreenState::InGame && self.vanilla_modals.advancements_open => {
                                        self.vanilla_modals.advancements_tab = (self.vanilla_modals.advancements_tab + 1) % 5;
                                        return;
                                    }
                                    KeyCode::KeyP if self.screen == ScreenState::InGame => {
                                        self.vanilla_modals.social_open = !self.vanilla_modals.social_open;
                                        self.vanilla_modals.advancements_open = false;
                                        self.set_cursor_grab(!self.vanilla_modals.social_open);
                                    }
                                    KeyCode::ArrowUp if self.bedrock_native.active_form.is_some() => {
                                        self.bedrock_native.form_selected_idx = self.bedrock_native.form_selected_idx.saturating_sub(1);
                                    }
                                    KeyCode::ArrowDown if self.bedrock_native.active_form.is_some() => {
                                        self.bedrock_native.form_selected_idx = (self.bedrock_native.form_selected_idx + 1).min(6);
                                    }
                                    KeyCode::Enter if self.bedrock_native.active_form.is_some() => {
                                        if let Some((fid, reply)) = self.bedrock_native.submit_selected() {
                                            if let Some(net) = &self.net { net.send_bedrock_form_response(fid, reply); }
                                        }
                                    }
                                    KeyCode::Escape if self.bedrock_native.active_form.is_some() => {
                                        if let Some((fid, reply)) = self.bedrock_native.cancel_form() {
                                            if let Some(net) = &self.net { net.send_bedrock_form_response(fid, reply); }
                                        }
                                    }
                                    KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4 if self.bedrock_native.emote_wheel_open => {
                                        let emote_id = match code {
                                            KeyCode::Digit1 => "4c8ae710-df2e-47cd-814d-cc7bf21a3d67",
                                            KeyCode::Digit2 => "17428c4c-3813-4ea1-b3a9-d6a32f83afca",
                                            KeyCode::Digit3 => "ce5c0300-7f03-455d-aaf1-352e4927b54d",
                                            _ => "9a469a61-c83b-4ba9-b507-bdbe64430582",
                                        };
                                        if let Some(net) = &self.net { net.send_bedrock_emote(emote_id.to_owned()); }
                                        self.bedrock_native.emote_wheel_open = false;
                                    }
                                    KeyCode::ArrowLeft if self.vanilla_modals.book_open => {
                                        self.vanilla_modals.book_page_idx = self.vanilla_modals.book_page_idx.saturating_sub(1);
                                    }
                                    KeyCode::ArrowRight if self.vanilla_modals.book_open => {
                                        let max_p = self.vanilla_modals.book_pages.len().saturating_sub(1);
                                        self.vanilla_modals.book_page_idx = (self.vanilla_modals.book_page_idx + 1).min(max_p);
                                    }
                                    KeyCode::Backspace if self.vanilla_modals.sign_editor_open => {
                                        self.vanilla_modals.sign_lines[self.vanilla_modals.sign_active_line.min(3)].pop();
                                    }
                                    KeyCode::Enter if self.vanilla_modals.sign_editor_open => {
                                        self.vanilla_modals.sign_active_line = (self.vanilla_modals.sign_active_line + 1) % 4;
                                    }
                                    KeyCode::Escape if self.vanilla_modals.sign_editor_open || self.vanilla_modals.book_open || self.vanilla_modals.advancements_open || self.vanilla_modals.social_open => {
                                        if self.vanilla_modals.sign_editor_open {
                                            if let Some(net) = &self.net {
                                                let p = self.vanilla_modals.sign_pos;
                                                net.send_sign_update(p[0], p[1], p[2], self.vanilla_modals.sign_is_front, self.vanilla_modals.sign_lines.clone());
                                            }
                                        }
                                        self.vanilla_modals.sign_editor_open = false;
                                        self.vanilla_modals.book_open = false;
                                        self.vanilla_modals.advancements_open = false;
                                        self.vanilla_modals.social_open = false;
                                        self.set_cursor_grab(self.screen.captures_cursor());
                                    }
                                    KeyCode::KeyR if self.screen == ScreenState::Multiplayer && self.vanilla_modals.disconnected_reason.is_some() => {
                                        self.vanilla_modals.disconnected_reason = None;
                                        let host = self.vanilla_modals.direct_host.clone();
                                        let port = self.vanilla_modals.direct_port;
                                        let ed = self.edition_state.edition;
                                        self.net = Some(NetBridge::spawn_with_session(
                                            host,
                                            port,
                                            self.active_username.clone(),
                                            None,
                                            ed,
                                            std::collections::HashMap::new(),
                                            self.active_mojang_session(),
                                        ));
                                        self.screen = ScreenState::InGame;
                                    }
                                    KeyCode::F8 => {
                                        self.edition_state.toggle();
                                        self.ui_theme = self.edition_state.ui_theme();
                                        self.settings.save(&self.config_path);
                                    }
                                    KeyCode::F9 => self.load_world(),
                                    KeyCode::F10 => {
                                        self.touch.enabled = !self.touch.enabled;
                                        self.set_toast(if self.touch.enabled {
                                            "TOUCH HUD: ON (ANDROID PREVIEW)"
                                        } else {
                                            "TOUCH HUD: OFF"
                                        });
                                    }
                                    KeyCode::Digit1 if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.frame_graph.show_pie = !self.frame_graph.show_pie;
                                        self.push_chat(format!("[Debug]: Profiler chart (F3+1): {}", if self.frame_graph.show_pie { "shown" } else { "hidden" }));
                                    }
                                    KeyCode::Digit2 if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.frame_graph.visible = !self.frame_graph.visible;
                                        self.push_chat(format!("[Debug]: FPS/Frame-time chart (F3+2): {}", if self.frame_graph.visible { "shown" } else { "hidden" }));
                                    }
                                    KeyCode::Digit3 if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.frame_graph.show_net = !self.frame_graph.show_net;
                                        self.push_chat(format!("[Debug]: Network ping chart (F3+3): {}", if self.frame_graph.show_net { "shown" } else { "hidden" }));
                                    }
                                    KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4 | KeyCode::Digit5
                                    | KeyCode::Digit6 | KeyCode::Digit7 | KeyCode::Digit8 | KeyCode::Digit9 if self.screen == ScreenState::InGame => {
                                        let slot = match code {
                                            KeyCode::Digit1 => 0, KeyCode::Digit2 => 1, KeyCode::Digit3 => 2,
                                            KeyCode::Digit4 => 3, KeyCode::Digit5 => 4, KeyCode::Digit6 => 5,
                                            KeyCode::Digit7 => 6, KeyCode::Digit8 => 7, _ => 8,
                                        };
                                        // 1.12 Creative Saved Hotbars: C+1..9 saves, X+1..9 loads
                                        if self.inventory.mode == GameMode::Creative && self.keys.contains(&KeyCode::KeyC) {
                                            self.inventory.save_hotbar(slot);
                                            self.set_toast(format!("已保存快捷栏 {}", slot + 1));
                                        } else if self.inventory.mode == GameMode::Creative && self.keys.contains(&KeyCode::KeyX) {
                                            self.inventory.load_hotbar(slot);
                                            self.set_toast(format!("已加载快捷栏 {}", slot + 1));
                                        } else {
                                            self.inventory.selected_slot = slot;
                                            self.held_label_timer = Instant::now();
                                        }
                                    }
                                    // 26.4 Inventory Keyboard Focus Navigation (Tab / Arrows / Enter)
                                    KeyCode::Tab if self.screen == ScreenState::Inventory => {
                                        let back = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
                                        self.inventory.move_keyboard_focus(if back { -1 } else { 1 });
                                    }
                                    KeyCode::ArrowRight if self.screen == ScreenState::Inventory => {
                                        self.inventory.move_keyboard_focus(1);
                                    }
                                    KeyCode::ArrowLeft if self.screen == ScreenState::Inventory => {
                                        self.inventory.move_keyboard_focus(-1);
                                    }
                                    KeyCode::ArrowDown if self.screen == ScreenState::Inventory => {
                                        self.inventory.move_keyboard_focus(9);
                                    }
                                    KeyCode::ArrowUp if self.screen == ScreenState::Inventory => {
                                        self.inventory.move_keyboard_focus(-9);
                                    }
                                    KeyCode::Enter if self.screen == ScreenState::Inventory => {
                                        if let Some(slot) = self.inventory.focused_slot {
                                            if slot < 9 {
                                                self.handle_ui_action(UiAction::SelectHotbarSlot(slot), event_loop);
                                            } else {
                                                self.handle_ui_action(UiAction::ClickStorageSlot(slot - 9), event_loop);
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            self.keys.insert(code);
                        }
                        ElementState::Released => {
                            if code == KeyCode::F3 && self.debug_tools.gamemode_wheel_open {
                                let cmd = self.debug_tools.confirm_wheel();
                                self.spectator.active = cmd.contains("spectator");
                                if let Some(net) = &self.net { net.send_chat(cmd); }
                                self.push_chat(format!("[Debug]: {cmd}"));
                            }
                            #[cfg(feature = "optifine")]
                            if code == KeyCode::KeyC {
                                self.optifine.zooming = false;
                            }
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll_scale = (self.settings.controls.scroll_sensitivity as f32 / 100.0).clamp(0.5, 2.0);
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        if self.settings.controls.discrete_scrolling {
                            y.signum()
                        } else {
                            y * scroll_scale
                        }
                    }
                    MouseScrollDelta::PixelDelta(pos) => {
                        if self.settings.controls.discrete_scrolling {
                            (pos.y as f32).signum()
                        } else {
                            (pos.y as f32 / 24.0) * scroll_scale
                        }
                    }
                };
                if self.screen == ScreenState::InGame
                    && self.fly_mode
                    && (self.keys.contains(&KeyCode::AltLeft) || self.keys.contains(&KeyCode::AltRight))
                {
                    let step = if y > 0.0 { 1.15 } else if y < 0.0 { 1.0 / 1.15 } else { 1.0 };
                    self.fly_speed_mult = (self.fly_speed_mult * step).clamp(0.2, 4.0);
                    self.set_toast(&format!("FLY SPEED: {:.1}x", self.fly_speed_mult));
                    return;
                }
                if self.screen == ScreenState::Inventory {
                    if self.inventory.mode != GameMode::Creative
                        && !self.inventory.bundle_contents.items.is_empty()
                        && y.abs() > 0.0
                    {
                        self.inventory
                            .bundle_contents
                            .cycle_selection(if y > 0.0 { -1 } else { 1 });
                        return;
                    }
                    if self.inventory.mode == GameMode::Creative {
                        let active_tab = self.inventory.active_tab.min(12);
                        let count = self
                            .inventory
                            .hud_sprites
                            .creative_tabs
                            .get(active_tab)
                            .map(|v| v.len())
                            .unwrap_or(0)
                            .max(self.inventory.catalog.len());
                        let max_row = ((count + 8) / 9).saturating_sub(5);
                        if y < 0.0 {
                            self.inventory.creative_scroll_row = (self.inventory.creative_scroll_row + 1).min(max_row);
                        } else if y > 0.0 {
                            self.inventory.creative_scroll_row = self.inventory.creative_scroll_row.saturating_sub(1);
                        }
                        return;
                    }
                }
                if self.screen == ScreenState::KeyBinds {
                    let max_scroll = (crate::settings::KEYBIND_COUNT + 4).saturating_sub(8);
                    if y < 0.0 {
                        self.keybind_scroll = (self.keybind_scroll + 1).min(max_scroll);
                    } else if y > 0.0 {
                        self.keybind_scroll = self.keybind_scroll.saturating_sub(1);
                    }
                    return;
                }
                if self.screen == ScreenState::Language {
                    let total = i18n::filter_languages(&self.language_search).len();
                    let max_scroll = total.saturating_sub(8);
                    if y < 0.0 {
                        self.language_scroll = (self.language_scroll + 1).min(max_scroll);
                    } else if y > 0.0 {
                        self.language_scroll = self.language_scroll.saturating_sub(1);
                    }
                    return;
                }
                if self.screen == ScreenState::SingleplayerWorlds {
                    let max_scroll = self.local_worlds.len().saturating_sub(3);
                    if y < 0.0 {
                        self.world_scroll = (self.world_scroll + 1).min(max_scroll);
                    } else if y > 0.0 {
                        self.world_scroll = self.world_scroll.saturating_sub(1);
                    }
                    return;
                }
                if self.screen != ScreenState::InGame {
                    return;
                }
                if self.spectator.active {
                    self.spectator.adjust_speed(y);
                } else if y > 0.0 {
                    self.cycle_slot(-1);
                } else if y < 0.0 {
                    self.cycle_slot(1);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(w) = self.window.as_ref() {
                    let sz = w.inner_size();
                    if sz.width > 0 && sz.height > 0 {
                        let nx = (position.x as f32 / sz.width as f32) * 2.0 - 1.0;
                        let ny = 1.0 - (position.y as f32 / sz.height as f32) * 2.0;
                        self.cursor_ndc = (nx, ny);
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.loading.is_some() || self.screen == ScreenState::Chat {
                    return;
                }
                if state == ElementState::Released {
                    if button == MouseButton::Left {
                        self.reset_mining();
                    } else if button == MouseButton::Right {
                        self.fp_arm.shield_blocking = false;
                    }
                    return;
                }

                // Modal screens (MainMenu, PauseMenu, Inventory, CraftingTable, Furnace, Social overlay)
                if self.screen.is_modal() || self.vanilla_modals.social_open {
                    let (nx, ny) = self.cursor_ndc;
                    let shift_held = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
                    if let Some(hit) = self.ui_hitboxes.iter().rev().find(|b| b.contains(nx, ny)).copied() {
                        match (button, hit.action) {
                            (MouseButton::Right, UiAction::SelectHotbarSlot(slot)) => {
                                self.handle_ui_action(UiAction::SplitHotbarSlot(slot), event_loop);
                            }
                            (MouseButton::Left, UiAction::SelectHotbarSlot(slot)) if shift_held => {
                                self.handle_ui_action(UiAction::QuickMoveHotbarSlot(slot), event_loop);
                            }
                            (MouseButton::Left, UiAction::SelectHotbarSlot(slot)) if self.screen == ScreenState::Inventory => {
                                self.handle_ui_action(UiAction::SelectHotbarSlot(slot), event_loop);
                            }
                            (MouseButton::Right, UiAction::ClickStorageSlot(slot)) => {
                                if let Some(net) = self.net.as_ref() {
                                    let wid = self.remote_window_id.unwrap_or(0);
                                    net.send_container_click(wid, self.remote_window_state_id, (9 + slot) as i16, 1, 0);
                                } else if let Some(msg) = self.inventory.cursor_click_storage(slot, true, false) {
                                    self.set_toast(msg);
                                }
                            }
                            (MouseButton::Left, UiAction::CraftRecipe(r_idx)) if shift_held => {
                                self.handle_ui_action(UiAction::CraftRecipeAll(r_idx), event_loop);
                            }
                            (MouseButton::Left, act) => {
                                self.handle_ui_action(act, event_loop);
                            }
                            _ => {}
                        }
                    } else if matches!(
                        self.screen,
                        ScreenState::Inventory | ScreenState::CraftingTable | ScreenState::Furnace | ScreenState::Chest
                    ) {
                        // Clicking outside the inventory panel puts down / returns the held cursor item
                        if let Some(mut held) = self.inventory.cursor_item.take() {
                            if self.inventory.mode == GameMode::Survival {
                                let cap = self.inventory.catalog[held.catalog_idx].max_stack;
                                for slot in self.inventory.hotbar.iter_mut().chain(self.inventory.storage.iter_mut()) {
                                    if held.count == 0 { break; }
                                    if let Some(st) = slot.as_mut() {
                                        if st.catalog_idx == held.catalog_idx && st.count < cap {
                                            let add = (cap - st.count).min(held.count);
                                            st.count += add;
                                            held.count -= add;
                                        }
                                    }
                                }
                                if held.count > 0 {
                                    let mut pending = Some(held);
                                    for slot in self.inventory.hotbar.iter_mut().chain(self.inventory.storage.iter_mut()) {
                                        if slot.is_none() {
                                            *slot = pending.take();
                                            break;
                                        }
                                    }
                                    if let Some(rem) = pending {
                                        self.inventory.cursor_item = Some(rem);
                                    }
                                }
                            }
                        }
                    }
                    return;
                }

                if !self.cursor_grabbed {
                    self.set_cursor_grab(true);
                    return;
                }
                match button {
                    MouseButton::Left => {
                        self.fp_arm.trigger_swing();
                        self.try_primary_attack_or_mine();
                    }
                    MouseButton::Right => {
                        self.fp_arm.shield_blocking = true;
                        if let Some(net) = self.net.as_ref() {
                            if self.offhand_render_info().is_shield {
                                net.send_use_item(1, self.camera.yaw.to_degrees(), self.camera.pitch.to_degrees());
                            }
                        }
                        self.try_interact_or_place();
                    }
                    MouseButton::Middle => {
                        if let Some(hit) = self.current_target() {
                            let [bx, by, bz] = hit.block;
                            let target_blk = self.world.get_block(bx, by, bz);
                            if let Some(net) = self.net.as_ref() {
                                net.send_pick_item_from_block(bx, by, bz, false);
                            }
                            if let Some(name) = self.inventory.pick_block(target_blk, &self.registry) {
                                self.held_label_timer = Instant::now();
                                self.audio.play(SoundEvent::UiClick);
                                self.set_toast(format!("PICKED {}", name.to_ascii_uppercase()));
                            }
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::Touch(touch) => {
                if self.loading.is_some() {
                    return;
                }
                let (w, h) = self
                    .window
                    .as_ref()
                    .map(|win| {
                        let sz = win.inner_size();
                        (sz.width.max(1) as f32, sz.height.max(1) as f32)
                    })
                    .unwrap_or((1280.0, 720.0));
                let x = touch.location.x as f32;
                let y = touch.location.y as f32;
                let in_game = self.screen == ScreenState::InGame;
                let out = match touch.phase {
                    winit::event::TouchPhase::Started => {
                        self.touch.on_touch_start(touch.id, x, y, w, h, in_game)
                    }
                    winit::event::TouchPhase::Moved => {
                        self.touch.on_touch_move(touch.id, x, y);
                        None
                    }
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                        if !self.touch.mine_held() {
                            self.reset_mining();
                        }
                        self.touch.on_touch_end(touch.id, x, y)
                    }
                };
                if let Some(ev) = out {
                    match ev {
                        TouchEventOut::UiTap(tx, ty) => {
                            let nx = (tx / w) * 2.0 - 1.0;
                            let ny = 1.0 - (ty / h) * 2.0;
                            self.cursor_ndc = (nx, ny);
                            if let Some(hit) = self.ui_hitboxes.iter().find(|b| b.contains(nx, ny)).copied() {
                                self.handle_ui_action(hit.action, event_loop);
                            }
                        }
                        TouchEventOut::HotbarSelect(slot) => {
                            self.inventory.selected_slot = slot.min(8);
                            self.audio.play(SoundEvent::UiClick);
                        }
                        TouchEventOut::AttackTap => self.try_primary_attack_or_mine(),
                        TouchEventOut::UseTap => self.try_interact_or_place(),
                        TouchEventOut::ToggleSneak => {
                            self.set_toast(if self.touch.sneak_toggled { "SNEAK: ON" } else { "SNEAK: OFF" });
                        }
                        TouchEventOut::ToggleInventory => self.set_screen(ScreenState::Inventory),
                        TouchEventOut::ToggleChat => self.set_screen(ScreenState::Chat),
                        TouchEventOut::TogglePause => self.set_screen(ScreenState::PauseMenu),
                        TouchEventOut::ToggleCameraF5 => {
                            self.camera.perspective = self.camera.perspective.cycle();
                            self.set_toast(format!("Camera -> {}", self.camera.perspective.label()));
                        }
                        TouchEventOut::ToggleTabList => {
                            self.touch_tab_toggle = !self.touch_tab_toggle;
                        }
                        TouchEventOut::DropOrOffhand => {
                            if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                if let Some(net) = self.net.as_ref() {
                                    net.send_swap_offhand();
                                }
                                self.set_toast("Swapped Off-Hand");
                            } else if let Some(net) = self.net.as_ref() {
                                net.send_drop_item(false);
                            }
                        }
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.set_cursor_grab(false);
                self.keys.clear();
                self.reset_mining();
            }
            WindowEvent::Ime(ime) => {
                match ime {
                    winit::event::Ime::Preedit(text, _) => {
                        self.ime_state.set_preedit(text);
                    }
                    winit::event::Ime::Commit(text) => {
                        self.ime_state.clear_preedit();
                        if self.vanilla_modals.sign_editor_open && !text.is_empty() {
                            let line = &mut self.vanilla_modals.sign_lines[self.vanilla_modals.sign_active_line.min(3)];
                            if line.chars().count() < 15 {
                                line.push_str(&text);
                            }
                        } else if self.screen == ScreenState::Chat && !text.is_empty() {
                            self.chat_input.push_str(&text);
                        }
                    }
                    _ => {
                        self.ime_state.clear_preedit();
                    }
                }
            }
            _ => {}
        }
    }
}
