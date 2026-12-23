//! Unified Game Assets Directory & Automatic File Integrity Verification.
//!
//! Enforces a single, self-contained game assets layout where all textures,
//! music/sound effects, and the local Java singleplayer server backend live
//! together under one unified directory (`assets/` by default, or
//! `RUSTCRAFT_ASSETS_DIR`):
//!
//! ```text
//! assets/
//!   ├── minecraft.jar (or client.jar)   # Vanilla block & item textures
//!   ├── server/
//!   │   ├── server.jar                  # Local Java server backend for Singleplayer
//!   │   ├── eula.txt                    # Auto-generated on singleplayer boot
//!   │   └── server.properties           # Bound to 127.0.0.1, offline-mode=false
//!   ├── sounds/                         # Vanilla SFX folders (dig_stone/, ui_click/, ...)
//!   │   └── music/                      # Vanilla OGG/WAV music tracks
//!   ├── music/                          # Alternative direct music folder inside assets/
//!   └── integrity_manifest.json         # Auto-generated & verified SHA-256 checksums
//! ```
//!
//! Strictly NEVER scavenges or falls back to external launcher folders
//! (`.minecraft`, PrismLauncher, PojavLauncher, etc.).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use zip::ZipArchive;

/// Severity of an integrity check finding.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum IssueSeverity {
    Missing,
    Corrupted,
}

/// A single missing or corrupted file detected in the unified assets directory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IntegrityIssue {
    pub severity: IssueSeverity,
    pub relative_path: String,
    pub detail: String,
}

/// Complete integrity verification report for the unified `assets/` directory.
#[derive(Clone, Debug, Default)]
pub struct IntegrityReport {
    pub root: PathBuf,
    pub textures_ok: bool,
    pub texture_jar: Option<PathBuf>,
    pub texture_entries: usize,
    pub music_ok: bool,
    pub music_count: usize,
    pub sfx_count: usize,
    pub server_jar_ok: bool,
    pub server_jar: Option<PathBuf>,
    pub java_available: bool,
    pub manifest_verified_files: usize,
    pub manifest_generated: bool,
    pub issues: Vec<IntegrityIssue>,
}

impl IntegrityReport {
    /// Returns `true` only when textures, music/SFX, local Java server JAR,
    /// Java runtime, and SHA-256 manifest checks all pass with zero issues.
    pub fn is_fully_intact(&self) -> bool {
        self.textures_ok
            && self.music_ok
            && self.server_jar_ok
            && self.java_available
            && self.issues.is_empty()
    }

    /// Returns `true` when the local Java server backend can boot for Singleplayer
    /// (server.jar valid + Java runtime present + no corruption issues on server.jar).
    pub fn can_boot_local_server(&self) -> bool {
        self.server_jar_ok
            && self.java_available
            && !self.issues.iter().any(|i| {
                i.severity == IssueSeverity::Corrupted && i.relative_path.starts_with("server/")
            })
    }

    /// Compact one-line summary for console logging and HUD toast notifications.
    pub fn summary_line(&self) -> String {
        if self.is_fully_intact() {
            format!(
                "文件完整性校验通过 ({} 材质, {} 音乐, {} 音效, 本地Java服务端就绪)",
                self.texture_entries, self.music_count, self.sfx_count
            )
        } else {
            let missing = self
                .issues
                .iter()
                .filter(|i| i.severity == IssueSeverity::Missing)
                .count();
            let corrupt = self
                .issues
                .iter()
                .filter(|i| i.severity == IssueSeverity::Corrupted)
                .count();
            format!(
                "资源完整性异常: 缺失 {missing} 项, 损坏 {corrupt} 项 (目录: {})",
                self.root.display()
            )
        }
    }
}

/// Resolve the single canonical unified game assets root directory.
///
/// Precedence:
/// 1. `RUSTCRAFT_ASSETS_DIR` environment variable (if set and non-empty).
/// 2. `./assets` in the current working directory.
/// 3. `<exe_dir>/assets` ONLY if `./assets` does not exist and `<exe_dir>/assets` exists.
///
/// Strictly NEVER searches `.minecraft`, `PrismLauncher`, `PojavLauncher`, or other external paths.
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
}

/// Resolve the vanilla client texture JAR strictly inside the unified `assets/` directory.
/// Checks `assets/minecraft.jar` then `assets/client.jar` (or an explicit CLI override path).
pub fn resolve_textures_jar(root: &Path, cli_override: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = cli_override {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    for name in ["minecraft.jar", "client.jar"] {
        let candidate = root.join(name);
        if candidate.is_file() {
            return Some(candidate);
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

/// Check whether a `java` binary is available on the local machine.
pub fn check_java_available() -> bool {
    let java_bin = std::env::var("RUSTCRAFT_JAVA_BIN").unwrap_or_else(|_| "java".to_owned());
    Command::new(java_bin)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Run a full automatic file integrity check on the unified `assets/` directory:
/// - Textures JAR (`minecraft.jar` / `client.jar`) ZIP integrity + core texture entries
/// - Audio & Music (`sounds/` + `sounds/music/` + `music/`) OGG/WAV header integrity
/// - Local Java Server JAR (`server/server.jar`) ZIP integrity + `META-INF/MANIFEST.MF`
/// - SHA-256 + byte-length verification against `assets/integrity_manifest.json`
pub fn verify_game_assets_integrity(root: &Path) -> IntegrityReport {
    ensure_unified_layout(root);

    let mut issues: Vec<IntegrityIssue> = Vec::new();
    let mut tracked_files: Vec<(String, PathBuf)> = Vec::new();

    // 1. Verify unified client texture JAR
    let texture_jar = resolve_textures_jar(root, None);
    let mut textures_ok = false;
    let mut texture_entries = 0usize;
    if let Some(ref jar_path) = texture_jar {
        let rel = rel_slash(root, jar_path);
        tracked_files.push((rel.clone(), jar_path.clone()));
        match inspect_texture_jar(jar_path) {
            Ok(count) => {
                texture_entries = count;
                textures_ok = count > 0;
            }
            Err(err) => {
                issues.push(IntegrityIssue {
                    severity: IssueSeverity::Corrupted,
                    relative_path: rel,
                    detail: format!("材质包校验失败: {err}"),
                });
            }
        }
    } else {
        issues.push(IntegrityIssue {
            severity: IssueSeverity::Missing,
            relative_path: "minecraft.jar".to_owned(),
            detail: "统一资源目录缺少原版材质包 (请将原版 client/minecraft.jar 放入 assets/minecraft.jar)".to_owned(),
        });
    }

    // 2. Verify unified SFX & Music audio files (strictly inside assets/sounds/ & assets/music/)
    let mut music_files: Vec<PathBuf> = Vec::new();
    let mut sfx_files: Vec<PathBuf> = Vec::new();
    collect_unified_audio(root, &mut sfx_files, &mut music_files);

    let mut valid_music = 0usize;
    for path in &music_files {
        let rel = rel_slash(root, path);
        tracked_files.push((rel.clone(), path.clone()));
        if validate_audio_magic(path) {
            valid_music += 1;
        } else {
            issues.push(IntegrityIssue {
                severity: IssueSeverity::Corrupted,
                relative_path: rel,
                detail: "音乐文件头损坏或为空 (非有效 OGG/WAV 文件)".to_owned(),
            });
        }
    }

    let mut valid_sfx = 0usize;
    for path in &sfx_files {
        let rel = rel_slash(root, path);
        tracked_files.push((rel.clone(), path.clone()));
        if validate_audio_magic(path) {
            valid_sfx += 1;
        } else {
            issues.push(IntegrityIssue {
                severity: IssueSeverity::Corrupted,
                relative_path: rel,
                detail: "音效文件头损坏或为空 (非有效 OGG/WAV 文件)".to_owned(),
            });
        }
    }

    let music_ok = valid_music > 0;
    if !music_ok {
        issues.push(IntegrityIssue {
            severity: IssueSeverity::Missing,
            relative_path: "sounds/music/".to_owned(),
            detail: "统一资源目录缺少音乐文件 (请将 OGG/WAV 音乐放入 assets/sounds/music/ 或 assets/music/)".to_owned(),
        });
    }

    // 3. Verify local Java singleplayer server JAR
    let server_jar = resolve_server_jar(root);
    let mut server_jar_ok = false;
    if let Some(ref sjar) = server_jar {
        let rel = rel_slash(root, sjar);
        tracked_files.push((rel.clone(), sjar.clone()));
        match inspect_server_jar(sjar) {
            Ok(()) => server_jar_ok = true,
            Err(err) => {
                issues.push(IntegrityIssue {
                    severity: IssueSeverity::Corrupted,
                    relative_path: rel,
                    detail: format!("本地 Java 服务端 JAR 损坏: {err}"),
                });
            }
        }
    } else {
        issues.push(IntegrityIssue {
            severity: IssueSeverity::Missing,
            relative_path: "server/server.jar".to_owned(),
            detail: "缺少本地单人模式 Java 服务端 (请将原版 server.jar 放入 assets/server/server.jar)".to_owned(),
        });
    }

    let java_available = check_java_available();
    if !java_available {
        issues.push(IntegrityIssue {
            severity: IssueSeverity::Missing,
            relative_path: "java".to_owned(),
            detail: "未检测到本地 Java 运行环境 (PATH 中缺少 java，单人模式需要 Java 21+)".to_owned(),
        });
    }

    // 4. SHA-256 + byte-size manifest verification (`assets/integrity_manifest.json`)
    tracked_files.sort_by(|a, b| a.0.cmp(&b.0));
    tracked_files.dedup_by(|a, b| a.0 == b.0);

    let manifest_path = root.join("integrity_manifest.json");
    let mut manifest_verified_files = 0usize;
    let mut manifest_generated = false;

    if manifest_path.is_file() {
        if let Ok(raw) = fs::read_to_string(&manifest_path) {
            let expected = parse_manifest(&raw);
            for (rel, (exp_size, exp_sha256)) in &expected {
                let full = root.join(rel);
                if !full.is_file() {
                    issues.push(IntegrityIssue {
                        severity: IssueSeverity::Missing,
                        relative_path: rel.clone(),
                        detail: "清单记录的文件已丢失".to_owned(),
                    });
                    continue;
                }
                match hash_file_sha256(&full) {
                    Ok((actual_size, actual_hash)) => {
                        if actual_size != *exp_size || actual_hash != *exp_sha256 {
                            issues.push(IntegrityIssue {
                                severity: IssueSeverity::Corrupted,
                                relative_path: rel.clone(),
                                detail: format!(
                                    "SHA-256 完整性校验不匹配 (期望 {} 字节, 实际 {} 字节)",
                                    exp_size, actual_size
                                ),
                            });
                        } else {
                            manifest_verified_files += 1;
                        }
                    }
                    Err(e) => {
                        issues.push(IntegrityIssue {
                            severity: IssueSeverity::Corrupted,
                            relative_path: rel.clone(),
                            detail: format!("无法读取文件进行校验: {e}"),
                        });
                    }
                }
            }
        }
    } else if !tracked_files.is_empty() && issues.iter().all(|i| i.severity != IssueSeverity::Corrupted) {
        let mut entries = BTreeMap::new();
        for (rel, full) in &tracked_files {
            if let Ok((sz, sha)) = hash_file_sha256(full) {
                entries.insert(rel.clone(), (sz, sha));
                manifest_verified_files += 1;
            }
        }
        if !entries.is_empty() && write_manifest(&manifest_path, &entries).is_ok() {
            manifest_generated = true;
        }
    }

    IntegrityReport {
        root: root.to_path_buf(),
        textures_ok,
        texture_jar,
        texture_entries,
        music_ok,
        music_count: valid_music,
        sfx_count: valid_sfx,
        server_jar_ok,
        server_jar,
        java_available,
        manifest_verified_files,
        manifest_generated,
        issues,
    }
}

fn inspect_texture_jar(path: &Path) -> Result<usize, String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(f).map_err(|e| format!("无效的 ZIP/JAR 归档: {e}"))?;
    let mut count = 0usize;
    let mut has_block = false;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name();
        if name.starts_with("assets/minecraft/textures/block/") && name.ends_with(".png") {
            has_block = true;
            count += 1;
        } else if name.starts_with("assets/minecraft/textures/item/") && name.ends_with(".png") {
            count += 1;
        }
    }
    if !has_block || count == 0 {
        return Err("归档中缺少 assets/minecraft/textures/block/*.png 贴图".to_owned());
    }
    Ok(count)
}

fn inspect_server_jar(path: &Path) -> Result<(), String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(f).map_err(|e| format!("无效的 JAR 归档: {e}"))?;
    if zip.by_name("META-INF/MANIFEST.MF").is_err() {
        return Err("JAR 缺少 META-INF/MANIFEST.MF".to_owned());
    }
    Ok(())
}

/// Verify audio file is non-empty and starts with a valid OGG (`OggS`) or WAV (`RIFF`) header.
pub fn validate_audio_magic(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else { return false };
    let mut hdr = [0u8; 4];
    if f.read_exact(&mut hdr).is_err() {
        return false;
    }
    &hdr == b"OggS" || &hdr == b"RIFF"
}

fn collect_unified_audio(root: &Path, sfx_out: &mut Vec<PathBuf>, music_out: &mut Vec<PathBuf>) {
    let sounds_root = root.join("sounds");
    if sounds_root.is_dir() {
        walk_audio_dir(&sounds_root, &sounds_root.join("music"), sfx_out, music_out);
    }
    let direct_music = root.join("music");
    if direct_music.is_dir() {
        collect_audio_flat_recursive(&direct_music, music_out);
    }
    sfx_out.sort();
    music_out.sort();
}

fn walk_audio_dir(
    dir: &Path,
    music_subdir: &Path,
    sfx_out: &mut Vec<PathBuf>,
    music_out: &mut Vec<PathBuf>,
) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if p == music_subdir {
                collect_audio_flat_recursive(&p, music_out);
            } else {
                walk_audio_dir(&p, music_subdir, sfx_out, music_out);
            }
        } else if is_audio_ext(&p) {
            sfx_out.push(p);
        }
    }
}

fn collect_audio_flat_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_audio_flat_recursive(&p, out);
        } else if is_audio_ext(&p) {
            out.push(p);
        }
    }
}

fn is_audio_ext(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some("ogg" | "wav" | "OGG" | "WAV")
    )
}

fn rel_slash(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn write_manifest(path: &Path, entries: &BTreeMap<String, (u64, String)>) -> Result<(), String> {
    let mut out = String::from("{\n  \"version\": 1,\n  \"files\": {\n");
    let len = entries.len();
    for (i, (rel, (size, sha))) in entries.iter().enumerate() {
        let comma = if i + 1 < len { "," } else { "" };
        out.push_str(&format!(
            "    \"{rel}\": {{ \"size\": {size}, \"sha256\": \"{sha}\" }}{comma}\n"
        ));
    }
    out.push_str("  }\n}\n");
    fs::write(path, out).map_err(|e| e.to_string())
}

fn parse_manifest(raw: &str) -> BTreeMap<String, (u64, String)> {
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        let line = line.trim();
        if !line.starts_with('"') || !line.contains("\"sha256\"") || !line.contains("\"size\"") {
            continue;
        }
        let Some(end_key) = line[1..].find('"') else { continue };
        let rel = &line[1..1 + end_key];

        let size = line.find("\"size\"").and_then(|p| {
            let rest = &line[p + 6..];
            let colon = rest.find(':')?;
            let digits: String = rest[colon + 1..]
                .chars()
                .skip_while(|c| c.is_whitespace())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse::<u64>().ok()
        });
        let sha = line.find("\"sha256\"").and_then(|p| {
            let rest = &line[p + 8..];
            let q1 = rest.find('"')?;
            let after = &rest[q1 + 1..];
            let q2 = after.find('"')?;
            Some(after[..q2].to_owned())
        });
        if let (Some(sz), Some(h)) = (size, sha) {
            map.insert(rel.to_owned(), (sz, h));
        }
    }
    map
}

/// Compute `(byte_len, lowercase_hex_sha256)` of a file using pure-Rust streaming SHA-256.
pub fn hash_file_sha256(path: &Path) -> Result<(u64, String), String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16384];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok((total, hasher.finalize_hex()))
}

/// Minimal, dependency-free FIPS 180-4 SHA-256 implementation for asset integrity checks.
struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    fn finalize_hex(mut self) -> String {
        let total_bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut hex = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{word:08x}");
        }
        hex
    }
}


// =============================================================================
// Built-in Official Mojang Asset Auto-Downloader (SHA-1 verified + Proxy aware)
// =============================================================================

/// Result of an automatic asset synchronization pass.
#[derive(Clone, Debug)]
pub struct DownloadSyncResult {
    pub version_id: String,
    pub downloaded_client_jar: bool,
    pub downloaded_server_jar: bool,
    pub downloaded_sfx: usize,
    pub downloaded_music: usize,
    pub report: IntegrityReport,
}

/// Automatically download any missing or corrupted unified assets (`minecraft.jar`,
/// `server/server.jar`, vanilla SFX & music) directly from Mojang's official version
/// manifest into `root`, verifying every file's SHA-1 hash and reporting live progress
/// `(0.0..=1.0, stage, detail)` for the startup loading bar.
///
/// Honors environment overrides:
/// - `RUSTCRAFT_OFFLINE=1`: skips network download and returns local integrity report.
/// - `RUSTCRAFT_MC_VERSION`: target version ID (default: `"latest"` release).
/// - `RUSTCRAFT_MANIFEST_URL`: custom manifest mirror URL.
/// - `RUSTCRAFT_RESOURCES_URL`: custom resources mirror base URL.
/// - `RUSTCRAFT_PROXY` / `HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY`: proxy server URL.
pub fn auto_download_missing_assets_with_progress<F>(
    root: &Path,
    mut on_progress: F,
) -> Result<DownloadSyncResult, String>
where
    F: FnMut(f32, &str, String),
{
    ensure_unified_layout(root);
    let initial = verify_game_assets_integrity(root);
    let need_client = !initial.textures_ok
        || initial.issues.iter().any(|i| i.relative_path == "minecraft.jar");
    let need_server = !initial.server_jar_ok
        || initial.issues.iter().any(|i| i.relative_path.starts_with("server/"));
    let need_audio = !initial.music_ok
        || initial.sfx_count == 0
        || initial.issues.iter().any(|i| {
            i.severity == IssueSeverity::Corrupted
                && (i.relative_path.starts_with("sounds/") || i.relative_path.starts_with("music/"))
        });

    let need_panorama = (0..6).any(|i| {
        let p = root.join("panorama").join(format!("panorama_{i}.png"));
        fs::metadata(&p).map(|m| m.len() < 1024).unwrap_or(true)
    });

    if !need_client && !need_server && !need_audio && !need_panorama {
        on_progress(1.0, "VERIFYING ASSETS", "ALL ASSETS INTACT".to_owned());
        return Ok(DownloadSyncResult {
            version_id: "cached".to_owned(),
            downloaded_client_jar: false,
            downloaded_server_jar: false,
            downloaded_sfx: 0,
            downloaded_music: 0,
            report: initial,
        });
    }

    if std::env::var("RUSTCRAFT_OFFLINE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        return Err("RUSTCRAFT_OFFLINE=1 已启用，跳过联网资源拉取".to_owned());
    }

    let manifest_url = std::env::var("RUSTCRAFT_MANIFEST_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json".to_owned()
        });
    let resources_base = std::env::var("RUSTCRAFT_RESOURCES_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://resources.download.minecraft.net".to_owned());
    let requested_ver = std::env::var("RUSTCRAFT_MC_VERSION")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "latest".to_owned());

    on_progress(0.04, "FETCHING MANIFEST", "CONNECTING MOJANG MANIFEST...".to_owned());
    let manifest_json = http_get_string(&manifest_url)?;
    let (version_id, version_url) = resolve_manifest_version(&manifest_json, &requested_ver)?;

    on_progress(
        0.10,
        "FETCHING MANIFEST",
        format!("RESOLVING VERSION {version_id}..."),
    );
    let version_json = http_get_string(&version_url)?;

    let mut downloaded_client_jar = false;
    let mut downloaded_server_jar = false;
    let mut downloaded_sfx = 0usize;
    let mut downloaded_music = 0usize;

    // 1. Download client textures JAR (`assets/minecraft.jar`) with SHA-1 check
    if need_client {
        if let Some((url, sha1, size)) = extract_download_entry(&version_json, "client") {
            let jar_path = root.join("minecraft.jar");
            let mb = size as f64 / (1024.0 * 1024.0);
            on_progress(
                0.16,
                "DOWNLOADING TEXTURES",
                format!("MINECRAFT {version_id} ({mb:.1} MB)"),
            );
            if !file_matches_sha1(&jar_path, &sha1) {
                http_download_verified_sha1(&url, &jar_path, &sha1)?;
                downloaded_client_jar = true;
            }
        } else {
            return Err(format!("版本清单 {version_id} 缺少 downloads.client 条目"));
        }
    }

    // 2. Download local Java singleplayer server JAR (`assets/server/server.jar`) with SHA-1 check
    if need_server {
        if let Some((url, sha1, size)) = extract_download_entry(&version_json, "server") {
            let server_path = root.join("server").join("server.jar");
            let mb = size as f64 / (1024.0 * 1024.0);
            on_progress(
                0.42,
                "DOWNLOADING SERVER",
                format!("JAVA SERVER {version_id} ({mb:.1} MB)"),
            );
            if !file_matches_sha1(&server_path, &sha1) {
                http_download_verified_sha1(&url, &server_path, &sha1)?;
                downloaded_server_jar = true;
            }
        } else {
            return Err(format!("版本清单 {version_id} 缺少 downloads.server 条目"));
        }
    }

    // 3. Download official Mojang panorama_0..5.png + vanilla SFX/Music OGGs from assetIndex
    if need_audio || need_panorama {
        if let Some((idx_id, idx_url, idx_sha1)) = extract_asset_index(&version_json) {
            on_progress(
                0.62,
                "FETCHING AUDIO INDEX",
                format!("ASSET INDEX {idx_id}..."),
            );
            let idx_cache = root.join("sounds").join(format!("index_{idx_id}.json"));
            let idx_json = if file_matches_sha1(&idx_cache, &idx_sha1) {
                fs::read_to_string(&idx_cache).map_err(|e| e.to_string())?
            } else {
                http_download_verified_sha1(&idx_url, &idx_cache, &idx_sha1)?;
                fs::read_to_string(&idx_cache).map_err(|e| e.to_string())?
            };

            if need_panorama {
                let pano_dir = root.join("panorama");
                let _ = fs::create_dir_all(&pano_dir);
                for i in 0..6 {
                    let key = format!("minecraft/textures/gui/title/background/panorama_{i}.png");
                    if let Some(pos) = idx_json.find(&format!("\"{key}\"")) {
                        let sub = &idx_json[pos..];
                        if let Some(obj_s) = sub.find('{') {
                            let obj_tail = &sub[obj_s..];
                            let obj_slice = obj_tail.find('}').map(|e| &obj_tail[..=e]).unwrap_or(obj_tail);
                            if let Some(hash) = extract_json_string_field(obj_slice, "hash") {
                                if hash.len() >= 40 {
                                    let dst = pano_dir.join(format!("panorama_{i}.png"));
                                    if !file_matches_sha1(&dst, &hash) {
                                        let url = format!("{}/{}/{}", resources_base.trim_end_matches('/'), &hash[..2], hash);
                                        on_progress(0.63 + (i as f32 / 6.0) * 0.02, "DOWNLOADING PANORAMA", format!("panorama_{i}.png"));
                                        let _ = http_download_verified_sha1(&url, &dst, &hash);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let targets = if need_audio { plan_unified_audio_downloads(&idx_json, root) } else { Vec::new() };
            let total = targets.len().max(1);
            for (i, (is_music, hash, dest)) in targets.iter().enumerate() {
                let frac = 0.65 + ((i + 1) as f32 / total as f32) * 0.30;
                on_progress(
                    frac,
                    "DOWNLOADING AUDIO",
                    format!("AUDIO {} / {}", i + 1, total),
                );
                if file_matches_sha1(dest, hash) && validate_audio_magic(dest) {
                    continue;
                }
                if let Some(parent) = dest.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let url = format!(
                    "{}/{}/{}",
                    resources_base.trim_end_matches('/'),
                    &hash[..2],
                    hash
                );
                if http_download_verified_sha1(&url, dest, hash).is_ok() {
                    if *is_music {
                        downloaded_music += 1;
                    } else {
                        downloaded_sfx += 1;
                    }
                }
            }
        }
    }

    // 4. Refresh SHA-256 `integrity_manifest.json` after successful sync
    on_progress(0.97, "VERIFYING INTEGRITY", "UPDATING SHA-256 MANIFEST...".to_owned());
    let manifest_path = root.join("integrity_manifest.json");
    if downloaded_client_jar || downloaded_server_jar || downloaded_sfx > 0 || downloaded_music > 0
    {
        let _ = fs::remove_file(&manifest_path);
    }
    let report = verify_game_assets_integrity(root);
    on_progress(1.0, "ASSETS READY", report.summary_line());

    Ok(DownloadSyncResult {
        version_id,
        downloaded_client_jar,
        downloaded_server_jar,
        downloaded_sfx,
        downloaded_music,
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
fn apply_no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn apply_no_window(_cmd: &mut Command) {}

/// Detect proxy from environment variables first, then fall back to Windows
/// System Proxy (`HKCU\...\Internet Settings\ProxyServer`) so double-clicking
/// the app outside a terminal automatically honors Xray/Clash/v2rayN system proxy.
fn detect_effective_proxy() -> Option<&'static str> {
    static CACHED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    CACHED
        .get_or_init(|| {
            for key in [
                "RUSTCRAFT_PROXY",
                "HTTPS_PROXY",
                "https_proxy",
                "HTTP_PROXY",
                "http_proxy",
                "ALL_PROXY",
                "all_proxy",
            ] {
                if let Ok(val) = std::env::var(key) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_owned());
                    }
                }
            }
            #[cfg(target_os = "windows")]
            {
                if let Some(sys_proxy) = read_windows_system_proxy() {
                    println!("[assets] detected Windows system proxy: {sys_proxy}");
                    return Some(sys_proxy);
                }
            }
            None
        })
        .as_deref()
}

#[cfg(target_os = "windows")]
fn read_windows_system_proxy() -> Option<String> {
    const REG_PATH: &str =
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";

    let mut enable_cmd = Command::new("reg.exe");
    enable_cmd.args(["query", REG_PATH, "/v", "ProxyEnable"]);
    apply_no_window(&mut enable_cmd);
    let enable_out = enable_cmd.output().ok()?;
    if !enable_out.status.success() {
        return None;
    }
    let enable_txt = String::from_utf8_lossy(&enable_out.stdout);
    let enabled = enable_txt
        .lines()
        .any(|l| l.contains("ProxyEnable") && l.contains("0x1"));
    if !enabled {
        return None;
    }

    let mut srv_cmd = Command::new("reg.exe");
    srv_cmd.args(["query", REG_PATH, "/v", "ProxyServer"]);
    apply_no_window(&mut srv_cmd);
    let srv_out = srv_cmd.output().ok()?;
    if !srv_out.status.success() {
        return None;
    }
    let srv_txt = String::from_utf8_lossy(&srv_out.stdout);
    let raw_val = srv_txt.lines().find_map(|line| {
        let idx = line.find("REG_SZ")?;
        let v = line[idx + "REG_SZ".len()..].trim();
        if v.is_empty() { None } else { Some(v) }
    })?;

    parse_windows_proxy_server(raw_val)
}

#[cfg(target_os = "windows")]
fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    // Single proxy address like `127.0.0.1:10808` or `http://127.0.0.1:10808`
    if !raw.contains('=') {
        return Some(if raw.contains("://") {
            raw.to_owned()
        } else {
            format!("http://{raw}")
        });
    }
    // Per-scheme mapping like `http=127.0.0.1:10808;https=127.0.0.1:10808;socks=127.0.0.1:10809`
    let mut https_p = None;
    let mut http_p = None;
    let mut socks_p = None;
    for part in raw.split(';') {
        if let Some((scheme, addr)) = part.split_once('=') {
            let addr = addr.trim();
            if addr.is_empty() {
                continue;
            }
            match scheme.trim().to_ascii_lowercase().as_str() {
                "https" => https_p = Some(addr),
                "http" => http_p = Some(addr),
                "socks" | "socks5" => socks_p = Some(addr),
                _ => {}
            }
        }
    }
    if let Some(a) = https_p.or(http_p) {
        return Some(if a.contains("://") {
            a.to_owned()
        } else {
            format!("http://{a}")
        });
    }
    socks_p.map(|a| {
        if a.contains("://") {
            a.to_owned()
        } else {
            format!("socks5h://{a}")
        }
    })
}

fn build_curl_command(url: &str) -> Command {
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
    if let Some(p) = detect_effective_proxy() {
        cmd.args(["--proxy", p]);
    }
    cmd.arg(url);
    cmd
}

fn http_get_string(url: &str) -> Result<String, String> {
    let out = build_curl_command(url)
        .output()
        .map_err(|e| format!("无法调用 {} 拉取 {}: {e}", curl_binary(), url))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("下载失败 ({}): {}", url, stderr.trim()));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("清单不是有效 UTF-8: {e}"))
}

fn http_download_verified_sha1(url: &str, dest: &Path, expected_sha1: &str) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("part");
    let _ = fs::remove_file(&tmp);

    let mut cmd = build_curl_command(url);
    cmd.arg("-o").arg(&tmp);
    let out = cmd
        .output()
        .map_err(|e| format!("无法调用 {} 下载 {}: {e}", curl_binary(), url))?;
    if !out.status.success() {
        let _ = fs::remove_file(&tmp);
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("下载失败 ({}): {}", url, stderr.trim()));
    }

    let (_, actual_sha1) = hash_file_sha1(&tmp)?;
    if !actual_sha1.eq_ignore_ascii_case(expected_sha1) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "SHA-1 校验失败 ({}): 期望 {}, 实际 {}",
            dest.display(),
            expected_sha1,
            actual_sha1
        ));
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("写入 {} 失败: {e}", dest.display())
    })
}

fn file_matches_sha1(path: &Path, expected_sha1: &str) -> bool {
    if !path.is_file() {
        return false;
    }
    hash_file_sha1(path)
        .map(|(_, h)| h.eq_ignore_ascii_case(expected_sha1))
        .unwrap_or(false)
}

/// Resolve `(version_id, version_json_url)` from Mojang's `version_manifest_v2.json`.
pub fn resolve_manifest_version(manifest_json: &str, requested: &str) -> Result<(String, String), String> {
    let target_id = if requested.eq_ignore_ascii_case("latest") {
        let latest_pos = manifest_json
            .find("\"latest\"")
            .ok_or_else(|| "清单缺少 latest 字段".to_owned())?;
        extract_json_string_field(&manifest_json[latest_pos..], "release")
            .ok_or_else(|| "清单缺少 latest.release 字段".to_owned())?
    } else {
        requested.to_owned()
    };

    let needle = format!("\"id\"");
    let mut pos = 0usize;
    while let Some(rel) = manifest_json[pos..].find(&needle) {
        let at = pos + rel;
        let slice = &manifest_json[at..];
        if let Some(id_val) = extract_json_string_field(slice, "id") {
            if id_val == target_id {
                let end_obj = slice.find('}').unwrap_or(slice.len());
                if let Some(url) = extract_json_string_field(&slice[..end_obj], "url") {
                    return Ok((target_id, url));
                }
            }
        }
        pos = at + needle.len();
    }
    Err(format!("官方版本清单中未找到版本 {target_id}"))
}

/// Extract `(url, sha1, size)` from `"downloads": { "<key>": { ... } }` inside a Mojang version JSON.
pub fn extract_download_entry(version_json: &str, key: &str) -> Option<(String, String, u64)> {
    let dl_pos = version_json.find("\"downloads\"")?;
    let sub = &version_json[dl_pos..];
    let key_pat = format!("\"{key}\"");
    let k_pos = sub.find(&key_pat)?;
    let obj_start = sub[k_pos..].find('{')? + k_pos;
    let obj_end = sub[obj_start..].find('}')? + obj_start;
    let obj = &sub[obj_start..=obj_end];

    let url = extract_json_string_field(obj, "url")?;
    let sha1 = extract_json_string_field(obj, "sha1")?;
    let size = extract_json_u64_field(obj, "size").unwrap_or(0);
    Some((url, sha1, size))
}

/// Extract `(id, url, sha1)` from `"assetIndex": { ... }` inside a Mojang version JSON.
pub fn extract_asset_index(version_json: &str) -> Option<(String, String, String)> {
    let pos = version_json.find("\"assetIndex\"")?;
    let sub = &version_json[pos..];
    let obj_start = sub.find('{')?;
    let obj_end = sub[obj_start..].find('}')? + obj_start;
    let obj = &sub[obj_start..=obj_end];

    let id = extract_json_string_field(obj, "id")?;
    let url = extract_json_string_field(obj, "url")?;
    let sha1 = extract_json_string_field(obj, "sha1")?;
    Some((id, url, sha1))
}

/// Map Mojang `assetIndex` JSON sound/music entries directly into our unified `assets/sounds/` layout.
/// Returns `Vec<(is_music, sha1_hash, dest_path)>`.
pub fn plan_unified_audio_downloads(index_json: &str, root: &Path) -> Vec<(bool, String, PathBuf)> {
    let mut sfx_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut music_count = 0usize;
    let mut plan: Vec<(bool, String, PathBuf)> = Vec::new();
    let sounds_dir = root.join("sounds");

    let mut pos = 0usize;
    while let Some(rel) = index_json[pos..].find("\"minecraft/sounds/") {
        let key_start = pos + rel + 1;
        let Some(key_end_rel) = index_json[key_start..].find('"') else {
            break;
        };
        let key = &index_json[key_start..key_start + key_end_rel];
        pos = key_start + key_end_rel + 1;

        let Some(hash_rel) = index_json[pos..].find("\"hash\"") else {
            break;
        };
        let after_hash = pos + hash_rel + 6;
        let Some(q1) = index_json[after_hash..].find('"') else {
            break;
        };
        let h_start = after_hash + q1 + 1;
        let Some(q2) = index_json[h_start..].find('"') else {
            break;
        };
        let hash = &index_json[h_start..h_start + q2];
        pos = h_start + q2 + 1;

        if hash.len() != 40 || !key.ends_with(".ogg") {
            continue;
        }

        if key.contains("/music/game/") {
            if music_count < 12 {
                let dest = sounds_dir
                    .join("music")
                    .join(format!("track_{music_count:02}.ogg"));
                plan.push((true, hash.to_owned(), dest));
                music_count += 1;
            }
            continue;
        }

        let folder: Option<&'static str> = if key.contains("/dig/stone") {
            Some("dig_stone")
        } else if key.contains("/dig/wood") {
            Some("dig_wood")
        } else if key.contains("/dig/grass") {
            Some("dig_grass")
        } else if key.contains("/dig/sand") {
            Some("dig_sand")
        } else if key.contains("/step/stone") {
            Some("step_stone")
        } else if key.contains("/step/wood") {
            Some("step_wood")
        } else if key.contains("/step/grass") {
            Some("step_grass")
        } else if key.contains("/step/sand") {
            Some("step_sand")
        } else if key.contains("/random/glass") {
            Some("dig_glass")
        } else if key.contains("/random/chestopen") {
            Some("chest_open")
        } else if key.contains("/random/chestclosed") {
            Some("chest_close")
        } else if key.contains("/random/levelup") {
            Some("levelup")
        } else if key.contains("/random/eat") {
            Some("eat")
        } else if key.contains("/random/drink") {
            Some("drink")
        } else if key.contains("/random/click") {
            Some("ui_click")
        } else if key.contains("/random/splash") || key.contains("/liquid/splash") {
            Some("splash")
        } else if key.contains("/damage/hit") {
            Some("hurt")
        } else {
            None
        };

        if let Some(sub) = folder {
            let cnt = sfx_counts.entry(sub).or_insert(0);
            if *cnt < 4 {
                let dest = sounds_dir.join(sub).join(format!("{cnt}.ogg"));
                plan.push((false, hash.to_owned(), dest));
                *cnt += 1;
            }
        }
    }

    plan
}

fn extract_json_string_field(slice: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let pos = slice.find(&pat)?;
    let rest = &slice[pos + pat.len()..];
    let colon = rest.find(':')?;
    let after = &rest[colon + 1..];
    let q1 = after.find('"')?;
    let val = &after[q1 + 1..];
    let q2 = val.find('"')?;
    Some(val[..q2].to_owned())
}

fn extract_json_u64_field(slice: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\"");
    let pos = slice.find(&pat)?;
    let rest = &slice[pos + pat.len()..];
    let colon = rest.find(':')?;
    let digits: String = rest[colon + 1..]
        .chars()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u64>().ok()
}

/// Compute `(byte_len, lowercase_hex_sha1)` of a file using pure-Rust streaming SHA-1.
pub fn hash_file_sha1(path: &Path) -> Result<(u64, String), String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 16384];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok((total, hasher.finalize_hex()))
}

/// Minimal, dependency-free FIPS 180-4 SHA-1 implementation for Mojang manifest verification.
struct Sha1 {
    state: [u32; 5],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha1 {
    fn new() -> Self {
        Self {
            state: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = self.state;
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a827999),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }

    fn finalize_hex(mut self) -> String {
        let total_bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut hex = String::with_capacity(40);
        for word in self.state {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{word:08x}");
        }
        hex
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn sha256_matches_nist_vectors() {
        let mut h_empty = Sha256::new();
        h_empty.update(b"");
        assert_eq!(
            h_empty.finalize_hex(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );

        let mut h_abc = Sha256::new();
        h_abc.update(b"abc");
        assert_eq!(
            h_abc.finalize_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn unified_integrity_detects_missing_and_corrupted_files() {
        let dir = std::env::temp_dir().join(format!("rc_integrity_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        ensure_unified_layout(&dir);

        // 1. Empty unified directory -> reports missing textures, music, and server.jar
        let rep0 = verify_game_assets_integrity(&dir);
        assert!(!rep0.textures_ok);
        assert!(!rep0.music_ok);
        assert!(!rep0.server_jar_ok);

        // 2. Populate valid synthetic minecraft.jar, server/server.jar, and OGG music/SFX
        let jar_path = dir.join("minecraft.jar");
        {
            let f = File::create(&jar_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("assets/minecraft/textures/block/stone.png", SimpleFileOptions::default()).unwrap();
            zw.write_all(&[137, 80, 78, 71]).unwrap();
            zw.finish().unwrap();
        }
        let server_jar = dir.join("server").join("server.jar");
        {
            let f = File::create(&server_jar).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("META-INF/MANIFEST.MF", SimpleFileOptions::default()).unwrap();
            zw.write_all(b"Manifest-Version: 1.0\nMain-Class: net.minecraft.bundler.Main\n").unwrap();
            zw.finish().unwrap();
        }
        let music_file = dir.join("sounds").join("music").join("calm1.ogg");
        fs::write(&music_file, b"OggS\x00\x02dummy_ogg_payload").unwrap();

        let rep1 = verify_game_assets_integrity(&dir);
        assert!(rep1.textures_ok);
        assert!(rep1.music_ok);
        assert!(rep1.server_jar_ok);
        assert!(rep1.manifest_generated);
        assert_eq!(rep1.manifest_verified_files, 3);

        // 3. Corrupt 1 byte in music file -> SHA-256 mismatch caught immediately!
        fs::write(&music_file, b"OggS\x00\x02TAMPERED_payload").unwrap();
        let rep2 = verify_game_assets_integrity(&dir);
        assert!(
            rep2.issues.iter().any(|i| i.severity == IssueSeverity::Corrupted
                && i.relative_path == "sounds/music/calm1.ogg"),
            "expected SHA-256 corruption issue, got {:?}",
            rep2.issues
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha1_matches_nist_vectors() {
        let mut h_empty = Sha1::new();
        h_empty.update(b"");
        assert_eq!(h_empty.finalize_hex(), "da39a3ee5e6b4b0d3255bfef95601890afd80709");

        let mut h_abc = Sha1::new();
        h_abc.update(b"abc");
        assert_eq!(h_abc.finalize_hex(), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn manifest_and_audio_index_parsers_extract_client_server_and_audio() {
        let manifest = r#"{
            "latest": { "release": "1.21.4", "snapshot": "25w01a" },
            "versions": [
                { "id": "1.21.4", "type": "release", "url": "https://piston-meta.mojang.com/v1/packages/abc/1.21.4.json" }
            ]
        }"#;
        let (ver, url) = resolve_manifest_version(manifest, "latest").unwrap();
        assert_eq!(ver, "1.21.4");
        assert!(url.ends_with("/1.21.4.json"));

        let ver_json = r#"{
            "assetIndex": { "id": "19", "sha1": "0123456789abcdef0123456789abcdef01234567", "url": "https://piston-meta.mojang.com/19.json" },
            "downloads": {
                "client": { "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "size": 25000000, "url": "https://piston-data.mojang.com/client.jar" },
                "server": { "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "size": 50000000, "url": "https://piston-data.mojang.com/server.jar" }
            }
        }"#;
        let (c_url, c_sha, c_sz) = extract_download_entry(ver_json, "client").unwrap();
        assert_eq!(c_url, "https://piston-data.mojang.com/client.jar");
        assert_eq!(c_sha.len(), 40);
        assert_eq!(c_sz, 25000000);

        let (s_url, s_sha, s_sz) = extract_download_entry(ver_json, "server").unwrap();
        assert_eq!(s_url, "https://piston-data.mojang.com/server.jar");
        assert_eq!(s_sha.len(), 40);
        assert_eq!(s_sz, 50000000);

        let idx_json = r#"{
            "objects": {
                "minecraft/sounds/music/game/calm1.ogg": { "hash": "1111111111111111111111111111111111111111", "size": 1024 },
                "minecraft/sounds/random/click.ogg": { "hash": "2222222222222222222222222222222222222222", "size": 512 }
            }
        }"#;
        let plan = plan_unified_audio_downloads(idx_json, Path::new("assets"));
        assert_eq!(plan.len(), 2);
        assert!(plan.iter().any(|(is_m, _, dest)| *is_m && dest.ends_with("sounds/music/track_00.ogg")));
        assert!(plan.iter().any(|(is_m, _, dest)| !*is_m && dest.ends_with("sounds/ui_click/0.ogg")));
    }
}


/// Ensure `assets/blocks.json` exists by running Mojang's official data generator
/// (`net.minecraft.data.Main --reports`) against `assets/server/server.jar` once when absent.
/// Prevents Singleplayer / Vanilla 26.4.1 servers from rendering unknown block states as void.
pub fn ensure_vanilla_blocks_json(assets_root: &Path) -> Option<PathBuf> {
    let target = assets_root.join("blocks.json");
    if target.is_file() && std::fs::metadata(&target).map(|m| m.len() > 100_000).unwrap_or(false) {
        return Some(target);
    }
    let server_jar = assets_root.join("server").join("server.jar");
    if !server_jar.is_file() {
        return None;
    }
    let out_dir = assets_root.join("reports_gen");
    let _ = std::fs::create_dir_all(&out_dir);
    let java_bin = std::env::var("RUSTCRAFT_JAVA_BIN").unwrap_or_else(|_| "java".to_owned());
    println!("[assets] generating official Vanilla blocks.json from server.jar...");
    let status = std::process::Command::new(&java_bin)
        .current_dir(assets_root.join("server"))
        .args([
            "-DbundlerMainClass=net.minecraft.data.Main",
            "-jar",
            "server.jar",
            "--reports",
            "--output",
            &out_dir.to_string_lossy(),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if status.map(|s| s.success()).unwrap_or(false) {
        let generated = out_dir.join("reports").join("blocks.json");
        if generated.is_file() && std::fs::copy(&generated, &target).is_ok() {
            println!("[assets] generated {}", target.display());
            let _ = std::fs::remove_dir_all(&out_dir);
            return Some(target);
        }
    }
    None
}
