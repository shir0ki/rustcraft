//! Online player skin & cape normalization, key formatting, and LRU dynamic skin pool.

use super::entity_atlas::{BannerCompositeTarget, EntityAtlasRect, banner_composite_atlas_key};

/// Format a 16-byte player UUID as lowercase 32-char hex.
pub fn uuid_hex_key(uuid: [u8; 16]) -> String {
    let mut s = String::with_capacity(32);
    for b in uuid {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

/// Canonical dynamic atlas key for an online player's custom skin.
pub fn dynamic_skin_atlas_key(uuid: [u8; 16]) -> String {
    format!("dynamic/skin/{}", uuid_hex_key(uuid))
}

/// Canonical dynamic atlas key for an online player's custom cape.
/// Synthetic `EntityTextureAtlas` key for a live server-streamed `128×128` map canvas (W54).
pub fn dynamic_map_atlas_key(map_id: i32) -> String {
    format!("__dyn_map/{map_id}")
}

pub fn dynamic_cape_atlas_key(uuid: [u8; 16]) -> String {
    format!("dynamic/cape/{}", uuid_hex_key(uuid))
}

/// Convert a legacy `64x32` Minecraft skin RGBA buffer into a modern `64x64` skin RGBA buffer
/// by horizontally mirroring the right leg `(0,16)` -> left leg `(16,48)` and right arm
/// `(40,16)` -> left arm `(32,48)` exactly per Vanilla's `SkinTextureDownloader` rules.
pub fn upgrade_legacy_skin_64x32_to_64x64(src_rgba: &[u8]) -> Vec<u8> {
    let mut dst = vec![0u8; 64 * 64 * 4];
    let copy_len = (64 * 32 * 4).min(src_rgba.len());
    dst[..copy_len].copy_from_slice(&src_rgba[..copy_len]);

    let copy_flip_x =
        |buf: &mut [u8], sx: usize, sy: usize, dx: usize, dy: usize, w: usize, h: usize| {
            for y in 0..h {
                for x in 0..w {
                    let src_idx = ((sy + y) * 64 + (sx + (w - 1 - x))) * 4;
                    let dst_idx = ((dy + y) * 64 + (dx + x)) * 4;
                    buf.copy_within(src_idx..src_idx + 4, dst_idx);
                }
            }
        };

    // Right leg (0,16) -> Left leg (16,48) with horizontal mirror & inner/outer face swap
    copy_flip_x(&mut dst, 4, 16, 20, 48, 4, 4); // Top
    copy_flip_x(&mut dst, 8, 16, 24, 48, 4, 4); // Bottom
    copy_flip_x(&mut dst, 0, 20, 24, 52, 4, 12); // Outer -> Right
    copy_flip_x(&mut dst, 4, 20, 20, 52, 4, 12); // Front
    copy_flip_x(&mut dst, 8, 20, 16, 52, 4, 12); // Inner -> Left
    copy_flip_x(&mut dst, 12, 20, 28, 52, 4, 12); // Back

    // Right arm (40,16) -> Left arm (32,48) with horizontal mirror & inner/outer face swap
    copy_flip_x(&mut dst, 44, 16, 36, 48, 4, 4); // Top
    copy_flip_x(&mut dst, 48, 16, 40, 48, 4, 4); // Bottom
    copy_flip_x(&mut dst, 40, 20, 40, 52, 4, 12); // Outer -> Right
    copy_flip_x(&mut dst, 44, 20, 36, 52, 4, 12); // Front
    copy_flip_x(&mut dst, 48, 20, 32, 52, 4, 12); // Inner -> Left
    copy_flip_x(&mut dst, 52, 20, 44, 52, 4, 12); // Back

    // Force base layer regions opaque (Vanilla strips alpha on base head/torso/limbs)
    let set_opaque = |buf: &mut [u8], x0: usize, y0: usize, x1: usize, y1: usize| {
        for y in y0..y1 {
            for x in x0..x1 {
                buf[(y * 64 + x) * 4 + 3] = 255;
            }
        }
    };
    set_opaque(&mut dst, 0, 0, 32, 16); // Head base
    set_opaque(&mut dst, 0, 16, 64, 32); // Body, Right Arm, Right Leg base
    set_opaque(&mut dst, 16, 48, 48, 64); // Left Leg, Left Arm base
    dst
}

/// Normalize any valid Mojang skin RGBA (`64x64`, legacy `64x32`, or HD `128x128`/`128x64`)
/// into a canonical `64x64` RGBA buffer ready for `queue.write_texture`.
pub fn normalize_player_skin_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if rgba.len() < (w as usize) * (h as usize) * 4 || w == 0 || h == 0 {
        return None;
    }
    if w == 64 && h == 64 {
        return Some(rgba[..64 * 64 * 4].to_vec());
    }
    if w == 64 && h == 32 {
        return Some(upgrade_legacy_skin_64x32_to_64x64(rgba));
    }
    let target_h = if w == h * 2 { 32u32 } else { 64u32 };
    let mut scaled = vec![0u8; (64 * target_h * 4) as usize];
    for y in 0..target_h {
        let sy = ((y as u64 * h as u64) / target_h as u64) as usize;
        for x in 0..64u32 {
            let sx = ((x as u64 * w as u64) / 64) as usize;
            let si = (sy * w as usize + sx) * 4;
            let di = (y as usize * 64 + x as usize) * 4;
            scaled[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
        }
    }
    if target_h == 32 {
        Some(upgrade_legacy_skin_64x32_to_64x64(&scaled))
    } else {
        Some(scaled)
    }
}

/// Normalize any Mojang cape PNG (`64x32` standard or `22x17` legacy) into `64x32` RGBA.
pub fn normalize_player_cape_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if rgba.len() < (w as usize) * (h as usize) * 4 || w == 0 || h == 0 {
        return None;
    }
    if w == 64 && h == 32 {
        return Some(rgba[..64 * 32 * 4].to_vec());
    }
    let mut out = vec![0u8; 64 * 32 * 4];
    if w <= 64 && h <= 32 {
        for y in 0..(h as usize) {
            let s_off = y * (w as usize) * 4;
            let d_off = y * 64 * 4;
            let row = (w as usize) * 4;
            out[d_off..d_off + row].copy_from_slice(&rgba[s_off..s_off + row]);
        }
    } else {
        for y in 0..32u32 {
            let sy = ((y as u64 * h as u64) / 32) as usize;
            for x in 0..64u32 {
                let sx = ((x as u64 * w as u64) / 64) as usize;
                let si = (sy * w as usize + sx) * 4;
                let di = (y as usize * 64 + x as usize) * 4;
                out[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
            }
        }
    }
    Some(out)
}

/// Fixed-size LRU slot pool for hot-updating online player skins (`64x64`) and capes (`64x32`)
/// inside the live GPU [`EntityTextureAtlas`] with zero full-atlas reupload.
#[derive(Clone, Debug, Default)]
pub struct DynamicSkinPool {
    skin_slots: Vec<EntityAtlasRect>,
    skin_owners: Vec<Option<([u8; 16], u64)>>,
    cape_slots: Vec<EntityAtlasRect>,
    cape_owners: Vec<Option<([u8; 16], u64)>>,
    map_slots: Vec<EntityAtlasRect>,
    map_owners: Vec<Option<(i32, u64)>>,
    banner_slots: Vec<EntityAtlasRect>,
    banner_owners: Vec<Option<((BannerCompositeTarget, u64), u64)>>,
    clock: u64,
}

impl DynamicSkinPool {
    pub fn new(
        skin_slots: Vec<EntityAtlasRect>,
        cape_slots: Vec<EntityAtlasRect>,
        map_slots: Vec<EntityAtlasRect>,
        banner_slots: Vec<EntityAtlasRect>,
    ) -> Self {
        let skin_len = skin_slots.len();
        let cape_len = cape_slots.len();
        let map_len = map_slots.len();
        let banner_len = banner_slots.len();
        Self {
            skin_slots,
            skin_owners: vec![None; skin_len],
            cape_slots,
            cape_owners: vec![None; cape_len],
            map_slots,
            map_owners: vec![None; map_len],
            banner_slots,
            banner_owners: vec![None; banner_len],
            clock: 0,
        }
    }

    fn allocate_in(
        slots: &[EntityAtlasRect],
        owners: &mut [Option<([u8; 16], u64)>],
        clock: &mut u64,
        uuid: [u8; 16],
    ) -> Option<(EntityAtlasRect, Option<[u8; 16]>)> {
        if slots.is_empty() {
            return None;
        }
        *clock = clock.wrapping_add(1);
        let tick = *clock;
        if let Some(idx) = owners
            .iter()
            .position(|o| matches!(o, Some((u, _)) if *u == uuid))
        {
            owners[idx] = Some((uuid, tick));
            return Some((slots[idx], None));
        }
        if let Some(idx) = owners.iter().position(|o| o.is_none()) {
            owners[idx] = Some((uuid, tick));
            return Some((slots[idx], None));
        }
        let mut lru_idx = 0usize;
        let mut lru_tick = u64::MAX;
        for (i, owner) in owners.iter().enumerate() {
            if let Some((_, t)) = owner {
                if *t < lru_tick {
                    lru_tick = *t;
                    lru_idx = i;
                }
            }
        }
        let evicted = owners[lru_idx].map(|(u, _)| u);
        owners[lru_idx] = Some((uuid, tick));
        Some((slots[lru_idx], evicted))
    }

    /// Allocate or LRU-evict a `64x64` skin slot for `uuid`.
    pub fn allocate_skin(&mut self, uuid: [u8; 16]) -> Option<(EntityAtlasRect, Option<String>)> {
        Self::allocate_in(
            &self.skin_slots,
            &mut self.skin_owners,
            &mut self.clock,
            uuid,
        )
        .map(|(rect, evicted)| (rect, evicted.map(dynamic_skin_atlas_key)))
    }

    /// Allocate or LRU-evict a `64x32` cape slot for `uuid`.
    pub fn allocate_cape(&mut self, uuid: [u8; 16]) -> Option<(EntityAtlasRect, Option<String>)> {
        Self::allocate_in(
            &self.cape_slots,
            &mut self.cape_owners,
            &mut self.clock,
            uuid,
        )
        .map(|(rect, evicted)| (rect, evicted.map(dynamic_cape_atlas_key)))
    }

    /// Allocate or LRU-evict a `128×128` dynamic map canvas slot for `map_id` (W54).
    pub fn allocate_map(&mut self, map_id: i32) -> Option<(EntityAtlasRect, Option<String>)> {
        if self.map_slots.is_empty() {
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        let tick = self.clock;
        if let Some(idx) = self
            .map_owners
            .iter()
            .position(|o| matches!(o, Some((id, _)) if *id == map_id))
        {
            self.map_owners[idx] = Some((map_id, tick));
            return Some((self.map_slots[idx], None));
        }
        if let Some(idx) = self.map_owners.iter().position(|o| o.is_none()) {
            self.map_owners[idx] = Some((map_id, tick));
            return Some((self.map_slots[idx], None));
        }
        let mut lru_idx = 0usize;
        let mut lru_tick = u64::MAX;
        for (i, owner) in self.map_owners.iter().enumerate() {
            if let Some((_, t)) = owner {
                if *t < lru_tick {
                    lru_tick = *t;
                    lru_idx = i;
                }
            }
        }
        let evicted = self.map_owners[lru_idx].map(|(id, _)| dynamic_map_atlas_key(id));
        self.map_owners[lru_idx] = Some((map_id, tick));
        Some((self.map_slots[lru_idx], evicted))
    }

    /// Allocate or LRU-evict a `64×64` dynamic banner/shield composite slot (F22).
    pub fn allocate_banner(
        &mut self,
        target: BannerCompositeTarget,
        signature: u64,
    ) -> Option<(EntityAtlasRect, Option<String>)> {
        if self.banner_slots.is_empty() {
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        let tick = self.clock;
        let owner_key = (target, signature);
        if let Some(idx) = self
            .banner_owners
            .iter()
            .position(|o| matches!(o, Some((k, _)) if *k == owner_key))
        {
            self.banner_owners[idx] = Some((owner_key, tick));
            return Some((self.banner_slots[idx], None));
        }
        if let Some(idx) = self.banner_owners.iter().position(|o| o.is_none()) {
            self.banner_owners[idx] = Some((owner_key, tick));
            return Some((self.banner_slots[idx], None));
        }
        let mut lru_idx = 0usize;
        let mut lru_tick = u64::MAX;
        for (i, owner) in self.banner_owners.iter().enumerate() {
            if let Some((_, t)) = owner {
                if *t < lru_tick {
                    lru_tick = *t;
                    lru_idx = i;
                }
            }
        }
        let evicted =
            self.banner_owners[lru_idx].map(|((t, sig), _)| banner_composite_atlas_key(t, sig));
        self.banner_owners[lru_idx] = Some((owner_key, tick));
        Some((self.banner_slots[lru_idx], evicted))
    }
}

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

/// Per-file download/cache size cap for player skin & cape PNGs (2 MiB, anti-OOM).
pub const SKIN_CACHE_MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum age for cached skin/cape files before startup eviction (30 days).
pub const SKIN_CACHE_MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;
/// Maximum aggregate disk usage for `cache/skins` (128 MiB).
pub const SKIN_CACHE_MAX_TOTAL_BYTES: u64 = 128 * 1024 * 1024;

/// Thread-safe in-flight URL deduplicator so concurrent requests for the same skin/cape URL
/// never trigger duplicate HTTP downloads.
#[derive(Default)]
pub struct SkinDownloadDeduper {
    inflight: Mutex<HashSet<String>>,
    cv: Condvar,
}

/// RAII guard that releases an in-flight URL slot and wakes any waiting callers on drop.
pub struct InFlightUrlGuard {
    deduper: Arc<SkinDownloadDeduper>,
    url: String,
}

impl Drop for InFlightUrlGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = self.deduper.inflight.lock() {
            set.remove(&self.url);
            self.deduper.cv.notify_all();
        }
    }
}

impl SkinDownloadDeduper {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Acquire exclusive download ownership for `url`.
    /// Returns `Some(guard)` if this caller should perform the HTTP download, or `None` if
    /// another thread was already downloading `url` and has now finished (caller may reuse cache).
    pub fn acquire_or_wait(self: &Arc<Self>, url: &str) -> Option<InFlightUrlGuard> {
        let mut set = self.inflight.lock().ok()?;
        if set.contains(url) {
            while set.contains(url) {
                set = self.cv.wait(set).ok()?;
            }
            return None;
        }
        set.insert(url.to_owned());
        Some(InFlightUrlGuard {
            deduper: Arc::clone(self),
            url: url.to_owned(),
        })
    }
}

/// Verify a cached skin/cape PNG file is non-empty and within `max_bytes`.
/// Removes the file if it exceeds the limit to prevent repeated OOM attempts.
pub fn validate_cached_skin_file_size(path: &Path, max_bytes: u64) -> Result<u64, String> {
    let meta = fs::metadata(path).map_err(|e| format!("stat failed: {e}"))?;
    let len = meta.len();
    if len == 0 {
        let _ = fs::remove_file(path);
        return Err("empty skin file".to_owned());
    }
    if len > max_bytes {
        let _ = fs::remove_file(path);
        return Err(format!(
            "skin file size {len} exceeds cap {max_bytes} bytes"
        ));
    }
    Ok(len)
}

/// Prune `dir` at startup: deletes files older than `max_age_secs` and then evicts
/// oldest files until total directory size is `<= max_total_bytes`.
/// Returns `(files_removed, bytes_freed)`.
pub fn prune_skin_cache_dir(dir: &Path, max_age_secs: u64, max_total_bytes: u64) -> (usize, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let now = SystemTime::now();
    let max_age = Duration::from_secs(max_age_secs);
    let mut removed_files = 0usize;
    let mut removed_bytes = 0u64;
    let mut kept: Vec<(std::path::PathBuf, SystemTime, u64)> = Vec::new();
    let mut total_bytes = 0u64;

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let size = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let expired = now
            .duration_since(mtime)
            .map(|age| age > max_age)
            .unwrap_or(false);
        if expired {
            if fs::remove_file(&path).is_ok() {
                removed_files += 1;
                removed_bytes = removed_bytes.saturating_add(size);
            }
        } else {
            total_bytes = total_bytes.saturating_add(size);
            kept.push((path, mtime, size));
        }
    }

    if total_bytes > max_total_bytes {
        // Oldest first
        kept.sort_by_key(|(_, mtime, _)| *mtime);
        for (path, _, size) in kept {
            if total_bytes <= max_total_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(size);
                removed_files += 1;
                removed_bytes = removed_bytes.saturating_add(size);
            }
        }
    }

    (removed_files, removed_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduper_blocks_duplicate_inflight_url_and_releases_on_drop() {
        let deduper = SkinDownloadDeduper::new();
        let url = "https://textures.minecraft.net/texture/test_skin_abc";
        let guard = deduper.acquire_or_wait(url).expect("first caller acquires");

        let d2 = Arc::clone(&deduper);
        let url2 = url.to_owned();
        let handle = std::thread::spawn(move || d2.acquire_or_wait(&url2).is_none());

        std::thread::sleep(Duration::from_millis(25));
        drop(guard);

        let waited_and_reused = handle.join().expect("thread join");
        assert!(
            waited_and_reused,
            "second caller should wait and skip duplicate HTTP"
        );

        // After completion, a new download (e.g. cache miss retry) can acquire again
        assert!(deduper.acquire_or_wait(url).is_some());
    }

    #[test]
    fn validate_skin_file_size_rejects_oversized_files() {
        let dir = std::env::temp_dir().join(format!("rc_skin_cap_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let ok_path = dir.join("ok.png");
        let big_path = dir.join("big.png");
        fs::write(&ok_path, vec![1u8; 1024]).unwrap();
        fs::write(&big_path, vec![2u8; 4096]).unwrap();

        assert_eq!(
            validate_cached_skin_file_size(&ok_path, 2048).unwrap(),
            1024
        );
        assert!(validate_cached_skin_file_size(&big_path, 2048).is_err());
        assert!(!big_path.exists(), "oversized file should be deleted");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_skin_cache_evicts_over_quota_files() {
        let dir = std::env::temp_dir().join(format!("rc_skin_prune_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let f1 = dir.join("a.png");
        let f2 = dir.join("b.png");
        let f3 = dir.join("c.png");
        fs::write(&f1, vec![1u8; 600]).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        fs::write(&f2, vec![2u8; 600]).unwrap();
        std::thread::sleep(Duration::from_millis(15));
        fs::write(&f3, vec![3u8; 600]).unwrap();

        let (removed, freed) = prune_skin_cache_dir(&dir, SKIN_CACHE_MAX_AGE_SECS, 1000);
        assert_eq!(removed, 2);
        assert_eq!(freed, 1200);
        assert!(f3.exists(), "newest file within quota should survive");

        let _ = fs::remove_dir_all(&dir);
    }
}

/// Maximum dynamic skin/cape/map GPU texture uploads processed per render frame.
pub const MAX_DYNAMIC_UPLOADS_PER_FRAME: usize = 4;
/// Maximum GPU texture upload byte budget per render frame (2 MiB).
pub const MAX_UPLOAD_BYTES_PER_FRAME: usize = 2 * 1024 * 1024;

/// A coalesced dynamic texture upload waiting for its per-frame GPU upload budget slot.
#[derive(Clone, Debug)]
pub enum PendingDynamicUpload {
    Skin {
        uuid: [u8; 16],
        rgba: Vec<u8>,
    },
    Cape {
        uuid: [u8; 16],
        rgba: Vec<u8>,
    },
    Map {
        map_id: i32,
        rgba: Vec<u8>,
    },
    BannerComposite {
        key: String,
        target: BannerCompositeTarget,
        signature: u64,
        rgba: Vec<u8>,
    },
}

impl PendingDynamicUpload {
    #[inline]
    pub fn byte_len(&self) -> usize {
        match self {
            Self::Skin { rgba, .. }
            | Self::Cape { rgba, .. }
            | Self::Map { rgba, .. }
            | Self::BannerComposite { rgba, .. } => rgba.len(),
        }
    }

    fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Skin { uuid: a, .. }, Self::Skin { uuid: b, .. }) => a == b,
            (Self::Cape { uuid: a, .. }, Self::Cape { uuid: b, .. }) => a == b,
            (Self::Map { map_id: a, .. }, Self::Map { map_id: b, .. }) => a == b,
            (
                Self::BannerComposite {
                    target: ta,
                    signature: sa,
                    ..
                },
                Self::BannerComposite {
                    target: tb,
                    signature: sb,
                    ..
                },
            ) => ta == tb && sa == sb,
            _ => false,
        }
    }
}

/// Frame-budgeted FIFO queue for dynamic skins, capes, and map canvases.
/// Coalesces duplicate updates for the same target UUID/map_id and defers overflow to subsequent frames.
#[derive(Default, Debug)]
pub struct DynamicUploadBudgetQueue {
    queue: std::collections::VecDeque<PendingDynamicUpload>,
}

impl DynamicUploadBudgetQueue {
    pub fn new() -> Self {
        Self {
            queue: std::collections::VecDeque::with_capacity(16),
        }
    }

    pub fn clear(&mut self) {
        self.queue.clear();
    }

    /// Push a new upload; replaces any already-queued upload targeting the same skin/cape/map.
    pub fn enqueue(&mut self, item: PendingDynamicUpload) {
        for existing in &mut self.queue {
            if existing.same_target(&item) {
                *existing = item;
                return;
            }
        }
        self.queue.push_back(item);
    }

    /// Drain up to `max_items` and `max_bytes` into `out`, always advancing at least 1 item if non-empty.
    /// Returns the total bytes drained.
    pub fn drain_budget(
        &mut self,
        max_items: usize,
        max_bytes: usize,
        out: &mut Vec<PendingDynamicUpload>,
    ) -> usize {
        out.clear();
        let mut used_bytes = 0usize;
        while out.len() < max_items {
            let Some(front) = self.queue.front() else {
                break;
            };
            let sz = front.byte_len();
            if !out.is_empty() && used_bytes.saturating_add(sz) > max_bytes {
                break;
            }
            if let Some(item) = self.queue.pop_front() {
                used_bytes = used_bytes.saturating_add(sz);
                out.push(item);
            }
        }
        used_bytes
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.queue.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

#[cfg(test)]
mod upload_budget_tests {
    use super::*;

    #[test]
    fn coalesces_duplicate_targets_and_enforces_frame_budget() {
        let mut q = DynamicUploadBudgetQueue::new();
        for i in 0..7u8 {
            let mut uuid = [0u8; 16];
            uuid[0] = i;
            q.enqueue(PendingDynamicUpload::Skin {
                uuid,
                rgba: vec![i; 64 * 64 * 4],
            });
        }
        // Coalesce duplicate for uuid[0] == 2
        let mut dup = [0u8; 16];
        dup[0] = 2;
        q.enqueue(PendingDynamicUpload::Skin {
            uuid: dup,
            rgba: vec![99; 64 * 64 * 4],
        });
        assert_eq!(q.len(), 7);

        let mut batch = Vec::new();
        let bytes1 = q.drain_budget(
            MAX_DYNAMIC_UPLOADS_PER_FRAME,
            MAX_UPLOAD_BYTES_PER_FRAME,
            &mut batch,
        );
        assert_eq!(batch.len(), 4);
        assert_eq!(bytes1, 4 * 64 * 64 * 4);
        assert_eq!(q.len(), 3);

        // Verify coalesced payload for index 2
        if let PendingDynamicUpload::Skin { rgba, .. } = &batch[2] {
            assert_eq!(rgba[0], 99);
        } else {
            panic!("expected Skin variant");
        }

        let bytes2 = q.drain_budget(
            MAX_DYNAMIC_UPLOADS_PER_FRAME,
            MAX_UPLOAD_BYTES_PER_FRAME,
            &mut batch,
        );
        assert_eq!(batch.len(), 3);
        assert_eq!(bytes2, 3 * 64 * 64 * 4);
        assert_eq!(q.len(), 0);
    }
}
