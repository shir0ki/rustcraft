//! Pure-Rust asynchronous cache for remote server Resource Pack ZIPs (SHA-1 verified)
//! and remote multiplayer Player Skin PNGs (Mojang `textures` URLs).
//!
//! Zero C dependencies: uses background worker threads + system `curl` for HTTPS fetch,
//! `rc_proto::crypto::sha1_digest` for integrity verification, and `png` for skin sampling.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;

/// Sampled RGB colors from a remote player's skin PNG (head + torso).
#[derive(Copy, Clone, Debug)]
#[allow(dead_code)]
pub struct SkinPalette {
    pub head_rgb: [f32; 3],
    pub body_rgb: [f32; 3],
}

#[derive(Debug)]
pub enum CacheEvent {
    SkinReady {
        uuid: [u8; 16],
        is_slim: bool,
        rgba_64x64: Vec<u8>,
        palette: SkinPalette,
    },
    CapeReady {
        uuid: [u8; 16],
        rgba_64x32: Vec<u8>,
    },
    ResourcePackReady {
        uuid: [u8; 16],
        url: String,
        path: PathBuf,
        sha1_ok: bool,
        from_cache: bool,
    },
    ResourcePackFailed {
        uuid: [u8; 16],
        url: String,
        reason: String,
    },
}

#[derive(Debug)]
enum CacheFailure {
    Skin { uuid: [u8; 16], reason: String },
    Cape { uuid: [u8; 16], reason: String },
}

pub struct NetAssetCache {
    root_dir: PathBuf,
    tx: SyncSender<CacheEvent>,
    rx: Receiver<CacheEvent>,
    fail_tx: SyncSender<CacheFailure>,
    fail_rx: Receiver<CacheFailure>,
    skins: HashMap<[u8; 16], SkinPalette>,
    skin_slim: HashMap<[u8; 16], bool>,
    skin_order: std::collections::VecDeque<[u8; 16]>,
    capes: HashSet<[u8; 16]>,
    cape_order: std::collections::VecDeque<[u8; 16]>,
    pending_skins: HashSet<[u8; 16]>,
    pending_capes: HashSet<[u8; 16]>,
    pending_packs: HashSet<String>,
    pub active_server_pack: Option<PathBuf>,
    skin_deduper: std::sync::Arc<rc_assets::skin_cache::SkinDownloadDeduper>,
}

impl NetAssetCache {
    pub fn new(base_dir: &Path) -> Self {
        let (tx, rx) = mpsc::sync_channel(256);
        let (fail_tx, fail_rx) = mpsc::sync_channel(256);
        let skins_dir = base_dir.join("cache").join("skins");
        thread::spawn(move || {
            let _ = rc_assets::skin_cache::prune_skin_cache_dir(
                &skins_dir,
                rc_assets::skin_cache::SKIN_CACHE_MAX_AGE_SECS,
                rc_assets::skin_cache::SKIN_CACHE_MAX_TOTAL_BYTES,
            );
        });
        Self {
            root_dir: base_dir.to_path_buf(),
            tx,
            rx,
            fail_tx,
            fail_rx,
            skins: HashMap::new(),
            skin_slim: HashMap::new(),
            skin_order: std::collections::VecDeque::new(),
            capes: HashSet::new(),
            cape_order: std::collections::VecDeque::new(),
            pending_skins: HashSet::new(),
            pending_capes: HashSet::new(),
            pending_packs: HashSet::new(),
            active_server_pack: None,
            skin_deduper: rc_assets::skin_cache::SkinDownloadDeduper::new(),
        }
    }


    #[inline]
    pub fn skin_is_slim(&self, uuid: &[u8; 16]) -> Option<bool> {
        self.skin_slim.get(uuid).copied()
    }

    #[inline]
    pub fn has_cape(&self, uuid: &[u8; 16]) -> bool {
        self.capes.contains(uuid)
    }

    /// Maximum number of player skins/capes retained in RAM simultaneously.
    pub const MAX_INMEM_SKIN_ENTRIES: usize = 512;

    fn insert_skin_bounded(&mut self, uuid: [u8; 16], palette: SkinPalette, is_slim: bool) {
        if !self.skins.contains_key(&uuid) {
            while self.skins.len() >= Self::MAX_INMEM_SKIN_ENTRIES {
                if let Some(old) = self.skin_order.pop_front() {
                    self.skins.remove(&old);
                    self.skin_slim.remove(&old);
                } else {
                    break;
                }
            }
            self.skin_order.push_back(uuid);
        }
        self.skins.insert(uuid, palette);
        self.skin_slim.insert(uuid, is_slim);
    }

    fn insert_cape_bounded(&mut self, uuid: [u8; 16]) {
        if self.capes.insert(uuid) {
            while self.capes.len() > Self::MAX_INMEM_SKIN_ENTRIES {
                if let Some(old) = self.cape_order.pop_front() {
                    self.capes.remove(&old);
                } else {
                    break;
                }
            }
            self.cape_order.push_back(uuid);
        }
    }

    /// Clear transient per-server caches and pending tracking sets on disconnect or server transfer.
    pub fn clear(&mut self) {
        self.skins.clear();
        self.skin_slim.clear();
        self.skin_order.clear();
        self.capes.clear();
        self.cape_order.clear();
        self.pending_skins.clear();
        self.pending_capes.clear();
        self.pending_packs.clear();
        self.active_server_pack = None;
        while self.rx.try_recv().is_ok() {}
        while self.fail_rx.try_recv().is_ok() {}
    }

    /// Queue an asynchronous SSRF-hardened fetch + `64x64` RGBA decode for a player's Mojang skin
    /// (cached under `cache/skins/<sha256>.png`; legacy `64x32` skins auto-upgrade to `64x64`).
    pub fn request_skin(&mut self, uuid: [u8; 16], url: String, is_slim: bool) {
        if !rc_proto::mojang_auth::is_allowed_mojang_texture_url(&url) {
            return;
        }
        self.skin_slim.insert(uuid, is_slim);
        if self.skins.contains_key(&uuid) || !self.pending_skins.insert(uuid) {
            return;
        }
        let dir = self.root_dir.join("cache").join("skins");
        let tx = self.tx.clone();
        let fail_tx = self.fail_tx.clone();
        let deduper = std::sync::Arc::clone(&self.skin_deduper);
        thread::spawn(move || {
            let _ = fs::create_dir_all(&dir);
            let hash_hex = sha256_hex(url.as_bytes());
            let path = dir.join(format!("{hash_hex}.png"));
            if !path.exists() {
                if let Some(_guard) = deduper.acquire_or_wait(&url) {
                    if !path.exists() {
                        if let Err(reason) = download_url_to_file(&url, &path) {
                            let _ = fail_tx.send(CacheFailure::Skin { uuid, reason });
                            return;
                        }
                    }
                }
            }
            if let Err(e) = rc_assets::skin_cache::validate_cached_skin_file_size(
                &path,
                rc_assets::skin_cache::SKIN_CACHE_MAX_FILE_BYTES,
            ) {
                let _ = fail_tx.send(CacheFailure::Skin {
                    uuid,
                    reason: format!("invalid skin file size: {e}"),
                });
                return;
            }
            if let Some((rgba_64x64, palette)) = decode_and_normalize_skin_png(&path) {
                let _ = tx.send(CacheEvent::SkinReady {
                    uuid,
                    is_slim,
                    rgba_64x64,
                    palette,
                });
            } else {
                let _ = fail_tx.send(CacheFailure::Skin {
                    uuid,
                    reason: "skin PNG decode failed".to_owned(),
                });
            }
        });
    }

    /// Queue an asynchronous SSRF-hardened fetch + `64x32` RGBA decode for a player's Mojang cape.
    pub fn request_cape(&mut self, uuid: [u8; 16], url: String) {
        if !rc_proto::mojang_auth::is_allowed_mojang_texture_url(&url) {
            return;
        }
        if self.capes.contains(&uuid) || !self.pending_capes.insert(uuid) {
            return;
        }
        let dir = self.root_dir.join("cache").join("skins");
        let tx = self.tx.clone();
        let fail_tx = self.fail_tx.clone();
        let deduper = std::sync::Arc::clone(&self.skin_deduper);
        thread::spawn(move || {
            let _ = fs::create_dir_all(&dir);
            let hash_hex = sha256_hex(url.as_bytes());
            let path = dir.join(format!("cape_{hash_hex}.png"));
            if !path.exists() {
                if let Some(_guard) = deduper.acquire_or_wait(&url) {
                    if !path.exists() {
                        if let Err(reason) = download_url_to_file(&url, &path) {
                            let _ = fail_tx.send(CacheFailure::Cape { uuid, reason });
                            return;
                        }
                    }
                }
            }
            if let Err(e) = rc_assets::skin_cache::validate_cached_skin_file_size(
                &path,
                rc_assets::skin_cache::SKIN_CACHE_MAX_FILE_BYTES,
            ) {
                let _ = fail_tx.send(CacheFailure::Cape {
                    uuid,
                    reason: format!("invalid cape file size: {e}"),
                });
                return;
            }
            if let Some(rgba_64x32) = decode_and_normalize_cape_png(&path) {
                let _ = tx.send(CacheEvent::CapeReady { uuid, rgba_64x32 });
            } else {
                let _ = fail_tx.send(CacheFailure::Cape {
                    uuid,
                    reason: "cape PNG decode failed".to_owned(),
                });
            }
        });
    }

    /// Validate server resource pack URL: strictly `http://` or `https://` with no control/whitespace chars.
    pub fn is_valid_pack_url(url: &str) -> bool {
        (url.starts_with("https://") || url.starts_with("http://"))
            && !url.chars().any(|c| c.is_control() || c.is_whitespace())
    }

    /// N28 (v197): Queue an asynchronous download + streaming SHA-1 verification of a server Resource Pack ZIP.
    /// Caches under `cache/server-packs/<sha1>.zip`, enforces `<= 250 MB` and path-traversal safety.
    pub fn request_resource_pack(&mut self, uuid: [u8; 16], url: String, expected_sha1: String) {
        const MAX_PACK_BYTES: u64 = 250 * 1024 * 1024;
        if !Self::is_valid_pack_url(&url) {
            let _ = self.tx.send(CacheEvent::ResourcePackFailed {
                uuid,
                url,
                reason: "rejected non-http(s) or malformed URL".to_owned(),
            });
            return;
        }
        if !self.pending_packs.insert(url.clone()) {
            return;
        }
        let dir = self.root_dir.join("cache").join("server-packs");
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = fs::create_dir_all(&dir);
            let has_explicit_sha1 =
                expected_sha1.len() == 40 && expected_sha1.bytes().all(|b| b.is_ascii_hexdigit());
            let safe_name = if has_explicit_sha1 {
                expected_sha1.to_ascii_lowercase()
            } else {
                let h = rc_proto::crypto::sha1_digest(url.as_bytes());
                h.iter().map(|b| format!("{b:02x}")).collect()
            };
            let path = dir.join(format!("{safe_name}.zip"));
            // Strict path traversal guard: final path must stay directly inside `cache/server-packs`.
            if path.parent() != Some(dir.as_path()) {
                let _ = tx.send(CacheEvent::ResourcePackFailed {
                    uuid,
                    url,
                    reason: "path traversal rejected".to_owned(),
                });
                return;
            }

            // 1. Check local cache hit (0-second load when SHA-1 & size match)
            let mut from_cache = false;
            if path.exists() {
                if let Ok((byte_len, actual_sha1)) = rc_assets::source::hash_file_sha1(&path) {
                    let size_ok = byte_len > 0 && byte_len <= MAX_PACK_BYTES;
                    let hash_ok =
                        !has_explicit_sha1 || actual_sha1.eq_ignore_ascii_case(&expected_sha1);
                    if size_ok && hash_ok {
                        from_cache = true;
                    } else {
                        let _ = fs::remove_file(&path);
                    }
                } else {
                    let _ = fs::remove_file(&path);
                }
            }

            // 2. Cache miss -> background streaming download (<= 250 MB)
            if !from_cache {
                if let Err(reason) = download_url_to_file(&url, &path) {
                    let _ = fs::remove_file(&path);
                    let _ = tx.send(CacheEvent::ResourcePackFailed { uuid, url, reason });
                    return;
                }
                match rc_assets::source::hash_file_sha1(&path) {
                    Ok((byte_len, actual_sha1)) => {
                        if byte_len == 0 || byte_len > MAX_PACK_BYTES {
                            let _ = fs::remove_file(&path);
                            let _ = tx.send(CacheEvent::ResourcePackFailed {
                                uuid,
                                url,
                                reason: format!(
                                    "pack size {byte_len} exceeds 250MB limit or is empty"
                                ),
                            });
                            return;
                        }
                        if has_explicit_sha1 && !actual_sha1.eq_ignore_ascii_case(&expected_sha1) {
                            let _ = fs::remove_file(&path);
                            let _ = tx.send(CacheEvent::ResourcePackReady {
                                uuid,
                                url,
                                path,
                                sha1_ok: false,
                                from_cache: false,
                            });
                            return;
                        }
                    }
                    Err(reason) => {
                        let _ = fs::remove_file(&path);
                        let _ = tx.send(CacheEvent::ResourcePackFailed { uuid, url, reason });
                        return;
                    }
                }
            }

            let _ = tx.send(CacheEvent::ResourcePackReady {
                uuid,
                url,
                path,
                sha1_ok: true,
                from_cache,
            });
        });
    }

    /// Drain completed background cache events into memory and clear failed pending UUIDs.
    pub fn poll(&mut self) -> Vec<CacheEvent> {
        while let Ok(fail) = self.fail_rx.try_recv() {
            match fail {
                CacheFailure::Skin { uuid, reason } => {
                    self.pending_skins.remove(&uuid);
                    log::warn!("[net-cache] skin fetch/decode failed: {reason}");
                }
                CacheFailure::Cape { uuid, reason } => {
                    self.pending_capes.remove(&uuid);
                    log::warn!("[net-cache] cape fetch/decode failed: {reason}");
                }
            }
        }
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match &ev {
                CacheEvent::SkinReady {
                    uuid,
                    is_slim,
                    palette,
                    ..
                } => {
                    self.insert_skin_bounded(*uuid, *palette, *is_slim);
                    self.pending_skins.remove(uuid);
                }
                CacheEvent::CapeReady { uuid, .. } => {
                    self.insert_cape_bounded(*uuid);
                    self.pending_capes.remove(uuid);
                }
                CacheEvent::ResourcePackReady {
                    url, path, sha1_ok, ..
                } => {
                    self.pending_packs.remove(url);
                    if *sha1_ok {
                        self.active_server_pack = Some(path.clone());
                    }
                }
                CacheEvent::ResourcePackFailed { url, .. } => {
                    self.pending_packs.remove(url);
                }
            }
            out.push(ev);
        }
        out
    }
}

fn download_url_to_file(url: &str, dest: &Path) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("unsupported URL scheme".to_owned());
    }
    static NEXT_TMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let req_id = NEXT_TMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pid = std::process::id();
    let base_name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let tmp = dest.with_file_name(format!("{base_name}.part.{pid}.{req_id}"));
    let proxy = rc_auth::http::ProxyConfig::from_env();
    let proxy_url = proxy.proxy_for_url(url);
    let bytes =
        rc_auth::http::http_download_part_with_resume(url, &tmp, proxy_url, 60).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            e.to_string()
        })?;
    const MAX_DOWNLOAD_BYTES: u64 = 250 * 1024 * 1024;
    if bytes == 0 || bytes > MAX_DOWNLOAD_BYTES {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "downloaded size {bytes} invalid or exceeds 250MB limit"
        ));
    }
    crate::platform::atomic_replace_file(&tmp, dest).map_err(|e| format!("rename failed: {e}"))?;
    Ok(())
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest (zero external crate deps) for `cache/skins/<sha256>.png`.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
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
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

fn decode_png_file_rgba(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    const MAX_SKIN_FILE_BYTES: u64 = 4 * 1024 * 1024;
    const MAX_SKIN_DIM: u32 = 1024;
    const MAX_SKIN_BUF_BYTES: usize = (MAX_SKIN_DIM as usize) * (MAX_SKIN_DIM as usize) * 4;
    if fs::metadata(path).ok()?.len() > MAX_SKIN_FILE_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let mut dec = png::Decoder::new_with_limits(
        std::io::Cursor::new(&bytes),
        png::Limits {
            bytes: MAX_SKIN_BUF_BYTES,
        },
    );
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let hdr = reader.info();
    if hdr.width == 0 || hdr.height == 0 || hdr.width > MAX_SKIN_DIM || hdr.height > MAX_SKIN_DIM {
        return None;
    }
    let out_len = reader.output_buffer_size();
    if out_len == 0 || out_len > MAX_SKIN_BUF_BYTES {
        return None;
    }
    let mut buf = vec![0u8; out_len];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let rgba_cap = (info.width as usize)
        .checked_mul(info.height as usize)?
        .checked_mul(4)?;
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(rgba_cap);
            for px in raw.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(rgba_cap);
            for px in raw.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(rgba_cap);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        _ => return None,
    };
    Some((info.width, info.height, rgba))
}

/// Decode a cached player skin PNG, normalize to `64x64` RGBA (upgrading legacy `64x32`), and compute palette.
pub fn decode_and_normalize_skin_png(path: &Path) -> Option<(Vec<u8>, SkinPalette)> {
    let (w, h, rgba) = decode_png_file_rgba(path)?;
    let norm = rc_assets::normalize_player_skin_rgba(w, h, &rgba)?;
    let avg_rect = |x0: usize, y0: usize, x1: usize, y1: usize| -> [f32; 3] {
        let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = (y * 64 + x) * 4;
                r += norm[idx] as f32 / 255.0;
                g += norm[idx + 1] as f32 / 255.0;
                b += norm[idx + 2] as f32 / 255.0;
                n += 1.0;
            }
        }
        if n > 0.0 {
            [r / n, g / n, b / n]
        } else {
            [0.75, 0.65, 0.55]
        }
    };
    let palette = SkinPalette {
        head_rgb: avg_rect(8, 8, 16, 16),
        body_rgb: avg_rect(20, 20, 28, 32),
    };
    Some((norm, palette))
}

/// Decode a cached player cape PNG and normalize to `64x32` RGBA.
pub fn decode_and_normalize_cape_png(path: &Path) -> Option<Vec<u8>> {
    let (w, h, rgba) = decode_png_file_rgba(path)?;
    rc_assets::normalize_player_cape_rgba(w, h, &rgba)
}



#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    fn wait_event(cache: &mut NetAssetCache) -> CacheEvent {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let evs = cache.poll();
            if let Some(ev) = evs.into_iter().next() {
                return ev;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for CacheEvent"
            );
            thread::sleep(Duration::from_millis(15));
        }
    }

    #[test]
    fn resource_pack_http_download_sha1_and_repoll_work() {
        let payload = b"PK\x03\x04fake-pack-bytes";
        let digest = rc_proto::crypto::sha1_digest(payload);
        let good_sha1: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        let bad_sha1 = "0".repeat(40);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = thread::spawn(move || {
            for _ in 0..3 {
                let (mut sock, _) = listener.accept().unwrap();
                let mut req = [0u8; 512];
                let n = sock.read(&mut req).unwrap_or(0);
                let head = String::from_utf8_lossy(&req[..n]);
                if head.contains("GET /missing.zip") {
                    let resp =
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(resp);
                } else {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes());
                    let _ = sock.write_all(payload);
                }
            }
        });

        let tmp_dir =
            std::env::temp_dir().join(format!("rc_net_cache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let mut cache = NetAssetCache::new(&tmp_dir);

        // 1. Valid SHA-1 download
        let u1 = [1u8; 16];
        let good_url = format!("http://127.0.0.1:{port}/good.zip");
        cache.request_resource_pack(u1, good_url.clone(), good_sha1.clone());
        match wait_event(&mut cache) {
            CacheEvent::ResourcePackReady {
                uuid,
                url,
                path,
                sha1_ok,
                ..
            } => {
                assert_eq!(uuid, u1);
                assert_eq!(url, good_url);
                assert!(sha1_ok);
                assert_eq!(cache.active_server_pack.as_deref(), Some(path.as_path()));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // 2. Mismatched SHA-1 does not replace active_server_pack
        let saved_active = cache.active_server_pack.clone();
        let u2 = [2u8; 16];
        let bad_url = format!("http://127.0.0.1:{port}/bad.zip");
        cache.request_resource_pack(u2, bad_url.clone(), bad_sha1);
        match wait_event(&mut cache) {
            CacheEvent::ResourcePackReady {
                uuid, url, sha1_ok, ..
            } => {
                assert_eq!(uuid, u2);
                assert_eq!(url, bad_url);
                assert!(!sha1_ok);
                assert_eq!(cache.active_server_pack, saved_active);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // 3. 404 returns ResourcePackFailed with matching UUID & clears pending_packs
        let u3 = [3u8; 16];
        let miss_url = format!("http://127.0.0.1:{port}/missing.zip");
        cache.request_resource_pack(u3, miss_url.clone(), "f".repeat(40));
        match wait_event(&mut cache) {
            CacheEvent::ResourcePackFailed { uuid, url, .. } => {
                assert_eq!(uuid, u3);
                assert_eq!(url, miss_url);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // 4. Re-requesting good_url after completion succeeds (pending_packs was cleaned up)
        let u4 = [4u8; 16];
        cache.request_resource_pack(u4, good_url.clone(), good_sha1);
        match wait_event(&mut cache) {
            CacheEvent::ResourcePackReady { uuid, sha1_ok, .. } => {
                assert_eq!(uuid, u4);
                assert!(sha1_ok);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let _ = srv.join();
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn skin_and_cape_failure_clears_pending_sets_and_clear_resets_cache() {
        let tmp_dir =
            std::env::temp_dir().join(format!("rc_net_cache_fail_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let mut cache = NetAssetCache::new(&tmp_dir);

        let skin_uuid = [0xAAu8; 16];
        let cape_uuid = [0xBBu8; 16];
        cache.pending_skins.insert(skin_uuid);
        cache.pending_capes.insert(cape_uuid);
        cache
            .fail_tx
            .send(CacheFailure::Skin {
                uuid: skin_uuid,
                reason: "decode error".to_owned(),
            })
            .unwrap();
        cache
            .fail_tx
            .send(CacheFailure::Cape {
                uuid: cape_uuid,
                reason: "http 404".to_owned(),
            })
            .unwrap();
        let _ = cache.poll();
        assert!(!cache.pending_skins.contains(&skin_uuid));
        assert!(!cache.pending_capes.contains(&cape_uuid));

        cache.pending_skins.insert(skin_uuid);
        cache
            .pending_packs
            .insert("https://example.com/a.zip".to_owned());
        cache.active_server_pack = Some(tmp_dir.join("a.zip"));
        cache.clear();
        assert!(cache.pending_skins.is_empty());
        assert!(cache.pending_capes.is_empty());
        assert!(cache.pending_packs.is_empty());
        assert!(cache.active_server_pack.is_none());

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}

#[cfg(test)]
mod v13_bounded_cache_tests {
    use super::{NetAssetCache, SkinPalette};

    #[test]
    fn in_memory_skin_and_cape_cache_evicts_oldest_at_cap() {
        let tmp = std::env::temp_dir().join(format!(
            "rc_net_cache_bound_{}",
            std::process::id()
        ));
        let mut cache = NetAssetCache::new(&tmp);
        let pal = SkinPalette {
            head_rgb: [1.0; 3],
            body_rgb: [1.0; 3],
        };
        let total = NetAssetCache::MAX_INMEM_SKIN_ENTRIES + 32;
        for i in 0..total {
            let mut uuid = [0u8; 16];
            uuid[0..8].copy_from_slice(&(i as u64).to_le_bytes());
            cache.insert_skin_bounded(uuid, pal, i % 2 == 0);
            cache.insert_cape_bounded(uuid);
        }
        assert_eq!(cache.skins.len(), NetAssetCache::MAX_INMEM_SKIN_ENTRIES);
        assert_eq!(cache.skin_slim.len(), NetAssetCache::MAX_INMEM_SKIN_ENTRIES);
        assert_eq!(cache.capes.len(), NetAssetCache::MAX_INMEM_SKIN_ENTRIES);
        let mut first = [0u8; 16];
        first[0..8].copy_from_slice(&0u64.to_le_bytes());
        assert!(cache.skin_is_slim(&first).is_none(), "oldest entry must be evicted");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
