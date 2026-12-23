//! Pure-Rust asynchronous cache for remote server Resource Pack ZIPs (SHA-1 verified)
//! and remote multiplayer Player Skin PNGs (Mojang `textures` URLs).
//!
//! Zero C dependencies: uses background worker threads + system `curl` for HTTPS fetch,
//! `rc_proto::crypto::sha1_digest` for integrity verification, and `png` for skin sampling.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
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
    SkinReady { uuid: [u8; 16], palette: SkinPalette },
    ResourcePackReady { uuid: [u8; 16], url: String, path: PathBuf, sha1_ok: bool },
    ResourcePackFailed { uuid: [u8; 16], url: String, reason: String },
}

pub struct NetAssetCache {
    root_dir: PathBuf,
    tx: Sender<CacheEvent>,
    rx: Receiver<CacheEvent>,
    skins: HashMap<[u8; 16], SkinPalette>,
    pending_skins: HashSet<[u8; 16]>,
    pending_packs: HashSet<String>,
    pub active_server_pack: Option<PathBuf>,
}

impl NetAssetCache {
    pub fn new(base_dir: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            root_dir: base_dir.to_path_buf(),
            tx,
            rx,
            skins: HashMap::new(),
            pending_skins: HashSet::new(),
            pending_packs: HashSet::new(),
            active_server_pack: None,
        }
    }

    #[allow(dead_code)]
    pub fn skin_palette(&self, uuid: &[u8; 16]) -> Option<SkinPalette> {
        self.skins.get(uuid).copied()
    }

    /// Queue an asynchronous fetch + PNG palette sample for a remote player's Mojang skin.
    pub fn request_skin(&mut self, uuid: [u8; 16], url: String) {
        if self.skins.contains_key(&uuid) || !self.pending_skins.insert(uuid) {
            return;
        }
        let dir = self.root_dir.join("skins");
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = fs::create_dir_all(&dir);
            let hex: String = uuid.iter().map(|b| format!("{b:02x}")).collect();
            let path = dir.join(format!("{hex}.png"));
            if !path.exists() {
                if download_url_to_file(&url, &path).is_err() {
                    return;
                }
            }
            if let Some(palette) = sample_skin_png(&path) {
                let _ = tx.send(CacheEvent::SkinReady { uuid, palette });
            }
        });
    }

    /// Queue an asynchronous download + SHA-1 verification of a server Resource Pack ZIP.
    pub fn request_resource_pack(&mut self, uuid: [u8; 16], url: String, expected_sha1: String) {
        if url.is_empty() || !self.pending_packs.insert(url.clone()) {
            return;
        }
        let dir = self.root_dir.join("resource_packs");
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = fs::create_dir_all(&dir);
            let safe_name = if expected_sha1.len() == 40
                && expected_sha1.chars().all(|c| c.is_ascii_hexdigit())
            {
                expected_sha1.to_ascii_lowercase()
            } else {
                let h = rc_proto::crypto::sha1_digest(url.as_bytes());
                h.iter().map(|b| format!("{b:02x}")).collect()
            };
            let path = dir.join(format!("{safe_name}.zip"));
            if !path.exists() {
                if let Err(reason) = download_url_to_file(&url, &path) {
                    let _ = tx.send(CacheEvent::ResourcePackFailed { uuid, url, reason });
                    return;
                }
            }
            let sha1_ok = if expected_sha1.len() == 40 {
                fs::read(&path)
                    .ok()
                    .map(|bytes| {
                        let d = rc_proto::crypto::sha1_digest(&bytes);
                        let actual: String = d.iter().map(|b| format!("{b:02x}")).collect();
                        actual.eq_ignore_ascii_case(&expected_sha1)
                    })
                    .unwrap_or(false)
            } else {
                true
            };
            let _ = tx.send(CacheEvent::ResourcePackReady { uuid, url, path, sha1_ok });
        });
    }

    /// Drain completed background cache events into memory.
    pub fn poll(&mut self) -> Vec<CacheEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match &ev {
                CacheEvent::SkinReady { uuid, palette } => {
                    self.skins.insert(*uuid, *palette);
                    self.pending_skins.remove(uuid);
                }
                CacheEvent::ResourcePackReady { url, path, sha1_ok, .. } => {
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
    let tmp = dest.with_extension("part");
    let status = std::process::Command::new("curl")
        .args([
            "-sSLf",
            "--max-time",
            "15",
            "--max-filesize",
            "67108864",
            "-o",
            tmp.to_string_lossy().as_ref(),
            url,
        ])
        .status()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    if !status.success() {
        let _ = fs::remove_file(&tmp);
        return Err(format!("download exited with {status}"));
    }
    fs::rename(&tmp, dest).map_err(|e| format!("rename failed: {e}"))?;
    Ok(())
}

/// Sample average face `(8..16, 8..16)` and torso `(20..28, 20..32)` colors from a 64x64/64x32 MC skin PNG.
pub fn sample_skin_png(path: &Path) -> Option<SkinPalette> {
    let file = fs::File::open(path).ok()?;
    let decoder = png::Decoder::new(file);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let bpp = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return None,
    };
    let avg_rect = |x0: u32, y0: u32, x1: u32, y1: u32| -> [f32; 3] {
        let (mut r, mut g, mut b, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for y in y0..y1.min(info.height) {
            for x in x0..x1.min(info.width) {
                let idx = ((y * info.width + x) as usize) * bpp;
                if idx + 2 < bytes.len() {
                    r += bytes[idx] as f32 / 255.0;
                    g += bytes[idx + 1] as f32 / 255.0;
                    b += bytes[idx + 2] as f32 / 255.0;
                    n += 1.0;
                }
            }
        }
        if n > 0.0 { [r / n, g / n, b / n] } else { [0.75, 0.65, 0.55] }
    };
    Some(SkinPalette {
        head_rgb: avg_rect(8, 8, 16, 16),
        body_rgb: avg_rect(20, 20, 28, 32),
    })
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
            assert!(Instant::now() < deadline, "timed out waiting for CacheEvent");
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
                    let resp = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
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

        let tmp_dir = std::env::temp_dir().join(format!("rc_net_cache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let mut cache = NetAssetCache::new(&tmp_dir);

        // 1. Valid SHA-1 download
        let u1 = [1u8; 16];
        let good_url = format!("http://127.0.0.1:{port}/good.zip");
        cache.request_resource_pack(u1, good_url.clone(), good_sha1.clone());
        match wait_event(&mut cache) {
            CacheEvent::ResourcePackReady { uuid, url, path, sha1_ok } => {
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
            CacheEvent::ResourcePackReady { uuid, url, sha1_ok, .. } => {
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
}
