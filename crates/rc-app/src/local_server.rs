//! Local Java Minecraft Server Backend Manager for Singleplayer.
//!
//! When the user clicks Singleplayer, RustCraft verifies the unified `assets/`
//! directory integrity, launches the local Java server (`assets/server/server.jar`)
//! bound strictly to `127.0.0.1` on an available local TCP port, monitors its
//! readiness non-blockingly, and shuts it down cleanly (`stop\n`) on return to
//! Main Menu or application exit.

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

/// Running handle to the local Singleplayer Java server process.
pub struct LocalJavaServer {
    child: Child,
    pub host: String,
    pub port: u16,
    pub server_dir: PathBuf,
    ready: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl LocalJavaServer {
    /// Verify `assets/server/server.jar` integrity and start a local Java server
    /// process bound to `127.0.0.1` for Singleplayer.
    pub fn start(assets_root: &Path, world_name: &str) -> Result<(Self, IntegrityReport), String> {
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
        let server_dir = assets_root.join("server");
        let port = allocate_free_local_port()?;

        ensure_singleplayer_server_config(&server_dir, port, world_name)?;

        let java_bin = std::env::var("RUSTCRAFT_JAVA_BIN").unwrap_or_else(|_| "java".to_owned());
        let jar_name = server_jar
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("server.jar");

        let mut child = Command::new(&java_bin)
            .current_dir(&server_dir)
            .args(["-Xms512M", "-Xmx2G", "-jar", jar_name, "nogui"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("启动 Java 进程失败 ({java_bin}): {e}"))?;

        let ready = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        let last_error = Arc::new(Mutex::new(None));

        if let Some(stdout) = child.stdout.take() {
            let ready_c = Arc::clone(&ready);
            let exited_c = Arc::clone(&exited);
            let err_c = Arc::clone(&last_error);
            let _ = thread::Builder::new()
                .name("rc-local-java-stdout".to_owned())
                .spawn(move || {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        println!("[java-server] {line}");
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

        println!(
            "[local-server] spawned local Java singleplayer backend ({}) on 127.0.0.1:{}",
            server_jar.display(),
            port
        );

        Ok((
            Self {
                child,
                host: "127.0.0.1".to_owned(),
                port,
                server_dir,
                ready,
                exited,
                last_error,
            },
            report,
        ))
    }

    /// Returns `true` when the Java server has logged `"Done ("` or is accepting TCP connections on `127.0.0.1:<port>`.
    pub fn is_ready(&self) -> bool {
        if self.ready.load(Ordering::Acquire) {
            return true;
        }
        let addr: SocketAddr = ([127, 0, 0, 1], self.port).into();
        if TcpStream::connect_timeout(&addr, Duration::from_millis(40)).is_ok() {
            self.ready.store(true, Ordering::Release);
            return true;
        }
        false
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
/// local loopback-only Singleplayer (`127.0.0.1`, `online-mode=false`).
pub fn ensure_singleplayer_server_config(
    server_dir: &Path,
    port: u16,
    world_name: &str,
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
         level-name={world_name}\n\
         motd=RustCraft Local Singleplayer\n\
         max-players=4\n\
         view-distance=10\n\
         simulation-distance=8\n\
         enforce-secure-profile=false\n"
    );
    fs::write(&props_path, props).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_valid_ephemeral_port_and_writes_loopback_config() {
        let port = allocate_free_local_port().expect("port");
        assert!(port > 0);

        let dir = std::env::temp_dir().join(format!("rc_local_srv_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        ensure_singleplayer_server_config(&dir, port, "singleplayer_world").unwrap();

        let eula = fs::read_to_string(dir.join("eula.txt")).unwrap();
        assert!(eula.contains("eula=true"));
        let props = fs::read_to_string(dir.join("server.properties")).unwrap();
        assert!(props.contains("server-ip=127.0.0.1"));
        assert!(props.contains(&format!("server-port={port}")));
        assert!(props.contains("online-mode=false"));

        let _ = fs::remove_dir_all(&dir);
    }
}
