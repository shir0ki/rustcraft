//! Cross-platform clipboard sanitization, read, and write helpers.

/// N42 (v211): Sanitize clipboard text by stripping ASCII/Unicode control characters
/// (converting newlines/tabs to single spaces) and truncating safely to `max_chars` UTF-8 scalars.
pub fn sanitize_clipboard_text(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in raw.chars() {
        if count >= max_chars {
            break;
        }
        if ch == '\r' || ch == '\n' || ch == '\t' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
                count += 1;
            }
        } else if !ch.is_control() {
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// N42 (v211): Read UTF-8 text from the OS clipboard across Windows (PowerShell/Win32),
/// macOS (`pbpaste`), and Linux (Wayland `wl-paste` / X11 `xclip` / `xsel`), sanitized and truncated.
pub fn clipboard_read(max_chars: usize) -> Option<String> {
    use std::process::Command;

    #[cfg(target_os = "windows")]
    let raw = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("powershell")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-Clipboard -Raw",
            ])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };

    #[cfg(target_os = "macos")]
    let raw = Command::new("pbpaste")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());

    #[cfg(all(unix, not(target_os = "macos")))]
    let raw = Command::new("wl-paste")
        .arg("--no-newline")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .or_else(|| {
            Command::new("xclip")
                .args(["-o", "-selection", "clipboard"])
                .output()
                .ok()
                .filter(|o| o.status.success())
        })
        .or_else(|| {
            Command::new("xsel")
                .args(["--clipboard", "--output"])
                .output()
                .ok()
                .filter(|o| o.status.success())
        })
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());

    #[cfg(not(any(target_os = "windows", unix)))]
    let raw: Option<String> = None;

    raw.map(|s| sanitize_clipboard_text(&s, max_chars))
        .filter(|s| !s.is_empty())
}

/// N42 (v211): Write UTF-8 text to the OS clipboard across Windows, macOS, and Linux via stdin
/// (zero shell interpolation, length-clamped and control-char sanitized).
pub fn clipboard_write(text: &str) -> bool {
    let clean = sanitize_clipboard_text(text, 4096);
    if clean.is_empty() {
        return false;
    }
    // P1-F7-05: Execute OS clipboard child process off the render thread to prevent 100-500ms frame stalls.
    #[cfg(any(target_os = "windows", unix))]
    {
        let _ = std::thread::Builder::new()
            .name("rc-clipboard".to_owned())
            .spawn(move || {
                use std::io::Write;
                use std::process::{Command, Stdio};
                let run_with_stdin = |prog: &str, args: &[&str]| -> bool {
                    let mut cmd = Command::new(prog);
                    #[cfg(target_os = "windows")]
                    {
                        use std::os::windows::process::CommandExt;
                        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                        cmd.creation_flags(CREATE_NO_WINDOW);
                    }
                    let Ok(mut child) = cmd
                        .args(args)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                    else {
                        return false;
                    };
                    if let Some(mut stdin) = child.stdin.take() {
                        let _ = stdin.write_all(clean.as_bytes());
                    }
                    child.wait().is_ok_and(|s| s.success())
                };
                #[cfg(target_os = "windows")]
                {
                    let _ = run_with_stdin(
                        "powershell",
                        &[
                            "-NoProfile",
                            "-NonInteractive",
                            "-Command",
                            "Set-Clipboard -Value ([Console]::In.ReadToEnd())",
                        ],
                    );
                }
                #[cfg(target_os = "macos")]
                {
                    let _ = run_with_stdin("pbcopy", &[]);
                }
                #[cfg(all(unix, not(target_os = "macos")))]
                {
                    let _ = run_with_stdin("wl-copy", &[])
                        || run_with_stdin("xclip", &["-selection", "clipboard"])
                        || run_with_stdin("xsel", &["--clipboard", "--input"]);
                }
            });
        true
    }
    #[cfg(not(any(target_os = "windows", unix)))]
    {
        let _ = clean;
        false
    }
}
