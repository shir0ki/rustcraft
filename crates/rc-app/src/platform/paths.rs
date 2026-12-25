//! Cross-platform OS path discovery & environment integration.

use std::path::{Path, PathBuf};

#[allow(unused_imports)]
pub use rc_config::paths::{is_macos_app_bundle, platform_label, resolve_save_path, user_data_dir};

/// Resolve the Minecraft client texture `.jar` (read-only) from explicit CLI override,
/// `RUSTCRAFT_MC_JAR`, unified `assets/` (`RUSTCRAFT_ASSETS_DIR`), or local launcher directories
/// (official `.minecraft`, PCL2, HMCL, PrismLauncher).
pub fn discover_minecraft_jar(cli_override: Option<&Path>) -> Option<PathBuf> {
    let root = crate::assets::source::unified_assets_root();
    crate::assets::source::resolve_textures_jar(&root, cli_override)
}

/// Discover an optional Mojang `reports/blocks.json` state table for 1-to-1 protocol block mapping.
pub fn discover_blocks_json(cli_override: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = cli_override {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(env_p) = std::env::var("RUSTCRAFT_BLOCKS_JSON") {
        let p = PathBuf::from(env_p);
        if p.is_file() {
            return Some(p);
        }
    }
    let unified = crate::assets::source::unified_assets_root();
    let mut candidates = vec![
        unified.join("blocks.json"),
        unified.join("reports").join("blocks.json"),
        unified
            .join("server")
            .join("generated")
            .join("reports")
            .join("blocks.json"),
        PathBuf::from("assets/blocks.json"),
        PathBuf::from("assets/reports/blocks.json"),
        PathBuf::from("reports/blocks.json"),
        PathBuf::from("blocks.json"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join("blocks.json"));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("assets").join("blocks.json"));
                if let Some(grandparent) = parent.parent() {
                    candidates.push(grandparent.join("assets").join("blocks.json"));
                }
            }
        }
    }
    if let Some(data_dir) = user_data_dir() {
        candidates.push(data_dir.join("assets").join("blocks.json"));
    }
    candidates.into_iter().find(|p| p.is_file())
}
