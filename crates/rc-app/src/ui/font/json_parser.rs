//! Resource-pack Minecraft font JSON definition parser (`assets/minecraft/font/*.json`).

/// F24 (v104): Parsed provider entry from a resource-pack `font/default.json`.
#[derive(Clone, Debug, PartialEq)]
pub enum FontProviderDef {
    Space {
        advances: Vec<(char, f32)>,
    },
    Bitmap {
        file: String,
        ascent: f32,
        height: f32,
        chars: Vec<String>,
    },
}

/// F24 (v104): Parsed resource-pack font definition (`assets/minecraft/font/default.json`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedFontDefinition {
    pub providers: Vec<FontProviderDef>,
    pub skipped_providers: usize,
}

/// F24 (v104): Installation summary returned after applying `font/default.json` providers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontInstallReport {
    pub bitmap_glyphs: usize,
    pub space_glyphs: usize,
    pub missing_textures: Vec<String>,
}

/// Convert a Minecraft font `bitmap.file` resource location (e.g. `"minecraft:font/icons.png"`,
/// `"custom:hud/badges.png"`, or `"font/icons.png"`) into a resource-pack archive relative path.
pub fn font_bitmap_resource_path(file_ref: &str) -> String {
    let trimmed = file_ref.trim();
    let (ns, raw_path) = match trimmed.split_once(':') {
        Some((ns, p)) if !ns.is_empty() => (ns, p),
        _ => ("minecraft", trimmed),
    };
    let clean = raw_path.trim_start_matches('/');
    if clean.ends_with(".png") {
        format!("assets/{ns}/textures/{clean}")
    } else {
        format!("assets/{ns}/textures/{clean}.png")
    }
}

#[derive(Clone, Debug)]
enum FontJsonValue {
    Null,
    Bool,
    Number(f64),
    String(String),
    Array(Vec<FontJsonValue>),
    Object(Vec<(String, FontJsonValue)>),
}

impl FontJsonValue {
    fn get(&self, key: &str) -> Option<&FontJsonValue> {
        let FontJsonValue::Object(entries) = self else {
            return None;
        };
        entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn as_array(&self) -> Option<&[FontJsonValue]> {
        match self {
            FontJsonValue::Array(arr) => Some(arr),
            _ => None,
        }
    }

    fn as_object(&self) -> Option<&[(String, FontJsonValue)]> {
        match self {
            FontJsonValue::Object(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            FontJsonValue::String(s) => Some(s),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            FontJsonValue::Number(n) => Some(*n),
            _ => None,
        }
    }
}

struct FontJsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> FontJsonParser<'a> {
    fn parse(input: &'a str) -> Result<FontJsonValue, String> {
        let mut p = Self {
            bytes: input.as_bytes(),
            pos: 0,
        };
        let val = p.parse_value()?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(format!("trailing characters at byte {}", p.pos));
        }
        Ok(val)
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<FontJsonValue, String> {
        self.skip_ws();
        let b = self
            .peek()
            .ok_or_else(|| format!("unexpected EOF at byte {}", self.pos))?;
        match b {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(FontJsonValue::String),
            b't' => self.expect_literal(b"true", FontJsonValue::Bool),
            b'f' => self.expect_literal(b"false", FontJsonValue::Bool),
            b'n' => self.expect_literal(b"null", FontJsonValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(format!("unexpected byte 0x{b:02X} at byte {}", self.pos)),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], out: FontJsonValue) -> Result<FontJsonValue, String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(out)
        } else {
            Err(format!("invalid literal at byte {}", self.pos))
        }
    }

    fn parse_object(&mut self) -> Result<FontJsonValue, String> {
        self.pos += 1; // '{'
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(FontJsonValue::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(format!("expected object key string at byte {}", self.pos));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("expected ':' after key at byte {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(FontJsonValue::Object(entries));
                }
                _ => return Err(format!("expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }

    fn parse_array(&mut self) -> Result<FontJsonValue, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(FontJsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(FontJsonValue::Array(items));
                }
                _ => return Err(format!("expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err(format!("truncated \\u escape at byte {}", self.pos));
        }
        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| format!("invalid UTF-8 in \\u escape at byte {}", self.pos))?;
        let val = u16::from_str_radix(hex, 16)
            .map_err(|_| format!("invalid hex '{hex}' in \\u escape at byte {}", self.pos))?;
        self.pos += 4;
        Ok(val)
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.pos += 1; // opening '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            match b {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    let esc = self
                        .peek()
                        .ok_or_else(|| format!("unterminated escape at byte {}", self.pos))?;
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
                            let hi = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&hi) {
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return Err(format!(
                                        "unpaired high surrogate 0x{hi:04X} at byte {}",
                                        self.pos
                                    ));
                                }
                                self.pos += 2;
                                let lo = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&lo) {
                                    return Err(format!(
                                        "invalid low surrogate 0x{lo:04X} at byte {}",
                                        self.pos
                                    ));
                                }
                                let cp =
                                    0x10000 + (((hi as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00));
                                let ch = char::from_u32(cp)
                                    .ok_or_else(|| format!("invalid Unicode scalar 0x{cp:X}"))?;
                                out.push(ch);
                            } else {
                                let ch = char::from_u32(hi as u32)
                                    .ok_or_else(|| format!("invalid Unicode scalar 0x{hi:04X}"))?;
                                out.push(ch);
                            }
                        }
                        other => {
                            return Err(format!(
                                "invalid escape '\\{}' at byte {}",
                                other as char, self.pos
                            ));
                        }
                    }
                }
                0x00..=0x1F => {
                    return Err(format!(
                        "unescaped control char 0x{b:02X} at byte {}",
                        self.pos
                    ));
                }
                _ => {
                    let rest = std::str::from_utf8(&self.bytes[self.pos..])
                        .map_err(|_| format!("invalid UTF-8 at byte {}", self.pos))?;
                    let ch = rest
                        .chars()
                        .next()
                        .ok_or_else(|| "unexpected EOF".to_owned())?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
        Err("unterminated JSON string".to_owned())
    }

    fn parse_number(&mut self) -> Result<FontJsonValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digit_start = self.pos;
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
        if self.pos == digit_start {
            return Err(format!("invalid number at byte {start}"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err(format!("invalid fractional number at byte {start}"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(format!("invalid exponent in number at byte {start}"));
            }
        }
        let num_str = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| format!("invalid number UTF-8 at byte {start}"))?;
        let val: f64 = num_str
            .parse()
            .map_err(|e| format!("failed to parse number '{num_str}': {e}"))?;
        Ok(FontJsonValue::Number(val))
    }
}

/// F24 (v104): Parse resource-pack `font/default.json`, extracting `bitmap` and `space` providers
/// (including negative advances and Private Use Area U+E000..U+F8FF server icon font sheets).
pub fn parse_font_definition_json(json_str: &str) -> Result<ParsedFontDefinition, String> {
    let root =
        FontJsonParser::parse(json_str).map_err(|e| format!("failed to parse font JSON: {e}"))?;
    let providers_val = root
        .get("providers")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "font JSON missing top-level 'providers' array".to_owned())?;

    let mut out = ParsedFontDefinition::default();
    for (idx, item) in providers_val.iter().enumerate() {
        let Some(kind) = item.get("type").and_then(|v| v.as_str()) else {
            log::warn!("[font] provider[{idx}] missing string 'type'; skipping");
            out.skipped_providers += 1;
            continue;
        };
        match kind {
            "space" => {
                let Some(adv_map) = item.get("advances").and_then(|v| v.as_object()) else {
                    log::warn!("[font] space provider[{idx}] missing 'advances' object; skipping");
                    out.skipped_providers += 1;
                    continue;
                };
                let mut advances = Vec::with_capacity(adv_map.len());
                for (k, v) in adv_map {
                    let mut chars_it = k.chars();
                    let Some(ch) = chars_it.next() else {
                        continue;
                    };
                    if chars_it.next().is_some() {
                        log::warn!(
                            "[font] space provider[{idx}] key '{k}' is not a single codepoint; skipping"
                        );
                        continue;
                    }
                    let Some(adv) = v.as_f64().map(|x| x as f32).filter(|x| x.is_finite()) else {
                        log::warn!(
                            "[font] space provider[{idx}] key '{k}' has non-numeric advance; skipping"
                        );
                        continue;
                    };
                    advances.push((ch, adv));
                }
                if !advances.is_empty() {
                    out.providers.push(FontProviderDef::Space { advances });
                }
            }
            "bitmap" => {
                let Some(file) = item
                    .get("file")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    log::warn!("[font] bitmap provider[{idx}] missing non-empty 'file'; skipping");
                    out.skipped_providers += 1;
                    continue;
                };
                let height = item
                    .get("height")
                    .and_then(|v| v.as_f64())
                    .map(|x| x as f32)
                    .filter(|x| x.is_finite() && *x > 0.0)
                    .unwrap_or(8.0);
                let raw_ascent = item
                    .get("ascent")
                    .and_then(|v| v.as_f64())
                    .map(|x| x as f32)
                    .filter(|x| x.is_finite())
                    .unwrap_or(7.0);
                let ascent = if raw_ascent > height {
                    log::warn!(
                        "[font] bitmap provider[{idx}] '{file}' has ascent ({raw_ascent}) > height ({height}); clamping to height"
                    );
                    height
                } else {
                    raw_ascent
                };
                let Some(chars_arr) = item.get("chars").and_then(|v| v.as_array()) else {
                    log::warn!(
                        "[font] bitmap provider[{idx}] '{file}' missing 'chars' array; skipping"
                    );
                    out.skipped_providers += 1;
                    continue;
                };
                let mut rows = Vec::with_capacity(chars_arr.len());
                let mut expected_cols: Option<usize> = None;
                let mut valid = true;
                for row_v in chars_arr {
                    let Some(s) = row_v.as_str() else {
                        valid = false;
                        break;
                    };
                    let col_cnt = s.chars().count();
                    if col_cnt == 0 {
                        valid = false;
                        break;
                    }
                    if let Some(exp) = expected_cols {
                        if col_cnt != exp {
                            log::warn!(
                                "[font] bitmap provider[{idx}] '{file}' has ragged row width ({col_cnt} != {exp}); skipping"
                            );
                            valid = false;
                            break;
                        }
                    } else {
                        expected_cols = Some(col_cnt);
                    }
                    rows.push(s.to_owned());
                }
                if !valid || rows.is_empty() {
                    out.skipped_providers += 1;
                    continue;
                }
                out.providers.push(FontProviderDef::Bitmap {
                    file: file.to_owned(),
                    ascent,
                    height,
                    chars: rows,
                });
            }
            _ => {
                out.skipped_providers += 1;
            }
        }
    }
    Ok(out)
}
