//! Minecraft Java Edition `26.4.1` (Protocol 779) Rich Text Component parser
//! (JSON + Network Anonymous NBT), style inheritance flattener (`#RRGGBB` truecolor,
//! `§` legacy codes, `shadow_color`, `translate` placeholders), and pixel-width wrapper.
//!
//! Zero external dependencies; enforces strict recursion depth bounds (`MAX_COMPONENT_DEPTH`).

use std::collections::BTreeMap;

/// Maximum allowed nesting depth for JSON / NBT text components to prevent stack overflow.
pub const MAX_COMPONENT_DEPTH: usize = 32;

/// Rich-text click action attached to a [`TextComponent`] / [`StyledTextSpan`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClickEvent {
    OpenUrl(String),
    RunCommand(String),
    SuggestCommand(String),
    CopyToClipboard(String),
}

/// Rich-text hover tooltip payload attached to a [`TextComponent`] / [`StyledTextSpan`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HoverEvent {
    ShowText(String),
    ShowItem {
        id: String,
        count: Option<i32>,
    },
    ShowEntity {
        name: Option<String>,
        entity_type: String,
        uuid: Option<String>,
    },
}

/// Optional style overrides attached to a [`TextComponent`] node.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TextStyle {
    /// Foreground sRGB RGBA8 color (alpha 255 by default).
    pub color: Option<[u8; 4]>,
    /// Optional 1.21.4+ shadow color override (sRGB RGBA8).
    pub shadow_color: Option<[u8; 4]>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underlined: Option<bool>,
    pub strikethrough: Option<bool>,
    pub obfuscated: Option<bool>,
    pub click_event: Option<ClickEvent>,
    pub hover_event: Option<HoverEvent>,
}

impl TextStyle {
    /// Merge `self` over `parent`, inheriting any unset fields from `parent`.
    #[inline]
    pub fn inherit_from(&self, parent: &Self) -> Self {
        Self {
            color: self.color.or(parent.color),
            shadow_color: self.shadow_color.or(parent.shadow_color),
            bold: self.bold.or(parent.bold),
            italic: self.italic.or(parent.italic),
            underlined: self.underlined.or(parent.underlined),
            strikethrough: self.strikethrough.or(parent.strikethrough),
            obfuscated: self.obfuscated.or(parent.obfuscated),
            click_event: self
                .click_event
                .clone()
                .or_else(|| parent.click_event.clone()),
            hover_event: self
                .hover_event
                .clone()
                .or_else(|| parent.hover_event.clone()),
        }
    }
}

/// Core text payload of a [`TextComponent`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TextContent {
    Literal(String),
    Translate {
        key: String,
        fallback: Option<String>,
        with: Vec<TextComponent>,
    },
    Keybind(String),
}

/// Parsed Minecraft rich text component tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextComponent {
    pub content: TextContent,
    pub style: TextStyle,
    pub extra: Vec<TextComponent>,
}

impl TextComponent {
    pub fn literal(text: impl Into<String>) -> Self {
        Self {
            content: TextContent::Literal(text.into()),
            style: TextStyle::default(),
            extra: Vec::new(),
        }
    }

    pub fn with_color(mut self, rgb: [u8; 3]) -> Self {
        self.style.color = Some([rgb[0], rgb[1], rgb[2], 255]);
        self
    }

    pub fn with_italic(mut self, italic: bool) -> Self {
        self.style.italic = Some(italic);
        self
    }

    pub fn with_bold(mut self, bold: bool) -> Self {
        self.style.bold = Some(bold);
        self
    }
}

/// Flattened, render-ready styled text run for chat, tooltips, scoreboards, and boss bars.
#[derive(Clone, Debug, PartialEq)]
pub struct StyledTextSpan {
    pub text: String,
    pub color_srgb: [u8; 4],
    pub color_linear: [f32; 4],
    pub shadow_color_srgb: Option<[u8; 4]>,
    pub bold: bool,
    pub italic: bool,
    pub underlined: bool,
    pub strikethrough: bool,
    pub obfuscated: bool,
    pub click_event: Option<ClickEvent>,
    pub hover_event: Option<HoverEvent>,
}

impl StyledTextSpan {
    #[inline]
    pub fn from_resolved(text: String, style: &TextStyle) -> Self {
        let color_srgb = style.color.unwrap_or([255, 255, 255, 255]);
        Self {
            text,
            color_srgb,
            color_linear: srgb_rgba8_to_linear(color_srgb),
            shadow_color_srgb: style.shadow_color,
            bold: style.bold.unwrap_or(false),
            italic: style.italic.unwrap_or(false),
            underlined: style.underlined.unwrap_or(false),
            strikethrough: style.strikethrough.unwrap_or(false),
            obfuscated: style.obfuscated.unwrap_or(false),
            click_event: style.click_event.clone(),
            hover_event: style.hover_event.clone(),
        }
    }

    #[inline]
    fn same_style(&self, other: &Self) -> bool {
        self.color_srgb == other.color_srgb
            && self.shadow_color_srgb == other.shadow_color_srgb
            && self.bold == other.bold
            && self.italic == other.italic
            && self.underlined == other.underlined
            && self.strikethrough == other.strikethrough
            && self.obfuscated == other.obfuscated
            && self.click_event == other.click_event
            && self.hover_event == other.hover_event
    }
}

#[inline]
fn srgb_u8_to_linear(c: u8) -> f32 {
    let s = c as f32 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Convert sRGB RGBA8 to linear RGBA `[f32; 4]` using IEC 61966-2-1 EOTF.
#[inline]
pub fn srgb_rgba8_to_linear(rgba: [u8; 4]) -> [f32; 4] {
    [
        srgb_u8_to_linear(rgba[0]),
        srgb_u8_to_linear(rgba[1]),
        srgb_u8_to_linear(rgba[2]),
        rgba[3] as f32 / 255.0,
    ]
}

/// Parse a Vanilla color name (`"black"`..`"white"`) or 24-bit hex `"#RRGGBB"` into `[r, g, b, 255]`.
pub fn parse_vanilla_color(spec: &str) -> Option<[u8; 4]> {
    let s = spec.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let v = u32::from_str_radix(hex, 16).ok()?;
            return Some([
                ((v >> 16) & 0xFF) as u8,
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
                255,
            ]);
        }
        return None;
    }
    let rgb = match s.to_ascii_lowercase().as_str() {
        "black" => [0x00, 0x00, 0x00],
        "dark_blue" => [0x00, 0x00, 0xAA],
        "dark_green" => [0x00, 0xAA, 0x00],
        "dark_aqua" => [0x00, 0xAA, 0xAA],
        "dark_red" => [0xAA, 0x00, 0x00],
        "dark_purple" => [0xAA, 0x00, 0xAA],
        "gold" => [0xFF, 0xAA, 0x00],
        "gray" => [0xAA, 0xAA, 0xAA],
        "dark_gray" => [0x55, 0x55, 0x55],
        "blue" => [0x55, 0x55, 0xFF],
        "green" => [0x55, 0xFF, 0x55],
        "aqua" => [0x55, 0xFF, 0xFF],
        "red" => [0xFF, 0x55, 0x55],
        "light_purple" => [0xFF, 0x55, 0xFF],
        "yellow" => [0xFF, 0xFF, 0x55],
        "white" => [0xFF, 0xFF, 0xFF],
        _ => return None,
    };
    Some([rgb[0], rgb[1], rgb[2], 255])
}

#[inline]
fn legacy_color_from_code(c: char) -> Option<[u8; 4]> {
    let rgb = match c.to_ascii_lowercase() {
        '0' => [0x00, 0x00, 0x00],
        '1' => [0x00, 0x00, 0xAA],
        '2' => [0x00, 0xAA, 0x00],
        '3' => [0x00, 0xAA, 0xAA],
        '4' => [0xAA, 0x00, 0x00],
        '5' => [0xAA, 0x00, 0xAA],
        '6' => [0xFF, 0xAA, 0x00],
        '7' => [0xAA, 0xAA, 0xAA],
        '8' => [0x55, 0x55, 0x55],
        '9' => [0x55, 0x55, 0xFF],
        'a' => [0x55, 0xFF, 0x55],
        'b' => [0x55, 0xFF, 0xFF],
        'c' => [0xFF, 0x55, 0x55],
        'd' => [0xFF, 0x55, 0xFF],
        'e' => [0xFF, 0xFF, 0x55],
        'f' => [0xFF, 0xFF, 0xFF],
        _ => return None,
    };
    Some([rgb[0], rgb[1], rgb[2], 255])
}

#[inline]
fn unpack_argb_i32(v: i32) -> [u8; 4] {
    let u = v as u32;
    [
        ((u >> 16) & 0xFF) as u8,
        ((u >> 8) & 0xFF) as u8,
        (u & 0xFF) as u8,
        ((u >> 24) & 0xFF) as u8,
    ]
}

/// Flatten a [`TextComponent`] tree into styled spans with full parent-child inheritance,
/// `translate` placeholder substitution (`%s`, `%1$s`, `%%`), and legacy `§` formatting codes.
pub fn flatten_text_component(
    component: &TextComponent,
    translate_fn: &dyn Fn(&str) -> Option<String>,
) -> Vec<StyledTextSpan> {
    let mut out = Vec::new();
    flatten_recursive(component, &TextStyle::default(), translate_fn, 0, &mut out);
    out
}

/// Flatten a [`TextComponent`] tree with an explicit base style (e.g., tooltip rarity or lore style).
pub fn flatten_text_component_with_base_style(
    component: &TextComponent,
    base_style: &TextStyle,
    translate_fn: &dyn Fn(&str) -> Option<String>,
) -> Vec<StyledTextSpan> {
    let mut out = Vec::new();
    flatten_recursive(component, base_style, translate_fn, 0, &mut out);
    out
}

fn push_span_merged(out: &mut Vec<StyledTextSpan>, span: StyledTextSpan) {
    if span.text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.same_style(&span) {
            last.text.push_str(&span.text);
            return;
        }
    }
    out.push(span);
}

fn emit_literal_with_section_codes(
    text: &str,
    base_style: &TextStyle,
    out: &mut Vec<StyledTextSpan>,
) {
    if !text.contains('§') {
        push_span_merged(
            out,
            StyledTextSpan::from_resolved(text.to_owned(), base_style),
        );
        return;
    }

    let mut cur = base_style.clone();
    let mut buf = String::new();
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '§' {
            if let Some(&code) = chars.peek() {
                chars.next();
                if !buf.is_empty() {
                    push_span_merged(
                        out,
                        StyledTextSpan::from_resolved(std::mem::take(&mut buf), &cur),
                    );
                }
                if let Some(col) = legacy_color_from_code(code) {
                    // Per Vanilla StringDecomposer, a legacy color code resets formatting flags
                    cur.color = Some(col);
                    cur.bold = Some(false);
                    cur.italic = Some(false);
                    cur.underlined = Some(false);
                    cur.strikethrough = Some(false);
                    cur.obfuscated = Some(false);
                } else {
                    match code.to_ascii_lowercase() {
                        'l' => cur.bold = Some(true),
                        'o' => cur.italic = Some(true),
                        'n' => cur.underlined = Some(true),
                        'm' => cur.strikethrough = Some(true),
                        'k' => cur.obfuscated = Some(true),
                        'r' => cur = TextStyle::default(),
                        _ => {
                            // Unknown § code: preserve literally
                            buf.push('§');
                            buf.push(code);
                        }
                    }
                }
                continue;
            }
        }
        buf.push(ch);
    }

    if !buf.is_empty() {
        push_span_merged(out, StyledTextSpan::from_resolved(buf, &cur));
    }
}

fn flatten_recursive(
    comp: &TextComponent,
    parent_style: &TextStyle,
    translate_fn: &dyn Fn(&str) -> Option<String>,
    depth: usize,
    out: &mut Vec<StyledTextSpan>,
) {
    if depth > MAX_COMPONENT_DEPTH {
        return;
    }
    let resolved = comp.style.inherit_from(parent_style);

    match &comp.content {
        TextContent::Literal(s) => {
            emit_literal_with_section_codes(s, &resolved, out);
        }
        TextContent::Keybind(k) => {
            let label = translate_fn(k).unwrap_or_else(|| k.clone());
            emit_literal_with_section_codes(&label, &resolved, out);
        }
        TextContent::Translate {
            key,
            fallback,
            with,
        } => {
            let template = translate_fn(key)
                .or_else(|| fallback.clone())
                .unwrap_or_else(|| key.clone());
            expand_translation_template(&template, with, &resolved, translate_fn, depth, out);
        }
    }

    for child in &comp.extra {
        flatten_recursive(child, &resolved, translate_fn, depth + 1, out);
    }
}

fn expand_translation_template(
    template: &str,
    with: &[TextComponent],
    style: &TextStyle,
    translate_fn: &dyn Fn(&str) -> Option<String>,
    depth: usize,
    out: &mut Vec<StyledTextSpan>,
) {
    let bytes = template.as_bytes();
    let mut i = 0;
    let mut literal_start = 0;
    let mut next_auto_idx = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if next == b'%' {
                if i > literal_start {
                    emit_literal_with_section_codes(&template[literal_start..i], style, out);
                }
                emit_literal_with_section_codes("%", style, out);
                i += 2;
                literal_start = i;
                continue;
            }
            if next == b's' {
                if i > literal_start {
                    emit_literal_with_section_codes(&template[literal_start..i], style, out);
                }
                if let Some(arg) = with.get(next_auto_idx) {
                    flatten_recursive(arg, style, translate_fn, depth + 1, out);
                }
                next_auto_idx += 1;
                i += 2;
                literal_start = i;
                continue;
            }
            if next.is_ascii_digit() {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j + 1 < bytes.len() && bytes[j] == b'$' && bytes[j + 1] == b's' {
                    if let Ok(pos_1based) = template[i + 1..j].parse::<usize>() {
                        if pos_1based >= 1 {
                            if i > literal_start {
                                emit_literal_with_section_codes(
                                    &template[literal_start..i],
                                    style,
                                    out,
                                );
                            }
                            if let Some(arg) = with.get(pos_1based - 1) {
                                flatten_recursive(arg, style, translate_fn, depth + 1, out);
                            }
                            i = j + 2;
                            literal_start = i;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }

    if literal_start < template.len() {
        emit_literal_with_section_codes(&template[literal_start..], style, out);
    }
}

/// Wrap flattened [`StyledTextSpan`]s into visual lines constrained by `max_width` pixels.
///
/// `char_width_fn(ch, bold)` returns the pixel advance width of `ch`.
/// Handles explicit `\n` breaks, word-boundary wrapping, and long-token character splits.
pub fn wrap_styled_spans<F>(
    spans: &[StyledTextSpan],
    max_width: f32,
    char_width_fn: F,
) -> Vec<Vec<StyledTextSpan>>
where
    F: Fn(char, bool) -> f32,
{
    if spans.is_empty() {
        return Vec::new();
    }
    let limit = if max_width.is_finite() && max_width > 0.0 {
        max_width
    } else {
        f32::INFINITY
    };

    let mut lines: Vec<Vec<StyledTextSpan>> = Vec::new();
    let mut cur_line: Vec<StyledTextSpan> = Vec::new();
    let mut cur_width = 0.0f32;

    for span in spans {
        let mut run = String::new();
        for ch in span.text.chars() {
            if ch == '\n' {
                if !run.is_empty() {
                    let mut piece = span.clone();
                    piece.text = std::mem::take(&mut run);
                    push_span_merged(&mut cur_line, piece);
                }
                lines.push(std::mem::take(&mut cur_line));
                cur_width = 0.0;
                continue;
            }
            let raw_w = char_width_fn(ch, span.bold);
            let cw = if raw_w.is_finite() && raw_w > 0.0 {
                raw_w
            } else {
                0.0
            };

            if cur_width + cw > limit && (cur_width > 0.0 || !run.is_empty()) {
                if !run.is_empty() {
                    let mut piece = span.clone();
                    piece.text = std::mem::take(&mut run);
                    push_span_merged(&mut cur_line, piece);
                }
                // Search backwards across all spans on cur_line for the last word-break space
                let last_space = cur_line
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(si, s)| s.text.rfind(' ').map(|bi| (si, bi)));
                if let Some((si, bi)) = last_space {
                    let mut before_line: Vec<StyledTextSpan> = cur_line[..si].to_vec();
                    let split_span = &cur_line[si];
                    if bi > 0 {
                        let mut head = split_span.clone();
                        head.text = split_span.text[..bi].to_owned();
                        push_span_merged(&mut before_line, head);
                    }
                    let mut after_line: Vec<StyledTextSpan> = Vec::new();
                    if bi + 1 < split_span.text.len() {
                        let mut tail = split_span.clone();
                        tail.text = split_span.text[bi + 1..].to_owned();
                        push_span_merged(&mut after_line, tail);
                    }
                    for s in &cur_line[si + 1..] {
                        push_span_merged(&mut after_line, s.clone());
                    }
                    lines.push(before_line);
                    cur_line = after_line;
                    cur_width = cur_line
                        .iter()
                        .flat_map(|s| s.text.chars().map(move |c| (c, s.bold)))
                        .map(|(c, b)| {
                            let w = char_width_fn(c, b);
                            if w.is_finite() && w > 0.0 { w } else { 0.0 }
                        })
                        .sum();
                    if ch != ' ' {
                        if cur_width + cw > limit && cur_width > 0.0 {
                            lines.push(std::mem::take(&mut cur_line));
                            cur_width = 0.0;
                        }
                        run.push(ch);
                        cur_width += cw;
                    }
                } else {
                    lines.push(std::mem::take(&mut cur_line));
                    cur_width = 0.0;
                    if ch != ' ' {
                        run.push(ch);
                        cur_width = cw;
                    }
                }
            } else {
                run.push(ch);
                cur_width += cw;
            }
        }
        if !run.is_empty() {
            let mut piece = span.clone();
            piece.text = run;
            push_span_merged(&mut cur_line, piece);
        }
    }

    if !cur_line.is_empty() || lines.is_empty() {
        lines.push(cur_line);
    }
    lines
}

// ---------------------------------------------------------------------------
// JSON Text Component Parser
// ---------------------------------------------------------------------------

/// Parse a Minecraft JSON rich text component string (`String`, `Array`, or `Object`).
pub fn parse_text_component_json(json: &str) -> Result<TextComponent, String> {
    let mut parser = JsonParser::new(json);
    let val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err("trailing characters after text component JSON".to_owned());
    }
    json_val_to_component(&val, 0)
}

fn json_val_to_component(val: &JsonVal, depth: usize) -> Result<TextComponent, String> {
    if depth > MAX_COMPONENT_DEPTH {
        return Err("text component nesting depth exceeded".to_owned());
    }
    match val {
        JsonVal::Str(s) => Ok(TextComponent::literal(s.clone())),
        JsonVal::Bool(b) => Ok(TextComponent::literal(if *b { "true" } else { "false" })),
        JsonVal::Num(n) => Ok(TextComponent::literal(format!("{n}"))),
        JsonVal::Null => Ok(TextComponent::literal("")),
        JsonVal::Array(arr) => {
            if arr.is_empty() {
                return Ok(TextComponent::literal(""));
            }
            let mut root = json_val_to_component(&arr[0], depth + 1)?;
            for item in &arr[1..] {
                root.extra.push(json_val_to_component(item, depth + 1)?);
            }
            Ok(root)
        }
        JsonVal::Object(obj) => {
            let content = if let Some(t) = obj.get("text").and_then(JsonVal::as_str) {
                TextContent::Literal(t.to_owned())
            } else if let Some(k) = obj.get("translate").and_then(JsonVal::as_str) {
                let fallback = obj
                    .get("fallback")
                    .and_then(JsonVal::as_str)
                    .map(ToOwned::to_owned);
                let mut with = Vec::new();
                if let Some(arr) = obj.get("with").and_then(JsonVal::as_array) {
                    for item in arr {
                        with.push(json_val_to_component(item, depth + 1)?);
                    }
                }
                TextContent::Translate {
                    key: k.to_owned(),
                    fallback,
                    with,
                }
            } else if let Some(kb) = obj.get("keybind").and_then(JsonVal::as_str) {
                TextContent::Keybind(kb.to_owned())
            } else {
                TextContent::Literal(String::new())
            };

            let mut style = TextStyle::default();
            if let Some(c) = obj.get("color").and_then(JsonVal::as_str) {
                style.color = parse_vanilla_color(c);
            }
            if let Some(sc) = obj.get("shadow_color") {
                if let Some(n) = sc.as_f64() {
                    if n.is_finite() {
                        style.shadow_color = Some(unpack_argb_i32(n as i64 as i32));
                    }
                } else if let Some(arr) = sc.as_array() {
                    if arr.len() == 4 {
                        let to_u8 = |v: &JsonVal| -> u8 {
                            let f = v.as_f64().unwrap_or(0.0);
                            if f.is_finite() {
                                (f.clamp(0.0, 1.0) * 255.0).round() as u8
                            } else {
                                0
                            }
                        };
                        style.shadow_color = Some([
                            to_u8(&arr[0]),
                            to_u8(&arr[1]),
                            to_u8(&arr[2]),
                            to_u8(&arr[3]),
                        ]);
                    }
                }
            }
            style.bold = obj.get("bold").and_then(JsonVal::as_bool);
            style.italic = obj.get("italic").and_then(JsonVal::as_bool);
            style.underlined = obj.get("underlined").and_then(JsonVal::as_bool);
            style.strikethrough = obj.get("strikethrough").and_then(JsonVal::as_bool);
            style.obfuscated = obj.get("obfuscated").and_then(JsonVal::as_bool);
            if let Some(ce) = obj
                .get("click_event")
                .or_else(|| obj.get("clickEvent"))
                .and_then(JsonVal::as_object)
            {
                style.click_event = parse_click_event_json(ce);
            }
            if let Some(he) = obj
                .get("hover_event")
                .or_else(|| obj.get("hoverEvent"))
                .and_then(JsonVal::as_object)
            {
                style.hover_event = parse_hover_event_json(he, depth + 1);
            }

            let mut extra = Vec::new();
            if let Some(arr) = obj.get("extra").and_then(JsonVal::as_array) {
                for item in arr {
                    extra.push(json_val_to_component(item, depth + 1)?);
                }
            }

            Ok(TextComponent {
                content,
                style,
                extra,
            })
        }
    }
}

fn parse_click_event_json(obj: &BTreeMap<String, JsonVal>) -> Option<ClickEvent> {
    let action = obj.get("action").and_then(JsonVal::as_str)?;
    match action {
        "open_url" => {
            let url = obj
                .get("url")
                .or_else(|| obj.get("value"))
                .and_then(JsonVal::as_str)?;
            Some(ClickEvent::OpenUrl(url.to_owned()))
        }
        "run_command" => {
            let cmd = obj
                .get("command")
                .or_else(|| obj.get("value"))
                .and_then(JsonVal::as_str)?;
            Some(ClickEvent::RunCommand(cmd.to_owned()))
        }
        "suggest_command" => {
            let cmd = obj
                .get("command")
                .or_else(|| obj.get("value"))
                .and_then(JsonVal::as_str)?;
            Some(ClickEvent::SuggestCommand(cmd.to_owned()))
        }
        "copy_to_clipboard" => {
            let val = obj.get("value").and_then(JsonVal::as_str)?;
            Some(ClickEvent::CopyToClipboard(val.to_owned()))
        }
        _ => None,
    }
}

fn parse_hover_event_json(obj: &BTreeMap<String, JsonVal>, depth: usize) -> Option<HoverEvent> {
    if depth > MAX_COMPONENT_DEPTH {
        return None;
    }
    let action = obj.get("action").and_then(JsonVal::as_str)?;
    match action {
        "show_text" => {
            let payload = obj.get("value").or_else(|| obj.get("contents"))?;
            let comp = json_val_to_component(payload, depth + 1).ok()?;
            Some(HoverEvent::ShowText(component_to_plain(&comp)))
        }
        "show_item" => {
            let src_obj = obj
                .get("contents")
                .and_then(JsonVal::as_object)
                .unwrap_or(obj);
            let id = src_obj.get("id").and_then(JsonVal::as_str)?.to_owned();
            let count = src_obj
                .get("count")
                .and_then(JsonVal::as_f64)
                .map(|n| n as i32);
            Some(HoverEvent::ShowItem { id, count })
        }
        "show_entity" => {
            let src_obj = obj
                .get("contents")
                .and_then(JsonVal::as_object)
                .unwrap_or(obj);
            let entity_type = src_obj
                .get("id")
                .or_else(|| src_obj.get("type"))
                .and_then(JsonVal::as_str)
                .unwrap_or("minecraft:entity")
                .to_owned();
            let name = src_obj
                .get("name")
                .and_then(|v| json_val_to_component(v, depth + 1).ok())
                .map(|c| component_to_plain(&c))
                .filter(|s| !s.is_empty());
            let uuid = src_obj
                .get("uuid")
                .and_then(JsonVal::as_str)
                .map(ToOwned::to_owned);
            Some(HoverEvent::ShowEntity {
                name,
                entity_type,
                uuid,
            })
        }
        _ => None,
    }
}

/// Extract concatenated plain text from flattened styled spans.
pub fn spans_plain_text(spans: &[StyledTextSpan]) -> String {
    let mut out = String::new();
    for s in spans {
        out.push_str(&s.text);
    }
    out
}

/// Parse either a JSON text component string (`{...}` / `[...]`) or a plain / legacy `§` string.
pub fn parse_legacy_or_json_component(raw: &str) -> TextComponent {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') || trimmed.starts_with('"') {
        if let Ok(comp) = parse_text_component_json(trimmed) {
            return comp;
        }
    }
    TextComponent::literal(raw)
}

/// Decode a Protocol 769/779 network text component (Anonymous NBT, JSON string, or lossy fallback),
/// advancing `c` and returning `(TextComponent, plain_text_summary)`.
pub fn decode_network_text_component(buf: &[u8], c: &mut usize) -> (TextComponent, String) {
    let start = *c;
    if start < buf.len() {
        if let Ok((comp, consumed)) = parse_text_component_nbt(&buf[start..]) {
            *c = start + consumed;
            let plain = spans_plain_text(&flatten_text_component(&comp, &|_| None));
            return (comp, plain);
        }
        let mut sc = start;
        if let Ok(raw_str) = crate::read_string(buf, &mut sc, 262_144) {
            *c = sc;
            let comp = parse_legacy_or_json_component(&raw_str);
            let plain = spans_plain_text(&flatten_text_component(&comp, &|_| None));
            return (comp, plain);
        }
    }
    *c = start;
    let lossy = decode_text_component_lossy(buf, c);
    let comp = parse_legacy_or_json_component(&lossy);
    let plain = spans_plain_text(&flatten_text_component(&comp, &|_| None));
    (comp, if plain.is_empty() { lossy } else { plain })
}

// ---------------------------------------------------------------------------
// Compatibility Plain-Text & Legacy-Code Helpers (migrated from legacy text.rs)
// ---------------------------------------------------------------------------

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

fn default_plain_translation(key: &str) -> Option<String> {
    let tmpl = match key {
        "chat.type.text" => "<%s> %s",
        "multiplayer.player.joined" => "%s joined the game",
        "multiplayer.player.left" => "%s left the game",
        "death.attack.fall" => "%s hit the ground too hard",
        "death.attack.mob" | "death.attack.player" => "%s was slain by %s",
        _ => return None,
    };
    Some(tmpl.to_owned())
}

fn component_to_plain(comp: &TextComponent) -> String {
    let spans = flatten_text_component(comp, &default_plain_translation);
    strip_legacy_codes(&spans_plain_text(&spans))
}

/// Decode a single Network NBT Text Component at `buf[*c..]` into plain text, advancing `*c`.
pub fn read_nbt_text_component(buf: &[u8], c: &mut usize) -> Result<String, crate::ProtoError> {
    let start = *c;
    if start >= buf.len() {
        return Err(crate::ProtoError::UnexpectedEof);
    }
    if buf[start] == 0 {
        *c = start + 1;
        return Ok(String::new());
    }
    if let Ok((comp, consumed)) = parse_text_component_nbt(&buf[start..]) {
        *c = start + consumed;
        return Ok(component_to_plain(&comp));
    }
    *c = start;
    let raw = crate::read_string(buf, c, 32767)?;
    let comp = parse_legacy_or_json_component(&raw);
    Ok(component_to_plain(&comp))
}

/// Best-effort plain-text decode for packets carrying Network NBT or a plain/JSON string.
pub fn decode_text_component_lossy(buf: &[u8], c: &mut usize) -> String {
    let start = *c;
    if let Ok(s) = read_nbt_text_component(buf, c) {
        if !s.is_empty() {
            return s;
        }
    }
    *c = start;
    if let Ok(s) = crate::read_string(buf, c, 32767) {
        let comp = parse_legacy_or_json_component(&s);
        return component_to_plain(&comp);
    }
    format!("<text {}B>", buf.len().saturating_sub(start))
}

/// Lightweight extractor for JSON TextComponent strings (`{"text":"Hello","extra":[{"text":"!"}]}`).
pub fn extract_json_text_field(json: &str) -> Option<String> {
    let mut out = String::new();
    let bytes = json.as_bytes();
    let mut i = 0usize;
    while i + 7 < bytes.len() {
        if &bytes[i..i + 6] == b"\"text\"" {
            let mut j = i + 6;
            while j < bytes.len() && (bytes[j].is_ascii_whitespace() || bytes[j] == b':') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'"' {
                j += 1;
                let mut esc = false;
                while j < bytes.len() {
                    let b = bytes[j];
                    j += 1;
                    if esc {
                        match b {
                            b'n' => out.push(' '),
                            b'\\' => out.push('\\'),
                            b'"' => out.push('"'),
                            _ => out.push(b as char),
                        }
                        esc = false;
                    } else if b == b'\\' {
                        esc = true;
                    } else if b == b'"' {
                        break;
                    } else {
                        out.push(b as char);
                    }
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    if out.is_empty() { None } else { Some(out) }
}

// ---------------------------------------------------------------------------
// Protocol 779 Network Anonymous NBT Text Component Parser
// ---------------------------------------------------------------------------

/// Parse a Protocol 779 network anonymous NBT text component (`TAG_String`, `TAG_Compound`,
/// or `TAG_List`), returning `(TextComponent, bytes_consumed)`.
pub fn parse_text_component_nbt(bytes: &[u8]) -> Result<(TextComponent, usize), String> {
    let mut cursor = 0usize;
    if cursor >= bytes.len() {
        return Err("empty NBT text component buffer".to_owned());
    }
    let root_tag = bytes[cursor];
    cursor += 1;
    let comp = read_nbt_component_payload(bytes, &mut cursor, root_tag, 0)?;
    Ok((comp, cursor))
}

fn nbt_read_u16(buf: &[u8], cursor: &mut usize) -> Result<u16, String> {
    if *cursor + 2 > buf.len() {
        return Err("unexpected EOF reading NBT u16".to_owned());
    }
    let v = u16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]);
    *cursor += 2;
    Ok(v)
}

fn nbt_read_i32(buf: &[u8], cursor: &mut usize) -> Result<i32, String> {
    if *cursor + 4 > buf.len() {
        return Err("unexpected EOF reading NBT i32".to_owned());
    }
    let v = i32::from_be_bytes([
        buf[*cursor],
        buf[*cursor + 1],
        buf[*cursor + 2],
        buf[*cursor + 3],
    ]);
    *cursor += 4;
    Ok(v)
}

fn nbt_read_f32(buf: &[u8], cursor: &mut usize) -> Result<f32, String> {
    if *cursor + 4 > buf.len() {
        return Err("unexpected EOF reading NBT f32".to_owned());
    }
    let v = f32::from_be_bytes([
        buf[*cursor],
        buf[*cursor + 1],
        buf[*cursor + 2],
        buf[*cursor + 3],
    ]);
    *cursor += 4;
    Ok(v)
}

fn nbt_read_string(buf: &[u8], cursor: &mut usize) -> Result<String, String> {
    let len = nbt_read_u16(buf, cursor)? as usize;
    if *cursor + len > buf.len() {
        return Err("unexpected EOF reading NBT string".to_owned());
    }
    let s = std::str::from_utf8(&buf[*cursor..*cursor + len])
        .map_err(|_| "invalid UTF-8 in NBT string".to_owned())?
        .to_owned();
    *cursor += len;
    Ok(s)
}

fn nbt_read_bool_byte(buf: &[u8], cursor: &mut usize) -> Result<bool, String> {
    if *cursor >= buf.len() {
        return Err("unexpected EOF reading NBT byte".to_owned());
    }
    let b = buf[*cursor] != 0;
    *cursor += 1;
    Ok(b)
}

fn read_nbt_component_payload(
    buf: &[u8],
    cursor: &mut usize,
    tag: u8,
    depth: usize,
) -> Result<TextComponent, String> {
    if depth > MAX_COMPONENT_DEPTH {
        return Err("NBT text component depth exceeded".to_owned());
    }
    match tag {
        8 => Ok(TextComponent::literal(nbt_read_string(buf, cursor)?)),
        1 => Ok(TextComponent::literal(
            nbt_read_i8(buf, cursor)?.to_string(),
        )),
        2 => Ok(TextComponent::literal(
            nbt_read_i16(buf, cursor)?.to_string(),
        )),
        3 => Ok(TextComponent::literal(
            nbt_read_i32(buf, cursor)?.to_string(),
        )),
        4 => Ok(TextComponent::literal(
            nbt_read_i64(buf, cursor)?.to_string(),
        )),
        5 => Ok(TextComponent::literal(format_nbt_f64(
            nbt_read_f32(buf, cursor)? as f64,
        ))),
        6 => Ok(TextComponent::literal(format_nbt_f64(nbt_read_f64(
            buf, cursor,
        )?))),
        9 => {
            if *cursor >= buf.len() {
                return Err("unexpected EOF reading NBT list elem tag".to_owned());
            }
            let elem_tag = buf[*cursor];
            *cursor += 1;
            let count = nbt_read_i32(buf, cursor)?;
            if !(0..=4096).contains(&count) {
                return Err(format!("invalid NBT list length {count}"));
            }
            if elem_tag == 0 && count > 0 {
                return Err("non-empty NBT list of TAG_End".to_owned());
            }
            let mut items = Vec::with_capacity(count as usize);
            for _ in 0..count {
                items.push(read_nbt_component_payload(
                    buf,
                    cursor,
                    elem_tag,
                    depth + 1,
                )?);
            }
            if items.is_empty() {
                Ok(TextComponent::literal(""))
            } else {
                let mut root = items.remove(0);
                root.extra.extend(items);
                Ok(root)
            }
        }
        10 => read_nbt_compound_component(buf, cursor, depth),
        other => {
            skip_nbt_tag(buf, cursor, other, depth + 1)?;
            Ok(TextComponent::literal(""))
        }
    }
}

fn read_nbt_compound_component(
    buf: &[u8],
    cursor: &mut usize,
    depth: usize,
) -> Result<TextComponent, String> {
    if depth > MAX_COMPONENT_DEPTH {
        return Err("NBT compound depth exceeded".to_owned());
    }
    let mut text_field: Option<String> = None;
    let mut translate_key: Option<String> = None;
    let mut fallback: Option<String> = None;
    let mut with: Vec<TextComponent> = Vec::new();
    let mut keybind: Option<String> = None;
    let mut style = TextStyle::default();
    let mut extra: Vec<TextComponent> = Vec::new();

    loop {
        if *cursor >= buf.len() {
            return Err("unterminated NBT compound".to_owned());
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        let key = nbt_read_string(buf, cursor)?;
        match (key.as_str(), child_tag) {
            ("text" | "", 8) => text_field = Some(nbt_read_string(buf, cursor)?),
            ("", 1) => text_field = Some(nbt_read_i8(buf, cursor)?.to_string()),
            ("", 2) => text_field = Some(nbt_read_i16(buf, cursor)?.to_string()),
            ("", 3) => text_field = Some(nbt_read_i32(buf, cursor)?.to_string()),
            ("", 4) => text_field = Some(nbt_read_i64(buf, cursor)?.to_string()),
            ("", 5) => text_field = Some(format_nbt_f64(nbt_read_f32(buf, cursor)? as f64)),
            ("", 6) => text_field = Some(format_nbt_f64(nbt_read_f64(buf, cursor)?)),
            ("translate", 8) => translate_key = Some(nbt_read_string(buf, cursor)?),
            ("fallback", 8) => fallback = Some(nbt_read_string(buf, cursor)?),
            ("keybind", 8) => keybind = Some(nbt_read_string(buf, cursor)?),
            ("color", 8) => {
                let s = nbt_read_string(buf, cursor)?;
                style.color = parse_vanilla_color(&s);
            }
            ("bold", 1) => style.bold = Some(nbt_read_bool_byte(buf, cursor)?),
            ("italic", 1) => style.italic = Some(nbt_read_bool_byte(buf, cursor)?),
            ("underlined", 1) => style.underlined = Some(nbt_read_bool_byte(buf, cursor)?),
            ("strikethrough", 1) => style.strikethrough = Some(nbt_read_bool_byte(buf, cursor)?),
            ("obfuscated", 1) => style.obfuscated = Some(nbt_read_bool_byte(buf, cursor)?),
            ("shadow_color", 3) => {
                style.shadow_color = Some(unpack_argb_i32(nbt_read_i32(buf, cursor)?));
            }
            ("shadow_color", 9) => {
                if *cursor >= buf.len() {
                    return Err("EOF in shadow_color list".to_owned());
                }
                let etag = buf[*cursor];
                *cursor += 1;
                let len = nbt_read_i32(buf, cursor)?;
                if etag == 5 && len == 4 {
                    let mut rgba = [0u8; 4];
                    for slot in &mut rgba {
                        let f = nbt_read_f32(buf, cursor)?;
                        *slot = if f.is_finite() {
                            (f.clamp(0.0, 1.0) * 255.0).round() as u8
                        } else {
                            0
                        };
                    }
                    style.shadow_color = Some(rgba);
                } else {
                    if !(0..=4096).contains(&len) {
                        return Err("invalid shadow_color list length".to_owned());
                    }
                    for _ in 0..len {
                        skip_nbt_tag(buf, cursor, etag, depth + 1)?;
                    }
                }
            }
            ("extra", 9) => {
                if *cursor >= buf.len() {
                    return Err("EOF in extra list".to_owned());
                }
                let etag = buf[*cursor];
                *cursor += 1;
                let len = nbt_read_i32(buf, cursor)?;
                if !(0..=4096).contains(&len) || (etag == 0 && len > 0) {
                    return Err(format!("invalid NBT extra list length {len}"));
                }
                for _ in 0..len {
                    extra.push(read_nbt_component_payload(buf, cursor, etag, depth + 1)?);
                }
            }
            ("with", 9) => {
                if *cursor >= buf.len() {
                    return Err("EOF in with list".to_owned());
                }
                let etag = buf[*cursor];
                *cursor += 1;
                let len = nbt_read_i32(buf, cursor)?;
                if !(0..=256).contains(&len) || (etag == 0 && len > 0) {
                    return Err(format!("invalid NBT with list length {len}"));
                }
                for _ in 0..len {
                    with.push(read_nbt_component_payload(buf, cursor, etag, depth + 1)?);
                }
            }
            ("click_event" | "clickEvent", 10) => {
                style.click_event = read_nbt_click_event(buf, cursor, depth + 1)?;
            }
            ("hover_event" | "hoverEvent", 10) => {
                style.hover_event = read_nbt_hover_event(buf, cursor, depth + 1)?;
            }
            _ => skip_nbt_tag(buf, cursor, child_tag, depth + 1)?,
        }
    }

    let content = if let Some(t) = text_field {
        TextContent::Literal(t)
    } else if let Some(k) = translate_key {
        TextContent::Translate {
            key: k,
            fallback,
            with,
        }
    } else if let Some(kb) = keybind {
        TextContent::Keybind(kb)
    } else {
        TextContent::Literal(String::new())
    };

    Ok(TextComponent {
        content,
        style,
        extra,
    })
}

fn nbt_read_i8(buf: &[u8], cursor: &mut usize) -> Result<i8, String> {
    if *cursor >= buf.len() {
        return Err("unexpected EOF reading NBT byte".to_owned());
    }
    let v = buf[*cursor] as i8;
    *cursor += 1;
    Ok(v)
}

fn nbt_read_i16(buf: &[u8], cursor: &mut usize) -> Result<i16, String> {
    if buf.len().saturating_sub(*cursor) < 2 {
        return Err("unexpected EOF reading NBT short".to_owned());
    }
    let v = i16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]);
    *cursor += 2;
    Ok(v)
}

fn nbt_read_i64(buf: &[u8], cursor: &mut usize) -> Result<i64, String> {
    if buf.len().saturating_sub(*cursor) < 8 {
        return Err("unexpected EOF reading NBT long".to_owned());
    }
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[*cursor..*cursor + 8]);
    *cursor += 8;
    Ok(i64::from_be_bytes(b))
}

fn nbt_read_f64(buf: &[u8], cursor: &mut usize) -> Result<f64, String> {
    if buf.len().saturating_sub(*cursor) < 8 {
        return Err("unexpected EOF reading NBT double".to_owned());
    }
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[*cursor..*cursor + 8]);
    *cursor += 8;
    Ok(f64::from_be_bytes(b))
}

fn format_nbt_f64(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

fn read_nbt_click_event(
    buf: &[u8],
    cursor: &mut usize,
    depth: usize,
) -> Result<Option<ClickEvent>, String> {
    if depth > MAX_COMPONENT_DEPTH {
        return Err("NBT click_event depth exceeded".to_owned());
    }
    let mut action: Option<String> = None;
    let mut value: Option<String> = None;
    loop {
        if *cursor >= buf.len() {
            return Err("unterminated NBT click_event compound".to_owned());
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        let key = nbt_read_string(buf, cursor)?;
        match (key.as_str(), child_tag) {
            ("action", 8) => action = Some(nbt_read_string(buf, cursor)?),
            ("value" | "url" | "command", 8) => value = Some(nbt_read_string(buf, cursor)?),
            _ => skip_nbt_tag(buf, cursor, child_tag, depth + 1)?,
        }
    }
    let Some(act) = action.as_deref() else {
        return Ok(None);
    };
    let Some(val) = value else {
        return Ok(None);
    };
    Ok(match act {
        "open_url" => Some(ClickEvent::OpenUrl(val)),
        "run_command" => Some(ClickEvent::RunCommand(val)),
        "suggest_command" => Some(ClickEvent::SuggestCommand(val)),
        "copy_to_clipboard" => Some(ClickEvent::CopyToClipboard(val)),
        _ => None,
    })
}

fn read_nbt_hover_event(
    buf: &[u8],
    cursor: &mut usize,
    depth: usize,
) -> Result<Option<HoverEvent>, String> {
    if depth > MAX_COMPONENT_DEPTH {
        return Err("NBT hover_event depth exceeded".to_owned());
    }
    let mut action: Option<String> = None;
    let mut text_val: Option<String> = None;
    let mut item_id: Option<String> = None;
    let mut item_count: Option<i32> = None;
    let mut entity_name: Option<String> = None;
    let mut entity_type: Option<String> = None;
    let mut entity_uuid: Option<String> = None;
    loop {
        if *cursor >= buf.len() {
            return Err("unterminated NBT hover_event compound".to_owned());
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        let key = nbt_read_string(buf, cursor)?;
        match (key.as_str(), child_tag) {
            ("action", 8) => action = Some(nbt_read_string(buf, cursor)?),
            ("value" | "contents", 8..=10) => {
                if action.as_deref() == Some("show_text") || child_tag == 8 || child_tag == 9 {
                    let comp = read_nbt_component_payload(buf, cursor, child_tag, depth + 1)?;
                    text_val = Some(component_to_plain(&comp));
                } else if child_tag == 10 {
                    // Order-independent nested contents compound (handles show_text/show_item/show_entity
                    // even when "value" precedes "action" in the parent NBT compound)
                    let start = *cursor;
                    let mut sub_id: Option<String> = None;
                    let mut sub_type: Option<String> = None;
                    let mut sub_count: Option<i32> = None;
                    let mut sub_name: Option<String> = None;
                    let mut sub_uuid: Option<String> = None;
                    let mut sub_text: Option<String> = None;
                    let mut saw_text_comp_key = false;
                    loop {
                        if *cursor >= buf.len() {
                            return Err("unterminated NBT hover contents".to_owned());
                        }
                        let st = buf[*cursor];
                        *cursor += 1;
                        if st == 0 {
                            break;
                        }
                        let sk = nbt_read_string(buf, cursor)?;
                        match (sk.as_str(), st) {
                            ("text", 8) => {
                                saw_text_comp_key = true;
                                sub_text = Some(nbt_read_string(buf, cursor)?);
                            }
                            ("translate" | "extra" | "with", _) => {
                                saw_text_comp_key = true;
                                skip_nbt_tag(buf, cursor, st, depth + 2)?;
                            }
                            ("id", 8) => sub_id = Some(nbt_read_string(buf, cursor)?),
                            ("type", 8) => sub_type = Some(nbt_read_string(buf, cursor)?),
                            ("count", 3) => sub_count = Some(nbt_read_i32(buf, cursor)?),
                            ("name", 8 | 10) => {
                                let c = read_nbt_component_payload(buf, cursor, st, depth + 2)?;
                                sub_name = Some(component_to_plain(&c));
                            }
                            ("uuid", 8) => sub_uuid = Some(nbt_read_string(buf, cursor)?),
                            ("uuid", 11) => {
                                // Protocol 779 TAG_Int_Array[4] UUID
                                let len = nbt_read_i32(buf, cursor)?;
                                if len == 4 {
                                    let a = nbt_read_i32(buf, cursor)? as u32;
                                    let b = nbt_read_i32(buf, cursor)? as u32;
                                    let c_w = nbt_read_i32(buf, cursor)? as u32;
                                    let d = nbt_read_i32(buf, cursor)? as u32;
                                    sub_uuid = Some(format!(
                                        "{a:08x}-{:04x}-{:04x}-{:04x}-{:04x}{d:08x}",
                                        (b >> 16) & 0xFFFF,
                                        b & 0xFFFF,
                                        (c_w >> 16) & 0xFFFF,
                                        c_w & 0xFFFF,
                                    ));
                                } else {
                                    for _ in 0..len.clamp(0, 64) {
                                        let _ = nbt_read_i32(buf, cursor)?;
                                    }
                                }
                            }
                            _ => skip_nbt_tag(buf, cursor, st, depth + 2)?,
                        }
                    }
                    if saw_text_comp_key {
                        let mut re_cur = start;
                        if let Ok(comp) =
                            read_nbt_component_payload(buf, &mut re_cur, 10, depth + 1)
                        {
                            text_val = Some(component_to_plain(&comp));
                        }
                    } else if sub_text.is_some() {
                        text_val = sub_text;
                    }
                    if sub_id.is_some() {
                        item_id = sub_id.clone();
                        if entity_type.is_none() {
                            entity_type = sub_id;
                        }
                    }
                    if sub_type.is_some() {
                        entity_type = sub_type;
                    }
                    if sub_count.is_some() {
                        item_count = sub_count;
                    }
                    if sub_name.is_some() {
                        entity_name = sub_name;
                    }
                    if sub_uuid.is_some() {
                        entity_uuid = sub_uuid;
                    }
                } else {
                    skip_nbt_tag(buf, cursor, child_tag, depth + 1)?;
                }
            }
            ("id", 8) => {
                let s = nbt_read_string(buf, cursor)?;
                item_id = Some(s.clone());
                if entity_type.is_none() {
                    entity_type = Some(s);
                }
            }
            ("type", 8) => entity_type = Some(nbt_read_string(buf, cursor)?),
            ("count", 3) => item_count = Some(nbt_read_i32(buf, cursor)?),
            ("name", 8 | 10) => {
                let c = read_nbt_component_payload(buf, cursor, child_tag, depth + 1)?;
                entity_name = Some(component_to_plain(&c));
            }
            ("uuid", 8) => entity_uuid = Some(nbt_read_string(buf, cursor)?),
            _ => skip_nbt_tag(buf, cursor, child_tag, depth + 1)?,
        }
    }
    Ok(match action.as_deref() {
        Some("show_text") => text_val.map(HoverEvent::ShowText),
        Some("show_item") => item_id.map(|id| HoverEvent::ShowItem {
            id,
            count: item_count,
        }),
        Some("show_entity") => Some(HoverEvent::ShowEntity {
            name: entity_name.filter(|s| !s.is_empty()),
            entity_type: entity_type.unwrap_or_else(|| "minecraft:entity".to_owned()),
            uuid: entity_uuid,
        }),
        _ => None,
    })
}

fn skip_nbt_tag(buf: &[u8], cursor: &mut usize, tag: u8, depth: usize) -> Result<(), String> {
    if depth > MAX_COMPONENT_DEPTH {
        return Err("NBT skip depth exceeded".to_owned());
    }
    let advance = |cur: &mut usize, n: usize| -> Result<(), String> {
        if buf.len().saturating_sub(*cur) < n {
            return Err("unexpected EOF skipping NBT payload".to_owned());
        }
        *cur += n;
        Ok(())
    };
    match tag {
        0 => Ok(()),
        1 => advance(cursor, 1),
        2 => advance(cursor, 2),
        3 | 5 => advance(cursor, 4),
        4 | 6 => advance(cursor, 8),
        7 => {
            let n = nbt_read_i32(buf, cursor)?;
            if n < 0 {
                return Err("negative NBT byte array length".to_owned());
            }
            advance(cursor, n as usize)
        }
        8 => {
            let len = nbt_read_u16(buf, cursor)? as usize;
            advance(cursor, len)
        }
        9 => {
            if *cursor >= buf.len() {
                return Err("unexpected EOF in NBT list".to_owned());
            }
            let etag = buf[*cursor];
            *cursor += 1;
            let len = nbt_read_i32(buf, cursor)?;
            if !(0..=16384).contains(&len) {
                return Err("invalid NBT list length".to_owned());
            }
            for _ in 0..len {
                skip_nbt_tag(buf, cursor, etag, depth + 1)?;
            }
            Ok(())
        }
        10 => loop {
            if *cursor >= buf.len() {
                return Err("unterminated NBT compound".to_owned());
            }
            let ct = buf[*cursor];
            *cursor += 1;
            if ct == 0 {
                return Ok(());
            }
            let nlen = nbt_read_u16(buf, cursor)? as usize;
            advance(cursor, nlen)?;
            skip_nbt_tag(buf, cursor, ct, depth + 1)?;
        },
        11 => {
            let n = nbt_read_i32(buf, cursor)?;
            if n < 0 {
                return Err("negative NBT int array length".to_owned());
            }
            let bytes = (n as usize)
                .checked_mul(4)
                .ok_or_else(|| "NBT int array length overflow".to_owned())?;
            advance(cursor, bytes)
        }
        12 => {
            let n = nbt_read_i32(buf, cursor)?;
            if n < 0 {
                return Err("negative NBT long array length".to_owned());
            }
            let bytes = (n as usize)
                .checked_mul(8)
                .ok_or_else(|| "NBT long array length overflow".to_owned())?;
            advance(cursor, bytes)
        }
        other => Err(format!("unknown NBT tag {other}")),
    }
}

// ---------------------------------------------------------------------------
// Minimal Zero-Dependency RFC 8259 JSON Parser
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
            JsonVal::Object(m) => Some(m),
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
        if depth > MAX_COMPONENT_DEPTH {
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
            b't' => self.expect_lit(b"true", JsonVal::Bool(true)),
            b'f' => self.expect_lit(b"false", JsonVal::Bool(false)),
            b'n' => self.expect_lit(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            other => Err(format!("unexpected JSON token '{}'", other as char)),
        }
    }
    fn expect_lit(&mut self, lit: &[u8], val: JsonVal) -> Result<JsonVal, String> {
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
                    return Err("unterminated escape".to_owned());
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
                                .ok_or_else(|| "invalid Unicode scalar".to_owned())?;
                            out.push(ch);
                        } else if (0xDC00..=0xDFFF).contains(&code) {
                            return Err("unpaired UTF-16 low surrogate".to_owned());
                        } else if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("unknown escape '\\{}'", esc as char)),
                }
            } else if b < 0x20 {
                return Err("unescaped control char".to_owned());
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
                let s = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "invalid UTF-8".to_owned())?;
                out.push_str(s);
            }
        }
        Err("unterminated JSON string".to_owned())
    }
    fn read_hex4(&mut self) -> Result<u32, String> {
        let hex = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| "truncated \\u escape".to_owned())?;
        let s = std::str::from_utf8(hex).map_err(|_| "invalid hex".to_owned())?;
        let v = u32::from_str_radix(s, 16).map_err(|_| "invalid hex".to_owned())?;
        self.pos += 4;
        Ok(v)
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
                return Err("expected digit after '.'".to_owned());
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
                return Err("expected digit in exponent".to_owned());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid UTF-8".to_owned())?;
        let n = s
            .parse::<f64>()
            .map_err(|_| format!("invalid JSON number '{s}'"))?;
        if !n.is_finite() {
            return Err("non-finite JSON number".to_owned());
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
                _ => return Err("expected ',' or ']'".to_owned()),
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
                return Err("expected ':'".to_owned());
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
                _ => return Err("expected ',' or '}'".to_owned()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_nbt_str(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as u16).to_be_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    #[test]
    fn nested_extra_inherits_style_and_mixes_rgb_hex_with_legacy_section_codes() {
        let json = r##"{
            "text": "Hi ",
            "color": "#12AB34",
            "bold": true,
            "extra": [
                {"text": "World "},
                {"text": "§cRed§lBold§rPlain", "italic": true}
            ]
        }"##;
        let comp = parse_text_component_json(json).unwrap();
        let spans = flatten_text_component(&comp, &|_| None);
        assert_eq!(spans[0].text, "Hi World ");
        assert_eq!(spans[0].color_srgb, [0x12, 0xAB, 0x34, 255]);
        assert!(spans[0].bold);

        // §c sets red and resets bold/italic; §l adds bold; §r resets to white plain
        assert_eq!(spans[1].text, "Red");
        assert_eq!(spans[1].color_srgb, [0xFF, 0x55, 0x55, 255]);
        assert!(!spans[1].bold);
        assert_eq!(spans[2].text, "Bold");
        assert!(spans[2].bold);
        assert_eq!(spans[3].text, "Plain");
        assert_eq!(spans[3].color_srgb, [255, 255, 255, 255]);
        assert!(!spans[3].bold);
    }

    #[test]
    fn translate_placeholders_support_positional_sequential_and_escaped_percent() {
        let json = r#"{
            "translate": "chat.custom",
            "fallback": "100%% %2$s -> %1$s (%s)",
            "color": "gold",
            "with": [
                {"text": "Alice", "color": "aqua"},
                {"text": "Bob"}
            ]
        }"#;
        let comp = parse_text_component_json(json).unwrap();
        let spans = flatten_text_component(&comp, &|_| None);
        let full: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(full, "100% Bob -> Alice (Alice)");
        assert!(
            spans
                .iter()
                .any(|s| s.text.contains("Alice") && s.color_srgb == [0x55, 0xFF, 0xFF, 255])
        );
    }

    #[test]
    fn parses_protocol_779_network_nbt_compound_and_guards_depth() {
        // Anonymous TAG_Compound { text: "Server", color: "#FF8800", bold: 1b }
        let mut nbt = vec![10u8];
        nbt.push(8);
        push_nbt_str(&mut nbt, "text");
        push_nbt_str(&mut nbt, "Server");
        nbt.push(8);
        push_nbt_str(&mut nbt, "color");
        push_nbt_str(&mut nbt, "#FF8800");
        nbt.push(1);
        push_nbt_str(&mut nbt, "bold");
        nbt.push(1);
        nbt.push(0); // TAG_End

        let (comp, consumed) = parse_text_component_nbt(&nbt).unwrap();
        assert_eq!(consumed, nbt.len());
        let spans = flatten_text_component(&comp, &|_| None);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text, "Server");
        assert_eq!(spans[0].color_srgb, [0xFF, 0x88, 0x00, 255]);
        assert!(spans[0].bold);

        // Deeply nested JSON (> MAX_COMPONENT_DEPTH) must cleanly return Err
        let deep = format!("{}\"x\"{}", "[".repeat(40), "]".repeat(40));
        assert!(parse_text_component_json(&deep).is_err());
    }

    #[test]
    fn wraps_styled_spans_by_pixel_width_and_explicit_newlines() {
        let comp = TextComponent::literal("hello world\nrustcraft").with_color([255, 255, 255]);
        let spans = flatten_text_component(&comp, &|_| None);
        // 6px per char, max_width = 40px -> "hello" (30px), "world" (30px), "rustcr" (36px), "aft" (18px)
        let lines = wrap_styled_spans(&spans, 40.0, |_, _| 6.0);
        let texts: Vec<String> = lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert_eq!(texts, vec!["hello", "world", "rustcr", "aft"]);

        // Cross-span word wrapping: "Hello " (white) + "World" (red) with 54px limit -> wraps "World" intact
        let mut cross = TextComponent::literal("Hello ").with_color([255, 255, 255]);
        cross
            .extra
            .push(TextComponent::literal("World").with_color([255, 85, 85]));
        let cross_spans = flatten_text_component(&cross, &|_| None);
        let cross_lines = wrap_styled_spans(&cross_spans, 54.0, |_, _| 6.0);
        assert_eq!(cross_lines.len(), 2);
        assert_eq!(cross_lines[0][0].text, "Hello");
        assert_eq!(cross_lines[1][0].text, "World");
        assert_eq!(cross_lines[1][0].color_srgb, [255, 85, 85, 255]);
    }

    #[test]
    fn parses_protocol_779_heterogeneous_nbt_wrapper_and_rejects_malformed_hex() {
        // Reject signed hex "+12345"
        assert_eq!(parse_vanilla_color("#+12345"), None);
        assert_eq!(
            parse_vanilla_color("#FF8800"),
            Some([0xFF, 0x88, 0x00, 255])
        );

        // Protocol 779 heterogeneous NBT extra list: { text: "Score: ", extra: [ { "": "42" } ] }
        let mut nbt = vec![10u8];
        nbt.push(8);
        push_nbt_str(&mut nbt, "text");
        push_nbt_str(&mut nbt, "Score: ");
        nbt.push(9); // extra TAG_List
        push_nbt_str(&mut nbt, "extra");
        nbt.push(10); // elem_tag = TAG_Compound
        nbt.extend_from_slice(&1i32.to_be_bytes());
        // Compound { "": "42" }
        nbt.push(8);
        push_nbt_str(&mut nbt, "");
        push_nbt_str(&mut nbt, "42");
        nbt.push(0); // end inner compound
        nbt.push(0); // end root compound

        let (comp, _) = parse_text_component_nbt(&nbt).unwrap();
        let spans = flatten_text_component(&comp, &|_| None);
        let full: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(full, "Score: 42");

        // Reject malformed TAG_List of TAG_End with count > 0
        let bad_list = [9u8, 0u8, 0, 0, 0, 5];
        assert!(parse_text_component_nbt(&bad_list).is_err());
    }

    #[test]
    fn compat_read_nbt_text_component_strips_legacy_codes_and_translates() {
        let mut buf = vec![8u8];
        push_nbt_str(&mut buf, "§aWelcome §lSteve!");
        let mut c = 0;
        let out = read_nbt_text_component(&buf, &mut c).unwrap();
        assert_eq!(out, "Welcome Steve!");
        assert_eq!(c, buf.len());

        let mut comp_buf = vec![10u8];
        comp_buf.push(8u8);
        push_nbt_str(&mut comp_buf, "translate");
        push_nbt_str(&mut comp_buf, "multiplayer.player.joined");
        comp_buf.push(9u8);
        push_nbt_str(&mut comp_buf, "with");
        comp_buf.push(8u8);
        comp_buf.extend_from_slice(&1i32.to_be_bytes());
        push_nbt_str(&mut comp_buf, "Alex");
        comp_buf.push(9u8);
        push_nbt_str(&mut comp_buf, "extra");
        comp_buf.push(10u8);
        comp_buf.extend_from_slice(&1i32.to_be_bytes());
        comp_buf.push(8u8);
        push_nbt_str(&mut comp_buf, "text");
        push_nbt_str(&mut comp_buf, " [VIP]");
        comp_buf.push(0u8);
        comp_buf.push(0u8);

        let mut c2 = 0;
        let out2 = read_nbt_text_component(&comp_buf, &mut c2).unwrap();
        assert_eq!(out2, "Alex joined the game [VIP]");
    }
}
