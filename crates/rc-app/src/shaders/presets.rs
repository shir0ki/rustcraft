//! Built-in Shader Presets (`Vanilla`, `Warm Daylight`, `Crisp Daylight`, `Cinematic Golden`) and
//! `CustomWgslPack` loader for user-provided `./shaders/<name>/` packs.

use std::borrow::Cow;
use std::path::Path;

use crate::shaders::{ShaderFrameParams, ShaderPack};

/// 1:1 Pure Vanilla Minecraft look — skips shadow map pass, bloom & ACES for max FPS.
pub struct VanillaPack;

impl ShaderPack for VanillaPack {
    fn id(&self) -> &str {
        "vanilla"
    }

    fn display_name(&self) -> &str {
        "VANILLA (OFF)"
    }

    fn description(&self) -> &str {
        "PURE CLASSIC MINECRAFT COLORS | NO SHADOW PASS | MAX FPS"
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        _bloom_enabled: bool,
    ) -> ShaderFrameParams {
        ShaderFrameParams {
            world_params: [0.0, night_vision, underwater_blend.clamp(0.0, 1.0), 1.0],
            post_params: [0.0, 0.0, 1.0, 0.0],
            uses_shadows: false,
        }
    }
}

/// Built-in warm daylight shader preset: soft shadows, volumetric clouds, HDR bloom.
pub struct BslPack;

impl ShaderPack for BslPack {
    fn id(&self) -> &str {
        "bsl"
    }

    fn display_name(&self) -> &str {
        "WARM DAYLIGHT"
    }

    fn description(&self) -> &str {
        "VOLUMETRIC CLOUDS | 3X3 PCF SHADOWS | WARM HDR BLOOM & ACES"
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
    ) -> ShaderFrameParams {
        ShaderFrameParams {
            world_params: [1.0, night_vision, underwater_blend.clamp(0.0, 1.0), 1.06],
            post_params: [
                1.0,
                if bloom_enabled { 0.42 } else { 0.0 },
                1.06,
                0.11,
            ],
            uses_shadows: true,
        }
    }
}

/// Built-in crisp daylight shader preset: vanilla-faithful colors with balanced shadows & subtle bloom.
pub struct ComplementaryPack;

impl ShaderPack for ComplementaryPack {
    fn id(&self) -> &str {
        "complementary"
    }

    fn display_name(&self) -> &str {
        "CRISP DAYLIGHT"
    }

    fn description(&self) -> &str {
        "CRISP VANILLA-FAITHFUL LIGHTING | VIBRANT DAYLIGHT | SOFT BLOOM"
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
    ) -> ShaderFrameParams {
        ShaderFrameParams {
            world_params: [1.0, night_vision, underwater_blend.clamp(0.0, 1.0), 1.12],
            post_params: [
                1.0,
                if bloom_enabled { 0.26 } else { 0.0 },
                1.14,
                0.05,
            ],
            uses_shadows: true,
        }
    }
}

/// Built-in dramatic cinematic shader preset: deeper shadow contrast, richer golden bloom & vignette.
pub struct SeusCinematicPack;

impl ShaderPack for SeusCinematicPack {
    fn id(&self) -> &str {
        "seus"
    }

    fn display_name(&self) -> &str {
        "CINEMATIC GOLDEN"
    }

    fn description(&self) -> &str {
        "DRAMATIC GOLDEN CONTRAST | RICH TORCH BLOOM | CINEMATIC VIGNETTE"
    }

    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
    ) -> ShaderFrameParams {
        ShaderFrameParams {
            world_params: [1.0, night_vision, underwater_blend.clamp(0.0, 1.0), 0.96],
            post_params: [
                1.0,
                if bloom_enabled { 0.62 } else { 0.0 },
                1.10,
                0.18,
            ],
            uses_shadows: true,
        }
    }
}

/// External WGSL shader pack loaded from `./shaders/<pack_name>/`:
/// - `world.wgsl` (optional; defaults to built-in world shader)
/// - `post.wgsl`  (optional; defaults to built-in post-process shader)
/// - `pack.cfg`   (optional `key=value`: `name`, `description`, `exposure`, `bloom`, `saturation`, `vignette`, `shadows`)
pub struct CustomWgslPack {
    id: String,
    display_name: String,
    description: String,
    world_src: Option<String>,
    post_src: Option<String>,
    pbr_enabled: bool,
    uses_shadows: bool,
    exposure: f32,
    bloom_strength: f32,
    saturation: f32,
    vignette: f32,
}

impl CustomWgslPack {
    pub fn load_from_dir(dir: &Path) -> Option<Self> {
        let world_path = dir.join("world.wgsl");
        let post_path = dir.join("post.wgsl");
        let cfg_path = dir.join("pack.cfg");
        if !world_path.is_file() && !post_path.is_file() && !cfg_path.is_file() {
            return None;
        }

        let folder = dir.file_name()?.to_string_lossy().into_owned();
        let id = folder.to_ascii_lowercase().replace(' ', "_");
        let mut display_name = folder.to_ascii_uppercase();
        let mut description = "CUSTOM EXTERNAL WGSL SHADER PACK".to_owned();
        let mut pbr_enabled = true;
        let mut uses_shadows = true;
        let mut exposure = 1.05_f32;
        let mut bloom_strength = 0.40_f32;
        let mut saturation = 1.05_f32;
        let mut vignette = 0.10_f32;

        if let Ok(cfg) = std::fs::read_to_string(&cfg_path) {
            for line in cfg.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let v = v.trim();
                    match k.trim() {
                        "name" => display_name = v.to_ascii_uppercase(),
                        "description" => description = v.to_ascii_uppercase(),
                        "pbr" => pbr_enabled = v == "true" || v == "1",
                        "shadows" => uses_shadows = v == "true" || v == "1",
                        "exposure" => {
                            if let Ok(f) = v.parse::<f32>() {
                                exposure = f.clamp(0.4, 2.5);
                            }
                        }
                        "bloom" => {
                            if let Ok(f) = v.parse::<f32>() {
                                bloom_strength = f.clamp(0.0, 1.5);
                            }
                        }
                        "saturation" => {
                            if let Ok(f) = v.parse::<f32>() {
                                saturation = f.clamp(0.5, 1.8);
                            }
                        }
                        "vignette" => {
                            if let Ok(f) = v.parse::<f32>() {
                                vignette = f.clamp(0.0, 0.5);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        Some(Self {
            id,
            display_name,
            description,
            world_src: std::fs::read_to_string(&world_path).ok(),
            post_src: std::fs::read_to_string(&post_path).ok(),
            pbr_enabled,
            uses_shadows,
            exposure,
            bloom_strength,
            saturation,
            vignette,
        })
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

    fn world_wgsl(&self) -> Cow<'static, str> {
        match &self.world_src {
            Some(s) => Cow::Owned(s.clone()),
            None => Cow::Borrowed(include_str!("../shader.wgsl")),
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
    ) -> ShaderFrameParams {
        ShaderFrameParams {
            world_params: [
                if self.pbr_enabled { 1.0 } else { 0.0 },
                night_vision,
                underwater_blend.clamp(0.0, 1.0),
                self.exposure,
            ],
            post_params: [
                if self.pbr_enabled { 1.0 } else { 0.0 },
                if bloom_enabled { self.bloom_strength } else { 0.0 },
                self.saturation,
                self.vignette,
            ],
            uses_shadows: self.uses_shadows,
        }
    }
}
