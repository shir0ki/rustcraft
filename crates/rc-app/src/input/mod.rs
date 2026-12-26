//! Window input dispatcher organized into `keybinds`, `camera_ctrl`, `ui_hit`, and `ime`.

mod camera_ctrl;
mod ime;
pub(crate) mod keybinds;
mod ui_hit;

pub use ime::TextEditBuffer;
pub use keybinds::F3ChordState;

use crate::*;

impl App {
    pub(crate) fn handle_input_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                self.handle_keyboard_input(event_loop, event);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.handle_mouse_wheel(delta);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.handle_cursor_moved(position);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.handle_mouse_input(event_loop, state, button);
            }
            WindowEvent::Touch(touch) => {
                self.handle_touch_event(event_loop, touch);
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.set_cursor_grab(false);
                    self.reset_input_on_focus_lost();
                    if self.debug_tools.pause_on_lost_focus
                        && self.screen == crate::ui::ScreenState::InGame
                    {
                        self.screen = crate::ui::ScreenState::PauseMenu;
                    }
                } else {
                    self.window_focused = true;
                }
            }
            WindowEvent::Ime(ime) => {
                self.handle_ime_event(ime);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod n42_text_edit_tests {
    use super::*;

    #[test]
    fn utf8_cursor_word_jump_selection_and_deletion() {
        let mut ed = TextEditBuffer::new(64);
        ed.insert_str("你好 hello 世界");
        assert_eq!(ed.as_str(), "你好 hello 世界");
        assert_eq!(ed.cursor(), 11);

        ed.move_left(false, true);
        assert_eq!(ed.cursor(), 9);
        ed.insert_str("Rust ");
        assert_eq!(ed.as_str(), "你好 hello Rust 世界");

        ed.move_left(true, true);
        assert_eq!(ed.selected_text(), Some("Rust "));
        let cut = ed.cut_selection_or_all();
        assert_eq!(cut, "Rust ");
        assert_eq!(ed.as_str(), "你好 hello 世界");

        ed.select_all();
        assert_eq!(ed.selected_text(), Some("你好 hello 世界"));
        ed.insert_str("/tp @s 0 64 0");
        assert_eq!(ed.as_str(), "/tp @s 0 64 0");

        ed.backspace(true);
        assert_eq!(ed.as_str(), "/tp @s 0 64 ");

        let pre = ed.render_with_preedit("nihao");
        assert!(pre.contains("§n§enihao§r"));
    }

    #[test]
    fn n50_text_edit_cjk_emoji_cut_and_ime_preedit_commit_no_utf8_panic() {
        let mut ed = TextEditBuffer::new(128);
        ed.insert_str("你好😀Rust世界🚀!");
        assert_eq!(ed.as_str(), "你好😀Rust世界🚀!");
        assert_eq!(ed.char_len(), 11);

        // Move cursor across multi-byte CJK & 4-byte Emoji scalars safely
        ed.move_left(false, false); // before '!'
        ed.move_left(false, false); // before '🚀'
        let preedit_view = ed.render_with_preedit("zhongwen中文");
        assert!(preedit_view.contains("§n§ezhongwen中文§r"));
        assert!(preedit_view.ends_with("🚀!"));

        // Commit IME text at mid-string Emoji boundary
        ed.insert_str("中文");
        assert_eq!(ed.as_str(), "你好😀Rust世界中文🚀!");

        // Select left across Emoji + CJK and cut without UTF-8 boundary panic
        ed.move_left(true, false); // '文'
        ed.move_left(true, false); // '中'
        ed.move_left(true, false); // '界'
        assert_eq!(ed.selected_text(), Some("界中文"));
        let cut = ed.cut_selection_or_all();
        assert_eq!(cut, "界中文");
        assert_eq!(ed.as_str(), "你好😀Rust世🚀!");

        // Delete forward across 4-byte Emoji
        ed.delete(false);
        assert_eq!(ed.as_str(), "你好😀Rust世!");
        // Backspace across CJK & Emoji
        ed.move_home(false);
        ed.move_right(false, false);
        ed.move_right(false, false);
        ed.move_right(false, false); // right after '😀'
        ed.backspace(false);
        assert_eq!(ed.as_str(), "你好Rust世!");
    }

    #[test]
    fn n50_f3_chord_state_machine_prevents_accidental_hud_toggle() {
        let mut st = F3ChordState::default();

        // Plain F3 press + release -> toggles main debug HUD
        assert!(!st.on_f3_press(false));
        assert!(st.on_f3_release());

        // F3 + G chord -> releasing F3 must NOT toggle main debug HUD
        assert!(!st.on_f3_press(false));
        st.mark_chord_used();
        assert!(!st.on_f3_release());

        // Alt + F3 -> triggers frame graph immediately, releasing F3 must NOT toggle main HUD
        assert!(st.on_f3_press(true));
        assert!(!st.on_f3_release());

        // Subsequent plain F3 press + release still works cleanly
        assert!(!st.on_f3_press(false));
        assert!(st.on_f3_release());
    }
}
