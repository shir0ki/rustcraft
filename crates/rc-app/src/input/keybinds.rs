//! Keyboard input, keybind dispatch, chat/modal text shortcuts & F3 chord state machine.

use super::ime::pop_last_word;
use crate::*;

/// if any `F3 + <key>` chord fires before release, releasing `F3` does NOT toggle the main overlay.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct F3ChordState {
    pub f3_held: bool,
    pub chord_used: bool,
}

impl F3ChordState {
    /// Handle `F3` key press. Returns `true` if `Alt+F3` should immediately toggle the frame-time graph.
    pub fn on_f3_press(&mut self, alt_held: bool) -> bool {
        self.f3_held = true;
        if alt_held {
            self.chord_used = true;
            true
        } else {
            self.chord_used = false;
            false
        }
    }

    /// Record that an `F3 + <key>` combination was triggered while `F3` is held.
    pub fn mark_chord_used(&mut self) {
        if self.f3_held {
            self.chord_used = true;
        }
    }

    /// Handle `F3` key release. Returns `true` iff the main F3 debug HUD should toggle.
    pub fn on_f3_release(&mut self) -> bool {
        let should_toggle = self.f3_held && !self.chord_used;
        self.f3_held = false;
        self.chord_used = false;
        should_toggle
    }
}

pub use rc_config::settings::{detect_keybind_conflicts, reset_keybinds_to_default};

impl App {
    pub(super) fn handle_keyboard_input(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: winit::event::KeyEvent,
    ) {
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
                        } else if let Some(name) = keycode_to_bind_name(code) {
                            self.settings.controls.set_bind(target_idx, Some(name));
                            let conflicts = detect_keybind_conflicts(&self.settings.controls);
                            let partners = conflicts.conflict_partners(target_idx);
                            if !partners.is_empty() {
                                let partner_labels: Vec<&str> = partners
                                    .iter()
                                    .filter_map(|&i| {
                                        crate::settings::KEYBIND_DEFS.get(i).map(|d| d.label)
                                    })
                                    .collect();
                                let key_disp = crate::settings::bind_name_display_zh(
                                    self.settings.controls.bind_of(target_idx),
                                );
                                let msg = format!(
                                    "按键冲突：[{}] 与「{}」重复",
                                    key_disp,
                                    partner_labels.join("、")
                                );
                                crate::platform::log_blackbox("WARN", &msg);
                                self.set_toast(msg);
                            }
                        }
                        self.keybind_listening = None;
                        self.audio.play(SoundEvent::UiClick);
                        self.persist_settings();
                    }
                }
                return;
            } else if event.state == ElementState::Pressed && !event.repeat {
                let ctrl = self.keys.contains(&KeyCode::ControlLeft)
                    || self.keys.contains(&KeyCode::ControlRight)
                    || self.keys.contains(&KeyCode::SuperLeft)
                    || self.keys.contains(&KeyCode::SuperRight);
                if ctrl {
                    if let PhysicalKey::Code(KeyCode::KeyR) = event.physical_key {
                        let restored = reset_keybinds_to_default(&mut self.settings.controls);
                        if restored > 0 {
                            self.audio.play(SoundEvent::UiClick);
                            self.persist_settings();
                            self.set_toast("所有按键绑定已恢复默认");
                        }
                        return;
                    }
                }
            }
        }
        if self.screen == ScreenState::InGame
            && event.state == ElementState::Pressed
            && !event.repeat
        {
            if let PhysicalKey::Code(code) = event.physical_key {
                if self.settings.controls.sneak_toggle
                    && self.settings.controls.matches_keycode(5, code)
                {
                    self.sneak_toggled_on = !self.sneak_toggled_on;
                }
                if self.settings.controls.sprint_toggle
                    && self.settings.controls.matches_keycode(6, code)
                {
                    self.sprint_toggled_on = !self.sprint_toggled_on;
                }
            }
        }
        if matches!(
            self.screen,
            ScreenState::EditServer | ScreenState::DirectConnect
        ) {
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
                        let ctrl = self.keys.contains(&KeyCode::ControlLeft)
                            || self.keys.contains(&KeyCode::ControlRight)
                            || self.keys.contains(&KeyCode::SuperLeft)
                            || self.keys.contains(&KeyCode::SuperRight);
                        let target = if self.screen == ScreenState::DirectConnect
                            || self.server_form_addr_focused
                        {
                            &mut self.server_form_addr
                        } else {
                            &mut self.server_form_name
                        };
                        if ctrl {
                            pop_last_word(target);
                        } else {
                            target.pop();
                        }
                    }
                    Key::Character(txt) => {
                        let cmd = self.keys.contains(&KeyCode::ControlLeft)
                            || self.keys.contains(&KeyCode::ControlRight)
                            || self.keys.contains(&KeyCode::SuperLeft)
                            || self.keys.contains(&KeyCode::SuperRight);
                        let target = if self.screen == ScreenState::DirectConnect
                            || self.server_form_addr_focused
                        {
                            &mut self.server_form_addr
                        } else {
                            &mut self.server_form_name
                        };
                        if cmd && txt.eq_ignore_ascii_case("v") {
                            let avail = 96usize.saturating_sub(target.chars().count());
                            if let Some(clip) = crate::platform::clipboard_read(avail) {
                                target.push_str(&clip);
                            }
                        } else if cmd && txt.eq_ignore_ascii_case("c") {
                            crate::platform::clipboard_write(target);
                        } else if !cmd {
                            for ch in txt.chars() {
                                if !ch.is_control() && target.chars().count() < 96 {
                                    target.push(ch);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            return;
        }
        if self.screen == ScreenState::EditWorld {
            if event.state == ElementState::Pressed {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        self.set_screen(ScreenState::SingleplayerWorlds);
                    }
                    Key::Named(NamedKey::Enter) => {
                        self.handle_ui_action(UiAction::SaveEditWorldName, event_loop);
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.vanilla_modals.edit_world_name.pop();
                    }
                    _ => {
                        if let Some(txt) = event.text.as_deref() {
                            for ch in txt.chars() {
                                if !ch.is_control()
                                    && self.vanilla_modals.edit_world_name.chars().count() < 40
                                {
                                    self.vanilla_modals.edit_world_name.push(ch);
                                }
                            }
                        }
                    }
                }
            }
            return;
        }
        #[cfg(feature = "offline-sandbox")]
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
                        let ctrl = self.keys.contains(&KeyCode::ControlLeft)
                            || self.keys.contains(&KeyCode::ControlRight)
                            || self.keys.contains(&KeyCode::SuperLeft)
                            || self.keys.contains(&KeyCode::SuperRight);
                        let target = if self.create_world_seed_focused {
                            &mut self.create_world_draft.seed
                        } else {
                            &mut self.create_world_draft.display_name
                        };
                        if ctrl {
                            pop_last_word(target);
                        } else {
                            target.pop();
                        }
                    }
                    Key::Named(NamedKey::Space) => {
                        if !self.create_world_seed_focused
                            && self.create_world_draft.display_name.chars().count() < 40
                        {
                            self.create_world_draft.display_name.push(' ');
                        }
                    }
                    Key::Character(txt) => {
                        let cmd = self.keys.contains(&KeyCode::ControlLeft)
                            || self.keys.contains(&KeyCode::ControlRight)
                            || self.keys.contains(&KeyCode::SuperLeft)
                            || self.keys.contains(&KeyCode::SuperRight);
                        let (target, cap) = if self.create_world_seed_focused {
                            (&mut self.create_world_draft.seed, 32usize)
                        } else {
                            (&mut self.create_world_draft.display_name, 40usize)
                        };
                        if cmd && txt.eq_ignore_ascii_case("v") {
                            let avail = cap.saturating_sub(target.chars().count());
                            if let Some(clip) = crate::platform::clipboard_read(avail) {
                                target.push_str(&clip);
                            }
                        } else if cmd && txt.eq_ignore_ascii_case("c") {
                            crate::platform::clipboard_write(target);
                        } else if !cmd {
                            for ch in txt.chars() {
                                if !ch.is_control() && target.chars().count() < cap {
                                    target.push(ch);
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
                        if self.language_search.chars().count() < 32 {
                            self.language_search.push(' ');
                            self.language_scroll = 0;
                        }
                    }
                    Key::Character(txt) => {
                        for ch in txt.chars() {
                            if !ch.is_control() && self.language_search.chars().count() < 32 {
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
                        if self.world_search.chars().count() < 32 {
                            self.world_search.push(' ');
                            self.world_scroll = 0;
                        }
                    }
                    Key::Character(txt) => {
                        for ch in txt.chars() {
                            if !ch.is_control() && self.world_search.chars().count() < 32 {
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

        if matches!(
            self.screen,
            ScreenState::Inventory | ScreenState::CraftingTable | ScreenState::Furnace
        ) && self.inventory.recipe_book_panel.open
            && self.inventory.recipe_book_panel.search_focused
        {
            if event.state == ElementState::Pressed {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Enter) => {
                        self.inventory.recipe_book_panel.search_focused = false;
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.inventory.recipe_book_panel.search_query.pop();
                    }
                    Key::Named(NamedKey::Space) => {
                        if self.inventory.recipe_book_panel.search_query.chars().count() < 32 {
                            self.inventory.recipe_book_panel.search_query.push(' ');
                        }
                    }
                    Key::Character(txt) => {
                        for ch in txt.chars() {
                            if !ch.is_control()
                                && self.inventory.recipe_book_panel.search_query.chars().count() < 32
                            {
                                self.inventory.recipe_book_panel.search_query.push(ch);
                            }
                        }
                    }
                    _ => {}
                }
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.recipe_book.search_focused =
                        self.inventory.recipe_book_panel.search_focused;
                    self.recipe_book.search_query =
                        self.inventory.recipe_book_panel.search_query.clone();
                    self.recipe_book.cursor = 0;
                }
            }
            return;
        }

        if self.screen == ScreenState::Chat {
            if event.state == ElementState::Pressed {
                if self.chat_editor.as_str() != self.chat_input {
                    let cur = self.chat_input.clone();
                    self.chat_editor.set_text(cur);
                }
                let ctrl = self.keys.contains(&KeyCode::ControlLeft)
                    || self.keys.contains(&KeyCode::ControlRight)
                    || self.keys.contains(&KeyCode::SuperLeft)
                    || self.keys.contains(&KeyCode::SuperRight);
                let shift = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        self.chat_suggestions.clear();
                        self.chat_sent_cursor = None;
                        self.set_screen(ScreenState::InGame);
                    }
                    Key::Named(NamedKey::Enter) => {
                        let line = self.chat_editor.take_text();
                        self.chat_input.clear();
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
                    Key::Named(NamedKey::ArrowLeft) => {
                        self.chat_editor.move_left(shift, ctrl);
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        self.chat_editor.move_right(shift, ctrl);
                    }
                    Key::Named(NamedKey::Home) => {
                        self.chat_editor.move_home(shift);
                    }
                    Key::Named(NamedKey::End) => {
                        self.chat_editor.move_end(shift);
                    }
                    Key::Named(NamedKey::ArrowUp) => {
                        if !self.chat_suggestions.is_empty() {
                            let len = self.chat_suggestions.len();
                            self.chat_suggestion_idx = (self.chat_suggestion_idx + len - 1) % len;
                        } else if !self.chat_sent_history.is_empty() {
                            let next = match self.chat_sent_cursor {
                                None => self.chat_sent_history.len() - 1,
                                Some(i) => i.saturating_sub(1),
                            };
                            self.chat_sent_cursor = Some(next);
                            let hist = self.chat_sent_history[next].clone();
                            self.chat_editor.set_text(hist);
                            self.chat_input = self.chat_editor.as_str().to_owned();
                            self.chat_suggestions.clear();
                        }
                    }
                    Key::Named(NamedKey::PageUp) => {
                        self.chat_scroll =
                            (self.chat_scroll + 4).min(self.chat_history.len().saturating_sub(1));
                    }
                    Key::Named(NamedKey::PageDown) => {
                        self.chat_scroll = self.chat_scroll.saturating_sub(4);
                    }
                    Key::Named(NamedKey::ArrowDown) => {
                        if !self.chat_suggestions.is_empty() {
                            let len = self.chat_suggestions.len();
                            self.chat_suggestion_idx = (self.chat_suggestion_idx + 1) % len;
                        } else if let Some(i) = self.chat_sent_cursor {
                            if i + 1 < self.chat_sent_history.len() {
                                let next = i + 1;
                                self.chat_sent_cursor = Some(next);
                                let hist = self.chat_sent_history[next].clone();
                                self.chat_editor.set_text(hist);
                                self.chat_input = self.chat_editor.as_str().to_owned();
                            } else {
                                self.chat_sent_cursor = None;
                                self.chat_editor.clear();
                                self.chat_input.clear();
                            }
                            self.chat_suggestions.clear();
                        }
                    }
                    Key::Named(NamedKey::Tab) => {
                        if !self.chat_suggestions.is_empty() {
                            let pick = self.chat_suggestions
                                [self.chat_suggestion_idx % self.chat_suggestions.len()]
                            .clone();
                            self.chat_input = crate::ui::multiplayer_hud::apply_chat_suggestion(
                                &self.chat_input,
                                &pick,
                            );
                            self.chat_editor.set_text(self.chat_input.clone());
                            self.chat_suggestion_idx =
                                (self.chat_suggestion_idx + 1) % self.chat_suggestions.len();
                        } else {
                            self.refresh_chat_suggestions(true);
                        }
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.chat_editor.backspace(ctrl);
                        self.chat_input = self.chat_editor.as_str().to_owned();
                        self.refresh_chat_suggestions(false);
                    }
                    Key::Named(NamedKey::Delete) => {
                        self.chat_editor.delete(ctrl);
                        self.chat_input = self.chat_editor.as_str().to_owned();
                        self.refresh_chat_suggestions(false);
                    }
                    Key::Named(NamedKey::Space) => {
                        self.chat_editor.insert_str(" ");
                        self.chat_input = self.chat_editor.as_str().to_owned();
                        self.refresh_chat_suggestions(false);
                    }
                    Key::Character(txt) => {
                        if ctrl && txt.eq_ignore_ascii_case("a") {
                            self.chat_editor.select_all();
                        } else if ctrl && txt.eq_ignore_ascii_case("c") {
                            let clip = self.chat_editor.copy_selection_or_all();
                            crate::platform::clipboard_write(&clip);
                        } else if ctrl && txt.eq_ignore_ascii_case("x") {
                            let clip = self.chat_editor.cut_selection_or_all();
                            crate::platform::clipboard_write(&clip);
                            self.chat_input = self.chat_editor.as_str().to_owned();
                            self.refresh_chat_suggestions(false);
                        } else if ctrl && txt.eq_ignore_ascii_case("v") {
                            if let Some(clip) = crate::platform::clipboard_read(256) {
                                self.chat_editor.insert_str(&clip);
                                self.chat_input = self.chat_editor.as_str().to_owned();
                                self.refresh_chat_suggestions(false);
                            }
                        } else if !ctrl {
                            self.chat_editor.insert_str(txt);
                            self.chat_input = self.chat_editor.as_str().to_owned();
                            self.refresh_chat_suggestions(false);
                        }
                    }
                    _ => {}
                }
            }
            return;
        }

        // P1-F7-04: While an OS IME composition (preedit) is active, let the IME consume
        // Enter / Escape / Backspace instead of triggering in-game send/close/delete actions.
        if !self.ime_state.preedit.is_empty()
            && matches!(
                event.logical_key,
                Key::Named(NamedKey::Enter | NamedKey::Escape | NamedKey::Backspace)
            )
        {
            return;
        }

        if self.vanilla_modals.cmd_block_open {
            if event.state == ElementState::Pressed {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        self.vanilla_modals.cmd_block_open = false;
                        if self.window_focused && self.screen.captures_cursor() {
                            self.set_cursor_grab(true);
                        }
                        return;
                    }
                    Key::Named(NamedKey::Enter) => {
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
                        self.vanilla_modals.cmd_block_open = false;
                        if self.window_focused && self.screen.captures_cursor() {
                            self.set_cursor_grab(true);
                        }
                        self.set_toast("已发送命令方块更新");
                        return;
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.vanilla_modals.cmd_block_command.pop();
                        return;
                    }
                    Key::Named(NamedKey::Space) => {
                        if self.vanilla_modals.cmd_block_command.chars().count() < 32500 {
                            self.vanilla_modals.cmd_block_command.push(' ');
                        }
                        return;
                    }
                    Key::Character(txt) => {
                        let ctrl = self.keys.contains(&KeyCode::ControlLeft)
                            || self.keys.contains(&KeyCode::ControlRight);
                        if !ctrl {
                            for ch in txt.chars() {
                                if !ch.is_control()
                                    && self.vanilla_modals.cmd_block_command.chars().count() < 32500
                                {
                                    self.vanilla_modals.cmd_block_command.push(ch);
                                }
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
            return;
        }

        if self.vanilla_modals.struct_block_open {
            if event.state == ElementState::Pressed {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        self.vanilla_modals.struct_block_open = false;
                        if self.window_focused && self.screen.captures_cursor() {
                            self.set_cursor_grab(true);
                        }
                        return;
                    }
                    Key::Named(NamedKey::Enter) => {
                        let payload = self.vanilla_modals.build_structure_block_update(0);
                        if let Some(net) = &self.net {
                            net.send_set_structure_block(payload);
                        }
                        self.vanilla_modals.struct_block_open = false;
                        if self.window_focused && self.screen.captures_cursor() {
                            self.set_cursor_grab(true);
                        }
                        self.set_toast("已发送结构方块更新");
                        return;
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.vanilla_modals.struct_block_name.pop();
                        return;
                    }
                    Key::Character(txt) => {
                        let ctrl = self.keys.contains(&KeyCode::ControlLeft)
                            || self.keys.contains(&KeyCode::ControlRight);
                        if !ctrl {
                            for ch in txt.chars() {
                                if !ch.is_control()
                                    && self.vanilla_modals.struct_block_name.chars().count() < 128
                                {
                                    self.vanilla_modals.struct_block_name.push(ch);
                                }
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
            return;
        }

        if self.vanilla_modals.social_open {
            if event.state == ElementState::Pressed {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        self.vanilla_modals.social_open = false;
                        if self.window_focused && self.screen.captures_cursor() {
                            self.set_cursor_grab(true);
                        }
                        return;
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.vanilla_modals.social_search.pop();
                        return;
                    }
                    Key::Named(NamedKey::Space) => {
                        if self.vanilla_modals.social_search.chars().count() < 24 {
                            self.vanilla_modals.social_search.push(' ');
                        }
                        return;
                    }
                    Key::Character(txt) => {
                        let ctrl = self.keys.contains(&KeyCode::ControlLeft)
                            || self.keys.contains(&KeyCode::ControlRight);
                        if !ctrl {
                            for ch in txt.chars() {
                                if !ch.is_control()
                                    && self.vanilla_modals.social_search.chars().count() < 24
                                {
                                    self.vanilla_modals.social_search.push(ch);
                                }
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
            return;
        }

        if self.vanilla_modals.sign_editor_open && event.state == ElementState::Pressed {
            match &event.logical_key {
                Key::Named(NamedKey::Space) => {
                    let line = &mut self.vanilla_modals.sign_lines
                        [self.vanilla_modals.sign_active_line.min(3)];
                    if crate::ui::vanilla_modals::sign_line_visual_width(line) + 5 <= 90 {
                        line.push(' ');
                    }
                    return;
                }
                Key::Character(txt) => {
                    let line = &mut self.vanilla_modals.sign_lines
                        [self.vanilla_modals.sign_active_line.min(3)];
                    for ch in txt.chars() {
                        let w = if ch.is_ascii() { 5 } else { 8 };
                        if !ch.is_control()
                            && crate::ui::vanilla_modals::sign_line_visual_width(line) + w <= 90
                        {
                            line.push(ch);
                        }
                    }
                    return;
                }
                _ => {}
            }
        }

        if self.vanilla_modals.book_open
            && self.vanilla_modals.book_editable
            && event.state == ElementState::Pressed
        {
            match &event.logical_key {
                Key::Named(NamedKey::Space) => {
                    if self.vanilla_modals.book_signing {
                        if self.vanilla_modals.book_title.chars().count() < 16 {
                            self.vanilla_modals.book_title.push(' ');
                        }
                    } else {
                        let idx = self.vanilla_modals.book_page_idx;
                        if let Some(page) = self.vanilla_modals.book_pages.get_mut(idx) {
                            if page.chars().count() < 256 {
                                page.push(' ');
                            }
                        }
                    }
                    return;
                }
                Key::Character(txt) => {
                    if self.vanilla_modals.book_signing {
                        for ch in txt.chars() {
                            if !ch.is_control()
                                && self.vanilla_modals.book_title.chars().count() < 16
                            {
                                self.vanilla_modals.book_title.push(ch);
                            }
                        }
                    } else {
                        let idx = self.vanilla_modals.book_page_idx;
                        if let Some(page) = self.vanilla_modals.book_pages.get_mut(idx) {
                            for ch in txt.chars() {
                                if !ch.is_control() && page.chars().count() < 256 {
                                    page.push(ch);
                                }
                            }
                        }
                    }
                    return;
                }
                _ => {}
            }
        }

        if self.screen == ScreenState::Anvil && event.state == ElementState::Pressed {
            match &event.logical_key {
                Key::Named(NamedKey::Backspace) => {
                    self.vanilla_modals.anvil_rename.pop();
                    if let Some(net) = self.net.as_ref() {
                        net.send_rename_item(self.vanilla_modals.anvil_rename.clone());
                    }
                    return;
                }
                Key::Named(NamedKey::Space) => {
                    if self.vanilla_modals.anvil_rename.chars().count() < 50 {
                        self.vanilla_modals.anvil_rename.push(' ');
                        if let Some(net) = self.net.as_ref() {
                            net.send_rename_item(self.vanilla_modals.anvil_rename.clone());
                        }
                    }
                    return;
                }
                Key::Character(txt) => {
                    let mut changed = false;
                    for ch in txt.chars() {
                        if !ch.is_control() && self.vanilla_modals.anvil_rename.chars().count() < 50
                        {
                            self.vanilla_modals.anvil_rename.push(ch);
                            changed = true;
                        }
                    }
                    if changed {
                        if let Some(net) = self.net.as_ref() {
                            net.send_rename_item(self.vanilla_modals.anvil_rename.clone());
                        }
                    }
                    return;
                }
                _ => {}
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
                            | ScreenState::VideoSettings
                            | ScreenState::MusicSounds
                            | ScreenState::Controls
                            | ScreenState::MouseSettings
                            | ScreenState::KeyBinds
                            | ScreenState::FontSettings
                            | ScreenState::Language
                            | ScreenState::ShaderPacks => {
                                self.pop_screen();
                                self.audio.play(SoundEvent::UiClick);
                            }
                            ScreenState::Multiplayer => {
                                if self.vanilla_modals.disconnected_reason.is_some() {
                                    self.vanilla_modals.disconnected_reason = None;
                                } else {
                                    self.set_screen(ScreenState::MainMenu);
                                }
                            }
                            ScreenState::SingleplayerWorlds => {
                                self.set_screen(ScreenState::MainMenu)
                            }
                            ScreenState::CreateWorld | ScreenState::EditWorld => {
                                self.set_screen(ScreenState::SingleplayerWorlds)
                            }
                            ScreenState::EditServer | ScreenState::DirectConnect => {
                                self.set_screen(ScreenState::Multiplayer)
                            }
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
                            ScreenState::AssetSetupWizard => {
                                // Handled exclusively by egui-winit modern management layer.
                            }
                            ScreenState::Advancements | ScreenState::Statistics => {
                                self.vanilla_modals.advancements_dragging = false;
                                self.pop_screen();
                            }
                            ScreenState::Dead => {}
                        }
                        return;
                    }
                    if !event.repeat && self.loading.is_none() {
                        // Dynamic custom KeyBinds dispatch (all 24 actions from Controls -> Key Binds)
                        let f3_held = self.f3_chord.f3_held || self.keys.contains(&KeyCode::F3);
                        let f3_chord = f3_held && !self.settings.controls.matches_keycode(18, code);
                        if !f3_chord {
                            if self.screen == ScreenState::InGame
                                && self.settings.controls.matches_keycode(4, code)
                            {
                                let now = self.start_time.elapsed().as_secs_f32();
                                if (self.inventory.mode == GameMode::Creative
                                    || self.may_fly_server)
                                    && now - self.last_jump_tap_secs <= 0.30
                                {
                                    self.fly_mode = !self.fly_mode;
                                    if let Some(net) = self.net.as_ref() {
                                        net.send_player_abilities(self.fly_mode);
                                    }
                                    self.last_jump_tap_secs = -10.0;
                                } else {
                                    // N17 (v186): Press Space mid-air while falling with intact Elytra -> StartFallFlying (8)
                                    if !self.fly_mode
                                        && !self.elytra_gliding
                                        && self.riding_vehicle_id.is_none()
                                        && !self.player.on_ground
                                        && !self.player.in_water
                                        && self.player.vel.y < 0.0
                                        && self.has_intact_elytra()
                                    {
                                        self.elytra_gliding = true;
                                        if let Some(net) = self.net.as_ref() {
                                            net.send_player_command(self.local_entity_id, 8);
                                        }
                                    }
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
                            if self.screen == ScreenState::InGame
                                && self.settings.controls.matches_keycode(14, code)
                            {
                                // 1.21.9 Vanilla Chat Drafts: restore any unsent draft when reopening chat
                                self.set_screen(ScreenState::Chat);
                                return;
                            }
                            if self.screen == ScreenState::InGame
                                && self.settings.controls.matches_keycode(10, code)
                            {
                                let entire_stack = self.keys.contains(&KeyCode::ControlLeft)
                                    || self.keys.contains(&KeyCode::ControlRight);
                                if let Some(net) = self.net.as_ref() {
                                    net.send_drop_item(entire_stack);
                                } else if let Some((item_id, qty, col)) =
                                    self.inventory.drop_selected(entire_stack)
                                {
                                    let drop_pos = self.camera.pos + self.camera.forward() * 1.4;
                                    self.drops.spawn(drop_pos, item_id, qty, col);
                                    self.audio.play(SoundEvent::UiClick);
                                }
                                self.hand_swing = 0.5;
                                return;
                            }
                            if self.screen == ScreenState::InGame
                                && self.settings.controls.matches_keycode(12, code)
                            {
                                if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                    if let Some(net) = self.net.as_ref() {
                                        net.send_swap_offhand();
                                    }
                                    if self.net.is_none() {
                                        self.inventory
                                            .swap_selected_with_offhand(&mut self.offhand_slot);
                                        self.held_label_timer = Instant::now();
                                    }
                                    self.hand_swing = 0.6;
                                }
                                return;
                            }
                            if self.settings.controls.matches_keycode(15, code) {
                                let dir = self
                                    .save_path
                                    .parent()
                                    .unwrap_or(std::path::Path::new("."))
                                    .join("screenshots");
                                if let Some(renderer) = self.renderer.as_mut() {
                                    renderer.request_screenshot(dir);
                                }
                                return;
                            }
                            if self.screen == ScreenState::InGame
                                && self.settings.controls.matches_keycode(16, code)
                            {
                                self.camera.perspective = self.camera.perspective.cycle();
                                return;
                            }
                            if self.screen == ScreenState::InGame
                                && self.settings.controls.matches_keycode(17, code)
                            {
                                self.hide_hud = !self.hide_hud;
                                return;
                            }
                            if self.settings.controls.matches_keycode(18, code) {
                                let alt_held = self.keys.contains(&KeyCode::AltLeft)
                                    || self.keys.contains(&KeyCode::AltRight);
                                if self.f3_chord.on_f3_press(alt_held) {
                                    self.frame_metrics.visible = !self.frame_metrics.visible;
                                    if self.frame_metrics.visible {
                                        self.show_debug_hud = true;
                                    }
                                    self.push_chat(format!(
                                        "[Debug]: Frame-time oscilloscope (Alt+F3): {}",
                                        if self.frame_metrics.visible {
                                            "shown"
                                        } else {
                                            "hidden"
                                        }
                                    ));
                                }
                                self.keys.insert(code);
                                return;
                            }
                            if self.settings.controls.matches_keycode(19, code) {
                                self.handle_ui_action(UiAction::ToggleShaders, event_loop);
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
                            if self.screen == ScreenState::InGame
                                && self.settings.controls.matches_keycode(24, code)
                            {
                                let on = self.camera.toggle_cinematic();
                                self.set_toast(if on {
                                    "电影镜头: 开启"
                                } else {
                                    "电影镜头: 关闭"
                                });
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
                                self.chat_editor.set_text("/".to_owned());
                                self.set_screen(ScreenState::Chat);
                                self.refresh_chat_suggestions(false);
                                return;
                            }
                            KeyCode::F11 => {
                                self.toggle_fullscreen();
                                return;
                            }
                            code if f3_held && matches!(
                                crate::debug_overlays::resolve_f3_chord(code),
                                Some(
                                    crate::debug_overlays::DebugChordAction::ToggleHitboxes
                                    | crate::debug_overlays::DebugChordAction::ToggleChunkBorders
                                    | crate::debug_overlays::DebugChordAction::ToggleAdvancedTooltips
                                    | crate::debug_overlays::DebugChordAction::ReloadResourcePacksAndAudio
                                    | crate::debug_overlays::DebugChordAction::ReloadAudioAndSubtitles
                                    | crate::debug_overlays::DebugChordAction::ReloadChunks
                                    | crate::debug_overlays::DebugChordAction::CycleRenderDistance
                                    | crate::debug_overlays::DebugChordAction::ToggleCreativeSpectator
                                    | crate::debug_overlays::DebugChordAction::TogglePauseOnLostFocus
                                )
                            ) => {
                                use crate::debug_overlays::DebugChordAction;
                                let is_java = self.edition_state.edition == rc_proto::ServerEdition::Java;
                                match crate::debug_overlays::resolve_f3_chord(code) {
                                    Some(DebugChordAction::ToggleHitboxes) if is_java => {
                                        self.f3_chord.mark_chord_used();
                                        self.debug_hitboxes = !self.debug_hitboxes;
                                        let state = if self.debug_hitboxes { "shown" } else { "hidden" };
                                        self.push_chat(format!("[Debug]: Hitboxes & sightlines: {state}"));
                                        self.set_toast(format!("实体碰撞箱/视线: {}", if self.debug_hitboxes { "开启" } else { "关闭" }));
                                        return;
                                    }
                                    Some(DebugChordAction::ToggleChunkBorders) if is_java => {
                                        self.f3_chord.mark_chord_used();
                                        self.debug_chunk_borders = !self.debug_chunk_borders;
                                        let state = if self.debug_chunk_borders { "shown" } else { "hidden" };
                                        self.push_chat(format!("[Debug]: Chunk borders: {state}"));
                                        self.set_toast(format!("区块边界: {}", if self.debug_chunk_borders { "开启" } else { "关闭" }));
                                        return;
                                    }
                                    Some(DebugChordAction::ToggleAdvancedTooltips) => {
                                        self.f3_chord.mark_chord_used();
                                        self.debug_tools.advanced_tooltips_f3h = !self.debug_tools.advanced_tooltips_f3h;
                                        let state = if self.debug_tools.advanced_tooltips_f3h { "shown" } else { "hidden" };
                                        let detail = if self.debug_tools.advanced_tooltips_f3h {
                                            self.inventory
                                                .selected_item()
                                                .map(|item| {
                                                    let lines = crate::debug_overlays::format_advanced_item_tooltip(item.id, None, 0);
                                                    format!(" ({})", lines.join(" | "))
                                                })
                                                .unwrap_or_default()
                                        } else {
                                            String::new()
                                        };
                                        self.push_chat(format!("[Debug]: Advanced tooltips: {state}{detail}"));
                                        self.set_toast(format!("物品高级提示 (F3+H): {}", if self.debug_tools.advanced_tooltips_f3h { "开启" } else { "关闭" }));
                                        return;
                                    }
                                    Some(DebugChordAction::ReloadResourcePacksAndAudio) if is_java => {
                                        self.f3_chord.mark_chord_used();
                                        self.audio.reload_device();
                                        self.spawn_async_atlas_reload(
                                            self.net_cache.active_server_pack.clone(),
                                            None,
                                            "资源包与音频设备已重载".to_owned(),
                                        );
                                        self.push_chat("[Debug]: Reloading resource packs & audio device in background...".to_owned());
                                        self.set_toast("正在后台重载资源包与音频设备...");
                                        return;
                                    }
                                    Some(DebugChordAction::ReloadAudioAndSubtitles) if is_java => {
                                        self.f3_chord.mark_chord_used();
                                        self.audio.reload_device();
                                        self.subtitles.enabled = !self.subtitles.enabled;
                                        self.settings.audio.show_subtitles = self.subtitles.enabled;
                                        self.push_chat(format!("[Debug]: Audio device reloaded | Subtitles: {}", if self.subtitles.enabled { "ON" } else { "OFF" }));
                                        self.set_toast(format!("音频已重载 | 字幕: {}", if self.subtitles.enabled { "开启" } else { "关闭" }));
                                        return;
                                    }
                                    Some(DebugChordAction::ReloadChunks) if is_java => {
                                        self.f3_chord.mark_chord_used();
                                        self.mesh_cache.clear();
                                        if let Some(r) = self.renderer.as_mut() {
                                            r.upload_meshes(Vec::new());
                                        }
                                        self.push_chat("[Debug]: Reloaded all chunks".to_owned());
                                        return;
                                    }
                                    Some(DebugChordAction::CycleRenderDistance) if is_java => {
                                        self.f3_chord.mark_chord_used();
                                        let shift = self.keys.contains(&KeyCode::ShiftLeft)
                                            || self.keys.contains(&KeyCode::ShiftRight);
                                        let cur = self.settings.video.render_distance as i32;
                                        let next = if shift {
                                            (cur - 1).max(2)
                                        } else {
                                            (cur + 1).min(32)
                                        } as u8;
                                        self.settings.video.render_distance = next;
                                        self.push_chat(format!("[Debug]: Render Distance: {next}"));
                                        self.set_toast(format!("渲染距离 (F3+F): {next} 区块"));
                                        return;
                                    }
                                    Some(DebugChordAction::ToggleCreativeSpectator) if is_java => {
                                        self.f3_chord.mark_chord_used();
                                        let cmd = self.debug_tools.toggle_f3_n();
                                        self.spectator.active = cmd.contains("spectator");
                                        if let Some(net) = &self.net {
                                            net.send_chat(cmd);
                                        }
                                        self.push_chat(format!("[Debug]: {cmd}"));
                                        self.set_toast(format!(
                                            "游戏模式 (F3+N): {}",
                                            if self.spectator.active { "旁观" } else { "创造" }
                                        ));
                                        return;
                                    }
                                    Some(DebugChordAction::TogglePauseOnLostFocus) => {
                                        self.f3_chord.mark_chord_used();
                                        self.debug_tools.pause_on_lost_focus =
                                            !self.debug_tools.pause_on_lost_focus;
                                        let en = self.debug_tools.pause_on_lost_focus;
                                        self.push_chat(format!(
                                            "[Debug]: Pause on lost focus: {}",
                                            if en { "enabled" } else { "disabled" }
                                        ));
                                        self.set_toast(format!(
                                            "失焦自动暂停 (F3+P): {}",
                                            if en { "开启" } else { "关闭" }
                                        ));
                                        return;
                                    }
                                    _ => {}
                                }
                            }
                            KeyCode::KeyC if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                self.f3_chord.mark_chord_used();
                                let p = self.player.pos;
                                let yaw_deg = self.camera.yaw.to_degrees();
                                let pitch_deg = self.camera.pitch.to_degrees();
                                let dim_id = match self.dimension {
                                    Dimension::Overworld => "minecraft:overworld",
                                    Dimension::Nether => "minecraft:the_nether",
                                    Dimension::TheEnd => "minecraft:the_end",
                                };
                                let cmd = vanilla_polish::ImeInputState::format_f3_c_tp(
                                    dim_id,
                                    [p.x, p.y, p.z],
                                    yaw_deg,
                                    pitch_deg,
                                );
                                crate::platform::clipboard_write(&cmd);
                                self.ime_state.last_copied_tp = Some(cmd.clone());
                                self.push_chat(format!("[Debug]: 已复制到剪贴板: {cmd}"));
                            }
                            KeyCode::KeyC if (self.keys.contains(&KeyCode::ControlLeft)
                                || self.keys.contains(&KeyCode::ControlRight)
                                || self.keys.contains(&KeyCode::SuperLeft)
                                || self.keys.contains(&KeyCode::SuperRight))
                                && self.vanilla_modals.realms_device_code.is_some() =>
                            {
                                if let Some((_, ref user_code)) = self.vanilla_modals.realms_device_code {
                                    if crate::platform::clipboard_write(user_code) {
                                        self.set_toast(format!("设备码 {user_code} 已复制到剪贴板"));
                                    }
                                }
                            }
                            KeyCode::KeyV if self.keys.contains(&KeyCode::F3) => {
                                self.f3_chord.mark_chord_used();
                                // 1.21.6: F3 + V prints client-side version info in chat
                                self.push_chat(format!(
                                    "[Debug]: RustCraft {} (Protocol {}, wgpu 24)",
                                    rc_data::VANILLA_VERSION,
                                    rc_data::DEFAULT_PROTOCOL_VERSION
                                ));
                            }
                            KeyCode::F4 if self.keys.contains(&KeyCode::F3) => {
                                self.f3_chord.mark_chord_used();
                                self.debug_tools.cycle_wheel();
                            }

                            KeyCode::F6 if self.keys.contains(&KeyCode::F3) => {
                                self.f3_chord.mark_chord_used();
                                // 26.3: F3 + F6 cycles independent F3 debug overlay GUI scale
                                self.settings.video.apply_option(crate::settings::VideoOption::DebugGuiScale);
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
                                self.settings.video.apply_option(crate::settings::VideoOption::NarratorMode);
                                let lbl = match self.settings.video.narrator_mode {
                                    0 => "OFF",
                                    1 => "ALL",
                                    2 => "CHAT",
                                    _ => "SYSTEM",
                                };
                                self.set_toast(format!("NARRATOR: {lbl}"));
                            }
                            KeyCode::KeyI if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                self.f3_chord.mark_chord_used();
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
                                self.f3_chord.mark_chord_used();
                                self.push_chat("F3+1 Pie | F3+2 FPS | F3+3 Net | F3+A Chunks | F3+B Hitboxes | F3+C Coords | F3+F RenderDist | F3+N Creative/Spec | F3+P PauseOnBlur | F3+D Clear Chat | F3+G Borders | F3+H Tooltips | F3+I Inspect | F3+L Diag | F3+N Mode | F3+S Audio | F3+T Packs".to_owned());
                            }
                            KeyCode::KeyD if f3_held => {
                                self.f3_chord.mark_chord_used();
                                self.chat_history.clear();
                                self.chat_scroll = 0;
                                self.set_toast("已清空聊天记录 (F3+D)");
                                return;
                            }
                            KeyCode::KeyL if f3_held => {
                                self.f3_chord.mark_chord_used();
                                let base_dir = self.save_path.parent().unwrap_or(std::path::Path::new("."));
                                let diag_dir = crate::screenshot::diagnostics_dir(base_dir);
                                if let Some(renderer) = self.renderer.as_mut() {
                                    renderer.request_screenshot(diag_dir.clone());
                                }
                                crate::debug_overlays::collect_registry_diagnostics(&self.registry);
                                for ent in self.entities.iter() {
                                    if !(0..=150).contains(&ent.entity_type) {
                                        crate::debug_overlays::record_unknown_entity(format!(
                                            "entity_id={} (unrecognized type_id={})",
                                            ent.id, ent.entity_type
                                        ));
                                    }
                                }
                                match crate::debug_overlays::write_diag_report(base_dir, "F3+L", Some(&diag_dir)) {
                                    Ok((report_path, snap)) => {
                                        self.push_chat(format!(
                                            "[Debug]: Exported diagnostics -> {} (missing_tex={}, missing_models={}, unknown_entities={}, errors={})",
                                            report_path.display(),
                                            snap.missing_textures.len(),
                                            snap.missing_models.len(),
                                            snap.unknown_entities.len(),
                                            snap.recent_errors.len()
                                        ));
                                        self.set_toast("已导出诊断截图与 diag_report.txt/json (F3+L)");
                                    }
                                    Err(e) => {
                                        crate::debug_overlays::record_recent_error(format!("F3+L diag export failed: {e}"));
                                        log::warn!("[diag] F3+L export failed: {e}");
                                        self.push_chat(format!("[Debug]: Diagnostics export failed: {e}"));
                                    }
                                }
                                return;
                            }

                            #[cfg(feature = "bedrock-experimental")]
                            KeyCode::KeyB if self.screen == ScreenState::InGame && self.edition_state.edition == rc_proto::ServerEdition::Bedrock => {
                                self.bedrock_native.emote_wheel_open = !self.bedrock_native.emote_wheel_open;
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
                                self.vanilla_modals.advancements_open = false;
                                self.vanilla_modals.advancements_pan = [0.0, 0.0];
                                self.push_screen(ScreenState::Advancements);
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
                            #[cfg(feature = "bedrock-experimental")]
                            KeyCode::ArrowUp if self.bedrock_native.active_form.is_some() => {
                                self.bedrock_native.form_selected_idx = self.bedrock_native.form_selected_idx.saturating_sub(1);
                            }
                            #[cfg(feature = "bedrock-experimental")]
                            KeyCode::ArrowDown if self.bedrock_native.active_form.is_some() => {
                                self.bedrock_native.form_selected_idx = (self.bedrock_native.form_selected_idx + 1).min(6);
                            }
                            #[cfg(feature = "bedrock-experimental")]
                            KeyCode::Enter if self.bedrock_native.active_form.is_some() => {
                                if let Some((fid, reply)) = self.bedrock_native.submit_selected() {
                                    if let Some(net) = &self.net { net.send_bedrock_form_response(fid, reply); }
                                }
                            }
                            #[cfg(feature = "bedrock-experimental")]
                            KeyCode::Escape if self.bedrock_native.active_form.is_some() => {
                                if let Some((fid, reply)) = self.bedrock_native.cancel_form() {
                                    if let Some(net) = &self.net { net.send_bedrock_form_response(fid, reply); }
                                }
                            }
                            #[cfg(feature = "bedrock-experimental")]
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
                            KeyCode::ArrowLeft if self.vanilla_modals.book_open && !self.vanilla_modals.book_signing => {
                                self.vanilla_modals.book_page_idx = self.vanilla_modals.book_page_idx.saturating_sub(1);
                            }
                            KeyCode::ArrowRight if self.vanilla_modals.book_open && !self.vanilla_modals.book_signing => {
                                let max_p = self.vanilla_modals.book_pages.len().saturating_sub(1);
                                self.vanilla_modals.book_page_idx = (self.vanilla_modals.book_page_idx + 1).min(max_p);
                            }
                            KeyCode::Backspace if self.vanilla_modals.book_open && self.vanilla_modals.book_editable => {
                                if self.vanilla_modals.book_signing {
                                    self.vanilla_modals.book_title.pop();
                                } else if let Some(page) = self.vanilla_modals.book_pages.get_mut(self.vanilla_modals.book_page_idx) {
                                    page.pop();
                                }
                            }
                            KeyCode::Enter if self.vanilla_modals.book_open && self.vanilla_modals.book_editable => {
                                if self.vanilla_modals.book_signing {
                                    self.handle_ui_action(UiAction::BookSignConfirm, event_loop);
                                } else if let Some(page) = self.vanilla_modals.book_pages.get_mut(self.vanilla_modals.book_page_idx) {
                                    if page.chars().count() < 256 {
                                        page.push('\n');
                                    }
                                }
                            }
                            KeyCode::ArrowUp if self.vanilla_modals.sign_editor_open => {
                                self.vanilla_modals.sign_active_line = (self.vanilla_modals.sign_active_line + 3) % 4;
                            }
                            KeyCode::ArrowDown if self.vanilla_modals.sign_editor_open => {
                                self.vanilla_modals.sign_active_line = (self.vanilla_modals.sign_active_line + 1) % 4;
                            }
                            KeyCode::Backspace if self.vanilla_modals.sign_editor_open => {
                                self.vanilla_modals.sign_lines[self.vanilla_modals.sign_active_line.min(3)].pop();
                            }
                            KeyCode::Enter if self.vanilla_modals.sign_editor_open => {
                                self.vanilla_modals.sign_active_line = (self.vanilla_modals.sign_active_line + 1) % 4;
                            }
                            KeyCode::Escape if self.vanilla_modals.sign_editor_open || self.vanilla_modals.book_open || self.vanilla_modals.advancements_open || self.vanilla_modals.social_open || self.vanilla_modals.server_links_open => {
                                if self.vanilla_modals.sign_editor_open {
                                    if let Some(net) = &self.net {
                                        let p = self.vanilla_modals.sign_pos;
                                        net.send_sign_update(p[0], p[1], p[2], self.vanilla_modals.sign_is_front, self.vanilla_modals.sign_lines.clone());
                                    }
                                }
                                if self.vanilla_modals.book_open {
                                    if self.vanilla_modals.book_editable && !self.vanilla_modals.book_signing {
                                        if let Some(net) = &self.net {
                                            net.send_edit_book(self.vanilla_modals.book_slot, self.vanilla_modals.book_pages.clone(), None);
                                        }
                                    } else if let Some(wid) = self.vanilla_modals.book_lectern_window_id.take() {
                                        if let Some(net) = &self.net {
                                            net.send_container_close(wid);
                                        }
                                    }
                                }
                                self.vanilla_modals.sign_editor_open = false;
                                self.vanilla_modals.book_open = false;
                                self.vanilla_modals.book_signing = false;
                                self.vanilla_modals.advancements_open = false;
                                self.vanilla_modals.social_open = false;
                                self.vanilla_modals.server_links_open = false;
                                self.set_cursor_grab(self.screen.captures_cursor());
                            }
                            KeyCode::KeyR if self.screen == ScreenState::Multiplayer && self.vanilla_modals.disconnected_reason.is_some() => {
                                self.handle_ui_action(UiAction::ReconnectServer, event_loop);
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
                                self.f3_chord.mark_chord_used();
                                self.frame_graph.show_pie = !self.frame_graph.show_pie;
                                self.push_chat(format!("[Debug]: Profiler chart (F3+1): {}", if self.frame_graph.show_pie { "shown" } else { "hidden" }));
                            }
                            KeyCode::Digit2 if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                self.f3_chord.mark_chord_used();
                                self.frame_graph.visible = !self.frame_graph.visible;
                                self.frame_metrics.visible = self.frame_graph.visible;
                                self.push_chat(format!("[Debug]: FPS/Frame-time chart (F3+2 / Alt+F3): {}", if self.frame_metrics.visible { "shown" } else { "hidden" }));
                            }
                            KeyCode::Digit3 if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                self.f3_chord.mark_chord_used();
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
                            // N22: Container hover shortcuts: 1..9 Swap (mode=2), F Offhand Swap (mode=2, btn=40), Q/Ctrl+Q Throw (mode=4)
                            KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4 | KeyCode::Digit5
                            | KeyCode::Digit6 | KeyCode::Digit7 | KeyCode::Digit8 | KeyCode::Digit9
                                if matches!(
                                    self.screen,
                                    ScreenState::Inventory | ScreenState::CraftingTable | ScreenState::Furnace | ScreenState::Chest
                                ) =>
                            {
                                let hb = match code {
                                    KeyCode::Digit1 => 0i8, KeyCode::Digit2 => 1, KeyCode::Digit3 => 2,
                                    KeyCode::Digit4 => 3, KeyCode::Digit5 => 4, KeyCode::Digit6 => 5,
                                    KeyCode::Digit7 => 6, KeyCode::Digit8 => 7, _ => 8,
                                };
                                if let Some(hit) = crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc) {
                                    if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                                        self.dispatch_container_click(proto_slot, hb, 2);
                                        self.audio.play(SoundEvent::UiClick);
                                    }
                                }
                            }
                            KeyCode::KeyF
                                if matches!(
                                    self.screen,
                                    ScreenState::Inventory | ScreenState::CraftingTable | ScreenState::Furnace | ScreenState::Chest
                                ) =>
                            {
                                if let Some(hit) = crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc) {
                                    if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                                        self.dispatch_container_click(proto_slot, 40, 2);
                                        self.audio.play(SoundEvent::UiClick);
                                    }
                                }
                            }
                            KeyCode::KeyQ
                                if matches!(
                                    self.screen,
                                    ScreenState::Inventory | ScreenState::CraftingTable | ScreenState::Furnace | ScreenState::Chest
                                ) =>
                            {
                                let ctrl = self.keys.contains(&KeyCode::ControlLeft)
                                    || self.keys.contains(&KeyCode::ControlRight);
                                if let Some(hit) = crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc) {
                                    if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                                        self.dispatch_container_click(proto_slot, if ctrl { 1 } else { 0 }, 4);
                                        self.audio.play(SoundEvent::UiClick);
                                    }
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
                    if self.settings.controls.matches_keycode(18, code) || code == KeyCode::F3 {
                        if self.debug_tools.gamemode_wheel_open {
                            self.f3_chord.mark_chord_used();
                        }
                        if self.f3_chord.on_f3_release() {
                            self.show_debug_hud = !self.show_debug_hud;
                        }
                    }
                    if code == KeyCode::F3 && self.debug_tools.gamemode_wheel_open {
                        let cmd = self.debug_tools.confirm_wheel();
                        self.spectator.active = cmd.contains("spectator");
                        if let Some(net) = &self.net {
                            net.send_chat(cmd);
                        }
                        self.push_chat(format!("[Debug]: {cmd}"));
                    }
                    self.keys.remove(&code);
                }
            }
        }
    }
}

// Moved from `settings.rs` so `settings/` has zero `winit` dependency.
pub fn keycode_to_bind_name(code: winit::keyboard::KeyCode) -> Option<String> {
    use winit::keyboard::KeyCode;
    let s = match code {
        KeyCode::KeyA => "KeyA",
        KeyCode::KeyB => "KeyB",
        KeyCode::KeyC => "KeyC",
        KeyCode::KeyD => "KeyD",
        KeyCode::KeyE => "KeyE",
        KeyCode::KeyF => "KeyF",
        KeyCode::KeyG => "KeyG",
        KeyCode::KeyH => "KeyH",
        KeyCode::KeyI => "KeyI",
        KeyCode::KeyJ => "KeyJ",
        KeyCode::KeyK => "KeyK",
        KeyCode::KeyL => "KeyL",
        KeyCode::KeyM => "KeyM",
        KeyCode::KeyN => "KeyN",
        KeyCode::KeyO => "KeyO",
        KeyCode::KeyP => "KeyP",
        KeyCode::KeyQ => "KeyQ",
        KeyCode::KeyR => "KeyR",
        KeyCode::KeyS => "KeyS",
        KeyCode::KeyT => "KeyT",
        KeyCode::KeyU => "KeyU",
        KeyCode::KeyV => "KeyV",
        KeyCode::KeyW => "KeyW",
        KeyCode::KeyX => "KeyX",
        KeyCode::KeyY => "KeyY",
        KeyCode::KeyZ => "KeyZ",
        KeyCode::Digit0 => "Digit0",
        KeyCode::Digit1 => "Digit1",
        KeyCode::Digit2 => "Digit2",
        KeyCode::Digit3 => "Digit3",
        KeyCode::Digit4 => "Digit4",
        KeyCode::Digit5 => "Digit5",
        KeyCode::Digit6 => "Digit6",
        KeyCode::Digit7 => "Digit7",
        KeyCode::Digit8 => "Digit8",
        KeyCode::Digit9 => "Digit9",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        KeyCode::Space => "Space",
        KeyCode::ShiftLeft => "ShiftLeft",
        KeyCode::ShiftRight => "ShiftRight",
        KeyCode::ControlLeft => "ControlLeft",
        KeyCode::ControlRight => "ControlRight",
        KeyCode::AltLeft => "AltLeft",
        KeyCode::AltRight => "AltRight",
        KeyCode::Tab => "Tab",
        KeyCode::Enter => "Enter",
        KeyCode::Backspace => "Backspace",
        KeyCode::CapsLock => "CapsLock",
        KeyCode::ArrowUp => "ArrowUp",
        KeyCode::ArrowDown => "ArrowDown",
        KeyCode::ArrowLeft => "ArrowLeft",
        KeyCode::ArrowRight => "ArrowRight",
        _ => return None,
    };
    Some(s.to_owned())
}

/// N44 (v213): Convert winit MouseButton (including Middle & Side 4/5 Back/Forward) to bind name.
pub fn mouse_button_to_bind_name(button: winit::event::MouseButton) -> Option<String> {
    use winit::event::MouseButton;
    match button {
        MouseButton::Left => Some("MouseLeft".to_owned()),
        MouseButton::Right => Some("MouseRight".to_owned()),
        MouseButton::Middle => Some("MouseMiddle".to_owned()),
        MouseButton::Back => Some("MouseBack".to_owned()),
        MouseButton::Forward => Some("MouseForward".to_owned()),
        MouseButton::Other(4) => Some("MouseBack".to_owned()),
        MouseButton::Other(5) => Some("MouseForward".to_owned()),
        MouseButton::Other(n) => Some(format!("MouseOther{n}")),
    }
}

pub(crate) trait ControlSettingsInputExt {
    fn matches_keycode(&self, idx: usize, code: winit::keyboard::KeyCode) -> bool;
    fn matches_mouse_button(&self, idx: usize, button: winit::event::MouseButton) -> bool;
    fn is_action_pressed(
        &self,
        idx: usize,
        keys: &std::collections::HashSet<winit::keyboard::KeyCode>,
    ) -> bool;
}

impl ControlSettingsInputExt for crate::settings::ControlSettings {
    fn matches_keycode(&self, idx: usize, code: winit::keyboard::KeyCode) -> bool {
        let Some(bound) = self.bind_of(idx) else {
            return false;
        };
        keycode_to_bind_name(code).as_deref() == Some(bound)
    }

    /// N44 (v213): Match mouse button (including Middle & Side 4/5) against a keybind slot.
    fn matches_mouse_button(&self, idx: usize, button: winit::event::MouseButton) -> bool {
        let Some(bound) = self.bind_of(idx) else {
            return false;
        };
        mouse_button_to_bind_name(button).as_deref() == Some(bound)
    }

    fn is_action_pressed(
        &self,
        idx: usize,
        keys: &std::collections::HashSet<winit::keyboard::KeyCode>,
    ) -> bool {
        let Some(bound) = self.bind_of(idx) else {
            return false;
        };
        keys.iter()
            .any(|&kc| keycode_to_bind_name(kc).as_deref() == Some(bound))
    }
}


#[cfg(test)]
mod f37_chord_state_tests {
    use super::F3ChordState;

    #[test]
    fn f3_chord_suppresses_hud_toggle_when_shortcut_fires() {
        let mut st = F3ChordState::default();
        assert!(!st.on_f3_press(false));
        st.mark_chord_used();
        assert!(!st.on_f3_release());

        // Plain F3 press + release toggles HUD
        assert!(!st.on_f3_press(false));
        assert!(st.on_f3_release());

        // Alt+F3 triggers profiler immediately and suppresses HUD toggle on release
        assert!(st.on_f3_press(true));
        assert!(!st.on_f3_release());
    }
}
