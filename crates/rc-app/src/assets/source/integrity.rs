//! Unified `assets/` integrity verification for JARs, audio headers, and SHA-256 manifests.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use super::discovery::{ensure_unified_layout, resolve_server_jar, resolve_textures_jar};
use super::hash::hash_file_sha256;
use super::java_runtime::discover_java_executable;
use super::manifest::{parse_manifest, rel_slash, write_manifest};

/// Canonical filename for the official Vanilla client JAR inside `assets/`.
pub const CLIENT_JAR_FILENAME: &str = "minecraft.jar";

/// Canonical path to `assets/minecraft.jar` under the unified assets root.
#[inline]
pub fn client_jar_path(root: &Path) -> PathBuf {
    root.join(CLIENT_JAR_FILENAME)
}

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
        if jar_path.starts_with(root) {
            tracked_files.push((rel.clone(), jar_path.clone()));
        }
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

    if valid_music == 0 || valid_sfx == 0 {
        let obj_index = super::discovery::AssetObjectIndex::discover(root);
        if !obj_index.is_empty() {
            let mut idx_music = 0usize;
            let mut idx_sfx = 0usize;
            for key in obj_index.entry_keys() {
                if !key.starts_with("minecraft/sounds/") || !key.ends_with(".ogg") {
                    continue;
                }
                if obj_index.resolve(key).is_some() {
                    if key.contains("/music/") {
                        idx_music += 1;
                    } else {
                        idx_sfx += 1;
                    }
                    if idx_music >= 4 && idx_sfx >= 16 {
                        break;
                    }
                }
            }
            if valid_music == 0 {
                valid_music = idx_music;
            }
            if valid_sfx == 0 {
                valid_sfx = idx_sfx;
            }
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
            detail:
                "缺少本地单人模式 Java 服务端 (请将原版 server.jar 放入 assets/server/server.jar)"
                    .to_owned(),
        });
    }

    let java_available = discover_java_executable(root).is_some();
    if !java_available {
        issues.push(IntegrityIssue {
            severity: IssueSeverity::Missing,
            relative_path: "java".to_owned(),
            detail: "未检测到本地 Java 运行环境 (PATH 中缺少 java，单人模式需要 Java 21+)"
                .to_owned(),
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
    } else if !tracked_files.is_empty()
        && issues
            .iter()
            .all(|i| i.severity != IssueSeverity::Corrupted)
    {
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
    let Ok(mut f) = File::open(path) else {
        return false;
    };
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
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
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
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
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
