//! Cross-platform OS path discovery & environment integration for
//! Windows, macOS (Intel & Apple Silicon), and Linux (x86_64 & ARM64).

use std::path::{Path, PathBuf};

/// Human-readable OS + CPU architecture label (e.g. `LINUX/X86_64`, `MACOS/AARCH64`, `WINDOWS/X86_64`).
pub fn platform_label() -> String {
    let os = match std::env::consts::OS {
        "windows" => "WINDOWS",
        "macos" => "MACOS",
        "linux" => "LINUX",
        "android" => "ANDROID",
        other => other,
    };
    let arch = std::env::consts::ARCH.to_ascii_uppercase();
    format!("{os}/{arch}")
}

/// Resolve the OS-native user data directory for RustCraft (`RustCraft` / `rustcraft`).
pub fn user_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return Some(PathBuf::from(appdata).join("RustCraft"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return Some(PathBuf::from(home).join("Library/Application Support/RustCraft"));
        }
    }
    #[cfg(target_os = "android")]
    {
        return Some(PathBuf::from("/sdcard/Android/data/com.rustcraft.client/files"));
    }
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("rustcraft"));
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return Some(PathBuf::from(home).join(".local/share/rustcraft"));
        }
    }
    None
}

/// Resolve the save file path:
/// 1. If portable `./rustcraft.world` exists, use it.
/// 2. If the current working directory is writable (dev / portable zip), use `./rustcraft.world`.
/// 3. Otherwise (e.g. macOS `.app` bundle or read-only `/usr/bin` install), use OS user data dir.
pub fn resolve_save_path() -> PathBuf {
    let portable = PathBuf::from("rustcraft.world");
    if portable.is_file() {
        return portable;
    }
    if let Ok(cwd) = std::env::current_dir() {
        let probe = cwd.join(".rustcraft_write_probe");
        if std::fs::write(&probe, b"").is_ok() {
            let _ = std::fs::remove_file(&probe);
            return portable;
        }
    }
    if let Some(dir) = user_data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        return dir.join("rustcraft.world");
    }
    portable
}

/// Resolve the Minecraft client texture `.jar` strictly from the unified `assets/` directory
/// (`assets/minecraft.jar` or `assets/client.jar`, or explicit CLI override).
/// Never scavenges external launcher directories (`.minecraft`, PrismLauncher, PojavLauncher, etc.).
pub fn discover_minecraft_jar(cli_override: Option<&Path>) -> Option<PathBuf> {
    let root = crate::game_assets::unified_assets_root();
    crate::game_assets::resolve_textures_jar(&root, cli_override)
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
    let unified = crate::game_assets::unified_assets_root();
    let mut candidates = vec![
        unified.join("blocks.json"),
        unified.join("reports").join("blocks.json"),
        unified.join("server").join("generated").join("reports").join("blocks.json"),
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

/// Select the highest-efficiency native GPU backend priority for the current OS:
/// - **macOS**: Metal (native Apple GPU API, lowest overhead on Apple Silicon & Intel)
/// - **Windows**: DirectX 12 primary, with Vulkan fallback
/// - **Linux / BSD**: Vulkan primary, with OpenGL/GLES fallback for older/VM GPUs
///
/// Supports optional override via `--backend <auto|metal|dx12|vulkan|gl>` or `RUSTCRAFT_GPU_BACKEND`.
pub fn preferred_gpu_backends(override_name: Option<&str>) -> Vec<(&'static str, wgpu::Backends)> {
    let env_val = std::env::var("RUSTCRAFT_GPU_BACKEND").ok();
    let requested = override_name
        .or(env_val.as_deref())
        .map(|s| s.trim().to_ascii_lowercase());

    if let Some(req) = requested.as_deref() {
        match req {
            "metal" => return vec![("Metal", wgpu::Backends::METAL)],
            "dx12" | "d3d12" => return vec![("DirectX 12", wgpu::Backends::DX12)],
            "vulkan" | "vk" => return vec![("Vulkan", wgpu::Backends::VULKAN)],
            "gl" | "opengl" | "gles" => return vec![("OpenGL/GLES", wgpu::Backends::GL)],
            _ => {}
        }
    }

    #[cfg(target_os = "macos")]
    {
        vec![("Metal", wgpu::Backends::METAL), ("Vulkan", wgpu::Backends::VULKAN)]
    }
    #[cfg(target_os = "windows")]
    {
        vec![
            ("DirectX 12", wgpu::Backends::DX12),
            ("Vulkan", wgpu::Backends::VULKAN),
            ("OpenGL/GLES", wgpu::Backends::GL),
        ]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        vec![
            ("Vulkan", wgpu::Backends::VULKAN),
            ("OpenGL/GLES", wgpu::Backends::GL),
        ]
    }
}
