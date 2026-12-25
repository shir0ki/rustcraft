//! External WGSL shader pack metadata parser (`shaders.properties` & `pack.json`)
//! and safe WGSL option constant/macro preprocessor.
//!
//! Zero external dependencies; enforces strict numeric clamping, `NaN`/infinity
//! rejection, and identifier validation so untrusted option values can never
//! break WGSL compilation or inject arbitrary shader code.

use std::collections::BTreeMap;

const MAX_JSON_DEPTH: usize = 32;

/// Configurable shader pack option type & constraints.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderOptionKind {
    Toggle {
        default: bool,
    },
    IntRange {
        min: i32,
        max: i32,
        step: i32,
        default: i32,
    },
    FloatRange {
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

/// Single user-configurable option declared by an external WGSL shader pack.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderOptionDef {
    /// Canonical option identifier (ASCII `[A-Za-z0-9_]+`).
    pub name: String,
    /// Human-readable UI label.
    pub label: String,
    pub kind: ShaderOptionKind,
}

/// Runtime value assigned to a shader option.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderOptionValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    Enum(String),
}

/// Parsed metadata and option definitions for an external WGSL shader pack.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShaderPackMeta {
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub world_shader_file: Option<String>,
    pub post_shader_file: Option<String>,
    pub options: Vec<ShaderOptionDef>,
}

/// User-selected override values for shader pack options.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShaderOptionValues {
    pub overrides: BTreeMap<String, ShaderOptionValue>,
}

impl ShaderOptionValues {
    pub fn set_bool(&mut self, name: impl Into<String>, value: bool) {
        self.overrides
            .insert(name.into(), ShaderOptionValue::Bool(value));
    }

    pub fn set_int(&mut self, name: impl Into<String>, value: i32) {
        self.overrides
            .insert(name.into(), ShaderOptionValue::Int(value));
    }

    pub fn set_float(&mut self, name: impl Into<String>, value: f32) {
        self.overrides
            .insert(name.into(), ShaderOptionValue::Float(value));
    }

    pub fn set_enum(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.overrides
            .insert(name.into(), ShaderOptionValue::Enum(value.into()));
    }

    /// Resolve an option definition against user overrides, clamping numeric ranges
    /// and rejecting `NaN` / `±inf` or invalid enum choices.
    pub fn resolve_sanitized(&self, def: &ShaderOptionDef) -> ShaderOptionValue {
        let ov = self.overrides.get(&def.name).or_else(|| {
            let target = def.name.to_ascii_uppercase();
            self.overrides
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&target))
                .map(|(_, v)| v)
        });
        match &def.kind {
            ShaderOptionKind::Toggle { default } => match ov {
                Some(ShaderOptionValue::Bool(b)) => ShaderOptionValue::Bool(*b),
                _ => ShaderOptionValue::Bool(*default),
            },
            ShaderOptionKind::IntRange {
                min,
                max,
                step,
                default,
            } => {
                let (lo, hi) = if min <= max {
                    (*min, *max)
                } else {
                    (*max, *min)
                };
                let step_clean = (*step).max(1);
                let raw = match ov {
                    Some(ShaderOptionValue::Int(v)) => *v,
                    _ => *default,
                };
                let clamped = raw.clamp(lo, hi);
                let offset = ((clamped as i64 - lo as i64) / step_clean as i64) * step_clean as i64;
                let snapped = (lo as i64 + offset).clamp(lo as i64, hi as i64) as i32;
                ShaderOptionValue::Int(snapped)
            }
            ShaderOptionKind::FloatRange {
                min,
                max,
                step,
                default,
            } => {
                let lo = if min.is_finite() { *min } else { 0.0 };
                let hi = if max.is_finite() { *max } else { lo };
                let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
                let def_clean = if default.is_finite() {
                    default.clamp(lo, hi)
                } else {
                    lo
                };
                let raw = match ov {
                    Some(ShaderOptionValue::Float(v)) if v.is_finite() => *v,
                    Some(ShaderOptionValue::Int(v)) => *v as f32,
                    _ => def_clean,
                };
                let clamped = raw.clamp(lo, hi);
                let snapped = if step.is_finite() && *step > 0.0 {
                    let steps = ((clamped - lo) / *step).round();
                    (lo + steps * *step).clamp(lo, hi)
                } else {
                    clamped
                };
                ShaderOptionValue::Float(if snapped.is_finite() {
                    snapped
                } else {
                    def_clean
                })
            }
            ShaderOptionKind::Enum { choices, default } => {
                if let Some(ShaderOptionValue::Enum(s)) = ov {
                    if choices.iter().any(|c| c == s) {
                        return ShaderOptionValue::Enum(s.clone());
                    }
                }
                if choices.iter().any(|c| c == default) {
                    ShaderOptionValue::Enum(default.clone())
                } else {
                    ShaderOptionValue::Enum(choices.first().cloned().unwrap_or_default())
                }
            }
        }
    }
}

fn is_valid_option_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.as_bytes()[0].is_ascii_digit()
}

/// Auto-detect and parse either JSON (`pack.json`) or `key=value` (`shaders.properties`) shader config.
pub fn parse_shader_pack_config(text: &str) -> Result<ShaderPackMeta, String> {
    if text.trim_start().starts_with('{') {
        parse_shader_pack_json(text)
    } else {
        parse_shader_pack_properties(text)
    }
}

/// Parse a `shaders.properties` / `key=value` shader pack configuration file.
///
/// Supported option syntax:
/// - `option.<NAME>=toggle:<true|false>`
/// - `option.<NAME>=int:<min>..<max>:<step>:<default>`
/// - `option.<NAME>=float:<min>..<max>:<step>:<default>`
/// - `option.<NAME>=enum:<c1,c2,...>:<default>`
/// - `label.<NAME>=Human Label`
pub fn parse_shader_pack_properties(text: &str) -> Result<ShaderPackMeta, String> {
    let mut meta = ShaderPackMeta::default();
    let mut labels: BTreeMap<String, String> = BTreeMap::new();

    for (line_no, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Some((raw_k, raw_v)) = line.split_once('=') else {
            return Err(format!("line {}: expected 'key=value'", line_no + 1));
        };
        let key = raw_k.trim();
        let val = raw_v.trim();
        match key {
            "id" => meta.id = val.to_owned(),
            "name" => meta.name = val.to_owned(),
            "author" => meta.author = val.to_owned(),
            "version" => meta.version = val.to_owned(),
            "description" => meta.description = val.to_owned(),
            "world_shader_file" => {
                meta.world_shader_file = if val.is_empty() {
                    None
                } else {
                    Some(val.to_owned())
                };
            }
            "post_shader_file" => {
                meta.post_shader_file = if val.is_empty() {
                    None
                } else {
                    Some(val.to_owned())
                };
            }
            _ if let Some(rest) = key.strip_prefix("label.") => {
                let name = rest.trim();
                if is_valid_option_name(name) {
                    labels.insert(name.to_ascii_uppercase(), val.to_owned());
                }
            }
            _ if let Some(rest) = key.strip_prefix("option.") => {
                let name = rest.trim();
                if !is_valid_option_name(name) {
                    return Err(format!(
                        "line {}: invalid option identifier '{name}'",
                        line_no + 1
                    ));
                }
                if meta
                    .options
                    .iter()
                    .any(|o| o.name.eq_ignore_ascii_case(name))
                {
                    return Err(format!(
                        "line {}: duplicate option identifier '{name}'",
                        line_no + 1
                    ));
                }
                let kind = parse_property_option_spec(val, line_no + 1)?;
                meta.options.push(ShaderOptionDef {
                    name: name.to_owned(),
                    label: name.to_owned(),
                    kind,
                });
            }
            _ => {}
        }
    }

    for opt in &mut meta.options {
        if let Some(lbl) = labels.get(&opt.name.to_ascii_uppercase()) {
            opt.label = lbl.clone();
        }
    }

    if meta.id.is_empty() && meta.name.is_empty() && meta.options.is_empty() {
        return Err("empty shader pack properties file".to_owned());
    }
    Ok(meta)
}

fn parse_property_option_spec(spec: &str, line: usize) -> Result<ShaderOptionKind, String> {
    let parts: Vec<&str> = spec.split(':').map(str::trim).collect();
    match parts.first().copied() {
        Some("toggle") => {
            let def = match parts.get(1).copied() {
                Some("true") => true,
                Some("false") => false,
                _ => return Err(format!("line {line}: invalid toggle default")),
            };
            Ok(ShaderOptionKind::Toggle { default: def })
        }
        Some("int") => {
            if parts.len() < 4 {
                return Err(format!("line {line}: expected int:min..max:step:default"));
            }
            let (min_s, max_s) = parts[1]
                .split_once("..")
                .ok_or_else(|| format!("line {line}: expected min..max"))?;
            let min: i32 = min_s
                .trim()
                .parse()
                .map_err(|_| format!("line {line}: invalid int min"))?;
            let max: i32 = max_s
                .trim()
                .parse()
                .map_err(|_| format!("line {line}: invalid int max"))?;
            let step: i32 = parts[2]
                .parse()
                .map_err(|_| format!("line {line}: invalid int step"))?;
            let default: i32 = parts[3]
                .parse()
                .map_err(|_| format!("line {line}: invalid int default"))?;
            let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
            Ok(ShaderOptionKind::IntRange {
                min: lo,
                max: hi,
                step: step.max(1),
                default: default.clamp(lo, hi),
            })
        }
        Some("float") => {
            if parts.len() < 4 {
                return Err(format!("line {line}: expected float:min..max:step:default"));
            }
            let (min_s, max_s) = parts[1]
                .split_once("..")
                .ok_or_else(|| format!("line {line}: expected min..max"))?;
            let min: f32 = min_s
                .trim()
                .parse()
                .map_err(|_| format!("line {line}: invalid float min"))?;
            let max: f32 = max_s
                .trim()
                .parse()
                .map_err(|_| format!("line {line}: invalid float max"))?;
            let step: f32 = parts[2]
                .parse()
                .map_err(|_| format!("line {line}: invalid float step"))?;
            let default: f32 = parts[3]
                .parse()
                .map_err(|_| format!("line {line}: invalid float default"))?;
            if !min.is_finite() || !max.is_finite() || !step.is_finite() || !default.is_finite() {
                return Err(format!("line {line}: non-finite float option parameter"));
            }
            let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
            Ok(ShaderOptionKind::FloatRange {
                min: lo,
                max: hi,
                step: step.max(0.0),
                default: default.clamp(lo, hi),
            })
        }
        Some("enum") => {
            if parts.len() < 3 {
                return Err(format!("line {line}: expected enum:a,b,c:default"));
            }
            let choices: Vec<String> = parts[1]
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            if choices.is_empty() {
                return Err(format!(
                    "line {line}: enum option requires at least 1 choice"
                ));
            }
            let default = parts[2].to_owned();
            let resolved_default = if choices.contains(&default) {
                default
            } else {
                choices[0].clone()
            };
            Ok(ShaderOptionKind::Enum {
                choices,
                default: resolved_default,
            })
        }
        _ => Err(format!("line {line}: unknown option spec '{spec}'")),
    }
}

/// Parse a JSON `pack.json` shader pack configuration file.
pub fn parse_shader_pack_json(json: &str) -> Result<ShaderPackMeta, String> {
    let mut parser = JsonParser::new(json);
    let root = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err("trailing characters after shader pack JSON".to_owned());
    }
    let obj = root
        .as_object()
        .ok_or_else(|| "shader pack JSON root must be an object".to_owned())?;

    let mut meta = ShaderPackMeta {
        id: obj
            .get("id")
            .and_then(JsonVal::as_str)
            .unwrap_or("")
            .to_owned(),
        name: obj
            .get("name")
            .and_then(JsonVal::as_str)
            .unwrap_or("")
            .to_owned(),
        author: obj
            .get("author")
            .and_then(JsonVal::as_str)
            .unwrap_or("")
            .to_owned(),
        version: obj
            .get("version")
            .and_then(JsonVal::as_str)
            .unwrap_or("")
            .to_owned(),
        description: obj
            .get("description")
            .and_then(JsonVal::as_str)
            .unwrap_or("")
            .to_owned(),
        world_shader_file: obj
            .get("world_shader_file")
            .and_then(JsonVal::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        post_shader_file: obj
            .get("post_shader_file")
            .and_then(JsonVal::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        options: Vec::new(),
    };

    if let Some(opts) = obj.get("options") {
        let arr = opts
            .as_array()
            .ok_or_else(|| "'options' must be a JSON array".to_owned())?;
        for item in arr {
            let o = item
                .as_object()
                .ok_or_else(|| "option entry must be a JSON object".to_owned())?;
            let name = o
                .get("name")
                .and_then(JsonVal::as_str)
                .filter(|n| is_valid_option_name(n))
                .ok_or_else(|| "option missing valid identifier 'name'".to_owned())?
                .to_owned();
            if meta
                .options
                .iter()
                .any(|existing| existing.name.eq_ignore_ascii_case(&name))
            {
                return Err(format!("duplicate option identifier '{name}'"));
            }
            let label = o
                .get("label")
                .and_then(JsonVal::as_str)
                .unwrap_or(&name)
                .to_owned();
            let ty = o
                .get("type")
                .and_then(JsonVal::as_str)
                .ok_or_else(|| format!("option '{name}' missing 'type'"))?;

            let kind = match ty {
                "toggle" => {
                    let default = o.get("default").and_then(JsonVal::as_bool).unwrap_or(false);
                    ShaderOptionKind::Toggle { default }
                }
                "int" => {
                    let min = o
                        .get("min")
                        .and_then(JsonVal::as_f64)
                        .ok_or_else(|| format!("int option '{name}' missing 'min'"))?
                        as i32;
                    let max = o
                        .get("max")
                        .and_then(JsonVal::as_f64)
                        .ok_or_else(|| format!("int option '{name}' missing 'max'"))?
                        as i32;
                    let step = o
                        .get("step")
                        .and_then(JsonVal::as_f64)
                        .unwrap_or(1.0)
                        .round() as i32;
                    let default = o
                        .get("default")
                        .and_then(JsonVal::as_f64)
                        .unwrap_or(min as f64)
                        .round() as i32;
                    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
                    ShaderOptionKind::IntRange {
                        min: lo,
                        max: hi,
                        step: step.max(1),
                        default: default.clamp(lo, hi),
                    }
                }
                "float" => {
                    let min = o
                        .get("min")
                        .and_then(JsonVal::as_f64)
                        .ok_or_else(|| format!("float option '{name}' missing 'min'"))?
                        as f32;
                    let max = o
                        .get("max")
                        .and_then(JsonVal::as_f64)
                        .ok_or_else(|| format!("float option '{name}' missing 'max'"))?
                        as f32;
                    let step = o.get("step").and_then(JsonVal::as_f64).unwrap_or(0.0) as f32;
                    let default = o
                        .get("default")
                        .and_then(JsonVal::as_f64)
                        .unwrap_or(min as f64) as f32;
                    if !min.is_finite()
                        || !max.is_finite()
                        || !step.is_finite()
                        || !default.is_finite()
                    {
                        return Err(format!("non-finite float parameter in option '{name}'"));
                    }
                    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
                    ShaderOptionKind::FloatRange {
                        min: lo,
                        max: hi,
                        step: step.max(0.0),
                        default: default.clamp(lo, hi),
                    }
                }
                "enum" => {
                    let choices_arr = o
                        .get("choices")
                        .and_then(JsonVal::as_array)
                        .ok_or_else(|| format!("enum option '{name}' missing 'choices'"))?;
                    let mut choices = Vec::with_capacity(choices_arr.len());
                    for c in choices_arr {
                        if let Some(s) = c.as_str() {
                            if !s.is_empty() {
                                choices.push(s.to_owned());
                            }
                        }
                    }
                    if choices.is_empty() {
                        return Err(format!("enum option '{name}' has no choices"));
                    }
                    let def = o
                        .get("default")
                        .and_then(JsonVal::as_str)
                        .unwrap_or(&choices[0])
                        .to_owned();
                    let resolved = if choices.contains(&def) {
                        def
                    } else {
                        choices[0].clone()
                    };
                    ShaderOptionKind::Enum {
                        choices,
                        default: resolved,
                    }
                }
                other => return Err(format!("unknown option type '{other}' for '{name}'")),
            };

            meta.options.push(ShaderOptionDef { name, label, kind });
        }
    }

    Ok(meta)
}

fn format_wgsl_f32(v: f32) -> String {
    let clean = if v.is_finite() { v } else { 0.0 };
    let s = format!("{clean}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

fn format_wgsl_literal(def: &ShaderOptionDef, val: &ShaderOptionValue, target_ty: &str) -> String {
    match (&def.kind, val) {
        (ShaderOptionKind::Toggle { .. }, ShaderOptionValue::Bool(b)) => match target_ty {
            "f32" => if *b { "1.0" } else { "0.0" }.to_owned(),
            "i32" => if *b { "1i" } else { "0i" }.to_owned(),
            "u32" => if *b { "1u" } else { "0u" }.to_owned(),
            _ => if *b { "true" } else { "false" }.to_owned(),
        },
        (ShaderOptionKind::IntRange { .. }, ShaderOptionValue::Int(v)) => match target_ty {
            "f32" => format_wgsl_f32(*v as f32),
            "u32" => format!("{}u", (*v).max(0)),
            "bool" => if *v != 0 { "true" } else { "false" }.to_owned(),
            _ => format!("{v}i"),
        },
        (ShaderOptionKind::FloatRange { .. }, ShaderOptionValue::Float(v)) => match target_ty {
            "i32" => format!("{}i", v.round() as i32),
            "u32" => format!("{}u", (v.round() as i64).max(0) as u32),
            "bool" => if *v != 0.0 { "true" } else { "false" }.to_owned(),
            _ => format_wgsl_f32(*v),
        },
        (ShaderOptionKind::Enum { choices, .. }, ShaderOptionValue::Enum(choice)) => {
            let idx = choices.iter().position(|c| c == choice).unwrap_or(0);
            match target_ty {
                "f32" => format_wgsl_f32(idx as f32),
                "i32" => format!("{idx}i"),
                "bool" => if idx != 0 { "true" } else { "false" }.to_owned(),
                _ => format!("{idx}u"),
            }
        }
        _ => "0.0".to_owned(),
    }
}

fn default_wgsl_type(kind: &ShaderOptionKind) -> &'static str {
    match kind {
        ShaderOptionKind::Toggle { .. } => "bool",
        ShaderOptionKind::IntRange { .. } => "i32",
        ShaderOptionKind::FloatRange { .. } => "f32",
        ShaderOptionKind::Enum { .. } => "u32",
    }
}

/// Safely preprocess WGSL source by substituting `const OPT_<NAME>: <ty> = ...;` declarations
/// and `// @option <NAME>` placeholder directives with sanitized option values.
///
/// Lines that do not match a declared option are preserved verbatim.
pub fn preprocess_wgsl_options(
    source: &str,
    defs: &[ShaderOptionDef],
    values: &ShaderOptionValues,
) -> String {
    if defs.is_empty() {
        return source.to_owned();
    }

    // Build lookup by uppercase option name for deterministic matching against OPT_<NAME>
    let mut lookup: BTreeMap<String, (&ShaderOptionDef, ShaderOptionValue)> = BTreeMap::new();
    for def in defs {
        if is_valid_option_name(&def.name) {
            let resolved = values.resolve_sanitized(def);
            lookup.insert(def.name.to_ascii_uppercase(), (def, resolved));
        }
    }

    let mut out = String::with_capacity(source.len() + 64);

    for raw_line in source.split_inclusive('\n') {
        let (line, eol) = if let Some(s) = raw_line.strip_suffix("\r\n") {
            (s, "\r\n")
        } else if let Some(s) = raw_line.strip_suffix('\n') {
            (s, "\n")
        } else {
            (raw_line, "")
        };

        let indent_len = line.len() - line.trim_start().len();
        let indent = &line[..indent_len];
        let trimmed = &line[indent_len..];

        // Form 1: `// @option <NAME>` (flexible whitespace after `//`)
        if let Some(after_slashes) = trimmed.strip_prefix("//") {
            if let Some(rest) = after_slashes.trim_start().strip_prefix("@option") {
                if rest.starts_with(char::is_whitespace) {
                    let opt_name = rest.split_whitespace().next().unwrap_or("");
                    if let Some((def, val)) = lookup.get(&opt_name.to_ascii_uppercase()) {
                        let ty = default_wgsl_type(&def.kind);
                        let lit = format_wgsl_literal(def, val, ty);
                        out.push_str(&format!(
                            "{indent}const OPT_{}: {ty} = {lit};{eol}",
                            def.name.to_ascii_uppercase()
                        ));
                        continue;
                    }
                }
            }
        }

        // Form 2: single-line `const OPT_<NAME>: <ty> = <expr>;` (semicolon must precede any `//` comment)
        if let Some(after_const) = trimmed.strip_prefix("const OPT_") {
            if let Some((raw_name, after_colon)) = after_const.split_once(':') {
                let name = raw_name.trim();
                if let Some((def, val)) = lookup.get(&name.to_ascii_uppercase()) {
                    if let Some((raw_ty, after_eq)) = after_colon.split_once('=') {
                        let ty = raw_ty.trim();
                        if matches!(ty, "f32" | "i32" | "u32" | "bool") {
                            let code_part = after_eq
                                .find("//")
                                .map(|idx| &after_eq[..idx])
                                .unwrap_or(after_eq);
                            if let Some(semi) = code_part.find(';') {
                                let trailing = &after_eq[semi + 1..];
                                let lit = format_wgsl_literal(def, val, ty);
                                out.push_str(&format!(
                                    "{indent}const OPT_{name}: {ty} = {lit};{trailing}{eol}"
                                ));
                                continue;
                            }
                        }
                    }
                }
            }
        }

        out.push_str(raw_line);
    }

    out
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

    #[test]
    fn parses_all_four_option_types_from_properties_and_json() {
        let props = r#"
# Demo WGSL shader pack
id=rc_vibrant
name=RustCraft Vibrant
author=RustCraft Team
version=1.0.0
description=Clean atmospheric shaders
world_shader_file=shaders/world.wgsl
post_shader_file=shaders/post.wgsl
option.BLOOM=toggle:true
option.SHADOW_CASCADES=int:1..4:1:3
option.FOG_DENSITY=float:0.0..2.0:0.25:0.75
option.QUALITY=enum:low,medium,high:medium
label.BLOOM=Enable Bloom
"#;
        let meta = parse_shader_pack_config(props).expect("valid properties");
        assert_eq!(meta.id, "rc_vibrant");
        assert_eq!(meta.options.len(), 4);
        assert_eq!(meta.options[0].label, "Enable Bloom");

        let json = r#"{
            "id": "rc_json",
            "name": "JSON Pack",
            "author": "Dev",
            "version": "2.0",
            "description": "JSON configured",
            "world_shader_file": "world.wgsl",
            "options": [
                {"name": "BLOOM", "type": "toggle", "default": false},
                {"name": "SHADOW_CASCADES", "type": "int", "min": 1, "max": 4, "step": 1, "default": 2},
                {"name": "FOG_DENSITY", "type": "float", "min": 0.0, "max": 2.0, "step": 0.1, "default": 1.0},
                {"name": "QUALITY", "type": "enum", "choices": ["low", "high"], "default": "high"}
            ]
        }"#;
        let meta_j = parse_shader_pack_config(json).expect("valid json");
        assert_eq!(meta_j.id, "rc_json");
        assert_eq!(meta_j.options.len(), 4);
    }

    #[test]
    fn clamps_ranges_guards_nan_and_preprocesses_wgsl_safely() {
        let props = r#"
id=test
option.BLOOM=toggle:true
option.SAMPLES=int:2..16:2:8
option.EXPOSURE=float:0.5..2.5:0.25:1.0
option.TONEMAP=enum:linear,aces,agx:aces
"#;
        let meta = parse_shader_pack_properties(props).unwrap();
        let mut vals = ShaderOptionValues::default();
        vals.set_bool("BLOOM", false);
        vals.set_int("SAMPLES", 999); // clamps to 16
        vals.set_float("EXPOSURE", f32::NAN); // falls back to safe default 1.0
        vals.set_enum("TONEMAP", "agx"); // index 2

        let wgsl = "\
const OPT_BLOOM: bool = true; // user toggle
const OPT_SAMPLES: i32 = 4i;
const OPT_EXPOSURE: f32 = 1.5;
// @option TONEMAP
const UNRELATED: f32 = 3.14;
";
        let out = preprocess_wgsl_options(wgsl, &meta.options, &vals);
        assert!(out.contains("const OPT_BLOOM: bool = false; // user toggle"));
        assert!(out.contains("const OPT_SAMPLES: i32 = 16i;"));
        assert!(out.contains("const OPT_EXPOSURE: f32 = 1.0;"));
        assert!(out.contains("const OPT_TONEMAP: u32 = 2u;"));
        assert!(out.contains("const UNRELATED: f32 = 3.14;"));
    }
}
