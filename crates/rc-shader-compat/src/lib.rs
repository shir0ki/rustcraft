//! Shader pack compatibility layer (`rc-shader-compat`).
//!
//! Decouples manifest validation (`spec`), read-only archive loading (`archive`),
//! and compatibility reporting traits from `rc-app`. Re-exports `rc-data`'s
//! `shader_pack_meta` types to prevent circular dependencies.

pub mod archive;
pub mod bridge;
pub mod cache;
pub mod graph;
pub mod properties;
pub mod spec;
pub mod translator;

pub use rc_data::shader_pack_meta::{
    ShaderOptionDef, ShaderOptionKind, ShaderOptionValue, ShaderOptionValues, ShaderPackMeta,
    parse_shader_pack_config, parse_shader_pack_json, parse_shader_pack_properties,
    preprocess_wgsl_options,
};

pub use archive::{
    ArchiveLimits, DEFAULT_MAX_FILE_BYTES, DEFAULT_MAX_FILES, DEFAULT_MAX_TOTAL_BYTES,
    LoadedShaderArchive, discover_shader_archives, load_archive_from_dir, load_archive_from_zip,
};
pub use bridge::{
    BridgeAuditSummary, BridgeCategory, BridgeSupportStatus, RUSTCRAFT_STANDARD_BINDING_SLOTS,
    TEXTURE_BRIDGE_TABLE, TextureBridgeEntry, UNIFORM_BRIDGE_TABLE, UniformBridgeEntry,
    audit_bridge_references, lookup_texture, lookup_uniform, validate_bridge_binding_layout,
};
pub use cache::{CacheKey, DEFAULT_MAX_CACHE_ENTRY_BYTES, TranslationCache};
pub use graph::{
    HardwareLimits, PassNode, PassStageKind, ValidatedPassGraph, default_rustcraft_pass_graph,
    validate_pass_graph,
};
pub use properties::{PropMacroDef, PropOption, PropOptionControl, ScreenEntry, ShaderProperties};
pub use spec::{
    BindingSlot, BindingVisibility, CompatError, STANDARD_BINDING_SLOTS, ShaderPassDecl,
    ShaderPassKind, ValidatedShaderSpec, validate_pack_json, validate_relative_path,
    validate_shader_manifest, validate_shaders_properties, validate_spec_version,
};
pub use translator::{
    GLSL_IN_UNAVAILABLE_REASON, GlslStage, TranslatedStage, TranslationError, TranslationStatus,
    expand_glsl_includes, preflight_glsl_stage, scan_unsupported_glsl_features,
    translate_glsl_stage_to_wgsl,
};

/// Classification of a shader pack source format.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ShaderPackKind {
    /// Built-in WGSL preset shipped with RustCraft.
    Builtin,
    /// External native WGSL pack (`*.wgsl` + `pack.json` / `shaders.properties`).
    WgslNative,
    /// External GLSL shader pack (`*.vsh` / `*.fsh` / `*.glsl`).
    GlslExternal,
}

/// Overall compatibility outcome produced after inspecting a shader pack.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ShaderCompatStatus {
    Compatible,
    Degraded,
    Unsupported,
}

/// Diagnostic severity for compatibility report entries.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum IssueSeverity {
    Info,
    Warning,
    Error,
}

/// Single diagnostic issue emitted while validating or translating a shader pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderCompatIssue {
    pub severity: IssueSeverity,
    pub code: String,
    pub message: String,
    pub source_file: Option<String>,
}

/// Structured compatibility report for a built-in or external shader pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderCompatReport {
    pub pack_id: String,
    pub pack_name: String,
    pub kind: ShaderPackKind,
    pub status: ShaderCompatStatus,
    pub spec_version: Option<String>,
    pub passes_detected: usize,
    pub issues: Vec<ShaderCompatIssue>,
    pub degraded_features: Vec<String>,
}

impl ShaderCompatReport {
    pub fn is_usable(&self) -> bool {
        !matches!(self.status, ShaderCompatStatus::Unsupported)
    }

    pub fn error_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == IssueSeverity::Error)
            .count()
    }

    pub fn warning_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == IssueSeverity::Warning)
            .count()
    }

    /// Build a baseline report from a loaded read-only archive.
    pub fn from_archive(archive: &LoadedShaderArchive) -> Self {
        let mut issues = Vec::new();
        for w in &archive.warnings {
            issues.push(ShaderCompatIssue {
                severity: IssueSeverity::Warning,
                code: "MANIFEST_WARN".to_owned(),
                message: w.clone(),
                source_file: None,
            });
        }
        let (pack_name, spec_version, passes_detected) = match &archive.spec {
            Some(s) => {
                let name = if s.meta.name.trim().is_empty() {
                    archive.id.clone()
                } else {
                    s.meta.name.clone()
                };
                (name, Some(s.spec_version.clone()), s.passes.len())
            }
            None => (archive.id.clone(), None, 0),
        };
        let mut degraded_features = Vec::new();
        let status = match archive.kind {
            ShaderPackKind::GlslExternal => {
                degraded_features.push("glsl_translation_pending".to_owned());
                issues.push(ShaderCompatIssue {
                    severity: IssueSeverity::Warning,
                    code: "GLSL_UNTRANSLATED".to_owned(),
                    message: "external GLSL pack requires translation/preflight before activation"
                        .to_owned(),
                    source_file: None,
                });
                ShaderCompatStatus::Degraded
            }
            ShaderPackKind::Builtin | ShaderPackKind::WgslNative => {
                if issues.is_empty() {
                    ShaderCompatStatus::Compatible
                } else {
                    ShaderCompatStatus::Degraded
                }
            }
        };

        Self {
            pack_id: archive.id.clone(),
            pack_name,
            kind: archive.kind,
            status,
            spec_version,
            passes_detected,
            issues,
            degraded_features,
        }
    }
}

/// Extension point implemented by WGSL native or GLSL compatibility backends.
pub trait ShaderCompatProvider: Send + Sync {
    /// Source format handled by this provider.
    fn kind(&self) -> ShaderPackKind;

    /// Return whether this provider can inspect the given archive.
    fn supports(&self, archive: &LoadedShaderArchive) -> bool {
        archive.kind == self.kind()
    }

    /// Inspect an archive and return a structured compatibility report.
    fn inspect(&self, archive: &LoadedShaderArchive) -> Result<ShaderCompatReport, CompatError>;
}
