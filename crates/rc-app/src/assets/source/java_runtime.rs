//! Java runtime version probing, local discovery, and portable Adoptium JRE 21 download.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use zip::ZipArchive;

use super::discovery::unified_assets_root;
use super::downloader::{apply_no_window, detect_effective_proxy, http_get_string};
use super::hash::hash_file_sha256;
use super::manifest::extract_json_string_field;

/// N53 (v222): Parse the Java major version from `java -version` output (e.g. `"21.0.5"` -> `21`, `"1.8.0_402"` -> `8`).
pub fn parse_java_major_version(output: &str) -> Option<u32> {
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(q1) = trimmed.find('"') {
            if let Some(q2_rel) = trimmed[q1 + 1..].find('"') {
                let ver = &trimmed[q1 + 1..q1 + 1 + q2_rel];
                if let Some(major) = parse_java_semver_major(ver) {
                    return Some(major);
                }
            }
        }
        for tok in trimmed.split_whitespace() {
            if tok.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                if let Some(major) = parse_java_semver_major(tok) {
                    return Some(major);
                }
            }
        }
    }
    None
}

fn parse_java_semver_major(ver: &str) -> Option<u32> {
    let mut parts = ver.split(|c: char| !c.is_ascii_digit());
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next().and_then(|s| s.parse::<u32>().ok())
    } else {
        Some(first)
    }
}

/// N53 (v222): Run `<bin> -version` and return its Java major version if executable.
pub fn probe_java_major_version(bin: &Path) -> Option<u32> {
    let mut cmd = Command::new(bin);
    apply_no_window(&mut cmd);
    let out = cmd.arg("-version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_java_major_version(&stderr).or_else(|| parse_java_major_version(&stdout))
}

/// N53 (v222): Discover a Java 21+ executable.
/// Priority: `RUSTCRAFT_JAVA_BIN` > `assets/jre/bin/java(.exe)` > `JAVA_HOME` > `PATH` > common JVM directories.
pub fn discover_java_executable(assets_root: &Path) -> Option<(PathBuf, u32)> {
    let exe_name = if cfg!(target_os = "windows") {
        "java.exe"
    } else {
        "java"
    };
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(env_bin) = std::env::var("RUSTCRAFT_JAVA_BIN") {
        let t = env_bin.trim();
        if !t.is_empty() {
            candidates.push(PathBuf::from(t));
        }
    }

    // 1. Portable bundled JRE inside unified `assets/jre/`
    candidates.push(assets_root.join("jre").join("bin").join(exe_name));
    candidates.push(
        assets_root
            .join("jre")
            .join("Contents")
            .join("Home")
            .join("bin")
            .join(exe_name),
    );

    // 2. JAVA_HOME
    if let Ok(jh) = std::env::var("JAVA_HOME") {
        let t = jh.trim();
        if !t.is_empty() {
            candidates.push(PathBuf::from(t).join("bin").join(exe_name));
        }
    }

    // 3. PATH lookup (`java`)
    candidates.push(PathBuf::from(exe_name));

    // 4. Common OS JVM directories
    #[cfg(target_os = "windows")]
    {
        for base in [
            r"C:\Program Files\Eclipse Adoptium",
            r"C:\Program Files\Java",
            r"C:\Program Files\Microsoft",
            r"C:\Program Files\Zulu",
        ] {
            if let Ok(rd) = fs::read_dir(base) {
                for ent in rd.flatten() {
                    candidates.push(ent.path().join("bin").join("java.exe"));
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(rd) = fs::read_dir("/Library/Java/JavaVirtualMachines") {
            for ent in rd.flatten() {
                candidates.push(
                    ent.path()
                        .join("Contents")
                        .join("Home")
                        .join("bin")
                        .join("java"),
                );
            }
        }
        candidates.push(PathBuf::from("/opt/homebrew/opt/openjdk@21/bin/java"));
        candidates.push(PathBuf::from("/opt/homebrew/opt/openjdk/bin/java"));
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(rd) = fs::read_dir("/usr/lib/jvm") {
            for ent in rd.flatten() {
                candidates.push(ent.path().join("bin").join("java"));
            }
        }
    }

    for cand in candidates {
        let exists_or_path = cand.as_os_str() == exe_name || cand.is_file();
        if !exists_or_path {
            continue;
        }
        if let Some(major) = probe_java_major_version(&cand) {
            if major >= 21 {
                return Some((cand, major));
            }
        }
    }
    None
}

/// N53 (v222): Build the Adoptium v3 API endpoint for the current OS & CPU architecture (Temurin JRE 21).
pub fn adoptium_jre21_api_url() -> String {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "mac",
        _ => "linux",
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        "x86" => "x32",
        _ => "x64",
    };
    format!(
        "https://api.adoptium.net/v3/assets/latest/21/hotspot?architecture={arch}&image_type=jre&os={os}&vendor=eclipse"
    )
}

/// N53 (v222): Extract `(package_download_url, sha256_checksum)` from Adoptium v3 release JSON.
pub fn parse_adoptium_release_json(json: &str) -> Option<(String, String)> {
    let pkg_pos = json.find("\"package\"")?;
    let sub = &json[pkg_pos..];
    let obj_start = sub.find('{')?;
    let obj_end = sub[obj_start..].find('}')? + obj_start;
    let obj = &sub[obj_start..=obj_end];
    let link = extract_json_string_field(obj, "link")?;
    let checksum = extract_json_string_field(obj, "checksum")?;
    if link.starts_with("http") && checksum.len() == 64 {
        Some((link, checksum))
    } else {
        None
    }
}

/// N53 (v222): Ensure a Java 21+ runtime is available; if absent, download Adoptium Temurin JRE 21,
/// verify its SHA-256 checksum, extract into `assets/jre/`, and set executable permissions on Unix.
pub fn ensure_portable_java_21<F>(assets_root: &Path, mut on_progress: F) -> Result<PathBuf, String>
where
    F: FnMut(f32, &str, String),
{
    if let Some((bin, major)) = discover_java_executable(assets_root) {
        on_progress(
            1.0,
            "JAVA READY",
            format!("Java {major} ({})", bin.display()),
        );
        return Ok(bin);
    }

    let api_url = adoptium_jre21_api_url();
    on_progress(
        0.05,
        "FETCHING JAVA 21",
        "正在查询 Adoptium Temurin JRE 21...".to_owned(),
    );
    let meta = http_get_string(&api_url)?;
    let (pkg_url, expected_sha256) = parse_adoptium_release_json(&meta)
        .ok_or_else(|| "无法解析 Adoptium JRE 21 下载链接与 SHA-256".to_owned())?;

    let is_zip = pkg_url.to_ascii_lowercase().ends_with(".zip");
    let archive_name = if is_zip { "jre21.zip" } else { "jre21.tar.gz" };
    let archive_path = assets_root.join(archive_name);
    let part_path = assets_root.join(format!("{archive_name}.part"));

    on_progress(
        0.20,
        "DOWNLOADING JAVA 21",
        "正在下载便携版 Adoptium JRE 21...".to_owned(),
    );
    let proxy = detect_effective_proxy();
    rc_auth::http::http_download_part_with_resume(&pkg_url, &part_path, proxy.as_deref(), 600)
        .map_err(|e| format!("下载 Adoptium JRE 21 失败: {e}"))?;

    on_progress(
        0.75,
        "VERIFYING JAVA 21",
        "正在校验 JRE 21 SHA-256...".to_owned(),
    );
    let (_, actual_sha256) = hash_file_sha256(&part_path)?;
    if !actual_sha256.eq_ignore_ascii_case(&expected_sha256) {
        let _ = fs::remove_file(&part_path);
        return Err(format!(
            "JRE 21 SHA-256 校验失败 (期望 {expected_sha256}, 实际 {actual_sha256})"
        ));
    }
    crate::platform::atomic_replace_file(&part_path, &archive_path)
        .map_err(|e| format!("重命名 JRE 归档失败: {e}"))?;

    on_progress(
        0.85,
        "EXTRACTING JAVA 21",
        "正在解压便携版 JRE 21 至 assets/jre/...".to_owned(),
    );
    let staging = assets_root.join("jre_extract_tmp");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;

    if is_zip {
        let file = File::open(&archive_path).map_err(|e| e.to_string())?;
        let mut zip = ZipArchive::new(file).map_err(|e| format!("解压 JRE ZIP 失败: {e}"))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let out_path = staging.join(rel);
            if entry.is_dir() {
                let _ = fs::create_dir_all(&out_path);
            } else {
                if let Some(parent) = out_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let mut out_f = File::create(&out_path).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out_f).map_err(|e| e.to_string())?;
            }
        }
    } else {
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(&archive_path)
            .arg("-C")
            .arg(&staging)
            .status()
            .map_err(|e| format!("调用 tar 解压 JRE 失败: {e}"))?;
        if !status.success() {
            let _ = fs::remove_dir_all(&staging);
            return Err("tar 解压 JRE 21 失败".to_owned());
        }
    }
    let _ = fs::remove_file(&archive_path);

    let jre_dir = assets_root.join("jre");
    let _ = fs::remove_dir_all(&jre_dir);
    let mut top_dirs: Vec<PathBuf> = fs::read_dir(&staging)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    if top_dirs.len() == 1 {
        let inner = top_dirs.remove(0);
        fs::rename(&inner, &jre_dir).map_err(|e| format!("移动 JRE 目录失败: {e}"))?;
        let _ = fs::remove_dir_all(&staging);
    } else {
        fs::rename(&staging, &jre_dir).map_err(|e| format!("移动 JRE 目录失败: {e}"))?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for bin_rel in ["bin/java", "Contents/Home/bin/java"] {
            let candidate = jre_dir.join(bin_rel);
            if candidate.is_file() {
                let _ = fs::set_permissions(&candidate, fs::Permissions::from_mode(0o755));
            }
        }
    }

    discover_java_executable(assets_root)
        .map(|(bin, _)| {
            on_progress(1.0, "JAVA READY", "便携版 Java 21 已就绪".to_owned());
            bin
        })
        .ok_or_else(|| "解压后未能验证 assets/jre 中的 Java 21+".to_owned())
}

/// Check whether a Java 21+ runtime is available on the local machine or inside `assets/jre/`.
pub fn check_java_available() -> bool {
    discover_java_executable(&unified_assets_root()).is_some()
}
