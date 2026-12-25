//! Cross-platform OS path discovery & environment integration.

use std::path::PathBuf;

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
        return Some(PathBuf::from(
            "/sdcard/Android/data/com.rustcraft.client/files",
        ));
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
///
/// N48 (v217): Detect whether the executable is running inside a read-only macOS `.app` bundle.
pub fn is_macos_app_bundle() -> bool {
    std::env::current_exe()
        .ok()
        .is_some_and(|p| p.to_string_lossy().contains(".app/Contents/"))
}

pub fn resolve_save_path() -> PathBuf {
    if is_macos_app_bundle() {
        if let Some(dir) = user_data_dir() {
            let _ = std::fs::create_dir_all(&dir);
            return dir.join("rustcraft.world");
        }
    }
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
