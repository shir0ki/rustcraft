//! Entity, armor, particle, environment, font sheet & panorama texture atlas extraction and 2D packing.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use png::{ColorType, Decoder, Transformations};
use zip::ZipArchive;

const MAX_ENTITY_ATLAS_PNG_BYTES: u64 = 32 * 1024 * 1024;

fn read_zip_entry_capped(reader: &mut impl Read, max_bytes: u64) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    reader
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .ok()?;
    if (buf.len() as u64) > max_bytes {
        return None;
    }
    Some(buf)
}

/// Default 2D entity/armor texture atlas dimension (2048x2048 Rgba8UnormSrgb).
pub const ENTITY_ATLAS_SIZE: u32 = 2048;
/// Maximum fallback dimension for HD entity resource packs before dropping textures.
pub const ENTITY_ATLAS_MAX_SIZE: u32 = 4096;
/// Pre-reserved dynamic 64x64 online player skin slots in [`EntityTextureAtlas`].
pub const DYNAMIC_SKIN_SLOT_COUNT: usize = 64;
/// Pre-reserved dynamic 64x32 online player cape slots in [`EntityTextureAtlas`].
pub const DYNAMIC_CAPE_SLOT_COUNT: usize = 32;
/// Reserved `128×128` dynamic map canvas LRU slots inside `EntityTextureAtlas` (W54).
pub const DYNAMIC_MAP_SLOT_COUNT: usize = 8;
/// Reserved `64×64` dynamic multi-layer banner/shield composite LRU slots inside `EntityTextureAtlas` (F22).
pub const DYNAMIC_BANNER_SLOT_COUNT: usize = 32;
/// Reserved `64×32` dynamic trimmed armor layer LRU slots inside `EntityTextureAtlas` (F23).
pub const DYNAMIC_ARMOR_TRIM_SLOT_COUNT: usize = 32;

/// Pixel rectangle `(px_x, px_y, px_w, px_h)` of a packed entity/armor PNG in [`EntityTextureAtlas`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EntityAtlasRect {
    pub px_x: u32,
    pub px_y: u32,
    pub px_w: u32,
    pub px_h: u32,
}

impl EntityAtlasRect {
    /// Map local normalized UV `[0..1, 0..1]` to normalized atlas UV `[0..1, 0..1]`.
    #[inline]
    pub fn normalized_uv(
        &self,
        atlas_w: u32,
        atlas_h: u32,
        local_u: f32,
        local_v: f32,
    ) -> [f32; 2] {
        let aw = atlas_w.max(1) as f32;
        let ah = atlas_h.max(1) as f32;
        let u = (self.px_x as f32 + local_u.clamp(0.0, 1.0) * self.px_w as f32) / aw;
        let v = (self.px_y as f32 + local_v.clamp(0.0, 1.0) * self.px_h as f32) / ah;
        [u, v]
    }

    /// Map Mojang pixel coordinates (e.g. `(8.0, 8.0)` on a 64x64 skin) to normalized atlas UV.
    #[inline]
    pub fn pixel_uv(
        &self,
        atlas_w: u32,
        atlas_h: u32,
        local_px_x: f32,
        local_px_y: f32,
    ) -> [f32; 2] {
        let aw = atlas_w.max(1) as f32;
        let ah = atlas_h.max(1) as f32;
        let u = (self.px_x as f32 + local_px_x.clamp(0.0, self.px_w as f32)) / aw;
        let v = (self.px_y as f32 + local_px_y.clamp(0.0, self.px_h as f32)) / ah;
        [u, v]
    }
}

/// Zero-dependency Guillotine Best-Short-Side-Fit 2D rectangle packer for runtime entity/armor PNGs.
pub struct EntityAtlasPacker {
    width: u32,
    height: u32,
    free_rects: Vec<EntityAtlasRect>,
    rgba: Vec<u8>,
}

impl EntityAtlasPacker {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(16);
        let h = height.max(16);
        Self {
            width: w,
            height: h,
            free_rects: vec![EntityAtlasRect {
                px_x: 0,
                px_y: 0,
                px_w: w,
                px_h: h,
            }],
            rgba: vec![0u8; (w as usize) * (h as usize) * 4],
        }
    }

    /// Allocate a non-overlapping `(w, h)` pixel rectangle using Best-Short-Side-Fit Guillotine splitting.
    pub fn allocate(&mut self, w: u32, h: u32) -> Option<EntityAtlasRect> {
        if w == 0 || h == 0 || w > self.width || h > self.height {
            return None;
        }
        let mut best_idx: Option<usize> = None;
        let mut best_short = u32::MAX;
        let mut best_long = u32::MAX;
        for (idx, r) in self.free_rects.iter().enumerate() {
            if r.px_w >= w && r.px_h >= h {
                let rem_w = r.px_w - w;
                let rem_h = r.px_h - h;
                let short_side = rem_w.min(rem_h);
                let long_side = rem_w.max(rem_h);
                if short_side < best_short || (short_side == best_short && long_side < best_long) {
                    best_short = short_side;
                    best_long = long_side;
                    best_idx = Some(idx);
                }
            }
        }
        let idx = best_idx?;
        let chosen = self.free_rects.swap_remove(idx);
        let placed = EntityAtlasRect {
            px_x: chosen.px_x,
            px_y: chosen.px_y,
            px_w: w,
            px_h: h,
        };
        let rem_w = chosen.px_w - w;
        let rem_h = chosen.px_h - h;
        // Maximize larger leftover rectangle area (Guillotine split)
        let split_vert =
            (rem_w as u64) * (chosen.px_h as u64) > (chosen.px_w as u64) * (rem_h as u64);
        if split_vert {
            if rem_w > 0 {
                self.free_rects.push(EntityAtlasRect {
                    px_x: chosen.px_x + w,
                    px_y: chosen.px_y,
                    px_w: rem_w,
                    px_h: chosen.px_h,
                });
            }
            if rem_h > 0 {
                self.free_rects.push(EntityAtlasRect {
                    px_x: chosen.px_x,
                    px_y: chosen.px_y + h,
                    px_w: w,
                    px_h: rem_h,
                });
            }
        } else {
            if rem_w > 0 {
                self.free_rects.push(EntityAtlasRect {
                    px_x: chosen.px_x + w,
                    px_y: chosen.px_y,
                    px_w: rem_w,
                    px_h: h,
                });
            }
            if rem_h > 0 {
                self.free_rects.push(EntityAtlasRect {
                    px_x: chosen.px_x,
                    px_y: chosen.px_y + h,
                    px_w: chosen.px_w,
                    px_h: rem_h,
                });
            }
        }
        Some(placed)
    }

    /// Blit a tightly packed RGBA8 image into its allocated rectangle inside the atlas buffer.
    pub fn blit(&mut self, rect: EntityAtlasRect, src_rgba: &[u8]) {
        let row_bytes = (rect.px_w as usize) * 4;
        let atlas_w = self.width as usize;
        for row in 0..(rect.px_h as usize) {
            let s_off = row * row_bytes;
            let d_off = (((rect.px_y as usize) + row) * atlas_w + (rect.px_x as usize)) * 4;
            if s_off + row_bytes <= src_rgba.len() && d_off + row_bytes <= self.rgba.len() {
                self.rgba[d_off..d_off + row_bytes]
                    .copy_from_slice(&src_rgba[s_off..s_off + row_bytes]);
            }
        }
    }

    pub fn finish(
        self,
        rects: HashMap<String, EntityAtlasRect>,
        dynamic_skin_slots: Vec<EntityAtlasRect>,
        dynamic_cape_slots: Vec<EntityAtlasRect>,
        dynamic_map_slots: Vec<EntityAtlasRect>,
        dynamic_banner_slots: Vec<EntityAtlasRect>,
        dynamic_armor_trim_slots: Vec<EntityAtlasRect>,
    ) -> EntityTextureAtlas {
        EntityTextureAtlas {
            width: self.width,
            height: self.height,
            rgba: self.rgba,
            rects,
            dynamic_skin_slots,
            dynamic_cape_slots,
            dynamic_map_slots,
            dynamic_banner_slots,
            dynamic_armor_trim_slots,
        }
    }
}

/// Runtime-packed 2D `Rgba8UnormSrgb` texture atlas of all `textures/entity/**` & armor PNGs
/// extracted directly from the user's local `minecraft.jar` (and active resource pack overrides).
#[derive(Clone, Debug)]
pub struct EntityTextureAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Resource key (e.g. `"entity/creeper/creeper"`, `"entity/player/wide/steve"`,
    /// `"entity/player/slim/alex"`, `"entity/chest/normal"`, `"models/armor/diamond_layer_1"`,
    /// `"entity/equipment/humanoid/diamond"`) -> pixel rect in `rgba`.
    pub rects: HashMap<String, EntityAtlasRect>,
    /// Pre-reserved 64x64 slots for zero-stutter runtime Mojang player skin uploads.
    pub dynamic_skin_slots: Vec<EntityAtlasRect>,
    /// Pre-reserved 64x32 slots for zero-stutter runtime Mojang player cape uploads.
    pub dynamic_cape_slots: Vec<EntityAtlasRect>,
    pub dynamic_map_slots: Vec<EntityAtlasRect>,
    /// Pre-reserved 64x64 slots for cached multi-layer banner & shield pattern composites (F22).
    pub dynamic_banner_slots: Vec<EntityAtlasRect>,
    /// Pre-reserved 64x32 slots for LRU-cached `armor_trim` composited armor layers (F23).
    pub dynamic_armor_trim_slots: Vec<EntityAtlasRect>,
}

impl EntityTextureAtlas {
    /// Valid 16x16 white placeholder texture for headless unit tests when no `minecraft.jar` is present.
    pub fn empty_for_tests() -> Self {
        let width = 16;
        let height = 16;
        Self {
            width,
            height,
            rgba: vec![255u8; (width * height * 4) as usize],
            rects: HashMap::new(),
            dynamic_skin_slots: Vec::new(),
            dynamic_cape_slots: Vec::new(),
            dynamic_map_slots: Vec::new(),
            dynamic_banner_slots: Vec::new(),
            dynamic_armor_trim_slots: Vec::new(),
        }
    }

    #[inline]
    pub fn rect(&self, key: &str) -> Option<EntityAtlasRect> {
        self.rects.get(key).copied()
    }

    /// Resolve an armor layer texture (26.4.1 `entity/equipment/humanoid*` or legacy `models/armor/*`).
    #[inline]
    pub fn resolve_armor_rect(
        &self,
        mat: crate::armor::ArmorMaterial,
        is_leggings: bool,
        overlay: bool,
    ) -> Option<EntityAtlasRect> {
        for key in mat.texture_keys(is_leggings, overlay) {
            if let Some(r) = self.rects.get(*key) {
                return Some(*r);
            }
        }
        None
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.rects.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// Pack decoded `(key, width, height, rgba)` entity images into a 2D atlas starting at
    /// `initial_size` (typically 2048x2048), automatically expanding up to `ENTITY_ATLAS_MAX_SIZE`
    /// (4096x4096) if high-resolution resource packs exceed the initial page.
    pub fn pack_entries(mut images: Vec<(String, u32, u32, Vec<u8>)>, initial_size: u32) -> Self {
        if images.is_empty() {
            return Self::empty_for_tests();
        }
        // Sort tallest-then-widest first for optimal Guillotine packing density
        images.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.0.cmp(&b.0))
        });

        let mut size = initial_size.clamp(16, ENTITY_ATLAS_MAX_SIZE);
        loop {
            let mut packer = EntityAtlasPacker::new(size, size);
            let mut rects = HashMap::with_capacity(images.len());
            let mut overflowed = false;
            for (key, w, h, rgba) in &images {
                if let Some(r) = packer.allocate(*w, *h) {
                    packer.blit(r, rgba);
                    rects.insert(key.clone(), r);
                } else {
                    overflowed = true;
                    break;
                }
            }
            let mut dynamic_skin_slots = Vec::new();
            let mut dynamic_cape_slots = Vec::new();
            if !overflowed && size >= 512 {
                for _ in 0..DYNAMIC_SKIN_SLOT_COUNT {
                    if let Some(r) = packer.allocate(64, 64) {
                        dynamic_skin_slots.push(r);
                    } else {
                        overflowed = true;
                        break;
                    }
                }
            }
            if !overflowed && size >= 512 {
                for _ in 0..DYNAMIC_CAPE_SLOT_COUNT {
                    if let Some(r) = packer.allocate(64, 32) {
                        dynamic_cape_slots.push(r);
                    } else {
                        overflowed = true;
                        break;
                    }
                }
            }
            let mut dynamic_map_slots = Vec::new();
            if !overflowed && size >= 512 {
                for _ in 0..DYNAMIC_MAP_SLOT_COUNT {
                    if let Some(r) = packer.allocate(128, 128) {
                        dynamic_map_slots.push(r);
                    } else {
                        overflowed = true;
                        break;
                    }
                }
            }
            let mut dynamic_banner_slots = Vec::new();
            if !overflowed && size >= 512 {
                for _ in 0..DYNAMIC_BANNER_SLOT_COUNT {
                    if let Some(r) = packer.allocate(64, 64) {
                        dynamic_banner_slots.push(r);
                    } else {
                        overflowed = true;
                        break;
                    }
                }
            }
            let mut dynamic_armor_trim_slots = Vec::new();
            if !overflowed && size >= 512 {
                for _ in 0..DYNAMIC_ARMOR_TRIM_SLOT_COUNT {
                    if let Some(r) = packer.allocate(64, 32) {
                        dynamic_armor_trim_slots.push(r);
                    } else {
                        overflowed = true;
                        break;
                    }
                }
            }
            if !overflowed || size >= ENTITY_ATLAS_MAX_SIZE {
                return packer.finish(
                    rects,
                    dynamic_skin_slots,
                    dynamic_cape_slots,
                    dynamic_map_slots,
                    dynamic_banner_slots,
                    dynamic_armor_trim_slots,
                );
            }
            size = (size * 2).min(ENTITY_ATLAS_MAX_SIZE);
        }
    }

    /// Apply higher-priority entity/armor PNG overrides resolved through a [`rc_data::resource_pack::ResourcePackStack`].
    /// Returns the number of overridden textures blitted/repacked into the atlas.
    pub fn apply_resource_pack_stack(
        &mut self,
        stack: &rc_data::resource_pack::ResourcePackStack,
        target_pack_format: u32,
        pack_archives: &HashMap<String, PathBuf>,
    ) -> usize {
        let mut overrides: HashMap<String, (u32, u32, Vec<u8>)> = HashMap::new();
        let keys: Vec<String> = self.rects.keys().cloned().collect();
        for key in keys {
            let rel_path = format!("assets/minecraft/textures/{key}.png");
            let Some(hit) = stack.resolve(target_pack_format, &rel_path) else {
                continue;
            };
            let Some(pack_path) = pack_archives.get(&hit.pack_id) else {
                continue;
            };
            let png_bytes =
                crate::atlas_packer::read_pack_asset_bytes(pack_path, &hit.resolved_path);
            if let Some((w, h, rgba)) = png_bytes.as_deref().and_then(decode_png_rgba) {
                overrides.insert(key, (w, h, rgba));
            }
        }
        if overrides.is_empty() {
            return 0;
        }
        let replaced = overrides.len();
        let mut needs_repack = false;
        let atlas_w = self.width as usize;
        for (key, (w, h, rgba)) in &overrides {
            if let Some(r) = self.rects.get(key).copied() {
                if r.px_w == *w && r.px_h == *h {
                    let row_bytes = (*w as usize) * 4;
                    for row in 0..(*h as usize) {
                        let s_off = row * row_bytes;
                        let d_off = (((r.px_y as usize) + row) * atlas_w + (r.px_x as usize)) * 4;
                        if s_off + row_bytes <= rgba.len() && d_off + row_bytes <= self.rgba.len() {
                            self.rgba[d_off..d_off + row_bytes]
                                .copy_from_slice(&rgba[s_off..s_off + row_bytes]);
                        }
                    }
                } else {
                    needs_repack = true;
                }
            } else {
                needs_repack = true;
            }
        }
        if needs_repack {
            // Re-extract untouched textures from current atlas and repack with resized overrides
            let mut all_images: Vec<(String, u32, u32, Vec<u8>)> =
                Vec::with_capacity(self.rects.len());
            for (key, r) in &self.rects {
                if let Some((w, h, rgba)) = overrides.remove(key) {
                    all_images.push((key.clone(), w, h, rgba));
                } else {
                    let row_bytes = (r.px_w as usize) * 4;
                    let mut buf = vec![0u8; row_bytes * (r.px_h as usize)];
                    for row in 0..(r.px_h as usize) {
                        let s_off = (((r.px_y as usize) + row) * atlas_w + (r.px_x as usize)) * 4;
                        let d_off = row * row_bytes;
                        if s_off + row_bytes <= self.rgba.len() {
                            buf[d_off..d_off + row_bytes]
                                .copy_from_slice(&self.rgba[s_off..s_off + row_bytes]);
                        }
                    }
                    all_images.push((key.clone(), r.px_w, r.px_h, buf));
                }
            }
            for (key, (w, h, rgba)) in overrides {
                all_images.push((key, w, h, rgba));
            }
            *self = Self::pack_entries(all_images, ENTITY_ATLAS_SIZE);
        }
        replaced
    }
}

/// Normalize a JAR/ResourcePack ZIP entry path into an [`EntityTextureAtlas`] key if it belongs to
/// `textures/entity/**` (including 26.4.1 `textures/entity/equipment/**`) or `textures/models/armor/**`.
pub fn entity_texture_key_from_zip_path(name: &str) -> Option<String> {
    if !name.ends_with(".png") {
        return None;
    }
    let rel = name.strip_prefix("assets/minecraft/textures/")?;
    if rel.starts_with("entity/")
        || rel.starts_with("models/armor/")
        || rel.starts_with("trims/")
        || rel.starts_with("painting/")
        || rel.starts_with("particle/")
        || rel.starts_with("map/")
        || rel.starts_with("misc/")
    {
        Some(rel.strip_suffix(".png")?.to_owned())
    } else {
        None
    }
}

pub(super) fn decode_png_rgba(png_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    const MAX_ENTITY_PNG_BUF_BYTES: usize = 64 * 1024 * 1024;
    let mut decoder = Decoder::new_with_limits(
        png_bytes,
        png::Limits {
            bytes: MAX_ENTITY_PNG_BUF_BYTES,
        },
    );
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let out_len = reader.output_buffer_size();
    if out_len == 0 || out_len > MAX_ENTITY_PNG_BUF_BYTES {
        return None;
    }
    let mut buf = vec![0u8; out_len];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    let px_count = (w as usize).checked_mul(h as usize)?;
    if px_count == 0 {
        return None;
    }
    let mut out = vec![0u8; px_count * 4];
    match info.color_type {
        ColorType::Rgba => {
            if bytes.len() < px_count * 4 {
                return None;
            }
            out.copy_from_slice(&bytes[..px_count * 4]);
        }
        ColorType::Rgb => {
            if bytes.len() < px_count * 3 {
                return None;
            }
            for i in 0..px_count {
                out[i * 4] = bytes[i * 3];
                out[i * 4 + 1] = bytes[i * 3 + 1];
                out[i * 4 + 2] = bytes[i * 3 + 2];
                out[i * 4 + 3] = 255;
            }
        }
        ColorType::GrayscaleAlpha => {
            if bytes.len() < px_count * 2 {
                return None;
            }
            for i in 0..px_count {
                let g = bytes[i * 2];
                let a = bytes[i * 2 + 1];
                out[i * 4] = g;
                out[i * 4 + 1] = g;
                out[i * 4 + 2] = g;
                out[i * 4 + 3] = a;
            }
        }
        ColorType::Grayscale => {
            if bytes.len() < px_count {
                return None;
            }
            for i in 0..px_count {
                let g = bytes[i];
                out[i * 4] = g;
                out[i * 4 + 1] = g;
                out[i * 4 + 2] = g;
                out[i * 4 + 3] = 255;
            }
        }
        _ => return None,
    }
    Some((w, h, out))
}

/// Raw decoded RGBA8 environment texture (`sun.png`, `moon_phases.png`, `clouds.png`, etc.).
#[derive(Clone)]
pub struct EnvTextureImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl EnvTextureImage {
    pub fn fallback(rgba: [u8; 4]) -> Self {
        Self {
            width: 1,
            height: 1,
            rgba: rgba.to_vec(),
        }
    }

    /// Minimal valid 4x2 fallback texture for `moon_phases.png` (8 cells, 4 cols x 2 rows).
    pub fn fallback_moon_phases() -> Self {
        let width = 4u32;
        let height = 2u32;
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for phase in 0u32..8u32 {
            let col = phase % 4;
            let row = phase / 4;
            let idx = ((row * width + col) * 4) as usize;
            let v = if phase == 4 { 24u8 } else { 220u8 };
            rgba[idx] = v;
            rgba[idx + 1] = v.saturating_add(8);
            rgba[idx + 2] = 255;
            rgba[idx + 3] = 255;
        }
        Self {
            width,
            height,
            rgba,
        }
    }
}

/// Vanilla environment & world-border textures loaded from `minecraft.jar` / `ResourcePackStack`.
#[derive(Clone)]
pub struct EnvironmentTextures {
    pub sun: EnvTextureImage,
    pub moon_phases: EnvTextureImage,
    pub clouds: EnvTextureImage,
    pub end_sky: EnvTextureImage,
    pub rain: EnvTextureImage,
    pub snow: EnvTextureImage,
    pub forcefield: EnvTextureImage,
    /// Optional official 256×256 `textures/colormap/grass.png` loaded from JAR / resource pack.
    pub grass_colormap: Option<EnvTextureImage>,
    /// Optional official 256×256 `textures/colormap/foliage.png` loaded from JAR / resource pack.
    pub foliage_colormap: Option<EnvTextureImage>,
    /// Optional official 256×256 `textures/colormap/dry_foliage.png` (Java 26.x+) loaded from JAR / resource pack.
    pub dry_foliage_colormap: Option<EnvTextureImage>,
}

impl EnvironmentTextures {
    pub fn fallback_for_tests() -> Self {
        Self {
            sun: EnvTextureImage::fallback([255, 248, 214, 255]),
            moon_phases: EnvTextureImage::fallback_moon_phases(),
            clouds: EnvTextureImage::fallback([255, 255, 255, 220]),
            end_sky: EnvTextureImage::fallback([24, 16, 36, 255]),
            rain: EnvTextureImage::fallback([150, 185, 255, 200]),
            snow: EnvTextureImage::fallback([245, 248, 255, 240]),
            forcefield: EnvTextureImage::fallback([64, 148, 255, 220]),
            grass_colormap: None,
            foliage_colormap: None,
            dry_foliage_colormap: None,
        }
    }

    pub fn grass_biome_colormap(&self) -> rc_data::colormap::BiomeColormap {
        Self::build_colormap(
            self.grass_colormap.as_ref(),
            rc_data::colormap::ColormapKind::Grass,
        )
    }

    pub fn foliage_biome_colormap(&self) -> rc_data::colormap::BiomeColormap {
        Self::build_colormap(
            self.foliage_colormap.as_ref(),
            rc_data::colormap::ColormapKind::Foliage,
        )
    }

    pub fn dry_foliage_biome_colormap(&self) -> rc_data::colormap::BiomeColormap {
        Self::build_colormap(
            self.dry_foliage_colormap.as_ref(),
            rc_data::colormap::ColormapKind::DryFoliage,
        )
    }

    fn build_colormap(
        img: Option<&EnvTextureImage>,
        kind: rc_data::colormap::ColormapKind,
    ) -> rc_data::colormap::BiomeColormap {
        if let Some(tex) = img {
            if tex.width == rc_data::colormap::COLORMAP_DIM as u32
                && tex.height == rc_data::colormap::COLORMAP_DIM as u32
            {
                if let Ok(cm) = rc_data::colormap::BiomeColormap::from_rgba_256(kind, &tex.rgba) {
                    return cm;
                }
            }
        }
        rc_data::colormap::BiomeColormap::analytic_fallback(kind)
    }

    pub fn load_from_zip<R: Read + std::io::Seek>(zip: &mut ZipArchive<R>) -> Self {
        let mut out = Self::fallback_for_tests();
        let mut loaded = 0usize;
        let mut read_tex = |path: &str| -> Option<EnvTextureImage> {
            let mut zf = zip.by_name(path).ok()?;
            let buf = read_zip_entry_capped(&mut zf, MAX_ENTITY_ATLAS_PNG_BYTES)?;
            let (width, height, rgba) = decode_png_rgba(&buf)?;
            Some(EnvTextureImage {
                width,
                height,
                rgba,
            })
        };
        for (path, dst) in [
            (
                "assets/minecraft/textures/environment/sun.png",
                &mut out.sun,
            ),
            (
                "assets/minecraft/textures/environment/moon_phases.png",
                &mut out.moon_phases,
            ),
            (
                "assets/minecraft/textures/environment/clouds.png",
                &mut out.clouds,
            ),
            (
                "assets/minecraft/textures/environment/end_sky.png",
                &mut out.end_sky,
            ),
            (
                "assets/minecraft/textures/environment/rain.png",
                &mut out.rain,
            ),
            (
                "assets/minecraft/textures/environment/snow.png",
                &mut out.snow,
            ),
            (
                "assets/minecraft/textures/misc/forcefield.png",
                &mut out.forcefield,
            ),
        ] {
            if let Some(tex) = read_tex(path) {
                *dst = tex;
                loaded += 1;
            }
        }
        let mut cm_loaded = 0usize;
        for (path, dst) in [
            (
                "assets/minecraft/textures/colormap/grass.png",
                &mut out.grass_colormap,
            ),
            (
                "assets/minecraft/textures/colormap/foliage.png",
                &mut out.foliage_colormap,
            ),
            (
                "assets/minecraft/textures/colormap/dry_foliage.png",
                &mut out.dry_foliage_colormap,
            ),
        ] {
            if let Some(tex) = read_tex(path) {
                *dst = Some(tex);
                cm_loaded += 1;
            }
        }
        log::info!(
            "[assets] loaded {loaded}/7 environment textures + {cm_loaded}/3 biome colormaps from JAR"
        );
        out
    }

    /// Overlay higher-priority environment PNGs from a [`rc_data::resource_pack::ResourcePackStack`].
    pub fn apply_resource_pack_stack(
        &mut self,
        stack: &rc_data::resource_pack::ResourcePackStack,
        target_pack_format: u32,
        pack_archives: &HashMap<String, PathBuf>,
    ) -> usize {
        let mut replaced = 0usize;
        for (rel_path, dst) in [
            (
                "assets/minecraft/textures/environment/sun.png",
                &mut self.sun,
            ),
            (
                "assets/minecraft/textures/environment/moon_phases.png",
                &mut self.moon_phases,
            ),
            (
                "assets/minecraft/textures/environment/clouds.png",
                &mut self.clouds,
            ),
            (
                "assets/minecraft/textures/environment/end_sky.png",
                &mut self.end_sky,
            ),
            (
                "assets/minecraft/textures/environment/rain.png",
                &mut self.rain,
            ),
            (
                "assets/minecraft/textures/environment/snow.png",
                &mut self.snow,
            ),
            (
                "assets/minecraft/textures/misc/forcefield.png",
                &mut self.forcefield,
            ),
        ] {
            let Some(hit) = stack.resolve(target_pack_format, rel_path) else {
                continue;
            };
            let Some(pack_path) = pack_archives.get(&hit.pack_id) else {
                continue;
            };
            let png_bytes =
                crate::atlas_packer::read_pack_asset_bytes(pack_path, &hit.resolved_path);
            if let Some((width, height, rgba)) = png_bytes.as_deref().and_then(decode_png_rgba) {
                *dst = EnvTextureImage {
                    width,
                    height,
                    rgba,
                };
                replaced += 1;
            }
        }
        for (rel_path, dst) in [
            (
                "assets/minecraft/textures/colormap/grass.png",
                &mut self.grass_colormap,
            ),
            (
                "assets/minecraft/textures/colormap/foliage.png",
                &mut self.foliage_colormap,
            ),
            (
                "assets/minecraft/textures/colormap/dry_foliage.png",
                &mut self.dry_foliage_colormap,
            ),
        ] {
            let Some(hit) = stack.resolve(target_pack_format, rel_path) else {
                continue;
            };
            let Some(pack_path) = pack_archives.get(&hit.pack_id) else {
                continue;
            };
            let png_bytes = if pack_path.is_dir() {
                std::fs::read(pack_path.join(&hit.resolved_path)).ok()
            } else if let Ok(f) = File::open(pack_path) {
                ZipArchive::new(f).ok().and_then(|mut z| {
                    let mut zf = z.by_name(&hit.resolved_path).ok()?;
                    let mut buf = Vec::new();
                    zf.read_to_end(&mut buf).ok()?;
                    Some(buf)
                })
            } else {
                None
            };
            if let Some((width, height, rgba)) = png_bytes.as_deref().and_then(decode_png_rgba) {
                *dst = Some(EnvTextureImage {
                    width,
                    height,
                    rgba,
                });
                replaced += 1;
            }
        }
        replaced
    }
}

/// Vanilla bitmap font sheets (`ascii.png`, `nonlatin_european.png`, `accented.png`) loaded at runtime
/// from `minecraft.jar` / `ResourcePackStack` for the 1024x1024 dynamic GPU Glyph Atlas.
#[derive(Clone, Default)]
pub struct VanillaFontSheets {
    pub ascii: Option<EnvTextureImage>,
    pub nonlatin_european: Option<EnvTextureImage>,
    pub accented: Option<EnvTextureImage>,
}

impl VanillaFontSheets {
    pub fn empty_for_tests() -> Self {
        Self::default()
    }

    pub fn load_from_zip<R: Read + std::io::Seek>(zip: &mut ZipArchive<R>) -> Self {
        let mut out = Self::default();
        let mut loaded = 0usize;
        let mut read_sheet = |paths: &[&str]| -> Option<EnvTextureImage> {
            for &path in paths {
                if let Ok(mut zf) = zip.by_name(path) {
                    if let Some(buf) = read_zip_entry_capped(&mut zf, MAX_ENTITY_ATLAS_PNG_BYTES) {
                        if let Some((width, height, rgba)) = decode_png_rgba(&buf) {
                            return Some(EnvTextureImage {
                                width,
                                height,
                                rgba,
                            });
                        }
                    }
                }
            }
            None
        };
        if let Some(img) = read_sheet(&[
            "assets/minecraft/textures/font/ascii.png",
            "assets/minecraft/font/ascii.png",
        ]) {
            out.ascii = Some(img);
            loaded += 1;
        }
        if let Some(img) = read_sheet(&[
            "assets/minecraft/textures/font/nonlatin_european.png",
            "assets/minecraft/font/nonlatin_european.png",
        ]) {
            out.nonlatin_european = Some(img);
            loaded += 1;
        }
        if let Some(img) = read_sheet(&[
            "assets/minecraft/textures/font/accented.png",
            "assets/minecraft/font/accented.png",
        ]) {
            out.accented = Some(img);
            loaded += 1;
        }
        log::info!("[assets] loaded {loaded}/3 vanilla bitmap font sheets from JAR");
        out
    }

    /// Overlay higher-priority bitmap font PNGs from a [`rc_data::resource_pack::ResourcePackStack`].
    pub fn apply_resource_pack_stack(
        &mut self,
        stack: &rc_data::resource_pack::ResourcePackStack,
        target_pack_format: u32,
        pack_archives: &HashMap<String, PathBuf>,
    ) -> usize {
        let mut replaced = 0usize;
        for (candidates, dst) in [
            (
                &[
                    "assets/minecraft/textures/font/ascii.png",
                    "assets/minecraft/font/ascii.png",
                ][..],
                &mut self.ascii,
            ),
            (
                &[
                    "assets/minecraft/textures/font/nonlatin_european.png",
                    "assets/minecraft/font/nonlatin_european.png",
                ][..],
                &mut self.nonlatin_european,
            ),
            (
                &[
                    "assets/minecraft/textures/font/accented.png",
                    "assets/minecraft/font/accented.png",
                ][..],
                &mut self.accented,
            ),
        ] {
            for &rel_path in candidates {
                let Some(hit) = stack.resolve(target_pack_format, rel_path) else {
                    continue;
                };
                let Some(pack_path) = pack_archives.get(&hit.pack_id) else {
                    continue;
                };
                let png_bytes = crate::atlas_packer::read_pack_asset_bytes(
                    pack_path,
                    &hit.resolved_path,
                );
                if let Some((width, height, rgba)) = png_bytes.as_deref().and_then(decode_png_rgba)
                {
                    *dst = Some(EnvTextureImage {
                        width,
                        height,
                        rgba,
                    });
                    replaced += 1;
                    break;
                }
            }
        }
        replaced
    }
}

/// Official Minecraft Java Edition title screen panorama cubemap loaded directly from
/// `assets/minecraft/textures/gui/title/background/panorama_0..5.png` inside `assets/minecraft.jar`.
#[derive(Clone, Debug)]
pub struct VanillaPanorama {
    pub size: u32,
    /// 6 faces in Mojang order: 0=front(+Z), 1=right(+X), 2=back(-Z), 3=left(-X), 4=top(+Y), 5=bottom(-Y).
    /// Each face is `size * size * 4` RGBA8 bytes.
    pub faces: [Vec<u8>; 6],
}

/// Load official `panorama_0..5.png` faces:
/// 1) First checks unified `assets/panorama/panorama_0..5.png` (downloaded from Mojang's official
///    26.x `assetIndex`, since 26.x client JARs only contain 1x1 placeholders).
/// 2) Falls back to `assets/minecraft/textures/gui/title/background/panorama_0..5.png` inside `minecraft.jar`
///    for older versions (rejecting 1x1 placeholder PNGs).
pub fn load_vanilla_panorama(jar_path: &Path) -> Option<VanillaPanorama> {
    let mut raw_faces: Vec<(u32, u32, Vec<u8>)> = Vec::with_capacity(6);

    // Source 1: unified `assets/panorama/panorama_0..5.png`
    if let Some(assets_dir) = jar_path.parent() {
        let pano_dir = assets_dir.join("panorama");
        let mut disk_faces = Vec::with_capacity(6);
        let mut all_ok = true;
        for i in 0..6 {
            let p = pano_dir.join(format!("panorama_{i}.png"));
            match std::fs::read(&p).ok().and_then(|b| decode_png_rgba8(&b)) {
                Some((w, h, rgba)) if w >= 16 && h >= 16 => disk_faces.push((w, h, rgba)),
                _ => {
                    all_ok = false;
                    break;
                }
            }
        }
        if all_ok && disk_faces.len() == 6 {
            raw_faces = disk_faces;
        }
    }

    // Source 2: inside `minecraft.jar` (only if real textures >= 16x16, not 1x1 placeholders)
    if raw_faces.len() != 6 {
        let file = File::open(jar_path).ok()?;
        let mut zip = ZipArchive::new(file).ok()?;
        raw_faces.clear();
        for i in 0..6 {
            let entry_name =
                format!("assets/minecraft/textures/gui/title/background/panorama_{i}.png");
            let mut zf = zip.by_name(&entry_name).ok()?;
            let png_bytes = read_zip_entry_capped(&mut zf, MAX_ENTITY_ATLAS_PNG_BYTES)?;
            let (w, h, rgba) = decode_png_rgba8(&png_bytes)?;
            if w < 16 || h < 16 {
                return None;
            }
            raw_faces.push((w, h, rgba));
        }
    }

    let target_size = raw_faces[0].0.min(raw_faces[0].1).clamp(64, 1024);
    let mut faces: [Vec<u8>; 6] = Default::default();
    for (idx, (w, h, rgba)) in raw_faces.into_iter().enumerate() {
        if w == target_size && h == target_size {
            faces[idx] = rgba;
        } else {
            faces[idx] = resize_rgba8_nearest(&rgba, w, h, target_size, target_size);
        }
    }
    Some(VanillaPanorama {
        size: target_size,
        faces,
    })
}

pub(super) fn decode_png_rgba8(png_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    const MAX_ENTITY_PNG_BUF_BYTES: usize = 64 * 1024 * 1024;
    let mut decoder = Decoder::new_with_limits(
        png_bytes,
        png::Limits {
            bytes: MAX_ENTITY_PNG_BUF_BYTES,
        },
    );
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let out_len = reader.output_buffer_size();
    if out_len == 0 || out_len > MAX_ENTITY_PNG_BUF_BYTES {
        return None;
    }
    let mut buf = vec![0u8; out_len];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let w = info.width;
    let h = info.height;
    if w == 0 || h == 0 {
        return None;
    }
    let px_count = (w as usize).checked_mul(h as usize)?;
    let mut out = vec![255u8; px_count * 4];
    match info.color_type {
        ColorType::Rgba => {
            if bytes.len() < px_count * 4 {
                return None;
            }
            out.copy_from_slice(&bytes[..px_count * 4]);
        }
        ColorType::Rgb => {
            if bytes.len() < px_count * 3 {
                return None;
            }
            for i in 0..px_count {
                out[i * 4..i * 4 + 3].copy_from_slice(&bytes[i * 3..i * 3 + 3]);
                out[i * 4 + 3] = 255;
            }
        }
        ColorType::GrayscaleAlpha => {
            if bytes.len() < px_count * 2 {
                return None;
            }
            for i in 0..px_count {
                let g = bytes[i * 2];
                out[i * 4] = g;
                out[i * 4 + 1] = g;
                out[i * 4 + 2] = g;
                out[i * 4 + 3] = bytes[i * 2 + 1];
            }
        }
        ColorType::Grayscale => {
            if bytes.len() < px_count {
                return None;
            }
            for i in 0..px_count {
                let g = bytes[i];
                out[i * 4] = g;
                out[i * 4 + 1] = g;
                out[i * 4 + 2] = g;
                out[i * 4 + 3] = 255;
            }
        }
        ColorType::Indexed => return None,
    }
    Some((w, h, out))
}

pub(super) fn resize_rgba8_nearest(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut out = vec![255u8; (dw * dh * 4) as usize];
    for y in 0..dh {
        let sy = (y * sh) / dh;
        for x in 0..dw {
            let sx = (x * sw) / dw;
            let si = ((sy * sw + sx) * 4) as usize;
            let di = ((y * dw + x) * 4) as usize;
            out[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }
    out
}

/// Target UV layout for a composited `64×64` banner/shield pattern texture in [`EntityTextureAtlas`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum BannerCompositeTarget {
    Banner,
    Shield,
}

impl BannerCompositeTarget {
    #[inline]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Banner => 0,
            Self::Shield => 1,
        }
    }
}

/// Normalize a legacy 2–3 char Minecraft banner code (`"cs"`, `"bo"`, `"cre"`) or modern
/// namespaced pattern ID (`"minecraft:stripe_center"`) to its Vanilla texture stem.
pub fn normalize_banner_pattern_name(raw: &str) -> String {
    let trimmed = raw.trim().strip_prefix("minecraft:").unwrap_or(raw.trim());
    let lower = trimmed.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "b" | "base" => "base",
        "bs" | "stripe_bottom" => "stripe_bottom",
        "ts" | "stripe_top" => "stripe_top",
        "ls" | "stripe_left" => "stripe_left",
        "rs" | "stripe_right" => "stripe_right",
        "cs" | "stripe_center" => "stripe_center",
        "ms" | "stripe_middle" => "stripe_middle",
        "drs" | "stripe_downright" => "stripe_downright",
        "dls" | "stripe_downleft" => "stripe_downleft",
        "ss" | "small_stripes" => "small_stripes",
        "cr" | "cross" => "cross",
        "sc" | "straight_cross" => "straight_cross",
        "ld" | "diagonal_left" => "diagonal_left",
        "rud" | "diagonal_up_right" => "diagonal_up_right",
        "lud" | "diagonal_up_left" => "diagonal_up_left",
        "rd" | "diagonal_right" => "diagonal_right",
        "vh" | "half_vertical" => "half_vertical",
        "vhr" | "half_vertical_right" => "half_vertical_right",
        "hh" | "half_horizontal" => "half_horizontal",
        "hhb" | "half_horizontal_bottom" => "half_horizontal_bottom",
        "bl" | "square_bottom_left" => "square_bottom_left",
        "br" | "square_bottom_right" => "square_bottom_right",
        "tl" | "square_top_left" => "square_top_left",
        "tr" | "square_top_right" => "square_top_right",
        "bt" | "triangle_bottom" => "triangle_bottom",
        "tt" | "triangle_top" => "triangle_top",
        "bts" | "triangles_bottom" => "triangles_bottom",
        "tts" | "triangles_top" => "triangles_top",
        "mc" | "circle" => "circle",
        "mr" | "rhombus" => "rhombus",
        "bo" | "border" => "border",
        "cbo" | "curly_border" => "curly_border",
        "bri" | "bricks" => "bricks",
        "gra" | "gradient" => "gradient",
        "gru" | "gradient_up" => "gradient_up",
        "cre" | "creeper" => "creeper",
        "sku" | "skull" => "skull",
        "flo" | "flower" => "flower",
        "moj" | "mojang" => "mojang",
        "glb" | "globe" => "globe",
        "pig" | "piglin" => "piglin",
        "flw" | "flow" => "flow",
        "gus" | "guster" => "guster",
        other => return other.to_owned(),
    };
    mapped.to_owned()
}

/// Deterministic 64-bit FNV-1a cache signature for a banner/shield `(base_color, patterns)` stack.
pub fn banner_pattern_signature(
    base_color_rgb: [f32; 3],
    patterns: &[rc_proto::BannerPatternLayer],
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    let q = [
        (base_color_rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (base_color_rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (base_color_rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    ];
    mix(&q);
    for layer in patterns {
        let stem = normalize_banner_pattern_name(&layer.pattern);
        mix(stem.as_bytes());
        mix(&[0x1F]);
        mix(layer.color.trim().to_ascii_lowercase().as_bytes());
        mix(&[0x1E]);
    }
    h
}

/// Atlas lookup key for a composited `64×64` banner or shield texture.
#[inline]
pub fn banner_composite_atlas_key(target: BannerCompositeTarget, signature: u64) -> String {
    match target {
        BannerCompositeTarget::Banner => format!("dynamic/banner/{signature:016x}"),
        BannerCompositeTarget::Shield => format!("dynamic/shield/{signature:016x}"),
    }
}

/// Lightweight CPU subset of `EntityTextureAtlas` holding only `entity/banner*` and `entity/shield*`
/// mask RGBA slices so multi-layer banner/shield textures can be composited on demand at runtime
/// without keeping the entire multi-megabyte entity atlas in RAM.
#[derive(Clone, Debug, Default)]
pub struct BannerPatternMaskCache {
    masks: HashMap<String, (u32, u32, Vec<u8>)>,
}

impl BannerPatternMaskCache {
    /// Extract all `entity/banner*` and `entity/shield*` textures from a packed [`EntityTextureAtlas`].
    pub fn from_entity_atlas(atlas: &EntityTextureAtlas) -> Self {
        let mut masks = HashMap::new();
        let atlas_w = atlas.width as usize;
        for (key, rect) in &atlas.rects {
            if !(key == "entity/banner_base"
                || key.starts_with("entity/banner/")
                || key == "entity/shield_base"
                || key == "entity/shield_base_nopattern"
                || key.starts_with("entity/shield/"))
            {
                continue;
            }
            let row_bytes = (rect.px_w as usize) * 4;
            let mut buf = vec![0u8; row_bytes * (rect.px_h as usize)];
            for row in 0..(rect.px_h as usize) {
                let s_off = (((rect.px_y as usize) + row) * atlas_w + (rect.px_x as usize)) * 4;
                let d_off = row * row_bytes;
                if s_off + row_bytes <= atlas.rgba.len() && d_off + row_bytes <= buf.len() {
                    buf[d_off..d_off + row_bytes]
                        .copy_from_slice(&atlas.rgba[s_off..s_off + row_bytes]);
                }
            }
            masks.insert(key.clone(), (rect.px_w, rect.px_h, buf));
        }
        Self { masks }
    }

    #[inline]
    pub fn mask_count(&self) -> usize {
        self.masks.len()
    }

    fn blend_tinted_mask_64(dst: &mut [u8], src_w: u32, src_h: u32, src: &[u8], tint: [f32; 3]) {
        if src_w == 0 || src_h == 0 || dst.len() < 64 * 64 * 4 {
            return;
        }
        for y in 0..64u32 {
            let sy = (y * src_h) / 64;
            for x in 0..64u32 {
                let sx = (x * src_w) / 64;
                let si = ((sy * src_w + sx) * 4) as usize;
                let di = ((y * 64 + x) * 4) as usize;
                if si + 4 > src.len() {
                    continue;
                }
                let sa = src[si + 3] as f32 / 255.0;
                if sa <= 0.0 {
                    continue;
                }
                let sr = (src[si] as f32 / 255.0) * tint[0];
                let sg = (src[si + 1] as f32 / 255.0) * tint[1];
                let sb = (src[si + 2] as f32 / 255.0) * tint[2];
                let da = dst[di + 3] as f32 / 255.0;
                let out_a = sa + da * (1.0 - sa);
                if out_a <= 1e-6 {
                    continue;
                }
                let dr = dst[di] as f32 / 255.0;
                let dg = dst[di + 1] as f32 / 255.0;
                let db = dst[di + 2] as f32 / 255.0;
                let or = (sr * sa + dr * da * (1.0 - sa)) / out_a;
                let og = (sg * sa + dg * da * (1.0 - sa)) / out_a;
                let ob = (sb * sa + db * da * (1.0 - sa)) / out_a;
                dst[di] = (or.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[di + 1] = (og.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[di + 2] = (ob.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[di + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }

    fn paint_procedural_pattern_64(
        dst: &mut [u8],
        target: BannerCompositeTarget,
        stem: &str,
        tint: [f32; 3],
    ) {
        // Banner cloth UV occupies front (1..21, 1..41) & back (22..42, 1..41);
        // Shield patterned front plate occupies (2..12, 2..22).
        let regions: &[(u32, u32, u32, u32)] = match target {
            BannerCompositeTarget::Banner => &[(1, 1, 20, 40), (22, 1, 20, 40)],
            BannerCompositeTarget::Shield => &[(2, 2, 10, 20)],
        };
        let r_u8 = (tint[0].clamp(0.0, 1.0) * 255.0).round() as u8;
        let g_u8 = (tint[1].clamp(0.0, 1.0) * 255.0).round() as u8;
        let b_u8 = (tint[2].clamp(0.0, 1.0) * 255.0).round() as u8;
        for &(rx, ry, rw, rh) in regions {
            for ly in 0..rh {
                let v = (ly as f32 + 0.5) / rh as f32;
                for lx in 0..rw {
                    let u = (lx as f32 + 0.5) / rw as f32;
                    let hit = match stem {
                        "base" => true,
                        "stripe_bottom" => v >= 0.72,
                        "stripe_top" => v <= 0.28,
                        "stripe_left" => u <= 0.30,
                        "stripe_right" => u >= 0.70,
                        "stripe_center" => (u - 0.5).abs() <= 0.16,
                        "stripe_middle" => (v - 0.5).abs() <= 0.12,
                        "straight_cross" => (u - 0.5).abs() <= 0.15 || (v - 0.5).abs() <= 0.11,
                        "cross" => ((u - v).abs() <= 0.14) || ((u + v - 1.0).abs() <= 0.14),
                        "stripe_downright" => (u - v).abs() <= 0.14,
                        "stripe_downleft" => (u + v - 1.0).abs() <= 0.14,
                        "border" | "curly_border" => {
                            u <= 0.14 || u >= 0.86 || v <= 0.08 || v >= 0.92
                        }
                        "half_vertical" => u <= 0.5,
                        "half_vertical_right" => u >= 0.5,
                        "half_horizontal" => v <= 0.5,
                        "half_horizontal_bottom" => v >= 0.5,
                        "circle" => {
                            let dx = (u - 0.5) * 1.0;
                            let dy = (v - 0.5) * 2.0;
                            dx * dx + dy * dy <= 0.12
                        }
                        "rhombus" => (u - 0.5).abs() * 2.0 + (v - 0.5).abs() * 2.0 <= 0.55,
                        "square_bottom_left" => u <= 0.40 && v >= 0.75,
                        "square_bottom_right" => u >= 0.60 && v >= 0.75,
                        "square_top_left" => u <= 0.40 && v <= 0.25,
                        "square_top_right" => u >= 0.60 && v <= 0.25,
                        "triangle_bottom" => v >= 0.62 && (u - 0.5).abs() <= (v - 0.62) * 1.4,
                        "triangle_top" => v <= 0.38 && (u - 0.5).abs() <= (0.38 - v) * 1.4,
                        "small_stripes" => ((u * 8.0).floor() as i32) % 2 == 0,
                        "gradient" => v <= 0.65,
                        "gradient_up" => v >= 0.35,
                        _ => (u - 0.5).abs() <= 0.24 && (v - 0.5).abs() <= 0.18,
                    };
                    if hit {
                        let di = (((ry + ly) * 64 + (rx + lx)) * 4) as usize;
                        dst[di] = r_u8;
                        dst[di + 1] = g_u8;
                        dst[di + 2] = b_u8;
                        dst[di + 3] = 255;
                    }
                }
            }
        }
    }

    /// Composite a `64×64` RGBA8 texture for either a Banner or a Shield by layering `base_color`
    /// and every entry in `patterns` in order. Returns `(signature, atlas_key, rgba_64x64)`.
    pub fn composite_rgba(
        &self,
        target: BannerCompositeTarget,
        base_color_rgb: [f32; 3],
        patterns: &[rc_proto::BannerPatternLayer],
    ) -> (u64, String, Vec<u8>) {
        let sig = banner_pattern_signature(base_color_rgb, patterns);
        let key = banner_composite_atlas_key(target, sig);
        let mut canvas = vec![0u8; 64 * 64 * 4];

        match target {
            BannerCompositeTarget::Banner => {
                if let Some((w, h, src)) = self.masks.get("entity/banner_base") {
                    Self::blend_tinted_mask_64(&mut canvas, *w, *h, src, [1.0, 1.0, 1.0]);
                }
                if let Some((w, h, src)) = self.masks.get("entity/banner/base") {
                    Self::blend_tinted_mask_64(&mut canvas, *w, *h, src, base_color_rgb);
                } else {
                    Self::paint_procedural_pattern_64(
                        &mut canvas,
                        BannerCompositeTarget::Banner,
                        "base",
                        base_color_rgb,
                    );
                }
            }
            BannerCompositeTarget::Shield => {
                if let Some((w, h, src)) = self
                    .masks
                    .get("entity/shield_base")
                    .or_else(|| self.masks.get("entity/shield_base_nopattern"))
                {
                    Self::blend_tinted_mask_64(&mut canvas, *w, *h, src, [1.0, 1.0, 1.0]);
                } else {
                    // Procedural oak & iron shield frame fallback when JAR textures are absent.
                    for y in 0..24u32 {
                        for x in 0..14u32 {
                            let is_rim = x == 0 || x == 13 || y == 0 || y == 23;
                            let di = ((y * 64 + x) * 4) as usize;
                            let col = if is_rim {
                                [178u8, 184, 190]
                            } else {
                                [150, 114, 70]
                            };
                            canvas[di..di + 3].copy_from_slice(&col);
                            canvas[di + 3] = 255;
                        }
                    }
                }
                if let Some((w, h, src)) = self.masks.get("entity/shield/base") {
                    Self::blend_tinted_mask_64(&mut canvas, *w, *h, src, base_color_rgb);
                } else {
                    Self::paint_procedural_pattern_64(
                        &mut canvas,
                        BannerCompositeTarget::Shield,
                        "base",
                        base_color_rgb,
                    );
                }
            }
        }

        for layer in patterns {
            let stem = normalize_banner_pattern_name(&layer.pattern);
            let tint = crate::sign_ink_rgb(&layer.color);
            let primary_key = match target {
                BannerCompositeTarget::Banner => format!("entity/banner/{stem}"),
                BannerCompositeTarget::Shield => format!("entity/shield/{stem}"),
            };
            let fallback_key = format!("entity/banner/{stem}");
            if let Some((w, h, src)) = self
                .masks
                .get(&primary_key)
                .or_else(|| self.masks.get(&fallback_key))
            {
                Self::blend_tinted_mask_64(&mut canvas, *w, *h, src, tint);
            } else {
                if !self.masks.is_empty() {
                    log::warn!(
                        "[entity_atlas] banner pattern mask '{primary_key}' missing in atlas; using procedural fallback"
                    );
                }
                Self::paint_procedural_pattern_64(&mut canvas, target, &stem, tint);
            }
        }

        (sig, key, canvas)
    }
}

impl EntityTextureAtlas {
    /// Composite and cache a multi-layer banner or shield texture directly into one of this
    /// atlas's reserved `64×64` `dynamic_banner_slots` (idempotent on cache hit).
    pub fn cache_banner_composite(
        &mut self,
        target: BannerCompositeTarget,
        base_color_rgb: [f32; 3],
        patterns: &[rc_proto::BannerPatternLayer],
    ) -> Option<(String, EntityAtlasRect)> {
        let sig = banner_pattern_signature(base_color_rgb, patterns);
        let key = banner_composite_atlas_key(target, sig);
        if let Some(existing) = self.rects.get(&key).copied() {
            return Some((key, existing));
        }
        if self.dynamic_banner_slots.is_empty() {
            log::warn!(
                "[entity_atlas] cannot cache banner composite '{key}': no dynamic_banner_slots reserved"
            );
            return None;
        }
        let masks = BannerPatternMaskCache::from_entity_atlas(self);
        let (_, _, rgba) = masks.composite_rgba(target, base_color_rgb, patterns);
        let used_count = self
            .rects
            .keys()
            .filter(|k| k.starts_with("dynamic/banner/") || k.starts_with("dynamic/shield/"))
            .count();
        let slot_idx = used_count % self.dynamic_banner_slots.len();
        let rect = self.dynamic_banner_slots[slot_idx];
        let row_bytes = 64 * 4;
        let atlas_w = self.width as usize;
        for row in 0..64usize {
            let s_off = row * row_bytes;
            let d_off = (((rect.px_y as usize) + row) * atlas_w + (rect.px_x as usize)) * 4;
            if s_off + row_bytes <= rgba.len() && d_off + row_bytes <= self.rgba.len() {
                self.rgba[d_off..d_off + row_bytes]
                    .copy_from_slice(&rgba[s_off..s_off + row_bytes]);
            }
        }
        self.rects.insert(key.clone(), rect);
        Some((key, rect))
    }
}

#[cfg(test)]
mod banner_composite_tests {
    use super::*;

    #[test]
    fn banner_and_shield_multi_layer_composite_caches_in_entity_atlas() {
        let base_white = vec![255u8; 64 * 64 * 4];
        let mut atlas = EntityTextureAtlas::pack_entries(
            vec![
                ("entity/banner_base".to_owned(), 64, 64, base_white.clone()),
                ("entity/shield_base".to_owned(), 64, 64, base_white),
            ],
            512,
        );
        assert_eq!(atlas.dynamic_banner_slots.len(), DYNAMIC_BANNER_SLOT_COUNT);

        let patterns = vec![
            rc_proto::BannerPatternLayer {
                pattern: "minecraft:stripe_center".to_owned(),
                color: "yellow".to_owned(),
            },
            rc_proto::BannerPatternLayer {
                pattern: "bo".to_owned(),
                color: "blue".to_owned(),
            },
        ];
        let base_red = [0.86, 0.22, 0.20];
        let (banner_key, banner_rect) = atlas
            .cache_banner_composite(BannerCompositeTarget::Banner, base_red, &patterns)
            .expect("banner composite cached");
        let (banner_key_2, banner_rect_2) = atlas
            .cache_banner_composite(BannerCompositeTarget::Banner, base_red, &patterns)
            .expect("banner composite cache hit");
        assert_eq!(banner_key, banner_key_2);
        assert_eq!(banner_rect, banner_rect_2);

        let (shield_key, shield_rect) = atlas
            .cache_banner_composite(BannerCompositeTarget::Shield, base_red, &patterns)
            .expect("shield composite cached");
        assert_ne!(banner_key, shield_key);
        assert_ne!(banner_rect, shield_rect);
        assert!(atlas.rect(&banner_key).is_some());
        assert!(atlas.rect(&shield_key).is_some());
    }
}

/// F23 (v103): Bounded LRU slot allocator for composited `64×32` `armor_trim` layers inside [`EntityTextureAtlas`].
#[derive(Clone, Debug, Default)]
pub struct ArmorTrimLruCache {
    slots: Vec<EntityAtlasRect>,
    owners: Vec<Option<(crate::armor::TrimmedArmorKey, u64)>>,
    clock: u64,
}

impl ArmorTrimLruCache {
    pub fn new(slots: Vec<EntityAtlasRect>) -> Self {
        let len = slots.len();
        Self {
            slots,
            owners: vec![None; len],
            clock: 0,
        }
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.owners.iter().filter(|o| o.is_some()).count()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn contains(&self, key: crate::armor::TrimmedArmorKey) -> bool {
        self.owners
            .iter()
            .any(|o| matches!(o, Some((k, _)) if *k == key))
    }

    /// Look up or allocate a `64×32` slot for `key`.
    /// Returns `Some((rect, evicted_atlas_key, was_cache_hit))`.
    pub fn allocate(
        &mut self,
        key: crate::armor::TrimmedArmorKey,
    ) -> Option<(EntityAtlasRect, Option<String>, bool)> {
        if self.slots.is_empty() {
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        let tick = self.clock;
        if let Some(idx) = self
            .owners
            .iter()
            .position(|o| matches!(o, Some((k, _)) if *k == key))
        {
            self.owners[idx] = Some((key, tick));
            return Some((self.slots[idx], None, true));
        }
        if let Some(idx) = self.owners.iter().position(|o| o.is_none()) {
            self.owners[idx] = Some((key, tick));
            return Some((self.slots[idx], None, false));
        }
        let mut lru_idx = 0usize;
        let mut lru_tick = u64::MAX;
        for (i, owner) in self.owners.iter().enumerate() {
            if let Some((_, t)) = owner {
                if *t < lru_tick {
                    lru_tick = *t;
                    lru_idx = i;
                }
            }
        }
        let evicted = self.owners[lru_idx].map(|(k, _)| k.atlas_key());
        self.owners[lru_idx] = Some((key, tick));
        Some((self.slots[lru_idx], evicted, false))
    }
}

impl EntityTextureAtlas {
    /// Extract an 8-shade RGBA palette from a `trims/color_palettes/*.png` rect in this atlas.
    fn extract_trim_palette_8(&self, key: &str) -> Option<[[u8; 4]; 8]> {
        let rect = self.rects.get(key).copied()?;
        if rect.px_w == 0 || rect.px_h == 0 {
            return None;
        }
        let atlas_w = self.width as usize;
        let mut pal = [[0u8; 4]; 8];
        for (i, slot) in pal.iter_mut().enumerate() {
            let lx = ((i as u32) * rect.px_w) / 8;
            let px = (rect.px_x + lx.min(rect.px_w - 1)) as usize;
            let py = rect.px_y as usize;
            let off = (py * atlas_w + px) * 4;
            if off + 4 > self.rgba.len() {
                return None;
            }
            slot.copy_from_slice(&self.rgba[off..off + 4]);
        }
        Some(pal)
    }

    /// Extract a tightly packed RGBA8 sub-image from `rect` inside this atlas.
    fn extract_rect_rgba(&self, rect: EntityAtlasRect) -> Vec<u8> {
        let row_bytes = (rect.px_w as usize) * 4;
        let atlas_w = self.width as usize;
        let mut out = vec![0u8; row_bytes * (rect.px_h as usize)];
        for row in 0..(rect.px_h as usize) {
            let s_off = (((rect.px_y as usize) + row) * atlas_w + (rect.px_x as usize)) * 4;
            let d_off = row * row_bytes;
            if s_off + row_bytes <= self.rgba.len() && d_off + row_bytes <= out.len() {
                out[d_off..d_off + row_bytes].copy_from_slice(&self.rgba[s_off..s_off + row_bytes]);
            }
        }
        out
    }

    /// F23 (v103): Composite a `64×32` RGBA8 trimmed armor texture by overlaying a palette-remapped
    /// `armor_trim` pattern mask onto the base armor material layer.
    pub fn composite_trimmed_armor_rgba(
        &self,
        key: crate::armor::TrimmedArmorKey,
    ) -> (u32, u32, Vec<u8>) {
        const W: u32 = 64;
        const H: u32 = 32;
        let mut canvas = vec![0u8; (W * H * 4) as usize];

        // 1) Base armor layer (64x32)
        if let Some(base_rect) = self.resolve_armor_rect(key.armor_material, key.is_leggings, false)
        {
            let base_rgba = self.extract_rect_rgba(base_rect);
            let scaled = if base_rect.px_w == W && base_rect.px_h == H {
                base_rgba
            } else {
                resize_rgba8_nearest(&base_rgba, base_rect.px_w, base_rect.px_h, W, H)
            };
            canvas.copy_from_slice(&scaled);
        } else {
            if !self.rects.is_empty() {
                log::warn!(
                    "[entity_atlas] base armor texture missing for '{}' (leggings={}); using fallback tint",
                    key.armor_material.id(),
                    key.is_leggings
                );
            }
            let rgb = key.armor_material.fallback_rgb();
            let px = [
                (rgb[0] * 255.0).clamp(0.0, 255.0).round() as u8,
                (rgb[1] * 255.0).clamp(0.0, 255.0).round() as u8,
                (rgb[2] * 255.0).clamp(0.0, 255.0).round() as u8,
                255,
            ];
            for chunk in canvas.chunks_exact_mut(4) {
                chunk.copy_from_slice(&px);
            }
        }

        // 2) Reference key palette + material shade palette
        let key_palette = self
            .extract_trim_palette_8("trims/color_palettes/trim_palette")
            .unwrap_or(crate::armor::VANILLA_TRIM_KEY_PALETTE);
        let darker = key.trim.material.uses_darker_palette(key.armor_material);
        let mat_palette_key = key.trim.material.palette_key(key.armor_material);
        let mat_palette = self
            .extract_trim_palette_8(&mat_palette_key)
            .unwrap_or_else(|| {
                if !self.rects.is_empty() {
                    log::warn!(
                        "[entity_atlas] trim palette '{mat_palette_key}' missing; using built-in 8-shade fallback"
                    );
                }
                key.trim.material.fallback_palette_rgba(darker)
            });

        // 3) Trim template mask overlay (paletted pixel remap + alpha-over)
        let mask_candidates = key.trim.pattern.texture_keys(key.is_leggings);
        let mask_rect = mask_candidates
            .iter()
            .find_map(|k| self.rects.get(k).copied());
        if let Some(mrect) = mask_rect {
            let mask_rgba = self.extract_rect_rgba(mrect);
            let scaled_mask = if mrect.px_w == W && mrect.px_h == H {
                mask_rgba
            } else {
                resize_rgba8_nearest(&mask_rgba, mrect.px_w, mrect.px_h, W, H)
            };
            for i in 0..((W * H) as usize) {
                let off = i * 4;
                let src_px = [
                    scaled_mask[off],
                    scaled_mask[off + 1],
                    scaled_mask[off + 2],
                    scaled_mask[off + 3],
                ];
                if src_px[3] == 0 {
                    continue;
                }
                let remapped =
                    crate::armor::remap_trim_pixel_with_palette(src_px, &key_palette, &mat_palette);
                let sa = remapped[3] as f32 / 255.0;
                let da = canvas[off + 3] as f32 / 255.0;
                let out_a = sa + da * (1.0 - sa);
                if out_a <= 1e-6 {
                    continue;
                }
                for c in 0..3 {
                    let s = remapped[c] as f32 / 255.0;
                    let d = canvas[off + c] as f32 / 255.0;
                    let blended = (s * sa + d * da * (1.0 - sa)) / out_a;
                    canvas[off + c] = (blended.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                canvas[off + 3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        } else {
            if !self.rects.is_empty() {
                log::warn!(
                    "[entity_atlas] trim pattern mask '{}' missing; using procedural trim band fallback",
                    mask_candidates[0]
                );
            }
            // Procedural trim band across chest/helmet/leggings UV rows using highlight & midtone shades
            let hi = mat_palette[1];
            let mid = mat_palette[4];
            for y in [4u32, 12, 20, 28] {
                for x in 0..W {
                    let off = ((y * W + x) * 4) as usize;
                    let px = if (x + y) % 2 == 0 { hi } else { mid };
                    canvas[off..off + 4].copy_from_slice(&px);
                }
            }
        }

        (W, H, canvas)
    }

    /// F23 (v103): Return a cached `64×32` trimmed armor layer from `dynamic_armor_trim_slots`,
    /// or composite, blit, and insert it into the atlas via `ArmorTrimLruCache` on miss.
    pub fn get_or_composite_trimmed_armor(
        &mut self,
        cache: &mut ArmorTrimLruCache,
        key: crate::armor::TrimmedArmorKey,
    ) -> Option<(String, EntityAtlasRect)> {
        let atlas_key = key.atlas_key();
        let (rect, evicted_key, was_hit) = cache.allocate(key)?;
        if was_hit && self.rects.contains_key(&atlas_key) {
            return Some((atlas_key, rect));
        }
        if let Some(old) = evicted_key {
            self.rects.remove(&old);
        }
        let (_, _, rgba) = self.composite_trimmed_armor_rgba(key);
        let row_bytes = 64 * 4;
        let atlas_w = self.width as usize;
        for row in 0..32usize {
            let s_off = row * row_bytes;
            let d_off = (((rect.px_y as usize) + row) * atlas_w + (rect.px_x as usize)) * 4;
            if s_off + row_bytes <= rgba.len() && d_off + row_bytes <= self.rgba.len() {
                self.rgba[d_off..d_off + row_bytes]
                    .copy_from_slice(&rgba[s_off..s_off + row_bytes]);
            }
        }
        self.rects.insert(atlas_key.clone(), rect);
        Some((atlas_key, rect))
    }
}

#[cfg(test)]
mod armor_trim_atlas_tests {
    use super::*;
    use crate::armor::{
        ArmorMaterial, ArmorTrimMaterial, ArmorTrimPattern, ArmorTrimSpec, TrimmedArmorKey,
    };

    #[test]
    fn armor_trim_overlays_palette_and_evicts_lru_slots() {
        let base_diamond = [80u8, 220, 215, 255].repeat(64 * 32);
        let mut trim_mask = vec![0u8; 64 * 32 * 4];
        // Put a bright key-palette pixel at (4, 4)
        trim_mask[(4 * 64 + 4) * 4..(4 * 64 + 4) * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
        let mut gold_palette = vec![0u8; 8 * 4];
        gold_palette[0..4].copy_from_slice(&[250, 214, 74, 255]);
        for i in 1..8 {
            gold_palette[i * 4..i * 4 + 4].copy_from_slice(&[180, 140, 40, 255]);
        }

        let mut atlas = EntityTextureAtlas::pack_entries(
            vec![
                (
                    "entity/equipment/humanoid/diamond".to_owned(),
                    64,
                    32,
                    base_diamond,
                ),
                (
                    "trims/entity/humanoid/silence".to_owned(),
                    64,
                    32,
                    trim_mask,
                ),
                ("trims/color_palettes/gold".to_owned(), 8, 1, gold_palette),
            ],
            512,
        );
        assert_eq!(
            atlas.dynamic_armor_trim_slots.len(),
            DYNAMIC_ARMOR_TRIM_SLOT_COUNT
        );
        // Use a tiny 2-slot LRU cache to verify hit + LRU eviction deterministically.
        let mut lru = ArmorTrimLruCache::new(atlas.dynamic_armor_trim_slots[..2].to_vec());

        let k1 = TrimmedArmorKey::new(
            ArmorMaterial::Diamond,
            false,
            ArmorTrimSpec::new(ArmorTrimPattern::Silence, ArmorTrimMaterial::Gold),
        );
        let k2 = TrimmedArmorKey::new(
            ArmorMaterial::Diamond,
            false,
            ArmorTrimSpec::new(ArmorTrimPattern::Coast, ArmorTrimMaterial::Redstone),
        );
        let k3 = TrimmedArmorKey::new(
            ArmorMaterial::Netherite,
            true,
            ArmorTrimSpec::new(ArmorTrimPattern::Ward, ArmorTrimMaterial::Amethyst),
        );

        let (ak1, r1) = atlas
            .get_or_composite_trimmed_armor(&mut lru, k1)
            .expect("k1 cached");
        // Verify pixel (4, 4) inside r1 was remapped to gold palette[0] = (250, 214, 74, 255)
        let off = (((r1.px_y + 4) * atlas.width + (r1.px_x + 4)) * 4) as usize;
        assert_eq!(&atlas.rgba[off..off + 4], &[250, 214, 74, 255]);

        let (_, r2) = atlas
            .get_or_composite_trimmed_armor(&mut lru, k2)
            .expect("k2 cached");
        assert_ne!(r1, r2);
        // Touch k1 again so k2 becomes least-recently-used
        let (_, r1_hit) = atlas
            .get_or_composite_trimmed_armor(&mut lru, k1)
            .expect("k1 hit");
        assert_eq!(r1, r1_hit);

        // Inserting k3 must evict k2 (not k1)
        let (ak3, r3) = atlas
            .get_or_composite_trimmed_armor(&mut lru, k3)
            .expect("k3 cached");
        assert_eq!(r3, r2);
        assert!(atlas.rect(&ak1).is_some());
        assert!(atlas.rect(&ak3).is_some());
        assert!(atlas.rect(&k2.atlas_key()).is_none());
    }
}
