//! Hardened, zero-dependency RFC 8259 JSON parser shared across `rc-world`, `rc-data`,
//! `rc-mesh`, and `rc-app`.
//!
//! Features:
//! - Strict recursion depth cap (`MAX_JSON_DEPTH = 64`) to prevent stack-overflow DoS on
//!   malicious server resource packs, font definitions, or block/item models.
//! - Full `\uXXXX` and UTF-16 surrogate pair (`\uD800`..`\uDBFF` + `\uDC00`..`\uDFFF`) decoding.
//! - Optional UTF-8 BOM tolerance and trailing-token rejection.

use std::collections::BTreeMap;

/// Maximum nesting depth for JSON arrays and objects.
pub const MAX_JSON_DEPTH: usize = 64;

/// Minimal owned JSON value tree shared across resource-pack, model, shader-meta, and font loaders.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Array(Vec<JsonVal>),
    Object(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    #[inline]
    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonVal>> {
        match self {
            Self::Object(m) => Some(m),
            _ => None,
        }
    }

    #[inline]
    pub fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }

    #[inline]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    #[inline]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Num(n) => Some(*n),
            _ => None,
        }
    }

    #[inline]
    pub fn as_f32(&self) -> Option<f32> {
        self.as_f64().map(|n| n as f32)
    }

    #[inline]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    #[inline]
    pub fn get(&self, key: &str) -> Option<&JsonVal> {
        self.as_object()?.get(key)
    }

    #[inline]
    pub fn as_vec3(&self) -> Option<[f32; 3]> {
        let a = self.as_array()?;
        if a.len() >= 3 {
            Some([a[0].as_f32()?, a[1].as_f32()?, a[2].as_f32()?])
        } else {
            None
        }
    }

    #[inline]
    pub fn as_vec4(&self) -> Option<[f32; 4]> {
        let a = self.as_array()?;
        if a.len() >= 4 {
            Some([
                a[0].as_f32()?,
                a[1].as_f32()?,
                a[2].as_f32()?,
                a[3].as_f32()?,
            ])
        } else {
            None
        }
    }
}

/// Parse an RFC 8259 JSON string into a [`JsonVal`] with strict depth limiting.
pub fn parse_json(src: &str) -> Result<JsonVal, String> {
    let trimmed = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut p = JsonParser {
        bytes: trimmed.as_bytes(),
        pos: 0,
        depth: 0,
    };
    p.skip_ws();
    let val = p.parse_value()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(format!("trailing characters at byte {}", p.pos));
    }
    Ok(val)
}

/// Convenience wrapper returning `Option<JsonVal>`.
#[inline]
pub fn parse_json_opt(src: &str) -> Option<JsonVal> {
    parse_json(src).ok()
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    #[inline]
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    #[inline]
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(JsonVal::Str),
            Some(b't') => self.expect_lit(b"true").map(|()| JsonVal::Bool(true)),
            Some(b'f') => self.expect_lit(b"false").map(|()| JsonVal::Bool(false)),
            Some(b'n') => self.expect_lit(b"null").map(|()| JsonVal::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(c) => Err(format!("unexpected byte 0x{c:02X} at {}", self.pos)),
            None => Err("unexpected end of JSON".to_owned()),
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("invalid JSON literal at byte {}", self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("expected '\"' at byte {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self
                    .bytes
                    .get(self.pos)
                    .ok_or_else(|| "unterminated escape in JSON string".to_owned())?;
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
                        if (0xD800..=0xDBFF).contains(&code)
                            && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                        {
                            self.pos += 2;
                            let low = self.read_hex4()?;
                            if (0xDC00..=0xDFFF).contains(&low) {
                                let cp = 0x10000
                                    + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                            } else {
                                out.push(char::REPLACEMENT_CHARACTER);
                            }
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        } else {
                            out.push(char::REPLACEMENT_CHARACTER);
                        }
                    }
                    other => {
                        return Err(format!(
                            "invalid escape '\\{}' at byte {}",
                            other as char, self.pos
                        ));
                    }
                }
            } else if b < 0x20 {
                return Err(format!(
                    "unescaped control byte 0x{b:02X} at byte {}",
                    self.pos
                ));
            } else {
                let start = self.pos;
                while self.pos < self.bytes.len() {
                    let cur = self.bytes[self.pos];
                    if cur == b'"' || cur == b'\\' || cur < 0x20 {
                        break;
                    }
                    self.pos += 1;
                }
                let s = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| format!("invalid UTF-8 in JSON string at byte {start}"))?;
                out.push_str(s);
            }
        }
        Err("unterminated JSON string".to_owned())
    }

    fn read_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\uXXXX escape".to_owned());
        }
        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "invalid UTF-8 in \\uXXXX escape".to_owned())?;
        self.pos += 4;
        u16::from_str_radix(hex, 16).map_err(|_| format!("invalid hex escape '\\u{hex}'"))
    }

    fn parse_number(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(format!("invalid JSON number at byte {start}")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return Err(format!("invalid fraction in JSON number at byte {start}"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err(format!("invalid exponent in JSON number at byte {start}"));
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| format!("invalid UTF-8 in JSON number at byte {start}"))?;
        let n = s
            .parse::<f64>()
            .map_err(|_| format!("failed to parse JSON number `{s}`"))?;
        Ok(JsonVal::Num(n))
    }

    fn parse_array(&mut self) -> Result<JsonVal, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err("JSON nesting depth exceeded".to_owned());
        }
        self.depth += 1;
        self.pos += 1; // '['
        let mut arr = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonVal::Array(arr));
        }
        loop {
            let v = self.parse_value()?;
            arr.push(v);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Array(arr));
                }
                _ => {
                    self.depth -= 1;
                    return Err(format!("expected ',' or ']' at byte {}", self.pos));
                }
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonVal, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err("JSON nesting depth exceeded".to_owned());
        }
        self.depth += 1;
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonVal::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                self.depth -= 1;
                return Err(format!("expected ':' at byte {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonVal::Object(map));
                }
                _ => {
                    self.depth -= 1;
                    return Err(format!("expected ',' or '}}' at byte {}", self.pos));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_json_and_utf16_surrogate_pairs() {
        let src = "\u{feff}{\"emoji\":\"\\uD83D\\uDE00\",\"vec\":[1.5,-2,3.25],\"ok\":true,\"nil\":null}";
        let val = parse_json(src).expect("valid json");
        assert_eq!(val.get("emoji").and_then(JsonVal::as_str), Some("😀"));
        assert_eq!(val.get("vec").and_then(JsonVal::as_vec3), Some([1.5, -2.0, 3.25]));
        assert_eq!(val.get("ok").and_then(JsonVal::as_bool), Some(true));
        assert_eq!(val.get("nil"), Some(&JsonVal::Null));
    }

    #[test]
    fn rejects_excessive_nesting_depth_without_stack_overflow() {
        let deep = format!("{}{}", "[".repeat(MAX_JSON_DEPTH + 4), "]".repeat(MAX_JSON_DEPTH + 4));
        let err = parse_json(&deep).expect_err("must reject excessive nesting");
        assert!(err.contains("depth"), "unexpected error: {err}");
    }

    #[test]
    fn rejects_trailing_garbage_and_invalid_escapes() {
        assert!(parse_json("{\"a\":1} trailing").is_err());
        assert!(parse_json("{\"a\":\"\\q\"}").is_err());
        assert!(parse_json("{\"a\":1.}").is_err());
    }
}
