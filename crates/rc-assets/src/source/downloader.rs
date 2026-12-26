//! Built-in official Mojang asset auto-downloader (SHA-1 verified, mirror & proxy aware).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::discovery::ensure_unified_layout;
use super::hash::hash_file_sha1;
use super::integrity::{IntegrityReport, IssueSeverity, verify_game_assets_integrity};
use super::java_runtime::ensure_portable_java_21;
use super::manifest::{
    extract_asset_index, extract_download_entry, extract_json_string_field,
    plan_unified_audio_downloads, resolve_manifest_version,
};

// =============================================================================
// Built-in Official Mojang Asset Auto-Downloader (SHA-1 verified + Proxy aware)
// =============================================================================

/// N52/N54 (v221/v223): Live structured download telemetry for the startup asset wizard.
#[derive(Clone, Debug)]
pub struct DownloadProgressUpdate {
    pub frac: f32,
    pub stage: String,
    pub detail: String,
    pub current: usize,
    pub total: usize,
    pub speed_mbps: f32,
    pub eta_secs: Option<u64>,
}

/// Result of an automatic asset synchronization pass.
#[derive(Clone, Debug)]
pub struct DownloadSyncResult {
    pub version_id: String,
    pub downloaded_client_jar: bool,
    pub downloaded_server_jar: bool,
    pub downloaded_sfx: usize,
    pub downloaded_music: usize,
    pub downloaded_java: bool,
    pub failed_count: usize,
    pub report: IntegrityReport,
}

#[derive(Clone, Debug)]
struct AssetDownloadJob {
    url: String,
    sha1: String,
    object_path: PathBuf,
    legacy_path: Option<PathBuf>,
    is_music: bool,
}

static ASSET_DOWNLOAD_CANCEL: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Request cancellation of any in-flight asset download operation.
pub fn request_cancel_asset_download() {
    ASSET_DOWNLOAD_CANCEL.store(true, std::sync::atomic::Ordering::Release);
}

/// Reset the cancellation flag before starting a new explicit download.
pub fn reset_asset_download_cancel() {
    ASSET_DOWNLOAD_CANCEL.store(false, std::sync::atomic::Ordering::Release);
}

/// Returns true if an asset download cancellation has been requested.
pub fn is_asset_download_cancelled() -> bool {
    ASSET_DOWNLOAD_CANCEL.load(std::sync::atomic::Ordering::Acquire)
}

static CONFIGURED_ASSET_MIRROR: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
    std::sync::OnceLock::new();

/// Configure an optional runtime asset mirror base URL (set from the Resource Wizard).
pub fn set_configured_asset_mirror(mirror: Option<String>) {
    let normalized = mirror
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty());
    let lock = CONFIGURED_ASSET_MIRROR.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut g) = lock.lock() {
        *g = normalized;
    }
}

/// Returns whether automatic online asset downloading is enabled on startup.
/// Enabled by default; opt out with `RUSTCRAFT_AUTO_DOWNLOAD=0` / `false`.
pub fn auto_download_enabled_by_default() -> bool {
    std::env::var("RUSTCRAFT_AUTO_DOWNLOAD")
        .map(|v| {
            let t = v.trim();
            !(t == "0" || t.eq_ignore_ascii_case("false"))
        })
        .unwrap_or(true)
}

/// Read optional runtime mirror override or `RUSTCRAFT_ASSET_MIRROR` base URL (trimmed, trailing `/` stripped).
pub fn asset_mirror_base() -> Option<String> {
    if let Some(rt) = CONFIGURED_ASSET_MIRROR
        .get()
        .and_then(|m| m.lock().ok().and_then(|g| g.clone()))
    {
        return Some(rt);
    }
    std::env::var("RUSTCRAFT_ASSET_MIRROR")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
}

/// Rewrite known official Mojang asset URLs to `RUSTCRAFT_ASSET_MIRROR` when configured.
pub fn rewrite_asset_url_for_mirror(url: &str) -> String {
    let Some(mirror) = asset_mirror_base() else {
        return url.to_owned();
    };
    const OFFICIAL_HOSTS: [&str; 4] = [
        "https://piston-meta.mojang.com",
        "https://piston-data.mojang.com",
        "https://launchermeta.mojang.com",
        "https://resources.download.minecraft.net",
    ];
    for host in OFFICIAL_HOSTS {
        if let Some(rest) = url.strip_prefix(host) {
            return format!("{mirror}{rest}");
        }
    }
    url.to_owned()
}

/// Backwards-compatible progress wrapper over `auto_download_missing_assets_with_metrics`.
pub fn auto_download_missing_assets_with_progress<F>(
    root: &Path,
    has_verified_license: bool,
    mut on_progress: F,
) -> Result<DownloadSyncResult, String>
where
    F: FnMut(f32, &str, String),
{
    auto_download_missing_assets_with_metrics(root, has_verified_license, |u| {
        on_progress(u.frac, &u.stage, u.detail);
    })
}

/// N52/N53 (v221/v222): Parse Mojang `version_manifest_v2.json` for `26.4.1` (or latest `26.4.x`),
/// concurrently download `client.jar`, `server.jar`, `assetIndex`, and objects with 16-32 threads,
/// HTTP `Range` `.part` resumable downloads, strict SHA-1 verification, 0ms skip on valid files,
/// and on-demand Adoptium JRE 21 deployment when Java 21+ is missing.
pub fn auto_download_missing_assets_with_metrics<F>(
    root: &Path,
    has_verified_license: bool,
    mut on_progress: F,
) -> Result<DownloadSyncResult, String>
where
    F: FnMut(DownloadProgressUpdate),
{
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    ensure_unified_layout(root);
    let initial = verify_game_assets_integrity(root);
    let need_client = !initial.textures_ok
        || initial
            .issues
            .iter()
            .any(|i| i.relative_path == "minecraft.jar");
    let need_server = !initial.server_jar_ok
        || initial
            .issues
            .iter()
            .any(|i| i.relative_path.starts_with("server/"));
    let need_audio = !initial.music_ok
        || initial.sfx_count == 0
        || initial.issues.iter().any(|i| {
            i.severity == IssueSeverity::Corrupted
                && (i.relative_path.starts_with("sounds/") || i.relative_path.starts_with("music/"))
        });
    let need_java = !initial.java_available;
    let need_panorama = (0..6).any(|i| {
        let p = root.join("panorama").join(format!("panorama_{i}.png"));
        fs::metadata(&p).map(|m| m.len() < 32).unwrap_or(true)
    });

    if !need_client && !need_server && !need_audio && !need_panorama && !need_java {
        on_progress(DownloadProgressUpdate {
            frac: 1.0,
            stage: "VERIFYING ASSETS".to_owned(),
            detail: "ALL ASSETS INTACT".to_owned(),
            current: 1,
            total: 1,
            speed_mbps: 0.0,
            eta_secs: Some(0),
        });
        return Ok(DownloadSyncResult {
            version_id: "cached".to_owned(),
            downloaded_client_jar: false,
            downloaded_server_jar: false,
            downloaded_sfx: 0,
            downloaded_music: 0,
            downloaded_java: false,
            failed_count: 0,
            report: initial,
        });
    }

    if is_asset_download_cancelled() {
        return Err("已取消在线资源下载".to_owned());
    }

    if std::env::var("RUSTCRAFT_OFFLINE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        return Err("RUSTCRAFT_OFFLINE=1 已启用，跳过联网资源拉取".to_owned());
    }

    if !auto_download_enabled_by_default() {
        if initial.textures_ok {
            return Ok(DownloadSyncResult {
                version_id: "local".to_owned(),
                downloaded_client_jar: false,
                downloaded_server_jar: false,
                downloaded_sfx: 0,
                downloaded_music: 0,
                downloaded_java: false,
                failed_count: 0,
                report: initial,
            });
        }
        return Err(
            "已通过 RUSTCRAFT_AUTO_DOWNLOAD=0 禁用联网下载资源（可直接以本地启动器目录或占位纹理进入）"
                .to_owned(),
        );
    }

    if (need_client || need_server || need_audio || need_panorama) && !has_verified_license {
        return Err(
            "未检测到已验证的正版 Minecraft 账号授权，已阻止联网拉取官方资源。请先登录 Microsoft 正版账号，或将本机已安装的 .minecraft / 启动器目录指向本地资源。"
                .to_owned(),
        );
    }

    let sync_start = Instant::now();
    let total_bytes_dl = Arc::new(AtomicU64::new(0));
    let mut downloaded_client_jar = false;
    let mut downloaded_server_jar = false;
    let mut downloaded_sfx = 0usize;
    let mut downloaded_music = 0usize;
    let mut downloaded_java = false;
    let mut failed_count = 0usize;
    let mut version_id = "26.4.1".to_owned();

    if need_client || need_server || need_audio || need_panorama {
        let manifest_url = rewrite_asset_url_for_mirror(
            &std::env::var("RUSTCRAFT_MANIFEST_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json".to_owned()
                }),
        );
        let resources_base = rewrite_asset_url_for_mirror(
            &std::env::var("RUSTCRAFT_RESOURCES_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "https://resources.download.minecraft.net".to_owned()),
        );
        let requested_ver = std::env::var("RUSTCRAFT_MC_VERSION")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "26.4.1".to_owned());

        on_progress(DownloadProgressUpdate {
            frac: 0.04,
            stage: "FETCHING MANIFEST".to_owned(),
            detail: "正在连接 Mojang version_manifest_v2.json...".to_owned(),
            current: 0,
            total: 1,
            speed_mbps: 0.0,
            eta_secs: None,
        });
        if is_asset_download_cancelled() {
            return Err("已取消在线资源下载".to_owned());
        }
        let manifest_json = http_get_string(&manifest_url)?;
        let (resolved_ver, raw_version_url) =
            resolve_manifest_version(&manifest_json, &requested_ver)?;
        let version_url = rewrite_asset_url_for_mirror(&raw_version_url);
        version_id = resolved_ver;

        on_progress(DownloadProgressUpdate {
            frac: 0.08,
            stage: "FETCHING MANIFEST".to_owned(),
            detail: format!("正在解析版本清单 {version_id}..."),
            current: 0,
            total: 1,
            speed_mbps: 0.0,
            eta_secs: None,
        });
        let version_json = http_get_string(&version_url)?;

        if need_client {
            if let Some((raw_url, sha1, size)) = extract_download_entry(&version_json, "client") {
                let url = rewrite_asset_url_for_mirror(&raw_url);
                let jar_path = root.join("minecraft.jar");
                let mb = size as f64 / (1024.0 * 1024.0);
                on_progress(DownloadProgressUpdate {
                    frac: 0.14,
                    stage: "DOWNLOADING TEXTURES".to_owned(),
                    detail: format!("MINECRAFT {version_id} client.jar ({mb:.1} MB)"),
                    current: 0,
                    total: 1,
                    speed_mbps: 0.0,
                    eta_secs: None,
                });
                if !file_matches_sha1(&jar_path, &sha1) {
                    let bytes = http_download_verified_sha1(&url, &jar_path, &sha1)?;
                    total_bytes_dl.fetch_add(bytes, Ordering::Relaxed);
                    downloaded_client_jar = true;
                }
            } else {
                return Err(format!("版本清单 {version_id} 缺少 downloads.client 条目"));
            }
        }

        if need_server {
            if let Some((raw_url, sha1, size)) = extract_download_entry(&version_json, "server") {
                let url = rewrite_asset_url_for_mirror(&raw_url);
                let server_path = root.join("server").join("server.jar");
                let mb = size as f64 / (1024.0 * 1024.0);
                let elapsed_s = sync_start.elapsed().as_secs_f32().max(0.1);
                let mbps =
                    (total_bytes_dl.load(Ordering::Relaxed) as f32 / (1024.0 * 1024.0)) / elapsed_s;
                on_progress(DownloadProgressUpdate {
                    frac: 0.34,
                    stage: "DOWNLOADING SERVER".to_owned(),
                    detail: format!("JAVA SERVER {version_id} server.jar ({mb:.1} MB)"),
                    current: 0,
                    total: 1,
                    speed_mbps: mbps,
                    eta_secs: None,
                });
                if !file_matches_sha1(&server_path, &sha1) {
                    let bytes = http_download_verified_sha1(&url, &server_path, &sha1)?;
                    total_bytes_dl.fetch_add(bytes, Ordering::Relaxed);
                    downloaded_server_jar = true;
                }
            } else {
                return Err(format!("版本清单 {version_id} 缺少 downloads.server 条目"));
            }
        }

        if need_audio || need_panorama {
            if let Some((idx_id, raw_idx_url, idx_sha1)) = extract_asset_index(&version_json) {
                let idx_url = rewrite_asset_url_for_mirror(&raw_idx_url);
                on_progress(DownloadProgressUpdate {
                    frac: 0.50,
                    stage: "FETCHING ASSET INDEX".to_owned(),
                    detail: format!("ASSET INDEX {idx_id}..."),
                    current: 0,
                    total: 1,
                    speed_mbps: 0.0,
                    eta_secs: None,
                });
                let idx_cache = root.join("indexes").join(format!("{idx_id}.json"));
                let idx_json = if file_matches_sha1(&idx_cache, &idx_sha1) {
                    fs::read_to_string(&idx_cache).map_err(|e| e.to_string())?
                } else {
                    let bytes = http_download_verified_sha1(&idx_url, &idx_cache, &idx_sha1)?;
                    total_bytes_dl.fetch_add(bytes, Ordering::Relaxed);
                    fs::read_to_string(&idx_cache).map_err(|e| e.to_string())?
                };

                let mut jobs: Vec<AssetDownloadJob> = Vec::new();
                let base = resources_base.trim_end_matches('/');

                if need_panorama {
                    let pano_dir = root.join("panorama");
                    let _ = fs::create_dir_all(&pano_dir);
                    for i in 0..6 {
                        let key =
                            format!("minecraft/textures/gui/title/background/panorama_{i}.png");
                        if let Some(pos) = idx_json.find(&format!("\"{key}\"")) {
                            let sub = &idx_json[pos..];
                            if let Some(obj_s) = sub.find('{') {
                                let obj_tail = &sub[obj_s..];
                                let obj_slice = obj_tail
                                    .find('}')
                                    .map(|e| &obj_tail[..=e])
                                    .unwrap_or(obj_tail);
                                if let Some(hash) = extract_json_string_field(obj_slice, "hash") {
                                    if hash.len() == 40
                                        && hash.bytes().all(|b| b.is_ascii_hexdigit())
                                    {
                                        let obj_path =
                                            root.join("objects").join(&hash[..2]).join(&hash);
                                        let dst = pano_dir.join(format!("panorama_{i}.png"));
                                        jobs.push(AssetDownloadJob {
                                            url: format!("{base}/{}/{}", &hash[..2], hash),
                                            sha1: hash,
                                            object_path: obj_path,
                                            legacy_path: Some(dst),
                                            is_music: false,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }

                if need_audio {
                    for (is_music, hash, dest) in plan_unified_audio_downloads(&idx_json, root) {
                        if hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                            let obj_path = root.join("objects").join(&hash[..2]).join(&hash);
                            jobs.push(AssetDownloadJob {
                                url: format!("{base}/{}/{}", &hash[..2], hash),
                                sha1: hash,
                                object_path: obj_path,
                                legacy_path: Some(dest),
                                is_music,
                            });
                        }
                    }
                }

                let total_jobs = jobs.len();
                if total_jobs > 0 {
                    let worker_count = std::env::var("RUSTCRAFT_DL_THREADS")
                        .ok()
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(32)
                        .clamp(1, 32)
                        .min(total_jobs);

                    let queue = Arc::new(Mutex::new(VecDeque::from(jobs)));
                    let done_cnt = Arc::new(AtomicUsize::new(0));
                    let sfx_cnt = Arc::new(AtomicUsize::new(0));
                    let music_cnt = Arc::new(AtomicUsize::new(0));
                    let fail_cnt = Arc::new(AtomicUsize::new(0));
                    let dl_bytes = Arc::clone(&total_bytes_dl);
                    let proxy_shared = Arc::new(detect_effective_proxy());

                    let mut handles = Vec::with_capacity(worker_count);
                    for _ in 0..worker_count {
                        let q = Arc::clone(&queue);
                        let done = Arc::clone(&done_cnt);
                        let sfx = Arc::clone(&sfx_cnt);
                        let mus = Arc::clone(&music_cnt);
                        let fail = Arc::clone(&fail_cnt);
                        let bytes_acc = Arc::clone(&dl_bytes);
                        let proxy = Arc::clone(&proxy_shared);
                        handles.push(std::thread::spawn(move || {
                            loop {
                                let job = {
                                    let Ok(mut guard) = q.lock() else { break };
                                    guard.pop_front()
                                };
                                let Some(job) = job else { break };

                                let obj_ok = if file_matches_sha1(&job.object_path, &job.sha1) {
                                    true
                                } else {
                                    match http_download_verified_sha1_with_proxy(
                                        &job.url,
                                        &job.object_path,
                                        &job.sha1,
                                        proxy.as_deref(),
                                    ) {
                                        Ok(sz) => {
                                            bytes_acc.fetch_add(sz, Ordering::Relaxed);
                                            true
                                        }
                                        Err(_) => false,
                                    }
                                };

                                if obj_ok {
                                    if let Some(ref legacy) = job.legacy_path {
                                        if !file_matches_sha1(legacy, &job.sha1) {
                                            if let Some(parent) = legacy.parent() {
                                                let _ = fs::create_dir_all(parent);
                                            }
                                            let _ = fs::copy(&job.object_path, legacy);
                                        }
                                    }
                                    if job.is_music {
                                        mus.fetch_add(1, Ordering::Relaxed);
                                    } else {
                                        sfx.fetch_add(1, Ordering::Relaxed);
                                    }
                                } else {
                                    fail.fetch_add(1, Ordering::Relaxed);
                                }
                                done.fetch_add(1, Ordering::Relaxed);
                            }
                        }));
                    }

                    let batch_start = Instant::now();
                    let bytes_before = total_bytes_dl.load(Ordering::Relaxed);
                    loop {
                        let cur = done_cnt.load(Ordering::Relaxed);
                        let elapsed_s = batch_start.elapsed().as_secs_f32().max(0.05);
                        let batch_bytes = total_bytes_dl
                            .load(Ordering::Relaxed)
                            .saturating_sub(bytes_before);
                        let speed_mbps = (batch_bytes as f32 / (1024.0 * 1024.0)) / elapsed_s;
                        let eta_secs = if cur > 0 && cur < total_jobs {
                            let rate = cur as f32 / elapsed_s;
                            if rate > 0.01 {
                                Some(((total_jobs - cur) as f32 / rate).ceil() as u64)
                            } else {
                                None
                            }
                        } else if cur >= total_jobs {
                            Some(0)
                        } else {
                            None
                        };
                        let frac = 0.52 + (cur as f32 / total_jobs as f32) * 0.32;
                        let eta_txt = eta_secs
                            .map(|s| format!("ETA {s}s"))
                            .unwrap_or_else(|| "ETA --".to_owned());
                        on_progress(DownloadProgressUpdate {
                            frac,
                            stage: "DOWNLOADING ASSETS".to_owned(),
                            detail: format!(
                                "({cur} / {total_jobs})  {speed_mbps:.1} MB/s  {eta_txt}"
                            ),
                            current: cur,
                            total: total_jobs,
                            speed_mbps,
                            eta_secs,
                        });
                        if cur >= total_jobs {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(80));
                    }

                    for h in handles {
                        let _ = h.join();
                    }
                    downloaded_sfx += sfx_cnt.load(Ordering::Relaxed);
                    downloaded_music += music_cnt.load(Ordering::Relaxed);
                    failed_count += fail_cnt.load(Ordering::Relaxed);
                }
            }
        }
    }

    if need_java {
        match ensure_portable_java_21(root, |f, st, det| {
            on_progress(DownloadProgressUpdate {
                frac: 0.85 + f * 0.11,
                stage: st.to_owned(),
                detail: det,
                current: 0,
                total: 1,
                speed_mbps: 0.0,
                eta_secs: None,
            });
        }) {
            Ok(_) => downloaded_java = true,
            Err(e) => {
                log::warn!("Adoptium JRE 21 deployment skipped/failed: {e}");
            }
        }
    }

    on_progress(DownloadProgressUpdate {
        frac: 0.97,
        stage: "VERIFYING INTEGRITY".to_owned(),
        detail: "UPDATING SHA-256 MANIFEST...".to_owned(),
        current: 1,
        total: 1,
        speed_mbps: 0.0,
        eta_secs: Some(0),
    });
    let manifest_path = root.join("integrity_manifest.json");
    if downloaded_client_jar || downloaded_server_jar || downloaded_sfx > 0 || downloaded_music > 0
    {
        let _ = fs::remove_file(&manifest_path);
    }
    let report = verify_game_assets_integrity(root);
    on_progress(DownloadProgressUpdate {
        frac: 1.0,
        stage: "ASSETS READY".to_owned(),
        detail: report.summary_line(),
        current: 1,
        total: 1,
        speed_mbps: 0.0,
        eta_secs: Some(0),
    });

    Ok(DownloadSyncResult {
        version_id,
        downloaded_client_jar,
        downloaded_server_jar,
        downloaded_sfx,
        downloaded_music,
        downloaded_java,
        failed_count,
        report,
    })
}

fn curl_binary() -> &'static str {
    if cfg!(target_os = "windows") {
        "curl.exe"
    } else {
        "curl"
    }
}

#[cfg(target_os = "windows")]
pub(super) fn apply_no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
pub(super) fn apply_no_window(_cmd: &mut Command) {}

/// N51 (v220): Runtime proxy override injected from `ClientSettings` (`settings.json`).
static PROXY_OVERRIDE: std::sync::OnceLock<std::sync::Mutex<rc_auth::http::ProxyOverride>> =
    std::sync::OnceLock::new();

pub fn set_configured_proxy_override(ov: rc_auth::http::ProxyOverride) {
    let lock =
        PROXY_OVERRIDE.get_or_init(|| std::sync::Mutex::new(rc_auth::http::ProxyOverride::Auto));
    if let Ok(mut g) = lock.lock() {
        *g = ov;
    }
}

fn current_proxy_override() -> rc_auth::http::ProxyOverride {
    PROXY_OVERRIDE
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.clone()))
        .unwrap_or_default()
}

/// N51 (v220): Unified proxy detection (`settings.json` > env > Windows Registry > macOS scutil).
/// Automatically falls back to direct (`None`) if the detected local proxy port is not listening.
pub(super) fn detect_effective_proxy() -> Option<String> {
    let ov = current_proxy_override();
    let proxy = rc_auth::http::detect_system_http_proxy(&ov)?;
    if rc_auth::http::is_http_proxy_reachable(&proxy, std::time::Duration::from_millis(600)) {
        Some(proxy)
    } else {
        log::warn!("HTTP proxy {proxy} unreachable; falling back to direct connection");
        None
    }
}

pub(super) fn build_curl_command(url: &str, proxy: Option<&str>) -> Command {
    let mut cmd = Command::new(curl_binary());
    apply_no_window(&mut cmd);
    cmd.args([
        "-fsSL",
        "--retry",
        "2",
        "--connect-timeout",
        "15",
        "--max-time",
        "300",
    ]);
    if let Some(p) = proxy {
        cmd.args(["--proxy", p]);
    }
    cmd.arg(url);
    cmd
}

pub(super) fn http_get_string(url: &str) -> Result<String, String> {
    let proxy = detect_effective_proxy();
    let out = build_curl_command(url, proxy.as_deref())
        .output()
        .map_err(|e| format!("无法调用 {} 拉取 {}: {e}", curl_binary(), url))?;
    if out.status.success() {
        return String::from_utf8(out.stdout).map_err(|e| format!("清单不是有效 UTF-8: {e}"));
    }
    // Silent direct fallback if proxy tunnel failed mid-flight
    if proxy.is_some() {
        let direct = build_curl_command(url, None)
            .output()
            .map_err(|e| format!("无法调用 {} 拉取 {}: {e}", curl_binary(), url))?;
        if direct.status.success() {
            return String::from_utf8(direct.stdout)
                .map_err(|e| format!("清单不是有效 UTF-8: {e}"));
        }
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    Err(format!("下载失败 ({}): {}", url, stderr.trim()))
}

fn http_download_verified_sha1(url: &str, dest: &Path, expected_sha1: &str) -> Result<u64, String> {
    let proxy = detect_effective_proxy();
    http_download_verified_sha1_with_proxy(url, dest, expected_sha1, proxy.as_deref())
}

fn http_download_verified_sha1_with_proxy(
    url: &str,
    dest: &Path,
    expected_sha1: &str,
    proxy: Option<&str>,
) -> Result<u64, String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("part");

    let mut bytes = rc_auth::http::http_download_part_with_resume(url, &tmp, proxy, 300)
        .map_err(|e| format!("下载失败 ({url}): {e}"))?;

    let (_, mut actual_sha1) = hash_file_sha1(&tmp)?;
    if !actual_sha1.eq_ignore_ascii_case(expected_sha1) {
        let _ = fs::remove_file(&tmp);
        bytes = rc_auth::http::http_download_part_with_resume(url, &tmp, proxy, 300)
            .map_err(|e| format!("重试下载失败 ({url}): {e}"))?;
        actual_sha1 = hash_file_sha1(&tmp)?.1;
    }
    if !actual_sha1.eq_ignore_ascii_case(expected_sha1) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "SHA-1 校验失败 ({}): 期望 {}, 实际 {}",
            dest.display(),
            expected_sha1,
            actual_sha1
        ));
    }

    rc_world::atomic_replace_file(&tmp, dest)
        .map_err(|e| format!("写入 {} 失败: {e}", dest.display()))?;
    Ok(bytes)
}

fn file_matches_sha1(path: &Path, expected_sha1: &str) -> bool {
    if !path.is_file() {
        return false;
    }
    hash_file_sha1(path)
        .map(|(_, h)| h.eq_ignore_ascii_case(expected_sha1))
        .unwrap_or(false)
}
