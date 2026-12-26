//! Local Java Minecraft Server Backend & Singleplayer World Manager.
//!
//! Singleplayer worlds live inside `assets/server/worlds/<folder>/` and are
//! bound directly to the local Java Minecraft server (`assets/server/server.jar`):
//! - N53: Discovers Java 21+ (`assets/jre/` > `JAVA_HOME` > `PATH` > OS JVM dirs).
//! - N55: Auto-tunes JVM memory (`-Xms512M -Xmx2G/3G`) + Generational ZGC (with G1GC fallback),
//!   optimizes `server.properties` (`network-compression-threshold=-1`, `view-distance`,
//!   `pause-when-empty-seconds=0`, `spawn-protection=0`), and parses `Preparing spawn area: XX%`.
//! - N56: Kernel-level anti-orphan guard (Win32 Job Object `KILL_ON_JOB_CLOSE` / Linux `PR_SET_PDEATHSIG`)
//!   + graceful `"save-all\nstop\n"` up to 4.0s.
//! - N57: World manager (64x64 `icon.png`, rename, ZIP backup, open folder, re-create, stale lock check).
//! - N58: Zero-copy TCP LAN forwarder `0.0.0.0:<lan_port> -> 127.0.0.1:<sidecar_port>` + `224.0.2.60:4445`
//!   multicast broadcaster + dynamic `/op` & `/gamemode` console commands without restarting `server.jar`.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rc_assets::source::IntegrityReport;

pub use crate::world_mode::WorldGameMode;

/// Vanilla Singleplayer Difficulty for local Java server world creation.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum WorldDifficulty {
    Peaceful,
    Easy,
    Normal,
    Hard,
}

impl WorldDifficulty {
    pub fn cycle(self) -> Self {
        match self {
            Self::Peaceful => Self::Easy,
            Self::Easy => Self::Normal,
            Self::Normal => Self::Hard,
            Self::Hard => Self::Peaceful,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Peaceful => "和平",
            Self::Easy => "简单",
            Self::Normal => "普通",
            Self::Hard => "困难",
        }
    }

    pub fn server_prop(self) -> &'static str {
        match self {
            Self::Peaceful => "peaceful",
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "peaceful" => Self::Peaceful,
            "easy" => Self::Easy,
            "hard" => Self::Hard,
            _ => Self::Normal,
        }
    }
}

/// Configuration for creating or launching a Singleplayer world backed by the local Java server.
#[derive(Clone, Debug)]
pub struct LocalWorldConfig {
    pub display_name: String,
    pub folder_name: String,
    pub gamemode: WorldGameMode,
    pub difficulty: WorldDifficulty,
    pub allow_cheats: bool,
    pub seed: String,
}

impl Default for LocalWorldConfig {
    fn default() -> Self {
        Self {
            display_name: "新的世界".to_owned(),
            folder_name: "new_world".to_owned(),
            gamemode: WorldGameMode::Survival,
            difficulty: WorldDifficulty::Normal,
            allow_cheats: false,
            seed: String::new(),
        }
    }
}

/// Saved world metadata displayed in the Vanilla-style Singleplayer World Selection screen.
#[derive(Clone, Debug)]
pub struct LocalWorldSummary {
    pub config: LocalWorldConfig,
    pub has_level_dat: bool,
    pub last_played: String,
    pub version: String,
    pub has_icon_png: bool,
    pub icon_path: PathBuf,
}

/// Sanitize a user-entered world display name into a safe filesystem folder name under `assets/server/worlds/`.
pub fn sanitize_world_folder(display_name: &str, worlds_dir: &Path) -> String {
    let mut base: String = display_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    base = base.trim_matches('_').to_owned();
    if base.len() > 64 {
        base.truncate(64);
        base = base.trim_end_matches('_').to_owned();
    }
    if base.is_empty() || is_windows_reserved_name(&base) {
        base = if base.is_empty() {
            "world".to_owned()
        } else {
            format!("world_{base}")
        };
    }
    let mut candidate = base.clone();
    let mut suffix = 1u32;
    while worlds_dir.join(&candidate).exists() {
        candidate = format!("{base}_{suffix}");
        suffix += 1;
    }
    candidate
}

fn format_unix_ymd_hm(unix_secs: u64) -> String {
    let days_since_epoch = (unix_secs / 86_400) as i64;
    let secs_of_day = unix_secs % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    // Howard Hinnant civil-from-days algorithm
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}/{m:02}/{d:02} {hour:02}:{minute:02}")
}

/// List all existing local Singleplayer worlds stored under `assets/server/worlds/`.
pub fn list_local_worlds(assets_root: &Path) -> Vec<LocalWorldSummary> {
    let worlds_dir = assets_root.join("server").join("worlds");
    let Ok(entries) = fs::read_dir(&worlds_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let folder_name = entry.file_name().to_string_lossy().to_string();
        let has_level_dat = path.join("level.dat").is_file();
        let meta_path = path.join("world_meta.json");
        let cfg = if let Ok(raw) = fs::read_to_string(&meta_path) {
            parse_world_meta(&raw, &folder_name)
        } else {
            LocalWorldConfig {
                display_name: folder_name.clone(),
                folder_name: folder_name.clone(),
                ..LocalWorldConfig::default()
            }
        };
        let modified_secs = fs::metadata(path.join("level.dat"))
            .or_else(|_| fs::metadata(&meta_path))
            .or_else(|_| fs::metadata(&path))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let last_played = if modified_secs > 0 {
            format_unix_ymd_hm(modified_secs)
        } else {
            "从未游玩".to_owned()
        };
        let icon_path = path.join("icon.png");
        let has_icon_png = icon_path.is_file();
        out.push(LocalWorldSummary {
            config: cfg,
            has_level_dat,
            last_played,
            version: rc_data::VANILLA_VERSION.to_owned(),
            has_icon_png,
            icon_path,
        });
    }
    out.sort_by(|a, b| {
        b.last_played
            .cmp(&a.last_played)
            .then_with(|| a.config.folder_name.cmp(&b.config.folder_name))
    });
    out
}

/// Delete a local Singleplayer world directory from `assets/server/worlds/<folder>`.
pub fn delete_local_world(assets_root: &Path, folder_name: &str) -> Result<(), String> {
    validate_world_folder_name(folder_name)?;
    let target = assets_root.join("server").join("worlds").join(folder_name);
    if target.is_dir() {
        fs::remove_dir_all(&target).map_err(|e| format!("删除世界失败: {e}"))?;
    }
    Ok(())
}

/// N57 (v226): Rename a local world's display name in `world_meta.json`.
pub fn rename_local_world(
    assets_root: &Path,
    folder_name: &str,
    new_display_name: &str,
) -> Result<(), String> {
    validate_world_folder_name(folder_name)?;
    let trimmed = new_display_name.trim();
    if trimmed.is_empty() {
        return Err("世界名称不能为空".to_owned());
    }
    let world_dir = assets_root.join("server").join("worlds").join(folder_name);
    if !world_dir.is_dir() {
        return Err(format!("世界目录不存在: {folder_name}"));
    }
    let meta_path = world_dir.join("world_meta.json");
    let mut cfg = fs::read_to_string(&meta_path)
        .map(|raw| parse_world_meta(&raw, folder_name))
        .unwrap_or_else(|_| LocalWorldConfig {
            display_name: folder_name.to_owned(),
            folder_name: folder_name.to_owned(),
            ..LocalWorldConfig::default()
        });
    cfg.display_name = trimmed.to_owned();
    save_world_meta(&world_dir, &cfg)
}

/// N57 (v226): Build a fresh `LocalWorldConfig` for "Re-Create World" reusing seed, mode, difficulty & cheats.
pub fn recreate_local_world_config(src: &LocalWorldConfig, worlds_dir: &Path) -> LocalWorldConfig {
    let display_name = format!("{} (副本)", src.display_name);
    let folder_name = sanitize_world_folder(&display_name, worlds_dir);
    LocalWorldConfig {
        display_name,
        folder_name,
        gamemode: src.gamemode,
        difficulty: src.difficulty,
        allow_cheats: src.allow_cheats,
        seed: src.seed.clone(),
    }
}

/// N57 (v226): Zip an entire world folder into `backups/<world>-<timestamp>.zip`, returning `(zip_path, bytes)`.
pub fn backup_local_world(assets_root: &Path, folder_name: &str) -> Result<(PathBuf, u64), String> {
    validate_world_folder_name(folder_name)?;
    let world_dir = assets_root.join("server").join("worlds").join(folder_name);
    if !world_dir.is_dir() {
        return Err(format!("世界目录不存在: {folder_name}"));
    }
    let backups_dir = assets_root.parent().unwrap_or(assets_root).join("backups");
    fs::create_dir_all(&backups_dir).map_err(|e| format!("创建 backups/ 失败: {e}"))?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stamp = crate::capture::format_screenshot_filename(ts)
        .trim_end_matches(".png")
        .to_owned();
    let zip_path = backups_dir.join(format!("{folder_name}-{stamp}.zip"));
    let file = File::create(&zip_path).map_err(|e| format!("创建备份文件失败: {e}"))?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    fn walk_and_zip(
        base: &Path,
        dir: &Path,
        depth: usize,
        zw: &mut zip::ZipWriter<File>,
        opts: zip::write::SimpleFileOptions,
    ) -> Result<(), String> {
        if depth > 16 {
            return Ok(());
        }
        let rd = fs::read_dir(dir).map_err(|e| e.to_string())?;
        for ent in rd.flatten() {
            let p = ent.path();
            let Ok(meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel = p
                .strip_prefix(base)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            if meta.is_dir() {
                walk_and_zip(base, &p, depth + 1, zw, opts)?;
            } else if meta.is_file() && !rel.ends_with("session.lock") {
                zw.start_file(rel, opts).map_err(|e| e.to_string())?;
                let mut f = File::open(&p).map_err(|e| e.to_string())?;
                std::io::copy(&mut f, zw).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    let zip_res = walk_and_zip(&world_dir, &world_dir, 0, &mut zw, opts)
        .and_then(|()| zw.finish().map(|_| ()).map_err(|e| format!("写入备份 ZIP 失败: {e}")));
    if let Err(e) = zip_res {
        let _ = fs::remove_file(&zip_path);
        return Err(e);
    }
    let bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
    Ok((zip_path, bytes))
}

/// N57 (v226): Downsample an RGBA frame to 64x64 and persist as `assets/server/worlds/<folder>/icon.png`.
pub fn save_world_icon_64x64(
    assets_root: &Path,
    folder_name: &str,
    rgba: &[u8],
    src_w: u32,
    src_h: u32,
) -> Result<PathBuf, String> {
    validate_world_folder_name(folder_name)?;
    let required_bytes = (src_w as usize)
        .checked_mul(src_h as usize)
        .and_then(|px| px.checked_mul(4));
    if src_w == 0 || src_h == 0 || required_bytes.is_none_or(|req| rgba.len() < req) {
        return Err("无效的帧缓冲区尺寸".to_owned());
    }
    let world_dir = assets_root.join("server").join("worlds").join(folder_name);
    fs::create_dir_all(&world_dir).map_err(|e| e.to_string())?;
    let out_path = world_dir.join("icon.png");

    // Center-square crop + nearest/box downsample to 64x64
    let crop = src_w.min(src_h);
    let ox = (src_w - crop) / 2;
    let oy = (src_h - crop) / 2;
    let mut dst = vec![0u8; 64 * 64 * 4];
    for dy in 0..64u32 {
        let sy = oy + (dy * crop) / 64;
        for dx in 0..64u32 {
            let sx = ox + (dx * crop) / 64;
            let si = ((sy * src_w + sx) as usize) * 4;
            let di = ((dy * 64 + dx) as usize) * 4;
            dst[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
            dst[di + 3] = 255;
        }
    }

    let file = File::create(&out_path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(file, 64, 64);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&dst).map_err(|e| e.to_string())?;
    Ok(out_path)
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn validate_world_folder_name(folder_name: &str) -> Result<(), String> {
    if folder_name.is_empty()
        || folder_name.len() > 128
        || folder_name.contains("..")
        || folder_name.contains('/')
        || folder_name.contains('\\')
        || folder_name.contains('\0')
        || is_windows_reserved_name(folder_name)
    {
        return Err("非法世界目录名".to_owned());
    }
    Ok(())
}

/// N57 (v226): Check for a stale `session.lock` left behind by a previous crashed server and remove it if unlocked.
/// On Unix, probes with non-blocking `flock(LOCK_EX | LOCK_NB)` first and never deletes an actively locked file.
fn check_and_clear_stale_session_lock(world_dir: &Path) -> Result<(), String> {
    let lock_path = world_dir.join("session.lock");
    if !lock_path.is_file() {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        const LOCK_EX: i32 = 2;
        const LOCK_NB: i32 = 4;
        const LOCK_UN: i32 = 8;
        unsafe extern "C" {
            fn flock(fd: i32, operation: i32) -> i32;
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(|e| format!("无法打开 session.lock 进行锁探测: {e}"))?;
        let fd = file.as_raw_fd();
        // SAFETY: `fd` is a valid open descriptor owned by `file`.
        let rc = unsafe { flock(fd, LOCK_EX | LOCK_NB) };
        if rc != 0 {
            return Err("世界正被其他进程占用 (session.lock 持有活跃 flock)".to_owned());
        }
        // SAFETY: `fd` is still open and owned by `file` until `drop(file)` on the next line.
        let _ = unsafe { flock(fd, LOCK_UN) };
        drop(file);
    }
    // Attempting to remove detects active exclusive locks on Windows; on Unix only unlocked stale locks reach here.
    match fs::remove_file(&lock_path) {
        Ok(()) => {
            crate::platform::log_blackbox(
                "INFO",
                &format!("Cleaned stale session.lock in {}", world_dir.display()),
            );
            Ok(())
        }
        Err(e) => Err(format!("世界正被其他进程占用 (session.lock 无法清除): {e}")),
    }
}

fn save_world_meta(world_dir: &Path, cfg: &LocalWorldConfig) -> Result<(), String> {
    fs::create_dir_all(world_dir).map_err(|e| e.to_string())?;
    let esc = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\r', "")
            .replace('\n', "\\n")
    };
    let json = format!(
        "{{\n  \"display_name\": \"{}\",\n  \"folder_name\": \"{}\",\n  \"gamemode\": \"{}\",\n  \"difficulty\": \"{}\",\n  \"allow_cheats\": {},\n  \"seed\": \"{}\"\n}}\n",
        esc(&cfg.display_name),
        esc(&cfg.folder_name),
        cfg.gamemode.as_key(),
        cfg.difficulty.server_prop(),
        cfg.allow_cheats,
        esc(&cfg.seed),
    );
    fs::write(world_dir.join("world_meta.json"), json).map_err(|e| e.to_string())
}

fn parse_world_meta(raw: &str, fallback_folder: &str) -> LocalWorldConfig {
    let parsed = rc_world::json::parse_json_opt(raw);
    let field = |k: &str| -> Option<String> {
        parsed
            .as_ref()?
            .get(k)
            .and_then(rc_world::json::JsonVal::as_str)
            .map(str::to_owned)
    };
    let allow_cheats = parsed
        .as_ref()
        .and_then(|v| v.get("allow_cheats"))
        .and_then(rc_world::json::JsonVal::as_bool)
        .unwrap_or_else(|| raw.contains("\"allow_cheats\": true"));
    LocalWorldConfig {
        display_name: field("display_name").unwrap_or_else(|| fallback_folder.to_owned()),
        folder_name: field("folder_name").unwrap_or_else(|| fallback_folder.to_owned()),
        gamemode: field("gamemode")
            .as_deref()
            .map(WorldGameMode::from_key)
            .unwrap_or(WorldGameMode::Survival),
        difficulty: field("difficulty")
            .as_deref()
            .map(WorldDifficulty::from_key)
            .unwrap_or(WorldDifficulty::Normal),
        allow_cheats,
        seed: field("seed").unwrap_or_default(),
    }
}

/// N55 (v224): Build optimal JVM flags for the local Java 21+ sidecar based on host RAM.
pub fn select_jvm_flags(host_mem_mb: u64, java_major: u32, prefer_zgc: bool) -> Vec<String> {
    let xmx = if host_mem_mb >= 12 * 1024 {
        "-Xmx3G"
    } else {
        "-Xmx2G"
    };
    let mut flags = vec!["-Xms512M".to_owned(), xmx.to_owned()];
    if prefer_zgc && java_major >= 21 {
        flags.push("-XX:+UseZGC".to_owned());
        if java_major < 24 {
            flags.push("-XX:+ZGenerational".to_owned());
        }
    } else {
        flags.push("-XX:+UseG1GC".to_owned());
        flags.push("-XX:MaxGCPauseMillis=25".to_owned());
    }
    flags
}

/// N55 (v224): Probe whether the discovered JVM accepts the chosen GC flags (instant `-version` check).
fn jvm_accepts_flags(java_bin: &Path, gc_flags: &[String]) -> bool {
    let mut cmd = Command::new(java_bin);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.args(gc_flags)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// N55 (v224): Parse `"Preparing spawn area: 68%"` from server stdout into `Some(68)`.
pub fn parse_spawn_progress_pct(line: &str) -> Option<u8> {
    let needle = "Preparing spawn area:";
    let pos = line.find(needle)?;
    let tail = line[pos + needle.len()..].trim();
    let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u8>().ok().map(|v| v.min(100))
}

/// N49 (v218): Global handle to the active local Java server's stdin so the panic hook
/// can send `save-all\nstop\n` to flush and save the Singleplayer world before process termination.
static ACTIVE_SERVER_STDIN: std::sync::OnceLock<
    Mutex<Option<Arc<Mutex<Option<std::process::ChildStdin>>>>>,
> = std::sync::OnceLock::new();

fn active_stdin_slot() -> &'static Mutex<Option<Arc<Mutex<Option<std::process::ChildStdin>>>>> {
    ACTIVE_SERVER_STDIN.get_or_init(|| Mutex::new(None))
}

/// N49/N56 (v218/v225): Emergency graceful shutdown called from `std::panic::set_hook`.
/// Uses `try_lock()` so panicking while holding either mutex never deadlocks.
pub fn emergency_stop_active_server() -> bool {
    let maybe_stdin = active_stdin_slot().try_lock().ok().and_then(|g| g.clone());
    if let Some(stdin_arc) = maybe_stdin {
        if let Ok(mut guard) = stdin_arc.try_lock() {
            if let Some(stdin) = guard.as_mut() {
                let _ = stdin.write_all(b"save-all\nstop\n");
                let _ = stdin.flush();
                drop(guard);
                thread::sleep(Duration::from_millis(600));
                return true;
            }
        }
    }
    false
}

/// N58 (v227): Zero-copy TCP forwarder (`0.0.0.0:<lan_port> -> 127.0.0.1:<sidecar_port>`)
/// paired with the `224.0.2.60:4445` UDP multicast announcer.
struct LanProxyBridge {
    stop_flag: Arc<AtomicBool>,
    lan_port: u16,
    broadcaster: rc_proto::lan_discovery::JavaLanBroadcaster,
    accept_thread: Option<thread::JoinHandle<()>>,
}

impl LanProxyBridge {
    fn start(sidecar_port: u16, requested_port: Option<u16>, motd: String) -> Result<Self, String> {
        let bind_port = requested_port.unwrap_or(0);
        let listener = TcpListener::bind(("0.0.0.0", bind_port))
            .map_err(|e| format!("无法监听局域网端口 {bind_port}: {e}"))?;
        let lan_port = listener
            .local_addr()
            .map_err(|e| format!("无法获取局域网监听端口: {e}"))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("配置局域网监听失败: {e}"))?;

        const MAX_LAN_PROXY_CONNS: usize = 32;
        struct ConnPermit(Arc<std::sync::atomic::AtomicUsize>);
        impl Drop for ConnPermit {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::AcqRel);
            }
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop_flag);
        let active_conns = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let backend_addr: SocketAddr = ([127, 0, 0, 1], sidecar_port).into();

        let accept_thread = thread::Builder::new()
            .name("rc-lan-tcp-forward".to_owned())
            .spawn(move || {
                while !stop_c.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((client_stream, _peer)) => {
                            let prev = active_conns.fetch_add(1, Ordering::AcqRel);
                            if prev >= MAX_LAN_PROXY_CONNS {
                                active_conns.fetch_sub(1, Ordering::AcqRel);
                                drop(client_stream);
                                continue;
                            }
                            let permit = ConnPermit(Arc::clone(&active_conns));
                            let _ = client_stream.set_nonblocking(false);
                            let _ = client_stream.set_nodelay(true);
                            if let Ok(server_stream) =
                                TcpStream::connect_timeout(&backend_addr, Duration::from_secs(3))
                            {
                                let _ = server_stream.set_nodelay(true);
                                if let (Ok(mut c_read), Ok(mut s_write)) =
                                    (client_stream.try_clone(), server_stream.try_clone())
                                {
                                    let _ = thread::Builder::new()
                                        .name("rc-lan-c2s".to_owned())
                                        .spawn(move || {
                                            let _ = std::io::copy(&mut c_read, &mut s_write);
                                            let _ = s_write.shutdown(std::net::Shutdown::Write);
                                        });
                                }
                                let mut s_read = server_stream;
                                let mut c_write = client_stream;
                                let _ = thread::Builder::new().name("rc-lan-s2c".to_owned()).spawn(
                                    move || {
                                        let _permit = permit;
                                        let _ = std::io::copy(&mut s_read, &mut c_write);
                                        let _ = c_write.shutdown(std::net::Shutdown::Write);
                                    },
                                );
                            }
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => {
                            thread::sleep(Duration::from_millis(50));
                        }
                    }
                }
            })
            .ok();

        let broadcaster = rc_proto::lan_discovery::JavaLanBroadcaster::start(motd, lan_port);
        Ok(Self {
            stop_flag,
            lan_port,
            broadcaster,
            accept_thread,
        })
    }

    fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.broadcaster.stop();
        if let Some(h) = self.accept_thread.take() {
            let _ = h.join();
        }
    }
}

impl Drop for LanProxyBridge {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Running handle to the local Singleplayer Java server process.
pub struct LocalJavaServer {
    child: Child,
    shared_stdin: Arc<Mutex<Option<std::process::ChildStdin>>>,
    _job_guard: Option<crate::platform::SidecarJobGuard>,
    lan_bridge: Option<LanProxyBridge>,
    pub host: String,
    pub port: u16,
    pub server_dir: PathBuf,
    pub world_name: String,
    pub folder_name: String,
    ready: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    spawn_progress_pct: Arc<AtomicU8>,
    last_error: Arc<Mutex<Option<String>>>,
    last_log_line: Arc<Mutex<String>>,
}

impl LocalJavaServer {
    /// Start local Java server with default view distance (10).
    pub fn start_world(
        assets_root: &Path,
        world_cfg: &LocalWorldConfig,
    ) -> Result<(Self, IntegrityReport), String> {
        Self::start_world_with_view_distance(assets_root, world_cfg, 10)
    }

    /// N53/N55/N56/N57: Verify integrity, check stale locks, auto-tune JVM memory + Generational ZGC,
    /// optimize `server.properties` with linked `view-distance`, attach OS anti-orphan guard, and boot.
    pub fn start_world_with_view_distance(
        assets_root: &Path,
        world_cfg: &LocalWorldConfig,
        view_distance: u32,
    ) -> Result<(Self, IntegrityReport), String> {
        let report = rc_assets::source::verify_game_assets_integrity(assets_root);
        if !report.can_boot_local_server() {
            let details: Vec<String> = report
                .issues
                .iter()
                .map(|i| format!("[{}] {}", i.relative_path, i.detail))
                .collect();
            return Err(format!(
                "无法启动本地 Java 单人服务端:\n{}",
                details.join("\n")
            ));
        }

        let server_jar = report
            .server_jar
            .clone()
            .ok_or_else(|| "缺少 assets/server/server.jar".to_owned())?;
        validate_world_folder_name(&world_cfg.folder_name)?;

        let server_dir = assets_root.join("server");
        let world_dir = server_dir.join("worlds").join(&world_cfg.folder_name);
        check_and_clear_stale_session_lock(&world_dir)?;
        save_world_meta(&world_dir, world_cfg)?;

        let port = allocate_free_local_port()?;
        ensure_singleplayer_server_config_with_view_distance(
            &server_dir,
            port,
            world_cfg,
            view_distance,
        )?;

        let (java_bin, java_major) = rc_assets::source::discover_java_executable(assets_root)
            .ok_or_else(|| "未检测到 Java 21+ 运行环境".to_owned())?;
        let host_mem_mb = crate::platform::detect_host_memory_mb();
        let mut jvm_flags = select_jvm_flags(host_mem_mb, java_major, true);
        if !jvm_accepts_flags(&java_bin, &jvm_flags) {
            jvm_flags = select_jvm_flags(host_mem_mb, java_major, false);
        }

        let jar_name = server_jar
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("server.jar");

        let mut cmd = Command::new(&java_bin);
        cmd.current_dir(&server_dir)
            .args(&jvm_flags)
            .args(["-jar", jar_name, "nogui"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        crate::platform::configure_sidecar_parent_death_signal(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("启动 Java 进程失败 ({}): {e}", java_bin.display()))?;
        let job_guard = crate::platform::SidecarJobGuard::attach_child(&child);

        let ready = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        let spawn_progress_pct = Arc::new(AtomicU8::new(0));
        let last_error = Arc::new(Mutex::new(None));
        let last_log_line = Arc::new(Mutex::new("正在初始化 Java 服务端...".to_owned()));

        if let Some(stdout) = child.stdout.take() {
            let ready_c = Arc::clone(&ready);
            let exited_c = Arc::clone(&exited);
            let pct_c = Arc::clone(&spawn_progress_pct);
            let err_c = Arc::clone(&last_error);
            let log_c = Arc::clone(&last_log_line);
            let _ = thread::Builder::new()
                .name("rc-local-java-stdout".to_owned())
                .spawn(move || {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        log::info!("[java-server] {line}");
                        if let Some(pct) = parse_spawn_progress_pct(&line) {
                            pct_c.store(pct, Ordering::Release);
                        }
                        if let Ok(mut lg) = log_c.lock() {
                            *lg = line.clone();
                        }
                        if line.contains("Done (") || line.contains("For help, type \"help\"") {
                            pct_c.store(100, Ordering::Release);
                            ready_c.store(true, Ordering::Release);
                        } else if line.contains("Failed to start the minecraft server")
                            || line.contains("You need to agree to the EULA")
                            || line.contains("FAILED TO BIND TO PORT")
                            || line.contains("java.lang.OutOfMemoryError")
                        {
                            if let Ok(mut guard) = err_c.lock() {
                                *guard = Some(line);
                            }
                        }
                    }
                    exited_c.store(true, Ordering::Release);
                });
        }

        if let Some(stderr) = child.stderr.take() {
            let err_c = Arc::clone(&last_error);
            let _ = thread::Builder::new()
                .name("rc-local-java-stderr".to_owned())
                .spawn(move || {
                    let reader = BufReader::new(stderr);
                    for line in reader.lines().map_while(Result::ok) {
                        log::warn!("[java-server:err] {line}");
                        if line.contains("Exception") || line.contains("Error:") {
                            if let Ok(mut guard) = err_c.lock() {
                                if guard.is_none() {
                                    *guard = Some(line);
                                }
                            }
                        }
                    }
                });
        }

        crate::platform::log_blackbox(
            "INFO",
            &format!(
                "Spawned Java {java_major} sidecar ({}) flags={jvm_flags:?} on 127.0.0.1:{port}",
                server_jar.display()
            ),
        );

        let shared_stdin = Arc::new(Mutex::new(child.stdin.take()));
        if let Ok(mut slot) = active_stdin_slot().lock() {
            *slot = Some(Arc::clone(&shared_stdin));
        }
        Ok((
            Self {
                child,
                shared_stdin,
                _job_guard: job_guard,
                lan_bridge: None,
                host: "127.0.0.1".to_owned(),
                port,
                server_dir,
                world_name: world_cfg.display_name.clone(),
                folder_name: world_cfg.folder_name.clone(),
                ready,
                exited,
                spawn_progress_pct,
                last_error,
                last_log_line,
            },
            report,
        ))
    }

    /// Latest status line emitted by the local Java server (e.g. `Preparing spawn area: 68%`).
    pub fn latest_status(&self) -> String {
        let pct = self.spawn_progress_pct.load(Ordering::Acquire);
        let raw = self
            .last_log_line
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "正在启动本地 Java 服务端...".to_owned());
        if pct > 0 && pct < 100 {
            format!("正在生成出生点区域: {pct}%  ({raw})")
        } else {
            raw
        }
    }

    /// N55 (v224): Parsed `Preparing spawn area: XX%` value (`0..=100`).
    pub fn spawn_progress_pct(&self) -> u8 {
        self.spawn_progress_pct.load(Ordering::Acquire)
    }

    /// Returns `true` strictly after the Java server stdout reports `"Done ("` (or `"For help, type \"help\""`).
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    /// N58 (v227): Send a live command line (e.g. `op Steve`, `defaultgamemode creative`) to the running server stdin.
    pub fn send_console_command(&self, command: &str) -> bool {
        let single_line = command.replace(['\r', '\n'], " ");
        let clean = single_line.trim().trim_start_matches('/');
        if clean.is_empty() {
            return false;
        }
        if let Ok(mut g) = self.shared_stdin.lock() {
            if let Some(stdin) = g.as_mut() {
                let line = format!("{clean}\n");
                if stdin.write_all(line.as_bytes()).is_ok() && stdin.flush().is_ok() {
                    return true;
                }
            }
        }
        false
    }

    /// N58 (v227): Open the running local singleplayer world to LAN without restarting `server.jar`.
    /// Starts zero-copy TCP forwarding `0.0.0.0:<lan_port> -> 127.0.0.1:<sidecar_port>`,
    /// dynamically issues `/defaultgamemode` & `/op`, and broadcasts on `224.0.2.60:4445` every 1.5s.
    pub fn open_to_lan(
        &mut self,
        host_player: &str,
        gamemode: WorldGameMode,
        allow_cheats: bool,
        requested_port: Option<u16>,
    ) -> Result<u16, String> {
        self.close_lan();
        let motd = format!("{host_player} - {}", self.world_name);
        let bridge = LanProxyBridge::start(self.port, requested_port, motd)?;
        let lan_port = bridge.lan_port;
        self.lan_bridge = Some(bridge);

        let _ = self.send_console_command(&format!(
            "defaultgamemode {}",
            gamemode.server_prop_gamemode()
        ));
        if allow_cheats {
            let _ = self.send_console_command(&format!("op {host_player}"));
        }
        crate::platform::log_blackbox(
            "INFO",
            &format!(
                "Opened local world '{}' to LAN on 0.0.0.0:{lan_port} -> 127.0.0.1:{}",
                self.world_name, self.port
            ),
        );
        Ok(lan_port)
    }

    pub fn close_lan(&mut self) {
        if let Some(mut bridge) = self.lan_bridge.take() {
            bridge.stop();
        }
    }

    pub fn lan_port(&self) -> Option<u16> {
        self.lan_bridge.as_ref().map(|b| b.lan_port)
    }

    /// Returns `Some(error)` if the Java server exited prematurely or logged a fatal startup error.
    pub fn check_failed(&mut self) -> Option<String> {
        if let Ok(Some(status)) = self.child.try_wait() {
            self.exited.store(true, Ordering::Release);
            let detail = self
                .last_error
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_else(|| format!("exit status {status}"));
            return Some(format!("本地 Java 服务端意外退出: {detail}"));
        }
        if self.exited.load(Ordering::Acquire) {
            let detail = self
                .last_error
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .unwrap_or_else(|| "进程已终止".to_owned());
            return Some(format!("本地 Java 服务端已停止: {detail}"));
        }
        None
    }

    /// N56 (v225): Gracefully stop the local Java server (`save-all\nstop\n`) waiting up to 4.0s
    /// so the world saves cleanly, stop any active LAN bridge, and kill if unresponsive.
    pub fn stop(&mut self) {
        self.close_lan();
        if let Ok(mut g) = self.shared_stdin.lock() {
            if let Some(stdin) = g.as_mut() {
                let _ = stdin.write_all(b"save-all\nstop\n");
                let _ = stdin.flush();
            }
            *g = None;
        }
        if let Ok(mut slot) = active_stdin_slot().lock() {
            *slot = None;
        }
        for _ in 0..150 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for LocalJavaServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Bind an ephemeral localhost TCP port so local singleplayer never collides with other servers.
pub fn allocate_free_local_port() -> Result<u16, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("无法分配本地端口: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("无法读取本地端口: {e}"))?
        .port();
    drop(listener);
    Ok(port)
}

/// Write `eula.txt` and `server.properties` inside `assets/server/` with default view distance 10.
pub fn ensure_singleplayer_server_config(
    server_dir: &Path,
    port: u16,
    world_cfg: &LocalWorldConfig,
) -> Result<(), String> {
    ensure_singleplayer_server_config_with_view_distance(server_dir, port, world_cfg, 10)
}

/// N55 (v224): Write optimized `eula.txt` and `server.properties` for low-latency loopback Singleplayer.
pub fn ensure_singleplayer_server_config_with_view_distance(
    server_dir: &Path,
    port: u16,
    world_cfg: &LocalWorldConfig,
    view_distance: u32,
) -> Result<(), String> {
    fs::create_dir_all(server_dir).map_err(|e| e.to_string())?;

    let eula_path = server_dir.join("eula.txt");
    if !eula_path.is_file() {
        fs::write(
            &eula_path,
            "# Auto-generated by RustCraft Local Singleplayer Backend\neula=true\n",
        )
        .map_err(|e| e.to_string())?;
    }

    let vd = view_distance.clamp(4, 16);
    let sd = vd.min(10);
    let props_path = server_dir.join("server.properties");
    let props = format!(
        "# RustCraft Local Singleplayer Java Backend\n\
         server-ip=127.0.0.1\n\
         server-port={port}\n\
         online-mode=false\n\
         white-list=false\n\
         enforce-whitelist=false\n\
         network-compression-threshold=-1\n\
         pause-when-empty-seconds=0\n\
         spawn-protection=0\n\
         level-name=worlds/{folder}\n\
         level-seed={seed}\n\
         gamemode={gamemode}\n\
         force-gamemode=false\n\
         hardcore={hardcore}\n\
         difficulty={difficulty}\n\
         enable-command-block={cheats}\n\
         motd=RustCraft Singleplayer - {display}\n\
         max-players=8\n\
         view-distance={vd}\n\
         simulation-distance={sd}\n\
         enforce-secure-profile=false\n",
        folder = world_cfg.folder_name.replace(['\r', '\n'], ""),
        seed = world_cfg.seed.trim().replace(['\r', '\n'], ""),
        gamemode = world_cfg.gamemode.server_prop_gamemode(),
        hardcore = world_cfg.gamemode.is_hardcore(),
        difficulty = world_cfg.difficulty.server_prop(),
        cheats = world_cfg.allow_cheats,
        display = world_cfg.display_name.replace(['\r', '\n'], " "),
    );
    fs::write(&props_path, props).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_valid_ephemeral_port_and_writes_world_bound_config() {
        let port = allocate_free_local_port().expect("port");
        assert!(port > 0);

        let dir = std::env::temp_dir().join(format!("rc_local_srv_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cfg = LocalWorldConfig {
            display_name: "我的生存世界".to_owned(),
            folder_name: "survival_01".to_owned(),
            gamemode: WorldGameMode::Hardcore,
            difficulty: WorldDifficulty::Hard,
            allow_cheats: true,
            seed: "123456789".to_owned(),
        };
        ensure_singleplayer_server_config_with_view_distance(&dir, port, &cfg, 12).unwrap();

        let eula = fs::read_to_string(dir.join("eula.txt")).unwrap();
        assert!(eula.contains("eula=true"));
        let props = fs::read_to_string(dir.join("server.properties")).unwrap();
        assert!(props.contains("server-ip=127.0.0.1"));
        assert!(props.contains(&format!("server-port={port}")));
        assert!(props.contains("network-compression-threshold=-1"));
        assert!(props.contains("pause-when-empty-seconds=0"));
        assert!(props.contains("spawn-protection=0"));
        assert!(props.contains("view-distance=12"));
        assert!(props.contains("level-name=worlds/survival_01"));
        assert!(props.contains("level-seed=123456789"));
        assert!(props.contains("hardcore=true"));
        assert!(props.contains("difficulty=hard"));
        assert!(props.contains("server-ip=127.0.0.1"));
        assert!(props.contains("online-mode=false"));
        assert!(props.contains("white-list=false"));
        assert!(props.contains("enforce-whitelist=false"));
        assert!(props.contains("enforce-whitelist=false"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn n55_selects_zgc_and_parses_spawn_progress() {
        let zgc = select_jvm_flags(16 * 1024, 21, true);
        assert!(zgc.contains(&"-Xmx3G".to_owned()));
        assert!(zgc.contains(&"-XX:+UseZGC".to_owned()));
        assert!(zgc.contains(&"-XX:+ZGenerational".to_owned()));

        let g1 = select_jvm_flags(8 * 1024, 21, false);
        assert!(g1.contains(&"-Xmx2G".to_owned()));
        assert!(g1.contains(&"-XX:+UseG1GC".to_owned()));
        assert!(g1.contains(&"-XX:MaxGCPauseMillis=25".to_owned()));

        assert_eq!(
            parse_spawn_progress_pct("[12:00:01 INFO]: Preparing spawn area: 68%"),
            Some(68)
        );
        assert_eq!(
            parse_spawn_progress_pct("[12:00:02 INFO]: Done (1.23s)!"),
            None
        );
    }

    #[test]
    fn n57_rename_backup_and_icon_roundtrip() {
        let root = std::env::temp_dir().join(format!("rc_world_mgr_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let assets_root = root.join("assets");
        let world_dir = assets_root.join("server").join("worlds").join("test_w");
        let cfg = LocalWorldConfig {
            display_name: "旧名称".to_owned(),
            folder_name: "test_w".to_owned(),
            ..LocalWorldConfig::default()
        };
        save_world_meta(&world_dir, &cfg).unwrap();
        fs::write(world_dir.join("level.dat"), b"dummy").unwrap();

        rename_local_world(&assets_root, "test_w", "新冒险世界").unwrap();
        let worlds = list_local_worlds(&assets_root);
        assert_eq!(worlds.len(), 1);
        assert_eq!(worlds[0].config.display_name, "新冒险世界");

        let rgba = vec![128u8; 128 * 128 * 4];
        let icon_p = save_world_icon_64x64(&assets_root, "test_w", &rgba, 128, 128).unwrap();
        assert!(icon_p.is_file());

        let (zip_path, bytes) = backup_local_world(&assets_root, "test_w").unwrap();
        assert!(zip_path.is_file());
        assert!(bytes > 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn unix_active_flock_session_lock_is_never_deleted() {
        use std::os::unix::io::AsRawFd;
        const LOCK_EX: i32 = 2;
        const LOCK_NB: i32 = 4;
        const LOCK_UN: i32 = 8;
        unsafe extern "C" {
            fn flock(fd: i32, operation: i32) -> i32;
        }
        let dir = std::env::temp_dir().join(format!("rc_flock_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let lock_path = dir.join("session.lock");
        let holder = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .unwrap();
        // SAFETY: `holder` is a valid open file descriptor for the duration of the test.
        assert_eq!(unsafe { flock(holder.as_raw_fd(), LOCK_EX | LOCK_NB) }, 0);

        // With an active flock held, `check_and_clear_stale_session_lock` must error and preserve the file.
        let res = check_and_clear_stale_session_lock(&dir);
        assert!(res.is_err());
        assert!(lock_path.is_file());

        // After releasing the flock, the stale lock file is cleaned up.
        // SAFETY: `holder` is a valid open file descriptor for the duration of the test.
        assert_eq!(unsafe { flock(holder.as_raw_fd(), LOCK_UN) }, 0);
        drop(holder);
        check_and_clear_stale_session_lock(&dir).unwrap();
        assert!(!lock_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
