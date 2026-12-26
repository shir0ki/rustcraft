//! GLSL -> WGSL stage translator backed by `naga` (`glsl-in` + `wgsl-out`).
//!
//! Safety & honesty policy:
//! - When compiled with `--features glsl-in`, runs `naga::front::glsl::Frontend` ->
//!   `naga::valid::Validator` -> `naga::back::wgsl::write_string` and returns explicit
//!   errors on any parse, validation, or emit failure.
//! - When compiled without `glsl-in` (e.g. offline environments missing `pp-rs`),
//!   **never** fakes a successful translation: `translate_glsl_stage_to_wgsl` returns
//!   `Err(TranslationError::FrontendUnavailable { .. })`, and `preflight_glsl_stage`
//!   reports `TranslationStatus::Degraded` with `wgsl: None` and explicit reasons.

use std::fmt;

/// Shader stage accepted by the GLSL translator.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GlslStage {
    Vertex,
    Fragment,
    Compute,
}

impl GlslStage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Vertex => "vertex",
            Self::Fragment => "fragment",
            Self::Compute => "compute",
        }
    }
}

/// Outcome status of a GLSL stage translation or preflight check.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TranslationStatus {
    Translated,
    Degraded,
}

/// Explicit error returned by GLSL translation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TranslationError {
    EmptySource {
        stage: GlslStage,
    },
    FrontendUnavailable {
        reason: String,
    },
    UnsupportedFeature {
        stage: GlslStage,
        feature: String,
        reason: String,
    },
    ParseError {
        stage: GlslStage,
        message: String,
    },
    ValidationError {
        stage: GlslStage,
        message: String,
    },
    EmitError {
        stage: GlslStage,
        message: String,
    },
}

impl fmt::Display for TranslationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySource { stage } => {
                write!(f, "GLSL {} source is empty", stage.label())
            }
            Self::FrontendUnavailable { reason } => {
                write!(f, "GLSL->WGSL frontend unavailable: {reason}")
            }
            Self::UnsupportedFeature {
                stage,
                feature,
                reason,
            } => write!(
                f,
                "unsupported GLSL feature '{feature}' in {} stage: {reason}",
                stage.label()
            ),
            Self::ParseError { stage, message } => {
                write!(f, "GLSL {} parse error: {message}", stage.label())
            }
            Self::ValidationError { stage, message } => {
                write!(f, "naga {} validation error: {message}", stage.label())
            }
            Self::EmitError { stage, message } => {
                write!(f, "WGSL {} emit error: {message}", stage.label())
            }
        }
    }
}

impl std::error::Error for TranslationError {}

/// Result payload of a GLSL stage translation or preflight scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranslatedStage {
    pub stage: GlslStage,
    pub status: TranslationStatus,
    pub wgsl: Option<String>,
    pub degrade_reasons: Vec<String>,
    pub warnings: Vec<String>,
}

/// Reason emitted when `glsl-in` feature (`pp-rs`) is not compiled in.
pub const GLSL_IN_UNAVAILABLE_REASON: &str =
    "feature 'glsl-in' is disabled (dependency 'pp-rs' is absent from offline cargo cache)";

/// Strip `//` line comments, `/* ... */` block comments, and double-quoted string literals
/// from GLSL source before keyword scanning. Replaces stripped spans with spaces/newlines
/// so adjacent tokens are never accidentally fused.
pub fn strip_glsl_comments_and_strings(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;

    while i < bytes.len() {
        // Line comment: // ... \n
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            out.push(' ');
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment: /* ... */
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            out.push(' ');
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            } else {
                i = bytes.len();
            }
            continue;
        }
        // String literal: "..." (with backslash escapes)
        if bytes[i] == b'"' {
            out.push(' ');
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            continue;
        }

        let ch = source[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn is_glsl_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn contains_glsl_word(haystack: &str, word: &str) -> bool {
    let hb = haystack.as_bytes();
    let wb = word.as_bytes();
    if wb.is_empty() || hb.len() < wb.len() {
        return false;
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(word) {
        let idx = start + rel;
        let end = idx + wb.len();
        let left_ok = idx == 0 || !is_glsl_ident_char(hb[idx - 1]);
        let right_ok = end == hb.len() || !is_glsl_ident_char(hb[end]);
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn contains_layout_qualifier(haystack: &str, qualifier: &str) -> bool {
    let hb = haystack.as_bytes();
    let mut start = 0;
    while let Some(rel) = haystack[start..].find("layout") {
        let idx = start + rel;
        let left_ok = idx == 0 || !is_glsl_ident_char(hb[idx - 1]);
        let after = idx + "layout".len();
        let right_ok = after == hb.len() || !is_glsl_ident_char(hb[after]);
        if left_ok && right_ok {
            let rest = haystack[after..].trim_start();
            if let Some(in_parens) = rest.strip_prefix('(') {
                if let Some(close_idx) = in_parens.find(')') {
                    let body = &in_parens[..close_idx];
                    if contains_glsl_word(body, qualifier) {
                        return true;
                    }
                }
            }
        }
        start = idx + 1;
    }
    false
}

/// Naga validation capability set aligned with the wgpu 24 WebGPU core baseline
/// (excludes non-baseline extensions such as `PUSH_CONSTANT`, `RAY_QUERY`, etc.).
pub fn baseline_validation_capabilities() -> naga::valid::Capabilities {
    naga::valid::Capabilities::empty()
}

/// Detect known external GLSL features that cannot be safely auto-translated to WGSL
/// under RustCraft's fixed wgpu pipeline layout.
///
/// Strips `//` comments, `/* ... */` comments, and string literals and matches
/// identifiers by word boundary to avoid false positives.
pub fn scan_unsupported_glsl_features(source: &str) -> Vec<(String, String)> {
    const WORD_CHECKS: &[(&str, &str, &str)] = &[
        (
            "GL_ARB_bindless_texture",
            "bindless_texture",
            "bindless textures are not supported on wgpu baseline targets",
        ),
        (
            "gl_FragData",
            "legacy_mrt_frag_data",
            "legacy GLSL 120 gl_FragData[] outputs require explicit modern location rewriting",
        ),
        (
            "subroutine",
            "glsl_subroutine",
            "GLSL subroutines have no direct WGSL equivalent",
        ),
        (
            "atomic_uint",
            "atomic_counter_uint",
            "GLSL atomic_uint counters must be lowered to storage buffer atomics",
        ),
        (
            "EmitVertex",
            "geometry_shader",
            "geometry shaders are not supported in WebGPU / wgpu WGSL pipelines",
        ),
    ];

    let sanitized = strip_glsl_comments_and_strings(source);
    let mut hits = Vec::new();
    for (needle, feature, reason) in WORD_CHECKS {
        if contains_glsl_word(&sanitized, needle) {
            hits.push(((*feature).to_owned(), (*reason).to_owned()));
        }
    }
    if contains_layout_qualifier(&sanitized, "triangles") {
        hits.push((
            "geometry_shader".to_owned(),
            "geometry shader primitives are not supported in wgpu WGSL pipelines".to_owned(),
        ));
    }
    hits
}

/// Translate a single GLSL stage to WGSL using `naga` (`glsl-in` + `wgsl-out`).
///
/// Never fakes a pass or swallows errors:
/// - Empty source returns `Err(TranslationError::EmptySource)`.
/// - Unsupported features return `Err(TranslationError::UnsupportedFeature)`.
/// - Missing `glsl-in` feature returns `Err(TranslationError::FrontendUnavailable)`.
pub fn translate_glsl_stage_to_wgsl(
    stage: GlslStage,
    source: &str,
) -> Result<TranslatedStage, TranslationError> {
    if source.trim().is_empty() {
        return Err(TranslationError::EmptySource { stage });
    }

    let unsupported = scan_unsupported_glsl_features(source);
    if let Some((feature, reason)) = unsupported.into_iter().next() {
        log::warn!(
            "[shader-compat] refusing GLSL {} translation due to unsupported feature '{feature}': {reason}",
            stage.label()
        );
        return Err(TranslationError::UnsupportedFeature {
            stage,
            feature,
            reason,
        });
    }

    translate_with_naga(stage, source)
}

/// P1-F4-02: Recursively expand `#include "..."` directives against an in-memory shader archive,
/// enforcing relative-path traversal safety, cycle detection, and a maximum recursion depth.
pub fn expand_glsl_includes(
    entry_path: &str,
    files: &std::collections::BTreeMap<String, Vec<u8>>,
    max_depth: usize,
) -> Result<String, TranslationError> {
    fn normalize_rel(base_dir: &str, target: &str) -> Result<String, String> {
        let raw = if let Some(stripped) = target.strip_prefix('/') {
            stripped.to_owned()
        } else if base_dir.is_empty() {
            target.to_owned()
        } else {
            format!("{base_dir}/{target}")
        };
        let mut parts: Vec<&str> = Vec::new();
        let normalized_raw = raw.replace('\\', "/");
        for seg in normalized_raw.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    if parts.pop().is_none() {
                        return Err(format!("include path escapes archive root: {target}"));
                    }
                }
                other => parts.push(other),
            }
        }
        Ok(parts.join("/"))
    }

    fn expand_rec(
        cur_path: &str,
        files: &std::collections::BTreeMap<String, Vec<u8>>,
        stack: &mut Vec<String>,
        max_depth: usize,
        out: &mut String,
    ) -> Result<(), TranslationError> {
        if stack.len() > max_depth {
            return Err(TranslationError::ParseError {
                stage: GlslStage::Fragment,
                message: format!("GLSL #include max depth ({max_depth}) exceeded at {cur_path}"),
            });
        }
        if stack.iter().any(|p| p == cur_path) {
            return Err(TranslationError::ParseError {
                stage: GlslStage::Fragment,
                message: format!("cyclic GLSL #include detected: {cur_path}"),
            });
        }
        let bytes = files.get(cur_path).ok_or_else(|| TranslationError::ParseError {
            stage: GlslStage::Fragment,
            message: format!("missing GLSL #include file: {cur_path}"),
        })?;
        let text = std::str::from_utf8(bytes).map_err(|e| TranslationError::ParseError {
            stage: GlslStage::Fragment,
            message: format!("invalid UTF-8 in {cur_path}: {e}"),
        })?;
        let base_dir = cur_path.rsplit_once('/').map_or("", |(d, _)| d);
        stack.push(cur_path.to_owned());
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("#include") {
                let rest = rest.trim();
                if let Some(inner) = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
                    let resolved =
                        normalize_rel(base_dir, inner).map_err(|msg| TranslationError::ParseError {
                            stage: GlslStage::Fragment,
                            message: msg,
                        })?;
                    expand_rec(&resolved, files, stack, max_depth, out)?;
                    continue;
                }
            }
            out.push_str(line);
            out.push('\n');
        }
        stack.pop();
        Ok(())
    }

    let mut stack = Vec::new();
    let mut out = String::new();
    let norm_entry = entry_path.trim_start_matches('/').replace('\\', "/");
    expand_rec(&norm_entry, files, &mut stack, max_depth, &mut out)?;
    Ok(out)
}

#[cfg(feature = "glsl-in")]
fn translate_with_naga(
    stage: GlslStage,
    source: &str,
) -> Result<TranslatedStage, TranslationError> {
    let naga_stage = match stage {
        GlslStage::Vertex => naga::ShaderStage::Vertex,
        GlslStage::Fragment => naga::ShaderStage::Fragment,
        GlslStage::Compute => naga::ShaderStage::Compute,
    };
    let mut frontend = naga::front::glsl::Frontend::default();
    let options = naga::front::glsl::Options::from(naga_stage);
    let module = frontend
        .parse(&options, source)
        .map_err(|errs| TranslationError::ParseError {
            stage,
            message: errs
                .errors
                .into_iter()
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
                .join("; "),
        })?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        baseline_validation_capabilities(),
    );
    let info = validator
        .validate(&module)
        .map_err(|e| TranslationError::ValidationError {
            stage,
            message: e.to_string(),
        })?;
    let wgsl =
        naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())
            .map_err(|e| TranslationError::EmitError {
                stage,
                message: e.to_string(),
            })?;
    Ok(TranslatedStage {
        stage,
        status: TranslationStatus::Translated,
        wgsl: Some(wgsl),
        degrade_reasons: Vec::new(),
        warnings: Vec::new(),
    })
}

#[cfg(not(feature = "glsl-in"))]
fn translate_with_naga(
    stage: GlslStage,
    _source: &str,
) -> Result<TranslatedStage, TranslationError> {
    let _validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        baseline_validation_capabilities(),
    );
    let _emit_flags = naga::back::wgsl::WriterFlags::empty();
    log::warn!(
        "[shader-compat] cannot translate GLSL {} stage: {GLSL_IN_UNAVAILABLE_REASON}",
        stage.label()
    );
    Err(TranslationError::FrontendUnavailable {
        reason: GLSL_IN_UNAVAILABLE_REASON.to_owned(),
    })
}

/// Non-fatal preflight helper that always records explicit degradation reasons
/// instead of returning fake WGSL when translation cannot run safely.
pub fn preflight_glsl_stage(stage: GlslStage, source: &str) -> TranslatedStage {
    match translate_glsl_stage_to_wgsl(stage, source) {
        Ok(ok) => ok,
        Err(err) => {
            let reason = err.to_string();
            log::warn!(
                "[shader-compat] GLSL {} stage degraded to fallback: {reason}",
                stage.label()
            );
            TranslatedStage {
                stage,
                status: TranslationStatus::Degraded,
                wgsl: None,
                degrade_reasons: vec![reason],
                warnings: Vec::new(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_source() {
        let err = translate_glsl_stage_to_wgsl(GlslStage::Fragment, "   \n ")
            .expect_err("empty source must fail");
        assert!(matches!(err, TranslationError::EmptySource { .. }));
    }

    #[test]
    fn flags_unsupported_glsl_features() {
        let src = "#version 120\nvoid main() { gl_FragData[0] = vec4(1.0); }\n";
        let err = translate_glsl_stage_to_wgsl(GlslStage::Fragment, src)
            .expect_err("gl_FragData must be rejected");
        assert!(matches!(
            err,
            TranslationError::UnsupportedFeature {
                ref feature,
                ..
            } if feature == "legacy_mrt_frag_data"
        ));
    }

    #[cfg(not(feature = "glsl-in"))]
    #[test]
    fn reports_unavailable_frontend_honestly_without_fake_wgsl() {
        let src = "#version 450\nvoid main() {}\n";
        let err = translate_glsl_stage_to_wgsl(GlslStage::Vertex, src)
            .expect_err("without glsl-in feature, must fail honestly");
        assert!(matches!(err, TranslationError::FrontendUnavailable { .. }));

        let preflight = preflight_glsl_stage(GlslStage::Vertex, src);
        assert_eq!(preflight.status, TranslationStatus::Degraded);
        assert!(preflight.wgsl.is_none());
        assert!(!preflight.degrade_reasons.is_empty());
    }

    #[cfg(feature = "glsl-in")]
    #[test]
    fn translates_valid_glsl450_fragment_to_wgsl() {
        let src = r#"
            #version 450
            layout(location = 0) out vec4 fragColor;
            void main() {
                fragColor = vec4(0.25, 0.5, 0.75, 1.0);
            }
        "#;
        let out = translate_glsl_stage_to_wgsl(GlslStage::Fragment, src)
            .expect("valid GLSL 450 fragment must translate to WGSL");
        assert_eq!(out.status, TranslationStatus::Translated);
        let wgsl = out.wgsl.expect("WGSL output present");
        assert!(wgsl.contains("@fragment"), "expected @fragment in {wgsl}");
    }

    #[test]
    fn ignores_unsupported_keywords_in_comments_strings_and_identifiers() {
        let src = r#"
            #version 450
            // Avoid gl_FragData and GL_ARB_bindless_texture in modern shaders.
            /* Legacy EmitVertex / atomic_uint / layout(triangles) / subroutine notes */
            const char* note = "gl_FragData subroutine atomic_uint";
            float my_subroutine_weight = 1.0;
            float custom_EmitVertex_flag = 0.0;
            void main() {}
        "#;
        let hits = scan_unsupported_glsl_features(src);
        assert!(hits.is_empty(), "expected no false positives, got {hits:?}");
    }

    #[test]
    fn detects_real_layout_triangles_with_whitespace() {
        let src = "#version 450\nlayout ( triangles ) in;\nvoid main() {}\n";
        let hits = scan_unsupported_glsl_features(src);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "geometry_shader");
    }

    #[test]
    fn baseline_capabilities_exclude_non_webgpu_extensions() {
        let caps = baseline_validation_capabilities();
        assert_eq!(caps, naga::valid::Capabilities::empty());
    }
}

#[cfg(test)]
mod p1_f4_02_include_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn expand_glsl_includes_resolves_nested_and_rejects_cycles_and_traversal() {
        let mut files = BTreeMap::new();
        files.insert(
            "shaders/gbuffers_terrain.fsh".to_owned(),
            b"#version 330\n#include \"lib/common.glsl\"\nvoid main() {}\n".to_vec(),
        );
        files.insert(
            "shaders/lib/common.glsl".to_owned(),
            b"const float RC_PI = 3.14159;\n".to_vec(),
        );
        let expanded = expand_glsl_includes("shaders/gbuffers_terrain.fsh", &files, 16)
            .expect("nested include should expand");
        assert!(expanded.contains("RC_PI"));

        // Cycle check
        let mut cyc = BTreeMap::new();
        cyc.insert("a.glsl".to_owned(), b"#include \"b.glsl\"\n".to_vec());
        cyc.insert("b.glsl".to_owned(), b"#include \"a.glsl\"\n".to_vec());
        assert!(expand_glsl_includes("a.glsl", &cyc, 16).is_err());

        // Path traversal check
        let mut trav = BTreeMap::new();
        trav.insert("a.glsl".to_owned(), b"#include \"../../etc/passwd\"\n".to_vec());
        assert!(expand_glsl_includes("a.glsl", &trav, 16).is_err());
    }
}
