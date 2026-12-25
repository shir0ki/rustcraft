//! Zero-dependency Vanilla `26.4.1` `assets/minecraft/sounds.json` parser,
//! weighted sound event resolver, and `SoundCategory` router for client audio mixing.

use std::collections::{BTreeMap, HashSet};

const MAX_JSON_DEPTH: usize = 32;
const MAX_EVENT_RECURSION_DEPTH: usize = 8;

/// Vanilla Java Edition audio mixer categories (for independent volume sliders).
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
}

/// N31 (v200): Parse an official Minecraft `assets/indexes/<ver>.json` file into a
/// virtual-path -> SHA-1 hash index (e.g. `"minecraft/sounds/dig/stone1.ogg"` -> `"<40-hex>"`)
/// with zero file copying and zero external C dependencies.
pub fn parse_asset_index_objects(json: &str) -> Result<BTreeMap<String, String>, String> {
    let mut parser = JsonParser::new(json);
    let root = parser.parse_value(0)?;
    let obj = root
        .as_object()
        .ok_or_else(|| "asset index root must be a JSON object".to_owned())?;
    let objects = obj
        .get("objects")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "asset index missing 'objects' map".to_owned())?;
    let mut out = BTreeMap::new();
    for (virtual_path, meta) in objects {
        if let Some(hash) = meta
            .as_object()
            .and_then(|m| m.get("hash"))
            .and_then(|h| h.as_str())
        {
            if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                out.insert(virtual_path.clone(), hash.to_ascii_lowercase());
            }
        }
    }
    Ok(out)
}

/// Automatically classify a Vanilla sound event ID into its standard [`SoundCategory`].
pub fn classify_sound_event(event_id: &str) -> SoundCategory {
    let key = event_id
        .trim()
        .strip_prefix("minecraft:")
        .unwrap_or(event_id.trim());

    if key.starts_with("music.") {
        return SoundCategory::Music;
    }
    if key.starts_with("music_disc.") || key.starts_with("record.") {
        return SoundCategory::Records;
    }
    if key.starts_with("weather.") || key.starts_with("entity.lightning_bolt.") {
        return SoundCategory::Weather;
    }
    if key.starts_with("block.") {
        return SoundCategory::Blocks;
    }
    if key.starts_with("entity.player.") || key.starts_with("item.") {
        return SoundCategory::Players;
    }
    if key.starts_with("ambient.") {
        return SoundCategory::Ambient;
    }
    if key.starts_with("voice.") {
        return SoundCategory::Voice;
    }
    if let Some(rest) = key.strip_prefix("entity.") {
        let mob = rest.split('.').next().unwrap_or("");
        let is_hostile = matches!(
            mob,
            "zombie"
                | "zombie_villager"
                | "zombified_piglin"
                | "husk"
                | "drowned"
                | "skeleton"
                | "stray"
                | "wither_skeleton"
                | "bogged"
                | "creeper"
                | "spider"
                | "cave_spider"
                | "enderman"
                | "endermite"
                | "silverfish"
                | "slime"
                | "magma_cube"
                | "ghast"
                | "blaze"
                | "witch"
                | "guardian"
                | "elder_guardian"
                | "shulker"
                | "phantom"
                | "pillager"
                | "vindicator"
                | "evoker"
                | "vex"
                | "ravager"
                | "hoglin"
                | "zoglin"
                | "piglin_brute"
                | "warden"
                | "breeze"
                | "creaking"
                | "evoker_fangs"
                | "shulker_bullet"
                | "illusioner"
                | "giant"
                | "wither"
                | "ender_dragon"
        );
        return if is_hostile {
            SoundCategory::Hostile
        } else {
            SoundCategory::Neutral
        };
    }
    SoundCategory::Master
}

/// Entry reference kind inside a `sounds.json` sound list.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SoundEntryType {
    Sound,
    Event,
}

/// Single sound entry inside a `sounds.json` event definition.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundEntry {
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
    pub stream: bool,
    pub preload: bool,
    pub attenuation_distance: u32,
    pub entry_type: SoundEntryType,
}

impl SoundEntry {
    pub fn simple_sound(name: String) -> Self {
        Self {
            name,
            volume: 1.0,
            pitch: 1.0,
            weight: 1,
            stream: false,
            preload: false,
            attenuation_distance: 16,
            entry_type: SoundEntryType::Sound,
        }
    }
}

/// Parsed sound event definition from `sounds.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundEventDef {
    pub subtitle: Option<String>,
    pub replace: bool,
    pub sounds: Vec<SoundEntry>,
}

/// Concrete `.ogg` playback target resolved from a sound event ID and deterministic seed.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedSound {
    /// Canonical resource path such as `"minecraft:sounds/block/stone/hit1.ogg"`.
    pub resource_path: String,
    pub volume: f32,
    pub pitch: f32,
    pub attenuation_distance: u32,
    pub stream: bool,
    pub preload: bool,
    pub subtitle: Option<String>,
    pub category: SoundCategory,
}

/// Client sound event registry parsed from one or more Vanilla `sounds.json` files.
#[derive(Clone, Debug, Default)]
pub struct SoundRegistry {
    pub events: BTreeMap<String, SoundEventDef>,
}

impl SoundRegistry {
    /// Parse a Vanilla `assets/minecraft/sounds.json` string into a [`SoundRegistry`].
    pub fn parse_sounds_json(json: &str) -> Result<Self, String> {
        let mut reg = Self::default();
        reg.merge_sounds_json(json)?;
        Ok(reg)
    }

    /// Merge an overlay resource pack's `sounds.json` into this registry (honoring `"replace": true`).
    pub fn merge_sounds_json(&mut self, json: &str) -> Result<(), String> {
        let mut parser = JsonParser::new(json);
        let root = parser.parse_value(0)?;
        parser.skip_ws();
        if parser.pos != parser.bytes.len() {
            return Err("trailing characters after sounds.json root".to_owned());
        }
        let obj = root
            .as_object()
            .ok_or_else(|| "sounds.json root must be a JSON object".to_owned())?;

        for (raw_event_id, val) in obj {
            let event_key = normalize_event_key(raw_event_id);
            if event_key.is_empty() {
                return Err("empty sound event key in sounds.json".to_owned());
            }
            let eobj = val
                .as_object()
                .ok_or_else(|| format!("sound event '{raw_event_id}' must be a JSON object"))?;

            let replace = match eobj.get("replace") {
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| format!("'replace' in '{raw_event_id}' must be a boolean"))?,
                None => false,
            };
            let subtitle = match eobj.get("subtitle") {
                Some(v) => Some(
                    v.as_str()
                        .ok_or_else(|| format!("'subtitle' in '{raw_event_id}' must be a string"))?
                        .to_owned(),
                ),
                None => None,
            };

            let mut sounds = Vec::new();
            if let Some(sval) = eobj.get("sounds") {
                let sarr = sval
                    .as_array()
                    .ok_or_else(|| format!("'sounds' in '{raw_event_id}' must be a JSON array"))?;
                sounds.reserve(sarr.len());
                for item in sarr {
                    sounds.push(parse_sound_entry(item, raw_event_id)?);
                }
            }

            if replace || !self.events.contains_key(&event_key) {
                self.events.insert(
                    event_key,
                    SoundEventDef {
                        subtitle,
                        replace,
                        sounds,
                    },
                );
            } else if let Some(existing) = self.events.get_mut(&event_key) {
                if subtitle.is_some() {
                    existing.subtitle = subtitle;
                }
                existing.sounds.extend(sounds);
            }
        }
        Ok(())
    }

    /// Look up a sound event definition (accepting keys with or without `"minecraft:"`).
    /// N38 (v207): Extract the `"subtitle"` translation key from `sounds.json` for `event_id`.
    pub fn subtitle_key(&self, event_id: &str) -> Option<&str> {
        self.get_event(event_id).and_then(|d| d.subtitle.as_deref())
    }

    pub fn get_event(&self, event_id: &str) -> Option<&SoundEventDef> {
        let key = normalize_event_key(event_id);
        self.events.get(&key)
    }

    /// N31/N32: Map a numeric SoundEvent registry ID to its canonical `sounds.json` key.
    pub fn event_id_by_index(&self, id: i32) -> Option<&str> {
        if id < 0 {
            return None;
        }
        self.events.keys().nth(id as usize).map(String::as_str)
    }

    /// Total number of sound events registered from `sounds.json`.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Deterministically resolve a sound event ID into a concrete `.ogg` [`ResolvedSound`],
    /// following weighted selection and nested `type: "event"` references with cycle protection.
    pub fn resolve_sound_event(&self, event_id: &str, seed: u64) -> Option<ResolvedSound> {
        let mut visited = HashSet::new();
        let category = classify_sound_event(event_id);
        self.resolve_recursive(event_id, seed, 0, &mut visited, category)
    }

    fn resolve_recursive(
        &self,
        event_id: &str,
        seed: u64,
        depth: usize,
        visited: &mut HashSet<String>,
        category: SoundCategory,
    ) -> Option<ResolvedSound> {
        if depth > MAX_EVENT_RECURSION_DEPTH {
            return None;
        }
        let key = normalize_event_key(event_id);
        if !visited.insert(key.clone()) {
            return None;
        }
        let def = self.events.get(&key)?;
        if def.sounds.is_empty() {
            visited.remove(&key);
            return None;
        }

        let entry = select_weighted_entry(&def.sounds, mix_seed(seed, depth as u64))?;
        let resolved = match entry.entry_type {
            SoundEntryType::Sound => Some(ResolvedSound {
                resource_path: normalize_ogg_resource_path(&entry.name),
                volume: entry.volume,
                pitch: entry.pitch,
                attenuation_distance: entry.attenuation_distance,
                stream: entry.stream,
                preload: entry.preload,
                subtitle: def.subtitle.clone(),
                category,
            }),
            SoundEntryType::Event => {
                let mut inner = self.resolve_recursive(
                    &entry.name,
                    mix_seed(seed, (depth as u64).wrapping_add(0x9e37_79b9)),
                    depth + 1,
                    visited,
                    category,
                )?;
                inner.volume = (inner.volume * entry.volume).clamp(0.0, 10.0);
                inner.pitch = (inner.pitch * entry.pitch).clamp(0.05, 4.0);
                if entry.attenuation_distance != 16 {
                    inner.attenuation_distance = entry.attenuation_distance;
                }
                inner.stream = inner.stream || entry.stream;
                inner.preload = inner.preload || entry.preload;
                if def.subtitle.is_some() {
                    inner.subtitle = def.subtitle.clone();
                }
                Some(inner)
            }
        };

        visited.remove(&key);
        resolved
    }
}

fn normalize_event_key(id: &str) -> String {
    let trimmed = id.trim();
    trimmed
        .strip_prefix("minecraft:")
        .unwrap_or(trimmed)
        .to_owned()
}

/// Normalize a Vanilla sound path (e.g. `"block/stone/hit1"` or `"custom:fx/boom"`)
/// into canonical `"<namespace>:sounds/<path>.ogg"`.
pub fn normalize_ogg_resource_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let (ns, path_raw) = match trimmed.split_once(':') {
        Some((ns, p)) if !ns.is_empty() => (ns, p),
        Some((_, p)) => ("minecraft", p),
        None => ("minecraft", trimmed),
    };
    let path_clean = path_raw.trim_start_matches('/');
    if path_clean.is_empty() {
        return String::new();
    }
    let with_prefix = if path_clean.starts_with("sounds/") {
        path_clean.to_owned()
    } else {
        format!("sounds/{path_clean}")
    };
    let has_ogg =
        with_prefix.len() >= 4 && with_prefix[with_prefix.len() - 4..].eq_ignore_ascii_case(".ogg");
    if has_ogg {
        format!("{ns}:{with_prefix}")
    } else {
        format!("{ns}:{with_prefix}.ogg")
    }
}

#[inline]
fn mix_seed(seed: u64, salt: u64) -> u64 {
    let mut z = seed ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn select_weighted_entry(entries: &[SoundEntry], seed: u64) -> Option<&SoundEntry> {
    if entries.is_empty() {
        return None;
    }
    if entries.len() == 1 {
        return Some(&entries[0]);
    }
    let total: u64 = entries.iter().map(|e| e.weight.max(1) as u64).sum();
    let mut pick = seed % total;
    for entry in entries {
        let w = entry.weight.max(1) as u64;
        if pick < w {
            return Some(entry);
        }
        pick -= w;
    }
    Some(&entries[0])
}

fn parse_sound_entry(val: &JsonVal, event_id: &str) -> Result<SoundEntry, String> {
    match val {
        JsonVal::Str(s) => {
            if normalize_ogg_resource_path(s).is_empty() {
                return Err(format!("empty sound path in event '{event_id}'"));
            }
            Ok(SoundEntry::simple_sound(s.clone()))
        }
        JsonVal::Object(obj) => {
            let name = obj
                .get("name")
                .and_then(JsonVal::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("sound object in '{event_id}' missing non-empty 'name'"))?
                .to_owned();

            let volume = match obj.get("volume") {
                Some(v) => {
                    let f = v
                        .as_f64()
                        .ok_or_else(|| format!("'volume' in '{event_id}' must be a number"))?;
                    if !f.is_finite() || f < 0.0 {
                        return Err(format!("invalid 'volume' {f} in '{event_id}'"));
                    }
                    (f as f32).clamp(0.0, 10.0)
                }
                None => 1.0,
            };
            let pitch = match obj.get("pitch") {
                Some(v) => {
                    let f = v
                        .as_f64()
                        .ok_or_else(|| format!("'pitch' in '{event_id}' must be a number"))?;
                    if !f.is_finite() || f <= 0.0 {
                        return Err(format!("invalid 'pitch' {f} in '{event_id}'"));
                    }
                    (f as f32).clamp(0.05, 4.0)
                }
                None => 1.0,
            };
            let weight = match obj.get("weight") {
                Some(v) => {
                    let f = v
                        .as_f64()
                        .ok_or_else(|| format!("'weight' in '{event_id}' must be a number"))?;
                    if !f.is_finite() || f < 1.0 {
                        return Err(format!("invalid 'weight' {f} in '{event_id}'"));
                    }
                    (f.round() as u64).clamp(1, u32::MAX as u64) as u32
                }
                None => 1,
            };
            let stream = match obj.get("stream") {
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| format!("'stream' in '{event_id}' must be a boolean"))?,
                None => false,
            };
            let preload = match obj.get("preload") {
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| format!("'preload' in '{event_id}' must be a boolean"))?,
                None => false,
            };
            let attenuation_distance = match obj.get("attenuation_distance") {
                Some(v) => {
                    let f = v.as_f64().ok_or_else(|| {
                        format!("'attenuation_distance' in '{event_id}' must be a number")
                    })?;
                    if !f.is_finite() || f < 1.0 {
                        return Err(format!(
                            "invalid 'attenuation_distance' {f} in '{event_id}'"
                        ));
                    }
                    (f.round() as u64).clamp(1, 256) as u32
                }
                None => 16,
            };
            let entry_type = match obj.get("type") {
                Some(v) => match v.as_str() {
                    Some("sound") => SoundEntryType::Sound,
                    Some("event") => SoundEntryType::Event,
                    _ => {
                        return Err(format!(
                            "'type' in '{event_id}' must be \"sound\" or \"event\""
                        ));
                    }
                },
                None => SoundEntryType::Sound,
            };

            Ok(SoundEntry {
                name,
                volume,
                pitch,
                weight,
                stream,
                preload,
                attenuation_distance,
                entry_type,
            })
        }
        _ => Err(format!(
            "sound entry in '{event_id}' must be a string or object"
        )),
    }
}

// ---------------------------------------------------------------------------
// Minimal Zero-Dependency JSON Parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Array(Vec<JsonVal>),
    Object(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_object(&self) -> Option<&BTreeMap<String, JsonVal>> {
        match self {
            Self::Object(m) => Some(m),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Num(n) => Some(*n),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("JSON nesting depth exceeded".to_owned());
        }
        self.skip_ws();
        let b = self
            .peek()
            .ok_or_else(|| "unexpected end of JSON".to_owned())?;
        match b {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => self.expect_literal(b"true", JsonVal::Bool(true)),
            b'f' => self.expect_literal(b"false", JsonVal::Bool(false)),
            b'n' => self.expect_literal(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            other => Err(format!("unexpected JSON token '{}'", other as char)),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err("invalid JSON literal".to_owned())
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("expected '\"'".to_owned());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err("unterminated JSON string escape".to_owned());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.read_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return Err("unpaired UTF-16 high surrogate".to_owned());
                            }
                            self.pos += 2;
                            let low = self.read_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err("invalid UTF-16 low surrogate".to_owned());
                            }
                            let cp = 0x10000 + (((code - 0xD800) << 10) | (low - 0xDC00));
                            let ch = char::from_u32(cp)
                                .ok_or_else(|| "invalid Unicode scalar value".to_owned())?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return Err("unpaired UTF-16 low surrogate".to_owned());
                        } else if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("unknown JSON escape '\\{}'", esc as char)),
                }
            } else if b < 0x20 {
                return Err(format!("unescaped control character 0x{b:02x}"));
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                let start = self.pos - 1;
                while self.pos < self.bytes.len()
                    && self.bytes[self.pos] != b'"'
                    && self.bytes[self.pos] != b'\\'
                    && self.bytes[self.pos] >= 0x20
                {
                    self.pos += 1;
                }
                let chunk = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "invalid UTF-8 in JSON string".to_owned())?;
                out.push_str(chunk);
            }
        }
        Err("unterminated JSON string".to_owned())
    }

    fn read_hex4(&mut self) -> Result<u32, String> {
        let hex = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| "truncated \\u escape".to_owned())?;
        let hex_str =
            std::str::from_utf8(hex).map_err(|_| "invalid UTF-8 in \\u escape".to_owned())?;
        let code =
            u32::from_str_radix(hex_str, 16).map_err(|_| "invalid hex in \\u escape".to_owned())?;
        self.pos += 4;
        Ok(code)
    }

    fn parse_number(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err("leading zero in JSON number".to_owned());
                }
            }
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err("invalid JSON number".to_owned()),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err("expected digit after decimal point in JSON number".to_owned());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err("expected digit in JSON number exponent".to_owned());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid UTF-8 in JSON number".to_owned())?;
        let n = s
            .parse::<f64>()
            .map_err(|_| format!("invalid JSON number '{s}'"))?;
        if !n.is_finite() {
            return Err(format!("non-finite JSON number '{s}'"));
        }
        Ok(JsonVal::Num(n))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut out = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(out));
        }
        loop {
            out.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(out));
                }
                _ => return Err("expected ',' or ']' in JSON array".to_owned()),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("expected ':' after JSON object key".to_owned());
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(map));
                }
                _ => return Err("expected ',' or '}' in JSON object".to_owned()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mixed_string_and_object_entries_with_weighted_resolution() {
        let json = r#"{
            "block.stone.hit": {
                "subtitle": "subtitles.block.generic.hit",
                "sounds": [
                    "block/stone/hit1",
                    {
                        "name": "block/stone/hit2",
                        "volume": 0.8,
                        "pitch": 1.2,
                        "weight": 3,
                        "attenuation_distance": 24,
                        "stream": false,
                        "preload": true
                    }
                ]
            },
            "music.overworld.cherry_grove": {
                "sounds": [
                    { "name": "music/game/a_familiar_room", "stream": true, "volume": 0.4 }
                ]
            }
        }"#;

        let reg = SoundRegistry::parse_sounds_json(json).expect("valid sounds.json");
        let r1 = reg
            .resolve_sound_event("minecraft:block.stone.hit", 42)
            .expect("resolved");
        let r2 = reg
            .resolve_sound_event("block.stone.hit", 42)
            .expect("deterministic");
        assert_eq!(r1, r2);
        assert_eq!(r1.category, SoundCategory::Blocks);
        assert_eq!(r1.subtitle.as_deref(), Some("subtitles.block.generic.hit"));

        let mut seen = HashSet::new();
        for seed in 0..64 {
            let r = reg.resolve_sound_event("block.stone.hit", seed).unwrap();
            seen.insert(r.resource_path);
        }
        assert!(seen.contains("minecraft:sounds/block/stone/hit1.ogg"));
        assert!(seen.contains("minecraft:sounds/block/stone/hit2.ogg"));

        let music = reg
            .resolve_sound_event("music.overworld.cherry_grove", 0)
            .unwrap();
        assert!(music.stream);
        assert_eq!(music.category, SoundCategory::Music);
        assert_eq!(
            music.resource_path,
            "minecraft:sounds/music/game/a_familiar_room.ogg"
        );
    }

    #[test]
    fn resolves_nested_event_references_and_blocks_cycles() {
        let json = r#"{
            "entity.player.attack.strong": {
                "subtitle": "subtitles.entity.player.attack",
                "sounds": [
                    { "name": "entity.player.attack.base", "type": "event", "volume": 0.5, "pitch": 1.1 }
                ]
            },
            "entity.player.attack.base": {
                "sounds": [
                    { "name": "entity/player/attack/strong1", "volume": 0.8, "pitch": 0.9 }
                ]
            },
            "cycle.a": {
                "sounds": [{ "name": "cycle.b", "type": "event" }]
            },
            "cycle.b": {
                "sounds": [{ "name": "cycle.a", "type": "event" }]
            }
        }"#;

        let reg = SoundRegistry::parse_sounds_json(json).expect("valid");
        let res = reg
            .resolve_sound_event("entity.player.attack.strong", 7)
            .expect("nested resolved");
        assert_eq!(
            res.resource_path,
            "minecraft:sounds/entity/player/attack/strong1.ogg"
        );
        assert!((res.volume - 0.4).abs() < 1e-5);
        assert!((res.pitch - 0.99).abs() < 1e-5);
        assert_eq!(res.category, SoundCategory::Players);
        assert_eq!(
            res.subtitle.as_deref(),
            Some("subtitles.entity.player.attack")
        );

        // Cycle must safely return None without infinite recursion
        assert!(reg.resolve_sound_event("cycle.a", 0).is_none());
    }

    #[test]
    fn category_classification_and_malformed_json_errors() {
        assert_eq!(
            classify_sound_event("minecraft:weather.rain"),
            SoundCategory::Weather
        );
        assert_eq!(
            classify_sound_event("music_disc.pigstep"),
            SoundCategory::Records
        );
        assert_eq!(
            classify_sound_event("entity.warden.sonic_boom"),
            SoundCategory::Hostile
        );
        assert_eq!(
            classify_sound_event("entity.villager.ambient"),
            SoundCategory::Neutral
        );
        assert_eq!(classify_sound_event("ambient.cave"), SoundCategory::Ambient);
        assert_eq!(
            classify_sound_event("ui.button.click"),
            SoundCategory::Master
        );
        assert_eq!(classify_sound_event("voice.chat"), SoundCategory::Voice);
        assert_eq!(
            normalize_ogg_resource_path(":block/stone/hit1"),
            "minecraft:sounds/block/stone/hit1.ogg"
        );
        assert_eq!(
            normalize_ogg_resource_path("custom:fx/BOOM.OGG"),
            "custom:sounds/fx/BOOM.OGG"
        );
        assert_eq!(normalize_ogg_resource_path("minecraft:"), "");

        assert!(SoundRegistry::parse_sounds_json("").is_err());
        assert!(SoundRegistry::parse_sounds_json("[]").is_err());
        assert!(
            SoundRegistry::parse_sounds_json(
                r#"{"a": {"sounds": [{"name": "x", "type": "bad"}]}}"#
            )
            .is_err()
        );
        assert!(
            SoundRegistry::parse_sounds_json(r#"{"a": {"sounds": [{"name": "x", "weight": 0}]}}"#)
                .is_err()
        );
        assert!(
            SoundRegistry::parse_sounds_json(r#"{"a": {"sounds": [{"name": "x", "volume": 01}]}}"#)
                .is_err()
        );
        assert!(
            SoundRegistry::parse_sounds_json(r#"{"a": {"sounds": [{"name": "x", "volume": 1.}]}}"#)
                .is_err()
        );
        assert!(SoundRegistry::parse_sounds_json(r#"{"a": {"sounds": [""]}}"#).is_err());
        assert!(SoundRegistry::parse_sounds_json(r#"{"a": {"sounds": ["minecraft:"]}}"#).is_err());
    }

    #[test]
    fn n40_sounds_json_complex_variants_redirect_stream_subtitle() {
        let json = r#"{
            "block.amethyst_block.chime": {
                "subtitle": "subtitles.block.amethyst_block.chime",
                "sounds": [
                    { "name": "block/amethyst/chime1", "volume": 0.8, "pitch": 1.1, "weight": 3 },
                    { "name": "block/amethyst/chime2", "volume": 0.9, "pitch": 0.95, "weight": 1 }
                ]
            },
            "custom.chime_alias": {
                "subtitle": "subtitles.custom.chime",
                "sounds": [
                    { "name": "minecraft:block.amethyst_block.chime", "type": "event" }
                ]
            },
            "music.overworld.cherry_grove": {
                "sounds": [
                    { "name": "music/game/a_familiar_room", "stream": true, "volume": 0.4 }
                ]
            }
        }"#;
        let reg = SoundRegistry::parse_sounds_json(json).expect("valid sounds.json");
        assert_eq!(reg.len(), 3);
        assert_eq!(
            reg.subtitle_key("minecraft:block.amethyst_block.chime"),
            Some("subtitles.block.amethyst_block.chime")
        );
        // Weighted variant resolution via seed
        let mut saw_1 = false;
        let mut saw_2 = false;
        for seed in 0..32u64 {
            let r = reg
                .resolve_sound_event("minecraft:block.amethyst_block.chime", seed)
                .expect("resolved");
            if r.resource_path.contains("chime1") {
                saw_1 = true;
            }
            if r.resource_path.contains("chime2") {
                saw_2 = true;
            }
        }
        assert!(
            saw_1 && saw_2,
            "weighted variants should both be selectable"
        );

        // Event redirect preserves outer subtitle
        let redir = reg
            .resolve_sound_event("custom.chime_alias", 7)
            .expect("redirect resolved");
        assert!(redir.resource_path.contains("block/amethyst/chime"));
        assert_eq!(redir.subtitle.as_deref(), Some("subtitles.custom.chime"));

        // Streaming music flag
        let music = reg
            .resolve_sound_event("minecraft:music.overworld.cherry_grove", 0)
            .expect("music resolved");
        assert!(music.stream);
        assert!((music.volume - 0.4).abs() < 1e-4);

        // Asset index hash object parsing
        let h1 = "ab1234567890abcdef1234567890abcdef123456";
        let h2 = "cd99887766554433221100ffeeddccbbaa998877";
        let idx_json = format!(
            r#"{{
            "objects": {{
                "minecraft/sounds/dig/stone1.ogg": {{ "hash": "{h1}", "size": 4321 }},
                "minecraft/sounds.json": {{ "hash": "{h2}", "size": 99999 }},
                "bad/short.ogg": {{ "hash": "1234", "size": 10 }}
            }}
        }}"#
        );
        let objs = parse_asset_index_objects(&idx_json).expect("asset index");
        assert_eq!(
            objs.get("minecraft/sounds/dig/stone1.ogg")
                .map(String::as_str),
            Some(h1)
        );
        assert_eq!(
            objs.get("minecraft/sounds.json").map(String::as_str),
            Some(h2)
        );
        assert!(!objs.contains_key("bad/short.ogg"));
    }
}
