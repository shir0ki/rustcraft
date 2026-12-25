//! Clean-room `shaders.properties` parser for screen groups, option controls,
//! conditional directives, profiles, and default values.
//!
//! Zero external dependencies; never panics on malformed input. Supports:
//! - `//` and `#` comments (distinguishing `#if/#ifdef/#ifndef/#elif/#else/#endif/#define`
//!   conditional directives from regular comments)
//! - Backslash line continuations (`\`) and escape sequences (`\n`, `\t`, `\\`, `\=`, `\:`, `\uXXXX`)
//! - `screen` / `screen.<GROUP>` layout declarations (including `[SUB_SCREEN]`, `<empty>`, `<profile>`)
//! - `sliders=...` list and `option.<NAME>=toggle|int|float|enum:...`
//! - `label.<NAME>=...` and `default.<NAME>=...` with safe fallback resolution
//! - `profile.<NAME>=...` presets

use std::collections::{BTreeMap, BTreeSet};

use crate::spec::CompatError;

/// UI entry inside a `screen` or `screen.<GROUP>` layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenEntry {
    Option(String),
    SubScreen(String),
    ProfileSelector,
    EmptySlot,
}

/// Control kind parsed from `option.<NAME>=...` or inferred from `sliders` / `default.*`.
#[derive(Clone, Debug, PartialEq)]
pub enum PropOptionControl {
    Toggle {
        default: bool,
    },
    IntSlider {
        min: i32,
        max: i32,
        step: i32,
        default: i32,
    },
    FloatSlider {
        min: f32,
        max: f32,
        step: f32,
        default: f32,
    },
    Enum {
        choices: Vec<String>,
        default: String,
    },
}

/// Full option declaration extracted from `shaders.properties`.
#[derive(Clone, Debug, PartialEq)]
pub struct PropOption {
    pub name: String,
    pub label: Option<String>,
    pub control: PropOptionControl,
    pub is_slider: bool,
}

/// Parsed conditional macro definition (`#define KEY [VALUE]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropMacroDef {
    pub name: String,
    pub value: Option<String>,
}

/// Parsed representation of a `shaders.properties` file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShaderProperties {
    /// Root `screen` entries, if declared.
    pub root_screen: Vec<ScreenEntry>,
    /// Named `screen.<GROUP>` layouts mapped by uppercase group key.
    pub screens: BTreeMap<String, Vec<ScreenEntry>>,
    /// Declared option definitions mapped by uppercase option name.
    pub options: BTreeMap<String, PropOption>,
    /// Explicit slider option names from `sliders=...`.
    pub sliders: BTreeSet<String>,
    /// Option display labels (`label.<NAME>=...`) mapped by uppercase name.
    pub labels: BTreeMap<String, String>,
    /// Explicit default overrides (`default.<NAME>=...`) mapped by uppercase name.
    pub defaults: BTreeMap<String, String>,
    /// Named profiles (`profile.<NAME>=...`) mapped by uppercase profile name.
    pub profiles: BTreeMap<String, Vec<String>>,
    /// Conditional macros active under the supplied environment.
    pub macros: BTreeMap<String, PropMacroDef>,
    /// Unrecognized `key=value` entries preserved for inspection.
    pub raw_entries: BTreeMap<String, String>,
    /// Non-fatal parser warnings (e.g. unbalanced `#endif`, invalid escape).
    pub warnings: Vec<String>,
}

impl ShaderProperties {
    /// Parse `shaders.properties` with an empty macro environment.
    pub fn parse(input: &str) -> Result<Self, CompatError> {
        Self::parse_with_defines(input, &BTreeMap::new())
    }

    /// Parse `shaders.properties` with pre-defined macros (e.g. GPU/engine flags).
    pub fn parse_with_defines(
        input: &str,
        initial_defines: &BTreeMap<String, String>,
    ) -> Result<Self, CompatError> {
        let mut props = Self::default();
        // Inject standard RustCraft / Minecraft 26.4.1 preprocessor macros (overridable via initial_defines).
        for (k, v) in [
            ("MC_VERSION", "260401"),
            ("MC_GL_VERSION", "460"),
            ("RUSTCRAFT", "1"),
        ] {
            props.macros.insert(
                k.to_owned(),
                PropMacroDef {
                    name: k.to_owned(),
                    value: Some(v.to_owned()),
                },
            );
        }
        for (k, v) in initial_defines {
            let key = k.trim().to_ascii_uppercase();
            if !key.is_empty() {
                props.macros.insert(
                    key.clone(),
                    PropMacroDef {
                        name: key,
                        value: Some(v.clone()),
                    },
                );
            }
        }

        // Track conditional compilation frames: (parent_active, branch_taken, current_active).
        let mut cond_stack: Vec<(bool, bool, bool)> = Vec::new();
        let is_active = |stack: &[(bool, bool, bool)]| stack.last().is_none_or(|f| f.2);

        let logical_lines = join_continued_lines(input);

        for (line_no, raw_line) in logical_lines {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('!') {
                continue;
            }

            // Distinguish preprocessor directives from `#` comments.
            if let Some(after_hash) = trimmed.strip_prefix('#') {
                let dir_trimmed = after_hash.trim_start();
                if handle_directive(dir_trimmed, line_no, &mut cond_stack, &mut props) {
                    continue;
                }
                // Regular `#` comment line.
                continue;
            }

            if !is_active(&cond_stack) {
                continue;
            }

            let Some((raw_key, raw_val)) = split_key_value(trimmed) else {
                props.warnings.push(format!(
                    "line {line_no}: skipped entry without '=' or ':' separator"
                ));
                continue;
            };

            let key = raw_key.trim();
            if key.is_empty() {
                props
                    .warnings
                    .push(format!("line {line_no}: skipped entry with empty key"));
                continue;
            }

            let (val, esc_warn) = unescape_property_value(raw_val.trim());
            if let Some(w) = esc_warn {
                props.warnings.push(format!("line {line_no}: {w}"));
            }

            if key == "screen" {
                props.root_screen = parse_screen_entries(&val);
            } else if let Some(group) = key.strip_prefix("screen.") {
                let g = group.trim().to_ascii_uppercase();
                if !g.is_empty() {
                    props.screens.insert(g, parse_screen_entries(&val));
                }
            } else if key == "sliders" {
                for tok in val.split_whitespace() {
                    let clean = tok.trim();
                    if !clean.is_empty() {
                        props.sliders.insert(clean.to_ascii_uppercase());
                    }
                }
            } else if let Some(opt_name) = key.strip_prefix("label.") {
                let upper = opt_name.trim().to_ascii_uppercase();
                if !upper.is_empty() {
                    props.labels.insert(upper, val);
                }
            } else if let Some(opt_name) = key.strip_prefix("default.") {
                let upper = opt_name.trim().to_ascii_uppercase();
                if !upper.is_empty() {
                    props.defaults.insert(upper, val);
                }
            } else if let Some(profile_name) = key.strip_prefix("profile.") {
                let upper = profile_name.trim().to_ascii_uppercase();
                if !upper.is_empty() {
                    let tokens = val
                        .split_whitespace()
                        .map(|t| t.trim().to_owned())
                        .filter(|t| !t.is_empty())
                        .collect();
                    props.profiles.insert(upper, tokens);
                }
            } else if let Some(opt_name) = key.strip_prefix("option.") {
                let name = opt_name.trim();
                if !is_valid_ident(name) {
                    return Err(CompatError::InvalidFormat {
                        message: format!("line {line_no}: invalid option identifier '{name}'"),
                    });
                }
                let control = parse_option_control(&val, line_no)?;
                let upper = name.to_ascii_uppercase();
                props.options.insert(
                    upper.clone(),
                    PropOption {
                        name: name.to_owned(),
                        label: None,
                        control,
                        is_slider: false,
                    },
                );
            } else {
                props.raw_entries.insert(key.to_owned(), val);
            }
        }

        if !cond_stack.is_empty() {
            props.warnings.push(format!(
                "unterminated conditional directive block ({} unclosed)",
                cond_stack.len()
            ));
        }

        // Attach labels, slider flags, and default overrides.
        for (upper, opt) in &mut props.options {
            if let Some(lbl) = props.labels.get(upper) {
                opt.label = Some(lbl.clone());
            }
            if props.sliders.contains(upper) {
                opt.is_slider = true;
            }
            if let Some(def_raw) = props.defaults.get(upper) {
                apply_default_override(&mut opt.control, def_raw, upper, &mut props.warnings);
            }
        }

        Ok(props)
    }

    /// Resolve the display label for an option, falling back to its raw name.
    pub fn option_label<'a>(&'a self, name: &'a str) -> &'a str {
        let upper = name.to_ascii_uppercase();
        if let Some(lbl) = self.labels.get(&upper) {
            lbl.as_str()
        } else if let Some(opt) = self.options.get(&upper) {
            opt.label.as_deref().unwrap_or(opt.name.as_str())
        } else {
            name
        }
    }

    /// Resolve a string default value for `name`, checking `default.*`, option definition,
    /// and finally returning `fallback`.
    pub fn resolve_default_or<'a>(&'a self, name: &str, fallback: &'a str) -> String {
        let upper = name.to_ascii_uppercase();
        if let Some(opt) = self.options.get(&upper) {
            return match &opt.control {
                PropOptionControl::Toggle { default } => default.to_string(),
                PropOptionControl::IntSlider { default, .. } => default.to_string(),
                PropOptionControl::FloatSlider { default, .. } => format!("{default}"),
                PropOptionControl::Enum { default, .. } => default.clone(),
            };
        }
        if let Some(def) = self.defaults.get(&upper) {
            return def.clone();
        }
        fallback.to_owned()
    }
}

fn is_valid_ident(name: &str) -> bool {
    !name.is_empty()
        && !name.as_bytes()[0].is_ascii_digit()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Join backslash-continued lines while preserving 1-based starting line numbers.
fn join_continued_lines(input: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut start_line = 1usize;
    let mut continuing = false;

    for (idx, raw) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if !continuing {
            start_line = line_no;
            current.clear();
        }
        if let Some(without_bs) = strip_unescaped_trailing_backslash(line) {
            current.push_str(without_bs);
            continuing = true;
        } else {
            current.push_str(line);
            out.push((start_line, std::mem::take(&mut current)));
            continuing = false;
        }
    }
    if continuing {
        out.push((start_line, current));
    }
    out
}

fn strip_unescaped_trailing_backslash(line: &str) -> Option<&str> {
    let bs_count = line.bytes().rev().take_while(|&b| b == b'\\').count();
    if bs_count % 2 == 1 {
        Some(&line[..line.len() - 1])
    } else {
        None
    }
}

/// Split a property entry on the first unescaped `=` character.
fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'=' => return Some((&line[..i], &line[i + 1..])),
            _ => i += 1,
        }
    }
    None
}

/// Decode standard `.properties` escape sequences without panicking.
fn unescape_property_value(raw: &str) -> (String, Option<String>) {
    let mut out = String::with_capacity(raw.len());
    let mut warn = None;
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some('=') => out.push('='),
            Some(':') => out.push(':'),
            Some(' ') => out.push(' '),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if hex.len() == 4 {
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(decoded) = char::from_u32(code) {
                            out.push(decoded);
                            continue;
                        }
                    }
                }
                warn = Some(format!("invalid unicode escape '\\u{hex}'"));
                out.push_str("\\u");
                out.push_str(&hex);
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    (out, warn)
}

fn parse_screen_entries(val: &str) -> Vec<ScreenEntry> {
    let mut entries = Vec::new();
    for tok in val.split_whitespace() {
        if tok == "<empty>" {
            entries.push(ScreenEntry::EmptySlot);
        } else if tok == "<profile>" {
            entries.push(ScreenEntry::ProfileSelector);
        } else if let Some(sub) = tok.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let name = sub.trim();
            if !name.is_empty() {
                entries.push(ScreenEntry::SubScreen(name.to_ascii_uppercase()));
            }
        } else {
            entries.push(ScreenEntry::Option(tok.to_owned()));
        }
    }
    entries
}

fn parse_option_control(spec: &str, line_no: usize) -> Result<PropOptionControl, CompatError> {
    let parts: Vec<&str> = spec.split(':').map(str::trim).collect();
    match parts.first().copied() {
        Some("toggle") => {
            let default = match parts.get(1).copied() {
                Some("true") | Some("1") => true,
                Some("false") | Some("0") => false,
                _ => {
                    return Err(CompatError::InvalidFormat {
                        message: format!("line {line_no}: invalid toggle default in '{spec}'"),
                    });
                }
            };
            Ok(PropOptionControl::Toggle { default })
        }
        Some("int") => {
            if parts.len() < 4 {
                return Err(CompatError::InvalidFormat {
                    message: format!("line {line_no}: expected int:min..max:step:default"),
                });
            }
            let (min_s, max_s) =
                parts[1]
                    .split_once("..")
                    .ok_or_else(|| CompatError::InvalidFormat {
                        message: format!("line {line_no}: expected min..max range"),
                    })?;
            let min: i32 = min_s
                .trim()
                .parse()
                .map_err(|_| CompatError::InvalidFormat {
                    message: format!("line {line_no}: invalid int min '{min_s}'"),
                })?;
            let max: i32 = max_s
                .trim()
                .parse()
                .map_err(|_| CompatError::InvalidFormat {
                    message: format!("line {line_no}: invalid int max '{max_s}'"),
                })?;
            let step: i32 = parts[2].parse().map_err(|_| CompatError::InvalidFormat {
                message: format!("line {line_no}: invalid int step '{}'", parts[2]),
            })?;
            let default: i32 = parts[3].parse().map_err(|_| CompatError::InvalidFormat {
                message: format!("line {line_no}: invalid int default '{}'", parts[3]),
            })?;
            let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
            Ok(PropOptionControl::IntSlider {
                min: lo,
                max: hi,
                step: step.max(1),
                default: default.clamp(lo, hi),
            })
        }
        Some("float") => {
            if parts.len() < 4 {
                return Err(CompatError::InvalidFormat {
                    message: format!("line {line_no}: expected float:min..max:step:default"),
                });
            }
            let (min_s, max_s) =
                parts[1]
                    .split_once("..")
                    .ok_or_else(|| CompatError::InvalidFormat {
                        message: format!("line {line_no}: expected min..max range"),
                    })?;
            let min: f32 = min_s
                .trim()
                .parse()
                .map_err(|_| CompatError::InvalidFormat {
                    message: format!("line {line_no}: invalid float min '{min_s}'"),
                })?;
            let max: f32 = max_s
                .trim()
                .parse()
                .map_err(|_| CompatError::InvalidFormat {
                    message: format!("line {line_no}: invalid float max '{max_s}'"),
                })?;
            let step: f32 = parts[2].parse().map_err(|_| CompatError::InvalidFormat {
                message: format!("line {line_no}: invalid float step '{}'", parts[2]),
            })?;
            let default: f32 = parts[3].parse().map_err(|_| CompatError::InvalidFormat {
                message: format!("line {line_no}: invalid float default '{}'", parts[3]),
            })?;
            if !min.is_finite() || !max.is_finite() || !step.is_finite() || !default.is_finite() {
                return Err(CompatError::InvalidFormat {
                    message: format!("line {line_no}: non-finite float parameter"),
                });
            }
            let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
            Ok(PropOptionControl::FloatSlider {
                min: lo,
                max: hi,
                step: step.max(0.0),
                default: default.clamp(lo, hi),
            })
        }
        Some("enum") => {
            if parts.len() < 3 {
                return Err(CompatError::InvalidFormat {
                    message: format!("line {line_no}: expected enum:a,b,c:default"),
                });
            }
            let choices: Vec<String> = parts[1]
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            if choices.is_empty() {
                return Err(CompatError::InvalidFormat {
                    message: format!("line {line_no}: enum requires at least 1 choice"),
                });
            }
            let default = parts[2].to_owned();
            let resolved = if choices.contains(&default) {
                default
            } else {
                choices[0].clone()
            };
            Ok(PropOptionControl::Enum {
                choices,
                default: resolved,
            })
        }
        _ => Err(CompatError::InvalidFormat {
            message: format!("line {line_no}: unknown option control spec '{spec}'"),
        }),
    }
}

fn apply_default_override(
    control: &mut PropOptionControl,
    raw: &str,
    name: &str,
    warnings: &mut Vec<String>,
) {
    match control {
        PropOptionControl::Toggle { default } => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" => *default = true,
            "false" | "0" | "off" => *default = false,
            _ => warnings.push(format!(
                "ignored invalid bool default '{raw}' for option '{name}'"
            )),
        },
        PropOptionControl::IntSlider {
            min, max, default, ..
        } => {
            if let Ok(v) = raw.trim().parse::<i32>() {
                *default = v.clamp(*min, *max);
            } else {
                warnings.push(format!(
                    "ignored invalid int default '{raw}' for option '{name}'"
                ));
            }
        }
        PropOptionControl::FloatSlider {
            min, max, default, ..
        } => {
            if let Ok(v) = raw.trim().parse::<f32>() {
                if v.is_finite() {
                    *default = v.clamp(*min, *max);
                    return;
                }
            }
            warnings.push(format!(
                "ignored invalid float default '{raw}' for option '{name}'"
            ));
        }
        PropOptionControl::Enum { choices, default } => {
            let trimmed = raw.trim();
            if choices.iter().any(|c| c == trimmed) {
                *default = trimmed.to_owned();
            } else {
                warnings.push(format!(
                    "ignored unknown enum default '{raw}' for option '{name}'; falling back to '{default}'"
                ));
            }
        }
    }
}

/// Handle `#if`, `#ifdef`, `#ifndef`, `#elif`, `#else`, `#endif`, `#define`.
/// Returns `true` if the line was a recognized directive, `false` if it was a plain comment.
fn handle_directive(
    dir: &str,
    line_no: usize,
    stack: &mut Vec<(bool, bool, bool)>,
    props: &mut ShaderProperties,
) -> bool {
    let parent_active = stack.last().is_none_or(|f| f.2);

    if let Some(rest) = dir
        .strip_prefix("ifdef")
        .filter(|r| r.starts_with(char::is_whitespace))
    {
        let name = rest.trim().to_ascii_uppercase();
        let cond = props.macros.contains_key(&name);
        let active = parent_active && cond;
        stack.push((parent_active, active, active));
        return true;
    }
    if let Some(rest) = dir
        .strip_prefix("ifndef")
        .filter(|r| r.starts_with(char::is_whitespace))
    {
        let name = rest.trim().to_ascii_uppercase();
        let cond = !props.macros.contains_key(&name);
        let active = parent_active && cond;
        stack.push((parent_active, active, active));
        return true;
    }
    if let Some(rest) = dir
        .strip_prefix("if")
        .filter(|r| r.starts_with(char::is_whitespace))
    {
        let cond = eval_condition(rest.trim(), &props.macros);
        let active = parent_active && cond;
        stack.push((parent_active, active, active));
        return true;
    }
    if let Some(rest) = dir
        .strip_prefix("elif")
        .filter(|r| r.starts_with(char::is_whitespace))
    {
        if let Some(top) = stack.last_mut() {
            if top.0 && !top.1 && eval_condition(rest.trim(), &props.macros) {
                top.1 = true;
                top.2 = true;
            } else {
                top.2 = false;
            }
        } else {
            props
                .warnings
                .push(format!("line {line_no}: stray '#elif' without '#if'"));
        }
        return true;
    }
    if dir == "else" || dir.starts_with("else ") || dir.starts_with("else\t") {
        if let Some(top) = stack.last_mut() {
            top.2 = top.0 && !top.1;
            top.1 = true;
        } else {
            props
                .warnings
                .push(format!("line {line_no}: stray '#else' without '#if'"));
        }
        return true;
    }
    if dir == "endif" || dir.starts_with("endif ") || dir.starts_with("endif\t") {
        if stack.pop().is_none() {
            props
                .warnings
                .push(format!("line {line_no}: stray '#endif' without '#if'"));
        }
        return true;
    }
    if let Some(rest) = dir
        .strip_prefix("define")
        .filter(|r| r.starts_with(char::is_whitespace))
    {
        if parent_active {
            let mut parts = rest.trim().splitn(2, char::is_whitespace);
            if let Some(raw_name) = parts.next() {
                let name = raw_name.trim().to_ascii_uppercase();
                let value = parts
                    .next()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                if !name.is_empty() {
                    props
                        .macros
                        .insert(name.clone(), PropMacroDef { name, value });
                }
            }
        }
        return true;
    }

    false
}

fn strip_outer_parens(mut expr: &str) -> &str {
    loop {
        let t = expr.trim();
        if t.starts_with('(') && t.ends_with(')') {
            let bytes = t.as_bytes();
            let mut depth = 0i32;
            let mut wraps_all = true;
            for (i, &b) in bytes.iter().enumerate() {
                match b {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 && i + 1 < bytes.len() {
                            wraps_all = false;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if wraps_all && depth == 0 {
                expr = &t[1..t.len() - 1];
                continue;
            }
        }
        return t;
    }
}

fn parse_int_literal(s: &str) -> Option<i64> {
    let t = s.trim();
    if let Ok(v) = t.parse::<i64>() {
        return Some(v);
    }
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return i64::from_str_radix(hex, 16).ok();
    }
    match t {
        "true" | "TRUE" => Some(1),
        "false" | "FALSE" => Some(0),
        _ => None,
    }
}

fn eval_int_expr(expr: &str, macros: &BTreeMap<String, PropMacroDef>) -> Option<i64> {
    let t = strip_outer_parens(expr);
    if t.is_empty() {
        return None;
    }
    if let Some((lhs, rhs)) = split_top_level(t, "||") {
        let a = eval_int_expr(lhs, macros).unwrap_or(0) != 0;
        let b = if a { true } else { eval_int_expr(rhs, macros).unwrap_or(0) != 0 };
        return Some(i64::from(a || b));
    }
    if let Some((lhs, rhs)) = split_top_level(t, "&&") {
        let a = eval_int_expr(lhs, macros).unwrap_or(0) != 0;
        let b = if !a { false } else { eval_int_expr(rhs, macros).unwrap_or(0) != 0 };
        return Some(i64::from(a && b));
    }
    for (op, cmp_fn) in [
        ("==", (|a: i64, b: i64| a == b) as fn(i64, i64) -> bool),
        ("!=", |a, b| a != b),
    ] {
        if let Some((lhs, rhs)) = split_top_level(t, op) {
            if let (Some(a), Some(b)) = (eval_int_expr(lhs, macros), eval_int_expr(rhs, macros)) {
                return Some(i64::from(cmp_fn(a, b)));
            }
            let eq = lhs.trim() == rhs.trim();
            return Some(i64::from(if op == "==" { eq } else { !eq }));
        }
    }
    for (op, cmp_fn) in [
        ("<=", (|a: i64, b: i64| a <= b) as fn(i64, i64) -> bool),
        (">=", |a, b| a >= b),
        ("<", |a, b| a < b),
        (">", |a, b| a > b),
    ] {
        if let Some((lhs, rhs)) = split_top_level(t, op) {
            let a = eval_int_expr(lhs, macros)?;
            let b = eval_int_expr(rhs, macros)?;
            return Some(i64::from(cmp_fn(a, b)));
        }
    }
    if let Some((lhs, rhs)) = split_top_level_add_sub(t) {
        let a = eval_int_expr(lhs.0, macros)?;
        let b = eval_int_expr(rhs, macros)?;
        return if lhs.1 == b'+' {
            a.checked_add(b)
        } else {
            a.checked_sub(b)
        };
    }
    if let Some(inner) = t.strip_prefix('!') {
        return Some(i64::from(eval_int_expr(inner, macros).unwrap_or(0) == 0));
    }
    if let Some(inner) = t.strip_prefix('-') {
        return eval_int_expr(inner, macros).and_then(|v| v.checked_neg());
    }
    if let Some(inner) = t.strip_prefix('+') {
        return eval_int_expr(inner, macros);
    }
    if let Some(inner) = t.strip_prefix("defined(").and_then(|s| s.strip_suffix(')')) {
        return Some(i64::from(
            macros.contains_key(&inner.trim().to_ascii_uppercase()),
        ));
    }
    if let Some(rest) = t.strip_prefix("defined") {
        if rest.starts_with(char::is_whitespace) {
            let ident = rest.trim();
            if !ident.is_empty() && ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Some(i64::from(macros.contains_key(&ident.to_ascii_uppercase())));
            }
        }
    }
    if let Some(v) = parse_int_literal(t) {
        return Some(v);
    }
    let upper = t.to_ascii_uppercase();
    if let Some(def) = macros.get(&upper) {
        match def.value.as_deref() {
            Some(v) => parse_int_literal(v),
            None => Some(1),
        }
    } else if t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Some(0)
    } else {
        None
    }
}

fn split_top_level_add_sub(expr: &str) -> Option<((&str, u8), &str)> {
    let mut depth = 0i32;
    let bytes = expr.as_bytes();
    let mut i = bytes.len();
    while i > 0 {
        i -= 1;
        match bytes[i] {
            b')' => depth += 1,
            b'(' => depth = (depth - 1).max(0),
            b'+' | b'-' if depth == 0 && i > 0 => {
                let prev = expr[..i].trim_end().as_bytes().last().copied();
                let is_unary = matches!(
                    prev,
                    None | Some(b'+' | b'-' | b'!' | b'(' | b'=' | b'<' | b'>' | b'&' | b'|')
                );
                if !is_unary {
                    return Some(((&expr[..i], bytes[i]), &expr[i + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// Evaluate preprocessor boolean and numeric comparison expressions
/// (`defined(FOO)`, `defined FOO`, `!FOO`, `A && B`, `A || B`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `+/-`, integer literals).
fn eval_condition(expr: &str, macros: &BTreeMap<String, PropMacroDef>) -> bool {
    eval_int_expr(expr, macros).unwrap_or(0) != 0
}

fn split_top_level<'a>(expr: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    let mut depth = 0i32;
    let bytes = expr.as_bytes();
    let op_bytes = op.as_bytes();
    let mut i = 0;
    while i + op_bytes.len() <= bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth = (depth - 1).max(0),
            _ if depth == 0 && &bytes[i..i + op_bytes.len()] == op_bytes => {
                return Some((&expr[..i], &expr[i + op_bytes.len()..]));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_screens_comments_escapes_and_sliders() {
        let input = r#"
            # Regular comment line
            // C-style comment line
            screen = <profile> [LIGHTING] <empty> SHADOW_MAP
            screen.LIGHTING = \
                BLOOM_ENABLED EXPOSURE
            sliders = EXPOSURE
            option.BLOOM_ENABLED = toggle:true
            option.EXPOSURE = float:0.5..2.0:0.1:1.0
            option.TONEMAP = enum:ACES,AgX,Neutral:Neutral
            label.EXPOSURE = Exposure\:\ 1.0\u0020EV\nLinear
            default.EXPOSURE = 1.2
        "#;
        let props = ShaderProperties::parse(input).expect("parse properties");
        assert_eq!(
            props.root_screen,
            vec![
                ScreenEntry::ProfileSelector,
                ScreenEntry::SubScreen("LIGHTING".to_owned()),
                ScreenEntry::EmptySlot,
                ScreenEntry::Option("SHADOW_MAP".to_owned()),
            ]
        );
        assert_eq!(
            props.screens.get("LIGHTING"),
            Some(&vec![
                ScreenEntry::Option("BLOOM_ENABLED".to_owned()),
                ScreenEntry::Option("EXPOSURE".to_owned()),
            ])
        );
        let exp = props.options.get("EXPOSURE").expect("EXPOSURE option");
        assert!(exp.is_slider);
        assert_eq!(
            exp.control,
            PropOptionControl::FloatSlider {
                min: 0.5,
                max: 2.0,
                step: 0.1,
                default: 1.2,
            }
        );
        assert_eq!(props.option_label("EXPOSURE"), "Exposure: 1.0 EV\nLinear");
    }

    #[test]
    fn evaluates_conditional_macros_and_fallbacks() {
        let input = r#"
            #define FEATURE_SSR 1
            #ifdef FEATURE_SSR
            option.SSR = toggle:true
            #else
            option.SSR = toggle:false
            #endif
            #if defined(MISSING_FLAG) || !FEATURE_SSR
            option.SHOULD_SKIP = toggle:true
            #endif
            option.QUALITY = enum:LOW,MED,HIGH:MED
            default.QUALITY = INVALID_CHOICE
        "#;
        let props = ShaderProperties::parse(input).expect("parse conditionals");
        assert_eq!(
            props.options.get("SSR").map(|o| &o.control),
            Some(&PropOptionControl::Toggle { default: true })
        );
        assert!(!props.options.contains_key("SHOULD_SKIP"));
        // Invalid default override falls back to enum default ("MED") with a warning.
        assert_eq!(props.resolve_default_or("QUALITY", "LOW"), "MED");
        assert!(!props.warnings.is_empty());
        assert_eq!(
            props.resolve_default_or("UNKNOWN_OPT", "fallback"),
            "fallback"
        );
    }

    #[test]
    fn handles_unbalanced_directives_without_panicking() {
        let input = "#endif\n#ifdef NEVER_CLOSED\noption.A = toggle:true\n";
        let props = ShaderProperties::parse(input).expect("must not panic");
        assert!(props.warnings.len() >= 2);
        assert!(!props.options.contains_key("A"));
    }

    #[test]
    fn evaluates_numeric_comparisons_and_default_mc_version() {
        let input = r#"
            #if MC_VERSION >= 12104
            option.MODERN_CLOUDS = toggle:true
            #else
            option.LEGACY_CLOUDS = toggle:true
            #endif
            #if MC_VERSION < 12000 || (MC_VERSION == 260401 && defined(RUSTCRAFT))
            option.RUSTCRAFT_OK = toggle:true
            #endif
        "#;
        let props = ShaderProperties::parse(input).expect("parse ok");
        assert!(props.options.contains_key("MODERN_CLOUDS"));
        assert!(!props.options.contains_key("LEGACY_CLOUDS"));
        assert!(props.options.contains_key("RUSTCRAFT_OK"));

        // External override of MC_VERSION must take precedence
        let mut overrides = BTreeMap::new();
        overrides.insert("MC_VERSION".to_owned(), "11904".to_owned());
        let old_props = ShaderProperties::parse_with_defines(input, &overrides).expect("parse ok");
        assert!(!old_props.options.contains_key("MODERN_CLOUDS"));
        assert!(old_props.options.contains_key("LEGACY_CLOUDS"));
        assert!(old_props.options.contains_key("RUSTCRAFT_OK"));
    }

    #[test]
    fn eval_condition_handles_precedence_arithmetic_and_bare_defined() {
        let mut macros = BTreeMap::new();
        macros.insert(
            "A".to_owned(),
            PropMacroDef {
                name: "A".to_owned(),
                value: Some("0".to_owned()),
            },
        );
        macros.insert(
            "B".to_owned(),
            PropMacroDef {
                name: "B".to_owned(),
                value: Some("1".to_owned()),
            },
        );
        macros.insert(
            "MC_VERSION".to_owned(),
            PropMacroDef {
                name: "MC_VERSION".to_owned(),
                value: Some("260401".to_owned()),
            },
        );
        assert!(eval_condition("!A == B", &macros));
        assert!(eval_condition("A < B == 1", &macros));
        assert!(eval_condition("1 + 1 == 2", &macros));
        assert!(eval_condition("defined B", &macros));
        assert!(!eval_condition("defined MISSING_FLAG", &macros));
        assert!(eval_condition("MC_VERSION >= 260401", &macros));
        assert!(eval_condition("-B == -1", &macros));
    }
}
