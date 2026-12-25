//! Zero-dependency native Gamepad support across Linux, Windows, and Android.
//!
//! - **Linux**: Reads `/dev/input/js0..js3` via the kernel joystick interface (`js_event`)
//!   with automatic hot-plug polling and zero external C library requirements.
//! - **Windows**: Dynamically loads `xinput1_4.dll` (fallback `xinput9_1_0.dll`) via
//!   `kernel32` `LoadLibraryA`/`GetProcAddress`, supporting all Xbox/XInput/SteamInput pads
//!   plus dual-motor rumble via `XInputSetState`.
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
    /// N45 (v214): D-Pad magnetic navigation & container actions (A=pickup, X=half, Y=quick-move, B=cancel).
    NavUp,
    NavDown,
    NavLeft,
    NavRight,
    UiConfirmA,
    UiHalfX,
    UiQuickMoveY,
    UiCancelB,
}

/// N45 (v214): Dual-motor haptic rumble presets (low-frequency heavy motor + high-frequency buzz motor).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RumblePreset {
    Damage,
    Explosion,
    BlockBreak,
    BowFullCharge,
}

impl RumblePreset {
    /// Returns `(low_motor, high_motor, duration_secs)` normalized in `0.0..=1.0`.
    pub const fn params(self) -> (f32, f32, f32) {
        match self {
            Self::Damage => (0.85, 0.45, 0.18),
            Self::Explosion => (1.00, 0.85, 0.30),
            Self::BlockBreak => (0.25, 0.55, 0.08),
            Self::BowFullCharge => (0.15, 0.40, 0.06),
        }
    }
}

/// Normalized controller snapshot consumed by the 20Hz simulation & camera loop.
#[derive(Clone, Debug, Default)]
pub struct GamepadSnapshot {
    pub connected: bool,
    pub device_name: String,
    /// Left stick X (-1 = left, +1 = right), deadzone-filtered.
    pub move_x: f32,
    /// Left stick Y (-1 = back, +1 = forward), deadzone-filtered.
    pub move_y: f32,
    /// Right stick X (-1 = look left, +1 = look right), 0.10 radial deadzone + exponential fine-aim curve.
    pub look_x: f32,
    /// Right stick Y (-1 = look down, +1 = look up), 0.10 radial deadzone + exponential fine-aim curve.
    pub look_y: f32,
    pub jump_held: bool,
    pub sneak_held: bool,
    pub sprint_held: bool,
    pub mine_held: bool,
    pub actions: Vec<GamepadAction>,
}

/// Apply radial deadzone & smooth quadratic response curve to a 2D analog stick (left stick movement).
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

/// N45 (v214): Right-stick camera look filter with `0.10` circular radial deadzone
/// and exponential fine-control response curve (`norm^2.2`) for precision aiming.
pub fn filter_right_stick(x: f32, y: f32) -> (f32, f32) {
    const DEADZONE: f32 = 0.10;
    let mag = (x * x + y * y).sqrt();
    if mag <= DEADZONE {
        return (0.0, 0.0);
    }
    let norm = ((mag - DEADZONE) / (1.0 - DEADZONE)).clamp(0.0, 1.0);
    let curved = norm.powf(2.2);
    let scale = curved / mag.max(1e-5);
    ((x * scale).clamp(-1.0, 1.0), (y * scale).clamp(-1.0, 1.0))
}

/// N45 (v214): Trigger hysteresis threshold to prevent accidental hair-trigger misfires.
#[inline]
pub fn trigger_with_hysteresis(val: f32, was_down: bool) -> bool {
    if was_down { val > 0.35 } else { val > 0.50 }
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
    dpad_down: bool,
    dpad_left: bool,
    dpad_right: bool,
}

pub struct GamepadManager {
    raw: RawPadState,
    prev_a: bool,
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
    prev_dpad_down: bool,
    prev_dpad_left: bool,
    prev_dpad_right: bool,
    /// F39 (v119): Menu navigation hysteresis latch & key-repeat timer for D-Pad + Left Stick.
    nav_dir: Option<GamepadAction>,
    nav_repeat_timer: f32,
    stick_nav_x: i8,
    stick_nav_y: i8,
    connected: bool,
    device_name: String,
    active_user_idx: u32,
    /// Active dual-motor rumble state `(low_motor, high_motor, remaining_secs)`.
    rumble_low: f32,
    rumble_high: f32,
    rumble_remaining: f32,
    #[cfg(target_os = "linux")]
    linux_fd: Option<std::fs::File>,
    #[cfg(target_os = "linux")]
    probe_cooldown: f32,
    #[cfg(target_os = "windows")]
    xinput_fn: Option<win_xinput::XInputGetStateFn>,
    #[cfg(target_os = "windows")]
    xinput_set_fn: Option<win_xinput::XInputSetStateFn>,
}

impl GamepadManager {
    pub fn new() -> Self {
        #[cfg(target_os = "windows")]
        let (xinput_fn, xinput_set_fn) = win_xinput::load_xinput();

        Self {
            raw: RawPadState::default(),
            prev_a: false,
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
            prev_dpad_down: false,
            prev_dpad_left: false,
            prev_dpad_right: false,
            nav_dir: None,
            nav_repeat_timer: 0.0,
            stick_nav_x: 0,
            stick_nav_y: 0,
            connected: false,
            device_name: String::new(),
            active_user_idx: 0,
            rumble_low: 0.0,
            rumble_high: 0.0,
            rumble_remaining: 0.0,
            #[cfg(target_os = "linux")]
            linux_fd: None,
            #[cfg(target_os = "linux")]
            probe_cooldown: 0.0,
            #[cfg(target_os = "windows")]
            xinput_fn,
            #[cfg(target_os = "windows")]
            xinput_set_fn,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// N45 (v214): Trigger a short dual-motor haptic pulse if enabled in settings and controller is connected.
    pub fn trigger_rumble(&mut self, preset: RumblePreset, enabled: bool) {
        if !enabled || !self.connected {
            return;
        }
        let (low, high, dur) = preset.params();
        self.rumble_low = self.rumble_low.max(low);
        self.rumble_high = self.rumble_high.max(high);
        self.rumble_remaining = self.rumble_remaining.max(dur);
        self.apply_hardware_rumble(self.rumble_low, self.rumble_high);
    }

    /// Current active `(low_motor, high_motor)` rumble intensities.
    pub fn active_rumble(&self) -> (f32, f32) {
        if self.rumble_remaining > 0.0 {
            (self.rumble_low, self.rumble_high)
        } else {
            (0.0, 0.0)
        }
    }

    fn step_rumble(&mut self, dt: f32) {
        if self.rumble_remaining > 0.0 {
            self.rumble_remaining = (self.rumble_remaining - dt.max(0.0)).max(0.0);
            if self.rumble_remaining == 0.0 {
                self.rumble_low = 0.0;
                self.rumble_high = 0.0;
                self.apply_hardware_rumble(0.0, 0.0);
            }
        }
    }

    fn apply_hardware_rumble(&self, low: f32, high: f32) {
        #[cfg(all(target_os = "windows", not(test)))]
        if let Some(set_state) = self.xinput_set_fn {
            let mut vib = win_xinput::XInputVibration {
                left_motor_speed: (low.clamp(0.0, 1.0) * 65535.0) as u16,
                right_motor_speed: (high.clamp(0.0, 1.0) * 65535.0) as u16,
            };
            unsafe {
                let _ = set_state(self.active_user_idx, &mut vib);
            }
        }
        #[cfg(not(all(target_os = "windows", not(test))))]
        {
            let _ = (low, high, self.active_user_idx);
        }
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
    /// Axis mapping: 0=LX, 1=LY (down=+1), 2=LT ([0,1]), 3=RX, 4=RY (down=+1), 5=RT ([0,1]), 6=DPadX, 7=DPadY.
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
            6 => {
                self.raw.dpad_left = v < -0.5;
                self.raw.dpad_right = v > 0.5;
            }
            7 => {
                self.raw.dpad_up = v < -0.5;
                self.raw.dpad_down = v > 0.5;
            }
            _ => {}
        }
    }

    /// Feed digital button state (standard Xbox / Android Gamepad layout).
    /// 0=A, 1=B, 2=X, 3=Y, 4=LB, 5=RB, 6=Back, 7=Start, 9=L3, 11=Up, 12=Down, 13=Left, 14=Right.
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
            12 => self.raw.dpad_down = pressed,
            13 => self.raw.dpad_left = pressed,
            14 => self.raw.dpad_right = pressed,
            _ => {}
        }
    }

    /// Poll native hardware gamepad state and emit a normalized frame snapshot.
    pub fn poll(&mut self, dt: f32) -> GamepadSnapshot {
        #[cfg(target_os = "linux")]
        self.poll_linux(dt);
        #[cfg(all(target_os = "windows", not(test)))]
        {
            self.poll_windows();
        }
        self.step_rumble(dt);

        let mut actions = Vec::new();
        let mut rt_held = false;
        if self.connected {
            if self.raw.btn_a && !self.prev_a {
                actions.push(GamepadAction::UiConfirmA);
            }
            if self.raw.btn_lb && !self.prev_lb {
                actions.push(GamepadAction::HotbarPrev);
            }
            if self.raw.btn_rb && !self.prev_rb {
                actions.push(GamepadAction::HotbarNext);
            }
            let lt_down = trigger_with_hysteresis(self.raw.lt, self.prev_lt);
            if lt_down && !self.prev_lt {
                actions.push(GamepadAction::UseItem);
            }
            let rt_down = trigger_with_hysteresis(self.raw.rt, self.prev_rt);
            rt_held = rt_down;
            if rt_down && !self.prev_rt {
                actions.push(GamepadAction::AttackTap);
            }
            if self.raw.btn_x && !self.prev_x {
                actions.push(GamepadAction::ToggleInventory);
                actions.push(GamepadAction::UiHalfX);
            }
            if self.raw.btn_y && !self.prev_y {
                actions.push(GamepadAction::ToggleCameraF5);
                actions.push(GamepadAction::UiQuickMoveY);
            }
            if self.raw.btn_b && !self.prev_b {
                actions.push(GamepadAction::ToggleSneak);
                actions.push(GamepadAction::UiCancelB);
            }
            if self.raw.btn_start && !self.prev_start {
                actions.push(GamepadAction::TogglePause);
            }
            if self.raw.btn_back && !self.prev_back {
                actions.push(GamepadAction::ToggleDebug);
            }
            // F39 (v119): Hysteresis-filtered Left Stick + D-Pad menu navigation with auto-repeat.
            if self.raw.dpad_up && !self.prev_dpad_up {
                actions.push(GamepadAction::ToggleFly);
            }
            let next_sx = if self.stick_nav_x < 0 {
                if self.raw.lx < -0.35 { -1 } else { 0 }
            } else if self.stick_nav_x > 0 {
                if self.raw.lx > 0.35 { 1 } else { 0 }
            } else if self.raw.lx < -0.55 {
                -1
            } else if self.raw.lx > 0.55 {
                1
            } else {
                0
            };
            let next_sy = if self.stick_nav_y < 0 {
                if self.raw.ly < -0.35 { -1 } else { 0 }
            } else if self.stick_nav_y > 0 {
                if self.raw.ly > 0.35 { 1 } else { 0 }
            } else if self.raw.ly < -0.55 {
                -1
            } else if self.raw.ly > 0.55 {
                1
            } else {
                0
            };
            self.stick_nav_x = next_sx;
            self.stick_nav_y = next_sy;

            let active_nav = if self.raw.dpad_up || next_sy > 0 {
                Some(GamepadAction::NavUp)
            } else if self.raw.dpad_down || next_sy < 0 {
                Some(GamepadAction::NavDown)
            } else if self.raw.dpad_left || next_sx < 0 {
                Some(GamepadAction::NavLeft)
            } else if self.raw.dpad_right || next_sx > 0 {
                Some(GamepadAction::NavRight)
            } else {
                None
            };
            const NAV_INITIAL_DELAY_SECS: f32 = 0.38;
            const NAV_REPEAT_INTERVAL_SECS: f32 = 0.11;
            match active_nav {
                Some(dir) if self.nav_dir != Some(dir) => {
                    actions.push(dir);
                    self.nav_dir = Some(dir);
                    self.nav_repeat_timer = NAV_INITIAL_DELAY_SECS;
                }
                Some(dir) => {
                    self.nav_repeat_timer -= dt.max(0.0);
                    if self.nav_repeat_timer <= 0.0 {
                        actions.push(dir);
                        self.nav_repeat_timer = NAV_REPEAT_INTERVAL_SECS;
                    }
                }
                None => {
                    self.nav_dir = None;
                    self.nav_repeat_timer = 0.0;
                }
            }

            self.prev_a = self.raw.btn_a;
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
            self.prev_dpad_down = self.raw.dpad_down;
            self.prev_dpad_left = self.raw.dpad_left;
            self.prev_dpad_right = self.raw.dpad_right;
        }

        let (move_x, move_y) = filter_stick(self.raw.lx, self.raw.ly, 0.16);
        let (look_x, look_y) = filter_right_stick(self.raw.rx, self.raw.ry);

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
            mine_held: rt_held,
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
                self.active_user_idx = user_idx;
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
                self.raw.dpad_down = (b & 0x0002) != 0;
                self.raw.dpad_left = (b & 0x0004) != 0;
                self.raw.dpad_right = (b & 0x0008) != 0;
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
        self.prev_a = false;
        self.prev_lb = false;
        self.prev_rb = false;
        self.prev_lt = false;
        self.prev_rt = false;
        self.prev_x = false;
        self.prev_y = false;
        self.prev_b = false;
        self.prev_start = false;
        self.prev_back = false;
        self.prev_dpad_up = false;
        self.prev_dpad_down = false;
        self.prev_dpad_left = false;
        self.prev_dpad_right = false;
        self.nav_dir = None;
        self.nav_repeat_timer = 0.0;
        self.stick_nav_x = 0;
        self.stick_nav_y = 0;
        self.rumble_low = 0.0;
        self.rumble_high = 0.0;
        self.rumble_remaining = 0.0;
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

    #[repr(C)]
    #[derive(Default)]
    pub struct XInputVibration {
        pub left_motor_speed: u16,
        pub right_motor_speed: u16,
    }

    pub type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;
    pub type XInputSetStateFn = unsafe extern "system" fn(u32, *mut XInputVibration) -> u32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
        fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
    }

    pub fn load_xinput() -> (Option<XInputGetStateFn>, Option<XInputSetStateFn>) {
        for dll in [
            b"xinput1_4.dll\0".as_slice(),
            b"xinput9_1_0.dll\0".as_slice(),
        ] {
            // SAFETY: `dll` is a static null-terminated ASCII DLL name.
            let h = unsafe { LoadLibraryA(dll.as_ptr()) };
            if !h.is_null() {
                // SAFETY: `h` is a valid module handle and symbol names are null-terminated.
                let get_sym = unsafe { GetProcAddress(h, b"XInputGetState\0".as_ptr()) };
                // SAFETY: `h` is a valid module handle and symbol names are null-terminated.
                let set_sym = unsafe { GetProcAddress(h, b"XInputSetState\0".as_ptr()) };
                if !get_sym.is_null() {
                    // SAFETY: `XInputGetState` matches the `XInputGetStateFn` system ABI signature.
                    let get_fn =
                        unsafe { std::mem::transmute::<*mut c_void, XInputGetStateFn>(get_sym) };
                    let set_fn = if !set_sym.is_null() {
                        // SAFETY: `XInputSetState` matches the `XInputSetStateFn` system ABI signature.
                        Some(unsafe {
                            std::mem::transmute::<*mut c_void, XInputSetStateFn>(set_sym)
                        })
                    } else {
                        None
                    };
                    return (Some(get_fn), set_fn);
                }
                // SAFETY: `h` was returned non-null by `LoadLibraryA` and no function pointers are retained.
                let _ = unsafe { FreeLibrary(h) };
            }
        }
        (None, None)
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

        // N45: Right stick 0.10 radial deadzone + exponential curve
        assert_eq!(filter_right_stick(0.06, 0.06), (0.0, 0.0)); // mag = 0.0848 <= 0.10
        let (rx_low, _) = filter_right_stick(0.30, 0.0);
        let (rx_hi, _) = filter_right_stick(1.0, 0.0);
        assert!(
            rx_low > 0.0 && rx_low < 0.10,
            "exponential fine aim at low deflection: {rx_low}"
        );
        assert!(rx_hi > 0.99);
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

        // Rumble trigger & decay
        gm.trigger_rumble(RumblePreset::Explosion, true);
        assert_eq!(gm.active_rumble(), (1.0, 0.85));
        let _ = gm.poll(0.5);
        assert_eq!(gm.active_rumble(), (0.0, 0.0));
    }

    #[test]
    fn f39_left_stick_and_dpad_menu_nav_supports_auto_repeat_without_fly_spam() {
        let mut gm = GamepadManager::new();
        gm.feed_axis(1, -0.8); // push stick up (+ly)
        let s1 = gm.poll(0.016);
        assert!(s1.actions.contains(&GamepadAction::NavUp));
        assert!(!s1.actions.contains(&GamepadAction::ToggleFly));

        // Before initial delay (0.38s), no repeat
        let s2 = gm.poll(0.10);
        assert!(!s2.actions.contains(&GamepadAction::NavUp));

        // After initial delay, repeat fires
        let s3 = gm.poll(0.30);
        assert!(s3.actions.contains(&GamepadAction::NavUp));
    }
}
