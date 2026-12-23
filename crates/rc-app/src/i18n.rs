//! Multi-language (i18n) localization engine for RustCraft.
//!
//! Features:
//! - 6 built-in languages out of the box: `zh_cn` (简体中文), `zh_tw` (繁體中文),
//!   `en_us` (English), `ja_jp` (日本語), `ko_kr` (한국어), `de_de` (Deutsch)
//! - Runtime override from Vanilla Minecraft JAR / Resource Pack `assets/minecraft/lang/<lang>.json`
//! - `pack.mcmeta` parser & zero-dependency flat JSON string-map parser supporting `\uXXXX`

#![allow(dead_code)]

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
    LanguageInfo { code: "zh_cn", native_name: "简体中文", region: "中国大陆" },
    LanguageInfo { code: "zh_hk", native_name: "繁體中文", region: "香港特別行政區" },
    LanguageInfo { code: "zh_tw", native_name: "繁體中文", region: "台灣" },
    LanguageInfo { code: "en_us", native_name: "English", region: "US" },
    LanguageInfo { code: "en_gb", native_name: "English", region: "United Kingdom" },
    LanguageInfo { code: "ja_jp", native_name: "日本語", region: "日本" },
    LanguageInfo { code: "ko_kr", native_name: "한국어", region: "대한민국" },
    LanguageInfo { code: "de_de", native_name: "Deutsch", region: "Deutschland" },
    LanguageInfo { code: "fr_fr", native_name: "Français", region: "France" },
    LanguageInfo { code: "es_es", native_name: "Español", region: "España" },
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


/// Localizes common Minecraft item/block display names into the active language.

/// Recursively resolve Mojang translation-key chat strings formatted as `key (arg1, arg2)`
/// (emitted by `rc_proto::text::decode_text_component_lossy`) against the active `minecraft.jar`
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
                    && bytes[i + 1].is_ascii_digit()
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
            let ch = tmpl[i..].chars().next().unwrap();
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
            (&trimmed[..open], Some(&trimmed[open + 2..trimmed.len() - 1]))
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
        .map(|a| split_top_level_args(a).into_iter().map(localize_server_chat).collect())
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
    if code == "en_us" {
        return en_name.to_owned();
    }
    let key = en_name.trim().to_ascii_lowercase();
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
            ("menu.copyright", "Copyright RustCraft. Do not distribute!"),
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
        ]);
    }

    fn seed_zh_cn(&mut self) {
        self.insert_all(&[
            ("menu.singleplayer", "单人游戏"),
            ("menu.multiplayer", "多人游戏"),
            ("menu.realms", "Minecraft Realms"),
            ("menu.edition_subtitle", "JAVA EDITION"),
            ("menu.copyright", "Copyright RustCraft. 请勿分发!"),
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
            ("options.language.note", "(언어 번역은 100% 정확하지 않을 수 있습니다)"),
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
            ("options.language.note", "(Sprachübersetzungen sind möglicherweise nicht zu 100 % genau)"),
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
    /// from local Vanilla asset data (client JAR or extracted lang file), dropping any server pack overrides.
    pub fn reload_vanilla_base(&mut self, assets_root: &Path, lang_code: &str) -> usize {
        *self = Self::for_language(lang_code);
        let code = self.lang_code.clone();
        let jar_candidates = [
            assets_root.join("client").join("client.jar"),
            assets_root.join("versions").join("26.4.1").join("26.4.1.jar"),
            assets_root.join("client.jar"),
        ];
        for jar in &jar_candidates {
            if jar.is_file() {
                let n = self.load_from_zip(jar, &code);
                if n > 0 {
                    return n;
                }
            }
        }
        let json_path = assets_root
            .join("assets")
            .join("minecraft")
            .join("lang")
            .join(format!("{code}.json"));
        if let Ok(text) = std::fs::read_to_string(&json_path) {
            return self.load_json_str(&code, &text);
        }
        0
    }

    /// Translate a Vanilla key, falling back to `key` if absent.
    pub fn tr<'a>(&'a self, key: &'a str) -> &'a str {
        self.entries.get(key).map(|s| s.as_str()).unwrap_or(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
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
        g.entries.insert("chat.type.admin".to_owned(), "[%s: %s]".to_owned());
        g.entries.insert("commands.weather.set.clear".to_owned(), "Set the weather to clear".to_owned());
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
        std::fs::write(lang_dir.join("zh_cn.json"), format!(r#"{{"gui.done":"{orig}"}}"#)).unwrap();

        let loaded = i18n.reload_vanilla_base(&tmp, "zh_cn");
        assert!(loaded >= 1);
        assert_eq!(i18n.tr("gui.done"), orig);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
