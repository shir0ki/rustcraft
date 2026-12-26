//! Official/third-party Minecraft launcher discovery and unified `assets/` path resolution.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use super::java_runtime::discover_java_executable;

static CONFIGURED_CUSTOM_ASSET_SOURCE: std::sync::OnceLock<std::sync::Mutex<Option<PathBuf>>> =
    std::sync::OnceLock::new();

/// Configure a user-selected local launcher directory or client `.jar` at runtime (read-only).
pub fn set_configured_custom_asset_source(path: Option<PathBuf>) {
    let lock = CONFIGURED_CUSTOM_ASSET_SOURCE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut g) = lock.lock() {
        *g = path;
    }
}

/// Read the currently configured custom launcher directory or client `.jar`, if any.
pub fn configured_custom_asset_source() -> Option<PathBuf> {
    CONFIGURED_CUSTOM_ASSET_SOURCE
        .get()
        .and_then(|m| m.lock().ok().and_then(|g| g.clone()))
}

/// Normalize a user-pasted filesystem path (trims whitespace and surrounding Windows quotes).
pub fn normalize_user_path_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].trim().to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Resolve the single canonical unified game assets root directory.
///
/// Precedence:
/// 1. `RUSTCRAFT_ASSETS_DIR` environment variable (if set and non-empty).
/// 2. `./assets` in the current working directory.
/// 3. `<exe_dir>/assets` ONLY if `./assets` does not exist and `<exe_dir>/assets` exists.
///
/// Discover the user's locally installed official Minecraft launcher directory (read-only):
/// - Windows: `%APPDATA%\.minecraft`
/// - macOS: `~/Library/Application Support/minecraft`
/// - Linux: `~/.minecraft`
pub fn discover_official_minecraft_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let candidate = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join(".minecraft"));

    #[cfg(target_os = "macos")]
    let candidate = std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|v| {
        PathBuf::from(v)
            .join("Library")
            .join("Application Support")
            .join("minecraft")
    });

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let candidate = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join(".minecraft"));

    candidate.filter(|p| p.is_dir())
}

/// Read-only discovery of local Minecraft root directories across official `.minecraft`,
/// PCL2, HMCL, BakaXL, PrismLauncher, MultiMC, Modrinth App, CurseForge, and ATLauncher
/// (plus any user-selected custom source and `RUSTCRAFT_ASSETS_DIR`).
/// Never reads or extracts credentials, accounts, or tokens.
pub fn discover_launcher_minecraft_dirs() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if p.is_dir() && !candidates.contains(&p) {
            candidates.push(p);
        }
    };

    if let Some(custom) = configured_custom_asset_source() {
        if custom.is_dir() {
            push_unique(custom.clone());
            push_unique(custom.join(".minecraft"));
        } else if let Some(parent) = custom.parent() {
            push_unique(parent.to_path_buf());
        }
    }

    if let Some(env_dir) = std::env::var_os("RUSTCRAFT_ASSETS_DIR").filter(|v| !v.is_empty()) {
        push_unique(PathBuf::from(env_dir));
    }

    if let Some(official) = discover_official_minecraft_dir() {
        push_unique(official);
    }

    push_unique(PathBuf::from(".minecraft"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            push_unique(dir.join(".minecraft"));
            push_unique(dir.join("PCL").join(".minecraft"));
            push_unique(dir.join("PCL2").join(".minecraft"));
            push_unique(dir.join("HMCL").join(".minecraft"));
            push_unique(dir.join("BakaXL").join(".minecraft"));
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            let base = PathBuf::from(appdata);
            push_unique(base.join("PCL2").join(".minecraft"));
            push_unique(base.join(".hmcl").join(".minecraft"));
            push_unique(base.join("ModrinthApp").join("meta"));
            push_unique(base.join("ATLauncher"));
            for launcher in ["PrismLauncher", "MultiMC"] {
                let root = base.join(launcher);
                push_unique(root.clone());
                let instances = root.join("instances");
                if let Ok(entries) = fs::read_dir(instances) {
                    for entry in entries.flatten() {
                        push_unique(entry.path().join(".minecraft"));
                        push_unique(entry.path().join("minecraft"));
                    }
                }
            }
        }
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            let base = PathBuf::from(profile);
            push_unique(base.join("curseforge").join("minecraft").join("Install"));
        }
    }

    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        let app_support = PathBuf::from(home)
            .join("Library")
            .join("Application Support");
        push_unique(app_support.join("hmcl").join(".minecraft"));
        push_unique(app_support.join("ModrinthApp").join("meta"));
        let prism = app_support.join("PrismLauncher");
        push_unique(prism.clone());
        let instances = prism.join("instances");
        if let Ok(entries) = fs::read_dir(instances) {
            for entry in entries.flatten() {
                push_unique(entry.path().join(".minecraft"));
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            let base = PathBuf::from(xdg);
            push_unique(base.join("ModrinthApp").join("meta"));
            let prism = base.join("PrismLauncher");
            push_unique(prism.clone());
            if let Ok(entries) = fs::read_dir(prism.join("instances")) {
                for entry in entries.flatten() {
                    push_unique(entry.path().join(".minecraft"));
                }
            }
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            let home_p = PathBuf::from(home);
            push_unique(home_p.join(".hmcl").join(".minecraft"));
            push_unique(
                home_p
                    .join(".local")
                    .join("share")
                    .join("ModrinthApp")
                    .join("meta"),
            );
            for prism in [
                home_p.join(".local").join("share").join("PrismLauncher"),
                home_p
                    .join(".var")
                    .join("app")
                    .join("org.prismlauncher.PrismLauncher")
                    .join("data")
                    .join("PrismLauncher"),
            ] {
                push_unique(prism.clone());
                if let Ok(entries) = fs::read_dir(prism.join("instances")) {
                    for entry in entries.flatten() {
                        push_unique(entry.path().join(".minecraft"));
                    }
                }
            }
        }
    }

    candidates
}

fn jar_contains_minecraft_textures(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return false;
    };
    for i in 0..zip.len() {
        if let Ok(entry) = zip.by_index(i) {
            if entry.name().starts_with("assets/minecraft/textures/block/") {
                return true;
            }
        }
    }
    false
}

fn discover_jar_in_version_dir(dir: &Path) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    if let Some(folder_name) = dir.file_name().and_then(|s| s.to_str()) {
        let same_name = dir.join(format!("{folder_name}.jar"));
        if same_name.is_file() {
            return Some(same_name);
        }
    }
    for common in ["minecraft.jar", "client.jar"] {
        let cand = dir.join(common);
        if cand.is_file() {
            return Some(cand);
        }
    }
    let mut jar_files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
        })
        .collect();
    jar_files.sort();
    for jar in &jar_files {
        if jar_contains_minecraft_textures(jar) {
            return Some(jar.clone());
        }
    }
    jar_files.pop()
}

fn discover_jar_in_versions_dir(versions_dir: &Path) -> Option<PathBuf> {
    if !versions_dir.is_dir() {
        return None;
    }
    let exact = versions_dir
        .join(rc_data::VANILLA_VERSION)
        .join(format!("{}.jar", rc_data::VANILLA_VERSION));
    if exact.is_file() {
        return Some(exact);
    }
    let mut jars: Vec<(u8, String, PathBuf)> = fs::read_dir(versions_dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let dir = entry.path();
            if !dir.is_dir() {
                return None;
            }
            let ver = entry.file_name().to_str()?.to_owned();
            let jar = discover_jar_in_version_dir(&dir)?;
            let rank = if ver == rc_data::VANILLA_VERSION {
                3
            } else if ver.starts_with("26.4") {
                2
            } else if jar
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == format!("{ver}.jar"))
            {
                1
            } else {
                0
            };
            Some((rank, ver, jar))
        })
        .collect();
    jars.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    jars.pop().map(|(_, _, p)| p)
}

fn discover_jar_in_prism_libraries(root: &Path) -> Option<PathBuf> {
    let mc_lib = root
        .join("libraries")
        .join("com")
        .join("mojang")
        .join("minecraft");
    if !mc_lib.is_dir() {
        return None;
    }
    let mut jars: Vec<(bool, String, PathBuf)> = fs::read_dir(&mc_lib)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let dir = entry.path();
            if !dir.is_dir() {
                return None;
            }
            let ver = entry.file_name().to_str()?.to_owned();
            let client_jar = dir.join(format!("minecraft-{ver}-client.jar"));
            if client_jar.is_file() {
                return Some((ver.starts_with("26.4"), ver, client_jar));
            }
            let fallback = discover_jar_in_version_dir(&dir)?;
            Some((ver.starts_with("26.4"), ver, fallback))
        })
        .collect();
    jars.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    jars.pop().map(|(_, _, p)| p)
}

/// Universal read-only discovery of a Minecraft client JAR from any official or unofficial launcher path.
pub fn discover_client_jar_in_path(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jar") || e.eq_ignore_ascii_case("zip"))
        {
            return Some(path.to_path_buf());
        }
        return None;
    }
    if !path.is_dir() {
        return None;
    }
    for name in ["minecraft.jar", "client.jar"] {
        let cand = path.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if let Some(jar) = discover_jar_in_versions_dir(&path.join("versions")) {
        return Some(jar);
    }
    let nested_mc = path.join(".minecraft");
    if nested_mc.is_dir() {
        if let Some(jar) = discover_jar_in_versions_dir(&nested_mc.join("versions")) {
            return Some(jar);
        }
        if let Some(jar) = discover_jar_in_prism_libraries(&nested_mc) {
            return Some(jar);
        }
    }
    if let Some(jar) = discover_jar_in_prism_libraries(path) {
        return Some(jar);
    }
    for sub in ["meta", "Install", "minecraft"] {
        let sub_dir = path.join(sub);
        if sub_dir.is_dir() {
            if let Some(jar) = discover_jar_in_versions_dir(&sub_dir.join("versions")) {
                return Some(jar);
            }
            if let Some(jar) = discover_jar_in_prism_libraries(&sub_dir) {
                return Some(jar);
            }
        }
    }
    discover_jar_in_version_dir(path)
}

/// Read-only discovery of a vanilla client JAR inside an official or unofficial launcher directory.
pub fn discover_official_client_jar(mc_dir: &Path) -> Option<PathBuf> {
    discover_client_jar_in_path(mc_dir)
}

/// N31 (v200): Zero-copy virtual path index for official Minecraft `assets/indexes/<ver>.json`
/// mapping e.g. `"minecraft/sounds/block/stone/hit1.ogg"` -> `assets/objects/<hash[0..2]>/<hash>`.
#[derive(Clone, Debug, Default)]
pub struct AssetObjectIndex {
    objects_root: PathBuf,
    entries: std::collections::HashMap<String, String>,
}

impl AssetObjectIndex {
    fn discover_from_dir(assets_dir: &Path) -> Self {
        let indexes_dir = assets_dir.join("indexes");
        let objects_root = assets_dir.join("objects");
        let mut candidates: Vec<PathBuf> = fs::read_dir(&indexes_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        candidates.sort();
        // Pick the latest versioned index JSON (lexicographically highest, e.g. 26.json / 19.json)
        let mut entries = std::collections::HashMap::new();
        if let Some(latest) = candidates.pop() {
            if let Ok(raw) = fs::read_to_string(&latest) {
                if let Ok(parsed) = rc_data::sounds::parse_asset_index_objects(&raw) {
                    entries.reserve(parsed.len());
                    for (k, v) in parsed {
                        entries.insert(k, v);
                    }
                }
            }
        }
        Self {
            objects_root,
            entries,
        }
    }

    /// Discover the newest `indexes/*.json` under local `assets_root`, falling back read-only
    /// to `<official_mc_dir>/assets/{indexes,objects}` when local assets have no index.
    pub fn discover_with_mc_dir(assets_root: &Path, official_mc_dir: Option<&Path>) -> Self {
        let local = Self::discover_from_dir(assets_root);
        if !local.entries.is_empty() {
            return local;
        }
        if let Some(mc_dir) = official_mc_dir {
            let official_assets = mc_dir.join("assets");
            let official = Self::discover_from_dir(&official_assets);
            if !official.entries.is_empty() {
                return official;
            }
        }
        local
    }

    /// Discover the newest `assets/indexes/*.json` under `assets_root`, any user-selected
    /// custom launcher path (including ancestors of a selected version/jar), or locally installed
    /// launcher directories (`.minecraft`, PCL2, HMCL, BakaXL, PrismLauncher, Modrinth; read-only).
    pub fn discover(assets_root: &Path) -> Self {
        let local = Self::discover_from_dir(assets_root);
        if !local.entries.is_empty() {
            return local;
        }
        let local_nested = Self::discover_from_dir(&assets_root.join("assets"));
        if !local_nested.entries.is_empty() {
            return local_nested;
        }
        if let Some(custom) = configured_custom_asset_source() {
            let start = if custom.is_dir() {
                custom
            } else {
                custom.parent().map(Path::to_path_buf).unwrap_or(custom)
            };
            let mut cur: Option<&Path> = Some(start.as_path());
            for _ in 0..4 {
                let Some(dir) = cur else { break };
                for probe in [
                    dir.join("assets"),
                    dir.join(".minecraft").join("assets"),
                    dir.join("meta").join("assets"),
                    dir.to_path_buf(),
                ] {
                    let found = Self::discover_from_dir(&probe);
                    if !found.entries.is_empty() {
                        return found;
                    }
                }
                cur = dir.parent();
            }
        }
        for dir in discover_launcher_minecraft_dirs() {
            for probe in [
                dir.join("assets"),
                dir.join(".minecraft").join("assets"),
                dir.join("meta").join("assets"),
                dir.clone(),
            ] {
                let found = Self::discover_from_dir(&probe);
                if !found.entries.is_empty() {
                    return found;
                }
            }
        }
        local
    }

    pub(super) fn entry_keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(|s| s.as_str())
    }

    /// Resolve a virtual asset path (e.g. `"minecraft/sounds/dig/stone1.ogg"` or `"minecraft/sounds.json"`)
    /// to its on-disk hashed object path without copying any bytes.
    pub fn resolve(&self, virtual_path: &str) -> Option<PathBuf> {
        let key = virtual_path.trim_start_matches('/');
        let hash = self.entries.get(key)?;
        if hash.len() < 4 {
            return None;
        }
        let path = self.objects_root.join(&hash[0..2]).join(hash);
        if path.is_file() { Some(path) } else { None }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub fn unified_assets_root() -> PathBuf {
    if let Ok(env_dir) = std::env::var("RUSTCRAFT_ASSETS_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let cwd_assets = PathBuf::from("assets");
    if cwd_assets.is_dir() {
        return cwd_assets;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let exe_assets = dir.join("assets");
            if exe_assets.is_dir() {
                return exe_assets;
            }
        }
    }
    cwd_assets
}

/// Ensure the canonical unified directory layout exists (`assets/`, `assets/server/`,
/// `assets/sounds/`, `assets/sounds/music/`).
pub fn ensure_unified_layout(root: &Path) {
    let _ = fs::create_dir_all(root);
    let _ = fs::create_dir_all(root.join("server"));
    let _ = fs::create_dir_all(root.join("sounds").join("music"));
    let _ = fs::create_dir_all(root.join("indexes"));
    let _ = fs::create_dir_all(root.join("objects"));
}

/// Resolve the vanilla client texture JAR with explicit precedence (zero download, zero copy):
/// 1. Explicit `cli_override` path.
/// 2. Local `assets/minecraft.jar`, then `assets/client.jar`.
/// 3. Read-only fallback to `<official_mc_dir>/versions/<ver>/<ver>.jar`.
pub fn resolve_textures_jar_with_mc_dir(
    root: &Path,
    cli_override: Option<&Path>,
    official_mc_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = cli_override {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Some(env_jar) = std::env::var_os("RUSTCRAFT_MC_JAR").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(env_jar);
        if p.is_file() {
            return Some(p);
        }
    }
    for name in ["minecraft.jar", "client.jar"] {
        let candidate = root.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(mc_dir) = official_mc_dir {
        if let Some(jar) = discover_official_client_jar(mc_dir) {
            return Some(jar);
        }
    }
    None
}

/// Resolve the vanilla client texture JAR from CLI override, `RUSTCRAFT_MC_JAR`, local `assets/`,
/// or locally installed launcher directories (official `.minecraft`, PCL2, HMCL, PrismLauncher;
/// strictly read-only, zero download, zero copy).
pub fn resolve_textures_jar(root: &Path, cli_override: Option<&Path>) -> Option<PathBuf> {
    if let Some(found) = resolve_textures_jar_with_mc_dir(root, cli_override, None) {
        return Some(found);
    }
    if let Some(custom) = configured_custom_asset_source() {
        if let Some(jar) = discover_client_jar_in_path(&custom) {
            return Some(jar);
        }
    }
    if let Some(jar) = discover_client_jar_in_path(root) {
        return Some(jar);
    }
    for dir in discover_launcher_minecraft_dirs() {
        if let Some(jar) = discover_client_jar_in_path(&dir) {
            return Some(jar);
        }
    }
    None
}

/// Resolve the local Java singleplayer server JAR strictly inside `assets/server/`.
pub fn resolve_server_jar(root: &Path) -> Option<PathBuf> {
    let server_dir = root.join("server");
    for name in ["server.jar", "minecraft_server.jar"] {
        let candidate = server_dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Ensure `assets/blocks.json` AND `assets/registries.json` exist by running Mojang's official
/// data generator (`net.minecraft.data.Main --reports`) against `assets/server/server.jar` once
/// when either file is absent.
/// Prevents Singleplayer / Vanilla 26.4.1 servers from rendering unknown block states as void
/// or mis-mapping static `minecraft:item` / `minecraft:attribute` protocol IDs.
pub fn ensure_vanilla_blocks_json(assets_root: &Path) -> Option<PathBuf> {
    let target = assets_root.join("blocks.json");
    let reg_target = assets_root.join("registries.json");
    let blocks_ok = target.is_file()
        && std::fs::metadata(&target)
            .map(|m| m.len() > 100_000)
            .unwrap_or(false);
    let registries_ok = reg_target.is_file()
        && std::fs::metadata(&reg_target)
            .map(|m| m.len() > 50_000)
            .unwrap_or(false);
    if blocks_ok && registries_ok {
        return Some(target);
    }
    let server_jar = assets_root.join("server").join("server.jar");
    if !server_jar.is_file() {
        return blocks_ok.then_some(target);
    }
    let abs_root = std::fs::canonicalize(assets_root).unwrap_or_else(|_| assets_root.to_path_buf());
    let out_dir = abs_root.join("reports_gen");
    let _ = std::fs::create_dir_all(&out_dir);
    let java_bin = discover_java_executable(assets_root)
        .map(|(p, _)| p)
        .unwrap_or_else(|| PathBuf::from("java"));
    log::info!("[assets] generating official Vanilla blocks.json & registries.json from server.jar...");
    let mut cmd = std::process::Command::new(&java_bin);
    cmd.current_dir(abs_root.join("server"))
        .args([
            "-DbundlerMainClass=net.minecraft.data.Main",
            "-jar",
            "server.jar",
            "--reports",
            "--output",
            &out_dir.to_string_lossy(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let status = cmd.status();
    if status.map(|s| s.success()).unwrap_or(false) {
        let gen_reg = out_dir.join("reports").join("registries.json");
        if gen_reg.is_file() {
            if std::fs::copy(&gen_reg, &reg_target).is_ok() {
                log::info!("[assets] generated {}", reg_target.display());
            }
        }
        let generated = out_dir.join("reports").join("blocks.json");
        if generated.is_file() && std::fs::copy(&generated, &target).is_ok() {
            log::info!("[assets] generated {}", target.display());
            let _ = std::fs::remove_dir_all(&out_dir);
            return Some(target);
        }
    }
    let _ = std::fs::remove_dir_all(&out_dir);
    blocks_ok.then_some(target)
}

/// Zero-dependency parser for Mojang's `reports/registries.json` that extracts a dense
/// `protocol_id -> resource_name` table for a given top-level static registry (e.g.
/// `"minecraft:item"` or `"minecraft:attribute"`).
/// Strictly matches depth-1 top-level keys so nested entries like `"minecraft:item"` inside
/// `"minecraft:entity_type"` never hijack the `"minecraft:item"` registry lookup.
pub fn parse_vanilla_registry_table(json_text: &str, registry_key: &str) -> Vec<String> {
    let jb = json_text.as_bytes();
    let mut reg_val_start: Option<usize> = None;
    let mut i = 0usize;
    let mut depth: i32 = 0;
    let mut in_str = false;
    let mut escaped = false;
    while i < jb.len() {
        let ch = jb[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == b'\\' {
                escaped = true;
            } else if ch == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match ch {
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                i += 1;
            }
            b'"' if depth == 1 => {
                let key_start = i + 1;
                i += 1;
                while i < jb.len() {
                    if jb[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if jb[i] == b'"' {
                        break;
                    }
                    i += 1;
                }
                let key = &json_text[key_start..i.min(jb.len())];
                i = (i + 1).min(jb.len());
                // Skip whitespace and ':'
                while i < jb.len() && jb[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < jb.len() && jb[i] == b':' {
                    i += 1;
                    while i < jb.len() && jb[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    if key == registry_key {
                        reg_val_start = Some(i);
                        break;
                    }
                }
            }
            b'"' => {
                in_str = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    let Some(val_start) = reg_val_start else {
        return Vec::new();
    };
    let rest = &json_text[val_start..];
    let Some(entries_rel) = rest.find("\"entries\"") else {
        return Vec::new();
    };
    let after_entries = &rest[entries_rel + "\"entries\"".len()..];
    let Some(open_rel) = after_entries.find('{') else {
        return Vec::new();
    };
    let bytes = after_entries[open_rel..].as_bytes();
    let mut depth: i32 = 0;
    let mut i = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    let mut end_idx = bytes.len();
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end_idx = i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    let block = &after_entries[open_rel..open_rel + end_idx];
    let mut pairs: Vec<(usize, String)> = Vec::new();
    let mut max_id = 0usize;
    let mut scan = 0usize;
    let b = block.as_bytes();
    let mut cur_depth: i32 = 0;
    let mut in_str_outer = false;
    let mut esc_outer = false;
    while scan < b.len() {
        let ch = b[scan];
        if in_str_outer {
            if esc_outer {
                esc_outer = false;
            } else if ch == b'\\' {
                esc_outer = true;
            } else if ch == b'"' {
                in_str_outer = false;
            }
            scan += 1;
            continue;
        }
        match ch {
            b'{' => {
                cur_depth += 1;
                scan += 1;
            }
            b'}' => {
                cur_depth -= 1;
                scan += 1;
            }
            b'"' if cur_depth == 1 => {
                let start = scan + 1;
                scan += 1;
                while scan < b.len() {
                    if b[scan] == b'\\' {
                        scan = (scan + 2).min(b.len());
                        continue;
                    }
                    if b[scan] == b'"' {
                        break;
                    }
                    scan += 1;
                }
                let key_name = &block[start..scan.min(b.len())];
                scan = (scan + 1).min(b.len());
                // Skip whitespace and ':' to reach the entry's value object `{...}`
                while scan < b.len() && b[scan].is_ascii_whitespace() {
                    scan += 1;
                }
                if scan < b.len() && b[scan] == b':' {
                    scan += 1;
                    while scan < b.len() && b[scan].is_ascii_whitespace() {
                        scan += 1;
                    }
                }
                if scan < b.len() && b[scan] == b'{' {
                    let obj_start = scan;
                    let mut obj_depth: i32 = 0;
                    let mut obj_in_str = false;
                    let mut obj_esc = false;
                    let mut obj_end = b.len();
                    let mut k = obj_start;
                    while k < b.len() {
                        let c = b[k];
                        if obj_in_str {
                            if obj_esc {
                                obj_esc = false;
                            } else if c == b'\\' {
                                obj_esc = true;
                            } else if c == b'"' {
                                obj_in_str = false;
                            }
                        } else {
                            match c {
                                b'"' => obj_in_str = true,
                                b'{' => obj_depth += 1,
                                b'}' => {
                                    obj_depth -= 1;
                                    if obj_depth == 0 {
                                        obj_end = k + 1;
                                        break;
                                    }
                                }
                                _ => {}
                            }
                        }
                        k += 1;
                    }
                    let obj_slice = &block[obj_start..obj_end];
                    if let Some(pid_rel) = obj_slice.find("\"protocol_id\"") {
                        let after_pid = &obj_slice[pid_rel + "\"protocol_id\"".len()..];
                        if let Some(colon) = after_pid.find(':') {
                            let num_str = after_pid[colon + 1..].trim_start();
                            let digits: String = num_str
                                .chars()
                                .take_while(|c| c.is_ascii_digit())
                                .collect();
                            if let Ok(pid) = digits.parse::<usize>() {
                                if pid < 65_536 {
                                    max_id = max_id.max(pid);
                                    pairs.push((pid, key_name.to_owned()));
                                }
                            }
                        }
                    }
                    scan = obj_end;
                }
            }
            b'"' => {
                in_str_outer = true;
                scan += 1;
            }
            _ => scan += 1,
        }
    }
    if pairs.is_empty() {
        return Vec::new();
    }
    let mut out = vec![String::new(); max_id + 1];
    for (pid, name) in pairs {
        out[pid] = name;
    }
    out
}

/// Load a static Vanilla protocol registry table from `assets/registries.json` if present.
pub fn load_vanilla_registry_table(assets_root: &Path, registry_key: &str) -> Vec<String> {
    let path = assets_root.join("registries.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    parse_vanilla_registry_table(&text, registry_key)
}
