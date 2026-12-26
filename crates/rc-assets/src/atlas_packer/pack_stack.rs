//! Resource pack scanning, zip validation, and priority stack application.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use super::frame_decode::decode_all_16x16_frames;
use crate::entity_atlas::decode_png_rgba;
use crate::gui_icons::GuiBlockIconAtlas;
use crate::{ATLAS_COLS, TILE_SIZE, TiledGuiSprite, VanillaAtlas};

/// Official Minecraft Java Edition 26.4.1 resource pack format version.
pub const VANILLA_26_4_1_PACK_FORMAT: u32 = 55;

/// Metadata & thumbnail scanned from a `.zip` or folder inside `resourcepacks/`.
#[derive(Clone, Debug)]
pub struct ScannedResourcePack {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub description: String,
    pub pack_format: u32,
    pub compatible: bool,
    pub has_pack_png: bool,
    pub icon_rgba: Option<(u32, u32, Vec<u8>)>,
}

/// Maximum single resource-pack entry size accepted (32 MiB) to defend against zip-bomb OOM.
pub const MAX_PACK_ASSET_BYTES: usize = 32 * 1024 * 1024;

/// Reject absolute paths, Windows drive prefixes, or `..` traversal segments in resource-pack lookups.
fn is_safe_rel_pack_path(rel_path: &str) -> bool {
    if rel_path.is_empty() || rel_path.starts_with('/') || rel_path.starts_with('\\') {
        return false;
    }
    let p = Path::new(rel_path);
    if p.is_absolute() {
        return false;
    }
    for comp in p.components() {
        match comp {
            std::path::Component::Normal(s) => {
                if s.to_string_lossy().contains(':') {
                    return false;
                }
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => return false,
        }
    }
    true
}

/// Read a single relative asset path from either an extracted directory pack or a `.zip`/`.jar` archive,
/// enforcing path-traversal hygiene and a strict upper byte bound against zip-bomb OOM.
pub fn read_pack_asset_bytes(pack_path: &Path, rel_path: &str) -> Option<Vec<u8>> {
    if !is_safe_rel_pack_path(rel_path) {
        return None;
    }
    if pack_path.is_dir() {
        let full = pack_path.join(rel_path);
        if std::fs::metadata(&full).ok()?.len() > MAX_PACK_ASSET_BYTES as u64 {
            return None;
        }
        std::fs::read(full).ok()
    } else if let Ok(f) = File::open(pack_path) {
        ZipArchive::new(f).ok().and_then(|mut z| {
            let zf = z.by_name(rel_path).ok()?;
            let mut buf = Vec::new();
            zf.take((MAX_PACK_ASSET_BYTES + 1) as u64)
                .read_to_end(&mut buf)
                .ok()?;
            if buf.len() > MAX_PACK_ASSET_BYTES {
                return None;
            }
            Some(buf)
        })
    } else {
        None
    }
}

fn collect_pack_file_set(pack_path: &Path) -> std::collections::BTreeSet<String> {
    let mut set = std::collections::BTreeSet::new();
    if pack_path.is_dir() {
        fn walk(root: &Path, cur: &Path, depth: u8, out: &mut std::collections::BTreeSet<String>) {
            if depth > 16 {
                return;
            }
            let Ok(rd) = std::fs::read_dir(cur) else {
                return;
            };
            for entry in rd.flatten() {
                if entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(false) {
                    continue;
                }
                let p = entry.path();
                if p.is_dir() {
                    walk(root, &p, depth + 1, out);
                } else if let Ok(rel) = p.strip_prefix(root) {
                    let norm = rel.to_string_lossy().replace('\\', "/");
                    out.insert(norm);
                }
            }
        }
        walk(pack_path, pack_path, 0, &mut set);
    } else if let Ok(f) = File::open(pack_path) {
        if let Ok(mut z) = ZipArchive::new(f) {
            for i in 0..z.len() {
                if let Ok(entry) = z.by_index(i) {
                    let name = entry.name().replace('\\', "/");
                    if !name.ends_with('/') {
                        set.insert(name);
                    }
                }
            }
        }
    }
    set
}

fn parse_pack_mcmeta_from_path(pack_path: &Path) -> rc_data::resource_pack::PackMcmeta {
    if let Some(bytes) = read_pack_asset_bytes(pack_path, "pack.mcmeta") {
        if let Ok(txt) = String::from_utf8(bytes) {
            if let Ok(meta) = rc_data::resource_pack::parse_pack_mcmeta(&txt) {
                return meta;
            }
        }
    }
    rc_data::resource_pack::PackMcmeta {
        pack_format: VANILLA_26_4_1_PACK_FORMAT,
        supported_formats: rc_data::resource_pack::FormatRange::single(VANILLA_26_4_1_PACK_FORMAT),
        description: String::new(),
        overlays: Vec::new(),
        filter_blocks: Vec::new(),
    }
}

/// Scan `resourcepacks/` for `.zip` archives and directories containing `pack.mcmeta`.
pub fn scan_resource_packs_dir(dir: &Path) -> Vec<ScannedResourcePack> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let is_zip = p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("zip"))
                .unwrap_or(false);
        let is_dir_pack = p.is_dir() && p.join("pack.mcmeta").is_file();
        if !is_zip && !is_dir_pack {
            continue;
        }
        let meta = parse_pack_mcmeta_from_path(&p);
        let title = fname.strip_suffix(".zip").unwrap_or(fname).to_owned();
        let desc = if meta.description.trim().is_empty() {
            "自定义资源包".to_owned()
        } else {
            meta.description.clone()
        };
        let icon_rgba = read_pack_asset_bytes(&p, "pack.png")
            .as_deref()
            .and_then(decode_png_rgba);
        let compatible = meta.is_compatible(VANILLA_26_4_1_PACK_FORMAT);
        out.push(ScannedResourcePack {
            id: fname.to_owned(),
            path: p,
            title,
            description: desc,
            pack_format: meta.pack_format,
            compatible,
            has_pack_png: icon_rgba.is_some(),
            icon_rgba,
        });
    }
    out.sort_by_key(|a| a.id.to_lowercase());
    out
}

/// Build a unified [`rc_data::resource_pack::ResourcePackStack`] ordered
/// `Server Pack -> User Enabled Packs (top-to-bottom) -> Vanilla 26.4.1 minecraft.jar`.
/// N28 (v197): Verify a server resource pack archive exists, is <= 250 MB, and has a valid ZIP header.
pub fn validate_server_pack_zip(path: &Path) -> bool {
    const MAX_PACK_BYTES: u64 = 250 * 1024 * 1024;
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if meta.len() == 0 || meta.len() > MAX_PACK_BYTES {
        return false;
    }
    let Ok(f) = std::fs::File::open(path) else {
        return false;
    };
    zip::ZipArchive::new(f).is_ok()
}

pub fn build_resource_pack_stack(
    server_pack: Option<&Path>,
    user_packs: &[PathBuf],
    vanilla_jar: Option<&Path>,
) -> (
    rc_data::resource_pack::ResourcePackStack,
    HashMap<String, PathBuf>,
) {
    use rc_data::resource_pack::{PackTier, ResourcePackEntry, ResourcePackStack};
    let mut stack = ResourcePackStack::new();
    let mut paths: HashMap<String, PathBuf> = HashMap::new();

    if let Some(sp) = server_pack {
        if sp.exists() {
            let id = "server_pack".to_owned();
            stack.push_pack(ResourcePackEntry {
                id: id.clone(),
                tier: PackTier::Server,
                meta: parse_pack_mcmeta_from_path(sp),
                files: collect_pack_file_set(sp),
            });
            paths.insert(id, sp.to_path_buf());
        }
    }
    for (idx, up) in user_packs.iter().enumerate() {
        if !up.exists() {
            continue;
        }
        let id = format!(
            "user_{idx}_{}",
            up.file_name().and_then(|s| s.to_str()).unwrap_or("pack")
        );
        stack.push_pack(ResourcePackEntry {
            id: id.clone(),
            tier: PackTier::User,
            meta: parse_pack_mcmeta_from_path(up),
            files: collect_pack_file_set(up),
        });
        paths.insert(id, up.clone());
    }
    if let Some(vj) = vanilla_jar {
        if vj.exists() {
            let id = "vanilla".to_owned();
            stack.push_pack(ResourcePackEntry {
                id: id.clone(),
                tier: PackTier::Vanilla,
                meta: parse_pack_mcmeta_from_path(vj),
                files: collect_pack_file_set(vj),
            });
            paths.insert(id, vj.to_path_buf());
        }
    }
    (stack, paths)
}

impl VanillaAtlas {
    /// Apply higher-priority resource pack overrides (`Server > User > Vanilla`) including
    /// `26.4.1` `overlays.entries` subdirectories and `filter.block` rules across block/item
    /// textures, blockstates, models, entity atlas, environment, bitmap fonts, lang JSON, and sounds.json.
    pub fn apply_resource_pack_stack(
        &mut self,
        stack: &rc_data::resource_pack::ResourcePackStack,
        target_pack_format: u32,
        pack_archives: &HashMap<String, PathBuf>,
    ) -> usize {
        use rc_data::resource_pack::PackTier;
        let mut overridden = 0usize;
        let atlas_w = self.width as usize;

        // 1. Block & Item 16x16 texture overrides
        let tile_keys: Vec<(String, u32)> = self
            .tile_index
            .iter()
            .filter(|(k, _)| k.starts_with("block/") || k.starts_with("item/"))
            .map(|(k, &v)| (k.clone(), v))
            .collect();
        for (key, tile_idx) in tile_keys {
            let rel = format!("assets/minecraft/textures/{key}.png");
            if let Some(hit) = stack.resolve(target_pack_format, &rel) {
                if hit.tier != PackTier::Vanilla {
                    if let Some(pack_path) = pack_archives.get(&hit.pack_id) {
                        if let Some(bytes) = read_pack_asset_bytes(pack_path, &hit.resolved_path) {
                            let is_double_flow = key.ends_with("water_flow")
                                || key.ends_with("lava_flow");
                            if let Some(frames) = decode_all_16x16_frames(&bytes, is_double_flow) {
                                if let Some(first) = frames.first() {
                                    Self::blit_tile16(&mut self.rgba, atlas_w, tile_idx, first);
                                    // Refresh smart default PBR maps from the overridden albedo
                                    let (norm16, spec16) =
                                        rc_data::pbr::synthesize_tile_pbr_maps(&key, first);
                                    Self::blit_tile16(
                                        &mut self.normal_rgba,
                                        atlas_w,
                                        tile_idx,
                                        &norm16,
                                    );
                                    Self::blit_tile16(
                                        &mut self.specular_rgba,
                                        atlas_w,
                                        tile_idx,
                                        &spec16,
                                    );
                                    // Remove stale vanilla animated strip & re-register if overridden texture is animated
                                    self.animated_tiles.retain(|a| a.tile_index != tile_idx);
                                    if frames.len() > 1 {
                                        let mcmeta_rel = format!("{rel}.mcmeta");
                                        let (frametime_ticks, interpolate, frame_sequence) = stack
                                            .resolve(target_pack_format, &mcmeta_rel)
                                            .and_then(|mh| {
                                                pack_archives
                                                    .get(&mh.pack_id)
                                                    .and_then(|pp| {
                                                        read_pack_asset_bytes(pp, &mh.resolved_path)
                                                    })
                                                    .and_then(|b| String::from_utf8(b).ok())
                                            })
                                            .map(|s| crate::parse_mcmeta_animation_full(&s))
                                            .unwrap_or((1, false, Vec::new()));
                                        self.animated_tiles.push(crate::AnimatedTileStrip {
                                            tile_index: tile_idx,
                                            kind: crate::AnimatedTileKind::from_asset_path(&rel),
                                            frames,
                                            frametime_ticks,
                                            interpolate,
                                            frame_sequence,
                                        });
                                    }
                                    overridden += 1;
                                }
                            }
                        }
                    }
                }
            }
            // W71: Load authentic LabPBR 1.3 `*_n.png` (normal/AO/height) if supplied by resource pack
            let rel_n = format!("assets/minecraft/textures/{key}_n.png");
            if let Some(hit) = stack.resolve(target_pack_format, &rel_n) {
                if hit.tier != PackTier::Vanilla {
                    if let Some(pack_path) = pack_archives.get(&hit.pack_id) {
                        if let Some(bytes) = read_pack_asset_bytes(pack_path, &hit.resolved_path) {
                            if let Some(frames) = decode_all_16x16_frames(&bytes, false) {
                                if let Some(first) = frames.first() {
                                    Self::blit_tile16(
                                        &mut self.normal_rgba,
                                        atlas_w,
                                        tile_idx,
                                        first,
                                    );
                                    overridden += 1;
                                }
                            }
                        }
                    }
                }
            }
            // W71: Load authentic LabPBR 1.3 `*_s.png` (smoothness/F0/metal/porosity/SSS/emissive)
            let rel_s = format!("assets/minecraft/textures/{key}_s.png");
            if let Some(hit) = stack.resolve(target_pack_format, &rel_s) {
                if hit.tier != PackTier::Vanilla {
                    if let Some(pack_path) = pack_archives.get(&hit.pack_id) {
                        if let Some(bytes) = read_pack_asset_bytes(pack_path, &hit.resolved_path) {
                            if let Some(frames) = decode_all_16x16_frames(&bytes, false) {
                                if let Some(first) = frames.first() {
                                    Self::blit_tile16(
                                        &mut self.specular_rgba,
                                        atlas_w,
                                        tile_idx,
                                        first,
                                    );
                                    overridden += 1;
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Blockstate & Block Model JSON overrides
        let bs_keys: Vec<String> = self.blockstate_defs.keys().cloned().collect();
        for stem in bs_keys {
            let rel = format!("assets/minecraft/blockstates/{stem}.json");
            let Some(hit) = stack.resolve(target_pack_format, &rel) else {
                continue;
            };
            if hit.tier == PackTier::Vanilla {
                continue;
            }
            if let Some(pack_path) = pack_archives.get(&hit.pack_id) {
                if let Some(bytes) = read_pack_asset_bytes(pack_path, &hit.resolved_path) {
                    if let Ok(txt) = String::from_utf8(bytes) {
                        if let Ok(def) = rc_mesh::blockstate::parse_blockstate_json(&txt) {
                            self.blockstate_defs.insert(stem, def);
                            overridden += 1;
                        }
                    }
                }
            }
        }
        let bm_keys: Vec<String> = self.raw_block_models.keys().cloned().collect();
        for stem in bm_keys {
            let rel = format!("assets/minecraft/models/block/{stem}.json");
            let Some(hit) = stack.resolve(target_pack_format, &rel) else {
                continue;
            };
            if hit.tier == PackTier::Vanilla {
                continue;
            }
            if let Some(pack_path) = pack_archives.get(&hit.pack_id) {
                if let Some(bytes) = read_pack_asset_bytes(pack_path, &hit.resolved_path) {
                    if let Ok(txt) = String::from_utf8(bytes) {
                        if let Some(raw) = rc_mesh::block_model::parse_raw_block_model_json(&txt) {
                            self.raw_block_models.insert(stem, raw);
                            overridden += 1;
                        }
                    }
                }
            }
        }

        // 3. Language JSON & sounds.json overrides
        for lang in &["en_us", "zh_cn"] {
            let rel = format!("assets/minecraft/lang/{lang}.json");
            if let Some(hit) = stack.resolve(target_pack_format, &rel) {
                if hit.tier != PackTier::Vanilla {
                    if let Some(pack_path) = pack_archives.get(&hit.pack_id) {
                        if let Some(bytes) = read_pack_asset_bytes(pack_path, &hit.resolved_path) {
                            if let Ok(txt) = String::from_utf8(bytes) {
                                let mut map = HashMap::new();
                                for line in txt.lines() {
                                    let t = line.trim().trim_end_matches(',');
                                    if let Some((k_part, v_part)) = t.split_once(':') {
                                        let k = k_part.trim().trim_matches('"');
                                        let v = v_part.trim().trim_matches('"');
                                        if !k.is_empty() && !v.is_empty() {
                                            map.insert(k.to_owned(), v.to_owned());
                                        }
                                    }
                                }
                                if !map.is_empty() {
                                    self.lang_overrides.insert((*lang).to_owned(), map);
                                    overridden += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(hit) = stack.resolve(target_pack_format, "assets/minecraft/sounds.json") {
            if hit.tier != PackTier::Vanilla {
                if let Some(pack_path) = pack_archives.get(&hit.pack_id) {
                    if let Some(bytes) = read_pack_asset_bytes(pack_path, &hit.resolved_path) {
                        if let Ok(txt) = String::from_utf8(bytes) {
                            self.sounds_json_override = Some(txt);
                            overridden += 1;
                        }
                    }
                }
            }
        }

        if let Some(hit) = stack.resolve(target_pack_format, "assets/minecraft/texts/splashes.txt")
        {
            if hit.tier != PackTier::Vanilla {
                if let Some(pack_path) = pack_archives.get(&hit.pack_id) {
                    if let Some(bytes) = read_pack_asset_bytes(pack_path, &hit.resolved_path) {
                        if let Ok(txt) = String::from_utf8(bytes) {
                            let lines: Vec<String> = txt
                                .lines()
                                .map(str::trim)
                                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                                .map(str::to_owned)
                                .collect();
                            if !lines.is_empty() {
                                self.splash_texts = lines;
                                overridden += 1;
                            }
                        }
                    }
                }
            }
        }

        // 4. Entity, Environment, and Bitmap Font overrides
        overridden +=
            self.entity_atlas
                .apply_resource_pack_stack(stack, target_pack_format, pack_archives);
        overridden +=
            self.env_textures
                .apply_resource_pack_stack(stack, target_pack_format, pack_archives);
        overridden +=
            self.font_sheets
                .apply_resource_pack_stack(stack, target_pack_format, pack_archives);

        if overridden > 0 {
            self.rebuild_mipmaps();
            self.gui_icon_atlas = GuiBlockIconAtlas::build_from_atlas(self);
            log::info!(
                "[assets] applied {overridden} ResourcePackStack overrides (pack_format={target_pack_format})"
            );
        }
        overridden
    }

    /// Pack scanned `pack.png` thumbnails (32x32 = 2x2 tiles) into spare atlas slots for the Resource Packs UI.
    pub fn pack_resource_pack_icons(&mut self, packs: &[ScannedResourcePack]) {
        let rows = (self.height / TILE_SIZE) as usize;
        let max_tiles = (ATLAS_COLS as usize) * rows;
        let mut next_tile = self.total_tiles;
        let atlas_w = self.width as usize;
        for pack in packs {
            let Some((sw, sh, ref src)) = pack.icon_rgba else {
                continue;
            };
            if sw == 0 || sh == 0 || next_tile + 4 > max_tiles {
                continue;
            }
            let mut tiles = Vec::with_capacity(4);
            for tr in 0..2u32 {
                for tc in 0..2u32 {
                    let tile_idx = next_tile as u32;
                    let tx = (tile_idx % ATLAS_COLS) as usize * TILE_SIZE as usize;
                    let ty = (tile_idx / ATLAS_COLS) as usize * TILE_SIZE as usize;
                    for py in 0..TILE_SIZE as usize {
                        let dst_y = (tr as usize) * TILE_SIZE as usize + py;
                        let src_y = (dst_y * (sh as usize) / 32).min(sh as usize - 1);
                        for px in 0..TILE_SIZE as usize {
                            let dst_x = (tc as usize) * TILE_SIZE as usize + px;
                            let src_x = (dst_x * (sw as usize) / 32).min(sw as usize - 1);
                            let s_off = (src_y * (sw as usize) + src_x) * 4;
                            let d_off = ((ty + py) * atlas_w + (tx + px)) * 4;
                            if s_off + 4 <= src.len() && d_off + 4 <= self.rgba.len() {
                                self.rgba[d_off..d_off + 4].copy_from_slice(&src[s_off..s_off + 4]);
                            }
                        }
                    }
                    tiles.push(tile_idx);
                    next_tile += 1;
                }
            }
            self.gui_sprites.insert(
                format!("gui/pack_icon/{}", pack.id),
                TiledGuiSprite {
                    tiles,
                    cols: 2,
                    rows: 2,
                    width: 32,
                    height: 32,
                },
            );
        }
        self.total_tiles = next_tile;
    }
}

#[cfg(test)]
mod pack_stack_security_tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_and_absolute_paths() {
        assert!(!is_safe_rel_pack_path(""));
        assert!(!is_safe_rel_pack_path("../secret.txt"));
        assert!(!is_safe_rel_pack_path("assets/../../etc/passwd"));
        assert!(!is_safe_rel_pack_path("/etc/passwd"));
        assert!(!is_safe_rel_pack_path(r"\\server\share\x"));
        assert!(!is_safe_rel_pack_path(r"C:\Windows\win.ini"));
        assert!(is_safe_rel_pack_path("assets/minecraft/textures/block/stone.png"));
        assert!(read_pack_asset_bytes(Path::new("."), "../Cargo.toml").is_none());
    }
}
