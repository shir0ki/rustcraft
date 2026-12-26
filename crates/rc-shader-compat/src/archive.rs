//! Read-only shader pack archive & directory loader (`shaderpacks/*.zip` and subdirectories).
//!
//! Enforces strict path traversal protection (rejecting `..`, absolute paths, and Windows
//! drive prefixes) and decompression size limits against zip bombs. Corrupt or unsafe
//! archives are logged via `log::warn!` and skipped during discovery.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use crate::ShaderPackKind;
use crate::spec::{
    CompatError, ValidatedShaderSpec, validate_relative_path, validate_shader_manifest,
};

/// Default maximum uncompressed size for a single file inside a shader pack (16 MiB).
pub const DEFAULT_MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Default maximum cumulative uncompressed size for an entire shader pack (64 MiB).
pub const DEFAULT_MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
/// Default maximum number of files read from a single shader pack archive or directory.
pub const DEFAULT_MAX_FILES: usize = 2048;

/// Security limits applied when reading shader pack archives or subdirectories.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ArchiveLimits {
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_files: usize,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
            max_files: DEFAULT_MAX_FILES,
        }
    }
}

/// In-memory read-only snapshot of a discovered shader pack directory or zip archive.
#[derive(Clone, Debug)]
pub struct LoadedShaderArchive {
    pub id: String,
    pub source_path: PathBuf,
    pub kind: ShaderPackKind,
    pub files: BTreeMap<String, Vec<u8>>,
    pub manifest_text: Option<String>,
    pub spec: Option<ValidatedShaderSpec>,
    pub warnings: Vec<String>,
}

impl LoadedShaderArchive {
    /// Retrieve a UTF-8 text file inside the loaded archive by normalized relative path.
    pub fn read_text(&self, rel_path: &str) -> Result<String, CompatError> {
        let key = validate_relative_path(rel_path)?;
        let bytes = self.files.get(&key).ok_or_else(|| CompatError::Io {
            path: key.clone(),
            message: "entry not found in shader archive".to_owned(),
        })?;
        String::from_utf8(bytes.clone()).map_err(|e| CompatError::InvalidUtf8 {
            path: key,
            message: e.to_string(),
        })
    }
}

fn read_bounded<R: Read>(
    reader: R,
    entry_name: &str,
    max_file_bytes: u64,
    total_bytes: &mut u64,
    max_total_bytes: u64,
) -> Result<Vec<u8>, CompatError> {
    let mut buf = Vec::new();
    let mut limited = reader.take(max_file_bytes.saturating_add(1));
    limited.read_to_end(&mut buf).map_err(|e| CompatError::Io {
        path: entry_name.to_owned(),
        message: e.to_string(),
    })?;
    let actual = buf.len() as u64;
    if actual > max_file_bytes {
        return Err(CompatError::SizeLimitExceeded {
            path: entry_name.to_owned(),
            actual,
            limit: max_file_bytes,
        });
    }
    let next_total = total_bytes.saturating_add(actual);
    if next_total > max_total_bytes {
        return Err(CompatError::SizeLimitExceeded {
            path: entry_name.to_owned(),
            actual: next_total,
            limit: max_total_bytes,
        });
    }
    *total_bytes = next_total;
    Ok(buf)
}

fn classify_archive_kind(files: &BTreeMap<String, Vec<u8>>) -> ShaderPackKind {
    let has_wgsl = files
        .keys()
        .any(|k| k.to_ascii_lowercase().ends_with(".wgsl"));
    let has_glsl = files.keys().any(|k| {
        let lower = k.to_ascii_lowercase();
        lower.ends_with(".vsh")
            || lower.ends_with(".fsh")
            || lower.ends_with(".gsh")
            || lower.ends_with(".csh")
            || lower.ends_with(".glsl")
    });
    if has_wgsl {
        ShaderPackKind::WgslNative
    } else if has_glsl {
        ShaderPackKind::GlslExternal
    } else {
        ShaderPackKind::WgslNative
    }
}

fn find_manifest_text(files: &BTreeMap<String, Vec<u8>>) -> Result<Option<String>, CompatError> {
    const CANDIDATES: &[&str] = &[
        "pack.json",
        "shaders.properties",
        "shaders/shaders.properties",
        "pack.cfg",
    ];
    for candidate in CANDIDATES {
        if let Some(bytes) = files.get(*candidate) {
            let text = String::from_utf8(bytes.clone()).map_err(|e| CompatError::InvalidUtf8 {
                path: (*candidate).to_owned(),
                message: e.to_string(),
            })?;
            return Ok(Some(text));
        }
    }
    Ok(None)
}

fn derive_pack_id(path: &Path, spec: Option<&ValidatedShaderSpec>) -> String {
    if let Some(s) = spec {
        if !s.meta.id.trim().is_empty() {
            return s.meta.id.trim().to_ascii_lowercase();
        }
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown_pack")
        .to_ascii_lowercase()
}

/// Normalize a single archive entry path using strict relative-path validation.
fn normalize_archive_entry_name(raw: &str) -> Result<String, CompatError> {
    validate_relative_path(raw)
}

/// Strip a single shared top-level wrapper folder prefix from archive entries when
/// archives wrap contents inside `<pack_name>/...`.
///
/// Leaves paths untouched when:
/// - there are entries at the archive root (no `/`),
/// - entries span multiple distinct top-level directories, or
/// - the shared top-level directory is `shaders/` (standard shader pack root).
pub fn strip_shared_top_level_prefix(
    files: BTreeMap<String, Vec<u8>>,
) -> BTreeMap<String, Vec<u8>> {
    if files.is_empty() {
        return files;
    }

    let mut common_prefix: Option<&str> = None;
    for key in files.keys() {
        let Some((head, _rest)) = key.split_once('/') else {
            return files;
        };
        if head.is_empty() || head.eq_ignore_ascii_case("shaders") {
            return files;
        }
        match common_prefix {
            None => common_prefix = Some(head),
            Some(prev) if prev == head => {}
            Some(_) => return files,
        }
    }

    let Some(prefix) = common_prefix else {
        return files;
    };
    let strip_len = prefix.len() + 1;
    let mut normalized = BTreeMap::new();
    for (key, bytes) in files {
        let stripped = key[strip_len..].to_owned();
        normalized.insert(stripped, bytes);
    }
    normalized
}

/// Load a shader pack from a local directory in read-only mode.
pub fn load_archive_from_dir(
    dir: &Path,
    limits: ArchiveLimits,
) -> Result<LoadedShaderArchive, CompatError> {
    if !dir.is_dir() {
        return Err(CompatError::Io {
            path: dir.display().to_string(),
            message: "path is not a directory".to_owned(),
        });
    }

    let mut files = BTreeMap::new();
    let mut total_bytes = 0u64;
    let mut stack = vec![dir.to_path_buf()];

    while let Some(current) = stack.pop() {
        let entries = fs::read_dir(&current).map_err(|e| CompatError::Io {
            path: current.display().to_string(),
            message: e.to_string(),
        })?;
        for entry_res in entries {
            let entry = entry_res.map_err(|e| CompatError::Io {
                path: current.display().to_string(),
                message: e.to_string(),
            })?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| CompatError::Io {
                path: path.display().to_string(),
                message: e.to_string(),
            })?;
            if meta.file_type().is_symlink() {
                return Err(CompatError::UnsafePath {
                    path: path.display().to_string(),
                    reason: "symlinks are forbidden inside shader packs".to_owned(),
                });
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            if files.len() >= limits.max_files {
                return Err(CompatError::SizeLimitExceeded {
                    path: dir.display().to_string(),
                    actual: (files.len() + 1) as u64,
                    limit: limits.max_files as u64,
                });
            }
            let rel = path
                .strip_prefix(dir)
                .map_err(|e| CompatError::UnsafePath {
                    path: path.display().to_string(),
                    reason: e.to_string(),
                })?;
            let rel_str = validate_relative_path(&rel.to_string_lossy())?;
            let f = File::open(&path).map_err(|e| CompatError::Io {
                path: path.display().to_string(),
                message: e.to_string(),
            })?;
            let bytes = read_bounded(
                f,
                &rel_str,
                limits.max_file_bytes,
                &mut total_bytes,
                limits.max_total_bytes,
            )?;
            files.insert(rel_str, bytes);
        }
    }

    finalize_archive(dir.to_path_buf(), files)
}

/// Load a shader pack from a `.zip` archive in read-only mode with zip-bomb and traversal guards.
pub fn load_archive_from_zip(
    zip_path: &Path,
    limits: ArchiveLimits,
) -> Result<LoadedShaderArchive, CompatError> {
    let file = File::open(zip_path).map_err(|e| CompatError::Io {
        path: zip_path.display().to_string(),
        message: e.to_string(),
    })?;
    let mut archive = ZipArchive::new(file).map_err(|e| CompatError::Archive {
        path: zip_path.display().to_string(),
        message: e.to_string(),
    })?;

    if archive.len() > limits.max_files {
        return Err(CompatError::SizeLimitExceeded {
            path: zip_path.display().to_string(),
            actual: archive.len() as u64,
            limit: limits.max_files as u64,
        });
    }

    let mut files = BTreeMap::new();
    let mut total_bytes = 0u64;

    for idx in 0..archive.len() {
        let entry = archive.by_index(idx).map_err(|e| CompatError::Archive {
            path: zip_path.display().to_string(),
            message: format!("entry {idx}: {e}"),
        })?;
        let raw_name = entry.name().to_owned();
        if entry.is_dir() {
            continue;
        }
        let clean_name = normalize_archive_entry_name(&raw_name)?;
        if entry.size() > limits.max_file_bytes {
            return Err(CompatError::SizeLimitExceeded {
                path: clean_name,
                actual: entry.size(),
                limit: limits.max_file_bytes,
            });
        }
        let bytes = read_bounded(
            entry,
            &clean_name,
            limits.max_file_bytes,
            &mut total_bytes,
            limits.max_total_bytes,
        )?;
        files.insert(clean_name, bytes);
    }

    let files = strip_shared_top_level_prefix(files);
    finalize_archive(zip_path.to_path_buf(), files)
}

fn finalize_archive(
    source_path: PathBuf,
    files: BTreeMap<String, Vec<u8>>,
) -> Result<LoadedShaderArchive, CompatError> {
    let mut warnings = Vec::new();
    let manifest_text = find_manifest_text(&files)?;
    let spec = match manifest_text.as_deref() {
        Some(text) => match validate_shader_manifest(text) {
            Ok(valid) => {
                warnings.extend(valid.warnings.clone());
                Some(valid)
            }
            Err(err) => {
                warnings.push(format!("manifest validation failed: {err}"));
                None
            }
        },
        None => None,
    };
    let kind = classify_archive_kind(&files);
    let id = derive_pack_id(&source_path, spec.as_ref());
    Ok(LoadedShaderArchive {
        id,
        source_path,
        kind,
        files,
        manifest_text,
        spec,
        warnings,
    })
}

/// Discover and read-only load all valid shader pack subdirectories and `*.zip` archives in `root`.
///
/// Corrupt or unsafe archives are logged with `log::warn!` and skipped.
pub fn discover_shader_archives(root: &Path, limits: ArchiveLimits) -> Vec<LoadedShaderArchive> {
    let mut loaded = Vec::new();
    if !root.exists() {
        return loaded;
    }

    let entries = match fs::read_dir(root) {
        Ok(rd) => rd,
        Err(err) => {
            log::warn!(
                "[shader-compat] failed to read shaderpacks directory '{}': {err}",
                root.display()
            );
            return loaded;
        }
    };

    let mut paths = Vec::new();
    for entry_res in entries {
        match entry_res {
            Ok(entry) => paths.push(entry.path()),
            Err(err) => {
                log::warn!(
                    "[shader-compat] failed to read entry in '{}': {err}",
                    root.display()
                );
            }
        }
    }
    paths.sort();

    for path in paths {
        if path.is_dir() {
            match load_archive_from_dir(&path, limits) {
                Ok(arch) => {
                    for w in &arch.warnings {
                        log::warn!("[shader-compat] '{}': {w}", path.display());
                    }
                    loaded.push(arch);
                }
                Err(err) => {
                    log::warn!(
                        "[shader-compat] skipping shader pack directory '{}': {err}",
                        path.display()
                    );
                }
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            match load_archive_from_zip(&path, limits) {
                Ok(arch) => {
                    for w in &arch.warnings {
                        log::warn!("[shader-compat] '{}': {w}", path.display());
                    }
                    loaded.push(arch);
                }
                Err(err) => {
                    log::warn!(
                        "[shader-compat] skipping corrupt or unsafe zip archive '{}': {err}",
                        path.display()
                    );
                }
            }
        }
    }

    loaded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rc_shader_compat_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn blocks_zip_path_traversal_and_oversized_files() {
        let dir = temp_dir("zip_guard");
        let bad_zip = dir.join("evil.zip");
        {
            let file = File::create(&bad_zip).expect("create evil zip");
            let mut zw = ZipWriter::new(file);
            zw.start_file("../escape.txt", SimpleFileOptions::default())
                .expect("start entry");
            zw.write_all(b"nope").expect("write entry");
            zw.finish().expect("finish zip");
        }
        assert!(matches!(
            load_archive_from_zip(&bad_zip, ArchiveLimits::default()),
            Err(CompatError::UnsafePath { .. })
        ));

        let big_zip = dir.join("big.zip");
        {
            let file = File::create(&big_zip).expect("create big zip");
            let mut zw = ZipWriter::new(file);
            zw.start_file("shaders/final.fsh", SimpleFileOptions::default())
                .expect("start entry");
            zw.write_all(&vec![b'a'; 1024]).expect("write entry");
            zw.finish().expect("finish zip");
        }
        let tight_limits = ArchiveLimits {
            max_file_bytes: 128,
            max_total_bytes: 512,
            max_files: 16,
        };
        assert!(matches!(
            load_archive_from_zip(&big_zip, tight_limits),
            Err(CompatError::SizeLimitExceeded { .. })
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn skips_corrupt_zip_during_discovery() {
        let dir = temp_dir("corrupt_zip");
        let broken = dir.join("broken.zip");
        fs::write(&broken, b"not a valid zip").expect("write corrupt zip");
        let found = discover_shader_archives(&dir, ArchiveLimits::default());
        assert!(found.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn strips_single_shared_top_level_wrapper_dir_in_zip() {
        let dir = temp_dir("shared_prefix_zip");
        let wrapped_zip = dir.join("wrapped.zip");
        {
            let file = File::create(&wrapped_zip).expect("create wrapped zip");
            let mut zw = ZipWriter::new(file);
            zw.start_file("MyPack/pack.json", SimpleFileOptions::default())
                .expect("start pack.json");
            zw.write_all(br#"{"id":"my_pack","name":"My Pack","version":"1.0"}"#)
                .expect("write pack.json");
            zw.start_file("MyPack/world.wgsl", SimpleFileOptions::default())
                .expect("start world.wgsl");
            zw.write_all(b"// wgsl").expect("write world.wgsl");
            zw.finish().expect("finish zip");
        }
        let loaded = load_archive_from_zip(&wrapped_zip, ArchiveLimits::default())
            .expect("load wrapped zip");
        assert!(loaded.files.contains_key("pack.json"));
        assert!(loaded.files.contains_key("world.wgsl"));
        assert!(!loaded.files.contains_key("MyPack/pack.json"));
        assert!(loaded.manifest_text.is_some());
        assert_eq!(loaded.id, "my_pack");

        // Keep standard `shaders/` top-level directory intact.
        let mut shaders_map = BTreeMap::new();
        shaders_map.insert("shaders/final.fsh".to_owned(), b"fsh".to_vec());
        shaders_map.insert("shaders/final.vsh".to_owned(), b"vsh".to_vec());
        let kept = strip_shared_top_level_prefix(shaders_map);
        assert!(kept.contains_key("shaders/final.fsh"));

        // Keep entries untouched when there are mixed roots.
        let mut mixed_map = BTreeMap::new();
        mixed_map.insert("pack.json".to_owned(), b"{}".to_vec());
        mixed_map.insert("MyPack/world.wgsl".to_owned(), b"wgsl".to_vec());
        let mixed = strip_shared_top_level_prefix(mixed_map);
        assert!(mixed.contains_key("pack.json"));
        assert!(mixed.contains_key("MyPack/world.wgsl"));

        let _ = fs::remove_dir_all(&dir);
    }
}
