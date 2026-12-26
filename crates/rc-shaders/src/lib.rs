//! Pluggable Shader Pack Interface (`ShaderPack` trait + `ShaderRegistry`).
//!
//! Decouples rendering aesthetics from the core engine so players and developers can:
//! 1. Switch cleanly back to **Pure Vanilla** (disables shadow pass, HDR bloom & tonemapping).
//! 2. Switch live between built-in shader packs (**Standard PBR**, **Warm Daylight**)
//!    with full `ShaderPackMeta` dynamic options.
//! 3. Drop external WGSL shader packs into `./shaderpacks/<pack_name>/`, `./shaderpacks/*.zip`,
//!    or `./shaders/<pack_name>/` (`pack.json` / `shaders.properties` / `pack.cfg` +
//!    `world.wgsl` / `post.wgsl`) and hot-load them at runtime without recompiling RustCraft.

pub mod presets;

use std::borrow::Cow;
use std::path::Path;

use rc_data::shader_pack_meta::{
    ShaderOptionValue, ShaderOptionValues, ShaderPackMeta, preprocess_wgsl_options,
};
use rc_shader_compat::archive::discover_shader_archives;
pub use rc_shader_compat::{
    ArchiveLimits, ShaderCompatProvider, ShaderCompatReport, ShaderPackKind,
};
use std::collections::HashMap;

use crate::presets::{CustomGlslPack, CustomWgslPack, StandardPbrPack, VanillaPack, WarmDaylightPack};

/// Zero-dependency compile-time composed 3D world WGSL shader (`common` + `sky` + `water` + `terrain`).
pub const WORLD_WGSL: &str = concat!(
    include_str!("../wgsl/common.wgsl"),
    "\n",
    include_str!("../wgsl/sky.wgsl"),
    "\n",
    include_str!("../wgsl/water.wgsl"),
    "\n",
    include_str!("../wgsl/terrain.wgsl"),
);

/// 3D entity, block entity, particle, weather curtain & wireframe WGSL shader.
pub const ENTITY_WGSL: &str = include_str!("../wgsl/entity.wgsl");

/// 2D HUD, crosshair, glyph font atlas & textured item icon WGSL shader.
pub const UI_HUD_WGSL: &str = include_str!("../wgsl/ui_hud.wgsl");

/// Auxiliary post-processing and screen-space effect WGSL modules.
pub const POSTPROCESS_WGSL: &str = include_str!("../postprocess.wgsl");
pub const TEMPORAL_WGSL: &str = include_str!("../temporal.wgsl");
pub const GTAO_WGSL: &str = include_str!("../gtao.wgsl");
pub const BLOOM_WGSL: &str = include_str!("../bloom.wgsl");
pub const VOLUMETRIC_WGSL: &str = include_str!("../volumetric.wgsl");


/// Uniform & pipeline feature parameters supplied by the active `ShaderPack` every frame.
#[derive(Copy, Clone, Debug)]
pub struct ShaderFrameParams {
    /// `[pbr_enabled, night_vision, underwater, exposure]` -> `Globals.shader_params`
    pub world_params: [f32; 4],
    /// `[post_enabled, bloom_strength, saturation, vignette_strength]` -> `PostUniform.params`
    pub post_params: [f32; 4],
    /// Whether this shader pack renders the 2-cascade directional shadow map pass.
    pub uses_shadows: bool,
    /// W79: Whether half-res GTAO pass is active.
    pub gtao_enabled: bool,
    /// W79: Whether half-res shadow-map raymarched volumetric god-rays pass is active.
    pub godrays_enabled: bool,
    /// W79: Whether translucent stained-glass/ice/water colored shadow pass is active.
    pub colored_shadows: bool,
}

/// Core trait implemented by every built-in and external shader pack.
pub trait ShaderPack: Send + Sync {
    /// Stable lowercase identifier saved in `rustcraft.cfg` / `settings.json` (e.g. `"vanilla"`, `"standard_pbr"`).
    fn id(&self) -> &str;

    /// Display name shown in the Shader Packs UI & F3 debug HUD.
    fn display_name(&self) -> &str;

    /// Short one-line description shown in the Shader Packs UI.
    fn description(&self) -> &str;

    /// Parsed metadata & user-configurable options for the dynamic Shader Options panel.
    fn meta(&self) -> &ShaderPackMeta;

    /// Raw WGSL source code for the 3D world, sky, shadow & water shader pipelines.
    fn world_wgsl(&self) -> Cow<'static, str> {
        Cow::Borrowed(WORLD_WGSL)
    }

    /// Raw WGSL source code for the HDR post-processing pass.
    fn post_wgsl(&self) -> Cow<'static, str> {
        Cow::Borrowed(include_str!("../postprocess.wgsl"))
    }

    /// Preprocessed world WGSL source with sanitized `const OPT_*` option values substituted.
    fn world_wgsl_with_options(&self, values: &ShaderOptionValues) -> Cow<'static, str> {
        let meta = self.meta();
        let src = self.world_wgsl();
        if meta.options.is_empty() {
            src
        } else {
            Cow::Owned(preprocess_wgsl_options(&src, &meta.options, values))
        }
    }

    /// Preprocessed post-process WGSL source with sanitized `const OPT_*` option values substituted.
    fn post_wgsl_with_options(&self, values: &ShaderOptionValues) -> Cow<'static, str> {
        let meta = self.meta();
        let src = self.post_wgsl();
        if meta.options.is_empty() {
            src
        } else {
            Cow::Owned(preprocess_wgsl_options(&src, &meta.options, values))
        }
    }

    /// Optional ordered extra composite post-processing passes `(pass_name, wgsl_source)`
    /// executed via ping-pong intermediate targets before the final swapchain post pass.
    fn extra_post_passes(&self, _values: &ShaderOptionValues) -> Vec<(String, Cow<'static, str>)> {
        Vec::new()
    }

    /// Compute per-frame world & post-processing shader parameters with user option overrides.
    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
        values: &ShaderOptionValues,
    ) -> ShaderFrameParams;
}

/// Translate a GLSL shader stage to WGSL through `rc_shader_compat` (`pp-rs` + `naga/glsl-in`)
/// with content-hashed on-disk `TranslationCache` read/write reuse.
pub fn translate_glsl_stage_cached(
    cache: &rc_shader_compat::TranslationCache,
    glsl_source: &str,
    stage: rc_shader_compat::GlslStage,
    options_fingerprint: &str,
) -> Result<String, String> {
    let key = rc_shader_compat::TranslationCache::make_key(glsl_source, stage, options_fingerprint);
    match cache.read(&key) {
        Ok(Some(hit)) => {
            log::debug!(
                "[shaders] TranslationCache hit for {} ({})",
                stage.label(),
                key.file_name()
            );
            return Ok(hit);
        }
        Ok(None) => {}
        Err(err) => {
            log::warn!("[shaders] TranslationCache read failed ({err}); re-translating");
        }
    }

    let translated = rc_shader_compat::translate_glsl_stage_to_wgsl(stage, glsl_source)
        .map_err(|e| e.to_string())?;
    if !translated.degrade_reasons.is_empty() {
        log::warn!(
            "[shaders] GLSL {} translation reported degrade reasons: {}",
            stage.label(),
            translated.degrade_reasons.join("; ")
        );
    }
    let wgsl = translated
        .wgsl
        .ok_or_else(|| "GLSL translator returned empty WGSL output".to_owned())?;
    if let Err(err) = cache.write(&key, &wgsl) {
        log::warn!("[shaders] TranslationCache write failed ({err})");
    }
    Ok(wgsl)
}

/// Number of guaranteed built-in shader packs at the front of `ShaderRegistry::packs`.
const BUILTIN_PACK_COUNT: usize = 3;

/// Runtime registry of all built-in and externally discovered shader packs.
pub struct ShaderRegistry {
    packs: Vec<Box<dyn ShaderPack>>,
    active_idx: usize,
    last_valid_builtin_idx: usize,
    compat_reports: Vec<ShaderCompatReport>,
    last_fallback_summary: Option<String>,
    pack_options: HashMap<String, ShaderOptionValues>,
    options_version: u64,
}

impl ShaderRegistry {
    /// Build the registry with built-in packs (`Vanilla`, `Standard PBR`,
    /// `Warm Daylight`) plus any external WGSL packs or `*.zip` archives found in
    /// `external_dirs` (e.g. `./shaderpacks/`, `./shaders/`).
    pub fn discover(external_dirs: &[&Path], preferred_id: &str) -> Self {
        let mut packs: Vec<Box<dyn ShaderPack>> = vec![
            Box::new(VanillaPack),
            Box::new(StandardPbrPack),
            Box::new(WarmDaylightPack),
        ];
        let mut compat_reports: Vec<ShaderCompatReport> = Vec::new();
        let limits = ArchiveLimits::default();

        for dir in external_dirs {
            if !dir.exists() {
                continue;
            }
            let archives = discover_shader_archives(dir, limits);
            for archive in archives {
                let report = ShaderCompatReport::from_archive(&archive);
                for warning in &archive.warnings {
                    log::warn!(
                        "[shaders] warning in external archive {}: {warning}",
                        archive.source_path.display()
                    );
                }

                if archive.kind == ShaderPackKind::WgslNative {
                    let loaded_pack = if archive.source_path.is_dir() {
                        CustomWgslPack::load_from_dir(&archive.source_path)
                    } else {
                        CustomWgslPack::load_from_archive(&archive)
                    };
                    match loaded_pack {
                        Some(custom) => {
                            if !packs
                                .iter()
                                .any(|p| p.id().eq_ignore_ascii_case(custom.id()))
                            {
                                log::info!(
                                    "[shaders] loaded external pack \"{}\" ({} options) from {}",
                                    custom.display_name(),
                                    custom.meta().options.len(),
                                    archive.source_path.display()
                                );
                                packs.push(Box::new(custom));
                            }
                        }
                        None => {
                            log::warn!(
                                "[shaders] failed to initialize external WGSL pack from {} (missing valid manifest/shader)",
                                archive.source_path.display()
                            );
                        }
                    }
                } else {
                    log::info!(
                        "[shaders] indexed external {:?} archive \"{}\" ({} files, status={:?}) from {}",
                        archive.kind,
                        archive.id,
                        archive.files.len(),
                        report.status,
                        archive.source_path.display()
                    );
                    if let Some(glsl_pack) = CustomGlslPack::load_from_archive(&archive) {
                        if !packs
                            .iter()
                            .any(|p| p.id().eq_ignore_ascii_case(glsl_pack.id()))
                        {
                            log::info!(
                                "[shaders] registered external GLSL pack \"{}\" ({} options) from {}",
                                glsl_pack.display_name(),
                                glsl_pack.meta().options.len(),
                                archive.source_path.display()
                            );
                            packs.push(Box::new(glsl_pack));
                        }
                    }
                }

                compat_reports.push(report);
            }
        }

        let active_idx = packs
            .iter()
            .position(|p| p.id().eq_ignore_ascii_case(preferred_id))
            .unwrap_or(0); // Default to Pure Vanilla (index 0) for authentic 26.4.1 sky & 3D blocky clouds.
        let last_valid_builtin_idx = if active_idx < BUILTIN_PACK_COUNT {
            active_idx
        } else {
            0
        };

        Self {
            packs,
            active_idx,
            last_valid_builtin_idx,
            compat_reports,
            last_fallback_summary: None,
            pack_options: HashMap::new(),
            options_version: 0,
        }
    }

    pub fn compat_reports(&self) -> &[ShaderCompatReport] {
        &self.compat_reports
    }

    pub fn last_fallback_summary(&self) -> Option<&str> {
        self.last_fallback_summary.as_deref()
    }

    /// Atomically roll back `active_idx` to the previous usable built-in shader pack
    /// (defaulting to index 0 / Vanilla if none or same) and record the failure summary.
    pub fn record_fallback(&mut self, failed_pack_id: &str, reason: &str) -> &dyn ShaderPack {
        let target_idx = if self.last_valid_builtin_idx < BUILTIN_PACK_COUNT
            && self.last_valid_builtin_idx < self.packs.len()
            && !self.packs[self.last_valid_builtin_idx]
                .id()
                .eq_ignore_ascii_case(failed_pack_id)
        {
            self.last_valid_builtin_idx
        } else {
            0
        };
        self.active_idx = target_idx;
        self.last_valid_builtin_idx = target_idx;
        let fallback_name = self.packs[target_idx].display_name().to_owned();
        let summary =
            format!("已回退至 {fallback_name}：光影包 '{failed_pack_id}' 管线校验失败（{reason}）");
        log::warn!("[shaders] {summary}");
        self.last_fallback_summary = Some(summary);
        self.packs[target_idx].as_ref()
    }

    #[allow(dead_code)] // Called after user dismisses fallback notice or switches to a valid pack.
    pub fn clear_fallback_summary(&mut self) {
        self.last_fallback_summary = None;
    }

    /// Set a single dynamic option value for `pack_id` and bump `options_version`.
    pub fn set_pack_option(&mut self, pack_id: &str, key: &str, value: ShaderOptionValue) {
        let entry = self
            .pack_options
            .entry(pack_id.to_ascii_lowercase())
            .or_default();
        entry.overrides.insert(key.to_owned(), value);
        self.options_version = self.options_version.wrapping_add(1);
    }

    /// Mutable access to stored option overrides for `pack_id`.
    pub fn pack_options_mut(&mut self, pack_id: &str) -> &mut ShaderOptionValues {
        self.options_version = self.options_version.wrapping_add(1);
        self.pack_options
            .entry(pack_id.to_ascii_lowercase())
            .or_default()
    }

    /// Read stored option overrides for `pack_id` (if any).
    pub fn pack_options(&self, pack_id: &str) -> Option<&ShaderOptionValues> {
        self.pack_options.get(&pack_id.to_ascii_lowercase())
    }

    /// Monotonic revision counter bumped whenever active pack or pack options change.
    pub fn options_version(&self) -> u64 {
        self.options_version
    }

    pub fn active(&self) -> &dyn ShaderPack {
        self.packs[self.active_idx].as_ref()
    }

    pub fn active_idx(&self) -> usize {
        self.active_idx
    }

    pub fn packs(&self) -> &[Box<dyn ShaderPack>] {
        &self.packs
    }

    pub fn select_index(&mut self, idx: usize) -> Option<&dyn ShaderPack> {
        if idx < self.packs.len() {
            if self.active_idx < BUILTIN_PACK_COUNT && self.active_idx != idx {
                self.last_valid_builtin_idx = self.active_idx;
            }
            self.active_idx = idx;
            Some(self.packs[idx].as_ref())
        } else {
            None
        }
    }

    pub fn select_by_id(&mut self, id: &str) -> Option<&dyn ShaderPack> {
        let idx = self
            .packs
            .iter()
            .position(|p| p.id().eq_ignore_ascii_case(id))?;
        self.select_index(idx)
    }

    pub fn cycle_next(&mut self) -> &dyn ShaderPack {
        let next = (self.active_idx + 1) % self.packs.len();
        if self.active_idx < BUILTIN_PACK_COUNT {
            self.last_valid_builtin_idx = self.active_idx;
        }
        self.active_idx = next;
        self.packs[self.active_idx].as_ref()
    }
}

#[cfg(test)]
mod wgsl_composition_tests {
    use super::{ENTITY_WGSL, UI_HUD_WGSL, WORLD_WGSL};
    use std::collections::HashSet;

    fn assert_wgsl_integrity(name: &str, src: &str, required_entries: &[&str]) {
        assert!(!src.trim().is_empty(), "{name} must not be empty");
        // Check brace balance
        let mut depth: i32 = 0;
        for ch in src.chars() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    assert!(depth >= 0, "{name} has unmatched closing brace");
                }
                _ => {}
            }
        }
        assert_eq!(depth, 0, "{name} has unclosed braces (depth={depth})");

        // Check for duplicate top-level fn / struct / const identifiers
        let mut seen = HashSet::new();
        for line in src.lines() {
            if line.starts_with("fn ") || line.starts_with("struct ") || line.starts_with("const ")
            {
                let kind = line.split_whitespace().next().unwrap_or("");
                let rest = line[kind.len()..].trim_start();
                let ident: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !ident.is_empty() {
                    let key = format!("{kind} {ident}");
                    assert!(
                        seen.insert(key.clone()),
                        "{name} contains duplicate top-level declaration: {key}"
                    );
                }
            }
        }

        for entry in required_entries {
            assert!(
                src.contains(&format!("fn {entry}(")),
                "{name} missing required entry point `{entry}`"
            );
        }
    }

    #[test]
    fn composed_world_entity_and_ui_wgsl_are_valid_and_duplicate_free() {
        assert_wgsl_integrity(
            "WORLD_WGSL",
            WORLD_WGSL,
            &[
                "sky_vs",
                "sky_fs",
                "cloud_fs",
                "shadow_near_vs",
                "shadow_far_vs",
                "shadow_cutout_fs",
                "shadow_color_vs",
                "shadow_color_fs",
                "shade_pbr_water",
                "vs_main",
                "fs_main",
            ],
        );
        assert_wgsl_integrity(
            "ENTITY_WGSL",
            ENTITY_WGSL,
            &[
                "line_vs",
                "line_fs",
                "entity_vs",
                "particle_vs",
                "entity_shadow_vs",
                "dynamic_mask_fs",
                "entity_fs",
            ],
        );
        assert_wgsl_integrity(
            "UI_HUD_WGSL",
            UI_HUD_WGSL,
            &["hud_vs", "hud_fs", "hud_tex_vs", "hud_tex_fs"],
        );
    }

    #[test]
    fn record_fallback_rolls_back_to_previous_builtin_and_keeps_active_idx_consistent() {
        let mut reg = super::ShaderRegistry::discover(&[], "standard_pbr");
        assert_eq!(reg.active_idx(), 1);
        assert_eq!(reg.active().id(), "standard_pbr");

        // Roll back from a failing pack that is not the previous built-in.
        let rolled = reg.record_fallback("external_broken_pack", "WGSL compile error");
        assert_eq!(rolled.id(), "standard_pbr");
        assert_eq!(reg.active_idx(), 1);
        assert!(reg.last_fallback_summary().is_some_and(
            |s| s.contains("external_broken_pack") && s.contains("WGSL compile error")
        ));

        // If the previous built-in itself fails, roll back safely to index 0 (vanilla).
        let rolled_vanilla = reg.record_fallback("standard_pbr", "OOM");
        assert_eq!(rolled_vanilla.id(), "vanilla");
        assert_eq!(reg.active_idx(), 0);
        assert_eq!(reg.active().id(), "vanilla");
    }

    #[test]
    fn glsl_translation_cache_roundtrip_and_fallback_recovery() {
        let tmp = std::env::temp_dir().join(format!(
            "rustcraft_shader_cache_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let cache = rc_shader_compat::TranslationCache::new(&tmp);
        let glsl = "#version 450\nlayout(location=0) out vec4 o;\nvoid main() { o = vec4(1.0); }\n";
        let res = super::translate_glsl_stage_cached(
            &cache,
            glsl,
            rc_shader_compat::GlslStage::Fragment,
            "OPT_A=1",
        );
        // When glsl-in is enabled, first call translates and populates disk cache; second hits cache.
        if let Ok(wgsl1) = res {
            assert!(!wgsl1.is_empty());
            let wgsl2 = super::translate_glsl_stage_cached(
                &cache,
                glsl,
                rc_shader_compat::GlslStage::Fragment,
                "OPT_A=1",
            )
            .expect("second call must hit disk cache");
            assert_eq!(wgsl1, wgsl2);
        }
        let _ = std::fs::remove_dir_all(&tmp);

        // Verify ShaderRegistry option editing & fallback rollback
        let mut reg = super::ShaderRegistry::discover(&[], "standard_pbr");
        assert_eq!(reg.active().id(), "standard_pbr");
        reg.set_pack_option(
            "standard_pbr",
            "EXPOSURE",
            rc_data::shader_pack_meta::ShaderOptionValue::Float(1.35),
        );
        assert!(reg.options_version() >= 1);
        assert!(reg.pack_options("standard_pbr").is_some());
        let fb = reg.record_fallback("broken_pack", "WGSL syntax error");
        assert_eq!(fb.id(), "standard_pbr");
        assert!(
            reg.last_fallback_summary()
                .is_some_and(|s| s.contains("broken_pack"))
        );
    }

    #[test]
    fn discovers_external_glsl_shader_pack_into_registry_and_rolls_back_safely() {
        let dir = std::env::temp_dir().join(format!(
            "rustcraft_v4_glsl_pack_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let pack_shaders = dir.join("demo_optifine_pack").join("shaders");
        std::fs::create_dir_all(&pack_shaders).unwrap();
        std::fs::write(
            pack_shaders.join("shaders.properties"),
            "screen = [EXPOSURE]\n",
        )
        .unwrap();
        std::fs::write(
            pack_shaders.join("final.fsh"),
            "#version 450\nlayout(location=0) out vec4 fragColor;\nvoid main() { fragColor = vec4(1.0); }\n",
        )
        .unwrap();

        let mut reg = super::ShaderRegistry::discover(&[dir.as_path()], "demo_optifine_pack");
        assert!(
            reg.packs()
                .iter()
                .any(|p| p.id().eq_ignore_ascii_case("demo_optifine_pack")),
            "external GLSL pack must be registered in ShaderRegistry::packs"
        );
        assert_eq!(reg.active().id(), "demo_optifine_pack");
        let fb = reg.record_fallback("demo_optifine_pack", "simulated GPU validation error");
        assert_eq!(fb.id(), "vanilla");
        assert!(reg.last_fallback_summary().is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod naga_wgsl_validation_tests {
    use super::*;

    #[test]
    fn all_builtin_wgsl_shaders_parse_and_validate_with_naga() {
        let shaders: &[(&str, &str)] = &[
            ("WORLD_WGSL (common+sky+water+terrain)", WORLD_WGSL),
            ("ENTITY_WGSL", ENTITY_WGSL),
            ("UI_HUD_WGSL", UI_HUD_WGSL),
            ("postprocess.wgsl", include_str!("../postprocess.wgsl")),
            ("temporal.wgsl", include_str!("../temporal.wgsl")),
            ("gtao.wgsl", include_str!("../gtao.wgsl")),
            ("bloom.wgsl", include_str!("../bloom.wgsl")),
            ("volumetric.wgsl", include_str!("../volumetric.wgsl")),
        ];
        for (name, src) in shaders {
            let module = naga::front::wgsl::parse_str(src)
                .unwrap_or_else(|e| panic!("WGSL parse failed for {name}: {}", e.emit_to_string(src)));
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            );
            validator
                .validate(&module)
                .unwrap_or_else(|e| panic!("WGSL validation failed for {name}: {e}"));
        }
    }
}
