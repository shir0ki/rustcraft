//! Shader pack manifest specification & validation (`pack.json` / `shaders.properties`).
//!
//! Performs strict version, pass declaration, relative path, and standard binding slot
//! validation without panicking or silently discarding errors.

use std::collections::BTreeSet;
use std::fmt;

use rc_data::shader_pack_meta::{
    ShaderPackMeta, parse_shader_pack_json, parse_shader_pack_properties,
};

/// Maximum supported major spec version for RustCraft shader pack manifests.
pub const MAX_SUPPORTED_SPEC_MAJOR: u32 = 26;
/// Maximum allowed bind group index in wgpu pipelines used by RustCraft.
pub const MAX_BIND_GROUP_INDEX: u32 = 3;
/// Maximum allowed binding index within a single bind group.
pub const MAX_BINDING_INDEX: u32 = 31;

/// Errors produced when validating or loading a shader pack manifest or archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompatError {
    EmptyManifest,
    InvalidFormat {
        message: String,
    },
    UnsupportedVersion {
        found: String,
        supported: String,
    },
    InvalidPass {
        pass: String,
        reason: String,
    },
    DuplicatePass {
        pass: String,
    },
    InvalidBindingSlot {
        name: String,
        group: u32,
        binding: u32,
        reason: String,
    },
    UnsafePath {
        path: String,
        reason: String,
    },
    SizeLimitExceeded {
        path: String,
        actual: u64,
        limit: u64,
    },
    Io {
        path: String,
        message: String,
    },
    Archive {
        path: String,
        message: String,
    },
    InvalidUtf8 {
        path: String,
        message: String,
    },
}

impl fmt::Display for CompatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyManifest => write!(f, "shader pack manifest is empty"),
            Self::InvalidFormat { message } => write!(f, "invalid shader manifest: {message}"),
            Self::UnsupportedVersion { found, supported } => {
                write!(
                    f,
                    "unsupported shader manifest version '{found}' (supported: {supported})"
                )
            }
            Self::InvalidPass { pass, reason } => {
                write!(f, "invalid shader pass '{pass}': {reason}")
            }
            Self::DuplicatePass { pass } => write!(f, "duplicate shader pass '{pass}'"),
            Self::InvalidBindingSlot {
                name,
                group,
                binding,
                reason,
            } => write!(
                f,
                "invalid binding slot '{name}' (@group({group}) @binding({binding})): {reason}"
            ),
            Self::UnsafePath { path, reason } => {
                write!(f, "unsafe shader pack path '{path}': {reason}")
            }
            Self::SizeLimitExceeded {
                path,
                actual,
                limit,
            } => write!(
                f,
                "shader pack entry '{path}' exceeds size limit ({actual} bytes > {limit} bytes)"
            ),
            Self::Io { path, message } => write!(f, "I/O error on '{path}': {message}"),
            Self::Archive { path, message } => write!(f, "archive error on '{path}': {message}"),
            Self::InvalidUtf8 { path, message } => {
                write!(f, "invalid UTF-8 in '{path}': {message}")
            }
        }
    }
}

impl std::error::Error for CompatError {}

/// Canonical stage visibility for a shader binding slot.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BindingVisibility {
    Vertex,
    Fragment,
    VertexFragment,
    Compute,
}

impl BindingVisibility {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "vs" | "vertex" => Some(Self::Vertex),
            "fs" | "fragment" => Some(Self::Fragment),
            "vs_fs" | "vertex_fragment" | "all" => Some(Self::VertexFragment),
            "cs" | "compute" => Some(Self::Compute),
            _ => None,
        }
    }
}

/// Logical rendering pass category recognized by the compatibility layer.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ShaderPassKind {
    Shadow,
    GbufferTerrain,
    GbufferWater,
    GbufferEntities,
    Deferred,
    Composite,
    Final,
    PostProcess,
    Custom,
}

impl ShaderPassKind {
    pub fn classify(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("shadow") {
            Self::Shadow
        } else if lower == "world" || lower.contains("terrain") || lower.contains("solid") {
            Self::GbufferTerrain
        } else if lower.contains("water") || lower.contains("translucent") {
            Self::GbufferWater
        } else if lower.contains("entit") {
            Self::GbufferEntities
        } else if lower.starts_with("deferred") {
            Self::Deferred
        } else if lower.starts_with("composite") {
            Self::Composite
        } else if lower == "final" {
            Self::Final
        } else if lower.contains("post") || lower.contains("bloom") || lower.contains("gtao") {
            Self::PostProcess
        } else {
            Self::Custom
        }
    }
}

/// Single validated pass declaration from a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderPassDecl {
    pub name: String,
    pub kind: ShaderPassKind,
    pub file: String,
    pub enabled: bool,
}

/// Single validated WGSL / uniform / texture binding slot declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingSlot {
    pub name: String,
    pub group: u32,
    pub binding: u32,
    pub visibility: BindingVisibility,
}

/// RustCraft standard binding slots reserved by the built-in pipeline layout.
pub const STANDARD_BINDING_SLOTS: &[(&str, u32, u32, BindingVisibility)] = &[
    ("globals", 0, 0, BindingVisibility::VertexFragment),
    ("shadow_map", 0, 1, BindingVisibility::Fragment),
    ("shadow_sampler", 0, 2, BindingVisibility::Fragment),
    ("atlas_tex", 0, 3, BindingVisibility::Fragment),
    ("atlas_normal_tex", 0, 15, BindingVisibility::Fragment),
    ("atlas_specular_tex", 0, 16, BindingVisibility::Fragment),
    ("shadow_color_map", 0, 17, BindingVisibility::Fragment),
    ("scene_opaque_color", 0, 18, BindingVisibility::Fragment),
    ("scene_opaque_depth", 0, 19, BindingVisibility::Fragment),
];

/// Fully validated shader pack manifest with parsed metadata, passes, and binding slots.
#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedShaderSpec {
    pub meta: ShaderPackMeta,
    pub spec_version: String,
    pub passes: Vec<ShaderPassDecl>,
    pub bindings: Vec<BindingSlot>,
    pub warnings: Vec<String>,
}

/// Validate a relative path inside a shader pack directory or zip archive.
///
/// Rejects empty paths, null bytes, absolute paths, Windows drive prefixes,
/// and parent-directory traversal segments (`..`).
pub fn validate_relative_path(raw: &str) -> Result<String, CompatError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CompatError::UnsafePath {
            path: raw.to_owned(),
            reason: "empty path".to_owned(),
        });
    }
    if trimmed.contains('\0') {
        return Err(CompatError::UnsafePath {
            path: raw.to_owned(),
            reason: "contains NUL byte".to_owned(),
        });
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(CompatError::UnsafePath {
            path: raw.to_owned(),
            reason: "absolute paths are forbidden".to_owned(),
        });
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(CompatError::UnsafePath {
            path: raw.to_owned(),
            reason: "drive-prefixed paths are forbidden".to_owned(),
        });
    }

    let mut clean_parts = Vec::new();
    for part in trimmed.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(CompatError::UnsafePath {
                path: raw.to_owned(),
                reason: "parent directory traversal ('..') is forbidden".to_owned(),
            });
        }
        clean_parts.push(part);
    }

    if clean_parts.is_empty() {
        return Err(CompatError::UnsafePath {
            path: raw.to_owned(),
            reason: "path resolves to empty".to_owned(),
        });
    }

    Ok(clean_parts.join("/"))
}

fn is_valid_ident(name: &str) -> bool {
    !name.is_empty()
        && !name.as_bytes()[0].is_ascii_digit()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Validate a semantic or numeric shader pack version string.
pub fn validate_spec_version(version: &str) -> Result<String, CompatError> {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return Ok("1.0".to_owned());
    }
    let segments: Vec<&str> = trimmed.split('.').collect();
    if segments.is_empty() || segments.len() > 4 {
        return Err(CompatError::UnsupportedVersion {
            found: trimmed.to_owned(),
            supported: format!("1.0..={MAX_SUPPORTED_SPEC_MAJOR}.x"),
        });
    }
    let first = segments[0]
        .parse::<u32>()
        .map_err(|_| CompatError::UnsupportedVersion {
            found: trimmed.to_owned(),
            supported: format!("numeric major version 0..={MAX_SUPPORTED_SPEC_MAJOR}"),
        })?;
    if first > MAX_SUPPORTED_SPEC_MAJOR {
        return Err(CompatError::UnsupportedVersion {
            found: trimmed.to_owned(),
            supported: format!("0..={MAX_SUPPORTED_SPEC_MAJOR}.x"),
        });
    }
    for seg in &segments[1..] {
        let numeric = seg.split(['-', '+']).next().unwrap_or("").parse::<u32>();
        if numeric.is_err() {
            return Err(CompatError::UnsupportedVersion {
                found: trimmed.to_owned(),
                supported: format!(
                    "numeric dot-separated version 0..={MAX_SUPPORTED_SPEC_MAJOR}.x"
                ),
            });
        }
    }
    Ok(trimmed.to_owned())
}

fn validate_binding_slot(
    slot: &BindingSlot,
    used_pairs: &mut BTreeSet<(u32, u32)>,
    warnings: &mut Vec<String>,
) -> Result<(), CompatError> {
    if !is_valid_ident(&slot.name) {
        return Err(CompatError::InvalidBindingSlot {
            name: slot.name.clone(),
            group: slot.group,
            binding: slot.binding,
            reason: "invalid binding identifier".to_owned(),
        });
    }
    if slot.group > MAX_BIND_GROUP_INDEX {
        return Err(CompatError::InvalidBindingSlot {
            name: slot.name.clone(),
            group: slot.group,
            binding: slot.binding,
            reason: format!("group index exceeds maximum ({MAX_BIND_GROUP_INDEX})"),
        });
    }
    if slot.binding > MAX_BINDING_INDEX {
        return Err(CompatError::InvalidBindingSlot {
            name: slot.name.clone(),
            group: slot.group,
            binding: slot.binding,
            reason: format!("binding index exceeds maximum ({MAX_BINDING_INDEX})"),
        });
    }
    if !used_pairs.insert((slot.group, slot.binding)) {
        return Err(CompatError::InvalidBindingSlot {
            name: slot.name.clone(),
            group: slot.group,
            binding: slot.binding,
            reason: "duplicate (@group, @binding) slot".to_owned(),
        });
    }

    if let Some((std_name, _, _, _)) = STANDARD_BINDING_SLOTS
        .iter()
        .find(|(_, g, b, _)| *g == slot.group && *b == slot.binding)
    {
        if !slot.name.eq_ignore_ascii_case(std_name) {
            warnings.push(format!(
                "binding '{}' reuses standard slot @group({}) @binding({}) normally reserved for '{}'",
                slot.name, slot.group, slot.binding, std_name
            ));
        }
    }

    Ok(())
}

fn register_pass(
    name: String,
    file: String,
    enabled: bool,
    seen_passes: &mut BTreeSet<String>,
    passes: &mut Vec<ShaderPassDecl>,
) -> Result<(), CompatError> {
    if !is_valid_ident(&name) {
        return Err(CompatError::InvalidPass {
            pass: name,
            reason: "invalid pass identifier".to_owned(),
        });
    }
    let normalized_file = validate_relative_path(&file).map_err(|e| CompatError::InvalidPass {
        pass: name.clone(),
        reason: e.to_string(),
    })?;
    let key = name.to_ascii_lowercase();
    if !seen_passes.insert(key) {
        return Err(CompatError::DuplicatePass { pass: name });
    }
    let kind = ShaderPassKind::classify(&name);
    passes.push(ShaderPassDecl {
        name,
        kind,
        file: normalized_file,
        enabled,
    });
    Ok(())
}

/// Auto-detect and validate either JSON (`pack.json`) or `shaders.properties`.
pub fn validate_shader_manifest(text: &str) -> Result<ValidatedShaderSpec, CompatError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(CompatError::EmptyManifest);
    }
    if trimmed.starts_with('{') {
        validate_pack_json(trimmed)
    } else {
        validate_shaders_properties(trimmed)
    }
}

/// Validate a JSON `pack.json` manifest (base metadata + optional `spec_version`, `passes`, `bindings`).
pub fn validate_pack_json(json: &str) -> Result<ValidatedShaderSpec, CompatError> {
    if json.trim().is_empty() {
        return Err(CompatError::EmptyManifest);
    }
    let meta =
        parse_shader_pack_json(json).map_err(|message| CompatError::InvalidFormat { message })?;

    let mut warnings = Vec::new();
    let spec_version = validate_spec_version(&meta.version)?;
    let mut passes = Vec::new();
    let mut seen_passes = BTreeSet::new();
    let mut bindings = Vec::new();
    let mut used_slots = BTreeSet::new();

    if let Some(ref world_file) = meta.world_shader_file {
        register_pass(
            "world".to_owned(),
            world_file.clone(),
            true,
            &mut seen_passes,
            &mut passes,
        )?;
    }
    if let Some(ref post_file) = meta.post_shader_file {
        register_pass(
            "post".to_owned(),
            post_file.clone(),
            true,
            &mut seen_passes,
            &mut passes,
        )?;
    }

    // Validate optional standard binding declarations embedded as flat string fields or warnings.
    if json.contains("\"bindings\"") && !meta.options.iter().any(|o| o.name == "bindings") {
        // Explicit lightweight JSON scanner for `passes`/`bindings` arrays without pulling serde_json.
        if let Some(extra_bindings) = extract_json_string_array_field(json, "bindings")? {
            for spec_str in extra_bindings {
                let slot = parse_binding_spec("json_binding", &spec_str)?;
                validate_binding_slot(&slot, &mut used_slots, &mut warnings)?;
                bindings.push(slot);
            }
        }
    }

    if json.contains("\"passes\"") {
        if let Some(extra_passes) = extract_json_string_array_field(json, "passes")? {
            for entry in extra_passes {
                let (name, file) =
                    entry
                        .split_once('=')
                        .ok_or_else(|| CompatError::InvalidPass {
                            pass: entry.clone(),
                            reason: "expected '<name>=<relative_path>'".to_owned(),
                        })?;
                register_pass(
                    name.trim().to_owned(),
                    file.trim().to_owned(),
                    true,
                    &mut seen_passes,
                    &mut passes,
                )?;
            }
        }
    }

    if meta.version.trim().is_empty() {
        warnings.push("manifest omits 'version'; defaulted spec_version to 1.0".to_owned());
    }

    Ok(ValidatedShaderSpec {
        meta,
        spec_version,
        passes,
        bindings,
        warnings,
    })
}

/// Validate a `shaders.properties` manifest, checking version, `pass.*`, and `binding.*` entries.
pub fn validate_shaders_properties(text: &str) -> Result<ValidatedShaderSpec, CompatError> {
    if text.trim().is_empty() {
        return Err(CompatError::EmptyManifest);
    }
    let meta = parse_shader_pack_properties(text)
        .map_err(|message| CompatError::InvalidFormat { message })?;

    let mut warnings = Vec::new();
    let spec_version = validate_spec_version(&meta.version)?;
    let mut passes = Vec::new();
    let mut seen_passes = BTreeSet::new();
    let mut bindings = Vec::new();
    let mut used_slots = BTreeSet::new();

    if let Some(ref world_file) = meta.world_shader_file {
        register_pass(
            "world".to_owned(),
            world_file.clone(),
            true,
            &mut seen_passes,
            &mut passes,
        )?;
    }
    if let Some(ref post_file) = meta.post_shader_file {
        register_pass(
            "post".to_owned(),
            post_file.clone(),
            true,
            &mut seen_passes,
            &mut passes,
        )?;
    }

    for (line_no, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Some((raw_k, raw_v)) = line.split_once('=') else {
            return Err(CompatError::InvalidFormat {
                message: format!("line {}: expected 'key=value'", line_no + 1),
            });
        };
        let key = raw_k.trim();
        let val = raw_v.trim();
        if let Some(pass_name) = key.strip_prefix("pass.") {
            register_pass(
                pass_name.trim().to_owned(),
                val.to_owned(),
                true,
                &mut seen_passes,
                &mut passes,
            )?;
        } else if let Some(bind_name) = key.strip_prefix("binding.") {
            let slot = parse_binding_spec(bind_name.trim(), val)?;
            validate_binding_slot(&slot, &mut used_slots, &mut warnings)?;
            bindings.push(slot);
        }
    }

    if meta.version.trim().is_empty() {
        warnings
            .push("shaders.properties omits 'version'; defaulted spec_version to 1.0".to_owned());
    }

    Ok(ValidatedShaderSpec {
        meta,
        spec_version,
        passes,
        bindings,
        warnings,
    })
}

fn parse_binding_spec(default_name: &str, raw: &str) -> Result<BindingSlot, CompatError> {
    let parts: Vec<&str> = raw.split(':').map(str::trim).collect();
    let (name, g_str, b_str, vis_str) = match parts.as_slice() {
        [g, b] => (default_name, *g, *b, "vs_fs"),
        [g, b, v] => (default_name, *g, *b, *v),
        [n, g, b, v] => (*n, *g, *b, *v),
        _ => {
            return Err(CompatError::InvalidBindingSlot {
                name: default_name.to_owned(),
                group: 0,
                binding: 0,
                reason: format!("expected 'group:binding[:visibility]', got '{raw}'"),
            });
        }
    };
    let group = g_str
        .parse::<u32>()
        .map_err(|_| CompatError::InvalidBindingSlot {
            name: name.to_owned(),
            group: 0,
            binding: 0,
            reason: format!("invalid group number '{g_str}'"),
        })?;
    let binding = b_str
        .parse::<u32>()
        .map_err(|_| CompatError::InvalidBindingSlot {
            name: name.to_owned(),
            group,
            binding: 0,
            reason: format!("invalid binding number '{b_str}'"),
        })?;
    let visibility =
        BindingVisibility::parse(vis_str).ok_or_else(|| CompatError::InvalidBindingSlot {
            name: name.to_owned(),
            group,
            binding,
            reason: format!("unknown visibility '{vis_str}'"),
        })?;
    Ok(BindingSlot {
        name: name.to_owned(),
        group,
        binding,
        visibility,
    })
}

/// Extract a top-level string array field (e.g. `"passes": ["shadow=shadow.wgsl"]`) from JSON.
fn extract_json_string_array_field(
    json: &str,
    field: &str,
) -> Result<Option<Vec<String>>, CompatError> {
    let needle = format!("\"{field}\"");
    let Some(idx) = json.find(&needle) else {
        return Ok(None);
    };
    let after = &json[idx + needle.len()..];
    let after = after.trim_start();
    let Some(after_colon) = after.strip_prefix(':') else {
        return Err(CompatError::InvalidFormat {
            message: format!("expected ':' after field '{field}'"),
        });
    };
    let after_colon = after_colon.trim_start();
    let Some(arr_body) = after_colon.strip_prefix('[') else {
        return Ok(None);
    };
    let Some(end_idx) = arr_body.find(']') else {
        return Err(CompatError::InvalidFormat {
            message: format!("unterminated array for field '{field}'"),
        });
    };
    let inner = arr_body[..end_idx].trim();
    if inner.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let mut items = Vec::new();
    for raw_item in inner.split(',') {
        let item = raw_item.trim();
        let unquoted = item
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .ok_or_else(|| CompatError::InvalidFormat {
                message: format!("field '{field}' elements must be strings"),
            })?;
        items.push(unquoted.to_owned());
    }
    Ok(Some(items))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_properties_passes_and_bindings() {
        let src = r#"
            id = sample_pack
            name = Sample Pack
            version = 1.2
            world_shader_file = shaders/world.wgsl
            pass.shadow = shaders/shadow.wgsl
            binding.custom_lut = 2:5:fs
        "#;
        let spec = validate_shaders_properties(src).expect("valid manifest");
        assert_eq!(spec.spec_version, "1.2");
        assert_eq!(spec.passes.len(), 2);
        assert_eq!(spec.bindings.len(), 1);
        assert_eq!(spec.bindings[0].group, 2);
        assert_eq!(spec.bindings[0].binding, 5);
    }

    #[test]
    fn rejects_traversal_and_duplicate_slots() {
        let bad_pass = "id=x\npass.evil = ../secret.wgsl\n";
        assert!(matches!(
            validate_shaders_properties(bad_pass),
            Err(CompatError::InvalidPass { .. })
        ));

        let dup_slot = "id=x\nbinding.a=2:5:fs\nbinding.b=2:5:fs\n";
        assert!(matches!(
            validate_shaders_properties(dup_slot),
            Err(CompatError::InvalidBindingSlot { .. })
        ));
    }

    #[test]
    fn rejects_unsupported_major_version() {
        let bad_ver = r#"{"id":"x","name":"X","version":"99.0"}"#;
        assert!(matches!(
            validate_pack_json(bad_ver),
            Err(CompatError::UnsupportedVersion { .. })
        ));
    }
}
