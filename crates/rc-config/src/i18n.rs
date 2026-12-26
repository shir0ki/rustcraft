//! Multi-language (i18n) localization engine for RustCraft.
//!
//! Features:
//! - 6 built-in languages out of the box: `zh_cn` (简体中文), `zh_tw` (繁體中文),
//!   `en_us` (English), `ja_jp` (日本語), `ko_kr` (한국어), `de_de` (Deutsch)
//! - Runtime override from Vanilla Minecraft JAR / Resource Pack `assets/minecraft/lang/<lang>.json`
//! - `pack.mcmeta` parser & zero-dependency flat JSON string-map parser supporting `\uXXXX`

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

/// Supported built-in language descriptor.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct LanguageInfo {
    pub code: &'static str,
    pub native_name: &'static str,
    pub region: &'static str,
}

pub const SUPPORTED_LANGUAGES: &[LanguageInfo] = &[
    LanguageInfo {
        code: "zh_cn",
        native_name: "简体中文",
        region: "中国大陆",
    },
    LanguageInfo {
        code: "zh_hk",
        native_name: "繁體中文",
        region: "香港特別行政區",
    },
    LanguageInfo {
        code: "zh_tw",
        native_name: "繁體中文",
        region: "台灣",
    },
    LanguageInfo {
        code: "en_us",
        native_name: "English",
        region: "US",
    },
    LanguageInfo {
        code: "en_gb",
        native_name: "English",
        region: "United Kingdom",
    },
    LanguageInfo {
        code: "ja_jp",
        native_name: "日本語",
        region: "日本",
    },
    LanguageInfo {
        code: "ko_kr",
        native_name: "한국어",
        region: "대한민국",
    },
    LanguageInfo {
        code: "de_de",
        native_name: "Deutsch",
        region: "Deutschland",
    },
    LanguageInfo {
        code: "fr_fr",
        native_name: "Français",
        region: "France",
    },
    LanguageInfo {
        code: "es_es",
        native_name: "Español",
        region: "España",
    },
];

/// Filters `SUPPORTED_LANGUAGES` by a case-insensitive search query (matches code, native name, or region).
pub fn filter_languages(query: &str) -> Vec<(usize, &'static LanguageInfo)> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return SUPPORTED_LANGUAGES.iter().enumerate().collect();
    }
    SUPPORTED_LANGUAGES
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            let full = format!("{} ({})", l.native_name, l.region).to_ascii_lowercase();
            full.contains(&q) || l.code.contains(&q)
        })
        .collect()
}

/// Global active localization store so every UI screen can call `i18n::t("key")` cleanly.
static ACTIVE_I18N: OnceLock<RwLock<VanillaI18n>> = OnceLock::new();

const DEFAULT_LANG: &str = "zh_cn";

fn global_store() -> &'static RwLock<VanillaI18n> {
    ACTIVE_I18N.get_or_init(|| RwLock::new(VanillaI18n::for_language(DEFAULT_LANG)))
}

/// Translates `key` using the currently active language.
pub fn t(key: &str) -> String {
    global_store()
        .read()
        .map(|g| g.tr(key).to_owned())
        .unwrap_or_else(|_| key.to_owned())
}

/// Looks up `key` in the active language table, returning `None` when no entry exists
/// so `rc_proto::text_component::flatten_text_component` can apply component fallbacks.
pub fn try_t(key: &str) -> Option<String> {
    global_store()
        .read()
        .ok()
        .and_then(|g| g.entries.get(key).cloned())
}

/// Flattens a structured `TextComponent` into `StyledTextSpan`s using live `i18n::try_t`.
pub fn flatten_component_i18n(
    comp: &rc_proto::text_component::TextComponent,
) -> Vec<rc_proto::text_component::StyledTextSpan> {
    rc_proto::text_component::flatten_text_component(comp, &try_t)
}

/// Resolves an optional `TextComponent` (or raw legacy/JSON string) into localized `StyledTextSpan`s.
pub fn flatten_text_or_component(
    raw: &str,
    comp: Option<&rc_proto::text_component::TextComponent>,
) -> Vec<rc_proto::text_component::StyledTextSpan> {
    if let Some(c) = comp {
        let spans = flatten_component_i18n(c);
        if !spans.is_empty() {
            return spans;
        }
    }
    let parsed = rc_proto::text_component::parse_legacy_or_json_component(raw);
    flatten_component_i18n(&parsed)
}

/// Returns the active language code (e.g. `"zh_cn"`, `"en_us"`).
pub fn active_lang_code() -> String {
    global_store()
        .read()
        .map(|g| g.lang_code.clone())
        .unwrap_or_else(|_| DEFAULT_LANG.to_owned())
}

/// Returns the native display name of the active language (e.g. `"简体中文"`).
pub fn active_lang_name() -> String {
    let code = active_lang_code();
    SUPPORTED_LANGUAGES
        .iter()
        .find(|l| l.code == code)
        .map(|l| l.native_name.to_owned())
        .unwrap_or(code)
}

/// Switches the active language immediately and optionally overlays a Vanilla JAR/ResourcePack lang file.
pub fn set_language(lang_code: &str) {
    if let Ok(mut g) = global_store().write() {
        *g = VanillaI18n::for_language(lang_code);
    }
}

/// Switches the active global language AND reloads Vanilla `.jar` base translations from `assets_root`.
pub fn reload_global_vanilla_base(assets_root: &Path, lang_code: &str) -> usize {
    if let Ok(mut g) = global_store().write() {
        g.reload_vanilla_base(assets_root, lang_code)
    } else {
        0
    }
}

/// Cycles to the next built-in language and returns its code.
pub fn cycle_language() -> &'static str {
    let cur = active_lang_code();
    let idx = SUPPORTED_LANGUAGES
        .iter()
        .position(|l| l.code == cur)
        .unwrap_or(0);
    let next = SUPPORTED_LANGUAGES[(idx + 1) % SUPPORTED_LANGUAGES.len()].code;
    set_language(next);
    next
}

// Localizes common Minecraft item/block display names into the active language.

/// Recursively resolve Mojang translation-key chat strings formatted as `key (arg1, arg2)`
/// (emitted by `rc_proto::text_component::decode_text_component_lossy`) against the active `minecraft.jar`
/// language table (`zh_cn.json` / `en_us.json`), substituting `%s` and `%1$s`..`%4$s`.
pub fn localize_server_chat(raw: &str) -> String {
    fn split_top_level_args(s: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let mut depth = 0usize;
        let mut start = 0usize;
        for (i, ch) in s.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    out.push(s[start..i].trim());
                    start = i + 1;
                }
                _ => {}
            }
        }
        let tail = s[start..].trim();
        if !tail.is_empty() || !out.is_empty() {
            out.push(tail);
        }
        out
    }

    fn format_template(tmpl: &str, args: &[String]) -> String {
        let mut out = String::with_capacity(tmpl.len() + 16);
        let bytes = tmpl.as_bytes();
        let mut i = 0usize;
        let mut next_arg = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 1 < bytes.len() {
                if bytes[i + 1] == b'%' {
                    out.push('%');
                    i += 2;
                    continue;
                }
                if bytes[i + 1] == b's' {
                    if let Some(a) = args.get(next_arg) {
                        out.push_str(a);
                    }
                    next_arg += 1;
                    i += 2;
                    continue;
                }
                if i + 3 < bytes.len()
                    && (b'1'..=b'9').contains(&bytes[i + 1])
                    && bytes[i + 2] == b'$'
                    && bytes[i + 3] == b's'
                {
                    let idx = (bytes[i + 1] - b'1') as usize;
                    if let Some(a) = args.get(idx) {
                        out.push_str(a);
                    }
                    i += 4;
                    continue;
                }
            }
            let Some(ch) = tmpl[i..].chars().next() else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let (key, raw_args) = if let Some(open) = trimmed.find(" (") {
        if trimmed.ends_with(')') {
            (
                &trimmed[..open],
                Some(&trimmed[open + 2..trimmed.len() - 1]),
            )
        } else {
            (trimmed, None)
        }
    } else {
        (trimmed, None)
    };
    let looks_like_key = key.contains('.') && !key.contains(' ');
    if !looks_like_key {
        return trimmed.to_owned();
    }
    let translated = t(key);
    let args: Vec<String> = raw_args
        .map(|a| {
            split_top_level_args(a)
                .into_iter()
                .map(localize_server_chat)
                .collect()
        })
        .unwrap_or_default();
    if translated != key {
        format_template(&translated, &args)
    } else if !args.is_empty() {
        format!("{key} ({})", args.join(", "))
    } else {
        trimmed.to_owned()
    }
}

pub fn localize_item_name(en_name: &str) -> String {
    let code = active_lang_code();
    let trimmed = en_name.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let key = trimmed.to_ascii_lowercase();
    // Query the loaded Vanilla language dictionary (`zh_cn.json` / `en_us.json`, etc.) first so
    // all 1,300+ dynamic 26.4.1 blocks and items (e.g. `leaf_litter` -> `枯叶`) translate natively.
    let slug = key
        .strip_prefix("minecraft:")
        .unwrap_or(&key)
        .replace(' ', "_");
    if let Ok(g) = global_store().read() {
        let block_key = format!("block.minecraft.{slug}");
        if let Some(val) = g.entries.get(&block_key) {
            return val.clone();
        }
        let item_key = format!("item.minecraft.{slug}");
        if let Some(val) = g.entries.get(&item_key) {
            return val.clone();
        }
    }
    if code == "en_us" {
        return en_name.to_owned();
    }
    let mapped: Option<&'static str> = match code.as_str() {
        "zh_cn" => match key.as_str() {
            "diamond pickaxe" => Some("钻石镐"),
            "diamond sword" => Some("钻石剑"),
            "diamond axe" => Some("钻石斧"),
            "diamond shovel" => Some("钻石锹"),
            "iron pickaxe" => Some("铁镐"),
            "iron sword" => Some("铁剑"),
            "stone pickaxe" => Some("石镐"),
            "wooden pickaxe" => Some("木镐"),
            "oak planks" => Some("橡木木板"),
            "oak log" => Some("橡木原木"),
            "cobblestone" => Some("圆石"),
            "stone" => Some("石头"),
            "dirt" => Some("泥土"),
            "grass block" => Some("草方块"),
            "sand" => Some("沙子"),
            "glass" => Some("玻璃"),
            "crafting table" => Some("工作台"),
            "furnace" => Some("熔炉"),
            "chest" => Some("箱子"),
            "torch" => Some("火把"),
            "stick" | "sticks" => Some("木棍"),
            "coal" => Some("煤炭"),
            "iron ingot" => Some("铁锭"),
            "gold ingot" => Some("金锭"),
            "diamond" => Some("钻石"),
            "bread" => Some("面包"),
            "apple" => Some("苹果"),
            "cooked beef" | "steak" => Some("牛排"),
            "empty" | "hand" => Some("空手"),
            _ => None,
        },
        "zh_tw" => match key.as_str() {
            "diamond pickaxe" => Some("鑽石鎬"),
            "diamond sword" => Some("鑽石劍"),
            "oak planks" => Some("橡木木材"),
            "cobblestone" => Some("鵝卵石"),
            "crafting table" => Some("工作台"),
            "furnace" => Some("熔爐"),
            "torch" => Some("火把"),
            "stick" | "sticks" => Some("木棒"),
            "empty" | "hand" => Some("空手"),
            _ => None,
        },
        "ja_jp" => match key.as_str() {
            "diamond pickaxe" => Some("ダイヤモンドのツルハシ"),
            "diamond sword" => Some("ダイヤモンドの剣"),
            "oak planks" => Some("オークの板材"),
            "cobblestone" => Some("丸石"),
            "crafting table" => Some("作業台"),
            "furnace" => Some("かまど"),
            "torch" => Some("松明"),
            "stick" | "sticks" => Some("棒"),
            _ => None,
        },
        "ko_kr" => match key.as_str() {
            "diamond pickaxe" => Some("다이아몬드 곡괭이"),
            "diamond sword" => Some("다이아몬드 검"),
            "oak planks" => Some("참나무 판자"),
            "cobblestone" => Some("조약돌"),
            "crafting table" => Some("제작대"),
            "furnace" => Some("화로"),
            "torch" => Some("횃불"),
            "stick" | "sticks" => Some("막대기"),
            _ => None,
        },
        "de_de" => match key.as_str() {
            "diamond pickaxe" => Some("Diamantspitzhacke"),
            "diamond sword" => Some("Diamantschwert"),
            "oak planks" => Some("Eichenholzbretter"),
            "cobblestone" => Some("Bruchstein"),
            "crafting table" => Some("Werkbank"),
            "furnace" => Some("Ofen"),
            "torch" => Some("Fackel"),
            "stick" | "sticks" => Some("Stock"),
            _ => None,
        },
        _ => None,
    };
    mapped.unwrap_or(en_name).to_owned()
}

/// Compact 2-5 char localized label for the 4 hand-crafting quick pills in Survival Inventory.
pub fn localize_quick_recipe(recipe_name: &str) -> String {
    let lower = recipe_name.to_ascii_lowercase();
    let code = active_lang_code();
    let kind = if lower.contains("plank") {
        0
    } else if lower.contains("stick") {
        1
    } else if lower.contains("table") || lower.contains("craft") {
        2
    } else if lower.contains("torch") {
        3
    } else {
        99
    };
    match (code.as_str(), kind) {
        ("zh_cn", 0) => "木板".to_owned(),
        ("zh_cn", 1) => "木棍".to_owned(),
        ("zh_cn", 2) => "工作台".to_owned(),
        ("zh_cn", 3) => "火把".to_owned(),
        ("zh_tw", 0) => "木材".to_owned(),
        ("zh_tw", 1) => "木棒".to_owned(),
        ("zh_tw", 2) => "工作台".to_owned(),
        ("zh_tw", 3) => "火把".to_owned(),
        ("ja_jp", 0) => "板材".to_owned(),
        ("ja_jp", 1) => "棒".to_owned(),
        ("ja_jp", 2) => "作業台".to_owned(),
        ("ja_jp", 3) => "松明".to_owned(),
        ("ko_kr", 0) => "판자".to_owned(),
        ("ko_kr", 1) => "막대".to_owned(),
        ("ko_kr", 2) => "제작대".to_owned(),
        ("ko_kr", 3) => "횃불".to_owned(),
        ("de_de", 0) => "Holz".to_owned(),
        ("de_de", 1) => "Stock".to_owned(),
        ("de_de", 2) => "Bank".to_owned(),
        ("de_de", 3) => "Fackel".to_owned(),
        (_, 0) => "Planks".to_owned(),
        (_, 1) => "Sticks".to_owned(),
        (_, 2) => "Table".to_owned(),
        (_, 3) => "Torch".to_owned(),
        _ => recipe_name.chars().take(6).collect(),
    }
}

/// Overlays extra Vanilla translations from a resource pack / minecraft.jar onto the active language.
pub fn overlay_from_zip(zip_path: &Path) -> usize {
    if let Ok(mut g) = global_store().write() {
        let code = g.lang_code.clone();
        g.load_from_zip(zip_path, &code)
    } else {
        0
    }
}

/// Parsed `pack.mcmeta` summary for displaying Resource Pack metadata.
#[derive(Clone, Debug)]
pub struct PackMeta {
    pub pack_format: i32,
    pub description: String,
}

/// Active Vanilla localization table (`translation_key -> localized text`).
#[derive(Clone, Debug)]
pub struct VanillaI18n {
    pub lang_code: String,
    entries: HashMap<String, String>,
}

impl Default for VanillaI18n {
    fn default() -> Self {
        Self::for_language("en_us")
    }
}

impl VanillaI18n {
    pub fn for_language(lang_code: &str) -> Self {
        let norm = lang_code.trim().to_ascii_lowercase();
        let code = if SUPPORTED_LANGUAGES.iter().any(|l| l.code == norm) {
            norm
        } else {
            "en_us".to_owned()
        };
        let mut s = Self {
            lang_code: code.clone(),
            entries: HashMap::new(),
        };
        // Seed English fallback first so no key is ever missing
        s.seed_en_us();
        match code.as_str() {
            "zh_cn" => s.seed_zh_cn(),
            "zh_tw" | "zh_hk" => s.seed_zh_tw(),
            "ja_jp" => s.seed_ja_jp(),
            "ko_kr" => s.seed_ko_kr(),
            "de_de" => s.seed_de_de(),
            _ => {}
        }
        s
    }

    fn insert_all(&mut self, pairs: &[(&str, &str)]) {
        for &(k, v) in pairs {
            self.entries.insert(k.to_owned(), v.to_owned());
        }
    }

    fn seed_en_us(&mut self) {
        self.insert_all(&[
            ("menu.singleplayer", "Singleplayer"),
            ("menu.multiplayer", "Multiplayer"),
            ("menu.realms", "Minecraft Realms"),
            ("menu.edition_subtitle", "JAVA EDITION"),
            ("menu.copyright", "RustCraft 0.2.0-alpha.1 (GPL-3.0-only) · Not an official Minecraft product"),
            ("menu.options", "Options..."),
            ("menu.quit", "Quit Game"),
            ("menu.language", "Language..."),
            ("menu.shaders", "Shaders"),
            ("menu.mode", "Mode"),
            ("menu.ui_style", "UI Style"),
            ("menu.game", "Game Menu"),
            ("menu.returnToGame", "Back to Game"),
            ("menu.saveWorld", "Save World"),
            ("menu.returnToMenu", "Save and Quit to Title"),
            ("menu.weather", "Weather"),
            ("menu.splash", "Pure Rust + wgpu 26.4.1!"),
            ("menu.play", "Play"),
            ("menu.servers", "Servers & Realms"),
            ("menu.settings", "Settings"),
            ("menu.profile", "Player Profile"),
            ("menu.hint_f8", "F8: Switch Java/Bedrock UI"),
            ("options.title", "Options"),
            ("options.video_audio", "Video & Audio Options"),
            ("options.fov", "FOV"),
            ("options.sensitivity", "Sensitivity"),
            ("options.upscaler", "Upscaler"),
            ("options.bloom", "HDR Bloom"),
            ("options.music", "Music"),
            ("options.language.title", "Language"),
            ("options.language.note", "(Language translations may not be 100% accurate)"),
            ("options.font_settings", "Font Settings..."),
            ("options.language.search", "Search..."),
            ("container.survival_inventory", "Survival Inventory"),
            ("gui.done", "Done"),
            ("gui.back", "Back"),
            ("gui.on", "ON"),
            ("gui.off", "OFF"),
            ("gui.paused", "Paused"),
            ("gui.close_esc", "ESC to Close"),
            ("gui.all", "All"),
            ("gui.blocks", "Blocks"),
            ("gui.tools", "Tools"),
            ("gui.materials", "Materials"),
            ("gui.food", "Food"),
            ("gui.recipes", "Recipes"),
            ("container.inventory", "Inventory"),
            ("container.crafting", "Crafting"),
            ("container.furnace", "Furnace"),
            ("container.chest", "Chest"),
            ("container.hotbar", "Hotbar"),
            ("container.armor", "Armor"),
            ("gameMode.survival", "Survival"),
            ("gameMode.creative", "Creative"),
            ("weather.clear", "Clear"),
            ("weather.rain", "Rain"),
            ("weather.thunder", "Thunder"),
            ("hud.position", "Position"),
            ("hud.leaveBed", "Leave Bed (ESC)"),
            ("block.minecraft.grass_block", "Grass Block"),
            ("block.minecraft.stone", "Stone"),
            ("block.minecraft.dirt", "Dirt"),
            ("block.minecraft.cobblestone", "Cobblestone"),
            ("block.minecraft.oak_planks", "Oak Planks"),
            ("block.minecraft.oak_log", "Oak Log"),
            ("block.minecraft.crafting_table", "Crafting Table"),
            ("block.minecraft.furnace", "Furnace"),
            ("block.minecraft.chest", "Chest"),
            ("block.minecraft.torch", "Torch"),
            ("block.minecraft.diamond_ore", "Diamond Ore"),
            ("block.minecraft.obsidian", "Obsidian"),
            ("item.minecraft.diamond_pickaxe", "Diamond Pickaxe"),
            ("item.minecraft.diamond_sword", "Diamond Sword"),
            ("item.minecraft.stick", "Stick"),
            ("item.minecraft.apple", "Apple"),
            ("item.minecraft.cooked_beef", "Steak"),
            ("item.minecraft.elytra", "Elytra"),
            ("item.minecraft.totem_of_undying", "Totem of Undying"),
            // R54: Video Settings Tabs, Impact, Sources, Controls & Footer
            ("video.tab.general", "General"),
            ("video.tab.quality", "Quality"),
            ("video.tab.performance", "Performance"),
            ("video.tab.advanced", "Advanced"),
            ("video.tab.animations", "Animations"),
            ("video.tab.details", "Details"),
            ("video.tab.extras", "Extras"),
            ("video.tab.shaders", "Shaders (WGSL)"),
            ("video.impact.very_low", "Performance Impact: Very Low"),
            ("video.impact.low", "Performance Impact: Low"),
            ("video.impact.medium", "Performance Impact: Medium"),
            ("video.impact.high", "Performance Impact: High"),
            ("video.source.core", "Core Renderer"),
            ("video.source.wgpu", "RustCraft WGPU"),
            ("video.source.post", "Post-Processing"),
            ("video.source.perf", "Performance"),
            ("video.source.advanced", "Advanced Graphics"),
            ("video.source.ext", "Visual Extensions"),
            ("video.source.shader", "WGSL Shader Pipeline"),
            ("video.source.vanilla_1193", "Vanilla 1.19.3 Accessibility"),
            ("video.source.vanilla_1194", "Vanilla 1.19.4 Accessibility"),
            ("video.source.vanilla_1205", "Vanilla 1.20.5 Video"),
            ("video.source.vanilla_1216_video", "Vanilla 1.21.6 Video"),
            ("video.source.vanilla_1216_audio", "Vanilla 1.21.6 Audio"),
            ("video.source.vanilla_1219", "Vanilla 1.21.9 Accessibility"),
            ("video.source.vanilla_12111", "Vanilla 1.21.11 Video"),
            ("video.source.vanilla_264", "Vanilla 26.4 Video"),
            ("video.val.chunks", "Chunks"),
            ("video.val.blocks", "Blocks"),
            ("video.val.threads", "Threads"),
            ("video.val.frames", "Frames"),
            ("video.val.moody", "Moody"),
            ("video.val.bright", "Bright"),
            ("video.val.unlimited", "Unlimited"),
            ("video.val.auto", "Auto"),
            ("video.val.fast", "Fast"),
            ("video.val.fancy", "Fancy"),
            ("video.val.fabulous", "Fabulous"),
            ("video.val.default", "Default"),
            ("video.val.all", "All"),
            ("video.val.decreased", "Decreased"),
            ("video.val.minimal", "Minimal"),
            ("video.val.async", "Async"),
            ("video.val.swap", "Swap"),
            ("video.val.static_0", "Static (0%)"),
            ("video.val.anisotropic", "Anisotropic"),
            // Tab 0: General
            ("video.opt.render_distance", "Render Distance"),
            ("video.opt.render_distance.d1", "Controls the maximum chunk radius loaded and rendered."),
            ("video.opt.render_distance.d2", "Lowering this significantly improves FPS and reduces VRAM usage."),
            ("video.opt.simulation_distance", "Simulation Distance"),
            ("video.opt.simulation_distance.d1", "Controls the active radius for mob AI, redstone, and physics."),
            ("video.opt.simulation_distance.d2", "Lowering this noticeably reduces CPU main-thread load."),
            ("video.opt.brightness", "Brightness"),
            ("video.opt.brightness.d1", "Adjusts overall gamma and dark-area exposure."),
            ("video.opt.brightness.d2", "Applies live to both Vanilla and WGSL shader pipelines."),
            ("video.opt.vsync", "VSync"),
            ("video.opt.vsync.d1", "Synchronizes frame rate with monitor refresh to prevent tearing."),
            ("video.opt.vsync.d2", "Disable for lower input latency and uncapped benchmark FPS."),
            ("video.opt.max_fps", "Max Framerate"),
            ("video.opt.max_fps.d1", "Caps client frames per second to reduce power draw."),
            ("video.opt.max_fps.d2", "Set to Unlimited to unlock full Vulkan/WGPU throughput."),
            ("video.opt.gui_scale", "GUI Scale"),
            ("video.opt.gui_scale.d1", "Adjusts overall scaling of HUD, menus, and inventory."),
            ("video.opt.gui_scale.d2", "Auto matches the optimal scale for the window resolution."),
            ("video.opt.fov_effects", "FOV Effects"),
            ("video.opt.fov_effects.d1", "Dynamically scales field of view when sprinting, flying, or boosted."),
            ("video.opt.fov_effects.d2", "Disable to keep FOV constant and reduce motion sickness."),
            // Tab 1: Quality
            ("video.opt.graphics_quality", "Graphics Quality"),
            ("video.opt.graphics_quality.d1", "Controls default level for leaf transparency, shadows, and filtering."),
            ("video.opt.graphics_quality.d2", "Fast prioritizes FPS; Fancy and Fabulous render full detail."),
            ("video.opt.clouds", "Clouds"),
            ("video.opt.clouds.d1", "Switch between flat classic clouds, 3D clouds, or off."),
            ("video.opt.clouds.d2", "Also toggles volumetric clouds when a WGSL shader pack is active."),
            ("video.opt.weather_quality", "Weather Quality"),
            ("video.opt.weather_quality.d1", "Controls rain and snow transparency and rendering quality."),
            ("video.opt.weather_quality.d2", "Default follows Graphics Quality; Fast boosts FPS in storms."),
            ("video.opt.leaves_quality", "Leaves Quality"),
            ("video.opt.leaves_quality.d1", "Controls whether interior leaf faces render transparently."),
            ("video.opt.leaves_quality.d2", "Fast renders leaves opaque to reduce overdraw."),
            ("video.opt.particles", "Particles"),
            ("video.opt.particles.d1", "Controls density of block-break, torch, crit, and portal particles."),
            ("video.opt.particles.d2", "Minimal reduces rendering overhead during dense combat."),
            ("video.opt.smooth_lighting", "Smooth Lighting"),
            ("video.opt.smooth_lighting.d1", "Enables Vanilla 4-neighbor vertex ambient occlusion interpolation."),
            ("video.opt.smooth_lighting.d2", "Disable for classic hard-edged retro lighting."),
            ("video.opt.biome_blend", "Biome Blend"),
            ("video.opt.biome_blend.d1", "Controls color smoothing radius across biome borders."),
            ("video.opt.biome_blend.d2", "5x5 is Vanilla default with smooth transitions and minimal cost."),
            ("video.opt.mipmap_levels", "Mipmap Levels"),
            ("video.opt.mipmap_levels.d1", "Enables per-tile bleed-free 4-level mipmaps to eliminate moire."),
            ("video.opt.mipmap_levels.d2", "Preserves cutout leaf alpha coverage so distant canopies stay full."),
            ("video.opt.upscaler", "Upscaling"),
            ("video.opt.upscaler.d1", "Enables spatial/temporal upscaling for higher FPS at high res."),
            ("video.opt.upscaler.d2", "Supports Off, FSR, XeSS, and TAA anti-aliasing modes."),
            ("video.opt.bloom", "Bloom Post-Processing"),
            ("video.opt.bloom.d1", "Adds soft glow around glowstone, torches, sun, and portals."),
            ("video.opt.bloom.d2", "Applies live in the post-processing pipeline."),
            // Tab 2: Performance
            ("video.opt.chunk_threads", "Chunk Builder Threads"),
            ("video.opt.chunk_threads.d1", "Sets background Rayon worker threads for parallel meshing."),
            ("video.opt.chunk_threads.d2", "Auto dynamically scales to your CPU core count."),
            ("video.opt.defer_chunk_updates", "Defer Chunk Updates"),
            ("video.opt.defer_chunk_updates.d1", "Prevents single-frame stalls during large chunk rebuilds."),
            ("video.opt.defer_chunk_updates.d2", "Recommended ON for smooth 1% Low framerates."),
            ("video.opt.block_face_culling", "Block Face Culling"),
            ("video.opt.block_face_culling.d1", "Only generates block faces exposed to air or camera."),
            ("video.opt.block_face_culling.d2", "Cuts redundant vertices and VRAM bandwidth by over 70%."),
            ("video.opt.fog_occlusion", "Fog Occlusion Culling"),
            ("video.opt.fog_occlusion.d1", "Skips drawing distant chunks completely hidden by dense fog."),
            ("video.opt.fog_occlusion.d2", "Especially effective in Nether and End fog."),
            ("video.opt.entity_culling", "Entity Frustum Culling"),
            ("video.opt.entity_culling.d1", "Skips rendering mobs and drops outside the camera frustum."),
            ("video.opt.entity_culling.d2", "Reduces draw calls in crowded mob farms and hubs."),
            ("video.opt.animate_visible_only", "Animate Only Visible"),
            ("video.opt.animate_visible_only.d1", "Only uploads animated water/portal frames visible in frustum."),
            ("video.opt.animate_visible_only.d2", "Cuts per-frame atlas upload overhead on integrated GPUs."),
            // Tab 3: Advanced
            ("video.opt.chunk_allocator", "Chunk Memory Allocator"),
            ("video.opt.chunk_allocator.d1", "Chooses Async streaming or Swap buffer strategy for chunk VBOs."),
            ("video.opt.chunk_allocator.d2", "Async performs best on modern Vulkan/Metal drivers."),
            ("video.opt.cpu_render_ahead", "CPU Render-Ahead Limit"),
            ("video.opt.cpu_render_ahead.d1", "Limits max frames CPU queues ahead of the GPU."),
            ("video.opt.cpu_render_ahead.d2", "Lower reduces input latency; higher smooths frame pacing."),
            ("video.opt.direct_memory", "Allow Direct Memory Access"),
            ("video.opt.direct_memory.d1", "Enables zero-copy 16-byte high-precision PackedVertex + GPU Arena indirect batching."),
            ("video.opt.direct_memory.d2", "Halves chunk vertex VRAM vs 32B unpacked format & cuts draw calls; recommended ON."),
            // Tab 4: Animations
            ("video.opt.anim_all", "All Animations (Master)"),
            ("video.opt.anim_all.d1", "Master switch for all animated block textures and effects."),
            ("video.opt.anim_all.d2", "Disable to keep water, portals, and foliage static."),
            ("video.opt.anim_water", "Water Animation"),
            ("video.opt.anim_water.d1", "Controls 2-tick pixel-stepped water flow animation."),
            ("video.opt.anim_water.d2", "Disable for a calm static water surface."),
            ("video.opt.anim_portal", "Portal Animation"),
            ("video.opt.anim_portal.d1", "Controls 20Hz swirling Nether portal texture animation."),
            ("video.opt.anim_portal.d2", "Disable for a static portal texture."),
            ("video.opt.anim_fire", "Fire & Lava Animation"),
            ("video.opt.anim_fire.d1", "Controls torch flames, lit furnaces, and lava particles."),
            ("video.opt.anim_fire.d2", "Useful for tuning performance in caves or the Nether."),
            ("video.opt.anim_foliage_wind", "Foliage Wind Sway"),
            ("video.opt.anim_foliage_wind.d1", "Adds gentle wind sway to leaves and grass in shader mode."),
            ("video.opt.anim_foliage_wind.d2", "Disable to keep foliage completely still like Vanilla."),
            // Tab 5: Details
            ("video.opt.detail_sky", "Sky Rendering"),
            ("video.opt.detail_sky.d1", "Toggles atmospheric sky gradients, sunrise/sunset, and End sky."),
            ("video.opt.detail_sky.d2", "Disable to render solid fog color and save fragment cost."),
            ("video.opt.detail_sun_moon", "Sun & Moon"),
            ("video.opt.detail_sun_moon.d1", "Toggles the classic square sun and 8-phase moon."),
            ("video.opt.detail_sun_moon.d2", "Disable to hide celestial bodies while keeping day/night light."),
            ("video.opt.detail_stars", "Night Stars"),
            ("video.opt.detail_stars.d1", "Toggles twinkling stars in the night sky."),
            ("video.opt.detail_stars.d2", "Synced with day/night cycle with negligible GPU cost."),
            ("video.opt.detail_rain_snow", "Rain & Snow FX"),
            ("video.opt.detail_rain_snow.d1", "Controls precipitation particles (respecting heightmap shelter)."),
            ("video.opt.detail_rain_snow.d2", "Disable for clear visibility during storms."),
            ("video.opt.detail_underwater_fog", "Underwater Fog"),
            ("video.opt.detail_underwater_fog.d1", "Controls blue water scattering and visibility falloff."),
            ("video.opt.detail_underwater_fog.d2", "Disable for crystal-clear underwater building visibility."),
            ("video.opt.detail_biome_colors", "Biome Coloring"),
            ("video.opt.detail_biome_colors.d1", "Controls biome tinting for grass, foliage, and water."),
            ("video.opt.detail_biome_colors.d2", "Enable for authentic plains, forest, and swamp palettes."),
            // Tab 6: Extras
            ("video.opt.show_fps", "Show FPS Overlay"),
            ("video.opt.show_fps.d1", "Displays a minimal live FPS counter in the top-left corner."),
            ("video.opt.show_fps.d2", "Monitor performance without opening the F3 debug screen."),
            ("video.opt.show_coords", "Show Coordinates"),
            ("video.opt.show_coords.d1", "Displays live X / Y / Z coordinates in the top-left pill."),
            ("video.opt.show_coords.d2", "Great for navigation without cluttering center screen."),
            ("video.opt.cloud_height", "Cloud Height"),
            ("video.opt.cloud_height.d1", "Customizes the world Y altitude where clouds float."),
            ("video.opt.cloud_height.d2", "Prevents clouds from clipping through tall builds."),
            ("video.opt.toasts", "System Toasts"),
            ("video.opt.toasts.d1", "Controls top-right world, save, and system toast popups."),
            ("video.opt.toasts.d2", "Disable for a distraction-free HUD."),
            ("video.opt.instant_sneak", "Instant Sneak Camera"),
            ("video.opt.instant_sneak.d1", "Removes camera eye-height smoothing when pressing Sneak."),
            ("video.opt.instant_sneak.d2", "Preferred for bridging, speedrunning, and PvP."),
            ("video.opt.panorama_speed", "Panorama Scroll Speed"),
            ("video.opt.panorama_speed.d1", "Controls title and menu panorama rotation speed (1.19.3)."),
            ("video.opt.panorama_speed.d2", "Set to 0% for a static backdrop to reduce motion sickness."),
            ("video.opt.cloud_distance", "Cloud Render Distance"),
            ("video.opt.cloud_distance.d1", "Controls maximum visible chunk distance for 3D clouds (1.21.6)."),
            ("video.opt.cloud_distance.d2", "Higher widens the skyline; lower saves fragment shading."),
            ("video.opt.texture_filtering", "Texture Filtering"),
            ("video.opt.texture_filtering.d1", "Switches distant block texture sampling filter (1.21.11)."),
            ("video.opt.texture_filtering.d2", "Anisotropic eliminates oblique moire on grass and stone."),
            ("video.opt.weather_radius", "Weather Effect Radius"),
            ("video.opt.weather_radius.d1", "Sets radius around player where rain/snow spawns (1.21.11)."),
            ("video.opt.weather_radius.d2", "Smaller radius reduces clutter and boosts FPS in storms."),
            ("video.opt.improved_fog", "Improved Fog (26.4)"),
            ("video.opt.improved_fog.d1", "Blends sky smoothly into distant terrain fog (26.4 Vanilla)."),
            ("video.opt.improved_fog.d2", "Enables sky occluder smoothing below the horizon."),
            ("video.opt.menu_blur", "Menu Background Blur"),
            ("video.opt.menu_blur.d1", "Controls Gaussian blur strength behind pause/option menus (1.20.5)."),
            ("video.opt.menu_blur.d2", "Set to 0 to keep the background sharp."),
            ("video.opt.chunk_fade_in", "Chunk Fade-In"),
            ("video.opt.chunk_fade_in.d1", "Smoothly fades in newly loaded chunks to avoid pop-in (1.21.11)."),
            ("video.opt.chunk_fade_in.d2", "Set to 0.0s for instant chunk appearance."),
            ("video.opt.damage_tilt", "Damage Tilt"),
            ("video.opt.damage_tilt.d1", "Scales first-person camera tilt when taking damage (1.19.4)."),
            ("video.opt.damage_tilt.d2", "Set to 0% to completely disable damage camera shake."),
            ("video.opt.hide_sky_flashes", "Hide Sky Flashes"),
            ("video.opt.hide_sky_flashes.d1", "Disables End sky flash world illumination spikes (1.21.9)."),
            ("video.opt.hide_sky_flashes.d2", "Keeps sky flash visuals and thunder audio intact."),
            ("video.opt.music_toast", "Music Now-Playing Toast"),
            ("video.opt.music_toast.d1", "Shows current track popup and pause-menu label (1.21.6)."),
            ("video.opt.music_toast.d2", "Lets you see the active background soundtrack at a glance."),
            ("video.opt.high_contrast", "High Contrast UI"),
            ("video.opt.high_contrast.d1", "Enhances button borders and focus highlights (1.19.4)."),
            ("video.opt.high_contrast.d2", "Improves menu legibility for low vision or bright screens."),
            // Tab 7 & Right Card & Footer
            ("video.shader.header", "Native WGSL Shader Pipeline"),
            ("video.shader.enabled", "Shaders: Enabled (K)"),
            ("video.shader.disabled", "Shaders: Disabled (K)"),
            ("video.shader.active", "ACTIVE"),
            ("video.shader.hover.d1", "Click to immediately hot-swap this WGSL shader preset."),
            ("video.shader.hover.d2", "Supports external .zip and directory packs in shaderpacks/."),
            ("video.shader.options_title", "Shader Options"),
            ("video.shader.vanilla_mode", "Pure Vanilla Mode (VANILLA 26.4.1)"),
            ("video.shader.vanilla.d1", "100% faithful to official lighting tables and color accuracy."),
            ("video.shader.vanilla.d2", "Zero shadow pass, post-processing, or auto-exposure overhead."),
            ("video.shader.vanilla.d3", "Select any shader preset on the left to unlock live tuning."),
            ("video.shader.reset", "Reset Shader Options"),
            ("video.shader.open_folder", "Open shaderpacks/"),
            ("video.card.default_title", "RustCraft Render Engine"),
            ("video.card.default_d1", "Hover any video option on the left for detailed info."),
            ("video.card.default_d2", "Drag sliders or click toggles to apply and save live."),
            ("video.card.default_source", "RustCraft WGPU Engine"),
            ("video.card.current_shader", "Active Shader"),
            ("video.card.live_fps", "Live FPS"),
            ("video.card.view_dist", "View"),
            ("video.footer.engine", "RustCraft WGPU Render Engine"),
            ("video.footer.reset", "Reset Defaults"),
            ("video.footer.apply", "Apply"),
            // R54: Vanilla Submenus
            ("submenu.skin.title", "Skin Customization"),
            ("submenu.skin.cape", "Cape"),
            ("submenu.skin.jacket", "Jacket"),
            ("submenu.skin.left_sleeve", "Left Sleeve"),
            ("submenu.skin.right_sleeve", "Right Sleeve"),
            ("submenu.skin.left_pants", "Left Pants Leg"),
            ("submenu.skin.right_pants", "Right Pants Leg"),
            ("submenu.skin.hat", "Hat"),
            ("submenu.skin.main_hand", "Main Hand"),
            ("submenu.skin.hand_left", "Left"),
            ("submenu.skin.hand_right", "Right"),
            ("submenu.chat.title", "Chat Settings"),
            ("submenu.chat.vis", "Chat"),
            ("submenu.chat.vis.shown", "Shown"),
            ("submenu.chat.vis.commands", "Commands Only"),
            ("submenu.chat.vis.hidden", "Hidden"),
            ("submenu.chat.colors", "Colors"),
            ("submenu.chat.links", "Web Links"),
            ("submenu.chat.opacity", "Chat Text Opacity"),
            ("submenu.chat.bg_opacity", "Text Background Opacity"),
            ("submenu.chat.line_spacing", "Line Spacing"),
            ("submenu.chat.delay", "Chat Delay"),
            ("submenu.chat.suggestions", "Command Suggestions"),
            ("submenu.chat.reduced_debug", "Reduced Debug Info"),
            ("submenu.chat.bg_scope", "Text Background"),
            ("submenu.chat.bg_everywhere", "Everywhere"),
            ("submenu.chat.bg_chat_only", "Chat Only"),
            ("submenu.access.title", "Accessibility Settings"),
            ("submenu.access.narrator", "Narrator"),
            ("submenu.access.narrator.all", "All"),
            ("submenu.access.narrator.chat", "Chat"),
            ("submenu.access.narrator.system", "System"),
            ("submenu.access.notify_time", "Notification Time"),
            ("submenu.access.distortion", "Distortion Effects"),
            ("submenu.access.fov_scale", "FOV Effects"),
            ("submenu.access.darkness", "Darkness Pulsing"),
            ("submenu.access.glint_speed", "Glint Speed"),
            ("submenu.access.glint_strength", "Glint Strength"),
            ("submenu.access.mono_logo", "Monochrome Logo"),
            ("submenu.access.hide_splash", "Hide Splash Texts"),
            ("submenu.access.minecart_rot", "Rotate with Minecart"),
            ("submenu.rp.title", "Select Resource Packs (26.4.1)"),
            ("submenu.rp.subtitle", "Place .zip or folders in resourcepacks/ · Top pack has highest priority"),
            ("submenu.rp.available", "Available"),
            ("submenu.rp.selected", "Selected (High -> Low)"),
            ("submenu.rp.empty", "No more available packs in resourcepacks/"),
            ("submenu.rp.incompatible", "Incompatible"),
            ("submenu.rp.enabled_desc", "Enabled resource pack"),
            ("submenu.rp.default_desc", "Official default textures, models, fonts & language baseline"),
            ("submenu.online.title", "Online, Difficulty & Telemetry"),
            ("submenu.online.difficulty", "Difficulty"),
            ("submenu.online.diff.peaceful", "Peaceful"),
            ("submenu.online.diff.easy", "Easy"),
            ("submenu.online.diff.normal", "Normal"),
            ("submenu.online.diff.hard", "Hard"),
            ("submenu.online.diff_lock", "Difficulty Lock"),
            ("submenu.online.locked", "Locked"),
            ("submenu.online.unlocked", "Unlocked"),
            ("submenu.online.attack_ind", "Attack Indicator"),
            ("submenu.online.atk.crosshair", "Crosshair"),
            ("submenu.online.atk.hotbar", "Hotbar"),
            ("submenu.online.afk_fps", "Reduce FPS When"),
            ("submenu.online.afk.minimized", "Minimized"),
            ("submenu.online.afk.afk", "AFK"),
            ("submenu.online.excl_fs", "Exclusive Fullscreen"),
            ("submenu.online.op_tab", "Operator Items Tab"),
            ("submenu.online.nametag_dist", "Name Tag Distance"),
            ("submenu.online.telemetry", "Telemetry: Local Diagnostics Only (Offline)"),
            ("submenu.credits.title", "Credits & Attribution"),
            ("submenu.credits.license", "License: GNU GPL v3.0 (GPL-3.0-only)"),
            ("submenu.credits.assets", "Official assets loaded dynamically from local game directory"),
            ("submenu.lan.title", "Open to LAN"),
            ("submenu.lan.port_auto", "LAN Port: Auto"),
            ("submenu.lan.port_fixed", "LAN Port"),
            ("submenu.lan.active", "LAN Active (Port"),
            ("submenu.lan.rebroadcast", ") - Rebroadcast"),
            ("submenu.lan.start", "Start LAN World"),
            ("submenu.lan.gamemode", "Game Mode"),
            ("submenu.lan.cheats", "Allow Commands"),
            ("submenu.realms.logged_in", "Signed in"),
            ("submenu.realms.offline", "Offline session (Realms unauthenticated)"),
            ("submenu.realms.device_hint", "Open in browser and enter code (Ctrl/Cmd+C to copy)"),
            ("submenu.realms.empty", "No Realms available. Sign in with Microsoft and refresh."),
            ("submenu.realms.login", "Sign in with Microsoft"),
            ("submenu.realms.refresh", "Refresh Realms"),
        ]);
    }

    fn seed_zh_cn(&mut self) {
        self.insert_all(&[
            ("menu.singleplayer", "单人游戏"),
            ("menu.multiplayer", "多人游戏"),
            ("menu.realms", "Minecraft Realms"),
            ("menu.edition_subtitle", "JAVA EDITION"),
            (
                "menu.copyright",
                "RustCraft 0.2.0-alpha.1 (GPL-3.0-only) · 非 Minecraft 官方产品",
            ),
            ("menu.options", "选项..."),
            ("menu.quit", "退出游戏"),
            ("menu.language", "语言..."),
            ("menu.shaders", "光影"),
            ("menu.mode", "模式"),
            ("menu.ui_style", "界面风格"),
            ("menu.game", "游戏菜单"),
            ("menu.returnToGame", "回到游戏"),
            ("menu.saveWorld", "保存世界"),
            ("menu.returnToMenu", "保存并退回到标题屏幕"),
            ("menu.weather", "天气"),
            ("menu.splash", "纯 Rust + wgpu 26.4.1！"),
            ("menu.play", "开始游戏"),
            ("menu.servers", "服务器与领域"),
            ("menu.settings", "设置"),
            ("menu.profile", "玩家档案"),
            ("menu.hint_f8", "F8：切换 Java / 基岩版界面"),
            ("options.title", "选项"),
            ("options.video_audio", "视频与音频选项"),
            ("options.fov", "视场角"),
            ("options.sensitivity", "鼠标灵敏度"),
            ("options.upscaler", "超分辨率"),
            ("options.bloom", "HDR 泛光"),
            ("options.music", "音乐"),
            ("options.language.title", "语言"),
            ("options.language.note", "（语言翻译不一定100%准确）"),
            ("options.font_settings", "字体设置..."),
            ("options.language.search", "搜索..."),
            ("container.survival_inventory", "生存物品栏"),
            ("gui.done", "完成"),
            ("gui.back", "返回"),
            ("gui.on", "开"),
            ("gui.off", "关"),
            ("gui.paused", "已暂停"),
            ("gui.close_esc", "按 ESC 关闭"),
            ("gui.all", "全部"),
            ("gui.blocks", "方块"),
            ("gui.tools", "工具"),
            ("gui.materials", "材料"),
            ("gui.food", "食物"),
            ("gui.recipes", "配方书"),
            ("container.inventory", "物品栏"),
            ("container.crafting", "合成"),
            ("container.furnace", "熔炉"),
            ("container.chest", "箱子"),
            ("container.hotbar", "快捷栏"),
            ("container.armor", "护甲"),
            ("gameMode.survival", "生存"),
            ("gameMode.creative", "创造"),
            ("weather.clear", "晴朗"),
            ("weather.rain", "降雨"),
            ("weather.thunder", "雷暴"),
            ("hud.position", "位置"),
            ("hud.leaveBed", "起床 (ESC)"),
            ("block.minecraft.grass_block", "草方块"),
            ("block.minecraft.stone", "石头"),
            ("block.minecraft.dirt", "泥土"),
            ("block.minecraft.cobblestone", "圆石"),
            ("block.minecraft.oak_planks", "橡木木板"),
            ("block.minecraft.oak_log", "橡木原木"),
            ("block.minecraft.crafting_table", "工作台"),
            ("block.minecraft.furnace", "熔炉"),
            ("block.minecraft.chest", "箱子"),
            ("block.minecraft.torch", "火把"),
            ("block.minecraft.diamond_ore", "钻石矿石"),
            ("block.minecraft.obsidian", "黑曜石"),
            ("item.minecraft.diamond_pickaxe", "钻石镐"),
            ("item.minecraft.diamond_sword", "钻石剑"),
            ("item.minecraft.stick", "木棍"),
            ("item.minecraft.apple", "苹果"),
            ("item.minecraft.cooked_beef", "牛排"),
            ("item.minecraft.elytra", "鞘翅"),
            ("item.minecraft.totem_of_undying", "不死图腾"),
            // R54: Video Settings Tabs, Impact, Sources, Controls & Footer
            ("video.tab.general", "常规"),
            ("video.tab.quality", "画质"),
            ("video.tab.performance", "性能"),
            ("video.tab.advanced", "高级"),
            ("video.tab.animations", "动画"),
            ("video.tab.details", "细节"),
            ("video.tab.extras", "额外"),
            ("video.tab.shaders", "光影包 (WGSL)"),
            ("video.impact.very_low", "性能影响: 极低"),
            ("video.impact.low", "性能影响: 低"),
            ("video.impact.medium", "性能影响: 中"),
            ("video.impact.high", "性能影响: 高"),
            ("video.source.core", "基础渲染"),
            ("video.source.wgpu", "RustCraft WGPU"),
            ("video.source.post", "后处理管线"),
            ("video.source.perf", "性能优化"),
            ("video.source.advanced", "高级图形"),
            ("video.source.ext", "画面扩展"),
            ("video.source.shader", "WGSL 光影管线"),
            ("video.source.vanilla_1193", "Vanilla 1.19.3 辅助功能"),
            ("video.source.vanilla_1194", "Vanilla 1.19.4 辅助功能"),
            ("video.source.vanilla_1205", "Vanilla 1.20.5 视频设置"),
            ("video.source.vanilla_1216_video", "Vanilla 1.21.6 视频设置"),
            ("video.source.vanilla_1216_audio", "Vanilla 1.21.6 音频设置"),
            ("video.source.vanilla_1219", "Vanilla 1.21.9 辅助功能"),
            ("video.source.vanilla_12111", "Vanilla 1.21.11 视频设置"),
            ("video.source.vanilla_264", "Vanilla 26.4 视频设置"),
            ("video.val.chunks", "区块"),
            ("video.val.blocks", "格"),
            ("video.val.threads", "线程"),
            ("video.val.frames", "帧"),
            ("video.val.moody", "阴暗"),
            ("video.val.bright", "明亮"),
            ("video.val.unlimited", "无限制"),
            ("video.val.auto", "自动"),
            ("video.val.fast", "流畅"),
            ("video.val.fancy", "华丽"),
            ("video.val.fabulous", "极佳"),
            ("video.val.default", "默认"),
            ("video.val.all", "全部"),
            ("video.val.decreased", "少量"),
            ("video.val.minimal", "最少"),
            ("video.val.async", "异步 (Async)"),
            ("video.val.swap", "交换 (Swap)"),
            ("video.val.static_0", "静止 (0%)"),
            ("video.val.anisotropic", "各向异性"),
            // Tab 0: General
            ("video.opt.render_distance", "渲染距离"),
            (
                "video.opt.render_distance.d1",
                "控制世界加载与渲染的最远区块半径。",
            ),
            (
                "video.opt.render_distance.d2",
                "降低该值可大幅提升帧率并减少显存占用。",
            ),
            ("video.opt.simulation_distance", "模拟距离"),
            (
                "video.opt.simulation_distance.d1",
                "控制生物 AI、红石与物理更新的活动范围。",
            ),
            (
                "video.opt.simulation_distance.d2",
                "适当降低可明显缓解 CPU 主线程压力。",
            ),
            ("video.opt.brightness", "亮度"),
            (
                "video.opt.brightness.d1",
                "调整画面整体伽马与暗部曝光亮度。",
            ),
            (
                "video.opt.brightness.d2",
                "实时作用于原版与 WGSL 光影渲染管线。",
            ),
            ("video.opt.vsync", "垂直同步 (VSync)"),
            (
                "video.opt.vsync.d1",
                "将渲染帧率同步至显示器刷新率，消除撕裂。",
            ),
            (
                "video.opt.vsync.d2",
                "关闭可获得更低输入延迟与最高基准帧率。",
            ),
            ("video.opt.max_fps", "最大帧率"),
            (
                "video.opt.max_fps.d1",
                "限制客户端每秒最大渲染帧数以降低功耗。",
            ),
            (
                "video.opt.max_fps.d2",
                "设为无限制可释放 Vulkan/WGPU 全部性能。",
            ),
            ("video.opt.gui_scale", "界面尺寸"),
            (
                "video.opt.gui_scale.d1",
                "调整 HUD、菜单与物品栏的整体缩放比例。",
            ),
            (
                "video.opt.gui_scale.d2",
                "自动模式会根据窗口分辨率匹配最佳比例。",
            ),
            ("video.opt.fov_effects", "视野动态效果"),
            (
                "video.opt.fov_effects.d1",
                "疾跑、飞行或药水加速时动态缩放视场角。",
            ),
            (
                "video.opt.fov_effects.d2",
                "关闭可保持镜头视野恒定，减少晕动感。",
            ),
            // Tab 1: Quality
            ("video.opt.graphics_quality", "图像品质"),
            (
                "video.opt.graphics_quality.d1",
                "控制透明树叶、阴影与材质过滤的默认等级。",
            ),
            (
                "video.opt.graphics_quality.d2",
                "流畅优先帧率，华丽与极佳呈现完整光影细节。",
            ),
            ("video.opt.clouds", "云层"),
            (
                "video.opt.clouds.d1",
                "切换原版经典平铺云层、立体云或关闭云层。",
            ),
            ("video.opt.clouds.d2", "在光影模式下同时控制体积云开关。"),
            ("video.opt.weather_quality", "天气画质"),
            (
                "video.opt.weather_quality.d1",
                "控制雨雪粒子的透明度与渲染品质。",
            ),
            (
                "video.opt.weather_quality.d2",
                "默认跟随图像品质，快速可提升雨天帧率。",
            ),
            ("video.opt.leaves_quality", "树叶画质"),
            (
                "video.opt.leaves_quality.d1",
                "控制树叶内部是否透明镂空渲染。",
            ),
            (
                "video.opt.leaves_quality.d2",
                "快速将树叶渲染为不透明方块以降低透绘。",
            ),
            ("video.opt.particles", "粒子效果"),
            (
                "video.opt.particles.d1",
                "控制破坏方块、火把、暴击与传送门粒子密度。",
            ),
            (
                "video.opt.particles.d2",
                "设为最少可显著减轻密集战斗时的渲染开销。",
            ),
            ("video.opt.smooth_lighting", "平滑光照"),
            (
                "video.opt.smooth_lighting.d1",
                "启用原版 4 邻域顶点环境光遮蔽 (AO) 插值。",
            ),
            (
                "video.opt.smooth_lighting.d2",
                "关闭后方块将采用经典硬边光照，风格复古。",
            ),
            ("video.opt.biome_blend", "生物群系过渡"),
            (
                "video.opt.biome_blend.d1",
                "控制草地、树叶与水体跨群系的色彩平滑半径。",
            ),
            (
                "video.opt.biome_blend.d2",
                "5x5 为原版默认，过渡自然且几乎无额外开销。",
            ),
            ("video.opt.mipmap_levels", "Mipmap 级别"),
            (
                "video.opt.mipmap_levels.d1",
                "启用逐瓦片防串色 4 级 Mipmap 金字塔，消除远景摩尔纹。",
            ),
            (
                "video.opt.mipmap_levels.d2",
                "内置 Cutout 树叶 Alpha 覆盖率保持，远景树冠不消失。",
            ),
            ("video.opt.upscaler", "超分辨率缩放"),
            (
                "video.opt.upscaler.d1",
                "启用空间/时域超分以在更高分辨率下保持高帧率。",
            ),
            (
                "video.opt.upscaler.d2",
                "支持关闭、FSR、XeSS 与 TAA 抗锯齿模式。",
            ),
            ("video.opt.bloom", "泛光后处理 (Bloom)"),
            (
                "video.opt.bloom.d1",
                "为萤石、火把、太阳与下界传送门添加柔和光晕。",
            ),
            ("video.opt.bloom.d2", "实时作用于后期合成管线，可随时切换。"),
            // Tab 2: Performance
            ("video.opt.chunk_threads", "区块构建线程"),
            (
                "video.opt.chunk_threads.d1",
                "指定 Rayon 并行网格构建使用的后台工作线程数。",
            ),
            (
                "video.opt.chunk_threads.d2",
                "自动模式会按 CPU 核心数动态分配最佳并发。",
            ),
            ("video.opt.defer_chunk_updates", "延迟区块更新"),
            (
                "video.opt.defer_chunk_updates.d1",
                "避免单帧内同步等待大面积区块重建，消除卡顿。",
            ),
            (
                "video.opt.defer_chunk_updates.d2",
                "强烈建议保持开启以维持稳定 1% Low 帧率。",
            ),
            ("video.opt.block_face_culling", "方块面剔除"),
            (
                "video.opt.block_face_culling.d1",
                "仅生成朝向镜头或暴露于空气中的方块几何面。",
            ),
            (
                "video.opt.block_face_culling.d2",
                "可减少 70% 以上冗余顶点与显存带宽消耗。",
            ),
            ("video.opt.fog_occlusion", "雾效遮挡剔除"),
            (
                "video.opt.fog_occlusion.d1",
                "跳过完全被远景浓雾遮挡的远距离区块绘制。",
            ),
            (
                "video.opt.fog_occlusion.d2",
                "在下界与末地浓雾场景中收益尤为显著。",
            ),
            ("video.opt.entity_culling", "实体视锥剔除"),
            (
                "video.opt.entity_culling.d1",
                "跳过视野视锥之外的生物与掉落物渲染提交。",
            ),
            (
                "video.opt.entity_culling.d2",
                "在生物密集区域可明显降低 Draw Call 数量。",
            ),
            ("video.opt.animate_visible_only", "仅动画可见纹理"),
            (
                "video.opt.animate_visible_only.d1",
                "只更新当前视锥内出现的水体与传送门帧动画。",
            ),
            (
                "video.opt.animate_visible_only.d2",
                "大幅减少每帧图集上传开销，提升集成显卡帧率。",
            ),
            // Tab 3: Advanced
            ("video.opt.chunk_allocator", "区块显存分配器"),
            (
                "video.opt.chunk_allocator.d1",
                "选择异步流式缓冲区或交换缓冲策略管理区块 VBO。",
            ),
            (
                "video.opt.chunk_allocator.d2",
                "异步模式在现代 Vulkan/Metal 驱动下表现最佳。",
            ),
            ("video.opt.cpu_render_ahead", "CPU 渲染预读上限"),
            (
                "video.opt.cpu_render_ahead.d1",
                "限制 CPU 提前向 GPU 队列提交的最大帧数。",
            ),
            (
                "video.opt.cpu_render_ahead.d2",
                "较小的值降低操作延迟，较大的值提升帧率平滑度。",
            ),
            ("video.opt.direct_memory", "允许直接内存访问"),
            (
                "video.opt.direct_memory.d1",
                "启用零拷贝 16 字节高精度紧缩顶点（PackedVertex）与 GPU Arena 间接批处理。",
            ),
            (
                "video.opt.direct_memory.d2",
                "相比 32 字节未压缩顶点节省 50% 显存并大幅减少 Draw Call，建议保持开启。",
            ),
            // Tab 4: Animations
            ("video.opt.anim_all", "所有动画 (总开关)"),
            (
                "video.opt.anim_all.d1",
                "一键启用或禁用全部方块贴图帧动画与动态效果。",
            ),
            (
                "video.opt.anim_all.d2",
                "关闭后水体、传送门与树叶将保持静态呈现。",
            ),
            ("video.opt.anim_water", "水流动画"),
            (
                "video.opt.anim_water.d1",
                "控制水方块 2-tick 像素步进流动帧动画。",
            ),
            ("video.opt.anim_water.d2", "关闭后水体呈现静态湛蓝水面。"),
            ("video.opt.anim_portal", "传送门动画"),
            (
                "video.opt.anim_portal.d1",
                "控制下界传送门 20Hz 紫色能量漩涡动态效果。",
            ),
            ("video.opt.anim_portal.d2", "关闭后传送门保持静态纹理显示。"),
            ("video.opt.anim_fire", "火焰与熔岩动画"),
            (
                "video.opt.anim_fire.d1",
                "控制火把火苗、燃烧熔炉与熔岩动态粒子。",
            ),
            (
                "video.opt.anim_fire.d2",
                "适合在洞穴或下界密集火源场景下细调性能。",
            ),
            ("video.opt.anim_foliage_wind", "树叶风吹摆动"),
            (
                "video.opt.anim_foliage_wind.d1",
                "在光影模式下为树叶和草丛添加微风律动。",
            ),
            (
                "video.opt.anim_foliage_wind.d2",
                "关闭可让树叶与原版一样保持完全静止。",
            ),
            // Tab 5: Details
            ("video.opt.detail_sky", "天空渲染"),
            (
                "video.opt.detail_sky.d1",
                "启用或关闭主世界大气渐变、日出晚霞与末地天穹。",
            ),
            (
                "video.opt.detail_sky.d2",
                "关闭后仅保留纯色背景雾以节省像素着色开销。",
            ),
            ("video.opt.detail_sun_moon", "太阳与月亮"),
            (
                "video.opt.detail_sun_moon.d1",
                "控制天空中的原版方形太阳与 8 阶段月相显示。",
            ),
            (
                "video.opt.detail_sun_moon.d2",
                "关闭后天体将不再渲染，仅保留昼夜光照。",
            ),
            ("video.opt.detail_stars", "夜空星辰"),
            (
                "video.opt.detail_stars.d1",
                "控制夜晚天空中的闪烁星点渲染。",
            ),
            (
                "video.opt.detail_stars.d2",
                "与昼夜交替联动，几乎不消耗额外 GPU 性能。",
            ),
            ("video.opt.detail_rain_snow", "雨雪天气特效"),
            (
                "video.opt.detail_rain_snow.d1",
                "控制雨滴与雪花粒子渲染（保留洞穴高度图遮挡）。",
            ),
            (
                "video.opt.detail_rain_snow.d2",
                "关闭后雨天不再绘制前景雨丝，视野更清爽。",
            ),
            ("video.opt.detail_underwater_fog", "水下雾效"),
            (
                "video.opt.detail_underwater_fog.d1",
                "控制潜入水下时的蔚蓝水体散射与能见度衰减。",
            ),
            (
                "video.opt.detail_underwater_fog.d2",
                "关闭后水下视野将保持清晰通透，便于水下建造。",
            ),
            ("video.opt.detail_biome_colors", "生物群系着色"),
            (
                "video.opt.detail_biome_colors.d1",
                "控制草地、树叶与水面随生物群系自动变色。",
            ),
            (
                "video.opt.detail_biome_colors.d2",
                "开启可完整呈现原版平原、森林与沼泽色彩差异。",
            ),
            // Tab 6: Extras
            ("video.opt.show_fps", "显示 FPS 浮窗"),
            ("video.opt.show_fps.d1", "在屏幕左上角显示极简实时帧率。"),
            (
                "video.opt.show_fps.d2",
                "无需打开 F3 调试界面即可随时监控性能表现。",
            ),
            ("video.opt.show_coords", "显示坐标浮窗"),
            (
                "video.opt.show_coords.d1",
                "在左上角极简浮窗中同步显示当前 X / Y / Z 坐标。",
            ),
            (
                "video.opt.show_coords.d2",
                "探险与建筑定位更直观，不遮挡中心视野。",
            ),
            ("video.opt.cloud_height", "云层高度"),
            (
                "video.opt.cloud_height.d1",
                "自定义天空云层飘浮的世界 Y 轴高度。",
            ),
            (
                "video.opt.cloud_height.d2",
                "避免高层建筑被低空云朵穿模遮挡。",
            ),
            ("video.opt.toasts", "系统弹窗提示"),
            (
                "video.opt.toasts.d1",
                "控制右上角世界加载、存档与操作提示弹窗。",
            ),
            (
                "video.opt.toasts.d2",
                "关闭可获得更纯净的无干扰沉浸式画面。",
            ),
            ("video.opt.instant_sneak", "瞬间潜行视角"),
            (
                "video.opt.instant_sneak.d1",
                "移除按下 Shift 潜行时的相机高度平滑过渡动画。",
            ),
            (
                "video.opt.instant_sneak.d2",
                "适合速通、搭路与 PvP 玩家获得即时视角反馈。",
            ),
            ("video.opt.panorama_speed", "全景滚动速度"),
            (
                "video.opt.panorama_speed.d1",
                "控制主菜单与子菜单背景全景图的旋转滚动速度（1.19.3 辅助功能）。",
            ),
            (
                "video.opt.panorama_speed.d2",
                "设为 0% 可完全静止背景以减轻晕动症不适。",
            ),
            ("video.opt.cloud_distance", "云层渲染距离"),
            (
                "video.opt.cloud_distance.d1",
                "控制高空 3D 云层的最远可见区块距离（1.21.6 原版选项）。",
            ),
            (
                "video.opt.cloud_distance.d2",
                "增大距离可获得更辽阔的天际线，降低可节省像素着色开销。",
            ),
            ("video.opt.texture_filtering", "纹理过滤模式"),
            (
                "video.opt.texture_filtering.d1",
                "切换远景方块纹理的采样过滤方式（1.21.11 原版选项）。",
            ),
            (
                "video.opt.texture_filtering.d2",
                "各向异性过滤可显著消除斜视角草地与石砖的摩尔纹。",
            ),
            ("video.opt.weather_radius", "天气效果半径"),
            (
                "video.opt.weather_radius.d1",
                "设置雨雪粒子围绕玩家生成的半径范围（1.21.11 原版选项）。",
            ),
            (
                "video.opt.weather_radius.d2",
                "调小半径可在暴雨天气中减少屏幕遮挡并提升帧率。",
            ),
            ("video.opt.improved_fog", "改进雾效 (26.4)"),
            (
                "video.opt.improved_fog.d1",
                "将天空背景平滑融合进远景地形雾，消除地平线硬切线（26.4 原版）。",
            ),
            (
                "video.opt.improved_fog.d2",
                "同时启用天空遮挡器平滑过渡地平线以下视角。",
            ),
            ("video.opt.menu_blur", "菜单背景模糊"),
            (
                "video.opt.menu_blur.d1",
                "控制打开暂停或设置菜单时的背景高斯模糊强度（1.20.5 原版）。",
            ),
            (
                "video.opt.menu_blur.d2",
                "设为 0 可关闭模糊以保持背景画面锐利。",
            ),
            ("video.opt.chunk_fade_in", "区块淡入时长"),
            (
                "video.opt.chunk_fade_in.d1",
                "新加载区块以平滑淡入过渡出现，避免远景突然弹出（1.21.11 原版）。",
            ),
            ("video.opt.chunk_fade_in.d2", "设为 0.0s 可恢复立即显现。"),
            ("video.opt.damage_tilt", "受伤视角倾斜"),
            (
                "video.opt.damage_tilt.d1",
                "按百分比缩放受到伤害时的第一人称镜头倾斜幅度（1.19.4 辅助功能）。",
            ),
            (
                "video.opt.damage_tilt.d2",
                "设为 0% 可完全关闭受伤画面晃动。",
            ),
            ("video.opt.hide_sky_flashes", "隐藏天空闪光"),
            (
                "video.opt.hide_sky_flashes.d1",
                "关闭末地紫光闪耀对世界光照的瞬时照亮（1.21.9 辅助功能）。",
            ),
            (
                "video.opt.hide_sky_flashes.d2",
                "开启后仍保留天空闪光视觉源与雷鸣音效。",
            ),
            ("video.opt.music_toast", "音乐播放弹窗"),
            (
                "video.opt.music_toast.d1",
                "曲目切换时弹出当前曲名并在暂停菜单左上角常驻显示（1.21.6）。",
            ),
            (
                "video.opt.music_toast.d2",
                "便于随时了解当前播放的背景原声曲目。",
            ),
            ("video.opt.high_contrast", "高对比度界面"),
            (
                "video.opt.high_contrast.d1",
                "增强按钮边框与焦点高亮对比度以提升界面可读性（1.19.4）。",
            ),
            (
                "video.opt.high_contrast.d2",
                "适用于低视力或强光环境下的菜单操作。",
            ),
            // Tab 7 & Right Card & Footer
            ("video.shader.header", "原生 WGSL 光影管线"),
            ("video.shader.enabled", "光影: 已启用 (K)"),
            ("video.shader.disabled", "光影: 已禁用 (K)"),
            ("video.shader.active", "当前激活"),
            (
                "video.shader.hover.d1",
                "点击立即加载并热切换此 WGSL 光影预设。",
            ),
            (
                "video.shader.hover.d2",
                "兼容 shaderpacks/ 目录外部 .zip 与文件夹光影包。",
            ),
            ("video.shader.options_title", "光影选项"),
            ("video.shader.vanilla_mode", "纯净原版模式 (VANILLA 26.4.1)"),
            ("video.shader.vanilla.d1", "100% 忠于官方光照表与像素色准。"),
            (
                "video.shader.vanilla.d2",
                "零阴影通道、零后处理与零自动曝光开销。",
            ),
            (
                "video.shader.vanilla.d3",
                "在左侧选择任一光影预设即可解锁实时调校参数。",
            ),
            ("video.shader.reset", "重置光影选项"),
            ("video.shader.open_folder", "打开 shaderpacks/"),
            ("video.card.default_title", "RustCraft 渲染引擎"),
            (
                "video.card.default_d1",
                "将鼠标悬停在左侧任意视频选项上，查看详细说明。",
            ),
            (
                "video.card.default_d2",
                "拖拽滑块或点击选项即可实时生效并持久化。",
            ),
            ("video.card.default_source", "RustCraft WGPU 引擎"),
            ("video.card.current_shader", "当前光影"),
            ("video.card.live_fps", "实时帧率"),
            ("video.card.view_dist", "视距"),
            ("video.footer.engine", "RustCraft WGPU 渲染引擎"),
            ("video.footer.reset", "重置默认"),
            ("video.footer.apply", "应用"),
            // R54: Vanilla Submenus
            ("submenu.skin.title", "皮肤自定义"),
            ("submenu.skin.cape", "披风"),
            ("submenu.skin.jacket", "外套"),
            ("submenu.skin.left_sleeve", "左袖"),
            ("submenu.skin.right_sleeve", "右袖"),
            ("submenu.skin.left_pants", "左裤腿"),
            ("submenu.skin.right_pants", "右裤腿"),
            ("submenu.skin.hat", "帽子"),
            ("submenu.skin.main_hand", "主手"),
            ("submenu.skin.hand_left", "左手"),
            ("submenu.skin.hand_right", "右手"),
            ("submenu.chat.title", "聊天设置"),
            ("submenu.chat.vis", "聊天显示"),
            ("submenu.chat.vis.shown", "全部显示"),
            ("submenu.chat.vis.commands", "仅限指令"),
            ("submenu.chat.vis.hidden", "隐藏"),
            ("submenu.chat.colors", "聊天颜色"),
            ("submenu.chat.links", "网页链接"),
            ("submenu.chat.opacity", "聊天文字不透明度"),
            ("submenu.chat.bg_opacity", "文本背景不透明度"),
            ("submenu.chat.line_spacing", "聊天行距"),
            ("submenu.chat.delay", "聊天延迟"),
            ("submenu.chat.suggestions", "指令建议"),
            ("submenu.chat.reduced_debug", "精简调试信息"),
            ("submenu.chat.bg_scope", "背景作用域"),
            ("submenu.chat.bg_everywhere", "全局"),
            ("submenu.chat.bg_chat_only", "仅聊天"),
            ("submenu.access.title", "辅助功能设置"),
            ("submenu.access.narrator", "旁白"),
            ("submenu.access.narrator.all", "全部"),
            ("submenu.access.narrator.chat", "仅聊天"),
            ("submenu.access.narrator.system", "仅系统"),
            ("submenu.access.notify_time", "通知显示时长"),
            ("submenu.access.distortion", "画面扭曲效果"),
            ("submenu.access.fov_scale", "视场角效果 (FOV)"),
            ("submenu.access.darkness", "黑暗脉动强度"),
            ("submenu.access.glint_speed", "附魔闪光速度"),
            ("submenu.access.glint_strength", "附魔闪光强度"),
            ("submenu.access.mono_logo", "单色加载徽标"),
            ("submenu.access.hide_splash", "隐藏标题标语"),
            ("submenu.access.minecart_rot", "矿车视角跟随"),
            ("submenu.rp.title", "选择资源包 (26.4.1)"),
            (
                "submenu.rp.subtitle",
                "放入 resourcepacks/ 文件夹 (.zip 或目录) · 越靠上覆盖优先级越高",
            ),
            ("submenu.rp.available", "可用资源包"),
            ("submenu.rp.selected", "已选资源包 (高 -> 低)"),
            ("submenu.rp.empty", "resourcepacks/ 暂无更多可用包"),
            ("submenu.rp.incompatible", "不兼容"),
            ("submenu.rp.enabled_desc", "已启用的资源包"),
            (
                "submenu.rp.default_desc",
                "官方默认纹理、模型、字体与语言基线 (固定底层)",
            ),
            ("submenu.online.title", "在线、难度与遥测选项"),
            ("submenu.online.difficulty", "游戏难度"),
            ("submenu.online.diff.peaceful", "和平"),
            ("submenu.online.diff.easy", "简单"),
            ("submenu.online.diff.normal", "普通"),
            ("submenu.online.diff.hard", "困难"),
            ("submenu.online.diff_lock", "锁定难度"),
            ("submenu.online.locked", "已锁定"),
            ("submenu.online.unlocked", "未锁定"),
            ("submenu.online.attack_ind", "攻击指示器 (1.9)"),
            ("submenu.online.atk.crosshair", "准星"),
            ("submenu.online.atk.hotbar", "快捷栏"),
            ("submenu.online.afk_fps", "挂机降帧 (1.21.2)"),
            ("submenu.online.afk.minimized", "最小化"),
            ("submenu.online.afk.afk", "挂机 (AFK)"),
            ("submenu.online.excl_fs", "独占全屏 (26.3)"),
            ("submenu.online.op_tab", "管理员物品栏 (1.19.3)"),
            ("submenu.online.nametag_dist", "名牌可视距离 (26.2)"),
            (
                "submenu.online.telemetry",
                "遥测数据: 仅基础本地诊断 (离线)",
            ),
            (
                "submenu.credits.title",
                "鸣谢与归属 (Credits & Attribution)",
            ),
            (
                "submenu.credits.license",
                "开源许可: GNU GPL v3.0 (GPL-3.0-only)",
            ),
            (
                "submenu.credits.assets",
                "官方资产由用户本地游戏目录动态加载",
            ),
            ("submenu.lan.title", "对局域网开放 (Open to LAN)"),
            ("submenu.lan.port_auto", "局域网端口: 自动分配"),
            ("submenu.lan.port_fixed", "局域网端口"),
            ("submenu.lan.active", "局域网已开放 (端口 "),
            ("submenu.lan.rebroadcast", ") - 重新广播"),
            ("submenu.lan.start", "开启局域网世界"),
            ("submenu.lan.gamemode", "其他玩家的游戏模式"),
            ("submenu.lan.cheats", "允许作弊"),
            ("submenu.realms.logged_in", "已登录正版账号"),
            ("submenu.realms.offline", "当前离线会话 (未认证 Realms)"),
            (
                "submenu.realms.device_hint",
                "浏览器打开并输入设备码 (Ctrl/Cmd+C 复制)",
            ),
            (
                "submenu.realms.empty",
                "暂无可用 Realm，请先登录 Microsoft 账号并刷新列表",
            ),
            ("submenu.realms.login", "登录 Microsoft 正版账号"),
            ("submenu.realms.refresh", "刷新 Realms 列表"),
        ]);
    }

    fn seed_zh_tw(&mut self) {
        self.insert_all(&[
            ("menu.singleplayer", "單人遊戲"),
            ("menu.multiplayer", "多人遊戲"),
            ("menu.options", "選項..."),
            ("menu.quit", "離開遊戲"),
            ("menu.language", "語言..."),
            ("menu.shaders", "光影"),
            ("menu.mode", "模式"),
            ("menu.ui_style", "介面風格"),
            ("menu.game", "遊戲選單"),
            ("menu.returnToGame", "回到遊戲"),
            ("menu.saveWorld", "儲存世界"),
            ("menu.returnToMenu", "儲存並回到主畫面"),
            ("menu.weather", "天氣"),
            ("menu.play", "開始遊戲"),
            ("menu.servers", "伺服器與 Realms"),
            ("menu.settings", "設定"),
            ("menu.profile", "玩家檔案"),
            ("menu.hint_f8", "F8：切換 Java / 基岩版介面"),
            ("options.title", "選項"),
            ("options.video_audio", "視訊與音訊選項"),
            ("options.fov", "視角"),
            ("options.sensitivity", "滑鼠靈敏度"),
            ("options.upscaler", "超解析度"),
            ("options.bloom", "HDR 泛光"),
            ("options.music", "音樂"),
            ("options.language.title", "語言"),
            ("options.language.note", "（語言翻譯不一定100%準確）"),
            ("options.font_settings", "字體設定..."),
            ("menu.realms", "Minecraft Realms"),
            ("gui.done", "完成"),
            ("gui.back", "返回"),
            ("gui.on", "開"),
            ("gui.off", "關"),
            ("gui.paused", "已暫停"),
            ("gui.recipes", "配方書"),
            ("container.inventory", "物品欄"),
            ("container.crafting", "合成"),
            ("container.furnace", "熔爐"),
            ("container.chest", "儲物箱"),
            ("gameMode.survival", "生存"),
            ("gameMode.creative", "創造"),
            ("weather.clear", "晴朗"),
            ("weather.rain", "下雨"),
            ("weather.thunder", "雷雨"),
            ("hud.position", "座標"),
            ("hud.leaveBed", "起床 (ESC)"),
            ("item.minecraft.diamond_pickaxe", "鑽石鎬"),
            ("item.minecraft.diamond_sword", "鑽石劍"),
        ]);
    }

    fn seed_ja_jp(&mut self) {
        self.insert_all(&[
            ("menu.singleplayer", "シングルプレイ"),
            ("menu.multiplayer", "マルチプレイ"),
            ("menu.options", "設定..."),
            ("menu.quit", "ゲームを終了"),
            ("menu.language", "言語..."),
            ("menu.shaders", "シェーダー"),
            ("menu.mode", "モード"),
            ("menu.ui_style", "UIスタイル"),
            ("menu.game", "ゲームメニュー"),
            ("menu.returnToGame", "ゲームに戻る"),
            ("menu.saveWorld", "ワールドを保存"),
            ("menu.returnToMenu", "保存してタイトルへ戻る"),
            ("menu.weather", "天候"),
            ("menu.play", "プレイ"),
            ("menu.servers", "サーバーとRealms"),
            ("menu.settings", "設定"),
            ("menu.hint_f8", "F8: Java/統合版UI切替"),
            ("options.title", "設定"),
            ("options.video_audio", "ビデオ・サウンド設定"),
            ("options.fov", "視野"),
            ("options.sensitivity", "マウス感度"),
            ("options.upscaler", "アップスケーラー"),
            ("options.bloom", "HDRブルーム"),
            ("options.music", "BGM"),
            ("options.language.title", "言語設定"),
            ("options.language.note", "（翻訳は100%正確とは限りません）"),
            ("options.font_settings", "フォント設定..."),
            ("menu.realms", "Minecraft Realms"),
            ("gui.done", "完了"),
            ("gui.back", "戻る"),
            ("gui.on", "オン"),
            ("gui.off", "オフ"),
            ("gui.recipes", "レシピ本"),
            ("container.inventory", "インベントリ"),
            ("container.crafting", "クラフト"),
            ("container.furnace", "かまど"),
            ("container.chest", "チェスト"),
            ("gameMode.survival", "サバイバル"),
            ("gameMode.creative", "クリエイティブ"),
            ("weather.clear", "晴れ"),
            ("weather.rain", "雨"),
            ("weather.thunder", "雷雨"),
            ("hud.position", "位置"),
            ("hud.leaveBed", "ベッドから出る (ESC)"),
            ("item.minecraft.diamond_pickaxe", "ダイヤモンドのツルハシ"),
        ]);
    }

    fn seed_ko_kr(&mut self) {
        self.insert_all(&[
            ("menu.singleplayer", "싱글플레이"),
            ("menu.multiplayer", "멀티플레이"),
            ("menu.options", "설정..."),
            ("menu.quit", "게임 종료"),
            ("menu.language", "언어..."),
            ("menu.shaders", "셰이더"),
            ("menu.mode", "모드"),
            ("menu.ui_style", "UI 스타일"),
            ("menu.game", "게임 메뉴"),
            ("menu.returnToGame", "게임으로 돌아가기"),
            ("menu.saveWorld", "월드 저장"),
            ("menu.returnToMenu", "저장하고 타이틀 화면으로"),
            ("menu.weather", "날씨"),
            ("menu.play", "플레이"),
            ("options.video_audio", "비디오 및 오디오 설정"),
            ("options.fov", "시야(FOV)"),
            ("options.sensitivity", "마우스 감도"),
            ("options.upscaler", "업스케일러"),
            ("options.bloom", "HDR 블룸"),
            ("options.music", "음악"),
            ("options.language.title", "언어"),
            (
                "options.language.note",
                "(언어 번역은 100% 정확하지 않을 수 있습니다)",
            ),
            ("options.font_settings", "글꼴 설정..."),
            ("menu.realms", "Minecraft Realms"),
            ("gui.done", "완료"),
            ("gui.back", "뒤로"),
            ("gui.on", "켜짐"),
            ("gui.off", "꺼짐"),
            ("gui.recipes", "제작법 책"),
            ("container.inventory", "보관함"),
            ("container.crafting", "제작"),
            ("container.furnace", "화로"),
            ("container.chest", "상자"),
            ("gameMode.survival", "서바이벌"),
            ("gameMode.creative", "크리에이티브"),
            ("item.minecraft.diamond_pickaxe", "다이아몬드 곡괭이"),
        ]);
    }

    fn seed_de_de(&mut self) {
        self.insert_all(&[
            ("menu.singleplayer", "Einzelspieler"),
            ("menu.multiplayer", "Mehrspieler"),
            ("menu.options", "Optionen..."),
            ("menu.quit", "Spiel beenden"),
            ("menu.language", "Sprache..."),
            ("menu.shaders", "Shader"),
            ("menu.mode", "Modus"),
            ("menu.ui_style", "UI-Stil"),
            ("menu.game", "Spielmenü"),
            ("menu.returnToGame", "Zurück zum Spiel"),
            ("menu.saveWorld", "Welt speichern"),
            ("menu.returnToMenu", "Speichern & zum Hauptmenü"),
            ("menu.weather", "Wetter"),
            ("menu.play", "Spielen"),
            ("options.video_audio", "Grafik & Audio"),
            ("options.fov", "Sichtfeld"),
            ("options.sensitivity", "Mausempfindlichkeit"),
            ("options.upscaler", "Upscaler"),
            ("options.bloom", "HDR-Bloom"),
            ("options.music", "Musik"),
            ("options.language.title", "Sprache"),
            (
                "options.language.note",
                "(Sprachübersetzungen sind möglicherweise nicht zu 100 % genau)",
            ),
            ("options.font_settings", "Schriftart..."),
            ("menu.realms", "Minecraft Realms"),
            ("gui.done", "Fertig"),
            ("gui.back", "Zurück"),
            ("gui.on", "AN"),
            ("gui.off", "AUS"),
            ("gui.recipes", "Rezeptbuch"),
            ("container.inventory", "Inventar"),
            ("container.crafting", "Handwerk"),
            ("container.furnace", "Ofen"),
            ("container.chest", "Truhe"),
            ("gameMode.survival", "Überleben"),
            ("gameMode.creative", "Kreativ"),
            ("item.minecraft.diamond_pickaxe", "Diamantspitzhacke"),
        ]);
    }

    /// Load a flat Vanilla `lang/*.json` file directly from JSON text (e.g. `zh_cn.json`).
    pub fn load_json_str(&mut self, lang_code: &str, json: &str) -> usize {
        self.lang_code = lang_code.to_owned();
        let parsed = parse_flat_json_strings(json);
        let count = parsed.len();
        self.entries.extend(parsed);
        count
    }

    /// Load `assets/minecraft/lang/<lang_code>.json` from a Vanilla JAR or Resource Pack ZIP.
    pub fn load_from_zip(&mut self, zip_path: &Path, lang_code: &str) -> usize {
        let Ok(file) = std::fs::File::open(zip_path) else {
            return 0;
        };
        let Ok(mut archive) = zip::ZipArchive::new(file) else {
            return 0;
        };
        const MAX_LANG_BYTES: u64 = 8 * 1024 * 1024;
        let mut loaded = 0usize;
        // 1. Backfill missing Vanilla keys from en_us.json (bundled inside minecraft.jar) without clobbering active lang
        if lang_code != "en_us" {
            if let Ok(f) = archive.by_name("assets/minecraft/lang/en_us.json") {
                let mut buf = String::new();
                if f.take(MAX_LANG_BYTES + 1).read_to_string(&mut buf).is_ok()
                    && (buf.len() as u64) <= MAX_LANG_BYTES
                {
                    for (k, v) in parse_flat_json_strings(&buf) {
                        self.entries.entry(k).or_insert(v);
                        loaded += 1;
                    }
                }
            }
        }
        // 2. Overlay exact active language file if present in archive
        let entry_name = format!("assets/minecraft/lang/{lang_code}.json");
        if let Ok(f) = archive.by_name(&entry_name) {
            let mut buf = String::new();
            if f.take(MAX_LANG_BYTES + 1).read_to_string(&mut buf).is_ok()
                && (buf.len() as u64) <= MAX_LANG_BYTES
            {
                loaded += self.load_json_str(lang_code, &buf);
            }
        }
        loaded
    }

    /// Reset language entries back to built-in defaults and reload `assets/minecraft/lang/<lang_code>.json`
    /// from local Vanilla asset data (client JAR, Mojang `indexes/*.json` -> `objects/`, or extracted lang file),
    /// dropping any server pack overrides.
    pub fn reload_vanilla_base(&mut self, assets_root: &Path, lang_code: &str) -> usize {
        *self = Self::for_language(lang_code);
        let code = self.lang_code.clone();
        let mut loaded = 0usize;

        // 1. Load official base (`en_us.json` + `<code >.json` if present) from local client JAR.
        let jar_candidates = [
            assets_root.join("minecraft.jar"),
            assets_root.join("client").join("client.jar"),
            assets_root
                .join("versions")
                .join("26.4.1")
                .join("26.4.1.jar"),
            assets_root.join("client.jar"),
        ];
        for jar in &jar_candidates {
            if jar.is_file() {
                let n = self.load_from_zip(jar, &code);
                if n > 0 {
                    loaded += n;
                    break;
                }
            }
        }

        // 2. Overlay official Mojang hashed asset object (`minecraft/lang/<code>.json`) via `indexes/*.json`.
        if code != "en_us" {
            let lang_asset_key = format!("minecraft/lang/{code}.json");
            let index_dirs = [
                assets_root.join("indexes"),
                assets_root.join("assets").join("indexes"),
            ];
            let obj_dirs = [
                assets_root.join("objects"),
                assets_root.join("assets").join("objects"),
            ];
            'idx_scan: for idx_dir in &index_dirs {
                let Ok(rd) = std::fs::read_dir(idx_dir) else {
                    continue;
                };
                for entry in rd.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    let Ok(idx_text) = std::fs::read_to_string(&path) else {
                        continue;
                    };
                    if let Some(hash) = extract_asset_index_hash(&idx_text, &lang_asset_key) {
                        if hash.len() >= 2 {
                            let prefix = &hash[..2];
                            for obj_dir in &obj_dirs {
                                let obj_path = obj_dir.join(prefix).join(&hash);
                                if let Ok(text) = std::fs::read_to_string(&obj_path) {
                                    loaded += self.load_json_str(&code, &text);
                                    break 'idx_scan;
                                }
                            }
                        }
                    }
                }
            }
        }

        // 3. Overlay directly extracted lang file if present.
        let json_candidates = [
            assets_root
                .join("assets")
                .join("minecraft")
                .join("lang")
                .join(format!("{code}.json")),
            assets_root.join("lang").join(format!("{code}.json")),
        ];
        for json_path in &json_candidates {
            if let Ok(text) = std::fs::read_to_string(json_path) {
                loaded += self.load_json_str(&code, &text);
                break;
            }
        }
        loaded
    }

    /// Translate a Vanilla key, falling back to `key` if absent.
    pub fn tr<'a>(&'a self, key: &'a str) -> &'a str {
        self.entries.get(key).map(|s| s.as_str()).unwrap_or(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Extract the SHA-1 `"hash"` string for `asset_key` inside a Mojang `assets/indexes/*.json` file,
/// strictly scoped to that entry's `{...}` object so missing hashes never bleed into neighboring entries.
fn extract_asset_index_hash(index_json: &str, asset_key: &str) -> Option<String> {
    let needle = format!("\"{asset_key}\"");
    let mut search_from = 0usize;
    while let Some(rel) = index_json[search_from..].find(&needle) {
        let after_key = search_from + rel + needle.len();
        let tail = index_json[after_key..].trim_start();
        let Some(after_colon) = tail.strip_prefix(':') else {
            search_from = after_key;
            continue;
        };
        let obj_tail = after_colon.trim_start();
        if !obj_tail.starts_with('{') {
            search_from = after_key;
            continue;
        }
        // Balance braces strictly for this entry's object
        let bytes = obj_tail.as_bytes();
        let mut depth = 0i32;
        let mut in_str = false;
        let mut esc = false;
        let mut obj_end = None;
        for (idx, &ch) in bytes.iter().enumerate() {
            if in_str {
                if esc {
                    esc = false;
                } else if ch == b'\\' {
                    esc = true;
                } else if ch == b'"' {
                    in_str = false;
                }
            } else {
                match ch {
                    b'"' => in_str = true,
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            obj_end = Some(idx + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        let obj_slice = &obj_tail[..obj_end?];
        let hash_pos = obj_slice.find("\"hash\"")? + "\"hash\"".len();
        let rest = obj_slice[hash_pos..]
            .trim_start()
            .strip_prefix(':')?
            .trim_start()
            .strip_prefix('"')?;
        let end = rest.find('"')?;
        let hash = &rest[..end];
        if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_owned());
        }
        return None;
    }
    None
}

/// Read `pack.mcmeta` from a Resource Pack ZIP archive.
pub fn read_pack_mcmeta(zip_path: &Path) -> Option<PackMeta> {
    let file = std::fs::File::open(zip_path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let f = archive.by_name("pack.mcmeta").ok()?;
    const MAX_META_BYTES: u64 = 256 * 1024;
    let mut text = String::new();
    f.take(MAX_META_BYTES + 1).read_to_string(&mut text).ok()?;
    if (text.len() as u64) > MAX_META_BYTES {
        return None;
    }
    let map = parse_flat_json_strings(&text);
    let description = map
        .get("description")
        .cloned()
        .unwrap_or_else(|| "Vanilla Resource Pack".to_owned());
    let pack_format = extract_pack_format(&text).unwrap_or(46);
    Some(PackMeta {
        pack_format,
        description,
    })
}

fn extract_pack_format(json: &str) -> Option<i32> {
    let key = "\"pack_format\"";
    let pos = json.find(key)? + key.len();
    let rest = json[pos..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i32>().ok()
}

/// Zero-dependency flat JSON `"key": "value"` parser handling `\n`, `\"`, `\\`, and `\uXXXX`.
pub fn parse_flat_json_strings(json: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let bytes = json.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] != b'"' {
            i += 1;
        }
        let Some((key, next_i)) = read_json_string(json, i) else {
            break;
        };
        i = next_i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b':' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'"' {
            if let Some((val, next_v)) = read_json_string(json, i) {
                out.insert(key, val);
                i = next_v;
            }
        }
    }
    out
}

fn read_json_string(s: &str, start_quote: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if start_quote >= bytes.len() || bytes[start_quote] != b'"' {
        return None;
    }
    let mut out = String::new();
    let mut i = start_quote + 1;
    while i < bytes.len() {
        let ch = s[i..].chars().next()?;
        i += ch.len_utf8();
        match ch {
            '"' => return Some((out, i)),
            '\\' => {
                let esc = s[i..].chars().next()?;
                i += esc.len_utf8();
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'u' if i + 4 <= s.len() && s.is_char_boundary(i + 4) => {
                        if let Ok(cp) = u32::from_str_radix(&s[i..i + 4], 16) {
                            if let Some(uc) = char::from_u32(cp) {
                                out.push(uc);
                            }
                        }
                        i += 4;
                    }
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_zh_cn_lang_json_with_unicode_escapes() {
        let mut i18n = VanillaI18n::default();
        let n = i18n.load_json_str(
            "zh_cn",
            r#"{"block.minecraft.stone": "石头", "item.minecraft.elytra": "\u9798\u7fc5"}"#,
        );
        assert_eq!(n, 2);
        assert_eq!(i18n.tr("block.minecraft.stone"), "石头");
        assert_eq!(i18n.tr("item.minecraft.elytra"), "鞘翅");
    }

    #[test]
    fn builtin_multilingual_tables_switch_cleanly() {
        let zh = VanillaI18n::for_language("zh_cn");
        assert_eq!(zh.tr("menu.singleplayer"), "单人游戏");
        assert_eq!(zh.tr("container.inventory"), "物品栏");
        let ja = VanillaI18n::for_language("ja_jp");
        assert_eq!(ja.tr("menu.singleplayer"), "シングルプレイ");
        let ko = VanillaI18n::for_language("ko_kr");
        assert_eq!(ko.tr("menu.singleplayer"), "싱글플레이");
        let de = VanillaI18n::for_language("de_de");
        assert_eq!(de.tr("menu.singleplayer"), "Einzelspieler");
    }

    #[test]
    fn localize_server_chat_expands_nested_translation_keys() {
        let mut g = global_store().write().unwrap();
        g.entries
            .insert("chat.type.admin".to_owned(), "[%s: %s]".to_owned());
        g.entries.insert(
            "commands.weather.set.clear".to_owned(),
            "Set the weather to clear".to_owned(),
        );
        drop(g);
        let msg = localize_server_chat("chat.type.admin (Server, commands.weather.set.clear)");
        assert_eq!(msg, "[Server: Set the weather to clear]");
    }

    #[test]
    fn reload_vanilla_base_clears_server_pack_overrides() {
        let mut i18n = VanillaI18n::for_language("zh_cn");
        let orig = i18n.tr("gui.done").to_owned();
        i18n.load_json_str("zh_cn", r#"{"gui.done":"ServerOverride"}"#);
        assert_eq!(i18n.tr("gui.done"), "ServerOverride");

        let tmp = std::env::temp_dir().join(format!("rc_i18n_base_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let lang_dir = tmp.join("assets").join("minecraft").join("lang");
        std::fs::create_dir_all(&lang_dir).unwrap();
        std::fs::write(
            lang_dir.join("zh_cn.json"),
            format!(r#"{{"gui.done":"{orig}"}}"#),
        )
        .unwrap();

        let loaded = i18n.reload_vanilla_base(&tmp, "zh_cn");
        assert!(loaded >= 1);
        assert_eq!(i18n.tr("gui.done"), orig);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

#[cfg(test)]
mod p0_i18n_format_tests {
    use super::*;

    #[test]
    fn percent_zero_dollar_s_does_not_underflow() {
        {
            let mut g = global_store().write().unwrap();
            g.entries.insert(
                "rc.test.percent_zero".to_owned(),
                "Hello %0$s and %1$s!".to_owned(),
            );
        }
        let out = localize_server_chat("rc.test.percent_zero (World)");
        assert_eq!(out, "Hello %0$s and World!");
    }
}
