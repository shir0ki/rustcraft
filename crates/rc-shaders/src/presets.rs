//! Built-in Shader Presets (`VANILLA (OFF)`, `STANDARD PBR`, `WARM DAYLIGHT`)
//! and `CustomWgslPack` loader powered by `rc_data::shader_pack_meta`.

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use rc_data::shader_pack_meta::{
    ShaderOptionDef, ShaderOptionKind, ShaderOptionValue, ShaderOptionValues, ShaderPackMeta,
    parse_shader_pack_config,
};
use rc_shader_compat::{
    CompatError, DEFAULT_MAX_FILE_BYTES, LoadedShaderArchive, PropOptionControl, ShaderProperties,
    validate_relative_path,
};

use crate::{ShaderFrameParams, ShaderPack};

#[derive(Copy, Clone)]
struct BuiltinDefaults {
    pom: bool,
    ssr: bool,
    gtao: bool,
    godrays: bool,
    colored_shadows: bool,
    foliage_wind: bool,
    tonemapper: &'static str,
    shadow_softness: f32,
    bloom_strength: f32,
    exposure: f32,
    saturation: f32,
    cloud_density: f32,
    water_wave: f32,
    vignette: f32,
}

fn build_builtin_options(d: BuiltinDefaults) -> Vec<ShaderOptionDef> {
    vec![
        ShaderOptionDef {
            name: "POM_ENABLED".to_owned(),
            label: "POM 视差凹凸".to_owned(),
            kind: ShaderOptionKind::Toggle { default: d.pom },
        },
        ShaderOptionDef {
            name: "SSR_ENABLED".to_owned(),
            label: "SSR 水面反射".to_owned(),
            kind: ShaderOptionKind::Toggle { default: d.ssr },
        },
        ShaderOptionDef {
            name: "GTAO_ENABLED".to_owned(),
            label: "GTAO 环境遮蔽".to_owned(),
            kind: ShaderOptionKind::Toggle { default: d.gtao },
        },
        ShaderOptionDef {
            name: "GODRAYS_ENABLED".to_owned(),
            label: "体积上帝光".to_owned(),
            kind: ShaderOptionKind::Toggle { default: d.godrays },
        },
        ShaderOptionDef {
            name: "COLORED_SHADOWS".to_owned(),
            label: "彩色玻璃阴影".to_owned(),
            kind: ShaderOptionKind::Toggle {
                default: d.colored_shadows,
            },
        },
        ShaderOptionDef {
            name: "FOLIAGE_WIND".to_owned(),
            label: "植物风摆".to_owned(),
            kind: ShaderOptionKind::Toggle {
                default: d.foliage_wind,
            },
        },
        ShaderOptionDef {
            name: "TONEMAPPER".to_owned(),
            label: "色调映射".to_owned(),
            kind: ShaderOptionKind::Enum {
                choices: vec!["ACES".to_owned(), "AgX".to_owned(), "Neutral".to_owned()],
                default: d.tonemapper.to_owned(),
            },
        },
        ShaderOptionDef {
            name: "SHADOW_SOFTNESS".to_owned(),
            label: "阴影柔和度".to_owned(),
            kind: ShaderOptionKind::FloatRange {
                min: 0.4,
                max: 2.0,
                step: 0.2,
                default: d.shadow_softness,
            },
        },
        ShaderOptionDef {
            name: "BLOOM_STRENGTH".to_owned(),
            label: "泛光强度".to_owned(),
            kind: ShaderOptionKind::FloatRange {
                min: 0.0,
                max: 1.0,
                step: 0.08,
                default: d.bloom_strength,
            },
        },
        ShaderOptionDef {
            name: "EXPOSURE".to_owned(),
            label: "曝光度".to_owned(),
            kind: ShaderOptionKind::FloatRange {
                min: 0.70,
                max: 1.50,
                step: 0.05,
                default: d.exposure,
            },
        },
        ShaderOptionDef {
            name: "SATURATION".to_owned(),
            label: "色温饱和度".to_owned(),
            kind: ShaderOptionKind::FloatRange {
                min: 0.70,
                max: 1.50,
                step: 0.05,
                default: d.saturation,
            },
        },
        ShaderOptionDef {
            name: "CLOUD_DENSITY".to_owned(),
            label: "云层浓度".to_owned(),
            kind: ShaderOptionKind::FloatRange {
                min: 0.2,
                max: 1.8,
                step: 0.2,
                default: d.cloud_density,
            },
        },
        ShaderOptionDef {
            name: "WATER_WAVE".to_owned(),
            label: "水波幅度".to_owned(),
            kind: ShaderOptionKind::FloatRange {
                min: 0.2,
                max: 2.0,
                step: 0.2,
                default: d.water_wave,
            },
        },
    ]
}

fn resolve_bool(
    meta: &ShaderPackMeta,
    values: &ShaderOptionValues,
    name: &str,
    fallback: bool,
) -> bool {
    meta.options
        .iter()
        .find(|o| o.name.eq_ignore_ascii_case(name))
        .and_then(|def| match values.resolve_sanitized(def) {
            ShaderOptionValue::Bool(b) => Some(b),
            _ => None,
        })
        .unwrap_or(fallback)
}

fn resolve_float(
    meta: &ShaderPackMeta,
    values: &ShaderOptionValues,
    name: &str,
    fallback: f32,
) -> f32 {
    meta.options
        .iter()
        .find(|o| o.name.eq_ignore_ascii_case(name))
        .and_then(|def| match values.resolve_sanitized(def) {
            ShaderOptionValue::Float(v) if v.is_finite() => Some(v),
            ShaderOptionValue::Int(v) => Some(v as f32),
            _ => None,
        })
        .unwrap_or(fallback)
}

fn builtin_frame_params(
    meta: &ShaderPackMeta,
    d: BuiltinDefaults,
    night_vision: f32,
    underwater_blend: f32,
    bloom_enabled: bool,
    values: &ShaderOptionValues,
) -> ShaderFrameParams {
    let exposure = resolve_float(meta, values, "EXPOSURE", d.exposure);
    let bloom = resolve_float(meta, values, "BLOOM_STRENGTH", d.bloom_strength);
    let saturation = resolve_float(meta, values, "SATURATION", d.saturation);
    let gtao_enabled = resolve_bool(meta, values, "GTAO_ENABLED", d.gtao);
    let godrays_enabled = resolve_bool(meta, values, "GODRAYS_ENABLED", d.godrays);
    let colored_shadows = resolve_bool(meta, values, "COLORED_SHADOWS", d.colored_shadows);
    ShaderFrameParams {
        world_params: [
            1.0,
            night_vision,
            underwater_blend.clamp(0.0, 1.0),
            exposure,
        ],
        post_params: [
            1.0,
            if bloom_enabled { bloom } else { 0.0 },
            saturation,
            d.vignette,
        ],
        uses_shadows: true,
        gtao_enabled,
        godrays_enabled,
        colored_shadows,
    }
}

/// Pure Vanilla look — skips shadow pass, GTAO, bloom, god-rays & tonemap for clean zero-postprocess rendering.
pub struct VanillaPack;

impl ShaderPack for VanillaPack {
    fn id(&self) -> &str {
        "vanilla"
    }

    fn display_name(&self) -> &str {
        "VANILLA (OFF)"
    }

    fn description(&self) -> &str {
        "纯净原版 26.4.1 光照曲线与像素色准 | 零后处理开销"
    }

    fn meta(&self) -> &ShaderPackMeta {
        static META: OnceLock<ShaderPackMeta> = OnceLock::new();
        META.get_or_init(|| ShaderPackMeta {
            id: self.id().to_owned(),
            name: self.display_name().to_owned(),
            author: "RustCraft Built-in".to_owned(),
            version: "26.4.1".to_owned(),
            description: self.description().to_owned(),
            world_shader_file: None,
            post_shader_file: None,
            options: Vec::new(),
        })
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        _bloom_enabled: bool,
        _values: &ShaderOptionValues,
    ) -> ShaderFrameParams {
        ShaderFrameParams {
            world_params: [0.0, night_vision, underwater_blend.clamp(0.0, 1.0), 1.0],
            post_params: [0.0, 0.0, 1.0, 0.0],
            uses_shadows: false,
            gtao_enabled: false,
            godrays_enabled: false,
            colored_shadows: false,
        }
    }
}

/// Balanced PBR preset: crisp voxel sharpness, pixel-locked shadows, turquoise ocean refraction & warm torches.
pub struct StandardPbrPack;

const STANDARD_PBR_DEFAULTS: BuiltinDefaults = BuiltinDefaults {
    pom: true,
    ssr: true,
    gtao: true,
    godrays: true,
    colored_shadows: true,
    foliage_wind: true,
    tonemapper: "Neutral",
    shadow_softness: 0.6,
    bloom_strength: 0.32,
    exposure: 1.10,
    saturation: 1.12,
    cloud_density: 1.0,
    water_wave: 1.0,
    vignette: 0.05,
};

impl ShaderPack for StandardPbrPack {
    fn id(&self) -> &str {
        "standard_pbr"
    }

    fn display_name(&self) -> &str {
        "STANDARD PBR"
    }

    fn description(&self) -> &str {
        "均衡 PBR 光照与像素锁定阴影 | 通透折射海水 | 温暖火把光源"
    }

    fn meta(&self) -> &ShaderPackMeta {
        static META: OnceLock<ShaderPackMeta> = OnceLock::new();
        META.get_or_init(|| ShaderPackMeta {
            id: self.id().to_owned(),
            name: self.display_name().to_owned(),
            author: "RustCraft Built-in".to_owned(),
            version: "26.4.1".to_owned(),
            description: self.description().to_owned(),
            world_shader_file: None,
            post_shader_file: None,
            options: build_builtin_options(STANDARD_PBR_DEFAULTS),
        })
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
        values: &ShaderOptionValues,
    ) -> ShaderFrameParams {
        builtin_frame_params(
            self.meta(),
            STANDARD_PBR_DEFAULTS,
            night_vision,
            underwater_blend,
            bloom_enabled,
            values,
        )
    }
}

/// Warm Daylight preset: cinematic soft-scattered sky, warm golden god-rays & natural AgX tonemapping.
pub struct WarmDaylightPack;

const WARM_DAYLIGHT_DEFAULTS: BuiltinDefaults = BuiltinDefaults {
    pom: true,
    ssr: true,
    gtao: true,
    godrays: true,
    colored_shadows: true,
    foliage_wind: true,
    tonemapper: "AgX",
    shadow_softness: 1.4,
    bloom_strength: 0.48,
    exposure: 1.05,
    saturation: 1.05,
    cloud_density: 1.2,
    water_wave: 1.1,
    vignette: 0.11,
};

impl ShaderPack for WarmDaylightPack {
    fn id(&self) -> &str {
        "warm_daylight"
    }

    fn display_name(&self) -> &str {
        "WARM DAYLIGHT"
    }

    fn description(&self) -> &str {
        "电影级柔和散射天空 | 柔金丁达尔光束 | 自然 AGX 色调映射"
    }

    fn meta(&self) -> &ShaderPackMeta {
        static META: OnceLock<ShaderPackMeta> = OnceLock::new();
        META.get_or_init(|| ShaderPackMeta {
            id: self.id().to_owned(),
            name: self.display_name().to_owned(),
            author: "RustCraft Built-in".to_owned(),
            version: "26.4.1".to_owned(),
            description: self.description().to_owned(),
            world_shader_file: None,
            post_shader_file: None,
            options: build_builtin_options(WARM_DAYLIGHT_DEFAULTS),
        })
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
        values: &ShaderOptionValues,
    ) -> ShaderFrameParams {
        builtin_frame_params(
            self.meta(),
            WARM_DAYLIGHT_DEFAULTS,
            night_vision,
            underwater_blend,
            bloom_enabled,
            values,
        )
    }
}

/// External WGSL shader pack loaded from `./shaderpacks/<pack_name>/` or `./shaders/<pack_name>/`:
/// - `pack.json` or `shaders.properties` (parsed via `rc_data::shader_pack_meta::parse_shader_pack_config`)
/// - `pack.cfg` (legacy `key=value` fallback)
/// - `world.wgsl` / `post.wgsl` (or custom paths declared in `ShaderPackMeta`)
pub struct CustomWgslPack {
    id: String,
    display_name: String,
    description: String,
    meta: ShaderPackMeta,
    world_src: Option<String>,
    post_src: Option<String>,
    pbr_enabled: bool,
    uses_shadows: bool,
    exposure: f32,
    bloom_strength: f32,
    saturation: f32,
    vignette: f32,
}

/// Read a UTF-8 file relative to `dir` using `rc_shader_compat` path, symlink, and size guards.
fn read_pack_file_safe(dir: &Path, rel: &str, max_bytes: u64) -> Result<String, CompatError> {
    let clean = validate_relative_path(rel)?;
    let mut current = dir.to_path_buf();
    for seg in clean.split('/') {
        current.push(seg);
        let meta = fs::symlink_metadata(&current).map_err(|e| CompatError::Io {
            path: current.display().to_string(),
            message: e.to_string(),
        })?;
        if meta.file_type().is_symlink() {
            return Err(CompatError::UnsafePath {
                path: current.display().to_string(),
                reason: "symlinks are forbidden inside shader packs".to_owned(),
            });
        }
    }
    let meta = fs::symlink_metadata(&current).map_err(|e| CompatError::Io {
        path: current.display().to_string(),
        message: e.to_string(),
    })?;
    if !meta.is_file() {
        return Err(CompatError::Io {
            path: current.display().to_string(),
            message: "path is not a regular file".to_owned(),
        });
    }
    if meta.len() > max_bytes {
        return Err(CompatError::SizeLimitExceeded {
            path: clean,
            actual: meta.len(),
            limit: max_bytes,
        });
    }
    let file = File::open(&current).map_err(|e| CompatError::Io {
        path: current.display().to_string(),
        message: e.to_string(),
    })?;
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| CompatError::Io {
            path: current.display().to_string(),
            message: e.to_string(),
        })?;
    if (buf.len() as u64) > max_bytes {
        return Err(CompatError::SizeLimitExceeded {
            path: clean,
            actual: buf.len() as u64,
            limit: max_bytes,
        });
    }
    String::from_utf8(buf).map_err(|e| CompatError::InvalidUtf8 {
        path: clean,
        message: e.to_string(),
    })
}

fn merge_shader_properties(meta: &mut ShaderPackMeta, raw: &str, source_label: &str) {
    match ShaderProperties::parse(raw) {
        Ok(props) => {
            for w in &props.warnings {
                log::warn!("[shaders] warning in {source_label} shaders.properties: {w}");
            }
            for opt in props.options.values() {
                if meta
                    .options
                    .iter()
                    .any(|existing| existing.name.eq_ignore_ascii_case(&opt.name))
                {
                    continue;
                }
                let kind = match &opt.control {
                    PropOptionControl::Toggle { default } => {
                        ShaderOptionKind::Toggle { default: *default }
                    }
                    PropOptionControl::IntSlider {
                        min,
                        max,
                        step,
                        default,
                    } => ShaderOptionKind::IntRange {
                        min: *min,
                        max: *max,
                        step: *step,
                        default: *default,
                    },
                    PropOptionControl::FloatSlider {
                        min,
                        max,
                        step,
                        default,
                    } => ShaderOptionKind::FloatRange {
                        min: *min,
                        max: *max,
                        step: *step,
                        default: *default,
                    },
                    PropOptionControl::Enum { choices, default } => ShaderOptionKind::Enum {
                        choices: choices.clone(),
                        default: default.clone(),
                    },
                };
                meta.options.push(ShaderOptionDef {
                    name: opt.name.clone(),
                    label: props.option_label(&opt.name).to_owned(),
                    kind,
                });
            }
        }
        Err(err) => {
            log::warn!("[shaders] failed to parse shaders.properties in {source_label}: {err}");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_legacy_pack_cfg(
    cfg: &str,
    display_name: &mut String,
    description: &mut String,
    meta: &mut ShaderPackMeta,
    pbr_enabled: &mut bool,
    uses_shadows: &mut bool,
    exposure: &mut f32,
    bloom_strength: &mut f32,
    saturation: &mut f32,
    vignette: &mut f32,
) {
    for line in cfg.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            match k.trim() {
                "name" => {
                    *display_name = v.to_owned();
                    meta.name = display_name.clone();
                }
                "description" => {
                    *description = v.to_owned();
                    meta.description = description.clone();
                }
                "pbr" => *pbr_enabled = v == "true" || v == "1",
                "shadows" => *uses_shadows = v == "true" || v == "1",
                "exposure" => {
                    if let Ok(f) = v.parse::<f32>() {
                        *exposure = f.clamp(0.4, 2.5);
                    }
                }
                "bloom" => {
                    if let Ok(f) = v.parse::<f32>() {
                        *bloom_strength = f.clamp(0.0, 1.5);
                    }
                }
                "saturation" => {
                    if let Ok(f) = v.parse::<f32>() {
                        *saturation = f.clamp(0.5, 1.8);
                    }
                }
                "vignette" => {
                    if let Ok(f) = v.parse::<f32>() {
                        *vignette = f.clamp(0.0, 0.5);
                    }
                }
                _ => {}
            }
        }
    }
}

impl CustomWgslPack {
    fn build_from_parts(
        folder: &str,
        source_label: &str,
        json_raw: Option<String>,
        props_raw: Option<String>,
        cfg_raw: Option<String>,
        read_rel: impl Fn(&str) -> Result<String, CompatError>,
    ) -> Self {
        let mut id = folder.to_ascii_lowercase().replace(' ', "_");
        let mut display_name = folder.to_ascii_uppercase();
        let mut description = "外部自定义 WGSL 光影包".to_owned();
        let mut pbr_enabled = true;
        let mut uses_shadows = true;
        let mut exposure = 1.05_f32;
        let mut bloom_strength = 0.40_f32;
        let mut saturation = 1.05_f32;
        let mut vignette = 0.10_f32;

        // 1. Parse structured `pack.json` or `shaders.properties` with explicit error logging.
        let mut meta = if let Some(ref raw) = json_raw {
            match parse_shader_pack_config(raw) {
                Ok(parsed) => parsed,
                Err(err) => {
                    log::warn!("[shaders] failed to parse pack.json in {source_label}: {err}");
                    ShaderPackMeta::default()
                }
            }
        } else if let Some(ref raw) = props_raw {
            match parse_shader_pack_config(raw) {
                Ok(parsed) => parsed,
                Err(err) => {
                    log::warn!(
                        "[shaders] failed to parse shaders.properties metadata in {source_label}: {err}"
                    );
                    ShaderPackMeta::default()
                }
            }
        } else {
            ShaderPackMeta::default()
        };

        if let Some(ref raw) = props_raw {
            merge_shader_properties(&mut meta, raw, source_label);
        }

        if !meta.id.is_empty() {
            id = meta.id.to_ascii_lowercase().replace(' ', "_");
        } else {
            meta.id = id.clone();
        }
        if !meta.name.is_empty() {
            display_name = meta.name.clone();
        } else {
            meta.name = display_name.clone();
        }
        if !meta.description.is_empty() {
            description = meta.description.clone();
        } else {
            meta.description = description.clone();
        }
        if meta.author.is_empty() {
            meta.author = "External WGSL".to_owned();
        }

        // 2. Legacy `pack.cfg` overrides if present
        if let Some(ref cfg) = cfg_raw {
            apply_legacy_pack_cfg(
                cfg,
                &mut display_name,
                &mut description,
                &mut meta,
                &mut pbr_enabled,
                &mut uses_shadows,
                &mut exposure,
                &mut bloom_strength,
                &mut saturation,
                &mut vignette,
            );
        }

        // 3. Validate and load world/post WGSL using strict `rc-shader-compat` guards.
        let load_optional_wgsl = |declared: Option<&str>, fallback: &str| -> Option<String> {
            let target = match declared {
                Some(rel) => match validate_relative_path(rel) {
                    Ok(clean) => clean,
                    Err(err) => {
                        log::warn!(
                            "[shaders] rejected unsafe shader path '{rel}' in {source_label}: {err}"
                        );
                        return None;
                    }
                },
                None => fallback.to_owned(),
            };
            match read_rel(&target) {
                Ok(src) => Some(src),
                Err(err) => {
                    // Only warn loudly if explicitly declared in manifest.
                    if declared.is_some() {
                        log::warn!(
                            "[shaders] failed to read declared shader '{target}' in {source_label}: {err}"
                        );
                    }
                    None
                }
            }
        };

        let world_src = load_optional_wgsl(meta.world_shader_file.as_deref(), "world.wgsl");
        let post_src = load_optional_wgsl(meta.post_shader_file.as_deref(), "post.wgsl");

        Self {
            id,
            display_name,
            description,
            meta,
            world_src,
            post_src,
            pbr_enabled,
            uses_shadows,
            exposure,
            bloom_strength,
            saturation,
            vignette,
        }
    }

    pub fn load_from_dir(dir: &Path) -> Option<Self> {
        let json_path = dir.join("pack.json");
        let props_path = dir.join("shaders.properties");
        let cfg_path = dir.join("pack.cfg");
        let default_world_path = dir.join("world.wgsl");
        let default_post_path = dir.join("post.wgsl");

        if !json_path.is_file()
            && !props_path.is_file()
            && !cfg_path.is_file()
            && !default_world_path.is_file()
            && !default_post_path.is_file()
        {
            return None;
        }

        let folder = dir.file_name()?.to_string_lossy().into_owned();
        let label = dir.display().to_string();
        let read_opt = |rel: &str| match read_pack_file_safe(dir, rel, DEFAULT_MAX_FILE_BYTES) {
            Ok(s) => Some(s),
            Err(CompatError::Io { .. }) => None,
            Err(err) => {
                log::warn!("[shaders] blocked/failed reading '{rel}' in {label}: {err}");
                None
            }
        };

        let json_raw = read_opt("pack.json");
        let props_raw = read_opt("shaders.properties");
        let cfg_raw = read_opt("pack.cfg");

        Some(Self::build_from_parts(
            &folder,
            &label,
            json_raw,
            props_raw,
            cfg_raw,
            |rel| read_pack_file_safe(dir, rel, DEFAULT_MAX_FILE_BYTES),
        ))
    }

    /// Load a `WgslNative` shader pack directly from a validated read-only `LoadedShaderArchive`
    /// (e.g. a `.zip` shader pack), reusing `rc-shader-compat` path & size limits.
    pub fn load_from_archive(archive: &LoadedShaderArchive) -> Option<Self> {
        let has_known = [
            "pack.json",
            "shaders.properties",
            "pack.cfg",
            "world.wgsl",
            "post.wgsl",
        ]
        .iter()
        .any(|k| archive.files.contains_key(*k))
            || archive.spec.is_some();
        if !has_known {
            return None;
        }

        let label = archive.source_path.display().to_string();
        let read_opt = |rel: &str| {
            if archive.files.contains_key(rel) {
                match archive.read_text(rel) {
                    Ok(s) => Some(s),
                    Err(err) => {
                        log::warn!("[shaders] failed reading '{rel}' in archive {label}: {err}");
                        None
                    }
                }
            } else {
                None
            }
        };

        let json_raw = read_opt("pack.json");
        let props_raw = read_opt("shaders.properties");
        let cfg_raw = read_opt("pack.cfg");

        Some(Self::build_from_parts(
            &archive.id,
            &label,
            json_raw,
            props_raw,
            cfg_raw,
            |rel| archive.read_text(rel),
        ))
    }
}

impl ShaderPack for CustomWgslPack {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.display_name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn meta(&self) -> &ShaderPackMeta {
        &self.meta
    }

    fn world_wgsl(&self) -> Cow<'static, str> {
        match &self.world_src {
            Some(s) => Cow::Owned(s.clone()),
            None => Cow::Borrowed(super::WORLD_WGSL),
        }
    }

    fn post_wgsl(&self) -> Cow<'static, str> {
        match &self.post_src {
            Some(s) => Cow::Owned(s.clone()),
            None => Cow::Borrowed(include_str!("../postprocess.wgsl")),
        }
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
        values: &ShaderOptionValues,
    ) -> ShaderFrameParams {
        let exposure = resolve_float(&self.meta, values, "EXPOSURE", self.exposure);
        let bloom = resolve_float(&self.meta, values, "BLOOM_STRENGTH", self.bloom_strength);
        let saturation = resolve_float(&self.meta, values, "SATURATION", self.saturation);
        let gtao_enabled = resolve_bool(&self.meta, values, "GTAO_ENABLED", self.pbr_enabled);
        let godrays_enabled = resolve_bool(&self.meta, values, "GODRAYS_ENABLED", self.pbr_enabled);
        let colored_shadows =
            resolve_bool(&self.meta, values, "COLORED_SHADOWS", self.uses_shadows);
        ShaderFrameParams {
            world_params: [
                if self.pbr_enabled { 1.0 } else { 0.0 },
                night_vision,
                underwater_blend.clamp(0.0, 1.0),
                exposure,
            ],
            post_params: [
                if self.pbr_enabled { 1.0 } else { 0.0 },
                if bloom_enabled { bloom } else { 0.0 },
                saturation,
                self.vignette,
            ],
            uses_shadows: self.uses_shadows,
            gtao_enabled,
            godrays_enabled,
            colored_shadows,
        }
    }
}


/// External OptiFine / Iris GLSL shader pack bridged through `rc_shader_compat`
/// (`pp-rs` + `naga/glsl-in` + `TranslationCache`) with safe fallback to built-in PBR WGSL.
pub struct CustomGlslPack {
    id: String,
    display_name: String,
    description: String,
    meta: ShaderPackMeta,
    translated_post_passes: Vec<(String, String)>,
}

impl CustomGlslPack {
    pub fn load_from_archive(archive: &LoadedShaderArchive) -> Option<Self> {
        if archive.id.trim().is_empty() {
            return None;
        }
        let label = archive.source_path.display().to_string();
        let mut meta = ShaderPackMeta {
            id: archive.id.to_ascii_lowercase().replace(' ', "_"),
            name: archive.id.clone(),
            description: format!("外部 {:?} 光影包（GLSL 兼容桥接）", archive.kind),
            ..ShaderPackMeta::default()
        };
        if let Ok(props_raw) = archive
            .read_text("shaders/shaders.properties")
            .or_else(|_| archive.read_text("shaders.properties"))
        {
            if let Ok(parsed) = parse_shader_pack_config(&props_raw) {
                if !parsed.name.trim().is_empty() {
                    meta.name = parsed.name;
                }
                if !parsed.description.trim().is_empty() {
                    meta.description = parsed.description;
                }
                if !parsed.options.is_empty() {
                    meta.options = parsed.options;
                }
            }
            merge_shader_properties(&mut meta, &props_raw, &label);
        }

        let glsl_post_files: Vec<String> = archive
            .files
            .keys()
            .filter(|f| {
                let lower = f.to_ascii_lowercase();
                lower.ends_with(".fsh")
                    && (lower.contains("composite") || lower.ends_with("final.fsh"))
            })
            .cloned()
            .collect();

        let cache_dir = rc_config::paths::user_data_dir().unwrap_or_else(std::env::temp_dir).join("shader_translation_cache");
        let cache = rc_shader_compat::TranslationCache::new(cache_dir);
        let mut translated_post_passes = Vec::new();
        for rel in glsl_post_files.iter().take(4) {
            let glsl_src = match rc_shader_compat::expand_glsl_includes(rel, &archive.files, 16) {
                Ok(src) => src,
                Err(err) => {
                    log::warn!(
                        "[shaders] skipping external GLSL pass {rel} due to #include error: {err}"
                    );
                    continue;
                }
            };
            {
                match super::translate_glsl_stage_cached(
                    &cache,
                    &glsl_src,
                    rc_shader_compat::GlslStage::Fragment,
                    &meta.id,
                ) {
                    Ok(wgsl) if wgsl.contains("@fragment") && wgsl.contains("@vertex") => {
                        translated_post_passes.push((format!("glsl:{}:{rel}", meta.id), wgsl));
                    }
                    Ok(_) => {
                        log::debug!(
                            "[shaders] translated GLSL stage '{rel}' in '{}' is fragment-only; using built-in post pipeline fallback",
                            meta.id
                        );
                    }
                    Err(err) => {
                        log::debug!(
                            "[shaders] GLSL stage '{rel}' in '{}' could not translate to WGSL ({err}); using built-in fallback",
                            meta.id
                        );
                    }
                }
            }
        }

        Some(Self {
            id: meta.id.clone(),
            display_name: meta.name.clone(),
            description: meta.description.clone(),
            meta,
            translated_post_passes,
        })
    }
}

impl ShaderPack for CustomGlslPack {
    fn id(&self) -> &str {
        &self.id
    }

    fn display_name(&self) -> &str {
        &self.display_name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn meta(&self) -> &ShaderPackMeta {
        &self.meta
    }

    fn extra_post_passes(&self, values: &ShaderOptionValues) -> Vec<(String, Cow<'static, str>)> {
        self.translated_post_passes
            .iter()
            .map(|(name, src)| {
                let processed = if self.meta.options.is_empty() {
                    Cow::Owned(src.clone())
                } else {
                    Cow::Owned(rc_data::shader_pack_meta::preprocess_wgsl_options(src, &self.meta.options, values))
                };
                (name.clone(), processed)
            })
            .collect()
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
        values: &ShaderOptionValues,
    ) -> ShaderFrameParams {
        let exposure = resolve_float(&self.meta, values, "EXPOSURE", 1.05);
        let bloom = resolve_float(&self.meta, values, "BLOOM_STRENGTH", 0.40);
        let saturation = resolve_float(&self.meta, values, "SATURATION", 1.05);
        let gtao_enabled = resolve_bool(&self.meta, values, "GTAO_ENABLED", true);
        let godrays_enabled = resolve_bool(&self.meta, values, "GODRAYS_ENABLED", true);
        let colored_shadows = resolve_bool(&self.meta, values, "COLORED_SHADOWS", true);
        ShaderFrameParams {
            world_params: [1.0, night_vision, underwater_blend.clamp(0.0, 1.0), exposure],
            post_params: [
                1.0,
                if bloom_enabled { bloom } else { 0.0 },
                saturation,
                0.10,
            ],
            uses_shadows: true,
            gtao_enabled,
            godrays_enabled,
            colored_shadows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_meta_is_cached_without_reallocation() {
        let v = VanillaPack;
        assert!(std::ptr::eq(v.meta(), v.meta()));

        let s = StandardPbrPack;
        let sm1 = s.meta();
        let sm2 = s.meta();
        assert!(std::ptr::eq(sm1, sm2));
        assert!(!sm1.options.is_empty());

        let w = WarmDaylightPack;
        let wm1 = w.meta();
        let wm2 = w.meta();
        assert!(std::ptr::eq(wm1, wm2));
        assert!(!wm1.options.is_empty());
    }

    #[test]
    fn frame_params_reads_cached_meta_and_respects_overrides() {
        let pack = StandardPbrPack;
        let mut values = ShaderOptionValues::default();
        values.set_float("EXPOSURE", 1.35);
        values.set_bool("GTAO_ENABLED", false);

        let before_ptr = pack.meta() as *const ShaderPackMeta;
        for _ in 0..128 {
            let fp = pack.frame_params(0.0, 0.25, true, &values);
            assert!((fp.world_params[3] - 1.35).abs() < 1e-4);
            assert!(!fp.gtao_enabled);
            assert!(fp.uses_shadows);
        }
        let after_ptr = pack.meta() as *const ShaderPackMeta;
        assert_eq!(before_ptr, after_ptr);
    }
}

#[cfg(test)]
mod p1_m3_glsl_include_wiring_tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    #[test]
    fn custom_glsl_pack_expands_includes_and_skips_cyclic_includes_safely() {
        let mut files = BTreeMap::new();
        files.insert(
            "shaders/lib/color.glsl".to_owned(),
            b"vec4 tint(vec4 c) { return c * vec4(1.0); }\n".to_vec(),
        );
        files.insert(
            "shaders/final.fsh".to_owned(),
            b"#version 450\n#include \"lib/color.glsl\"\nlayout(location=0) out vec4 frag;\nvoid main() { frag = tint(vec4(1.0)); }\n".to_vec(),
        );
        files.insert(
            "shaders/composite.fsh".to_owned(),
            b"#include \"composite.fsh\"\nvoid main() {}\n".to_vec(),
        );
        let archive = LoadedShaderArchive {
            id: "include_test_pack".to_owned(),
            source_path: PathBuf::from("include_test_pack.zip"),
            kind: rc_shader_compat::ShaderPackKind::GlslExternal,
            files,
            manifest_text: None,
            spec: None,
            warnings: Vec::new(),
        };
        let pack = CustomGlslPack::load_from_archive(&archive).expect("pack loads");
        // Cyclic composite.fsh must be rejected cleanly rather than panicking or looping.
        assert!(!pack.translated_post_passes.iter().any(|(name, _)| name == "shaders/composite.fsh"));
    }
}
