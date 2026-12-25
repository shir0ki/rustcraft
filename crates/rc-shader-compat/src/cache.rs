//! Content-hashed WGSL translation cache on disk.
//!
//! Uses deterministic 64-bit FNV-1a hashing (zero external dependencies) and atomic
//! temp-file + rename writes so interrupted writes never corrupt cached entries.
//! Read/write failures are returned explicitly as `CompatError` (no silent `.ok()`).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::spec::CompatError;
use crate::translator::GlslStage;

/// Default maximum size for a single cached WGSL file (8 MiB).
pub const DEFAULT_MAX_CACHE_ENTRY_BYTES: u64 = 8 * 1024 * 1024;

/// Content-addressed key uniquely identifying a translated shader stage.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CacheKey {
    pub content_hash: String,
    pub stage: GlslStage,
    pub options_hash: String,
}

impl CacheKey {
    /// Deterministic filename safe on Windows, macOS, and Linux.
    pub fn file_name(&self) -> String {
        format!(
            "{}_{}_{}.wgsl",
            self.stage.label(),
            self.content_hash,
            self.options_hash
        )
    }
}

/// Read/write disk cache for translated WGSL shader stages.
#[derive(Clone, Debug)]
pub struct TranslationCache {
    root_dir: PathBuf,
    max_entry_bytes: u64,
}

impl TranslationCache {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
            max_entry_bytes: DEFAULT_MAX_CACHE_ENTRY_BYTES,
        }
    }

    pub fn with_max_entry_bytes(mut self, max_entry_bytes: u64) -> Self {
        self.max_entry_bytes = max_entry_bytes;
        self
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Compute a deterministic 64-bit FNV-1a hex digest.
    pub fn compute_hash(bytes: &[u8]) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        format!("{h:016x}")
    }

    /// Build a cache key from raw GLSL source, shader stage, and serialized options fingerprint.
    pub fn make_key(source: &str, stage: GlslStage, options_fingerprint: &str) -> CacheKey {
        const TRANSLATOR_SCHEMA: &str = "rc-naga24-v2:";
        let mut opts = String::with_capacity(TRANSLATOR_SCHEMA.len() + options_fingerprint.len());
        opts.push_str(TRANSLATOR_SCHEMA);
        opts.push_str(options_fingerprint);
        CacheKey {
            content_hash: Self::compute_hash(source.as_bytes()),
            stage,
            options_hash: Self::compute_hash(opts.as_bytes()),
        }
    }

    fn entry_path(&self, key: &CacheKey) -> PathBuf {
        self.root_dir.join(key.file_name())
    }

    /// Read a cached WGSL entry. Returns `Ok(None)` on cache miss, or `Err` on I/O/size/UTF-8 error.
    pub fn read(&self, key: &CacheKey) -> Result<Option<String>, CompatError> {
        let path = self.entry_path(key);
        if !path.exists() {
            return Ok(None);
        }
        let meta = fs::metadata(&path).map_err(|e| CompatError::Io {
            path: path.display().to_string(),
            message: e.to_string(),
        })?;
        if meta.len() > self.max_entry_bytes {
            log::warn!(
                "[shader-compat] cache entry '{}' exceeds limit ({} > {})",
                path.display(),
                meta.len(),
                self.max_entry_bytes
            );
            return Err(CompatError::SizeLimitExceeded {
                path: path.display().to_string(),
                actual: meta.len(),
                limit: self.max_entry_bytes,
            });
        }
        let content = fs::read_to_string(&path).map_err(|e| CompatError::Io {
            path: path.display().to_string(),
            message: e.to_string(),
        })?;
        Ok(Some(content))
    }

    /// Atomically persist a translated WGSL entry to disk.
    pub fn write(&self, key: &CacheKey, wgsl: &str) -> Result<PathBuf, CompatError> {
        let size = wgsl.len() as u64;
        if size > self.max_entry_bytes {
            return Err(CompatError::SizeLimitExceeded {
                path: key.file_name(),
                actual: size,
                limit: self.max_entry_bytes,
            });
        }
        fs::create_dir_all(&self.root_dir).map_err(|e| CompatError::Io {
            path: self.root_dir.display().to_string(),
            message: e.to_string(),
        })?;

        static CACHE_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = CACHE_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let final_path = self.entry_path(key);
        let tmp_path = self.root_dir.join(format!(
            "{}.{}.{}.tmp",
            key.file_name(),
            std::process::id(),
            seq
        ));

        {
            let mut file = fs::File::create(&tmp_path).map_err(|e| CompatError::Io {
                path: tmp_path.display().to_string(),
                message: e.to_string(),
            })?;
            file.write_all(wgsl.as_bytes())
                .map_err(|e| CompatError::Io {
                    path: tmp_path.display().to_string(),
                    message: e.to_string(),
                })?;
            file.sync_all().map_err(|e| CompatError::Io {
                path: tmp_path.display().to_string(),
                message: e.to_string(),
            })?;
        }

        atomic_replace_cache_file(&tmp_path, &final_path).map_err(|e| CompatError::Io {
            path: final_path.display().to_string(),
            message: e.to_string(),
        })?;

        Ok(final_path)
    }

    /// Remove all cached `.wgsl` files inside `root_dir`, returning how many entries were deleted.
    pub fn invalidate_all(&self) -> Result<usize, CompatError> {
        if !self.root_dir.exists() {
            return Ok(0);
        }
        let entries = fs::read_dir(&self.root_dir).map_err(|e| CompatError::Io {
            path: self.root_dir.display().to_string(),
            message: e.to_string(),
        })?;
        let mut removed = 0usize;
        for entry_res in entries {
            let entry = entry_res.map_err(|e| CompatError::Io {
                path: self.root_dir.display().to_string(),
                message: e.to_string(),
            })?;
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("wgsl"))
            {
                fs::remove_file(&path).map_err(|e| CompatError::Io {
                    path: path.display().to_string(),
                    message: e.to_string(),
                })?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}


#[cfg(windows)]
fn move_file_ex_replace(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    unsafe extern "system" {
        fn MoveFileExW(lp_existing: *const u16, lp_new: *const u16, dw_flags: u32) -> i32;
    }
    let src_w: Vec<u16> = tmp.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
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

fn atomic_replace_cache_file(tmp: &Path, dst: &Path) -> std::io::Result<()> {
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
        let _ = fs::remove_file(tmp);
        Err(last_err)
    }
    #[cfg(not(windows))]
    {
        match fs::rename(tmp, dst) {
            Ok(()) => Ok(()),
            Err(err) => {
                let _ = fs::remove_file(tmp);
                Err(err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cache_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rc_shader_cache_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn reads_writes_and_invalidates_by_content_hash() {
        let dir = temp_cache_dir("rw");
        let cache = TranslationCache::new(&dir);
        let key_a = TranslationCache::make_key("void main() {}", GlslStage::Fragment, "bloom=1");
        let key_b =
            TranslationCache::make_key("void main() { /* v2 */ }", GlslStage::Fragment, "bloom=1");

        assert_eq!(cache.read(&key_a).expect("miss ok"), None);
        cache
            .write(
                &key_a,
                "@fragment fn main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }",
            )
            .expect("write ok");
        let hit = cache.read(&key_a).expect("read ok");
        assert!(hit.is_some());
        assert_eq!(cache.read(&key_b).expect("different hash misses"), None);

        let removed = cache.invalidate_all().expect("invalidate ok");
        assert_eq!(removed, 1);
        assert_eq!(cache.read(&key_a).expect("miss after clear"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_oversized_cache_entries() {
        let dir = temp_cache_dir("oversize");
        let cache = TranslationCache::new(&dir).with_max_entry_bytes(16);
        let key = TranslationCache::make_key("src", GlslStage::Vertex, "");
        let err = cache
            .write(&key, "this string is definitely longer than 16 bytes")
            .expect_err("must reject oversized entry");
        assert!(matches!(err, CompatError::SizeLimitExceeded { .. }));
        let _ = fs::remove_dir_all(&dir);
    }
}
