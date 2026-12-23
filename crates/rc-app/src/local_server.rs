//! Local Java Minecraft Server Backend & Singleplayer World Manager.
//!
//! Singleplayer worlds live inside `assets/server/worlds/<folder>/` and are
//! bound directly to the local Java Minecraft server (`assets/server/server.jar`):
//! - Creating a new world writes `world_meta.json` + `server.properties`
//!   (`level-name=worlds/<folder>`, `gamemode`, `hardcore`, `difficulty`, `level-seed`,
//!   `server-ip=127.0.0.1`, `online-mode=false`, ephemeral local port) and launches
//!   `java -Xms512M -Xmx2G -jar server.jar nogui`.
//! - Exiting or returning to the Main Menu cleanly sends `stop\n` so the Java server
//!   saves the world and shuts down with zero orphaned processes.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::game_assets::{self, IntegrityReport};

/// Vanilla Singleplayer Game Mode for local Java server world creation.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum WorldGameMode {
    Survival,
    Creative,
    Hardcore,
}

impl WorldGameMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Survival => Self::Creative,
            Self::Creative => Self::Hardcore,
            Self::Hardcore => Self::Survival,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Survival => "生存",
            Self::Creative => "创造",
            Self::Hardcore => "极限",
        }
    }

    pub fn server_prop_gamemode(self) -> &'static str {
        match self {
            Self::Survival | Self::Hardcore => "survival",
            Self::Creative => "creative",
        }
    }

    pub fn is_hardcore(self) -> bool {
        self == Self::Hardcore
    }

    pub fn as_key(self) -> &'static str {
        match self {
            Self::Survival => "survival",
            Self::Creative => "creative",
            Self::Hardcore => "hardcore",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "creative" => Self::Creative,
            "hardcore" => Self::Hardcore,
            _ => Self::Survival,
        }
    }
}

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
}

/// Sanitize a user-entered world display name into a safe filesystem folder name under `assets/server/worlds/`.
pub fn sanitize_world_folder(display_name: &str, worlds_dir: &Path) -> String {
    let mut base: String = display_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else if c.is_whitespace() {
                '_'
            } else {
                // Keep safe ASCII transliteration placeholder for non-ASCII names
                '_'
            }
        })
        .collect();
    base = base.trim_matches('_').to_owned();
    if base.is_empty() {
        base = "world".to_owned();
    }
    let mut candidate = base.clone();
    let mut suffix = 1u32;
    while worlds_dir.join(&candidate).exists() {
        candidate = format!("{base}_{suffix}");
        suffix += 1;
    }
    candidate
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
                folder_name,
                ..LocalWorldConfig::default()
            }
        };
        out.push(LocalWorldSummary {
            config: cfg,
            has_level_dat,
        });
    }
    out.sort_by(|a, b| a.config.folder_name.cmp(&b.config.folder_name));
    out
}

/// Delete a local Singleplayer world directory from `assets/server/worlds/<folder>`.
pub fn delete_local_world(assets_root: &Path, folder_name: &str) -> Result<(), String> {
    if folder_name.is_empty() || folder_name.contains("..") || folder_name.contains('/') || folder_name.contains('\\') {
        return Err("非法世界目录名".to_owned());
    }
    let target = assets_root.join("server").join("worlds").join(folder_name);
    if target.is_dir() {
        fs::remove_dir_all(&target).map_err(|e| format!("删除世界失败: {e}"))?;
    }
    Ok(())
}

fn save_world_meta(world_dir: &Path, cfg: &LocalWorldConfig) -> Result<(), String> {
    fs::create_dir_all(world_dir).map_err(|e| e.to_string())?;
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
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
    let field = |key: &str| -> Option<String> {
        let pat = format!("\"{key}\"");
        let p = raw.find(&pat)?;
        let rest = &raw[p + pat.len()..];
        let colon = rest.find(':')?;
        let after = &rest[colon + 1..];
        let q1 = after.find('"')?;
        let val = &after[q1 + 1..];
        let q2 = val.find('"')?;
        Some(val[..q2].to_owned())
    };
    LocalWorldConfig {
        display_name: field("display_name").unwrap_or_else(|| fallback_folder.to_owned()),
        folder_name: field("folder_name").unwrap_or_else(|| fallback_folder.to_owned()),
        gamemode: field("gamemode")
            .map(|s| WorldGameMode::from_key(&s))
            .unwrap_or(WorldGameMode::Survival),
        difficulty: field("difficulty")
            .map(|s| WorldDifficulty::from_key(&s))
            .unwrap_or(WorldDifficulty::Normal),
        allow_cheats: raw.contains("\"allow_cheats\": true"),
        seed: field("seed").unwrap_or_default(),
    }
}

/// Running handle to the local Singleplayer Java server process.
pub struct LocalJavaServer {
    child: Child,
    pub host: String,
    pub port: u16,
    pub server_dir: PathBuf,
    pub world_name: String,
    ready: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<String>>>,
    last_log_line: Arc<Mutex<String>>,
}

impl LocalJavaServer {
    /// Verify `assets/server/server.jar` integrity, bind world config into `server.properties`,
    /// and start a local Java server process bound strictly to `127.0.0.1` for Singleplayer.
    pub fn start_world(
        assets_root: &Path,
        world_cfg: &LocalWorldConfig,
    ) -> Result<(Self, IntegrityReport), String> {
        let report = game_assets::verify_game_assets_integrity(assets_root);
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
        if world_cfg.folder_name.is_empty()
            || world_cfg.folder_name.contains("..")
            || world_cfg.folder_name.contains('/')
            || world_cfg.folder_name.contains('\\')
        {
            return Err("非法世界目录名".to_owned());
        }
        let server_dir = assets_root.join("server");
        let world_dir = server_dir.join("worlds").join(&world_cfg.folder_name);
        save_world_meta(&world_dir, world_cfg)?;

        let port = allocate_free_local_port()?;
        ensure_singleplayer_server_config(&server_dir, port, world_cfg)?;

        let java_bin = std::env::var("RUSTCRAFT_JAVA_BIN").unwrap_or_else(|_| "java".to_owned());
        let jar_name = server_jar
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("server.jar");

        let mut cmd = Command::new(&java_bin);
        cmd.current_dir(&server_dir)
            .args(["-Xms512M", "-Xmx2G", "-jar", jar_name, "nogui"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("启动 Java 进程失败 ({java_bin}): {e}"))?;

        let ready = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        let last_error = Arc::new(Mutex::new(None));
        let last_log_line = Arc::new(Mutex::new("正在初始化 Java 服务端...".to_owned()));

        if let Some(stdout) = child.stdout.take() {
            let ready_c = Arc::clone(&ready);
            let exited_c = Arc::clone(&exited);
            let err_c = Arc::clone(&last_error);
            let log_c = Arc::clone(&last_log_line);
            let _ = thread::Builder::new()
                .name("rc-local-java-stdout".to_owned())
                .spawn(move || {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        println!("[java-server] {line}");
                        if let Ok(mut lg) = log_c.lock() {
                            *lg = line.clone();
                        }
                        if line.contains("Done (") || line.contains("For help, type \"help\"") {
                            ready_c.store(true, Ordering::Release);
                        } else if line.contains("Failed to start the minecraft server")
                            || line.contains("You need to agree to the EULA")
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
                        eprintln!("[java-server:err] {line}");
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

        {
            let ready_c = Arc::clone(&ready);
            let exited_c = Arc::clone(&exited);
            let addr: SocketAddr = ([127, 0, 0, 1], port).into();
            let _ = thread::Builder::new()
                .name("rc-local-java-probe".to_owned())
                .spawn(move || {
                    while !ready_c.load(Ordering::Acquire) && !exited_c.load(Ordering::Acquire) {
                        if TcpStream::connect_timeout(&addr, Duration::from_millis(40)).is_ok() {
                            ready_c.store(true, Ordering::Release);
                            break;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                });
        }

        println!(
            "[local-server] spawned local Java singleplayer backend ({}) for world '{}' on 127.0.0.1:{}",
            server_jar.display(),
            world_cfg.display_name,
            port
        );

        Ok((
            Self {
                child,
                host: "127.0.0.1".to_owned(),
                port,
                server_dir,
                world_name: world_cfg.display_name.clone(),
                ready,
                exited,
                last_error,
                last_log_line,
            },
            report,
        ))
    }

    /// Latest status line emitted by the local Java server (e.g. `Preparing spawn area: 68%`).
    pub fn latest_status(&self) -> String {
        self.last_log_line
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "正在启动本地 Java 服务端...".to_owned())
    }

    /// Returns `true` when the Java server has logged `"Done ("` or the background TCP probe succeeded.
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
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

    /// Gracefully stop the local Java server (`stop\n`) so the world saves cleanly,
    /// then terminate the child process if it does not exit promptly.
    pub fn stop(&mut self) {
        if let Some(stdin) = self.child.stdin.as_mut() {
            let _ = stdin.write_all(b"stop\n");
            let _ = stdin.flush();
        }
        for _ in 0..25 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(80));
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

/// Write `eula.txt` and `server.properties` inside `assets/server/` configured for
/// local loopback-only Singleplayer bound to the selected/created world.
pub fn ensure_singleplayer_server_config(
    server_dir: &Path,
    port: u16,
    world_cfg: &LocalWorldConfig,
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

    let props_path = server_dir.join("server.properties");
    let props = format!(
        "# RustCraft Local Singleplayer Java Backend\n\
         server-ip=127.0.0.1\n\
         server-port={port}\n\
         online-mode=false\n\
         level-name=worlds/{folder}\n\
         level-seed={seed}\n\
         gamemode={gamemode}\n\
         force-gamemode=false\n\
         hardcore={hardcore}\n\
         difficulty={difficulty}\n\
         enable-command-block={cheats}\n\
         motd=RustCraft Singleplayer - {display}\n\
         max-players=4\n\
         view-distance=10\n\
         simulation-distance=8\n\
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
        ensure_singleplayer_server_config(&dir, port, &cfg).unwrap();

        let eula = fs::read_to_string(dir.join("eula.txt")).unwrap();
        assert!(eula.contains("eula=true"));
        let props = fs::read_to_string(dir.join("server.properties")).unwrap();
        assert!(props.contains("server-ip=127.0.0.1"));
        assert!(props.contains(&format!("server-port={port}")));
        assert!(props.contains("level-name=worlds/survival_01"));
        assert!(props.contains("level-seed=123456789"));
        assert!(props.contains("hardcore=true"));
        assert!(props.contains("difficulty=hard"));
        assert!(props.contains("online-mode=false"));

        let _ = fs::remove_dir_all(&dir);
    }
}
