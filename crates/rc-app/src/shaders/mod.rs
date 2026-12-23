//! Pluggable Shader Pack Interface (`ShaderPack` trait + `ShaderRegistry`).
//!
//! Decouples rendering aesthetics from the core engine so players and developers can:
//! 1. Switch cleanly back to **Pure Vanilla** (disables shadow pass, HDR bloom & ACES tone mapping).
//! 2. Switch live between built-in shader packs (**BSL**, **Complementary**, **SEUS Cinematic**).
//! 3. Drop external WGSL shader packs into `./shaders/<pack_name>/` (`world.wgsl`, `post.wgsl`,
//!    `pack.cfg`) and hot-load them at runtime without recompiling RustCraft.

pub mod presets;

use std::borrow::Cow;
use std::path::Path;

use crate::shaders::presets::{
    BslPack, ComplementaryPack, CustomWgslPack, SeusCinematicPack, VanillaPack,
};

/// Uniform parameters supplied by the active `ShaderPack` every frame.
#[derive(Copy, Clone, Debug)]
pub struct ShaderFrameParams {
    /// `[pbr_enabled, night_vision, underwater, exposure]` -> `Globals.bsl_params`
    pub world_params: [f32; 4],
    /// `[post_enabled, bloom_strength, saturation, vignette_strength]` -> `PostUniform.params`
    pub post_params: [f32; 4],
    /// Whether this shader pack renders the 2048x2048 directional shadow map pass.
    pub uses_shadows: bool,
}

/// Core trait implemented by every built-in and external shader pack.
pub trait ShaderPack: Send + Sync {
    /// Stable lowercase identifier saved in `rustcraft.cfg` (e.g. `"vanilla"`, `"bsl"`).
    fn id(&self) -> &str;

    /// Display name shown in the Shader Packs UI & F3 debug HUD.
    fn display_name(&self) -> &str;

    /// Short one-line description shown in the Shader Packs UI.
    fn description(&self) -> &str;

    /// WGSL source code for the 3D world, sky, shadow & water shader pipelines.
    fn world_wgsl(&self) -> Cow<'static, str> {
        Cow::Borrowed(include_str!("../shader.wgsl"))
    }

    /// WGSL source code for the HDR post-processing pass.
    fn post_wgsl(&self) -> Cow<'static, str> {
        Cow::Borrowed(include_str!("../postprocess.wgsl"))
    }

    /// Compute per-frame world & post-processing shader parameters.
    fn frame_params(
        &self,
        night_vision: f32,
        underwater_blend: f32,
        bloom_enabled: bool,
    ) -> ShaderFrameParams;
}

/// Runtime registry of all built-in and externally discovered shader packs.
pub struct ShaderRegistry {
    packs: Vec<Box<dyn ShaderPack>>,
    active_idx: usize,
}

impl ShaderRegistry {
    /// Build the registry with built-in packs (`Vanilla`, `BSL`, `Complementary`, `SEUS`)
    /// plus any external WGSL packs found in `external_dirs` (e.g. `./shaders/`).
    pub fn discover(external_dirs: &[&Path], preferred_id: &str) -> Self {
        let mut packs: Vec<Box<dyn ShaderPack>> = vec![
            Box::new(VanillaPack),
            Box::new(BslPack),
            Box::new(ComplementaryPack),
            Box::new(SeusCinematicPack),
        ];

        for dir in external_dirs {
            if let Ok(entries) = std::fs::read_dir(dir) {
                let mut subdirs: Vec<_> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                subdirs.sort();
                for sub in subdirs {
                    if let Some(custom) = CustomWgslPack::load_from_dir(&sub) {
                        if !packs.iter().any(|p| p.id().eq_ignore_ascii_case(custom.id())) {
                            println!(
                                "[shaders] loaded external pack \"{}\" from {}",
                                custom.display_name(),
                                sub.display()
                            );
                            packs.push(Box::new(custom));
                        }
                    }
                }
            }
        }

        let active_idx = packs
            .iter()
            .position(|p| p.id().eq_ignore_ascii_case(preferred_id))
            .unwrap_or(0); // Default to Pure Vanilla (index 0) for authentic 26.4.1 sky & 3D blocky clouds.

        Self { packs, active_idx }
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
        self.active_idx = idx;
        Some(self.packs[idx].as_ref())
    }

    pub fn cycle_next(&mut self) -> &dyn ShaderPack {
        self.active_idx = (self.active_idx + 1) % self.packs.len();
        self.packs[self.active_idx].as_ref()
    }
}
