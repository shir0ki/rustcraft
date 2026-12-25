//! Video, graphics, chat, accessibility, online, and skin layer settings.

/// R53 (v53): Strongly-typed video, chat, accessibility, online & skin layer option identifier.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum VideoOption {
    // General
    RenderDistance,
    SimulationDistance,
    Brightness,
    Vsync,
    MaxFps,
    GuiScale,
    FovEffects,
    // Quality
    GraphicsQuality,
    Clouds,
    WeatherQuality,
    LeavesQuality,
    Particles,
    SmoothLighting,
    BiomeBlend,
    MipmapLevels,
    // Performance
    ChunkBuilderThreads,
    DeferChunkUpdates,
    UseBlockFaceCulling,
    UseFogOcclusion,
    UseEntityCulling,
    AnimateOnlyVisibleTextures,
    // Advanced
    ChunkMemoryAllocator,
    CpuRenderAheadLimit,
    AllowDirectMemoryAccess,
    // Animations
    AnimAll,
    AnimWater,
    AnimPortal,
    AnimFire,
    AnimFoliageWind,
    // Details
    DetailSky,
    DetailSunMoon,
    DetailStars,
    DetailRainSnow,
    DetailUnderwaterFog,
    DetailBiomeColors,
    // Extras
    ShowFps,
    ShowCoords,
    CloudHeight,
    ToastsEnabled,
    InstantSneak,
    PanoramaScrollSpeed,
    CloudDistance,
    TextureFiltering,
    WeatherRadius,
    ImprovedFog,
    DebugGuiScale,
    ChunkFadeIn,
    HideSkyFlashes,
    MusicToast,
    MenuBlur,
    DamageTilt,
    GlintSpeed,
    GlintStrength,
    NotificationTime,
    HighContrast,
    // Chat Settings
    ChatVisibility,
    ChatColors,
    ChatWebLinks,
    ChatTextOpacity,
    TextBgOpacity,
    ChatLineSpacing,
    ChatDelay,
    CommandSuggestions,
    ReducedDebugInfo,
    TextBgEverywhere,
    // Accessibility
    NarratorMode,
    DistortionEffects,
    FovEffectsScale,
    DarknessPulsing,
    MonochromeLogo,
    HideSplashTexts,
    RotateWithMinecart,
    // Online & Difficulty
    Difficulty,
    DifficultyLocked,
    AttackIndicator,
    ReduceFpsAfk,
    ExclusiveFullscreen,
    OperatorItemsTab,
    NameTagDistance,
    // Skin Customization
    SkinCape,
    SkinJacket,
    SkinLeftSleeve,
    SkinRightSleeve,
    SkinLeftPants,
    SkinRightPants,
    SkinHat,
}

/// Video & Graphics Settings persisted in `rustcraft.cfg`.
#[derive(Clone, Debug)]
pub struct VideoSettings {
    // General
    pub render_distance: u8,     // 4..=24 chunks
    pub simulation_distance: u8, // 5..=16 chunks
    pub brightness: u8,          // 0..=100 (%)
    pub vsync: bool,
    pub max_fps: u16,  // 30..=250 capped, 260 (or 0) = unlimited
    pub gui_scale: u8, // 0 = Auto, 2, 3, 4
    pub fov_effects: bool,
    // Quality
    pub graphics_quality: u8, // 0 = Fast, 1 = Fancy, 2 = Fabulous
    pub clouds: u8,           // 0 = Off, 1 = Fast, 2 = Fancy
    pub weather_quality: u8,  // 0 = Default, 1 = Fast, 2 = Fancy
    pub leaves_quality: u8,   // 0 = Default, 1 = Fast, 2 = Fancy
    pub particles: u8,        // 0 = All, 1 = Decreased, 2 = Minimal
    pub smooth_lighting: bool,
    pub biome_blend: u8,   // 0, 3, 5, 7
    pub mipmap_levels: u8, // 0..=4
    // Performance
    pub chunk_builder_threads: u8, // 0 = Auto, 1, 2, 4, 8
    pub defer_chunk_updates: bool,
    pub use_block_face_culling: bool,
    pub use_fog_occlusion: bool,
    pub use_entity_culling: bool,
    pub animate_only_visible_textures: bool,
    // Advanced
    pub chunk_memory_allocator: u8, // 0 = Async, 1 = Swap
    pub cpu_render_ahead_limit: u8, // 0..=6
    pub allow_direct_memory_access: bool,
    // Animations
    pub anim_all: bool,
    pub anim_water: bool,
    pub anim_portal: bool,
    pub anim_fire: bool,
    pub anim_foliage_wind: bool,
    // Details
    pub detail_sky: bool,
    pub detail_sun_moon: bool,
    pub detail_stars: bool,
    pub detail_rain_snow: bool,
    pub detail_underwater_fog: bool,
    pub detail_biome_colors: bool,
    // Extras
    pub show_fps: bool,
    pub show_coords: bool,
    pub cloud_height: u16, // 128, 192, 256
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
    /// W72: Parallax Occlusion Mapping mode (`0=Off, 1=Voxel-POM, 2=Relief-POM`).
    pub pom_mode: u8,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            render_distance: 12,
            simulation_distance: 10,
            brightness: 50,
            vsync: true,
            max_fps: 260,
            gui_scale: 0,
            fov_effects: true,
            graphics_quality: 1,
            clouds: 2,
            weather_quality: 0,
            leaves_quality: 0,
            particles: 0,
            smooth_lighting: true,
            biome_blend: 5,
            mipmap_levels: 4,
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
            pom_mode: 1,
        }
    }
}

impl VideoSettings {
    /// N07 (v176): Effective FPS cap considering window focus, VSync, and `max_fps` (`30..=250`, `260`/0 = unlimited).
    /// - Unfocused window -> `Some(30)` power-saving cap
    /// - VSync enabled -> `None` (paced by GPU present mode)
    /// - `30..=250` -> `Some(max_fps)`
    /// - `>= 260` or `0` -> `None` (unlimited)
    #[inline]
    pub fn effective_fps_cap(&self, window_focused: bool) -> Option<u16> {
        if !window_focused {
            return Some(30);
        }
        if self.vsync {
            return None;
        }
        if (30..=250).contains(&self.max_fps) {
            Some(self.max_fps)
        } else {
            None
        }
    }

    /// N07 (v176): Hybrid sleep + final 1.5ms spin-loop frame pacer for sub-millisecond frame-time stability.
    pub fn pace_frame(frame_start: std::time::Instant, cap_fps: u16) {
        if cap_fps == 0 {
            return;
        }
        let target = std::time::Duration::from_secs_f64(1.0 / (cap_fps as f64));
        let spin_margin = std::time::Duration::from_micros(1500);
        loop {
            let elapsed = frame_start.elapsed();
            if elapsed >= target {
                break;
            }
            let remaining = target - elapsed;
            if remaining > spin_margin {
                std::thread::sleep(remaining - spin_margin);
            } else {
                std::hint::spin_loop();
            }
        }
    }

    /// R53 (v53): Exhaustive strongly-typed option click handler replacing magic u8 IDs.
    pub fn apply_option(&mut self, opt: VideoOption) {
        match opt {
            VideoOption::RenderDistance => {
                self.render_distance = match self.render_distance {
                    4 => 8,
                    8 => 12,
                    12 => 16,
                    16 => 20,
                    20 => 24,
                    _ => 4,
                }
            }
            VideoOption::SimulationDistance => {
                self.simulation_distance = match self.simulation_distance {
                    5 => 8,
                    8 => 10,
                    10 => 12,
                    12 => 16,
                    _ => 5,
                }
            }
            VideoOption::Brightness => {
                self.brightness = if self.brightness >= 100 {
                    0
                } else {
                    (self.brightness + 25).min(100)
                }
            }
            VideoOption::Vsync => self.vsync = !self.vsync,
            VideoOption::MaxFps => {
                self.max_fps = match self.max_fps {
                    30 => 60,
                    60 => 120,
                    120 => 144,
                    144 => 240,
                    240 => 260,
                    _ => 30,
                }
            }
            VideoOption::GuiScale => {
                self.gui_scale = match self.gui_scale {
                    0 => 2,
                    2 => 3,
                    3 => 4,
                    _ => 0,
                }
            }
            VideoOption::FovEffects => self.fov_effects = !self.fov_effects,
            VideoOption::GraphicsQuality => self.graphics_quality = (self.graphics_quality + 1) % 3,
            VideoOption::Clouds => self.clouds = (self.clouds + 1) % 3,
            VideoOption::WeatherQuality => self.weather_quality = (self.weather_quality + 1) % 3,
            VideoOption::LeavesQuality => self.leaves_quality = (self.leaves_quality + 1) % 3,
            VideoOption::Particles => self.particles = (self.particles + 1) % 3,
            VideoOption::SmoothLighting => self.smooth_lighting = !self.smooth_lighting,
            VideoOption::BiomeBlend => {
                self.biome_blend = match self.biome_blend {
                    0 => 3,
                    3 => 5,
                    5 => 7,
                    _ => 0,
                }
            }
            VideoOption::MipmapLevels => self.mipmap_levels = (self.mipmap_levels + 1) % 5,
            VideoOption::ChunkBuilderThreads => {
                self.chunk_builder_threads = match self.chunk_builder_threads {
                    0 => 1,
                    1 => 2,
                    2 => 4,
                    4 => 8,
                    _ => 0,
                }
            }
            VideoOption::DeferChunkUpdates => self.defer_chunk_updates = !self.defer_chunk_updates,
            VideoOption::UseBlockFaceCulling => {
                self.use_block_face_culling = !self.use_block_face_culling
            }
            VideoOption::UseFogOcclusion => self.use_fog_occlusion = !self.use_fog_occlusion,
            VideoOption::UseEntityCulling => self.use_entity_culling = !self.use_entity_culling,
            VideoOption::AnimateOnlyVisibleTextures => {
                self.animate_only_visible_textures = !self.animate_only_visible_textures
            }
            VideoOption::ChunkMemoryAllocator => {
                self.chunk_memory_allocator = (self.chunk_memory_allocator + 1) % 2
            }
            VideoOption::CpuRenderAheadLimit => {
                self.cpu_render_ahead_limit = (self.cpu_render_ahead_limit + 1) % 7
            }
            VideoOption::AllowDirectMemoryAccess => {
                self.allow_direct_memory_access = !self.allow_direct_memory_access
            }
            VideoOption::AnimAll => self.anim_all = !self.anim_all,
            VideoOption::AnimWater => self.anim_water = !self.anim_water,
            VideoOption::AnimPortal => self.anim_portal = !self.anim_portal,
            VideoOption::AnimFire => self.anim_fire = !self.anim_fire,
            VideoOption::AnimFoliageWind => self.anim_foliage_wind = !self.anim_foliage_wind,
            VideoOption::DetailSky => self.detail_sky = !self.detail_sky,
            VideoOption::DetailSunMoon => self.detail_sun_moon = !self.detail_sun_moon,
            VideoOption::DetailStars => self.detail_stars = !self.detail_stars,
            VideoOption::DetailRainSnow => self.detail_rain_snow = !self.detail_rain_snow,
            VideoOption::DetailUnderwaterFog => {
                self.detail_underwater_fog = !self.detail_underwater_fog
            }
            VideoOption::DetailBiomeColors => self.detail_biome_colors = !self.detail_biome_colors,
            VideoOption::ShowFps => self.show_fps = !self.show_fps,
            VideoOption::ShowCoords => self.show_coords = !self.show_coords,
            VideoOption::CloudHeight => {
                self.cloud_height = match self.cloud_height {
                    128 => 192,
                    192 => 256,
                    _ => 128,
                }
            }
            VideoOption::ToastsEnabled => self.toasts_enabled = !self.toasts_enabled,
            VideoOption::InstantSneak => self.instant_sneak = !self.instant_sneak,
            VideoOption::PanoramaScrollSpeed => {
                self.panorama_scroll_speed = match self.panorama_scroll_speed {
                    0 => 25,
                    25 => 50,
                    50 => 100,
                    _ => 0,
                }
            }
            VideoOption::CloudDistance => {
                self.cloud_distance = match self.cloud_distance {
                    32 => 64,
                    64 => 128,
                    _ => 32,
                }
            }
            VideoOption::TextureFiltering => {
                self.texture_filtering = (self.texture_filtering + 1) % 3
            }
            VideoOption::WeatherRadius => {
                self.weather_radius = match self.weather_radius {
                    3 => 5,
                    5 => 8,
                    8 => 10,
                    _ => 3,
                }
            }
            VideoOption::ImprovedFog => self.improved_fog = !self.improved_fog,
            VideoOption::DebugGuiScale => self.debug_gui_scale = (self.debug_gui_scale + 1) % 5,
            VideoOption::ChunkFadeIn => {
                self.chunk_fade_in = match self.chunk_fade_in {
                    0 => 3,
                    3 => 6,
                    6 => 10,
                    _ => 0,
                }
            }
            VideoOption::HideSkyFlashes => self.hide_sky_flashes = !self.hide_sky_flashes,
            VideoOption::MusicToast => self.music_toast = !self.music_toast,
            VideoOption::MenuBlur => {
                self.menu_blur = match self.menu_blur {
                    0 => 3,
                    3 => 5,
                    5 => 10,
                    _ => 0,
                }
            }
            VideoOption::DamageTilt => {
                self.damage_tilt = match self.damage_tilt {
                    0 => 50,
                    50 => 100,
                    _ => 0,
                }
            }
            VideoOption::GlintSpeed => {
                self.glint_speed = match self.glint_speed {
                    0 => 50,
                    50 => 100,
                    _ => 0,
                }
            }
            VideoOption::GlintStrength => {
                self.glint_strength = match self.glint_strength {
                    0 => 50,
                    50 => 75,
                    75 => 100,
                    _ => 0,
                }
            }
            VideoOption::NotificationTime => {
                self.notification_time = match self.notification_time {
                    5 => 10,
                    10 => 20,
                    20 => 50,
                    _ => 5,
                }
            }
            VideoOption::HighContrast => self.high_contrast = !self.high_contrast,
            VideoOption::TextBgOpacity => {
                self.text_bg_opacity = match self.text_bg_opacity {
                    0 => 50,
                    50 => 80,
                    80 => 100,
                    _ => 0,
                }
            }
            VideoOption::ChatDelay => {
                self.chat_delay_tenths = match self.chat_delay_tenths {
                    0 => 10,
                    10 => 30,
                    30 => 60,
                    _ => 0,
                }
            }
            VideoOption::NameTagDistance => {
                self.name_tag_distance = match self.name_tag_distance {
                    32 => 64,
                    64 => 128,
                    128 => 512,
                    _ => 32,
                }
            }
            VideoOption::NarratorMode => self.narrator_mode = (self.narrator_mode + 1) % 4,
            VideoOption::Difficulty => {
                if !self.difficulty_locked {
                    self.difficulty = (self.difficulty + 1) % 4;
                }
            }
            VideoOption::DifficultyLocked => self.difficulty_locked = !self.difficulty_locked,
            VideoOption::AttackIndicator => self.attack_indicator = (self.attack_indicator + 1) % 3,
            VideoOption::ReduceFpsAfk => self.reduce_fps_afk = (self.reduce_fps_afk + 1) % 3,
            VideoOption::ExclusiveFullscreen => {
                self.exclusive_fullscreen = !self.exclusive_fullscreen
            }
            VideoOption::SkinCape => self.skin_layers_mask ^= 1u8 << 0,
            VideoOption::SkinJacket => self.skin_layers_mask ^= 1u8 << 1,
            VideoOption::SkinLeftSleeve => self.skin_layers_mask ^= 1u8 << 2,
            VideoOption::SkinRightSleeve => self.skin_layers_mask ^= 1u8 << 3,
            VideoOption::SkinLeftPants => self.skin_layers_mask ^= 1u8 << 4,
            VideoOption::SkinRightPants => self.skin_layers_mask ^= 1u8 << 5,
            VideoOption::SkinHat => self.skin_layers_mask ^= 1u8 << 6,
            VideoOption::ChatVisibility => self.chat_visibility = (self.chat_visibility + 1) % 3,
            VideoOption::ChatColors => self.chat_colors = !self.chat_colors,
            VideoOption::ChatWebLinks => self.chat_web_links = !self.chat_web_links,
            VideoOption::ChatTextOpacity => {
                self.chat_text_opacity = match self.chat_text_opacity {
                    100 => 75,
                    75 => 50,
                    50 => 25,
                    _ => 100,
                }
            }
            VideoOption::ChatLineSpacing => {
                self.chat_line_spacing = match self.chat_line_spacing {
                    0 => 25,
                    25 => 50,
                    50 => 100,
                    _ => 0,
                }
            }
            VideoOption::CommandSuggestions => self.command_suggestions = !self.command_suggestions,
            VideoOption::ReducedDebugInfo => self.reduced_debug_info = !self.reduced_debug_info,
            VideoOption::TextBgEverywhere => self.text_bg_everywhere = !self.text_bg_everywhere,
            VideoOption::DistortionEffects => {
                self.distortion_effects = match self.distortion_effects {
                    100 => 50,
                    50 => 0,
                    _ => 100,
                }
            }
            VideoOption::FovEffectsScale => {
                self.fov_effects_scale = match self.fov_effects_scale {
                    100 => 50,
                    50 => 0,
                    _ => 100,
                }
            }
            VideoOption::DarknessPulsing => {
                self.darkness_pulsing = match self.darkness_pulsing {
                    100 => 50,
                    50 => 0,
                    _ => 100,
                }
            }
            VideoOption::MonochromeLogo => self.monochrome_logo = !self.monochrome_logo,
            VideoOption::HideSplashTexts => self.hide_splash_texts = !self.hide_splash_texts,
            VideoOption::RotateWithMinecart => {
                self.rotate_with_minecart = !self.rotate_with_minecart
            }
            VideoOption::OperatorItemsTab => self.operator_items_tab = !self.operator_items_tab,
        }
    }

    /// R52 (v52): Continuous slider drag update for video slider options (`ratio` in `0.0..=1.0`).
    pub fn apply_slider_ratio(&mut self, opt: VideoOption, ratio: f32) -> bool {
        let r = ratio.clamp(0.0, 1.0);
        match opt {
            VideoOption::RenderDistance => {
                let next = (4.0 + r * 20.0).round() as u8;
                let changed = self.render_distance != next;
                self.render_distance = next.clamp(4, 24);
                changed
            }
            VideoOption::SimulationDistance => {
                let next = (5.0 + r * 11.0).round() as u8;
                let changed = self.simulation_distance != next;
                self.simulation_distance = next.clamp(5, 16);
                changed
            }
            VideoOption::Brightness => {
                let next = (r * 100.0).round() as u8;
                let changed = self.brightness != next;
                self.brightness = next.min(100);
                changed
            }
            VideoOption::CpuRenderAheadLimit => {
                let next = (r * 6.0).round() as u8;
                let changed = self.cpu_render_ahead_limit != next;
                self.cpu_render_ahead_limit = next.min(6);
                changed
            }
            _ => false,
        }
    }

    /// Exposure multiplier derived from Brightness (`0..=100`, default 50 -> 1.0).
    #[inline]
    pub fn exposure_scale(&self) -> f32 {
        0.78 + (self.brightness as f32 / 100.0) * 0.44
    }
}
