//! UTF-8 text editing buffer and OS Input Method Editor (IME) event handling.

use crate::*;

/// N42 (v211): Unified UTF-8 safe text editor buffer with cursor navigation, word-jump
/// (`Ctrl+Left/Right`), selection (`Shift+Arrows` / `Ctrl/Cmd+A`), word deletion,
/// clipboard copy/cut/paste, and inline IME preedit composition.
#[derive(Clone, Debug)]
pub struct TextEditBuffer {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
    max_chars: usize,
}

impl TextEditBuffer {
    pub fn new(max_chars: usize) -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            anchor: None,
            max_chars: max_chars.max(1),
        }
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    #[inline]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    #[inline]
    pub fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(self.text.len())
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        if a == self.cursor {
            None
        } else {
            Some((a.min(self.cursor), a.max(self.cursor)))
        }
    }

    pub fn selected_text(&self) -> Option<&str> {
        let (s, e) = self.selection_range()?;
        let sb = self.byte_index(s);
        let eb = self.byte_index(e);
        Some(&self.text[sb..eb])
    }

    pub fn set_text(&mut self, s: impl Into<String>) {
        self.text = crate::platform::sanitize_clipboard_text(&s.into(), self.max_chars);
        self.cursor = self.char_len();
        self.anchor = None;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
    }

    pub fn take_text(&mut self) -> String {
        self.cursor = 0;
        self.anchor = None;
        std::mem::take(&mut self.text)
    }

    pub fn select_all(&mut self) {
        let len = self.char_len();
        if len > 0 {
            self.anchor = Some(0);
            self.cursor = len;
        }
    }

    fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection_range() else {
            self.anchor = None;
            return false;
        };
        let sb = self.byte_index(s);
        let eb = self.byte_index(e);
        self.text.replace_range(sb..eb, "");
        self.cursor = s;
        self.anchor = None;
        true
    }

    fn prev_word_boundary(&self, from: usize) -> usize {
        if from == 0 {
            return 0;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = from.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn next_word_boundary(&self, from: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let mut i = from.min(len);
        while i < len && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    pub fn move_left(&mut self, extend_sel: bool, by_word: bool) {
        if extend_sel {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else if let Some((s, _)) = self.selection_range() {
            self.cursor = s;
            self.anchor = None;
            return;
        } else {
            self.anchor = None;
        }
        self.cursor = if by_word {
            self.prev_word_boundary(self.cursor)
        } else {
            self.cursor.saturating_sub(1)
        };
    }

    pub fn move_right(&mut self, extend_sel: bool, by_word: bool) {
        let len = self.char_len();
        if extend_sel {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else if let Some((_, e)) = self.selection_range() {
            self.cursor = e;
            self.anchor = None;
            return;
        } else {
            self.anchor = None;
        }
        self.cursor = if by_word {
            self.next_word_boundary(self.cursor)
        } else {
            (self.cursor + 1).min(len)
        };
    }

    pub fn move_home(&mut self, extend_sel: bool) {
        if extend_sel {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
        self.cursor = 0;
    }

    pub fn move_end(&mut self, extend_sel: bool) {
        if extend_sel {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
        self.cursor = self.char_len();
    }

    pub fn insert_str(&mut self, raw: &str) {
        self.delete_selection();
        let avail = self.max_chars.saturating_sub(self.char_len());
        if avail == 0 {
            return;
        }
        let clean = crate::platform::sanitize_clipboard_text(raw, avail);
        if clean.is_empty() {
            return;
        }
        let added = clean.chars().count();
        let b = self.byte_index(self.cursor);
        self.text.insert_str(b, &clean);
        self.cursor += added;
    }

    pub fn backspace(&mut self, by_word: bool) {
        if self.delete_selection() || self.cursor == 0 {
            return;
        }
        let target = if by_word {
            self.prev_word_boundary(self.cursor)
        } else {
            self.cursor - 1
        };
        let sb = self.byte_index(target);
        let eb = self.byte_index(self.cursor);
        self.text.replace_range(sb..eb, "");
        self.cursor = target;
    }

    pub fn delete(&mut self, by_word: bool) {
        if self.delete_selection() {
            return;
        }
        let len = self.char_len();
        if self.cursor >= len {
            return;
        }
        let target = if by_word {
            self.next_word_boundary(self.cursor)
        } else {
            self.cursor + 1
        };
        let sb = self.byte_index(self.cursor);
        let eb = self.byte_index(target);
        self.text.replace_range(sb..eb, "");
    }

    pub fn copy_selection_or_all(&self) -> String {
        self.selected_text()
            .map(str::to_owned)
            .unwrap_or_else(|| self.text.clone())
    }

    pub fn cut_selection_or_all(&mut self) -> String {
        if let Some(sel) = self.selected_text().map(str::to_owned) {
            self.delete_selection();
            sel
        } else {
            self.take_text()
        }
    }

    /// Render text with inline underlined IME preedit at the current UTF-8 cursor position.
    pub fn render_with_preedit(&self, preedit: &str) -> String {
        if preedit.is_empty() {
            return self.text.clone();
        }
        let formatted = crate::ui::multiplayer_hud::format_ime_preedit_inline(preedit);
        self.render_with_formatted_preedit(&formatted)
    }

    pub fn render_with_formatted_preedit(&self, formatted_preedit: &str) -> String {
        if formatted_preedit.is_empty() {
            return self.text.clone();
        }
        let b = self.byte_index(self.cursor);
        let mut out = String::with_capacity(self.text.len() + formatted_preedit.len() + 4);
        out.push_str(&self.text[..b]);
        out.push_str(formatted_preedit);
        out.push_str(&self.text[b..]);
        out
    }
}

pub(super) fn pop_last_word(s: &mut String) {
    while s.chars().last().is_some_and(|c| c.is_whitespace()) {
        s.pop();
    }
    while s.chars().last().is_some_and(|c| !c.is_whitespace()) {
        s.pop();
    }
}

/// N44 (v213) & N50 (v219): Vanilla Java Edition `F3` chord state machine.
/// Pressing `F3` arms the chord without toggling the main F3 overlay immediately;
impl App {
    pub(super) fn handle_ime_event(&mut self, ime: winit::event::Ime) {
        match ime {
            winit::event::Ime::Preedit(text, cursor) => {
                self.ime_state.set_preedit(text, cursor);
                self.sync_os_ime();
            }
            winit::event::Ime::Commit(text) => {
                self.ime_state.clear_preedit();
                if self.vanilla_modals.cmd_block_open && !text.is_empty() {
                    for ch in text.chars() {
                        if !ch.is_control() && self.vanilla_modals.cmd_block_command.chars().count() < 32500 {
                            self.vanilla_modals.cmd_block_command.push(ch);
                        }
                    }
                } else if self.vanilla_modals.struct_block_open && !text.is_empty() {
                    for ch in text.chars() {
                        if !ch.is_control() && self.vanilla_modals.struct_block_name.chars().count() < 128 {
                            self.vanilla_modals.struct_block_name.push(ch);
                        }
                    }
                } else if self.vanilla_modals.social_open && !text.is_empty() {
                    for ch in text.chars() {
                        if !ch.is_control()
                            && self.vanilla_modals.social_search.chars().count() < 24
                        {
                            self.vanilla_modals.social_search.push(ch);
                        }
                    }
                } else if self.vanilla_modals.sign_editor_open && !text.is_empty() {
                    let line = &mut self.vanilla_modals.sign_lines
                        [self.vanilla_modals.sign_active_line.min(3)];
                    for ch in text.chars() {
                        let w = if ch.is_ascii() { 5 } else { 8 };
                        if !ch.is_control()
                            && crate::ui::vanilla_modals::sign_line_visual_width(line) + w <= 90
                        {
                            line.push(ch);
                        }
                    }
                } else if self.vanilla_modals.book_open
                    && self.vanilla_modals.book_editable
                    && !text.is_empty()
                {
                    if self.vanilla_modals.book_signing {
                        for ch in text.chars() {
                            if !ch.is_control()
                                && self.vanilla_modals.book_title.chars().count() < 16
                            {
                                self.vanilla_modals.book_title.push(ch);
                            }
                        }
                    } else if let Some(page) = self
                        .vanilla_modals
                        .book_pages
                        .get_mut(self.vanilla_modals.book_page_idx)
                    {
                        for ch in text.chars() {
                            if !ch.is_control() && page.chars().count() < 256 {
                                page.push(ch);
                            }
                        }
                    }
                } else if matches!(
                    self.screen,
                    ScreenState::Inventory | ScreenState::CraftingTable | ScreenState::Furnace
                ) && self.inventory.recipe_book_panel.open
                    && self.inventory.recipe_book_panel.search_focused
                    && !text.is_empty()
                {
                    for ch in text.chars() {
                        if !ch.is_control()
                            && self.inventory.recipe_book_panel.search_query.chars().count() < 32
                        {
                            self.inventory.recipe_book_panel.search_query.push(ch);
                        }
                    }
                    #[cfg(feature = "bedrock-experimental")]
                    {
                        self.recipe_book.search_query =
                            self.inventory.recipe_book_panel.search_query.clone();
                        self.recipe_book.cursor = 0;
                    }
                } else if self.screen == ScreenState::Chat && !text.is_empty() {
                    if self.chat_editor.as_str() != self.chat_input {
                        let cur = self.chat_input.clone();
                        self.chat_editor.set_text(cur);
                    }
                    self.chat_editor.insert_str(&text);
                    self.chat_input = self.chat_editor.as_str().to_owned();
                    self.refresh_chat_suggestions(false);
                } else if self.screen == ScreenState::Anvil && !text.is_empty() {
                    let avail =
                        50usize.saturating_sub(self.vanilla_modals.anvil_rename.chars().count());
                    let clean = crate::platform::sanitize_clipboard_text(&text, avail);
                    if !clean.is_empty() {
                        self.vanilla_modals.anvil_rename.push_str(&clean);
                        if let Some(net) = self.net.as_ref() {
                            net.send_rename_item(self.vanilla_modals.anvil_rename.clone());
                        }
                    }
                } else if self.screen == ScreenState::EditWorld && !text.is_empty() {
                    for ch in text.chars() {
                        if !ch.is_control()
                            && self.vanilla_modals.edit_world_name.chars().count() < 40
                        {
                            self.vanilla_modals.edit_world_name.push(ch);
                        }
                    }
                } else if self.screen == ScreenState::CreateWorld && !text.is_empty() {
                    #[cfg(feature = "offline-sandbox")]
                    {
                        let (target, cap) = if self.create_world_seed_focused {
                            (&mut self.create_world_draft.seed, 32usize)
                        } else {
                            (&mut self.create_world_draft.display_name, 40usize)
                        };
                        let avail = cap.saturating_sub(target.chars().count());
                        let clean = crate::platform::sanitize_clipboard_text(&text, avail);
                        target.push_str(&clean);
                    }
                } else if matches!(
                    self.screen,
                    ScreenState::EditServer | ScreenState::DirectConnect
                ) && !text.is_empty()
                {
                    let target = if self.screen == ScreenState::DirectConnect
                        || self.server_form_addr_focused
                    {
                        &mut self.server_form_addr
                    } else {
                        &mut self.server_form_name
                    };
                    let avail = 96usize.saturating_sub(target.chars().count());
                    let clean = crate::platform::sanitize_clipboard_text(&text, avail);
                    target.push_str(&clean);
                } else if self.screen == ScreenState::Language && !text.is_empty() {
                    let avail = 32usize.saturating_sub(self.language_search.chars().count());
                    let clean = crate::platform::sanitize_clipboard_text(&text, avail);
                    self.language_search.push_str(&clean);
                    self.language_scroll = 0;
                }
            }
            _ => {
                self.ime_state.clear_preedit();
            }
        }
        self.sync_os_ime();
    }
}
