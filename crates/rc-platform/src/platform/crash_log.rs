//! Blackbox logger, log rotation, and crash report persistence.

use super::paths::{platform_label, resolve_save_path};
use rc_config::redact::sanitize_sensitive_text;
use std::path::{Path, PathBuf};

/// Maximum size in bytes of `logs/latest.log` before automatic rotation (4 MiB).
pub const MAX_BLACKBOX_LOG_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum number of log files retained in `logs/` (`latest.log` + `latest.1.log` .. `latest.{N-1}.log`).
pub const MAX_RETAINED_LOG_FILES: usize = 5;
/// Maximum number of crash reports retained in `crash-reports/`.
pub const MAX_RETAINED_CRASH_REPORTS: usize = 20;

/// Rotate `logs/latest.log` into numbered backups (`latest.1.log` .. `latest.{max_retained-1}.log`)
/// and prune any excess archives so total files stay bounded by `max_retained`.
pub fn rotate_log_files(logs_dir: &Path, max_retained: usize) {
    let keep = max_retained.max(1);
    let max_backup_idx = keep.saturating_sub(1);
    if max_backup_idx == 0 {
        let latest = logs_dir.join("latest.log");
        if latest.is_file() {
            if let Err(err) = std::fs::remove_file(&latest) {
                let _ = err;
            }
        }
        return;
    }

    // Remove legacy `previous.log` if present so retention count stays strictly bounded.
    let legacy_prev = logs_dir.join("previous.log");
    if legacy_prev.is_file() {
        let _ = std::fs::remove_file(&legacy_prev);
    }

    // Remove the oldest slot that would overflow `max_retained`.
    let overflow = logs_dir.join(format!("latest.{max_backup_idx}.log"));
    if overflow.is_file() {
        if let Err(err) = std::fs::remove_file(&overflow) {
            eprintln!("[platform] failed to prune {}: {err}", overflow.display());
        }
    }

    // Shift `latest.{i}.log` -> `latest.{i+1}.log` downward.
    for i in (1..max_backup_idx).rev() {
        let src = logs_dir.join(format!("latest.{i}.log"));
        let dst = logs_dir.join(format!("latest.{}.log", i + 1));
        if src.is_file() {
            let _ = super::atomic_replace_file(&src, &dst);
        }
    }

    let latest = logs_dir.join("latest.log");
    if latest.is_file() {
        let first_backup = logs_dir.join("latest.1.log");
        let _ = super::atomic_replace_file(&latest, &first_backup);
    }

    // Prune any stray higher-numbered `latest.<n>.log` files beyond `max_backup_idx`.
    if let Ok(rd) = std::fs::read_dir(logs_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if let Some(num_str) = s
                .strip_prefix("latest.")
                .and_then(|t| t.strip_suffix(".log"))
            {
                if let Ok(n) = num_str.parse::<usize>() {
                    if n > max_backup_idx {
                        let _ = std::fs::remove_file(entry.path());
                    }
                }
            }
        }
    }
}

fn prune_old_crash_reports(crash_dir: &Path, max_retained: usize) {
    let Ok(rd) = std::fs::read_dir(crash_dir) else {
        return;
    };
    let mut reports: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_string_lossy();
            if name.starts_with("crash-") && name.ends_with(".txt") {
                let mtime = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                Some((mtime, p))
            } else {
                None
            }
        })
        .collect();
    if reports.len() <= max_retained {
        return;
    }
    reports.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, old_path) in reports.into_iter().skip(max_retained) {
        if let Err(err) = std::fs::remove_file(&old_path) {
            let _ = err;
        }
    }
}

struct BlackboxState {
    logs_dir: PathBuf,
    crash_dir: PathBuf,
    gpu_info: String,
    max_log_bytes: u64,
    max_retained_logs: usize,
}

static BLACKBOX: std::sync::OnceLock<std::sync::Mutex<BlackboxState>> = std::sync::OnceLock::new();

fn blackbox_lock() -> &'static std::sync::Mutex<BlackboxState> {
    BLACKBOX.get_or_init(|| {
        let base = resolve_save_path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        std::sync::Mutex::new(BlackboxState {
            logs_dir: base.join("logs"),
            crash_dir: base.join("crash-reports"),
            gpu_info: "Uninitialized".to_owned(),
            max_log_bytes: MAX_BLACKBOX_LOG_BYTES,
            max_retained_logs: MAX_RETAINED_LOG_FILES,
        })
    })
}

/// N49/F45 (v218/v125): Initialize rolling `logs/latest.log` blackbox logger with bounded size & retention.
pub fn init_blackbox_logger(base_dir: &Path) {
    let logs_dir = base_dir.join("logs");
    let crash_dir = base_dir.join("crash-reports");
    if let Err(err) = std::fs::create_dir_all(&logs_dir) {
        let _ = err;
    }
    rotate_log_files(&logs_dir, MAX_RETAINED_LOG_FILES);
    if let Ok(mut g) = blackbox_lock().lock() {
        g.logs_dir = logs_dir;
        g.crash_dir = crash_dir;
        g.max_log_bytes = MAX_BLACKBOX_LOG_BYTES;
        g.max_retained_logs = MAX_RETAINED_LOG_FILES;
    }
    log_blackbox(
        "INFO",
        &format!(
            "RustCraft {} starting on {}",
            rc_data::VANILLA_VERSION,
            platform_label()
        ),
    );
}

/// F45 (v125): Install the process-wide crash-report panic hook once (idempotent).
pub fn install_crash_panic_hook(base_dir: &Path) {
    static PANIC_HOOK_GUARD: std::sync::Once = std::sync::Once::new();
    let dir = base_dir.to_path_buf();
    PANIC_HOOK_GUARD.call_once(move || {
        init_blackbox_logger(&dir);
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            #[cfg(feature = "offline-sandbox")]
            let saved = crate::local_server::emergency_stop_active_server();
            #[cfg(not(feature = "offline-sandbox"))]
            let saved = false;
            let summary = format!("{info}");
            let bt = format!("{}", std::backtrace::Backtrace::force_capture());
            log_blackbox("FATAL", &format!("PANIC: {summary}"));
            if let Some(report_path) = write_crash_report(&summary, &bt, saved) {
                log_blackbox(
                    "FATAL",
                    &format!("Crash report written to {}", report_path.display()),
                );
            }
            prev_hook(info);
        }));
    });
}

/// N49 (v218): Record active GPU adapter/backend string for crash-report diagnostics.
pub fn set_blackbox_gpu_info(info: String) {
    if let Ok(mut g) = blackbox_lock().lock() {
        g.gpu_info = info;
    }
}

/// N49/F45 (v218/v125): Append a sanitized, timestamped line to `logs/latest.log`,
/// rotating automatically when exceeding `MAX_BLACKBOX_LOG_BYTES` and keeping at most `MAX_RETAINED_LOG_FILES`.
/// Uses `try_lock()` so logging from a panic hook on a thread holding the mutex never deadlocks.
struct BlackboxWriteJob {
    logs_dir: PathBuf,
    max_log_bytes: u64,
    max_retained_logs: usize,
    unix_ms: u128,
    uptime_ms: u64,
    level: String,
    thread_name: String,
    message: String,
}

static BOOT_INSTANT: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
static BLACKBOX_WRITER_TX: std::sync::OnceLock<std::sync::mpsc::SyncSender<BlackboxWriteJob>> =
    std::sync::OnceLock::new();
static BLACKBOX_DROPPED_LINES: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

fn uptime_millis() -> u64 {
    BOOT_INSTANT
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

fn current_unix_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn current_thread_label() -> String {
    std::thread::current()
        .name()
        .map(|s| s.to_owned())
        .unwrap_or_else(|| format!("{:?}", std::thread::current().id()))
}

fn format_blackbox_line(
    unix_ms: u128,
    uptime_ms: u64,
    level: &str,
    thread_name: &str,
    message: &str,
) -> String {
    let total_secs = (unix_ms / 1000) as u64;
    let ms = (unix_ms % 1000) as u32;
    let secs_of_day = total_secs % 86_400;
    let hh = secs_of_day / 3600;
    let mm = (secs_of_day % 3600) / 60;
    let ss = secs_of_day % 60;
    let up_s = uptime_ms / 1000;
    let up_ms = uptime_ms % 1000;
    let clean = sanitize_sensitive_text(message);
    format!(
        "[{hh:02}:{mm:02}:{ss:02}.{ms:03}Z +{up_s:04}.{up_ms:03}s] [{level:<5}] [{thread_name}] {clean}"
    )
}

fn blackbox_writer_tx() -> &'static std::sync::mpsc::SyncSender<BlackboxWriteJob> {
    BLACKBOX_WRITER_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<BlackboxWriteJob>(2048);
        let _ = std::thread::Builder::new()
            .name("rc-blackbox-log".to_owned())
            .spawn(move || {
                use std::io::Write;
                let mut open_state: Option<(PathBuf, std::io::BufWriter<std::fs::File>, u64)> =
                    None;
                while let Ok(job) = rx.recv() {
                    let dropped =
                        BLACKBOX_DROPPED_LINES.swap(0, std::sync::atomic::Ordering::Relaxed);
                    let latest = job.logs_dir.join("latest.log");
                    let need_reopen = match &open_state {
                        Some((p, _, sz)) => p != &latest || *sz >= job.max_log_bytes || !latest.is_file(),
                        None => true,
                    };
                    if need_reopen {
                        open_state = None;
                        if std::fs::create_dir_all(&job.logs_dir).is_ok() {
                            if let Ok(meta) = std::fs::metadata(&latest) {
                                if meta.len() >= job.max_log_bytes {
                                    rotate_log_files(&job.logs_dir, job.max_retained_logs);
                                }
                            }
                            if let Ok(f) = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(&latest)
                            {
                                let cur_len = f.metadata().map(|m| m.len()).unwrap_or(0);
                                open_state = Some((
                                    latest.clone(),
                                    std::io::BufWriter::with_capacity(8192, f),
                                    cur_len,
                                ));
                            }
                        }
                    }
                    if let Some((_, writer, sz)) = open_state.as_mut() {
                        if dropped > 0 {
                            let drop_line = format_blackbox_line(
                                job.unix_ms,
                                job.uptime_ms,
                                "WARN",
                                "rc-blackbox-log",
                                &format!("dropped {dropped} log lines due to channel backpressure"),
                            );
                            if writeln!(writer, "{drop_line}").is_ok() {
                                *sz = sz.saturating_add(drop_line.len() as u64 + 1);
                            }
                        }
                        let line = format_blackbox_line(
                            job.unix_ms,
                            job.uptime_ms,
                            &job.level,
                            &job.thread_name,
                            &job.message,
                        );
                        if writeln!(writer, "{line}").is_ok() {
                            *sz = sz.saturating_add(line.len() as u64 + 1);
                            let _ = writer.flush();
                        } else {
                            open_state = None;
                        }
                    } else {
                        append_blackbox_line_detailed(
                            &job.logs_dir,
                            job.max_log_bytes,
                            job.max_retained_logs,
                            job.unix_ms,
                            job.uptime_ms,
                            &job.level,
                            &job.thread_name,
                            &job.message,
                        );
                    }
                }
            });
        tx
    })
}

pub fn log_blackbox(level: &str, message: &str) {
    let unix_ms = current_unix_millis();
    let uptime_ms = uptime_millis();
    let thread_name = current_thread_label();
    let snap = match blackbox_lock().try_lock() {
        Ok(g) => Some((g.logs_dir.clone(), g.max_log_bytes, g.max_retained_logs)),
        Err(std::sync::TryLockError::Poisoned(p)) => {
            let g = p.into_inner();
            Some((g.logs_dir.clone(), g.max_log_bytes, g.max_retained_logs))
        }
        Err(std::sync::TryLockError::WouldBlock) => {
            if level != "FATAL" {
                blackbox_lock()
                    .lock()
                    .ok()
                    .map(|g| (g.logs_dir.clone(), g.max_log_bytes, g.max_retained_logs))
            } else {
                let fallback_logs = resolve_save_path()
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("logs");
                Some((
                    fallback_logs,
                    MAX_BLACKBOX_LOG_BYTES,
                    MAX_RETAINED_LOG_FILES,
                ))
            }
        }
    };
    let Some((logs_dir, max_log_bytes, max_retained_logs)) = snap else {
        return;
    };
    if level == "FATAL" {
        append_blackbox_line_detailed(
            &logs_dir,
            max_log_bytes,
            max_retained_logs,
            unix_ms,
            uptime_ms,
            level,
            &thread_name,
            message,
        );
        return;
    }
    let job = BlackboxWriteJob {
        logs_dir,
        max_log_bytes,
        max_retained_logs,
        unix_ms,
        uptime_ms,
        level: level.to_owned(),
        thread_name,
        message: message.to_owned(),
    };
    match blackbox_writer_tx().try_send(job) {
        Ok(()) => {}
        Err(std::sync::mpsc::TrySendError::Full(_)) => {
            BLACKBOX_DROPPED_LINES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Err(std::sync::mpsc::TrySendError::Disconnected(job)) => {
            append_blackbox_line_detailed(
                &job.logs_dir,
                job.max_log_bytes,
                job.max_retained_logs,
                job.unix_ms,
                job.uptime_ms,
                &job.level,
                &job.thread_name,
                &job.message,
            );
        }
    }
}

#[cfg(test)]
pub(super) fn append_blackbox_line_to(
    logs_dir: &Path,
    max_bytes: u64,
    max_retained: usize,
    level: &str,
    message: &str,
) {
    append_blackbox_line_detailed(
        logs_dir,
        max_bytes,
        max_retained,
        current_unix_millis(),
        uptime_millis(),
        level,
        &current_thread_label(),
        message,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_blackbox_line_detailed(
    logs_dir: &Path,
    max_bytes: u64,
    max_retained: usize,
    unix_ms: u128,
    uptime_ms: u64,
    level: &str,
    thread_name: &str,
    message: &str,
) {
    use std::io::Write;
    if let Err(err) = std::fs::create_dir_all(logs_dir) {
        let _ = err;
        return;
    }
    let latest = logs_dir.join("latest.log");
    if let Ok(meta) = std::fs::metadata(&latest) {
        if meta.len() >= max_bytes {
            rotate_log_files(logs_dir, max_retained);
        }
    }
    let line = format_blackbox_line(unix_ms, uptime_ms, level, thread_name, message);
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&latest)
    {
        Ok(mut f) => {
            if let Err(err) = writeln!(f, "{line}") {
                eprintln!(
                    "[platform] failed to write log line to {}: {err}",
                    latest.display()
                );
            }
        }
        Err(err) => {
            eprintln!("[platform] failed to open {}: {err}", latest.display());
        }
    }
}

/// N49/F45 (v218/v125): Write sanitized crash report (with paths, tokens, JWTs & private keys redacted)
/// to `crash-reports/crash-<timestamp>.txt`.
/// Uses `try_lock()` so invoking from a panic hook while the mutex is held on the same thread never deadlocks.
pub fn write_crash_report(
    panic_summary: &str,
    backtrace: &str,
    saved_local_server: bool,
) -> Option<PathBuf> {
    let (crash_dir, gpu_info) = match blackbox_lock().try_lock() {
        Ok(g) => (g.crash_dir.clone(), g.gpu_info.clone()),
        Err(std::sync::TryLockError::Poisoned(poisoned)) => {
            let g = poisoned.into_inner();
            (g.crash_dir.clone(), g.gpu_info.clone())
        }
        Err(std::sync::TryLockError::WouldBlock) => {
            let base = resolve_save_path()
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            (base.join("crash-reports"), "Busy (locked)".to_owned())
        }
    };
    write_crash_report_to(
        &crash_dir,
        &gpu_info,
        panic_summary,
        backtrace,
        saved_local_server,
    )
}

pub(super) fn write_crash_report_to(
    crash_dir: &Path,
    gpu_info: &str,
    panic_summary: &str,
    backtrace: &str,
    saved_local_server: bool,
) -> Option<PathBuf> {
    if let Err(err) = std::fs::create_dir_all(crash_dir) {
        let _ = err;
        return None;
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stamp = crate::capture::format_screenshot_filename(ts)
        .trim_end_matches(".png")
        .to_owned();
    let mut path = crash_dir.join(format!("crash-{stamp}.txt"));
    if path.exists() {
        for suffix in 1..=99u32 {
            let cand = crash_dir.join(format!("crash-{stamp}-{suffix:02}.txt"));
            if !cand.exists() {
                path = cand;
                break;
            }
        }
    }
    let body = format!(
        "---- RustCraft Crash Report ----\n\
         Version: {} (Protocol {})\n\
         Platform: {}\n\
         GPU: {}\n\
         LocalJavaServer Emergency Save: {}\n\
         Panic: {}\n\n\
         Backtrace:\n{}\n",
        rc_data::VANILLA_VERSION,
        rc_data::DEFAULT_PROTOCOL_VERSION,
        platform_label(),
        sanitize_sensitive_text(gpu_info),
        if saved_local_server {
            "sent stop\\n"
        } else {
            "not running"
        },
        sanitize_sensitive_text(panic_summary),
        sanitize_sensitive_text(backtrace),
    );
    match std::fs::write(&path, body) {
        Ok(()) => {
            prune_old_crash_reports(crash_dir, MAX_RETAINED_CRASH_REPORTS);
            Some(path)
        }
        Err(err) => {
            let _ = err;
            None
        }
    }
}
