//! KeyCode / MouseButton bind-name serialization and `ControlSettings` input-matching extension.
//!
//! Separated from `input/keybinds.rs` so `rc-config` stays free of `winit` while keeping
//! keyboard/mouse bind name mapping self-contained.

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
