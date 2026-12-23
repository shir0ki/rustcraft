//! Persistent client settings & multiplayer server list (`rustcraft.cfg`).
//! Zero extra dependencies: clean UTF-8 `key=value` format saved alongside world files.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ServerEntry {
    pub name: String,
    pub address: String,
    pub username: String,
    pub edition: rc_proto::ServerEdition,
}

/// Clean-room Sodium + Sodium Extra + Iris Video Settings persisted in `rustcraft.cfg`.
#[derive(Clone, Debug)]
pub struct SodiumVideoSettings {
    // General (Sodium)
    pub render_distance: u8,       // 4..=24 chunks
    pub simulation_distance: u8,   // 5..=16 chunks
    pub brightness: u8,            // 0..=100 (%)
    pub vsync: bool,
    pub max_fps: u16,              // 60, 120, 144, 240, 0 = unlimited
    pub gui_scale: u8,             // 0 = Auto, 2, 3, 4
    pub fov_effects: bool,
    // Quality (Sodium)
    pub graphics_quality: u8,      // 0 = Fast, 1 = Fancy, 2 = Fabulous
    pub clouds: u8,                // 0 = Off, 1 = Fast, 2 = Fancy
    pub weather_quality: u8,       // 0 = Default, 1 = Fast, 2 = Fancy
    pub leaves_quality: u8,        // 0 = Default, 1 = Fast, 2 = Fancy
    pub particles: u8,             // 0 = All, 1 = Decreased, 2 = Minimal
    pub smooth_lighting: bool,
    pub biome_blend: u8,           // 0, 3, 5, 7
    // Performance (Sodium)
    pub chunk_builder_threads: u8, // 0 = Auto, 1, 2, 4, 8
    pub defer_chunk_updates: bool,
    pub use_block_face_culling: bool,
    pub use_fog_occlusion: bool,
    pub use_entity_culling: bool,
    pub animate_only_visible_textures: bool,
    // Advanced (Sodium)
    pub chunk_memory_allocator: u8, // 0 = Async, 1 = Swap
    pub cpu_render_ahead_limit: u8, // 0..=6
    pub allow_direct_memory_access: bool,
    // Animations (Sodium Extra)
    pub anim_all: bool,
    pub anim_water: bool,
    pub anim_portal: bool,
    pub anim_fire: bool,
    pub anim_foliage_wind: bool,
    // Details (Sodium Extra)
    pub detail_sky: bool,
    pub detail_sun_moon: bool,
    pub detail_stars: bool,
    pub detail_rain_snow: bool,
    pub detail_underwater_fog: bool,
    pub detail_biome_colors: bool,
    // Extras (Sodium Extra)
    pub show_fps: bool,
    pub show_coords: bool,
    pub cloud_height: u16,         // 128, 192, 256
    pub toasts_enabled: bool,
    pub instant_sneak: bool,
    /// 1.19.3 Accessibility: Title screen panorama scroll speed (`0..=100`%, 0 = static)
    pub panorama_scroll_speed: u8,
    /// 1.21.6 Cloud Render Distance in chunks (`32`, `64`, `128`).
    pub cloud_distance: u8,
    /// 1.21.11 Texture Filtering mode (`0` = None, `1` = RGSS, `2` = Anisotropic).
    pub texture_filtering: u8,
    /// 1.21.11 Weather Effect Radius in blocks (`3..=10`).
    pub weather_radius: u8,
    /// 26.4 Improved Fog + Sky Occluder horizon blending.
    pub improved_fog: bool,
    /// 26.3 Independent F3 Debug Overlay GUI Scale (`0=Auto, 1=Unchanged, 2..=4`).
    pub debug_gui_scale: u8,
    /// 26.3 Allow Alt+F4 / Cmd+Q quit shortcuts.
    pub quit_shortcuts: bool,
    /// 1.21.11 Chunk Fade-In duration in tenths of a second (`0..=10`).
    pub chunk_fade_in: u8,
    /// 1.21.11 Independent Vignette toggle.
    pub show_vignette: bool,
    /// 1.21.11 Improved Transparency toggle.
    pub improved_transparency: bool,
    /// 1.21.9 Accessibility: Hide End Sky Flashes.
    pub hide_sky_flashes: bool,
    /// 1.21.6 Music "Now Playing" Toast & Pause corner label.
    pub music_toast: bool,
    /// 1.20.5 Menu Background Blur strength (`0..=10`).
    pub menu_blur: u8,
    /// 1.19.4 Accessibility: Damage Tilt scale (`0..=100`%).
    pub damage_tilt: u8,
    /// 1.19.4 Accessibility: Enchantment Glint Speed (`0..=100`%).
    pub glint_speed: u8,
    /// 1.19.4 Accessibility: Enchantment Glint Strength (`0..=100`%).
    pub glint_strength: u8,
    /// 1.19.4 Accessibility: Notification Display Time in 0.1x (`5..=100`, default 10 = 1.0x).
    pub notification_time: u8,
    /// 1.19.4 Accessibility: High Contrast UI mode.
    pub high_contrast: bool,
    /// 1.14 Accessibility: Text Background Opacity (`0..=100`%).
    pub text_bg_opacity: u8,
    /// 1.14 Chat Delay in tenths of a second (`0..=60`).
    pub chat_delay_tenths: u8,
    /// 26.2 Entity Name Tag render distance (`0..=512` blocks, default 64).
    pub name_tag_distance: u16,
    /// 1.12 Narrator mode (`0=Off, 1=All, 2=Chat, 3=System`).
    pub narrator_mode: u8,
    /// Singleplayer Difficulty (`0=Peaceful, 1=Easy, 2=Normal, 3=Hard`).
    pub difficulty: u8,
    pub difficulty_locked: bool,
    /// 1.9 Attack Indicator (`0=Off, 1=Crosshair, 2=Hotbar`).
    pub attack_indicator: u8,
    /// 1.21.2 Reduce FPS when (`0=Off, 1=Minimized, 2=AFK`).
    pub reduce_fps_afk: u8,
    /// 26.3 Exclusive Fullscreen vs Borderless Fullscreen.
    pub exclusive_fullscreen: bool,
    /// Skin Customization 7-bit mask (bit0=Cape..bit6=Hat, default all on = 0x7F).
    pub skin_layers_mask: u8,
    /// Chat Settings (`0=Shown, 1=Commands Only, 2=Hidden`).
    pub chat_visibility: u8,
    pub chat_colors: bool,
    pub chat_web_links: bool,
    pub chat_text_opacity: u8,
    pub chat_line_spacing: u8,
    pub command_suggestions: bool,
    pub reduced_debug_info: bool,
    pub text_bg_everywhere: bool,
    /// Accessibility scales (`0..=100`%).
    pub distortion_effects: u8,
    pub fov_effects_scale: u8,
    pub darkness_pulsing: u8,
    pub monochrome_logo: bool,
    pub hide_splash_texts: bool,
    pub rotate_with_minecart: bool,
    /// 1.19.3 Operator Items Tab toggle.
    pub operator_items_tab: bool,
}

impl Default for SodiumVideoSettings {
    fn default() -> Self {
        Self {
            render_distance: 12,
            simulation_distance: 10,
            brightness: 50,
            vsync: true,
            max_fps: 0,
            gui_scale: 0,
            fov_effects: true,
            graphics_quality: 1,
            clouds: 2,
            weather_quality: 0,
            leaves_quality: 0,
            particles: 0,
            smooth_lighting: true,
            biome_blend: 5,
            chunk_builder_threads: 0,
            defer_chunk_updates: true,
            use_block_face_culling: true,
            use_fog_occlusion: true,
            use_entity_culling: true,
            animate_only_visible_textures: true,
            chunk_memory_allocator: 0,
            cpu_render_ahead_limit: 3,
            allow_direct_memory_access: true,
            anim_all: true,
            anim_water: true,
            anim_portal: true,
            anim_fire: true,
            anim_foliage_wind: true,
            detail_sky: true,
            detail_sun_moon: true,
            detail_stars: true,
            detail_rain_snow: true,
            detail_underwater_fog: true,
            detail_biome_colors: true,
            show_fps: true,
            show_coords: false,
            cloud_height: 192,
            toasts_enabled: true,
            instant_sneak: false,
            panorama_scroll_speed: 100,
            cloud_distance: 128,
            texture_filtering: 2,
            weather_radius: 10,
            improved_fog: true,
            debug_gui_scale: 0,
            quit_shortcuts: true,
            chunk_fade_in: 3,
            show_vignette: true,
            improved_transparency: false,
            hide_sky_flashes: false,
            music_toast: true,
            menu_blur: 5,
            damage_tilt: 100,
            glint_speed: 50,
            glint_strength: 75,
            notification_time: 10,
            high_contrast: false,
            text_bg_opacity: 50,
            chat_delay_tenths: 0,
            name_tag_distance: 64,
            narrator_mode: 0,
            difficulty: 2,
            difficulty_locked: false,
            attack_indicator: 1,
            reduce_fps_afk: 2,
            exclusive_fullscreen: false,
            skin_layers_mask: 0x7F,
            chat_visibility: 0,
            chat_colors: true,
            chat_web_links: true,
            chat_text_opacity: 100,
            chat_line_spacing: 0,
            command_suggestions: true,
            reduced_debug_info: false,
            text_bg_everywhere: false,
            distortion_effects: 100,
            fov_effects_scale: 100,
            darkness_pulsing: 100,
            monochrome_logo: false,
            hide_splash_texts: false,
            rotate_with_minecart: false,
            operator_items_tab: false,
        }
    }
}

impl SodiumVideoSettings {
    /// Apply a click on a Sodium / Sodium Extra option by stable ID (`0..=38`).
    pub fn apply_option_click(&mut self, opt_id: u8) {
        match opt_id {
            // General (0..=6)
            0 => self.render_distance = match self.render_distance { 4 => 8, 8 => 12, 12 => 16, 16 => 20, 20 => 24, _ => 4 },
            1 => self.simulation_distance = match self.simulation_distance { 5 => 8, 8 => 10, 10 => 12, 12 => 16, _ => 5 },
            2 => self.brightness = if self.brightness >= 100 { 0 } else { (self.brightness + 25).min(100) },
            3 => self.vsync = !self.vsync,
            4 => self.max_fps = match self.max_fps { 60 => 120, 120 => 144, 144 => 240, 240 => 0, _ => 60 },
            5 => self.gui_scale = match self.gui_scale { 0 => 2, 2 => 3, 3 => 4, _ => 0 },
            6 => self.fov_effects = !self.fov_effects,
            // Quality (10..=16)
            10 => self.graphics_quality = (self.graphics_quality + 1) % 3,
            11 => self.clouds = (self.clouds + 1) % 3,
            12 => self.weather_quality = (self.weather_quality + 1) % 3,
            13 => self.leaves_quality = (self.leaves_quality + 1) % 3,
            14 => self.particles = (self.particles + 1) % 3,
            15 => self.smooth_lighting = !self.smooth_lighting,
            16 => self.biome_blend = match self.biome_blend { 0 => 3, 3 => 5, 5 => 7, _ => 0 },
            // Performance (20..=25)
            20 => self.chunk_builder_threads = match self.chunk_builder_threads { 0 => 1, 1 => 2, 2 => 4, 4 => 8, _ => 0 },
            21 => self.defer_chunk_updates = !self.defer_chunk_updates,
            22 => self.use_block_face_culling = !self.use_block_face_culling,
            23 => self.use_fog_occlusion = !self.use_fog_occlusion,
            24 => self.use_entity_culling = !self.use_entity_culling,
            25 => self.animate_only_visible_textures = !self.animate_only_visible_textures,
            // Advanced (30..=32)
            30 => self.chunk_memory_allocator = (self.chunk_memory_allocator + 1) % 2,
            31 => self.cpu_render_ahead_limit = (self.cpu_render_ahead_limit + 1) % 7,
            32 => self.allow_direct_memory_access = !self.allow_direct_memory_access,
            // Animations — Sodium Extra (40..=44)
            40 => self.anim_all = !self.anim_all,
            41 => self.anim_water = !self.anim_water,
            42 => self.anim_portal = !self.anim_portal,
            43 => self.anim_fire = !self.anim_fire,
            44 => self.anim_foliage_wind = !self.anim_foliage_wind,
            // Details — Sodium Extra (50..=55)
            50 => self.detail_sky = !self.detail_sky,
            51 => self.detail_sun_moon = !self.detail_sun_moon,
            52 => self.detail_stars = !self.detail_stars,
            53 => self.detail_rain_snow = !self.detail_rain_snow,
            54 => self.detail_underwater_fog = !self.detail_underwater_fog,
            55 => self.detail_biome_colors = !self.detail_biome_colors,
            // Extras — Sodium Extra (60..=64)
            60 => self.show_fps = !self.show_fps,
            61 => self.show_coords = !self.show_coords,
            62 => self.cloud_height = match self.cloud_height { 128 => 192, 192 => 256, _ => 128 },
            63 => self.toasts_enabled = !self.toasts_enabled,
            64 => self.instant_sneak = !self.instant_sneak,
            65 => self.panorama_scroll_speed = match self.panorama_scroll_speed {
                0 => 25,
                25 => 50,
                50 => 100,
                _ => 0,
            },
            66 => self.cloud_distance = match self.cloud_distance { 32 => 64, 64 => 128, _ => 32 },
            67 => self.texture_filtering = (self.texture_filtering + 1) % 3,
            68 => self.weather_radius = match self.weather_radius { 3 => 5, 5 => 8, 8 => 10, _ => 3 },
            69 => self.improved_fog = !self.improved_fog,
            70 => self.debug_gui_scale = (self.debug_gui_scale + 1) % 5,
            71 => self.quit_shortcuts = !self.quit_shortcuts,
            72 => self.chunk_fade_in = match self.chunk_fade_in { 0 => 3, 3 => 6, 6 => 10, _ => 0 },
            73 => self.show_vignette = !self.show_vignette,
            74 => self.improved_transparency = !self.improved_transparency,
            75 => self.hide_sky_flashes = !self.hide_sky_flashes,
            76 => self.music_toast = !self.music_toast,
            77 => self.menu_blur = match self.menu_blur { 0 => 3, 3 => 5, 5 => 10, _ => 0 },
            78 => self.damage_tilt = match self.damage_tilt { 0 => 50, 50 => 100, _ => 0 },
            79 => self.glint_speed = match self.glint_speed { 0 => 50, 50 => 100, _ => 0 },
            80 => self.glint_strength = match self.glint_strength { 0 => 50, 50 => 75, 75 => 100, _ => 0 },
            81 => self.notification_time = match self.notification_time { 5 => 10, 10 => 20, 20 => 50, _ => 5 },
            82 => self.high_contrast = !self.high_contrast,
            83 => self.text_bg_opacity = match self.text_bg_opacity { 0 => 50, 50 => 80, 80 => 100, _ => 0 },
            84 => self.chat_delay_tenths = match self.chat_delay_tenths { 0 => 10, 10 => 30, 30 => 60, _ => 0 },
            85 => self.name_tag_distance = match self.name_tag_distance { 32 => 64, 64 => 128, 128 => 512, _ => 32 },
            86 => self.narrator_mode = (self.narrator_mode + 1) % 4,
            87 => if !self.difficulty_locked { self.difficulty = (self.difficulty + 1) % 4; },
            88 => self.difficulty_locked = !self.difficulty_locked,
            89 => self.attack_indicator = (self.attack_indicator + 1) % 3,
            90 => self.reduce_fps_afk = (self.reduce_fps_afk + 1) % 3,
            91 => self.exclusive_fullscreen = !self.exclusive_fullscreen,
            opt @ 92..=98 => self.skin_layers_mask ^= 1u8 << (opt - 92),
            100 => self.chat_visibility = (self.chat_visibility + 1) % 3,
            101 => self.chat_colors = !self.chat_colors,
            102 => self.chat_web_links = !self.chat_web_links,
            103 => self.chat_text_opacity = match self.chat_text_opacity { 100 => 75, 75 => 50, 50 => 25, _ => 100 },
            104 => self.chat_line_spacing = match self.chat_line_spacing { 0 => 25, 25 => 50, 50 => 100, _ => 0 },
            105 => self.command_suggestions = !self.command_suggestions,
            106 => self.reduced_debug_info = !self.reduced_debug_info,
            107 => self.text_bg_everywhere = !self.text_bg_everywhere,
            108 => self.distortion_effects = match self.distortion_effects { 100 => 50, 50 => 0, _ => 100 },
            109 => self.fov_effects_scale = match self.fov_effects_scale { 100 => 50, 50 => 0, _ => 100 },
            110 => self.darkness_pulsing = match self.darkness_pulsing { 100 => 50, 50 => 0, _ => 100 },
            111 => self.monochrome_logo = !self.monochrome_logo,
            112 => self.hide_splash_texts = !self.hide_splash_texts,
            113 => self.rotate_with_minecart = !self.rotate_with_minecart,
            114 => self.operator_items_tab = !self.operator_items_tab,
            _ => {}
        }
    }

    /// Exposure multiplier derived from Sodium Brightness (`0..=100`, default 50 -> 1.0).
    #[inline]
    pub fn exposure_scale(&self) -> f32 {
        0.78 + (self.brightness as f32 / 100.0) * 0.44
    }
}


/// Vanilla Minecraft sound categories for per-channel volume mixing and 3D spatial audio.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum SoundCategory {
    Master,
    Music,
    Records,
    Weather,
    Blocks,
    Hostile,
    Neutral,
    Players,
    Ambient,
    Voice,
    Ui,
}

/// Vanilla Minecraft Java Edition Music & Sounds + 3D Directional Audio (HRTF) settings.
#[derive(Clone, Debug)]
pub struct AudioSettings {
    pub master: u8,            // 0..=100
    pub music: u8,             // 0..=100
    pub records: u8,           // 0..=100
    pub weather: u8,           // 0..=100
    pub blocks: u8,            // 0..=100
    pub hostile: u8,           // 0..=100
    pub neutral: u8,           // 0..=100
    pub players: u8,           // 0..=100
    pub ambient: u8,           // 0..=100
    pub voice: u8,             // 0..=100
    pub ui_volume: u8,         // 0..=100 (1.21.6 UI sound category)
    pub music_frequency: u8,   // 0=Frequent, 1=Normal, 2=Sparse (1.21.6)
    pub directional_audio: bool, // 3D Spatial / HRTF audio
    pub show_subtitles: bool,
    pub audio_device_idx: u8,  // 0=System Default, 1=Stereo Headphones (HRTF), 2=Desktop Speakers
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master: 100,
            music: 100,
            records: 100,
            weather: 100,
            blocks: 100,
            hostile: 100,
            neutral: 100,
            players: 100,
            ambient: 100,
            voice: 100,
            ui_volume: 100,
            music_frequency: 1,
            directional_audio: true,
            show_subtitles: true,
            audio_device_idx: 0,
        }
    }
}

impl AudioSettings {
    pub fn category_gain(&self, cat: SoundCategory) -> f32 {
        let m = (self.master.min(100) as f32) / 100.0;
        let c = match cat {
            SoundCategory::Master => 1.0,
            SoundCategory::Music => (self.music.min(100) as f32) / 100.0,
            SoundCategory::Records => (self.records.min(100) as f32) / 100.0,
            SoundCategory::Weather => (self.weather.min(100) as f32) / 100.0,
            SoundCategory::Blocks => (self.blocks.min(100) as f32) / 100.0,
            SoundCategory::Hostile => (self.hostile.min(100) as f32) / 100.0,
            SoundCategory::Neutral => (self.neutral.min(100) as f32) / 100.0,
            SoundCategory::Players => (self.players.min(100) as f32) / 100.0,
            SoundCategory::Ambient => (self.ambient.min(100) as f32) / 100.0,
            SoundCategory::Voice => (self.voice.min(100) as f32) / 100.0,
            SoundCategory::Ui => (self.ui_volume.min(100) as f32) / 100.0,
        };
        (m * c).clamp(0.0, 1.0)
    }

    pub fn device_label(&self) -> &'static str {
        match self.audio_device_idx {
            1 => "立体声耳机 (HRTF)",
            2 => "桌面扬声器 (双声道)",
            _ => "系统默认",
        }
    }

    pub fn music_frequency_label(&self) -> &'static str {
        match self.music_frequency {
            0 => "频繁",
            2 => "稀疏",
            _ => "默认",
        }
    }

    pub fn apply_option_click(&mut self, opt_id: u8) {
        let step = |v: &mut u8| {
            *v = if *v >= 100 { 0 } else { (*v + 10).min(100) };
        };
        match opt_id {
            0 => step(&mut self.master),
            1 => step(&mut self.music),
            2 => step(&mut self.records),
            3 => step(&mut self.weather),
            4 => step(&mut self.blocks),
            5 => step(&mut self.hostile),
            6 => step(&mut self.neutral),
            7 => step(&mut self.players),
            8 => step(&mut self.ambient),
            9 => step(&mut self.voice),
            10 => self.directional_audio = !self.directional_audio,
            11 => self.show_subtitles = !self.show_subtitles,
            12 => self.audio_device_idx = (self.audio_device_idx + 1) % 3,
            13 => step(&mut self.ui_volume),
            14 => self.music_frequency = (self.music_frequency + 1) % 3,
            _ => {}
        }
    }
}

pub const KEYBIND_COUNT: usize = 24;

#[derive(Copy, Clone, Debug)]
pub struct KeyBindDef {
    pub id: &'static str,
    pub category: &'static str,
    pub label: &'static str,
    pub default_key: &'static str,
}

pub const KEYBIND_DEFS: [KeyBindDef; KEYBIND_COUNT] = [
    // 移动 (0..7)
    KeyBindDef { id: "forward",   category: "移动", label: "前进", default_key: "KeyW" },
    KeyBindDef { id: "back",      category: "移动", label: "后退", default_key: "KeyS" },
    KeyBindDef { id: "left",      category: "移动", label: "向左移动", default_key: "KeyA" },
    KeyBindDef { id: "right",     category: "移动", label: "向右移动", default_key: "KeyD" },
    KeyBindDef { id: "jump",      category: "移动", label: "跳跃", default_key: "Space" },
    KeyBindDef { id: "sneak",     category: "移动", label: "潜行", default_key: "ShiftLeft" },
    KeyBindDef { id: "sprint",    category: "移动", label: "疾跑", default_key: "ControlLeft" },
    // 游戏玩法 (7..13)
    KeyBindDef { id: "attack",    category: "游戏玩法", label: "攻击 / 破坏", default_key: "MouseLeft" },
    KeyBindDef { id: "use",       category: "游戏玩法", label: "使用物品 / 放置方块", default_key: "MouseRight" },
    KeyBindDef { id: "pick",      category: "游戏玩法", label: "选取方块", default_key: "MouseMiddle" },
    KeyBindDef { id: "drop",      category: "游戏玩法", label: "丢弃选中的物品", default_key: "KeyQ" },
    KeyBindDef { id: "inventory", category: "游戏玩法", label: "打开 / 关闭物品栏", default_key: "KeyE" },
    KeyBindDef { id: "offhand",   category: "游戏玩法", label: "切换副手物品", default_key: "KeyF" },
    // 多人与界面 (13..19)
    KeyBindDef { id: "players",   category: "多人与界面", label: "列出玩家", default_key: "Tab" },
    KeyBindDef { id: "chat",      category: "多人与界面", label: "打开聊天栏", default_key: "KeyT" },
    KeyBindDef { id: "screenshot",category: "多人与界面", label: "截图", default_key: "F2" },
    KeyBindDef { id: "persp",     category: "多人与界面", label: "切换视角", default_key: "F5" },
    KeyBindDef { id: "hide_hud",  category: "多人与界面", label: "隐藏 HUD", default_key: "F1" },
    KeyBindDef { id: "debug_hud", category: "多人与界面", label: "调试屏幕 (F3)", default_key: "F3" },
    // 快捷与扩展 (19..24)
    KeyBindDef { id: "iris_toggle", category: "快捷与扩展", label: "Iris 开关光影", default_key: "KeyK" },
    KeyBindDef { id: "fly_mode",    category: "快捷与扩展", label: "切换飞行模式", default_key: "KeyO" },
    KeyBindDef { id: "weather",     category: "快捷与扩展", label: "切换天气", default_key: "KeyV" },
    KeyBindDef { id: "gamemode",    category: "快捷与扩展", label: "切换游戏模式", default_key: "KeyG" },
    KeyBindDef { id: "music",       category: "快捷与扩展", label: "暂停 / 恢复音乐", default_key: "KeyM" },
];

pub fn bind_name_display_zh(key: Option<&str>) -> String {
    let Some(k) = key else {
        return "未绑定".to_owned();
    };
    match k {
        "MouseLeft" => "鼠标左键".to_owned(),
        "MouseRight" => "鼠标右键".to_owned(),
        "MouseMiddle" => "鼠标中键".to_owned(),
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
            } else {
                other.to_owned()
            }
        }
    }
}

pub fn keycode_to_bind_name(code: winit::keyboard::KeyCode) -> Option<String> {
    use winit::keyboard::KeyCode;
    let s = match code {
        KeyCode::KeyA => "KeyA", KeyCode::KeyB => "KeyB", KeyCode::KeyC => "KeyC", KeyCode::KeyD => "KeyD",
        KeyCode::KeyE => "KeyE", KeyCode::KeyF => "KeyF", KeyCode::KeyG => "KeyG", KeyCode::KeyH => "KeyH",
        KeyCode::KeyI => "KeyI", KeyCode::KeyJ => "KeyJ", KeyCode::KeyK => "KeyK", KeyCode::KeyL => "KeyL",
        KeyCode::KeyM => "KeyM", KeyCode::KeyN => "KeyN", KeyCode::KeyO => "KeyO", KeyCode::KeyP => "KeyP",
        KeyCode::KeyQ => "KeyQ", KeyCode::KeyR => "KeyR", KeyCode::KeyS => "KeyS", KeyCode::KeyT => "KeyT",
        KeyCode::KeyU => "KeyU", KeyCode::KeyV => "KeyV", KeyCode::KeyW => "KeyW", KeyCode::KeyX => "KeyX",
        KeyCode::KeyY => "KeyY", KeyCode::KeyZ => "KeyZ",
        KeyCode::Digit0 => "Digit0", KeyCode::Digit1 => "Digit1", KeyCode::Digit2 => "Digit2",
        KeyCode::Digit3 => "Digit3", KeyCode::Digit4 => "Digit4", KeyCode::Digit5 => "Digit5",
        KeyCode::Digit6 => "Digit6", KeyCode::Digit7 => "Digit7", KeyCode::Digit8 => "Digit8",
        KeyCode::Digit9 => "Digit9",
        KeyCode::F1 => "F1", KeyCode::F2 => "F2", KeyCode::F3 => "F3", KeyCode::F4 => "F4",
        KeyCode::F5 => "F5", KeyCode::F6 => "F6", KeyCode::F7 => "F7", KeyCode::F8 => "F8",
        KeyCode::F9 => "F9", KeyCode::F10 => "F10", KeyCode::F11 => "F11", KeyCode::F12 => "F12",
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
            key_binds: KEYBIND_DEFS.iter().map(|d| Some(d.default_key.to_owned())).collect(),
        }
    }
}

impl ControlSettings {
    pub fn bind_of(&self, idx: usize) -> Option<&str> {
        self.key_binds.get(idx).and_then(|v| v.as_deref())
    }

    pub fn is_default(&self, idx: usize) -> bool {
        if idx >= KEYBIND_COUNT { return true; }
        self.bind_of(idx) == Some(KEYBIND_DEFS[idx].default_key)
    }

    pub fn has_conflict(&self, idx: usize) -> bool {
        let Some(k) = self.bind_of(idx) else { return false; };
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
        self.key_binds = KEYBIND_DEFS.iter().map(|d| Some(d.default_key.to_owned())).collect();
    }

    pub fn set_bind(&mut self, idx: usize, key: Option<String>) {
        if idx < KEYBIND_COUNT {
            if self.key_binds.len() < KEYBIND_COUNT {
                self.reset_all();
            }
            self.key_binds[idx] = key;
        }
    }

    pub fn matches_keycode(&self, idx: usize, code: winit::keyboard::KeyCode) -> bool {
        let Some(bound) = self.bind_of(idx) else { return false; };
        keycode_to_bind_name(code).as_deref() == Some(bound)
    }

    pub fn is_action_pressed(&self, idx: usize, keys: &std::collections::HashSet<winit::keyboard::KeyCode>) -> bool {
        let Some(bound) = self.bind_of(idx) else { return false; };
        keys.iter().any(|&kc| keycode_to_bind_name(kc).as_deref() == Some(bound))
    }

    pub fn apply_option_click(&mut self, opt_id: u8) {
        match opt_id {
            0 => self.sneak_toggle = !self.sneak_toggle,
            1 => self.sprint_toggle = !self.sprint_toggle,
            2 => self.auto_jump = !self.auto_jump,
            3 => self.operator_items_tab = !self.operator_items_tab,
            4 => self.main_hand_left = !self.main_hand_left,
            10 => self.invert_mouse = !self.invert_mouse,
            11 => self.scroll_sensitivity = if self.scroll_sensitivity >= 200 { 50 } else { self.scroll_sensitivity + 25 },
            12 => self.discrete_scrolling = !self.discrete_scrolling,
            13 => self.touchscreen_mode = !self.touchscreen_mode,
            14 => self.raw_input = !self.raw_input,
            15 => self.allow_cursor_changes = !self.allow_cursor_changes,
            _ => {}
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClientSettings {
    pub fov_deg: f32,
    pub mouse_sens: f32,
    pub shader_pack: String,
    pub upscaler: String,
    pub ui_theme: String,
    pub language: String,
    pub bloom_enabled: bool,
    pub music_enabled: bool,
    pub backend_override: Option<String>,
    pub video: SodiumVideoSettings,
    pub audio: AudioSettings,
    pub controls: ControlSettings,
    pub servers: Vec<ServerEntry>,
}

impl Default for ClientSettings {
    fn default() -> Self {
        Self {
            fov_deg: 70.0,
            mouse_sens: 1.0,
            shader_pack: "vanilla".to_owned(),
            upscaler: "off".to_owned(),
            ui_theme: if cfg!(target_os = "android") { "bedrock".to_owned() } else { "java".to_owned() },
            language: "zh_cn".to_owned(),
            bloom_enabled: true,
            music_enabled: true,
            backend_override: None,
            video: SodiumVideoSettings::default(),
            audio: AudioSettings::default(),
            controls: ControlSettings::default(),
            servers: vec![
                ServerEntry {
                    name: "LOCAL JAVA 26.4.1".to_owned(),
                    address: "127.0.0.1:25565".to_owned(),
                    username: "RustCraftDev".to_owned(),
                    edition: rc_proto::ServerEdition::Java,
                },
                ServerEntry {
                    name: "LOCAL BEDROCK 26.71".to_owned(),
                    address: "127.0.0.1:19132".to_owned(),
                    username: "RustCraftDev".to_owned(),
                    edition: rc_proto::ServerEdition::Bedrock,
                },
                ServerEntry {
                    name: "LAN JAVA SERVER".to_owned(),
                    address: "192.168.1.2:25565".to_owned(),
                    username: "RustCraftDev".to_owned(),
                    edition: rc_proto::ServerEdition::Java,
                },
            ],
        }
    }
}

impl ClientSettings {
    pub fn config_path_from_save(save_path: &Path) -> PathBuf {
        save_path.with_file_name("rustcraft.cfg")
    }

    pub fn load(path: &Path) -> Self {
        let mut s = Self::default();
        let Ok(content) = std::fs::read_to_string(path) else {
            return s;
        };
        let mut parsed_servers = Vec::new();
        let mut explicit_shader_pack = false;

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            match k {
                "fov_deg" => {
                    if let Ok(f) = v.parse::<f32>() {
                        if f.is_finite() {
                            s.fov_deg = f.clamp(50.0, 135.0);
                        }
                    }
                }
                "mouse_sens" => {
                    if let Ok(f) = v.parse::<f32>() {
                        if f.is_finite() {
                            s.mouse_sens = f.clamp(0.2, 3.0);
                        }
                    }
                }
                "shader_pack" => {
                    if !v.is_empty() {
                        s.shader_pack = v.to_ascii_lowercase();
                        explicit_shader_pack = true;
                    }
                }
                "bsl_enabled" => {
                    if !explicit_shader_pack && (v == "false" || v == "0") {
                        s.shader_pack = "vanilla".to_owned();
                    }
                }
                "ui_theme" => {
                    if !v.is_empty() {
                        s.ui_theme = v.to_ascii_lowercase();
                    }
                }
                "language" => {
                    if !v.is_empty() {
                        s.language = v.to_ascii_lowercase();
                    }
                }
                "upscaler" => {
                    if !v.is_empty() {
                        s.upscaler = v.to_ascii_lowercase();
                    }
                }
                "bloom_enabled" => s.bloom_enabled = v == "true" || v == "1",
                "music_enabled" => s.music_enabled = v == "true" || v == "1",
                "gpu_backend" => {
                    if !v.is_empty() && !v.eq_ignore_ascii_case("auto") {
                        s.backend_override = Some(v.to_ascii_lowercase());
                    }
                }
                "server" => {
                    let parts: Vec<&str> = v.split('|').collect();
                    if parts.len() >= 2 {
                        let addr = parts[1].trim().to_owned();
                        let port = addr
                            .rsplit_once(':')
                            .and_then(|(_, p)| p.parse::<u16>().ok())
                            .unwrap_or(25565);
                        let edition = parts
                            .get(3)
                            .map(|e| rc_proto::ServerEdition::parse(e, port))
                            .unwrap_or_else(|| rc_proto::ServerEdition::from_port(port));
                        parsed_servers.push(ServerEntry {
                            name: parts[0].trim().to_owned(),
                            address: addr,
                            username: parts
                                .get(2)
                                .map(|u| u.trim().to_owned())
                                .filter(|u| !u.is_empty())
                                .unwrap_or_else(|| "RustCraftDev".to_owned()),
                            edition,
                        });
                    }
                }
                "sodium_render_distance" => if let Ok(n) = v.parse::<u8>() { s.video.render_distance = n.clamp(4, 24); }
                "sodium_brightness" => if let Ok(n) = v.parse::<u8>() { s.video.brightness = n.min(100); }
                "sodium_vsync" => s.video.vsync = v == "true" || v == "1",
                "sodium_max_fps" => if let Ok(n) = v.parse::<u16>() { s.video.max_fps = n; }
                "sodium_clouds" => if let Ok(n) = v.parse::<u8>() { s.video.clouds = n.min(2); }
                "sodium_particles" => if let Ok(n) = v.parse::<u8>() { s.video.particles = n.min(2); }
                "sodium_show_fps" => s.video.show_fps = v == "true" || v == "1",
                "sodium_show_coords" => s.video.show_coords = v == "true" || v == "1",
                "sodium_toasts" => s.video.toasts_enabled = v == "true" || v == "1",
                "sodium_sim_distance" => if let Ok(n) = v.parse::<u8>() { s.video.simulation_distance = n.clamp(4, 24); }
                "sodium_gui_scale" => if let Ok(n) = v.parse::<u8>() { s.video.gui_scale = n.min(4); }
                "sodium_fov_effects" => s.video.fov_effects = v == "true" || v == "1",
                "sodium_graphics_quality" => if let Ok(n) = v.parse::<u8>() { s.video.graphics_quality = n.min(2); }
                "sodium_weather_quality" => if let Ok(n) = v.parse::<u8>() { s.video.weather_quality = n.min(2); }
                "sodium_leaves_quality" => if let Ok(n) = v.parse::<u8>() { s.video.leaves_quality = n.min(2); }
                "sodium_smooth_lighting" => s.video.smooth_lighting = v == "true" || v == "1",
                "sodium_biome_blend" => if let Ok(n) = v.parse::<u8>() { s.video.biome_blend = n.min(7); }
                "sodium_chunk_threads" => if let Ok(n) = v.parse::<u8>() { s.video.chunk_builder_threads = n.min(8); }
                "sodium_defer_chunks" => s.video.defer_chunk_updates = v == "true" || v == "1",
                "sodium_face_culling" => s.video.use_block_face_culling = v == "true" || v == "1",
                "sodium_fog_occlusion" => s.video.use_fog_occlusion = v == "true" || v == "1",
                "sodium_entity_culling" => s.video.use_entity_culling = v == "true" || v == "1",
                "sodium_anim_visible" => s.video.animate_only_visible_textures = v == "true" || v == "1",
                "sodium_chunk_alloc" => if let Ok(n) = v.parse::<u8>() { s.video.chunk_memory_allocator = n.min(1); }
                "sodium_render_ahead" => if let Ok(n) = v.parse::<u8>() { s.video.cpu_render_ahead_limit = n.min(6); }
                "sodium_dma" => s.video.allow_direct_memory_access = v == "true" || v == "1",
                "sodium_anim_water" => s.video.anim_water = v == "true" || v == "1",
                "sodium_anim_portal" => s.video.anim_portal = v == "true" || v == "1",
                "sodium_anim_fire" => s.video.anim_fire = v == "true" || v == "1",
                "sodium_anim_foliage" => s.video.anim_foliage_wind = v == "true" || v == "1",
                "sodium_detail_sky" => s.video.detail_sky = v == "true" || v == "1",
                "sodium_detail_sun_moon" => s.video.detail_sun_moon = v == "true" || v == "1",
                "sodium_detail_stars" => s.video.detail_stars = v == "true" || v == "1",
                "sodium_detail_biome" => s.video.detail_biome_colors = v == "true" || v == "1",
                "sodium_cloud_height" => if let Ok(n) = v.parse::<u16>() { s.video.cloud_height = n.clamp(64, 320); }
                "sodium_instant_sneak" => s.video.instant_sneak = v == "true" || v == "1",
                "sodium_panorama_speed" => if let Ok(n) = v.parse::<u8>() { s.video.panorama_scroll_speed = n.min(100); }
                "sodium_cloud_distance" => if let Ok(n) = v.parse::<u8>() { s.video.cloud_distance = n.clamp(16, 128); }
                "sodium_texture_filtering" => if let Ok(n) = v.parse::<u8>() { s.video.texture_filtering = n.min(2); }
                "sodium_weather_radius" => if let Ok(n) = v.parse::<u8>() { s.video.weather_radius = n.clamp(3, 10); }
                "sodium_improved_fog" => s.video.improved_fog = v == "true" || v == "1",
                "sodium_debug_gui_scale" => if let Ok(n) = v.parse::<u8>() { s.video.debug_gui_scale = n.min(4); }
                "controls_quit_shortcuts" => s.video.quit_shortcuts = v == "true" || v == "1",
                "sodium_chunk_fade_in" => if let Ok(n) = v.parse::<u8>() { s.video.chunk_fade_in = n.min(10); }
                "sodium_show_vignette" => s.video.show_vignette = v == "true" || v == "1",
                "sodium_improved_transparency" => s.video.improved_transparency = v == "true" || v == "1",
                "access_hide_sky_flashes" => s.video.hide_sky_flashes = v == "true" || v == "1",
                "audio_music_toast" => s.video.music_toast = v == "true" || v == "1",
                "sodium_menu_blur" => if let Ok(n) = v.parse::<u8>() { s.video.menu_blur = n.min(10); }
                "access_damage_tilt" => if let Ok(n) = v.parse::<u8>() { s.video.damage_tilt = n.min(100); }
                "access_glint_speed" => if let Ok(n) = v.parse::<u8>() { s.video.glint_speed = n.min(100); }
                "access_glint_strength" => if let Ok(n) = v.parse::<u8>() { s.video.glint_strength = n.min(100); }
                "access_notification_time" => if let Ok(n) = v.parse::<u8>() { s.video.notification_time = n.clamp(5, 100); }
                "access_high_contrast" => s.video.high_contrast = v == "true" || v == "1",
                "access_text_bg_opacity" => if let Ok(n) = v.parse::<u8>() { s.video.text_bg_opacity = n.min(100); }
                "chat_delay_tenths" => if let Ok(n) = v.parse::<u8>() { s.video.chat_delay_tenths = n.min(60); }
                "name_tag_distance" => if let Ok(n) = v.parse::<u16>() { s.video.name_tag_distance = n.min(512); }
                "access_narrator_mode" => if let Ok(n) = v.parse::<u8>() { s.video.narrator_mode = n.min(3); }
                "game_difficulty" => if let Ok(n) = v.parse::<u8>() { s.video.difficulty = n.min(3); }
                "game_difficulty_locked" => s.video.difficulty_locked = v == "true" || v == "1",
                "hud_attack_indicator" => if let Ok(n) = v.parse::<u8>() { s.video.attack_indicator = n.min(2); }
                "video_reduce_fps_afk" => if let Ok(n) = v.parse::<u8>() { s.video.reduce_fps_afk = n.min(2); }
                "video_exclusive_fullscreen" => s.video.exclusive_fullscreen = v == "true" || v == "1",
                "skin_layers_mask" => if let Ok(n) = v.parse::<u8>() { s.video.skin_layers_mask = n & 0x7F; }
                "skin_main_hand_left" => s.controls.main_hand_left = v == "true" || v == "1",
                "chat_visibility" => if let Ok(n) = v.parse::<u8>() { s.video.chat_visibility = n.min(2); }
                "chat_colors" => s.video.chat_colors = v == "true" || v == "1",
                "chat_web_links" => s.video.chat_web_links = v == "true" || v == "1",
                "chat_text_opacity" => if let Ok(n) = v.parse::<u8>() { s.video.chat_text_opacity = n.min(100); }
                "chat_line_spacing" => if let Ok(n) = v.parse::<u8>() { s.video.chat_line_spacing = n.min(100); }
                "chat_command_suggestions" => s.video.command_suggestions = v == "true" || v == "1",
                "chat_reduced_debug_info" => s.video.reduced_debug_info = v == "true" || v == "1",
                "access_text_bg_everywhere" => s.video.text_bg_everywhere = v == "true" || v == "1",
                "access_distortion_effects" => if let Ok(n) = v.parse::<u8>() { s.video.distortion_effects = n.min(100); }
                "access_fov_effects" => if let Ok(n) = v.parse::<u8>() { s.video.fov_effects_scale = n.min(100); }
                "access_darkness_pulsing" => if let Ok(n) = v.parse::<u8>() { s.video.darkness_pulsing = n.min(100); }
                "access_monochrome_logo" => s.video.monochrome_logo = v == "true" || v == "1",
                "access_hide_splash_texts" => s.video.hide_splash_texts = v == "true" || v == "1",
                "access_rotate_with_minecart" => s.video.rotate_with_minecart = v == "true" || v == "1",
                "controls_operator_items_tab" => {
                    let on = v == "true" || v == "1";
                    s.video.operator_items_tab = on;
                    s.controls.operator_items_tab = on;
                }
                "sodium_rain_snow" => s.video.detail_rain_snow = v == "true" || v == "1",
                "sodium_underwater_fog" => s.video.detail_underwater_fog = v == "true" || v == "1",
                "sodium_anim_all" => s.video.anim_all = v == "true" || v == "1",
                "audio_master" => if let Ok(n) = v.parse::<u8>() { s.audio.master = n.min(100); }
                "audio_music" => if let Ok(n) = v.parse::<u8>() { s.audio.music = n.min(100); }
                "audio_records" => if let Ok(n) = v.parse::<u8>() { s.audio.records = n.min(100); }
                "audio_weather" => if let Ok(n) = v.parse::<u8>() { s.audio.weather = n.min(100); }
                "audio_blocks" => if let Ok(n) = v.parse::<u8>() { s.audio.blocks = n.min(100); }
                "audio_hostile" => if let Ok(n) = v.parse::<u8>() { s.audio.hostile = n.min(100); }
                "audio_neutral" => if let Ok(n) = v.parse::<u8>() { s.audio.neutral = n.min(100); }
                "audio_players" => if let Ok(n) = v.parse::<u8>() { s.audio.players = n.min(100); }
                "audio_ambient" => if let Ok(n) = v.parse::<u8>() { s.audio.ambient = n.min(100); }
                "audio_voice" => if let Ok(n) = v.parse::<u8>() { s.audio.voice = n.min(100); }
                "audio_ui_volume" => if let Ok(n) = v.parse::<u8>() { s.audio.ui_volume = n.min(100); }
                "audio_music_frequency" => if let Ok(n) = v.parse::<u8>() { s.audio.music_frequency = n.min(2); }
                "audio_directional_3d" => s.audio.directional_audio = v == "true" || v == "1",
                "audio_subtitles" => s.audio.show_subtitles = v == "true" || v == "1",
                "audio_device_idx" => if let Ok(n) = v.parse::<u8>() { s.audio.audio_device_idx = n % 3; }
                "ctrl_sneak_toggle" => s.controls.sneak_toggle = v == "true" || v == "1",
                "ctrl_sprint_toggle" => s.controls.sprint_toggle = v == "true" || v == "1",
                "ctrl_auto_jump" => s.controls.auto_jump = v == "true" || v == "1",
                "ctrl_operator_tab" => {
                    let on = v == "true" || v == "1";
                    s.controls.operator_items_tab = on;
                    s.video.operator_items_tab = on;
                }
                "ctrl_main_hand_left" => s.controls.main_hand_left = v == "true" || v == "1",
                "ctrl_invert_mouse" => s.controls.invert_mouse = v == "true" || v == "1",
                "ctrl_discrete_scroll" => s.controls.discrete_scrolling = v == "true" || v == "1",
                "ctrl_touchscreen" => s.controls.touchscreen_mode = v == "true" || v == "1",
                "ctrl_raw_input" => s.controls.raw_input = v == "true" || v == "1",
                "ctrl_allow_cursor" => s.controls.allow_cursor_changes = v == "true" || v == "1",
                "ctrl_scroll_sens" => if let Ok(n) = v.parse::<u8>() { s.controls.scroll_sensitivity = n.clamp(50, 200); }
                other if other.starts_with("keybind_") => {
                    let id = &other["keybind_".len()..];
                    if let Some(idx) = KEYBIND_DEFS.iter().position(|d| d.id == id) {
                        let val = if v == "NONE" || v.is_empty() { None } else { Some(v.to_owned()) };
                        s.controls.set_bind(idx, val);
                    }
                }
                _ => {}
            }
        }
        if !parsed_servers.is_empty() {
            s.servers = parsed_servers;
        }
        s
    }

    pub fn save(&self, path: &Path) {
        let mut out = String::from("# RustCraft Client Configuration\n");
        out.push_str(&format!("fov_deg={:.1}\n", self.fov_deg));
        out.push_str(&format!("mouse_sens={:.2}\n", self.mouse_sens));
        out.push_str(&format!("shader_pack={}\n", self.shader_pack));
        out.push_str(&format!("upscaler={}\n", self.upscaler));
        out.push_str(&format!("ui_theme={}\n", self.ui_theme));
        out.push_str(&format!("language={}\n", self.language));
        out.push_str(&format!("bloom_enabled={}\n", self.bloom_enabled));
        out.push_str(&format!("music_enabled={}\n", self.music_enabled));
        out.push_str(&format!(
            "gpu_backend={}\n",
            self.backend_override.as_deref().unwrap_or("auto")
        ));
        out.push_str(&format!("sodium_render_distance={}\n", self.video.render_distance));
        out.push_str(&format!("sodium_brightness={}\n", self.video.brightness));
        out.push_str(&format!("sodium_vsync={}\n", self.video.vsync));
        out.push_str(&format!("sodium_max_fps={}\n", self.video.max_fps));
        out.push_str(&format!("sodium_clouds={}\n", self.video.clouds));
        out.push_str(&format!("sodium_particles={}\n", self.video.particles));
        out.push_str(&format!("sodium_show_fps={}\n", self.video.show_fps));
        out.push_str(&format!("sodium_show_coords={}\n", self.video.show_coords));
        out.push_str(&format!("sodium_toasts={}\n", self.video.toasts_enabled));
        out.push_str(&format!("sodium_sim_distance={}\n", self.video.simulation_distance));
        out.push_str(&format!("sodium_gui_scale={}\n", self.video.gui_scale));
        out.push_str(&format!("sodium_fov_effects={}\n", self.video.fov_effects));
        out.push_str(&format!("sodium_graphics_quality={}\n", self.video.graphics_quality));
        out.push_str(&format!("sodium_weather_quality={}\n", self.video.weather_quality));
        out.push_str(&format!("sodium_leaves_quality={}\n", self.video.leaves_quality));
        out.push_str(&format!("sodium_smooth_lighting={}\n", self.video.smooth_lighting));
        out.push_str(&format!("sodium_biome_blend={}\n", self.video.biome_blend));
        out.push_str(&format!("sodium_chunk_threads={}\n", self.video.chunk_builder_threads));
        out.push_str(&format!("sodium_defer_chunks={}\n", self.video.defer_chunk_updates));
        out.push_str(&format!("sodium_face_culling={}\n", self.video.use_block_face_culling));
        out.push_str(&format!("sodium_fog_occlusion={}\n", self.video.use_fog_occlusion));
        out.push_str(&format!("sodium_entity_culling={}\n", self.video.use_entity_culling));
        out.push_str(&format!("sodium_anim_visible={}\n", self.video.animate_only_visible_textures));
        out.push_str(&format!("sodium_chunk_alloc={}\n", self.video.chunk_memory_allocator));
        out.push_str(&format!("sodium_render_ahead={}\n", self.video.cpu_render_ahead_limit));
        out.push_str(&format!("sodium_dma={}\n", self.video.allow_direct_memory_access));
        out.push_str(&format!("sodium_anim_water={}\n", self.video.anim_water));
        out.push_str(&format!("sodium_anim_portal={}\n", self.video.anim_portal));
        out.push_str(&format!("sodium_anim_fire={}\n", self.video.anim_fire));
        out.push_str(&format!("sodium_anim_foliage={}\n", self.video.anim_foliage_wind));
        out.push_str(&format!("sodium_detail_sky={}\n", self.video.detail_sky));
        out.push_str(&format!("sodium_detail_sun_moon={}\n", self.video.detail_sun_moon));
        out.push_str(&format!("sodium_detail_stars={}\n", self.video.detail_stars));
        out.push_str(&format!("sodium_detail_biome={}\n", self.video.detail_biome_colors));
        out.push_str(&format!("sodium_cloud_height={}\n", self.video.cloud_height));
        out.push_str(&format!("sodium_instant_sneak={}\n", self.video.instant_sneak));
        out.push_str(&format!("sodium_panorama_speed={}\n", self.video.panorama_scroll_speed));
        out.push_str(&format!("sodium_cloud_distance={}\n", self.video.cloud_distance));
        out.push_str(&format!("sodium_texture_filtering={}\n", self.video.texture_filtering));
        out.push_str(&format!("sodium_weather_radius={}\n", self.video.weather_radius));
        out.push_str(&format!("sodium_improved_fog={}\n", self.video.improved_fog));
        out.push_str(&format!("sodium_debug_gui_scale={}\n", self.video.debug_gui_scale));
        out.push_str(&format!("controls_quit_shortcuts={}\n", self.video.quit_shortcuts));
        out.push_str(&format!("sodium_chunk_fade_in={}\n", self.video.chunk_fade_in));
        out.push_str(&format!("sodium_show_vignette={}\n", self.video.show_vignette));
        out.push_str(&format!("sodium_improved_transparency={}\n", self.video.improved_transparency));
        out.push_str(&format!("access_hide_sky_flashes={}\n", self.video.hide_sky_flashes));
        out.push_str(&format!("audio_music_toast={}\n", self.video.music_toast));
        out.push_str(&format!("sodium_menu_blur={}\n", self.video.menu_blur));
        out.push_str(&format!("access_damage_tilt={}\n", self.video.damage_tilt));
        out.push_str(&format!("access_glint_speed={}\n", self.video.glint_speed));
        out.push_str(&format!("access_glint_strength={}\n", self.video.glint_strength));
        out.push_str(&format!("access_notification_time={}\n", self.video.notification_time));
        out.push_str(&format!("access_high_contrast={}\n", self.video.high_contrast));
        out.push_str(&format!("access_text_bg_opacity={}\n", self.video.text_bg_opacity));
        out.push_str(&format!("chat_delay_tenths={}\n", self.video.chat_delay_tenths));
        out.push_str(&format!("name_tag_distance={}\n", self.video.name_tag_distance));
        out.push_str(&format!("access_narrator_mode={}\n", self.video.narrator_mode));
        out.push_str(&format!("game_difficulty={}\n", self.video.difficulty));
        out.push_str(&format!("game_difficulty_locked={}\n", self.video.difficulty_locked));
        out.push_str(&format!("hud_attack_indicator={}\n", self.video.attack_indicator));
        out.push_str(&format!("video_reduce_fps_afk={}\n", self.video.reduce_fps_afk));
        out.push_str(&format!("video_exclusive_fullscreen={}\n", self.video.exclusive_fullscreen));
        out.push_str(&format!("skin_layers_mask={}\n", self.video.skin_layers_mask));
        out.push_str(&format!("chat_visibility={}\n", self.video.chat_visibility));
        out.push_str(&format!("chat_colors={}\n", self.video.chat_colors));
        out.push_str(&format!("chat_web_links={}\n", self.video.chat_web_links));
        out.push_str(&format!("chat_text_opacity={}\n", self.video.chat_text_opacity));
        out.push_str(&format!("chat_line_spacing={}\n", self.video.chat_line_spacing));
        out.push_str(&format!("chat_command_suggestions={}\n", self.video.command_suggestions));
        out.push_str(&format!("chat_reduced_debug_info={}\n", self.video.reduced_debug_info));
        out.push_str(&format!("access_text_bg_everywhere={}\n", self.video.text_bg_everywhere));
        out.push_str(&format!("access_distortion_effects={}\n", self.video.distortion_effects));
        out.push_str(&format!("access_fov_effects={}\n", self.video.fov_effects_scale));
        out.push_str(&format!("access_darkness_pulsing={}\n", self.video.darkness_pulsing));
        out.push_str(&format!("access_monochrome_logo={}\n", self.video.monochrome_logo));
        out.push_str(&format!("access_hide_splash_texts={}\n", self.video.hide_splash_texts));
        out.push_str(&format!("access_rotate_with_minecart={}\n", self.video.rotate_with_minecart));
        out.push_str(&format!("controls_operator_items_tab={}\n", self.video.operator_items_tab));
        out.push_str(&format!("sodium_rain_snow={}\n", self.video.detail_rain_snow));
        out.push_str(&format!("sodium_underwater_fog={}\n", self.video.detail_underwater_fog));
        out.push_str(&format!("sodium_anim_all={}\n", self.video.anim_all));
        out.push_str(&format!("audio_master={}\n", self.audio.master));
        out.push_str(&format!("audio_music={}\n", self.audio.music));
        out.push_str(&format!("audio_records={}\n", self.audio.records));
        out.push_str(&format!("audio_weather={}\n", self.audio.weather));
        out.push_str(&format!("audio_blocks={}\n", self.audio.blocks));
        out.push_str(&format!("audio_hostile={}\n", self.audio.hostile));
        out.push_str(&format!("audio_neutral={}\n", self.audio.neutral));
        out.push_str(&format!("audio_players={}\n", self.audio.players));
        out.push_str(&format!("audio_ambient={}\n", self.audio.ambient));
        out.push_str(&format!("audio_voice={}\n", self.audio.voice));
        out.push_str(&format!("audio_ui_volume={}\n", self.audio.ui_volume));
        out.push_str(&format!("audio_music_frequency={}\n", self.audio.music_frequency));
        out.push_str(&format!("audio_directional_3d={}\n", self.audio.directional_audio));
        out.push_str(&format!("audio_subtitles={}\n", self.audio.show_subtitles));
        out.push_str(&format!("audio_device_idx={}\n", self.audio.audio_device_idx));
        out.push_str(&format!("ctrl_sneak_toggle={}\n", self.controls.sneak_toggle));
        out.push_str(&format!("ctrl_sprint_toggle={}\n", self.controls.sprint_toggle));
        out.push_str(&format!("ctrl_auto_jump={}\n", self.controls.auto_jump));
        out.push_str(&format!("ctrl_operator_tab={}\n", self.controls.operator_items_tab));
        out.push_str(&format!("ctrl_main_hand_left={}\n", self.controls.main_hand_left));
        out.push_str(&format!("ctrl_invert_mouse={}\n", self.controls.invert_mouse));
        out.push_str(&format!("ctrl_discrete_scroll={}\n", self.controls.discrete_scrolling));
        out.push_str(&format!("ctrl_touchscreen={}\n", self.controls.touchscreen_mode));
        out.push_str(&format!("ctrl_raw_input={}\n", self.controls.raw_input));
        out.push_str(&format!("ctrl_allow_cursor={}\n", self.controls.allow_cursor_changes));
        out.push_str(&format!("ctrl_scroll_sens={}\n", self.controls.scroll_sensitivity));
        for (i, def) in KEYBIND_DEFS.iter().enumerate() {
            let val = self.controls.bind_of(i).unwrap_or("NONE");
            out.push_str(&format!("keybind_{}={}\n", def.id, val));
        }
        let clean = |v: &str| v.replace(['|', '\r', '\n'], "");
        for srv in &self.servers {
            out.push_str(&format!(
                "server={}|{}|{}|{}\n",
                clean(&srv.name),
                clean(&srv.address),
                clean(&srv.username),
                srv.edition.id()
            ));
        }
        let _ = std::fs::write(path, out);
    }
}
