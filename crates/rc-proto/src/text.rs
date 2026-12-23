//! Pure-Rust Minecraft 1.21.4 (Protocol 769) Network NBT Text Component decoder.
//!
//! Modern Vanilla Java Edition servers send chat, titles, action bars, boss bar
//! names, and disconnect reasons as *anonymous Network NBT* (`TAG_String` or
//! `TAG_Compound` with `text`, `translate`, `with`, `extra`) rather than JSON.
//! This module decodes Network NBT into clean plain UTF-8 text (stripping legacy
//! `§` formatting codes) with automatic JSON/plain-string fallback and zero
//! external dependencies.

use crate::{ProtoError, read_string};

const TAG_END: u8 = 0;
const TAG_BYTE: u8 = 1;
const TAG_SHORT: u8 = 2;
const TAG_INT: u8 = 3;
const TAG_LONG: u8 = 4;
const TAG_FLOAT: u8 = 5;
const TAG_DOUBLE: u8 = 6;
const TAG_BYTE_ARRAY: u8 = 7;
const TAG_STRING: u8 = 8;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;
const TAG_INT_ARRAY: u8 = 11;
const TAG_LONG_ARRAY: u8 = 12;

fn read_u8(buf: &[u8], c: &mut usize) -> Result<u8, ProtoError> {
    if *c >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = buf[*c];
    *c += 1;
    Ok(v)
}

fn read_u16_be(buf: &[u8], c: &mut usize) -> Result<u16, ProtoError> {
    if *c + 2 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = u16::from_be_bytes([buf[*c], buf[*c + 1]]);
    *c += 2;
    Ok(v)
}

fn read_i32_be(buf: &[u8], c: &mut usize) -> Result<i32, ProtoError> {
    if *c + 4 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = i32::from_be_bytes([buf[*c], buf[*c + 1], buf[*c + 2], buf[*c + 3]]);
    *c += 4;
    Ok(v)
}

fn read_nbt_string(buf: &[u8], c: &mut usize) -> Result<String, ProtoError> {
    let len = read_u16_be(buf, c)? as usize;
    if *c + len > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let s = String::from_utf8_lossy(&buf[*c..*c + len]).into_owned();
    *c += len;
    Ok(s)
}

/// Strip legacy Minecraft `§<code>` formatting sequences.
pub fn strip_legacy_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            let _ = chars.next();
            continue;
        }
        out.push(ch);
    }
    out
}

/// Decode a single Network NBT Text Component at `buf[*c..]`, advancing `*c`.
pub fn read_nbt_text_component(buf: &[u8], c: &mut usize) -> Result<String, ProtoError> {
    let start = *c;
    if start >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let tag_type = read_u8(buf, c)?;
    let mut out = String::new();
    match tag_type {
        TAG_STRING => {
            out.push_str(&read_nbt_string(buf, c)?);
        }
        TAG_COMPOUND => {
            decode_compound_text(buf, c, &mut out, 0)?;
        }
        TAG_END => {}
        _ => {
            // Fallback: try VarInt length-prefixed string (JSON or plain text)
            *c = start;
            let raw = read_string(buf, c, 32767)?;
            return Ok(strip_legacy_codes(&extract_json_or_plain(&raw)));
        }
    }
    Ok(strip_legacy_codes(&out))
}

/// Best-effort decode for packets that may carry either Network NBT or a plain/JSON string.
pub fn decode_text_component_lossy(buf: &[u8], c: &mut usize) -> String {
    let start = *c;
    if let Ok(s) = read_nbt_text_component(buf, c) {
        if !s.is_empty() {
            return s;
        }
    }
    *c = start;
    if let Ok(s) = read_string(buf, c, 32767) {
        return strip_legacy_codes(&extract_json_or_plain(&s));
    }
    format!("<text {}B>", buf.len().saturating_sub(start))
}

fn decode_compound_text(
    buf: &[u8],
    c: &mut usize,
    out: &mut String,
    depth: u8,
) -> Result<(), ProtoError> {
    if depth > 16 {
        return Err(ProtoError::Io("NBT nesting too deep".to_owned()));
    }
    let mut primary_text = String::new();
    let mut translate_key = String::new();
    let mut translate_args: Vec<String> = Vec::new();
    let mut extra_text = String::new();

    loop {
        let tag = read_u8(buf, c)?;
        if tag == TAG_END {
            break;
        }
        let name = read_nbt_string(buf, c)?;
        match (name.as_str(), tag) {
            ("text" | "", TAG_STRING) => {
                primary_text.push_str(&read_nbt_string(buf, c)?);
            }
            ("translate", TAG_STRING) => {
                translate_key = read_nbt_string(buf, c)?;
            }
            ("extra", TAG_LIST) => {
                decode_text_list(buf, c, &mut extra_text, depth + 1)?;
            }
            ("with", TAG_LIST) => {
                decode_args_list(buf, c, &mut translate_args, depth + 1)?;
            }
            _ => {
                skip_nbt_payload(buf, c, tag, depth + 1)?;
            }
        }
    }

    if !primary_text.is_empty() {
        out.push_str(&primary_text);
    } else if !translate_key.is_empty() {
        out.push_str(&format_translation(&translate_key, &translate_args));
    }
    out.push_str(&extra_text);
    Ok(())
}

fn decode_text_list(
    buf: &[u8],
    c: &mut usize,
    out: &mut String,
    depth: u8,
) -> Result<(), ProtoError> {
    let elem_tag = read_u8(buf, c)?;
    let len = read_i32_be(buf, c)?.max(0) as usize;
    for _ in 0..len.min(256) {
        match elem_tag {
            TAG_STRING => out.push_str(&read_nbt_string(buf, c)?),
            TAG_COMPOUND => decode_compound_text(buf, c, out, depth + 1)?,
            _ => skip_nbt_payload(buf, c, elem_tag, depth + 1)?,
        }
    }
    Ok(())
}

fn decode_args_list(
    buf: &[u8],
    c: &mut usize,
    args: &mut Vec<String>,
    depth: u8,
) -> Result<(), ProtoError> {
    let elem_tag = read_u8(buf, c)?;
    let len = read_i32_be(buf, c)?.max(0) as usize;
    for _ in 0..len.min(32) {
        let mut s = String::new();
        match elem_tag {
            TAG_STRING => s = read_nbt_string(buf, c)?,
            TAG_COMPOUND => decode_compound_text(buf, c, &mut s, depth + 1)?,
            _ => skip_nbt_payload(buf, c, elem_tag, depth + 1)?,
        }
        args.push(s);
    }
    Ok(())
}

fn skip_nbt_payload(buf: &[u8], c: &mut usize, tag: u8, depth: u8) -> Result<(), ProtoError> {
    if depth > 24 {
        return Err(ProtoError::Io("NBT skip depth exceeded".to_owned()));
    }
    let advance = |buf: &[u8], c: &mut usize, n: usize| -> Result<(), ProtoError> {
        let end = c.checked_add(n).ok_or(ProtoError::UnexpectedEof)?;
        if end > buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        *c = end;
        Ok(())
    };
    match tag {
        TAG_END => Ok(()),
        TAG_BYTE => advance(buf, c, 1),
        TAG_SHORT => advance(buf, c, 2),
        TAG_INT | TAG_FLOAT => advance(buf, c, 4),
        TAG_LONG | TAG_DOUBLE => advance(buf, c, 8),
        TAG_BYTE_ARRAY => {
            let n = read_i32_be(buf, c)?.max(0) as usize;
            advance(buf, c, n)
        }
        TAG_STRING => {
            let n = read_u16_be(buf, c)? as usize;
            advance(buf, c, n)
        }
        TAG_LIST => {
            let elem_tag = read_u8(buf, c)?;
            let n_i32 = read_i32_be(buf, c)?;
            if n_i32 < 0 || (elem_tag == TAG_END && n_i32 > 0) || (n_i32 as usize) > buf.len().saturating_sub(*c) {
                return Err(ProtoError::Io("invalid NBT list length".to_owned()));
            }
            let n = n_i32 as usize;
            for _ in 0..n {
                skip_nbt_payload(buf, c, elem_tag, depth + 1)?;
            }
            Ok(())
        }
        TAG_COMPOUND => loop {
            let t = read_u8(buf, c)?;
            if t == TAG_END {
                return Ok(());
            }
            let name_len = read_u16_be(buf, c)? as usize;
            advance(buf, c, name_len)?;
            skip_nbt_payload(buf, c, t, depth + 1)?;
        },
        TAG_INT_ARRAY => {
            let n = read_i32_be(buf, c)?.max(0) as usize;
            let bytes = n.checked_mul(4).ok_or(ProtoError::UnexpectedEof)?;
            advance(buf, c, bytes)
        }
        TAG_LONG_ARRAY => {
            let n = read_i32_be(buf, c)?.max(0) as usize;
            let bytes = n.checked_mul(8).ok_or(ProtoError::UnexpectedEof)?;
            advance(buf, c, bytes)
        }
        _ => Err(ProtoError::Io(format!("unknown NBT tag {tag}"))),
    }
}

fn format_translation(key: &str, args: &[String]) -> String {
    match key {
        "chat.type.text" if args.len() >= 2 => format!("<{}> {}", args[0], args[1]),
        "multiplayer.player.joined" if !args.is_empty() => format!("{} joined the game", args[0]),
        "multiplayer.player.left" if !args.is_empty() => format!("{} left the game", args[0]),
        "death.attack.fall" if !args.is_empty() => format!("{} hit the ground too hard", args[0]),
        "death.attack.mob" if args.len() >= 2 => format!("{} was slain by {}", args[0], args[1]),
        "death.attack.player" if args.len() >= 2 => format!("{} was slain by {}", args[0], args[1]),
        _ if args.is_empty() => key.to_owned(),
        _ => format!("{key} ({})", args.join(", ")),
    }
}

fn extract_json_or_plain(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        if let Some(pos) = trimmed.find("\"text\"") {
            let rest = &trimmed[pos + 6..];
            if let Some(q1) = rest.find('"') {
                let after = &rest[q1 + 1..];
                if let Some(q2) = after.find('"') {
                    return after[..q2].to_owned();
                }
            }
        }
    }
    trimmed.to_owned()
}


/// A colored text run decoded from Minecraft `§0`–`§f` formatting codes.
#[derive(Clone, Debug, PartialEq)]
pub struct StyledSpan {
    pub text: String,
    pub color: [f32; 4],
}

/// Map a Minecraft legacy color code (`0`–`9`, `a`–`f`) to linear-friendly RGBA.
pub fn mc_color_from_code(code: char, alpha: f32) -> Option<[f32; 4]> {
    let rgb = match code.to_ascii_lowercase() {
        '0' => [0.05, 0.05, 0.05], // Black
        '1' => [0.00, 0.00, 0.67], // Dark Blue
        '2' => [0.00, 0.67, 0.00], // Dark Green
        '3' => [0.00, 0.67, 0.67], // Dark Aqua
        '4' => [0.67, 0.00, 0.00], // Dark Red
        '5' => [0.67, 0.00, 0.67], // Dark Purple
        '6' => [1.00, 0.67, 0.00], // Gold
        '7' => [0.67, 0.67, 0.67], // Gray
        '8' => [0.33, 0.33, 0.33], // Dark Gray
        '9' => [0.33, 0.33, 1.00], // Blue
        'a' => [0.33, 1.00, 0.33], // Green
        'b' => [0.33, 1.00, 1.00], // Aqua
        'c' => [1.00, 0.33, 0.33], // Red
        'd' => [1.00, 0.33, 1.00], // Light Purple
        'e' => [1.00, 1.00, 0.33], // Yellow
        'f' => [1.00, 1.00, 1.00], // White
        _ => return None,
    };
    Some([rgb[0], rgb[1], rgb[2], alpha])
}

/// Split a string containing `§<code>` sequences into colored spans.
pub fn parse_colored_spans(raw: &str, default_color: [f32; 4]) -> Vec<StyledSpan> {
    let mut spans = Vec::new();
    let mut cur_color = default_color;
    let mut cur = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            if let Some(code) = chars.next() {
                if code.eq_ignore_ascii_case(&'r') {
                    if !cur.is_empty() {
                        spans.push(StyledSpan { text: std::mem::take(&mut cur), color: cur_color });
                    }
                    cur_color = default_color;
                } else if let Some(col) = mc_color_from_code(code, default_color[3]) {
                    if !cur.is_empty() {
                        spans.push(StyledSpan { text: std::mem::take(&mut cur), color: cur_color });
                    }
                    cur_color = col;
                }
                continue;
            }
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        spans.push(StyledSpan { text: cur, color: cur_color });
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_nbt_str(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as u16).to_be_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    #[test]
    fn decodes_nbt_string_and_strips_legacy_codes() {
        let mut buf = vec![TAG_STRING];
        push_nbt_str(&mut buf, "§aWelcome §lSteve!");
        let mut c = 0;
        let out = read_nbt_text_component(&buf, &mut c).unwrap();
        assert_eq!(out, "Welcome Steve!");
        assert_eq!(c, buf.len());
    }

    #[test]
    fn decodes_nbt_compound_with_extra_and_translation() {
        let mut buf = vec![TAG_COMPOUND];
        // translate = "multiplayer.player.joined"
        buf.push(TAG_STRING);
        push_nbt_str(&mut buf, "translate");
        push_nbt_str(&mut buf, "multiplayer.player.joined");
        // with = ["Alex"]
        buf.push(TAG_LIST);
        push_nbt_str(&mut buf, "with");
        buf.push(TAG_STRING);
        buf.extend_from_slice(&1i32.to_be_bytes());
        push_nbt_str(&mut buf, "Alex");
        // extra = [{"text": " [VIP]"}]
        buf.push(TAG_LIST);
        push_nbt_str(&mut buf, "extra");
        buf.push(TAG_COMPOUND);
        buf.extend_from_slice(&1i32.to_be_bytes());
        buf.push(TAG_STRING);
        push_nbt_str(&mut buf, "text");
        push_nbt_str(&mut buf, " [VIP]");
        buf.push(TAG_END);
        buf.push(TAG_END);

        let mut c = 0;
        let out = read_nbt_text_component(&buf, &mut c).unwrap();
        assert_eq!(out, "Alex joined the game [VIP]");
    }
}

/// Interactive Vanilla Chat `clickEvent` action decoded from JSON/text components.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ChatClickAction {
    RunCommand(String),
    SuggestCommand(String),
    CopyToClipboard(String),
    OpenUrl(String),
}

/// Extract a Vanilla `clickEvent` (`action` + `value`) from a JSON chat component string.
pub fn extract_click_action(raw_json: &str) -> Option<ChatClickAction> {
    let idx = raw_json.find("\"clickEvent\"")?;
    let sub = &raw_json[idx..];
    let action = extract_json_str_field(sub, "action")?;
    let value = extract_json_str_field(sub, "value")?;
    match action.as_str() {
        "run_command" => Some(ChatClickAction::RunCommand(value)),
        "suggest_command" => Some(ChatClickAction::SuggestCommand(value)),
        "copy_to_clipboard" => Some(ChatClickAction::CopyToClipboard(value)),
        "open_url" => Some(ChatClickAction::OpenUrl(value)),
        _ => None,
    }
}

fn extract_json_str_field(s: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = s.find(&needle)? + needle.len();
    let rest = s[pos..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}
