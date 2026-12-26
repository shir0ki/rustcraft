//! Controls, mouse settings, and keybind definitions.

pub const KEYBIND_COUNT: usize = 25;

#[derive(Copy, Clone, Debug)]
pub struct KeyBindDef {
    pub id: &'static str,
    pub category: &'static str,
    pub label: &'static str,
    pub default_key: &'static str,
}

pub const KEYBIND_DEFS: [KeyBindDef; KEYBIND_COUNT] = [
    // 移动 (0..7)
    KeyBindDef {
        id: "forward",
        category: "移动",
        label: "前进",
        default_key: "KeyW",
    },
    KeyBindDef {
        id: "back",
        category: "移动",
        label: "后退",
        default_key: "KeyS",
    },
    KeyBindDef {
        id: "left",
        category: "移动",
        label: "向左移动",
        default_key: "KeyA",
    },
    KeyBindDef {
        id: "right",
        category: "移动",
        label: "向右移动",
        default_key: "KeyD",
    },
    KeyBindDef {
        id: "jump",
        category: "移动",
        label: "跳跃",
        default_key: "Space",
    },
    KeyBindDef {
        id: "sneak",
        category: "移动",
        label: "潜行",
        default_key: "ShiftLeft",
    },
    KeyBindDef {
        id: "sprint",
        category: "移动",
        label: "疾跑",
        default_key: "ControlLeft",
    },
    // 游戏玩法 (7..13)
    KeyBindDef {
        id: "attack",
        category: "游戏玩法",
        label: "攻击 / 破坏",
        default_key: "MouseLeft",
    },
    KeyBindDef {
        id: "use",
        category: "游戏玩法",
        label: "使用物品 / 放置方块",
        default_key: "MouseRight",
    },
    KeyBindDef {
        id: "pick",
        category: "游戏玩法",
        label: "选取方块",
        default_key: "MouseMiddle",
    },
    KeyBindDef {
        id: "drop",
        category: "游戏玩法",
        label: "丢弃选中的物品",
        default_key: "KeyQ",
    },
    KeyBindDef {
        id: "inventory",
        category: "游戏玩法",
        label: "打开 / 关闭物品栏",
        default_key: "KeyE",
    },
    KeyBindDef {
        id: "offhand",
        category: "游戏玩法",
        label: "切换副手物品",
        default_key: "KeyF",
    },
    // 多人与界面 (13..19)
    KeyBindDef {
        id: "players",
        category: "多人与界面",
        label: "列出玩家",
        default_key: "Tab",
    },
    KeyBindDef {
        id: "chat",
        category: "多人与界面",
        label: "打开聊天栏",
        default_key: "KeyT",
    },
    KeyBindDef {
        id: "screenshot",
        category: "多人与界面",
        label: "截图",
        default_key: "F2",
    },
    KeyBindDef {
        id: "persp",
        category: "多人与界面",
        label: "切换视角",
        default_key: "F5",
    },
    KeyBindDef {
        id: "hide_hud",
        category: "多人与界面",
        label: "隐藏 HUD",
        default_key: "F1",
    },
    KeyBindDef {
        id: "debug_hud",
        category: "多人与界面",
        label: "调试屏幕 (F3)",
        default_key: "F3",
    },
    // 快捷与扩展 (19..24)
    KeyBindDef {
        id: "shader_toggle",
        category: "快捷与扩展",
        label: "开关光影",
        default_key: "KeyK",
    },
    KeyBindDef {
        id: "fly_mode",
        category: "快捷与扩展",
        label: "切换飞行模式",
        default_key: "KeyO",
    },
    KeyBindDef {
        id: "weather",
        category: "快捷与扩展",
        label: "切换天气",
        default_key: "KeyV",
    },
    KeyBindDef {
        id: "gamemode",
        category: "快捷与扩展",
        label: "切换游戏模式",
        default_key: "KeyG",
    },
    KeyBindDef {
        id: "music",
        category: "快捷与扩展",
        label: "暂停 / 恢复音乐",
        default_key: "KeyM",
    },
    KeyBindDef {
        id: "cinematic",
        category: "快捷与扩展",
        label: "切换电影镜头",
        default_key: "KeyZ",
    },
];

pub fn bind_name_display_zh(key: Option<&str>) -> String {
    let Some(k) = key else {
        return "未绑定".to_owned();
    };
    match k {
        "MouseLeft" => "鼠标左键".to_owned(),
        "MouseRight" => "鼠标右键".to_owned(),
        "MouseMiddle" => "鼠标中键".to_owned(),
        "MouseBack" => "鼠标侧键 4".to_owned(),
        "MouseForward" => "鼠标侧键 5".to_owned(),
        "Space" => "空格".to_owned(),
        "ShiftLeft" => "左 Shift".to_owned(),
        "ShiftRight" => "右 Shift".to_owned(),
        "ControlLeft" => "左 Ctrl".to_owned(),
        "ControlRight" => "右 Ctrl".to_owned(),
        "AltLeft" => "左 Alt".to_owned(),
        "AltRight" => "右 Alt".to_owned(),
        "Tab" => "Tab".to_owned(),
        "Enter" => "Enter".to_owned(),
        "Backspace" => "Backspace".to_owned(),
        "CapsLock" => "Caps Lock".to_owned(),
        "ArrowUp" => "方向键上".to_owned(),
        "ArrowDown" => "方向键下".to_owned(),
        "ArrowLeft" => "方向键左".to_owned(),
        "ArrowRight" => "方向键右".to_owned(),
        other => {
            if let Some(ch) = other.strip_prefix("Key") {
                ch.to_owned()
            } else if let Some(d) = other.strip_prefix("Digit") {
                d.to_owned()
            } else if let Some(m) = other.strip_prefix("MouseOther") {
                format!("鼠标键 {m}")
            } else {
                other.to_owned()
            }
        }
    }
}

/// Vanilla Minecraft Java Edition Controls, Mouse Settings & Key Binds.
#[derive(Clone, Debug)]
pub struct ControlSettings {
    pub sneak_toggle: bool,
    pub sprint_toggle: bool,
    pub main_hand_left: bool,
    pub auto_jump: bool,
    pub operator_items_tab: bool,
    pub invert_mouse: bool,
    pub discrete_scrolling: bool,
    pub touchscreen_mode: bool,
    pub raw_input: bool,
    pub allow_cursor_changes: bool,
    pub scroll_sensitivity: u8, // 50..=200 (%)
    /// N45 (v214): Dual-motor gamepad haptic rumble toggle.
    pub gamepad_rumble: bool,
    pub key_binds: Vec<Option<String>>,
}

impl Default for ControlSettings {
    fn default() -> Self {
        Self {
            sneak_toggle: false,
            sprint_toggle: false,
            main_hand_left: false,
            auto_jump: false,
            operator_items_tab: false,
            invert_mouse: false,
            discrete_scrolling: false,
            touchscreen_mode: false,
            raw_input: true,
            allow_cursor_changes: true,
            scroll_sensitivity: 100,
            gamepad_rumble: true,
            key_binds: KEYBIND_DEFS
                .iter()
                .map(|d| Some(d.default_key.to_owned()))
                .collect(),
        }
    }
}

impl ControlSettings {
    pub fn bind_of(&self, idx: usize) -> Option<&str> {
        self.key_binds.get(idx).and_then(|v| v.as_deref())
    }

    pub fn is_default(&self, idx: usize) -> bool {
        if idx >= KEYBIND_COUNT {
            return true;
        }
        self.bind_of(idx) == Some(KEYBIND_DEFS[idx].default_key)
    }

    pub fn has_conflict(&self, idx: usize) -> bool {
        let Some(k) = self.bind_of(idx) else {
            return false;
        };
        self.key_binds
            .iter()
            .enumerate()
            .any(|(i, other)| i != idx && other.as_deref() == Some(k))
    }

    pub fn modified_count(&self) -> usize {
        (0..KEYBIND_COUNT).filter(|&i| !self.is_default(i)).count()
    }

    pub fn reset_one(&mut self, idx: usize) {
        if idx < KEYBIND_COUNT && idx < self.key_binds.len() {
            self.key_binds[idx] = Some(KEYBIND_DEFS[idx].default_key.to_owned());
        }
    }

    pub fn reset_all(&mut self) {
        self.key_binds = KEYBIND_DEFS
            .iter()
            .map(|d| Some(d.default_key.to_owned()))
            .collect();
    }

    pub fn set_bind(&mut self, idx: usize, key: Option<String>) {
        if idx < KEYBIND_COUNT {
            if self.key_binds.len() < KEYBIND_COUNT {
                self.reset_all();
            }
            self.key_binds[idx] = key;
        }
    }

    pub fn apply_option_click(&mut self, opt_id: u8) {
        match opt_id {
            0 => self.sneak_toggle = !self.sneak_toggle,
            1 => self.sprint_toggle = !self.sprint_toggle,
            2 => self.auto_jump = !self.auto_jump,
            3 => self.operator_items_tab = !self.operator_items_tab,
            4 => self.main_hand_left = !self.main_hand_left,
            10 => self.invert_mouse = !self.invert_mouse,
            11 => {
                self.scroll_sensitivity = if self.scroll_sensitivity >= 200 {
                    50
                } else {
                    self.scroll_sensitivity + 25
                }
            }
            12 => self.discrete_scrolling = !self.discrete_scrolling,
            13 => self.touchscreen_mode = !self.touchscreen_mode,
            14 => self.raw_input = !self.raw_input,
            15 => self.allow_cursor_changes = !self.allow_cursor_changes,
            16 => self.gamepad_rumble = !self.gamepad_rumble,
            _ => {}
        }
    }
}
