//! Zero-dependency native Gamepad support across Linux, Windows, and Android.
//!
//! - **Linux**: Reads `/dev/input/js0..js3` via the kernel joystick interface (`js_event`)
//!   with automatic hot-plug polling and zero external C library requirements.
//! - **Windows**: Dynamically loads `xinput1_4.dll` (fallback `xinput9_1_0.dll`) via
//!   `kernel32` `LoadLibraryA`/`GetProcAddress`, supporting all Xbox/XInput/SteamInput pads.
//! - **Android / macOS**: Exposes `feed_axis()` / `feed_button()` hooks for `android-activity`
//!   `MotionEvent` & `KeyEvent` dispatch into the exact same normalized control state.

#![allow(dead_code)]

/// Discrete edge-triggered actions emitted on button press.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum GamepadAction {
    HotbarPrev,
    HotbarNext,
    UseItem,
    AttackTap,
    ToggleInventory,
    TogglePause,
    ToggleDebug,
    ToggleFly,
    ToggleSneak,
    ToggleCameraF5,
    ToggleTabList,
    DropItem,
    SwapOffhand,
}

/// Normalized controller snapshot consumed by the 20Hz simulation & camera loop.
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct GamepadSnapshot {
    pub connected: bool,
    pub device_name: String,
    /// Left stick X (-1 = left, +1 = right), deadzone-filtered.
    pub move_x: f32,
    /// Left stick Y (-1 = back, +1 = forward), deadzone-filtered.
    pub move_y: f32,
    /// Right stick X (-1 = look left, +1 = look right), deadzone-filtered.
    pub look_x: f32,
    /// Right stick Y (-1 = look down, +1 = look up), deadzone-filtered.
    pub look_y: f32,
    pub jump_held: bool,
    pub sneak_held: bool,
    pub sprint_held: bool,
    pub mine_held: bool,
    pub actions: Vec<GamepadAction>,
}

/// Apply radial deadzone & smooth quadratic response curve to a 2D analog stick.
pub fn filter_stick(x: f32, y: f32, deadzone: f32) -> (f32, f32) {
    let mag = (x * x + y * y).sqrt();
    if mag <= deadzone {
        return (0.0, 0.0);
    }
    let norm = ((mag - deadzone) / (1.0 - deadzone)).clamp(0.0, 1.0);
    // Gentle non-linear curve for fine aiming at low deflection + full speed at rim
    let curved = norm * (0.35 + 0.65 * norm);
    let scale = curved / mag.max(1e-5);
    ((x * scale).clamp(-1.0, 1.0), (y * scale).clamp(-1.0, 1.0))
}

#[derive(Default)]
struct RawPadState {
    lx: f32,
    ly: f32,
    rx: f32,
    ry: f32,
    lt: f32,
    rt: f32,
    btn_a: bool,
    btn_b: bool,
    btn_x: bool,
    btn_y: bool,
    btn_lb: bool,
    btn_rb: bool,
    btn_back: bool,
    btn_start: bool,
    btn_l3: bool,
    dpad_up: bool,
}

pub struct GamepadManager {
    raw: RawPadState,
    prev_lb: bool,
    prev_rb: bool,
    prev_lt: bool,
    prev_rt: bool,
    prev_x: bool,
    prev_y: bool,
    prev_b: bool,
    prev_start: bool,
    prev_back: bool,
    prev_dpad_up: bool,
    connected: bool,
    device_name: String,
    #[cfg(target_os = "linux")]
    linux_fd: Option<std::fs::File>,
    #[cfg(target_os = "linux")]
    probe_cooldown: f32,
    #[cfg(target_os = "windows")]
    xinput_fn: Option<win_xinput::XInputGetStateFn>,
}

impl GamepadManager {
    pub fn new() -> Self {
        #[cfg(target_os = "windows")]
        let xinput_fn = win_xinput::load_xinput();

        Self {
            raw: RawPadState::default(),
            prev_lb: false,
            prev_rb: false,
            prev_lt: false,
            prev_rt: false,
            prev_x: false,
            prev_y: false,
            prev_b: false,
            prev_start: false,
            prev_back: false,
            prev_dpad_up: false,
            connected: false,
            device_name: String::new(),
            #[cfg(target_os = "linux")]
            linux_fd: None,
            #[cfg(target_os = "linux")]
            probe_cooldown: 0.0,
            #[cfg(target_os = "windows")]
            xinput_fn,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Feed normalized analog trigger input in `[0.0, 1.0]` (2=LT, 5=RT).
    pub fn feed_trigger(&mut self, axis: u8, value: f32) {
        self.connected = true;
        if self.device_name.is_empty() {
            self.device_name = "GAMEPAD".to_owned();
        }
        let v = value.clamp(0.0, 1.0);
        match axis {
            2 => self.raw.lt = v,
            5 => self.raw.rt = v,
            _ => {}
        }
    }

    /// Feed normalized analog axis input (used by Android `MotionEvent` & unit tests).
    /// Axis mapping: 0=LX, 1=LY (down=+1), 2=LT ([0,1]), 3=RX, 4=RY (down=+1), 5=RT ([0,1]).
    pub fn feed_axis(&mut self, axis: u8, value: f32) {
        self.connected = true;
        if self.device_name.is_empty() {
            self.device_name = "GAMEPAD".to_owned();
        }
        let v = value.clamp(-1.0, 1.0);
        match axis {
            0 => self.raw.lx = v,
            1 => self.raw.ly = -v, // Invert Y so pushing stick forward = +1
            2 | 5 => self.feed_trigger(axis, v),
            3 => self.raw.rx = v,
            4 => self.raw.ry = -v,
            7 => self.raw.dpad_up = v < -0.5,
            _ => {}
        }
    }

    /// Feed digital button state (standard Xbox / Android Gamepad layout).
    /// 0=A, 1=B, 2=X, 3=Y, 4=LB, 5=RB, 6=Back, 7=Start, 9=L3.
    pub fn feed_button(&mut self, button: u8, pressed: bool) {
        self.connected = true;
        if self.device_name.is_empty() {
            self.device_name = "GAMEPAD".to_owned();
        }
        match button {
            0 => self.raw.btn_a = pressed,
            1 => self.raw.btn_b = pressed,
            2 => self.raw.btn_x = pressed,
            3 => self.raw.btn_y = pressed,
            4 => self.raw.btn_lb = pressed,
            5 => self.raw.btn_rb = pressed,
            6 => self.raw.btn_back = pressed,
            7 => self.raw.btn_start = pressed,
            9 => self.raw.btn_l3 = pressed,
            11 => self.raw.dpad_up = pressed,
            _ => {}
        }
    }

    /// Poll native hardware gamepad state and emit a normalized frame snapshot.
    pub fn poll(&mut self, dt: f32) -> GamepadSnapshot {
        #[cfg(target_os = "linux")]
        self.poll_linux(dt);
        #[cfg(all(target_os = "windows", not(test)))]
        {
            let _ = dt;
            self.poll_windows();
        }
        #[cfg(any(all(target_os = "windows", test), not(any(target_os = "linux", target_os = "windows"))))]
        let _ = dt;

        let mut actions = Vec::new();
        if self.connected {
            if self.raw.btn_lb && !self.prev_lb {
                actions.push(GamepadAction::HotbarPrev);
            }
            if self.raw.btn_rb && !self.prev_rb {
                actions.push(GamepadAction::HotbarNext);
            }
            let lt_down = self.raw.lt > 0.45;
            if lt_down && !self.prev_lt {
                actions.push(GamepadAction::UseItem);
            }
            let rt_down = self.raw.rt > 0.45;
            if rt_down && !self.prev_rt {
                actions.push(GamepadAction::AttackTap);
            }
            if self.raw.btn_x && !self.prev_x {
                actions.push(GamepadAction::ToggleInventory);
            }
            if self.raw.btn_y && !self.prev_y {
                actions.push(GamepadAction::ToggleCameraF5);
            }
            if self.raw.btn_b && !self.prev_b {
                actions.push(GamepadAction::ToggleSneak);
            }
            if self.raw.btn_start && !self.prev_start {
                actions.push(GamepadAction::TogglePause);
            }
            if self.raw.btn_back && !self.prev_back {
                actions.push(GamepadAction::ToggleDebug);
            }
            if self.raw.dpad_up && !self.prev_dpad_up {
                actions.push(GamepadAction::ToggleFly);
            }

            self.prev_lb = self.raw.btn_lb;
            self.prev_rb = self.raw.btn_rb;
            self.prev_lt = lt_down;
            self.prev_rt = rt_down;
            self.prev_x = self.raw.btn_x;
            self.prev_y = self.raw.btn_y;
            self.prev_b = self.raw.btn_b;
            self.prev_start = self.raw.btn_start;
            self.prev_back = self.raw.btn_back;
            self.prev_dpad_up = self.raw.dpad_up;
        }

        let (move_x, move_y) = filter_stick(self.raw.lx, self.raw.ly, 0.16);
        let (look_x, look_y) = filter_stick(self.raw.rx, self.raw.ry, 0.16);

        GamepadSnapshot {
            connected: self.connected,
            device_name: self.device_name.clone(),
            move_x,
            move_y,
            look_x,
            look_y,
            jump_held: self.raw.btn_a,
            sneak_held: self.raw.btn_b,
            sprint_held: self.raw.btn_l3 || (move_y > 0.90),
            mine_held: self.raw.rt > 0.45,
            actions,
        }
    }

    #[cfg(target_os = "linux")]
    fn poll_linux(&mut self, dt: f32) {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;

        if self.linux_fd.is_none() {
            self.probe_cooldown -= dt;
            if self.probe_cooldown <= 0.0 {
                self.probe_cooldown = 2.0;
                for idx in 0..4 {
                    let path = format!("/dev/input/js{idx}");
                    if let Ok(file) = std::fs::OpenOptions::new()
                        .read(true)
                        .custom_flags(0o4000) // O_NONBLOCK
                        .open(&path)
                    {
                        self.linux_fd = Some(file);
                        self.connected = true;
                        self.device_name = format!("LINUX JS{idx}");
                        break;
                    }
                }
            }
            return;
        }

        let mut disconnected = false;
        let mut events = Vec::new();
        if let Some(file) = self.linux_fd.as_mut() {
            let mut buf = [0u8; 8];
            loop {
                match file.read(&mut buf) {
                    Ok(8) => {
                        let value = i16::from_le_bytes([buf[4], buf[5]]);
                        let kind = buf[6] & !0x80; // strip JS_EVENT_INIT
                        let number = buf[7];
                        events.push((kind, number, value));
                    }
                    Ok(_) => break,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(_) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        if disconnected {
            self.linux_fd = None;
            self.connected = false;
            self.device_name.clear();
            self.reset_state();
            return;
        }

        for (kind, number, value) in events {
            match kind {
                1 => self.feed_button(number, value != 0),
                2 => {
                    let norm = (value as f32) / 32767.0;
                    match number {
                        2 | 5 => self.feed_trigger(number, (norm + 1.0) * 0.5),
                        _ => self.feed_axis(number, norm),
                    }
                }
                _ => {}
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn poll_windows(&mut self) {
        let Some(get_state) = self.xinput_fn else {
            return;
        };
        let mut state = win_xinput::XInputState::default();
        for user_idx in 0..4u32 {
            let res = unsafe { get_state(user_idx, &mut state) };
            if res == 0 {
                self.connected = true;
                self.device_name = format!("XINPUT PAD {}", user_idx + 1);
                let gp = &state.gamepad;
                self.raw.lx = (gp.thumb_lx as f32) / 32767.0;
                self.raw.ly = (gp.thumb_ly as f32) / 32767.0;
                self.raw.rx = (gp.thumb_rx as f32) / 32767.0;
                self.raw.ry = (gp.thumb_ry as f32) / 32767.0;
                self.raw.lt = (gp.left_trigger as f32) / 255.0;
                self.raw.rt = (gp.right_trigger as f32) / 255.0;
                let b = gp.buttons;
                self.raw.dpad_up = (b & 0x0001) != 0;
                self.raw.btn_start = (b & 0x0010) != 0;
                self.raw.btn_back = (b & 0x0020) != 0;
                self.raw.btn_l3 = (b & 0x0040) != 0;
                self.raw.btn_lb = (b & 0x0100) != 0;
                self.raw.btn_rb = (b & 0x0200) != 0;
                self.raw.btn_a = (b & 0x1000) != 0;
                self.raw.btn_b = (b & 0x2000) != 0;
                self.raw.btn_x = (b & 0x4000) != 0;
                self.raw.btn_y = (b & 0x8000) != 0;
                return;
            }
        }
        if self.connected {
            self.connected = false;
            self.device_name.clear();
            self.reset_state();
        }
    }

    pub fn reset_state(&mut self) {
        self.raw = RawPadState::default();
        self.prev_lb = false;
        self.prev_rb = false;
        self.prev_lt = false;
        self.prev_rt = false;
        self.prev_x = false;
        self.prev_b = false;
        self.prev_start = false;
        self.prev_back = false;
        self.prev_dpad_up = false;
    }
}

#[cfg(target_os = "windows")]
mod win_xinput {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    pub struct XInputGamepad {
        pub buttons: u16,
        pub left_trigger: u8,
        pub right_trigger: u8,
        pub thumb_lx: i16,
        pub thumb_ly: i16,
        pub thumb_rx: i16,
        pub thumb_ry: i16,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct XInputState {
        pub packet_number: u32,
        pub gamepad: XInputGamepad,
    }

    pub type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
    }

    pub fn load_xinput() -> Option<XInputGetStateFn> {
        for dll in [b"xinput1_4.dll\0".as_slice(), b"xinput9_1_0.dll\0".as_slice()] {
            let h = unsafe { LoadLibraryA(dll.as_ptr()) };
            if !h.is_null() {
                let sym = unsafe { GetProcAddress(h, b"XInputGetState\0".as_ptr()) };
                if !sym.is_null() {
                    return Some(unsafe { std::mem::transmute::<*mut c_void, XInputGetStateFn>(sym) });
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_deadzone_filters_drift_and_preserves_full_range() {
        assert_eq!(filter_stick(0.08, -0.05, 0.16), (0.0, 0.0));
        let (x, y) = filter_stick(1.0, 0.0, 0.16);
        assert!(x > 0.99 && y.abs() < 1e-4);
    }

    #[test]
    fn gamepad_emits_edge_triggered_actions_once_per_press() {
        let mut gm = GamepadManager::new();
        gm.feed_button(5, true); // RB
        gm.feed_axis(5, 1.0); // RT full
        let s1 = gm.poll(0.016);
        assert!(s1.connected);
        assert!(s1.mine_held);
        assert!(s1.actions.contains(&GamepadAction::HotbarNext));
        assert!(s1.actions.contains(&GamepadAction::AttackTap));

        // Holding on next frame should NOT re-fire edge actions
        let s2 = gm.poll(0.016);
        assert!(s2.mine_held);
        assert!(!s2.actions.contains(&GamepadAction::HotbarNext));
        assert!(!s2.actions.contains(&GamepadAction::AttackTap));
    }
}
