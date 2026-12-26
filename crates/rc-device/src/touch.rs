//! Multi-Touch Virtual Controls & Mobile HUD Layout (Android & Touchscreen Desktop).
//!
//! - **Left half**: Floating/anchored virtual analog thumbstick with auto-sprint rim.
//! - **Right half**: Smooth camera look drag + Bedrock-style translucent action buttons
//!   (`JUMP`, `SNEAK`, `MINE`, `USE`, `INV`, `CHAT`, `PAUSE`) + direct Hotbar slot tap.
//! - **Menu screens**: Translates touch release coordinates directly into UI clicks.

use std::collections::HashMap;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TouchButtonKind {
    Jump,
    Sneak,
    Mine,
    Use,
    Inventory,
    Chat,
    Pause,
    CameraF5,
    TabList,
    DropOrOffhand,
}

impl TouchButtonKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Jump => "JUMP",
            Self::Sneak => "SNK",
            Self::Mine => "MINE",
            Self::Use => "USE",
            Self::Inventory => "INV",
            Self::Chat => "CHAT",
            Self::Pause => "||",
            Self::CameraF5 => "F5",
            Self::TabList => "TAB",
            Self::DropOrOffhand => "Q/F",
        }
    }
}

/// Screen-space rectangle `[x0, y0, x1, y1]` in physical pixels.
#[derive(Copy, Clone, Debug)]
pub struct TouchButtonRect {
    pub kind: TouchButtonKind,
    pub rect: [f32; 4],
    pub pressed: bool,
}

/// Renderable snapshot of the virtual thumbstick & on-screen touch buttons.
#[derive(Clone, Debug)]
pub struct TouchHudSnapshot {
    pub enabled: bool,
    pub stick_center: [f32; 2],
    pub stick_knob: [f32; 2],
    pub stick_radius: f32,
    pub stick_active: bool,
    pub buttons: Vec<TouchButtonRect>,
}

/// Discrete event produced by a touch interaction.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum TouchEventOut {
    UiTap(f32, f32),
    HotbarSelect(usize),
    AttackTap,
    UseTap,
    ToggleSneak,
    ToggleInventory,
    ToggleChat,
    TogglePause,
    ToggleCameraF5,
    ToggleTabList,
    DropOrOffhand,
}

/// F39 (v119): Virtual thumbstick fractional radial deadzone (14% of stick radius, min 8px).
pub const TOUCH_STICK_DEADZONE_RATIO: f32 = 0.14;
/// F39 (v119): Initial camera-drag deadzone in physical pixels to suppress finger contact jitter.
pub const TOUCH_LOOK_DEADZONE_PX: f32 = 4.0;
/// F39 (v119): Maximum finger drift in physical pixels for a menu tap to still register as a click.
pub const TOUCH_MENU_TAP_MAX_DRIFT_PX: f32 = 28.0;

#[derive(Copy, Clone, Debug)]
enum PointerRole {
    Stick {
        origin: [f32; 2],
        current: [f32; 2],
    },
    CameraLook {
        origin: [f32; 2],
        last: [f32; 2],
        engaged: bool,
    },
    Button(TouchButtonKind),
    MenuTap {
        origin: [f32; 2],
        pos: [f32; 2],
    },
}

pub struct TouchController {
    /// Enabled automatically on Android; toggleable on desktop via F10 or first touch.
    pub enabled: bool,
    pointers: HashMap<u64, PointerRole>,
    look_delta: [f32; 2],
    pub sneak_toggled: bool,
}

impl TouchController {
    pub fn new() -> Self {
        Self {
            enabled: cfg!(target_os = "android"),
            pointers: HashMap::new(),
            look_delta: [0.0, 0.0],
            sneak_toggled: false,
        }
    }

    /// Compute responsive physical-pixel button rectangles for the current viewport.
    pub fn layout_buttons(&self, w: f32, h: f32) -> Vec<TouchButtonRect> {
        let unit = (w.min(h) * 0.115).clamp(48.0, 92.0);
        let pad = (unit * 0.22).max(10.0);
        let small = unit * 0.68;

        let is_pressed = |k: TouchButtonKind| {
            self.pointers
                .values()
                .any(|r| matches!(r, PointerRole::Button(bk) if *bk == k))
        };

        // Bottom-right cluster: JUMP, SNEAK, MINE, USE
        let jump_x = w - pad - unit;
        let jump_y = h - pad - unit * 1.15;
        let sneak_x = jump_x - pad - unit * 0.85;
        let sneak_y = jump_y + unit * 0.15;
        let mine_x = jump_x;
        let mine_y = jump_y - pad - unit;
        let use_x = sneak_x;
        let use_y = mine_y + unit * 0.10;

        // Top-right utility strip (right-to-left, non-overlapping): PAUSE, CHAT, INV, F5, TAB, DROP
        let gap = (pad * 0.55).max(6.0);
        let pause_x = w - pad - small;
        let pause_y = pad;
        let chat_x = pause_x - gap - small;
        let inv_x = chat_x - gap - small;
        let f5_x = inv_x - gap - small;
        let tab_x = f5_x - gap - small;
        let drop_x = tab_x - gap - small;

        vec![
            TouchButtonRect {
                kind: TouchButtonKind::Jump,
                rect: [jump_x, jump_y, jump_x + unit, jump_y + unit],
                pressed: is_pressed(TouchButtonKind::Jump),
            },
            TouchButtonRect {
                kind: TouchButtonKind::Sneak,
                rect: [
                    sneak_x,
                    sneak_y,
                    sneak_x + unit * 0.85,
                    sneak_y + unit * 0.85,
                ],
                pressed: self.sneak_toggled || is_pressed(TouchButtonKind::Sneak),
            },
            TouchButtonRect {
                kind: TouchButtonKind::Mine,
                rect: [mine_x, mine_y, mine_x + unit, mine_y + unit],
                pressed: is_pressed(TouchButtonKind::Mine),
            },
            TouchButtonRect {
                kind: TouchButtonKind::Use,
                rect: [use_x, use_y, use_x + unit * 0.85, use_y + unit * 0.85],
                pressed: is_pressed(TouchButtonKind::Use),
            },
            TouchButtonRect {
                kind: TouchButtonKind::Pause,
                rect: [pause_x, pause_y, pause_x + small, pause_y + small * 0.75],
                pressed: is_pressed(TouchButtonKind::Pause),
            },
            TouchButtonRect {
                kind: TouchButtonKind::Chat,
                rect: [chat_x, pause_y, chat_x + small, pause_y + small * 0.75],
                pressed: is_pressed(TouchButtonKind::Chat),
            },
            TouchButtonRect {
                kind: TouchButtonKind::Inventory,
                rect: [inv_x, pause_y, inv_x + small, pause_y + small * 0.75],
                pressed: is_pressed(TouchButtonKind::Inventory),
            },
            TouchButtonRect {
                kind: TouchButtonKind::CameraF5,
                rect: [f5_x, pause_y, f5_x + small, pause_y + small * 0.75],
                pressed: is_pressed(TouchButtonKind::CameraF5),
            },
            TouchButtonRect {
                kind: TouchButtonKind::TabList,
                rect: [tab_x, pause_y, tab_x + small, pause_y + small * 0.75],
                pressed: is_pressed(TouchButtonKind::TabList),
            },
            TouchButtonRect {
                kind: TouchButtonKind::DropOrOffhand,
                rect: [drop_x, pause_y, drop_x + small, pause_y + small * 0.75],
                pressed: is_pressed(TouchButtonKind::DropOrOffhand),
            },
        ]
    }

    /// Check if `(x, y)` taps one of the 9 centered bottom Hotbar slots.
    pub fn hotbar_slot_at(x: f32, y: f32, w: f32, h: f32) -> Option<usize> {
        if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
            return None;
        }
        let slot = (h * 0.068).clamp(38.0, 62.0);
        let gap = 4.0;
        let total_w = 9.0 * slot + 8.0 * gap;
        let start_x = (w - total_w) * 0.5;
        let y1 = h - 10.0;
        let y0 = y1 - slot - 8.0;
        if y < y0 || y > y1 || x < start_x || x > start_x + total_w {
            return None;
        }
        let idx = ((x - start_x) / (slot + gap)).floor() as usize;
        if idx < 9 { Some(idx) } else { None }
    }

    pub fn on_touch_start(
        &mut self,
        id: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        in_game: bool,
    ) -> Option<TouchEventOut> {
        self.enabled = true;
        if !in_game {
            self.pointers.insert(
                id,
                PointerRole::MenuTap {
                    origin: [x, y],
                    pos: [x, y],
                },
            );
            return None;
        }

        // 1. Direct hotbar slot tap
        if let Some(slot) = Self::hotbar_slot_at(x, y, w, h) {
            return Some(TouchEventOut::HotbarSelect(slot));
        }

        // 2. Virtual action buttons
        for btn in self.layout_buttons(w, h) {
            if x >= btn.rect[0] && x <= btn.rect[2] && y >= btn.rect[1] && y <= btn.rect[3] {
                self.pointers.insert(id, PointerRole::Button(btn.kind));
                return match btn.kind {
                    TouchButtonKind::Mine => Some(TouchEventOut::AttackTap),
                    TouchButtonKind::Use => Some(TouchEventOut::UseTap),
                    TouchButtonKind::Sneak => {
                        self.sneak_toggled = !self.sneak_toggled;
                        Some(TouchEventOut::ToggleSneak)
                    }
                    TouchButtonKind::Inventory => Some(TouchEventOut::ToggleInventory),
                    TouchButtonKind::Chat => Some(TouchEventOut::ToggleChat),
                    TouchButtonKind::Pause => Some(TouchEventOut::TogglePause),
                    TouchButtonKind::CameraF5 => Some(TouchEventOut::ToggleCameraF5),
                    TouchButtonKind::TabList => Some(TouchEventOut::ToggleTabList),
                    TouchButtonKind::DropOrOffhand => Some(TouchEventOut::DropOrOffhand),
                    TouchButtonKind::Jump => None,
                };
            }
        }

        // 3. Left half -> virtual thumbstick; right half -> camera look drag
        if x < w * 0.45 && y > h * 0.25 {
            self.pointers.insert(
                id,
                PointerRole::Stick {
                    origin: [x, y],
                    current: [x, y],
                },
            );
        } else {
            self.pointers.insert(
                id,
                PointerRole::CameraLook {
                    origin: [x, y],
                    last: [x, y],
                    engaged: false,
                },
            );
        }
        None
    }

    pub fn on_touch_move(&mut self, id: u64, x: f32, y: f32) {
        if let Some(role) = self.pointers.get_mut(&id) {
            match role {
                PointerRole::Stick { current, .. } => {
                    *current = [x, y];
                }
                PointerRole::CameraLook {
                    origin,
                    last,
                    engaged,
                } => {
                    if !*engaged {
                        let dx = x - origin[0];
                        let dy = y - origin[1];
                        if (dx * dx + dy * dy).sqrt() < TOUCH_LOOK_DEADZONE_PX {
                            return;
                        }
                        *engaged = true;
                        *last = *origin;
                    }
                    self.look_delta[0] += x - last[0];
                    self.look_delta[1] += y - last[1];
                    *last = [x, y];
                }
                PointerRole::MenuTap { pos, .. } => {
                    *pos = [x, y];
                }
                PointerRole::Button(_) => {}
            }
        }
    }

    pub fn on_touch_end(&mut self, id: u64, x: f32, y: f32) -> Option<TouchEventOut> {
        if let Some(PointerRole::MenuTap { origin, .. }) = self.pointers.remove(&id) {
            let dx = x - origin[0];
            let dy = y - origin[1];
            if (dx * dx + dy * dy).sqrt() <= TOUCH_MENU_TAP_MAX_DRIFT_PX {
                return Some(TouchEventOut::UiTap(x, y));
            }
        }
        None
    }

    /// Clear all active touch pointers and pending look deltas (e.g. on focus loss or screen change).
    pub fn cancel_all(&mut self) {
        self.pointers.clear();
        self.look_delta = [0.0, 0.0];
    }

    /// Consume accumulated camera look delta in physical pixels.
    pub fn take_look_delta(&mut self) -> (f32, f32) {
        let d = self.look_delta;
        self.look_delta = [0.0, 0.0];
        (d[0], d[1])
    }

    /// Current virtual thumbstick `(strafe, forward)` in `[-1.0, 1.0]` with smooth rescaled radial deadzone.
    pub fn stick_axes(&self, w: f32, h: f32) -> (f32, f32) {
        let radius = (w.min(h) * 0.14).clamp(55.0, 110.0);
        let deadzone = (radius * TOUCH_STICK_DEADZONE_RATIO).max(8.0);
        let active_span = (radius - deadzone).max(1.0);
        for role in self.pointers.values() {
            if let PointerRole::Stick { origin, current } = role {
                let dx = current[0] - origin[0];
                let dy = origin[1] - current[1]; // Up on screen = forward (+1)
                let dist = (dx * dx + dy * dy).sqrt();
                if dist <= deadzone {
                    return (0.0, 0.0);
                }
                let mag = ((dist - deadzone) / active_span).clamp(0.0, 1.0);
                return ((dx / dist) * mag, (dy / dist) * mag);
            }
        }
        (0.0, 0.0)
    }

    pub fn jump_held(&self) -> bool {
        self.pointers
            .values()
            .any(|r| matches!(r, PointerRole::Button(TouchButtonKind::Jump)))
    }

    pub fn mine_held(&self) -> bool {
        self.pointers
            .values()
            .any(|r| matches!(r, PointerRole::Button(TouchButtonKind::Mine)))
    }

    pub fn sprint_held(&self, w: f32, h: f32) -> bool {
        let (_, fwd) = self.stick_axes(w, h);
        fwd > 0.88
    }

    /// Build the HUD overlay snapshot for `renderer.rs`.
    pub fn hud_snapshot(&self, w: f32, h: f32) -> TouchHudSnapshot {
        let radius = (w.min(h) * 0.14).clamp(55.0, 110.0);
        let default_center = [radius + 28.0, h - radius - 28.0];
        let mut stick_center = default_center;
        let mut stick_knob = default_center;
        let mut stick_active = false;

        for role in self.pointers.values() {
            if let PointerRole::Stick { origin, current } = role {
                stick_active = true;
                stick_center = *origin;
                let dx = current[0] - origin[0];
                let dy = current[1] - origin[1];
                let dist = (dx * dx + dy * dy).sqrt();
                let clamped = dist.min(radius);
                let scale = if dist > 1e-4 { clamped / dist } else { 0.0 };
                stick_knob = [origin[0] + dx * scale, origin[1] + dy * scale];
                break;
            }
        }

        TouchHudSnapshot {
            enabled: self.enabled,
            stick_center,
            stick_knob,
            stick_radius: radius,
            stick_active,
            buttons: self.layout_buttons(w, h),
        }
    }
}

impl Default for TouchController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multitouch_stick_and_camera_work_simultaneously() {
        let mut tc = TouchController::new();
        let (w, h) = (1280.0, 720.0);
        // Finger 1: left virtual stick
        assert!(tc.on_touch_start(1, 200.0, 500.0, w, h, true).is_none());
        tc.on_touch_move(1, 200.0, 400.0); // push up (+forward)
        // Finger 2: right camera look
        assert!(tc.on_touch_start(2, 900.0, 300.0, w, h, true).is_none());
        tc.on_touch_move(2, 960.0, 280.0);

        let (sx, sy) = tc.stick_axes(w, h);
        assert!(sx.abs() < 0.05 && sy > 0.8);
        assert_eq!(tc.take_look_delta(), (60.0, -20.0));
    }

    #[test]
    fn hotbar_and_menu_tap_dispatch_correctly() {
        let mut tc = TouchController::new();
        let (w, h) = (1280.0, 720.0);
        // Tap center of screen bottom -> hotbar slot 4 (middle)
        let ev = tc.on_touch_start(10, w * 0.5, h - 24.0, w, h, true);
        assert_eq!(ev, Some(TouchEventOut::HotbarSelect(4)));

        // Menu screen tap -> UiTap on release
        assert!(tc.on_touch_start(11, 640.0, 360.0, w, h, false).is_none());
        assert_eq!(
            tc.on_touch_end(11, 640.0, 360.0),
            Some(TouchEventOut::UiTap(640.0, 360.0))
        );
    }

    #[test]
    fn f39_touch_deadzones_filter_stick_jitter_look_micro_drift_and_cancelled_menu_tap() {
        let mut tc = TouchController::new();
        let (w, h) = (1280.0, 720.0);

        // Small thumbstick movement inside deadzone -> (0, 0)
        tc.on_touch_start(1, 200.0, 500.0, w, h, true);
        tc.on_touch_move(1, 205.0, 495.0);
        assert_eq!(tc.stick_axes(w, h), (0.0, 0.0));

        // Micro camera touch jitter (< 4px) -> (0, 0)
        tc.on_touch_start(2, 900.0, 300.0, w, h, true);
        tc.on_touch_move(2, 902.0, 301.0);
        assert_eq!(tc.take_look_delta(), (0.0, 0.0));

        // Menu tap dragged far away (> 28px) -> cancelled (None)
        tc.on_touch_start(3, 500.0, 300.0, w, h, false);
        tc.on_touch_move(3, 600.0, 300.0);
        assert_eq!(tc.on_touch_end(3, 600.0, 300.0), None);
    }
}
