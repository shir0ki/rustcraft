//! Cross-platform OS path discovery & environment integration for
//! Windows, macOS (Intel & Apple Silicon), and Linux (x86_64 & ARM64).

mod clipboard;
mod crash_log;
mod paths;
mod sidecar_guard;

pub use clipboard::{clipboard_read, clipboard_write, sanitize_clipboard_text};
#[allow(unused_imports)]
pub use crash_log::{
    MAX_BLACKBOX_LOG_BYTES, MAX_RETAINED_CRASH_REPORTS, MAX_RETAINED_LOG_FILES,
    init_blackbox_logger, install_crash_panic_hook, log_blackbox, rotate_log_files,
    set_blackbox_gpu_info, write_crash_report,
};
#[allow(unused_imports)]
pub use paths::{
    discover_blocks_json, discover_minecraft_jar, is_macos_app_bundle, platform_label,
    resolve_save_path, user_data_dir,
};
#[allow(unused_imports)]
pub use rc_config::redact::{
    sanitize_log_path, sanitize_log_path_with_homes, sanitize_sensitive_text,
};
pub use sidecar_guard::open_directory_in_file_manager;
#[cfg(feature = "offline-sandbox")]
pub use sidecar_guard::{
    SidecarJobGuard, configure_sidecar_parent_death_signal, detect_host_memory_mb,
};

#[cfg(windows)]
fn move_file_ex_replace(tmp: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    unsafe extern "system" {
        fn MoveFileExW(lp_existing: *const u16, lp_new: *const u16, dw_flags: u32) -> i32;
    }
    let src_w: Vec<u16> = tmp
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = dst
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: both pointers are valid NUL-terminated UTF-16 buffers for the duration of the call.
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Cross-platform atomic file replacement (`tmp` -> `dst`).
/// On Windows, uses `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` with
/// bounded backoff retry to handle transient AV/indexer locks without ever leaving `dst` missing.
/// Removes `tmp` if replacement fails.
pub(crate) fn atomic_replace_file(
    tmp: &std::path::Path,
    dst: &std::path::Path,
) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let mut last_err = std::io::Error::other("atomic replace failed");
        for attempt in 0..5u64 {
            match move_file_ex_replace(tmp, dst) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = e;
                    std::thread::sleep(std::time::Duration::from_millis(10 * (attempt + 1)));
                }
            }
        }
        let _ = std::fs::remove_file(tmp);
        Err(last_err)
    }
    #[cfg(not(windows))]
    {
        match std::fs::rename(tmp, dst) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                let _ = std::fs::remove_file(tmp);
                Err(first_err)
            }
        }
    }
}

#[cfg(test)]
mod n42_clipboard_tests {
    use super::crash_log::{append_blackbox_line_to, write_crash_report_to};
    use super::*;

    #[test]
    fn sanitize_clipboard_strips_controls_and_truncates_utf8() {
        let raw = "你好\x00世界\r\n第二行\t\x1b[31m结束";
        let clean = sanitize_clipboard_text(raw, 12);
        assert!(!clean.contains('\x00'));
        assert!(!clean.contains('\r'));
        assert!(!clean.contains('\n'));
        assert!(!clean.contains('\x1b'));
        assert!(clean.chars().count() <= 12);
        assert!(clean.starts_with("你好世界 第二行"));
    }

    #[test]
    fn n50_sanitize_log_path_redacts_windows_macos_and_linux_homes() {
        let win = r#"Failed to read C:\Users\Alice\AppData\Roaming\RustCraft\settings.json"#;
        let sanitized_win = sanitize_log_path_with_homes(win, &[r"C:\Users\Alice"]);
        assert!(sanitized_win.contains("<USER_HOME>"));
        assert!(!sanitized_win.contains("Alice"));

        let win_generic = r#"Crash at D:\Users\Bob\Desktop\rustcraft.world"#;
        let sanitized_win_g = sanitize_log_path_with_homes(win_generic, &[]);
        assert_eq!(
            sanitized_win_g,
            r#"Crash at <USER_HOME>\Desktop\rustcraft.world"#
        );

        let mac = "Loaded /Users/testuser/Library/Application Support/RustCraft/logs/latest.log";
        let sanitized_mac = sanitize_log_path_with_homes(mac, &[]);
        assert_eq!(
            sanitized_mac,
            "Loaded <USER_HOME>/Library/Application Support/RustCraft/logs/latest.log"
        );

        let linux = "Saved /home/devuser/.local/share/rustcraft/screenshots/a.png";
        let sanitized_linux = sanitize_log_path_with_homes(linux, &[]);
        assert_eq!(
            sanitized_linux,
            "Saved <USER_HOME>/.local/share/rustcraft/screenshots/a.png"
        );
    }

    #[test]
    fn f45_sanitize_sensitive_text_redacts_tokens_jwts_and_private_keys() {
        let raw = concat!(
            "Authorization: Bearer super_secret_token_12345 ",
            "XBL3.0 x=123456789;abcdef_xsts_secret ",
            "jwt=eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3OCJ9.c2lnbmF0dXJlMTIz ",
            r#"{"access_token": "mc_live_tok_999", "refresh_token": "ref_888", "private_key": "raw_priv_000"} "#,
            "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC\n-----END PRIVATE KEY-----"
        );
        let clean = sanitize_sensitive_text(raw);
        assert!(!clean.contains("super_secret_token_12345"));
        assert!(!clean.contains("abcdef_xsts_secret"));
        assert!(!clean.contains("eyJhbGciOiJSUzI1NiJ9"));
        assert!(!clean.contains("mc_live_tok_999"));
        assert!(!clean.contains("ref_888"));
        assert!(!clean.contains("raw_priv_000"));
        assert!(!clean.contains("MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC"));
        assert!(clean.contains("Bearer [REDACTED_TOKEN]"));
        assert!(clean.contains("XBL3.0 [REDACTED_TOKEN]"));
        assert!(clean.contains("[REDACTED_JWT]"));
        assert!(clean.contains("[REDACTED_PRIVATE_KEY]"));
    }

    #[test]
    fn f45_log_rotation_enforces_size_and_retention_count() {
        let tmp =
            std::env::temp_dir().join(format!("rustcraft_f45_log_rot_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // Trigger multiple rotations with a tiny 128-byte cap and max 3 retained files.
        for i in 0..12 {
            append_blackbox_line_to(
                &tmp,
                128,
                3,
                "INFO",
                &format!(
                    "entry-{i} access_token=secret_{i} padding_padding_padding_padding_padding"
                ),
            );
        }
        assert!(tmp.join("latest.log").is_file());
        assert!(tmp.join("latest.1.log").is_file());
        assert!(tmp.join("latest.2.log").is_file());
        assert!(
            !tmp.join("latest.3.log").exists(),
            "must not retain more than 3 log files"
        );

        let latest_content = std::fs::read_to_string(tmp.join("latest.log")).unwrap();
        assert!(
            !latest_content.contains("secret_"),
            "log entries must redact tokens"
        );
        assert!(latest_content.contains("access_token=[REDACTED]"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn f45_crash_report_writes_sanitized_file() {
        let tmp = std::env::temp_dir().join(format!("rustcraft_f45_crash_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let path = write_crash_report_to(
            &tmp,
            "Vulkan TestGPU",
            "panic with Bearer secret_bearer_xyz",
            "-----BEGIN RSA PRIVATE KEY-----\nSECRETKEYDATA\n-----END RSA PRIVATE KEY-----",
            false,
        )
        .expect("crash report should be written");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("secret_bearer_xyz"));
        assert!(!text.contains("SECRETKEYDATA"));
        assert!(text.contains("[REDACTED_TOKEN]"));
        assert!(text.contains("[REDACTED_PRIVATE_KEY]"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn atomic_replace_file_overwrites_existing_destination() {
        let dir = std::env::temp_dir().join(format!(
            "rc_platform_atomic_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let dst = dir.join("target.txt");
        let tmp = dir.join("target.txt.tmp");
        std::fs::write(&dst, b"old-payload").expect("write old");
        std::fs::write(&tmp, b"new-payload").expect("write tmp");
        atomic_replace_file(&tmp, &dst).expect("atomic replace");
        assert_eq!(std::fs::read(&dst).expect("read dst"), b"new-payload");
        assert!(!tmp.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
