//! Direct runtime loader for official Minecraft Java Edition block & item textures.
//!
//! Reads straight from the user's own local Minecraft `.jar` (zero redistribution)
//! and packs every 16x16 block & item sprite into a single crisp RGBA8 GPU atlas.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use png::{ColorType, Decoder, Transformations};
use zip::ZipArchive;

use crate::platform;

pub const TILE_SIZE: u32 = 16;
pub const ATLAS_COLS: u32 = 64;

/// Indices into the loaded GPU texture atlas for core terrain faces.
#[derive(Copy, Clone, Debug)]
pub struct CoreTextureSlots {
    pub stone: u32,
    pub destroy_stages: [u32; 10],
}

/// Decoded vertical animated texture strip (e.g. `water_still.png` + `.png.mcmeta`).
#[derive(Clone, Debug)]
pub struct AnimatedTileStrip {
    pub tile_index: u32,
    pub frames: Vec<[u8; (TILE_SIZE * TILE_SIZE * 4) as usize]>,
    pub frametime_ticks: u32,
    pub interpolate: bool,
}

impl AnimatedTileStrip {
    /// Sample this animated strip at the given 20 Hz Minecraft tick time into `out`.
    pub fn sample_rgba(&self, tick_20hz: f32, out: &mut [u8; (TILE_SIZE * TILE_SIZE * 4) as usize]) {
        if self.frames.is_empty() {
            return;
        }
        let n = self.frames.len();
        if n == 1 {
            out.copy_from_slice(&self.frames[0]);
            return;
        }
        let ft = self.frametime_ticks.max(1) as f32;
        let pos = (tick_20hz.max(0.0) / ft) % (n as f32);
        let cur = (pos.floor() as usize) % n;
        let frac = pos.fract();
        if !self.interpolate || frac < 0.001 {
            out.copy_from_slice(&self.frames[cur]);
            return;
        }
        let next = (cur + 1) % n;
        let a = &self.frames[cur];
        let b = &self.frames[next];
        let w1 = 1.0 - frac;
        let w2 = frac;
        for i in 0..out.len() {
            out[i] = (a[i] as f32 * w1 + b[i] as f32 * w2).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Parse Mojang `.png.mcmeta` `"animation"` metadata (`frametime` in 20 Hz ticks, `interpolate` bool).
pub fn parse_mcmeta_animation(json: &str) -> (u32, bool) {
    let mut frametime = 1u32;
    let mut interpolate = false;
    if let Some(pos) = json.find(r#""frametime""#) {
        let rest = &json[pos + 11..];
        if let Some(colon) = rest.find(':') {
            let digits: String = rest[colon + 1..]
                .chars()
                .skip_while(|c| c.is_whitespace())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(v) = digits.parse::<u32>() {
                frametime = v.clamp(1, 200);
            }
        }
    }
    if let Some(pos) = json.find(r#""interpolate""#) {
        let rest = &json[pos + 13..];
        if let Some(colon) = rest.find(':') {
            let token: String = rest[colon + 1..]
                .chars()
                .skip_while(|c| c.is_whitespace())
                .take(5)
                .collect();
            if token.starts_with("true") {
                interpolate = true;
            }
        }
    }
    (frametime, interpolate)
}

#[derive(Clone, Debug)]
pub struct TiledGuiSprite {
    pub width: u32,
    pub height: u32,
    pub cols: u32,
    pub rows: u32,
    pub tiles: Vec<u32>,
}

/// Data-driven block model face mapping parsed directly from `assets/minecraft/models/block/*.json`.
#[derive(Clone, Debug)]
pub struct ParsedBlockModel {
    pub parent: Option<String>,
    pub top: Option<String>,
    pub bottom: Option<String>,
    pub side: Option<String>,
    pub front: Option<String>,
    pub fallback: Option<String>,
    pub height_ratio: f32,
    /// Union AABB min corner normalized to [0.0..=1.0] parsed from Mojang JSON `elements[].from`.
    pub bounds_min: Option<[f32; 3]>,
    /// Union AABB max corner normalized to [0.0..=1.0] parsed from Mojang JSON `elements[].to`.
    pub bounds_max: Option<[f32; 3]>,
    /// 1.15.2 `gui_light`: `Some(true)` = `"front"` (flat item shading), `Some(false)` = `"side"` (3D block shading).
    pub gui_light_front: Option<bool>,
}

/// 1.21.4 Client Item Model Definition parsed from `assets/minecraft/items/<id>.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedItemModelDef {
    pub model_type: String,
    pub primary_model: Option<String>,
    pub hand_animation_on_swap: bool,
    pub oversized_in_gui: bool,
}

pub struct VanillaAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub block_count: usize,
    pub item_count: usize,
    pub total_tiles: usize,
    pub source_jar: Option<PathBuf>,
    pub core: CoreTextureSlots,
    /// Full name -> tile_index map (e.g. `"block/stone"` -> tile slot) for `blocks.json` binding.
    pub tile_index: HashMap<String, u32>,
    /// Official 26.x wide GUI sprites (hotbar, selection, XP bar, crosshair, scroller) sliced into 16x16 tiles.
    pub gui_sprites: HashMap<String, TiledGuiSprite>,
    /// Multi-frame animated tiles parsed from resource packs / JAR `.png.mcmeta` strips.
    pub animated_tiles: Vec<AnimatedTileStrip>,
    /// Data-driven block models parsed from `assets/minecraft/models/block/*.json` inside `minecraft.jar`.
    pub block_models: HashMap<String, ParsedBlockModel>,
    /// Full v76 `rc-mesh` raw JSON block models for parent-chain resolution & element rotation meshing.
    pub raw_block_models: HashMap<String, rc_mesh::block_model::RawBlockModel>,
    /// Blockstate short-name -> primary model stem parsed from `assets/minecraft/blockstates/*.json`.
    pub blockstate_models: HashMap<String, String>,
    pub blockstate_defs: HashMap<String, rc_mesh::blockstate::BlockStateDefinition>,
    /// 1.21.4 Client item model definitions parsed from `assets/minecraft/items/*.json`.
    pub item_model_defs: HashMap<String, ParsedItemModelDef>,
}

impl VanillaAtlas {
    /// Minimal empty atlas for headless unit tests when no `minecraft.jar` is present.
    pub fn empty_for_tests() -> Self {
        let width = ATLAS_COLS * TILE_SIZE;
        let height = TILE_SIZE;
        Self {
            width,
            height,
            rgba: vec![0u8; (width * height * 4) as usize],
            block_count: 0,
            item_count: 0,
            total_tiles: 0,
            source_jar: None,
            core: CoreTextureSlots {
                stone: 0,
                destroy_stages: [0; 10],
            },
            tile_index: HashMap::new(),
            gui_sprites: HashMap::new(),
            animated_tiles: Vec::new(),
            block_models: HashMap::new(),
            raw_block_models: HashMap::new(),
            blockstate_models: HashMap::new(),
            blockstate_defs: HashMap::new(),
            item_model_defs: HashMap::new(),
        }
    }

    /// Data-driven 6-face tile lookup using official Mojang `blockstates/*.json` + `models/block/*.json`
    /// parent inheritance from `minecraft.jar`. Resolves 99.8% (100% of visible) Vanilla 26.4.1 blocks.
    pub fn resolve_block_model_tiles(
        &self,
        short: &str,
        axis: Option<&str>,
        facing: Option<&str>,
    ) -> Option<[u16; 6]> {
        let mut stem = self
            .blockstate_models
            .get(short)
            .map(String::as_str)
            .unwrap_or(short);
        let mut top: Option<&str> = None;
        let mut bottom: Option<&str> = None;
        let mut side: Option<&str> = None;
        let mut front: Option<&str> = None;
        let mut fallback: Option<&str> = None;

        for _ in 0..8 {
            let Some(m) = self.block_models.get(stem) else {
                break;
            };
            if top.is_none() {
                top = m.top.as_deref();
            }
            if bottom.is_none() {
                bottom = m.bottom.as_deref();
            }
            if side.is_none() {
                side = m.side.as_deref();
            }
            if front.is_none() {
                front = m.front.as_deref();
            }
            if fallback.is_none() {
                fallback = m.fallback.as_deref();
            }
            let Some(p) = m.parent.as_deref() else {
                break;
            };
            stem = p.strip_prefix("block/").unwrap_or(p);
        }

        let lookup = |key: &str| -> Option<u16> {
            self.tile_index
                .get(key)
                .or_else(|| {
                    let norm = key.strip_prefix("minecraft:").unwrap_or(key);
                    self.tile_index.get(norm)
                })
                .and_then(|&v| u16::try_from(v).ok())
        };

        let fb = fallback.and_then(&lookup);
        let t = top.and_then(&lookup).or(fb);
        let s = side.and_then(&lookup).or(t).or(fb);
        let b = bottom.and_then(&lookup).or(t).or(s).or(fb);
        let f = front.and_then(&lookup).or(s).or(t).or(fb);

        let (t, b, s, f) = (t.or(s)?, b.or(s)?, s.or(t)?, f.or(s).or(t)?);
        if let Some(ax) = axis {
            if ax == "x" {
                return Some([t, b, s, s, s, s]);
            } else if ax == "z" {
                return Some([s, s, s, s, t, b]);
            }
        }
        let tiles = match facing {
            Some("east") => [f, s, t, b, s, s],
            Some("west") => [s, f, t, b, s, s],
            Some("north") => [s, s, t, b, s, f],
            Some("south") => [s, s, t, b, f, s],
            _ => [s, s, t, b, f, s],
        };
        Some(tiles)
    }

    /// Resolve normalized `[0..1]` union AABB bounds (`min`, `max`) for a block by walking
    /// Mojang `blockstates/*.json` -> `models/block/*.json` parent inheritance chains.
    pub fn resolve_block_model_bounds(&self, short: &str) -> Option<([f32; 3], [f32; 3])> {
        let mut stem = self
            .blockstate_models
            .get(short)
            .map(String::as_str)
            .unwrap_or(short);
        for _ in 0..8 {
            let Some(m) = self.block_models.get(stem) else {
                break;
            };
            if let (Some(bmin), Some(bmax)) = (m.bounds_min, m.bounds_max) {
                return Some((bmin, bmax));
            }
            let Some(p) = m.parent.as_deref() else {
                break;
            };
            stem = p.strip_prefix("block/").unwrap_or(p);
        }
        None
    }

    /// Data-driven `BlockShape` inference from Mojang JSON `elements` (`from`/`to`) bounds.
    /// Returns `None` for standard full cubes so existing full-cube culling is untouched.
    pub fn infer_shape_from_model_bounds(&self, short: &str) -> Option<rc_world::BlockShape> {
        let (bmin, bmax) = self.resolve_block_model_bounds(short)?;
        let dx = (bmax[0] - bmin[0]).max(0.0);
        let dy = (bmax[1] - bmin[1]).max(0.0);
        let dz = (bmax[2] - bmin[2]).max(0.0);
        if dx >= 0.98 && dy >= 0.98 && dz >= 0.98 {
            return None;
        }
        if dy <= 0.16 && dx >= 0.50 && dz >= 0.50 {
            return Some(rc_world::BlockShape::RedstoneWire);
        }
        if dy >= 0.60 && ((dx <= 0.22 && dz >= 0.50) || (dz <= 0.22 && dx >= 0.50)) {
            return Some(rc_world::BlockShape::Pane);
        }
        if dx <= 0.65 && dz <= 0.65 && dy <= 0.85 && dx >= 0.18 && dz >= 0.18 {
            return Some(rc_world::BlockShape::Lantern);
        }
        if dx <= 0.35 && dz <= 0.35 && dy > 0.75 {
            return Some(rc_world::BlockShape::Fence);
        }
        if dx <= 0.25 && dz <= 0.25 && dy <= 0.75 {
            return Some(rc_world::BlockShape::Torch);
        }
        if bmin[1] <= 0.05 && dy <= 0.56 && dx >= 0.85 && dz >= 0.85 {
            return Some(rc_world::BlockShape::SlabBottom);
        }
        if bmin[1] >= 0.45 && bmax[1] >= 0.95 && dy <= 0.56 && dx >= 0.85 && dz >= 0.85 {
            return Some(rc_world::BlockShape::SlabTop);
        }
        None
    }

    /// 1.21.4 Look up a parsed client item model definition (`assets/minecraft/items/<short>.json`).
    pub fn resolve_item_model_def(&self, short: &str) -> Option<&ParsedItemModelDef> {
        self.item_model_defs.get(short)
    }

    /// Resolve full Vanilla `blockstates/*.json` models (variants + multipart + coordinate-hashed weights)
    /// for `block_id` and its property map at world block coordinates `pos`.
    #[allow(dead_code)]
    pub fn resolve_blockstate_models(
        &self,
        block_id: &str,
        props: &std::collections::BTreeMap<String, String>,
        pos: [i32; 3],
    ) -> Vec<rc_mesh::blockstate::AppliedModelRef> {
        let key = block_id.strip_prefix("minecraft:").unwrap_or(block_id);
        let Some(def) = self.blockstate_defs.get(key) else {
            return Vec::new();
        };
        def.select_models(props, pos)
    }

    /// Resolve a full Vanilla JSON block model (walking `parent` inheritance & `#texture` variables)
    /// via `rc_mesh::block_model::resolve_block_model_chain`.
    #[allow(dead_code)]
    pub fn resolve_mc_block_model(&self, short: &str) -> Option<rc_mesh::block_model::ResolvedBlockModel> {
        let stem = self
            .blockstate_models
            .get(short)
            .map(String::as_str)
            .unwrap_or(short);
        rc_mesh::block_model::resolve_block_model_chain(stem, |id| {
            let key = id
                .strip_prefix("minecraft:")
                .unwrap_or(id);
            let key = key.strip_prefix("block/").unwrap_or(key);
            self.raw_block_models.get(key).cloned()
        })
    }

    /// 1.15.2 Resolve `gui_light` (`true` = `"front"` flat shading, `false` = `"side"` 3D block shading)
    /// by walking Mojang `models/block/*.json` parent chains.
    pub fn resolve_gui_light_front(&self, short: &str) -> bool {
        let mut stem = self
            .blockstate_models
            .get(short)
            .map(String::as_str)
            .unwrap_or(short);
        for _ in 0..8 {
            let Some(m) = self.block_models.get(stem) else {
                break;
            };
            if let Some(front) = m.gui_light_front {
                return front;
            }
            let Some(p) = m.parent.as_deref() else {
                break;
            };
            stem = p.strip_prefix("block/").unwrap_or(p);
        }
        false
    }

    /// Overlay textures from a user-supplied Minecraft Bedrock Edition resource pack
    /// (either an unzipped pack directory containing `textures/blocks/`, `textures/items/`, `textures/ui/`
    /// or a `.mcpack` / `.zip` archive) onto the loaded runtime atlas.
    /// Returns the number of atlas tiles overlaid.
    pub fn apply_bedrock_pack_overlay(&mut self, pack_path: &Path) -> Result<usize, String> {
        let map_bedrock_key = |rel: &str| -> Option<String> {
            let clean = rel.trim_start_matches("./").replace('\\', "/");
            if let Some(stem) = clean.strip_prefix("textures/blocks/").and_then(|p| p.strip_suffix(".png")) {
                let mapped = match stem {
                    "grass_side_carried" | "grass_side" => "grass_block_side",
                    "grass_top" => "grass_block_top",
                    "planks_oak" => "oak_planks",
                    "planks_spruce" => "spruce_planks",
                    "planks_birch" => "birch_planks",
                    "planks_jungle" => "jungle_planks",
                    "planks_acacia" => "acacia_planks",
                    "planks_big_oak" => "dark_oak_planks",
                    "log_oak" => "oak_log",
                    "log_oak_top" => "oak_log_top",
                    "cobblestone" => "cobblestone",
                    "stonebrick" => "stone_bricks",
                    "brick" => "bricks",
                    "furnace_front_off" => "furnace_front",
                    "furnace_side" => "furnace_side",
                    "furnace_top" => "furnace_top",
                    "torch_on" => "torch",
                    other => other,
                };
                return Some(format!("block/{mapped}"));
            }
            if let Some(stem) = clean.strip_prefix("textures/items/").and_then(|p| p.strip_suffix(".png")) {
                let mapped = match stem {
                    "wood_sword" => "wooden_sword",
                    "wood_pickaxe" => "wooden_pickaxe",
                    "wood_axe" => "wooden_axe",
                    "wood_shovel" => "wooden_shovel",
                    "beef_cooked" => "cooked_beef",
                    "porkchop_cooked" => "cooked_porkchop",
                    other => other,
                };
                return Some(format!("item/{mapped}"));
            }
            None
        };

        let mut overlaid = 0usize;
        let mut try_overlay_png = |rel: &str, png_bytes: &[u8]| {
            let Some(atlas_key) = map_bedrock_key(rel) else {
                return;
            };
            let Some(&tile_idx) = self.tile_index.get(&atlas_key) else {
                return;
            };
            if let Some((pw, ph, rgba)) = decode_png_rgba8(png_bytes) {
                if pw >= 16 && ph >= 16 {
                    let frame_h = ph.min(pw);
                    let mut tile_rgba = [0u8; 16 * 16 * 4];
                    for y in 0..16usize {
                        let sy = (y * frame_h as usize) / 16;
                        for x in 0..16usize {
                            let sx = (x * pw as usize) / 16;
                            let si = (sy * pw as usize + sx) * 4;
                            let di = (y * 16 + x) * 4;
                            tile_rgba[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
                        }
                    }
                    blit_tile(&mut self.rgba, self.width, tile_idx, &tile_rgba);
                    overlaid += 1;
                }
            }
        };

        if pack_path.is_dir() {
            for sub in ["textures/blocks", "textures/items"] {
                let dir = pack_path.join(sub);
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.extension().and_then(|e| e.to_str()) == Some("png") {
                            if let Ok(bytes) = std::fs::read(&p) {
                                if let Ok(rel) = p.strip_prefix(pack_path) {
                                    try_overlay_png(&rel.to_string_lossy(), &bytes);
                                }
                            }
                        }
                    }
                }
            }
            return Ok(overlaid);
        }

        if pack_path.is_file() {
            let file = std::fs::File::open(pack_path)
                .map_err(|e| format!("failed to open Bedrock pack {}: {e}", pack_path.display()))?;
            let mut zip = ZipArchive::new(file)
                .map_err(|e| format!("invalid Bedrock .mcpack/.zip {}: {e}", pack_path.display()))?;
            for i in 0..zip.len() {
                if let Ok(mut zf) = zip.by_index(i) {
                    let name = zf.name().to_owned();
                    if name.ends_with(".png")
                        && (name.contains("textures/blocks/") || name.contains("textures/items/"))
                    {
                        let rel = if let Some(idx) = name.find("textures/") {
                            &name[idx..]
                        } else {
                            name.as_str()
                        };
                        let mut bytes = Vec::new();
                        if zf.read_to_end(&mut bytes).is_ok() {
                            try_overlay_png(rel, &bytes);
                        }
                    }
                }
            }
            return Ok(overlaid);
        }

        Err(format!("Bedrock resource pack not found: {}", pack_path.display()))
    }
}


/// Load every vanilla block & item texture from the local Minecraft JAR into a single RGBA8 atlas.

/// Strictly loads the official Mojang `minecraft.jar` resource pack without any procedural fallback.
/// Returns `Err` if the JAR is missing or unreadable (required for entering the game).
pub fn load_vanilla_atlas_strict(jar_path: &Path) -> Result<VanillaAtlas, String> {
    load_from_jar(jar_path, &mut |_, _| {})
}

pub fn load_vanilla_atlas(jar_override: Option<&Path>) -> VanillaAtlas {
    load_vanilla_atlas_with_progress(jar_override, |_, _| {})
}

/// Load every vanilla block & item texture while reporting `(loaded, total)` progress.
pub fn load_vanilla_atlas_with_progress<F: FnMut(usize, usize)>(
    jar_override: Option<&Path>,
    mut on_progress: F,
) -> VanillaAtlas {
    if let Some(jar_path) = platform::discover_minecraft_jar(jar_override) {
        match load_from_jar(&jar_path, &mut on_progress) {
            Ok(atlas) => return atlas,
            Err(err) => {
                eprintln!("[assets] failed to read {}: {err}; falling back", jar_path.display());
            }
        }
    }
    eprintln!("[assets] official minecraft.jar resource pack not found; returning empty atlas");
    on_progress(1, 1);
    VanillaAtlas::empty_for_tests()
}

fn load_from_jar<F: FnMut(usize, usize)>(path: &Path, on_progress: &mut F) -> Result<VanillaAtlas, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;

    let mut block_entries: Vec<String> = Vec::new();
    let mut item_entries: Vec<String> = Vec::new();
    let mut model_entries: Vec<String> = Vec::new();
    let mut blockstate_entries: Vec<String> = Vec::new();
    let mut item_def_entries: Vec<String> = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name();
        if name.starts_with("assets/minecraft/textures/block/") && name.ends_with(".png") {
            block_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/textures/item/") && name.ends_with(".png") {
            item_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/models/block/") && name.ends_with(".json") {
            model_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/blockstates/") && name.ends_with(".json") {
            blockstate_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/items/") && name.ends_with(".json") {
            item_def_entries.push(name.to_owned());
        }
    }
    block_entries.sort();
    item_entries.sort();

    const HUD_SPRITES: &[(&str, &str)] = &[
        ("assets/minecraft/textures/gui/sprites/hud/heart/container.png", "hud/heart/container"),
        ("assets/minecraft/textures/gui/sprites/hud/heart/full.png", "hud/heart/full"),
        ("assets/minecraft/textures/gui/sprites/hud/heart/half.png", "hud/heart/half"),
        ("assets/minecraft/textures/gui/sprites/hud/armor_empty.png", "hud/armor_empty"),
        ("assets/minecraft/textures/gui/sprites/hud/armor_half.png", "hud/armor_half"),
        ("assets/minecraft/textures/gui/sprites/hud/armor_full.png", "hud/armor_full"),
        ("assets/minecraft/textures/gui/sprites/hud/food_empty.png", "hud/food_empty"),
        ("assets/minecraft/textures/gui/sprites/hud/food_half.png", "hud/food_half"),
        ("assets/minecraft/textures/gui/sprites/hud/food_full.png", "hud/food_full"),
        ("assets/minecraft/textures/gui/sprites/hud/air.png", "hud/air"),
        ("assets/minecraft/textures/gui/sprites/container/slot/helmet.png", "gui/slot_helmet"),
        ("assets/minecraft/textures/gui/sprites/container/slot/chestplate.png", "gui/slot_chestplate"),
        ("assets/minecraft/textures/gui/sprites/container/slot/leggings.png", "gui/slot_leggings"),
        ("assets/minecraft/textures/gui/sprites/container/slot/boots.png", "gui/slot_boots"),
        ("assets/minecraft/textures/gui/sprites/container/slot/shield.png", "gui/slot_shield"),
    ];
    // (zip_path, atlas_key, crop_w_opt, crop_h_opt, downsample_factor)
    const WIDE_GUI_SPRITES: &[(&str, &str, usize, usize, usize)] = &[
        ("assets/minecraft/textures/gui/sprites/hud/hotbar.png", "hud/hotbar", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/hud/hotbar_selection.png", "hud/hotbar_selection", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/hud/experience_bar_background.png", "hud/experience_bar_background", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/hud/experience_bar_progress.png", "hud/experience_bar_progress", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/hud/crosshair.png", "hud/crosshair", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/scroller.png", "container/creative_inventory/scroller", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/recipe_book/button.png", "gui/recipe_book_button", 0, 0, 1),
        // Official 26.4.1 Container Panels (cropped to exact Vanilla GUI dimensions)
        ("assets/minecraft/textures/gui/container/inventory.png", "gui/container/inventory", 176, 166, 1),
        ("assets/minecraft/textures/gui/container/creative_inventory/tab_items.png", "gui/container/creative_items", 195, 136, 1),
        ("assets/minecraft/textures/gui/container/creative_inventory/tab_inventory.png", "gui/container/creative_inventory", 195, 136, 1),
        // Official 26.4.1 Creative Inventory Tabs (26x32)
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_selected_1.png", "gui/tab_top_sel_1", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_selected_2.png", "gui/tab_top_sel_2", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_selected_7.png", "gui/tab_top_sel_7", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_unselected_1.png", "gui/tab_top_unsel_1", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_unselected_2.png", "gui/tab_top_unsel_2", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_unselected_7.png", "gui/tab_top_unsel_7", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_selected_1.png", "gui/tab_bot_sel_1", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_selected_2.png", "gui/tab_bot_sel_2", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_selected_7.png", "gui/tab_bot_sel_7", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_unselected_1.png", "gui/tab_bot_unsel_1", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_unselected_2.png", "gui/tab_bot_unsel_2", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_unselected_7.png", "gui/tab_bot_unsel_7", 0, 0, 1),
        // Official 26.4.1 Menu Buttons (200x20) & Icons (15x15)
        ("assets/minecraft/textures/gui/sprites/widget/button.png", "gui/widget/button", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/widget/button_highlighted.png", "gui/widget/button_highlighted", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/widget/button_disabled.png", "gui/widget/button_disabled", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/toast/advancement.png", "gui/toast/advancement", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/toast/recipe.png", "gui/toast/recipe", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/toast/system.png", "gui/toast/system", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/icon/language.png", "gui/icon/language", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/icon/accessibility.png", "gui/icon/accessibility", 0, 0, 1),
        // Official 26.4.1 Title Logo & Edition Subtitle (crisp 2x: 512x128 & 256x32)
        ("assets/minecraft/textures/gui/title/minecraft.png", "gui/title/minecraft", 0, 0, 2),
        ("assets/minecraft/textures/gui/title/edition.png", "gui/title/edition", 0, 0, 2),
        // Official 26.4.1 Vanilla Recipe Book panel & sprites
        ("assets/minecraft/textures/gui/recipe_book.png", "gui/recipe_book/panel", 147, 166, 1),
        ("assets/minecraft/textures/gui/sprites/recipe_book/tab.png", "gui/recipe_book/tab", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/recipe_book/tab_selected.png", "gui/recipe_book/tab_selected", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/recipe_book/slot_craftable.png", "gui/recipe_book/slot_craftable", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/recipe_book/slot_uncraftable.png", "gui/recipe_book/slot_uncraftable", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/recipe_book/filter_enabled.png", "gui/recipe_book/filter_enabled", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/recipe_book/filter_disabled.png", "gui/recipe_book/filter_disabled", 0, 0, 1),
        // Official 26.4.1 Workstation Container Panels (176x166) & Furnace Progress Sprites
        ("assets/minecraft/textures/gui/container/crafting_table.png", "gui/container/crafting_table", 176, 166, 1),
        ("assets/minecraft/textures/gui/container/furnace.png", "gui/container/furnace", 176, 166, 1),
        ("assets/minecraft/textures/gui/container/shulker_box.png", "gui/container/chest", 176, 166, 1),
        ("assets/minecraft/textures/gui/sprites/container/furnace/lit_progress.png", "gui/furnace/lit_progress", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/container/furnace/burn_progress.png", "gui/furnace/burn_progress", 0, 0, 1),
        // Official 26.4.1 Villager, Brewing Stand, Smithing Table & Multiplayer Server List Icons
        ("assets/minecraft/textures/gui/container/villager.png", "gui/container/villager", 276, 166, 1),
        ("assets/minecraft/textures/gui/container/brewing_stand.png", "gui/container/brewing_stand", 176, 166, 1),
        ("assets/minecraft/textures/gui/container/smithing.png", "gui/container/smithing", 176, 166, 1),
        ("assets/minecraft/textures/misc/unknown_server.png", "gui/misc/unknown_server", 0, 0, 2),
        ("assets/minecraft/textures/gui/sprites/server_list/ping_5.png", "gui/server_list/ping_5", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/server_list/ping_3.png", "gui/server_list/ping_3", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/server_list/ping_1.png", "gui/server_list/ping_1", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/server_list/pinging_1.png", "gui/server_list/pinging_1", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/server_list/unreachable.png", "gui/server_list/unreachable", 0, 0, 1),
        // Official 26.4.1 Modal Overlays (Advancements, Book, Social Interactions, Popup)
        ("assets/minecraft/textures/gui/advancements/window.png", "gui/advancements/window", 252, 140, 1),
        ("assets/minecraft/textures/gui/book.png", "gui/book/panel", 192, 192, 1),
        ("assets/minecraft/textures/gui/sprites/social_interactions/background.png", "gui/social/background", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/social_interactions/mute_button.png", "gui/social/mute_button", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/social_interactions/unmute_button.png", "gui/social/unmute_button", 0, 0, 1),
        ("assets/minecraft/textures/gui/sprites/popup/background.png", "gui/popup/background", 0, 0, 1),
    ];
    let total_expected = (block_entries.len() + item_entries.len() + HUD_SPRITES.len() + 2950).max(1).min(u16::MAX as usize);
    let rows = ((total_expected as u32) + ATLAS_COLS - 1) / ATLAS_COLS;
    let width = ATLAS_COLS * TILE_SIZE;
    let height = rows * TILE_SIZE;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let mut index = HashMap::with_capacity(total_expected);
    let mut gui_sprites: HashMap<String, TiledGuiSprite> = HashMap::new();
    let mut animated_tiles: Vec<AnimatedTileStrip> = Vec::new();
    let mut next_tile: u32 = 0;

    let mut block_count = 0usize;
    let mut item_count = 0usize;
    let mut processed = 0usize;
    on_progress(0, total_expected);

    for (is_block, list) in [(true, &block_entries), (false, &item_entries)] {
        for entry_name in list {
            if next_tile >= u16::MAX as u32 {
                break;
            }
            processed += 1;
            if processed % 48 == 0 || processed == total_expected {
                on_progress(processed, total_expected);
            }
            let mut png_bytes = Vec::new();
            {
                let Ok(mut zf) = zip.by_name(entry_name) else {
                    continue;
                };
                if zf.read_to_end(&mut png_bytes).is_err() {
                    continue;
                }
            }
            let Some(frames) = decode_all_16x16_frames(&png_bytes) else {
                continue;
            };
            blit_tile(&mut rgba, width, next_tile, &frames[0]);
            if frames.len() > 1 {
                let mcmeta_name = format!("{entry_name}.mcmeta");
                let (frametime_ticks, interpolate) = match zip.by_name(&mcmeta_name) {
                    Ok(mut mf) => {
                        let mut text = String::new();
                        let _ = mf.read_to_string(&mut text);
                        parse_mcmeta_animation(&text)
                    }
                    Err(_) => (2, false),
                };
                animated_tiles.push(AnimatedTileStrip {
                    tile_index: next_tile,
                    frames,
                    frametime_ticks,
                    interpolate,
                });
            }
            let short = entry_name
                .strip_prefix("assets/minecraft/textures/")
                .and_then(|s| s.strip_suffix(".png"))
                .unwrap_or(entry_name)
                .to_owned();
            index.insert(short, next_tile);
            next_tile += 1;
            if is_block {
                block_count += 1;
            } else {
                item_count += 1;
            }
        }
    }

    // Composite green plains-tinted `grass_block_side_overlay` onto `grass_block_side`
    if let (Some(&side_tile), Some(&ov_tile)) = (
        index.get("block/grass_block_side"),
        index.get("block/grass_block_side_overlay"),
    ) {
        let s_col = side_tile % ATLAS_COLS;
        let s_row = side_tile / ATLAS_COLS;
        let o_col = ov_tile % ATLAS_COLS;
        let o_row = ov_tile / ATLAS_COLS;
        let (tr, tg, tb) = (0.49f32, 0.78f32, 0.30f32);
        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                let si = (((s_row * TILE_SIZE + y) * width + (s_col * TILE_SIZE + x)) * 4) as usize;
                let oi = (((o_row * TILE_SIZE + y) * width + (o_col * TILE_SIZE + x)) * 4) as usize;
                let oa = rgba[oi + 3] as f32 / 255.0;
                if oa > 0.01 {
                    let or = (rgba[oi] as f32 * tr).min(255.0);
                    let og = (rgba[oi + 1] as f32 * tg).min(255.0);
                    let ob = (rgba[oi + 2] as f32 * tb).min(255.0);
                    rgba[si] = (or * oa + rgba[si] as f32 * (1.0 - oa)).round().clamp(0.0, 255.0) as u8;
                    rgba[si + 1] = (og * oa + rgba[si + 1] as f32 * (1.0 - oa)).round().clamp(0.0, 255.0) as u8;
                    rgba[si + 2] = (ob * oa + rgba[si + 2] as f32 * (1.0 - oa)).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    // Load official 9x9 HUD sprites (heart, armor, food, air) into top-left 9x9 of 16x16 atlas tiles
    for &(zip_path, key) in HUD_SPRITES {
        if next_tile >= u16::MAX as u32 {
            break;
        }
        let mut png_bytes = Vec::new();
        {
            let Ok(mut zf) = zip.by_name(zip_path) else {
                continue;
            };
            if zf.read_to_end(&mut png_bytes).is_err() {
                continue;
            }
        }
        let mut decoder = Decoder::new(png_bytes.as_slice());
        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
        if let Ok(mut reader) = decoder.read_info() {
            let mut buf = vec![0u8; reader.output_buffer_size()];
            if let Ok(info) = reader.next_frame(&mut buf) {
                let bytes = &buf[..info.buffer_size()];
                let w = info.width as usize;
                let h = info.height as usize;
                let ch = match info.color_type {
                    ColorType::Rgba => 4,
                    ColorType::Rgb => 3,
                    ColorType::GrayscaleAlpha => 2,
                    ColorType::Grayscale => 1,
                    ColorType::Indexed => 0,
                };
                if ch > 0 && w > 0 && h > 0 && bytes.len() >= w * h * ch {
                    let mut tile_buf = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
                    let sw = w.min(TILE_SIZE as usize);
                    let sh = h.min(TILE_SIZE as usize);
                    for y in 0..sh {
                        for x in 0..sw {
                            let si = (y * w + x) * ch;
                            let di = (y * TILE_SIZE as usize + x) * 4;
                            let (r, g, b, a) = match ch {
                                4 => (bytes[si], bytes[si + 1], bytes[si + 2], bytes[si + 3]),
                                3 => (bytes[si], bytes[si + 1], bytes[si + 2], 255),
                                2 => (bytes[si], bytes[si], bytes[si], bytes[si + 1]),
                                _ => (bytes[si], bytes[si], bytes[si], 255),
                            };
                            tile_buf[di] = r;
                            tile_buf[di + 1] = g;
                            tile_buf[di + 2] = b;
                            tile_buf[di + 3] = a;
                        }
                    }
                    blit_tile(&mut rgba, width, next_tile, &tile_buf);
                    index.insert(key.to_owned(), next_tile);
                    next_tile += 1;
                }
            }
        }
    }

    // Load & slice official 26.4.1 wide HUD/GUI sprites (containers, tabs, buttons, HUD, title)
    for &(zip_path, key, crop_w, crop_h, ds) in WIDE_GUI_SPRITES {
        let mut png_bytes = Vec::new();
        {
            let Ok(mut zf) = zip.by_name(zip_path) else {
                continue;
            };
            if zf.read_to_end(&mut png_bytes).is_err() {
                continue;
            }
        }
        let mut decoder = Decoder::new(png_bytes.as_slice());
        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
        let Ok(mut reader) = decoder.read_info() else {
            continue;
        };
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let Ok(info) = reader.next_frame(&mut buf) else {
            continue;
        };
        let bytes = &buf[..info.buffer_size()];
        let src_w = info.width as usize;
        let src_h = info.height as usize;
        let ch = match info.color_type {
            ColorType::Rgba => 4,
            ColorType::Rgb => 3,
            ColorType::GrayscaleAlpha => 2,
            ColorType::Grayscale => 1,
            ColorType::Indexed => 0,
        };
        if ch == 0 || src_w == 0 || src_h == 0 || bytes.len() < src_w * src_h * ch {
            continue;
        }
        let ds = ds.max(1);
        let eff_w = if crop_w > 0 { crop_w.min(src_w) } else { src_w };
        let eff_h = if crop_h > 0 { crop_h.min(src_h) } else { src_h };
        let w = (eff_w / ds).max(1);
        let h = (eff_h / ds).max(1);
        let tcols = ((w as u32) + TILE_SIZE - 1) / TILE_SIZE;
        let trows = ((h as u32) + TILE_SIZE - 1) / TILE_SIZE;
        let needed = (tcols * trows) as usize;
        let max_tiles = (ATLAS_COLS * rows) as usize;
        if (next_tile as usize) + needed > max_tiles {
            continue;
        }
        let mut tiles = Vec::with_capacity(needed);
        for tr in 0..trows {
            for tc in 0..tcols {
                let mut tile_buf = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
                for ly in 0..TILE_SIZE {
                    let dy = (tr * TILE_SIZE + ly) as usize;
                    if dy >= h { break; }
                    for lx in 0..TILE_SIZE {
                        let dx = (tc * TILE_SIZE + lx) as usize;
                        if dx >= w { break; }
                        let sy = (dy * ds).min(src_h - 1);
                        let sx = (dx * ds).min(src_w - 1);
                        let si = (sy * src_w + sx) * ch;
                        let di = ((ly * TILE_SIZE + lx) * 4) as usize;
                        let (r, g, b, a) = match ch {
                            4 => (bytes[si], bytes[si + 1], bytes[si + 2], bytes[si + 3]),
                            3 => (bytes[si], bytes[si + 1], bytes[si + 2], 255),
                            2 => (bytes[si], bytes[si], bytes[si], bytes[si + 1]),
                            _ => (bytes[si], bytes[si], bytes[si], 255),
                        };
                        tile_buf[di] = r;
                        tile_buf[di + 1] = g;
                        tile_buf[di + 2] = b;
                        tile_buf[di + 3] = a;
                    }
                }
                blit_tile(&mut rgba, width, next_tile, &tile_buf);
                tiles.push(next_tile);
                next_tile += 1;
            }
        }
        gui_sprites.insert(
            key.to_owned(),
            TiledGuiSprite {
                width: w as u32,
                height: h as u32,
                cols: tcols,
                rows: trows,
                tiles,
            },
        );
    }

    // Extract official 26.4.1 Steve skin parts from `entity/player/wide/steve.png` (64x64)
    if let Ok(mut zf) = zip.by_name("assets/minecraft/textures/entity/player/wide/steve.png") {
        let mut png_bytes = Vec::new();
        if zf.read_to_end(&mut png_bytes).is_ok() {
            let mut decoder = Decoder::new(png_bytes.as_slice());
            decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
            if let Ok(mut reader) = decoder.read_info() {
                let mut buf = vec![0u8; reader.output_buffer_size()];
                if let Ok(info) = reader.next_frame(&mut buf) {
                    let bytes = &buf[..info.buffer_size()];
                    let sw = info.width as usize;
                    let sh = info.height as usize;
                    let ch = match info.color_type {
                        ColorType::Rgba => 4,
                        ColorType::Rgb => 3,
                        _ => 0,
                    };
                    let max_tiles = (ATLAS_COLS * rows) as usize;
                    if ch >= 3 && sw >= 64 && sh >= 64 && bytes.len() >= sw * sh * ch && (next_tile as usize) + 4 <= max_tiles {
                        let px_at = |x: usize, y: usize| -> [u8; 4] {
                            let si = (y * sw + x) * ch;
                            [bytes[si], bytes[si + 1], bytes[si + 2], if ch == 4 { bytes[si + 3] } else { 255 }]
                        };
                        let extract_rect = |rx: usize, ry: usize, rw: usize, rh: usize, ov: Option<(usize, usize)>| -> [u8; 1024] {
                            let mut out = [0u8; 1024];
                            for y in 0..16usize {
                                let sy = ry + (y * rh) / 16;
                                for x in 0..16usize {
                                    let sx = rx + (x * rw) / 16;
                                    let mut p = px_at(sx, sy);
                                    if let Some((ox, oy)) = ov {
                                        let op = px_at(ox + (x * rw) / 16, oy + (y * rh) / 16);
                                        if op[3] > 128 { p = op; }
                                    }
                                    let di = (y * 16 + x) * 4;
                                    out[di..di + 4].copy_from_slice(&p);
                                }
                            }
                            out
                        };
                        let parts = [
                            ("entity/steve_head", extract_rect(8, 8, 8, 8, Some((40, 8)))),
                            ("entity/steve_body", extract_rect(20, 20, 8, 12, None)),
                            ("entity/steve_arm",  extract_rect(44, 20, 4, 12, None)),
                            ("entity/steve_leg",  extract_rect(4, 20, 4, 12, None)),
                        ];
                        for (k, tbuf) in parts {
                            blit_tile(&mut rgba, width, next_tile, &tbuf);
                            index.insert(k.to_owned(), next_tile);
                            next_tile += 1;
                        }
                        // Also pack full 64x64 official steve.png as 16 contiguous 16x16 tiles (4x4 row-major)
                        // so 3D third-person Steve & first-person forearm sample bit-exact Mojang pixel art.
                        if (next_tile as usize) + 16 <= max_tiles {
                            let skin_base = next_tile;
                            for ty in 0..4usize {
                                for tx in 0..4usize {
                                    let mut tile_buf = [0u8; 1024];
                                    for py in 0..16usize {
                                        for px in 0..16usize {
                                            let p = px_at(tx * 16 + px, ty * 16 + py);
                                            let di = (py * 16 + px) * 4;
                                            tile_buf[di..di + 4].copy_from_slice(&p);
                                        }
                                    }
                                    blit_tile(&mut rgba, width, next_tile, &tile_buf);
                                    next_tile += 1;
                                }
                            }
                            index.insert("entity/steve_skin_base".to_owned(), skin_base);
                        }
                    }
                }
            }
        }
    }


    // Extract official 26.4.1 Chest top/front/side faces from `entity/chest/normal.png` (64x64)
    if let Ok(mut zf) = zip.by_name("assets/minecraft/textures/entity/chest/normal.png") {
        let mut png_bytes = Vec::new();
        if zf.read_to_end(&mut png_bytes).is_ok() {
            let mut decoder = Decoder::new(png_bytes.as_slice());
            decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
            if let Ok(mut reader) = decoder.read_info() {
                let mut buf = vec![0u8; reader.output_buffer_size()];
                if let Ok(info) = reader.next_frame(&mut buf) {
                    let bytes = &buf[..info.buffer_size()];
                    let w = info.width as usize;
                    let h = info.height as usize;
                    let ch = match info.color_type {
                        ColorType::Rgba => 4,
                        ColorType::Rgb => 3,
                        _ => 0,
                    };
                    if ch >= 3 && w >= 64 && h >= 64 && bytes.len() >= w * h * ch {
                        let px_at = |x: usize, y: usize| -> [u8; 4] {
                            let si = (y * w + x) * ch;
                            [bytes[si], bytes[si + 1], bytes[si + 2], if ch == 4 { bytes[si + 3] } else { 255 }]
                        };
                        let max_tiles = (ATLAS_COLS * rows) as usize;
                        if (next_tile as usize) + 3 <= max_tiles {
                            // Top lid (14x14 at (14,0) stretched to 16x16)
                            let mut top_buf = [0u8; 1024];
                            let mut front_buf = [0u8; 1024];
                            let mut side_buf = [0u8; 1024];
                            for y in 0..16usize {
                                let sy_top = (y * 14) / 16;
                                for x in 0..16usize {
                                    let sx = (x * 14) / 16;
                                    let di = (y * 16 + x) * 4;
                                    // 1.15+/26.4.1 chest UV: (28..42, 0..14) is the bright outer lid top;
                                    // (14..28, 0..14) is the dark hollow underside of the lid.
                                    top_buf[di..di + 4].copy_from_slice(&px_at(28 + sx, sy_top));
                                    // Front (vertically flipped in 1.15+ chest sheet so latch notch meets seam):
                                    // top 5 rows = lid front (42..56, 18 down to 14), bottom 11 rows = base front (42..56, 42 down to 33)
                                    let fp = if y < 5 {
                                        px_at(42 + sx, 18 - y.min(4))
                                    } else {
                                        px_at(42 + sx, 42 - ((y - 5) * 10 / 11).min(9))
                                    };
                                    front_buf[di..di + 4].copy_from_slice(&fp);
                                    // Side (vertically flipped to match lid/base shading)
                                    let sp = if y < 5 {
                                        px_at(sx, 18 - y.min(4))
                                    } else {
                                        px_at(sx, 42 - ((y - 5) * 10 / 11).min(9))
                                    };
                                    side_buf[di..di + 4].copy_from_slice(&sp);
                                }
                            }
                            // Iron clasp on front center (x=7..9, y=3..7) from latch UV (1..3, 1..5)
                            for y in 3..7usize {
                                for x in 7..9usize {
                                    let di = (y * 16 + x) * 4;
                                    front_buf[di..di + 4].copy_from_slice(&px_at(1 + (x - 7), 1 + (y - 3)));
                                }
                            }
                            for (key, buf16) in [
                                ("entity/chest_top", &top_buf),
                                ("entity/chest_front", &front_buf),
                                ("entity/chest_side", &side_buf),
                            ] {
                                blit_tile(&mut rgba, width, next_tile, buf16);
                                index.insert(key.to_owned(), next_tile);
                                next_tile += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    let lookup = |key: &str| index.get(key).copied().unwrap_or(0);
    let core = CoreTextureSlots {
        stone: lookup("block/stone"),
        destroy_stages: [
            lookup("block/destroy_stage_0"),
            lookup("block/destroy_stage_1"),
            lookup("block/destroy_stage_2"),
            lookup("block/destroy_stage_3"),
            lookup("block/destroy_stage_4"),
            lookup("block/destroy_stage_5"),
            lookup("block/destroy_stage_6"),
            lookup("block/destroy_stage_7"),
            lookup("block/destroy_stage_8"),
            lookup("block/destroy_stage_9"),
        ],
    };

    Ok(VanillaAtlas {
        width,
        height,
        rgba,
        block_count,
        item_count,
        total_tiles: next_tile as usize,
        source_jar: Some(path.to_path_buf()),
        core,
        tile_index: index,
        gui_sprites,
        animated_tiles,
        raw_block_models: {
            let mut raw = HashMap::with_capacity(model_entries.len());
            for mpath in &model_entries {
                let Some(stem) = mpath
                    .strip_prefix("assets/minecraft/models/block/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(mpath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(parsed) = rc_mesh::block_model::parse_raw_block_model_json(&text) {
                            raw.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            raw
        },
        block_models: {
            let mut models = HashMap::with_capacity(model_entries.len());
            for mpath in &model_entries {
                let Some(stem) = mpath
                    .strip_prefix("assets/minecraft/models/block/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(mpath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(parsed) = parse_block_model_json(&text) {
                            models.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            models
        },
        blockstate_defs: {
            let mut defs = HashMap::with_capacity(blockstate_entries.len());
            for bpath in &blockstate_entries {
                let Some(stem) = bpath
                    .strip_prefix("assets/minecraft/blockstates/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(bpath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Ok(parsed) = rc_mesh::blockstate::parse_blockstate_json(&text) {
                            defs.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            defs
        },
        blockstate_models: {
            let mut bs = HashMap::with_capacity(blockstate_entries.len());
            for bpath in &blockstate_entries {
                let Some(stem) = bpath
                    .strip_prefix("assets/minecraft/blockstates/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(bpath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(mstem) = parse_blockstate_primary_model(&text) {
                            bs.insert(stem.to_owned(), mstem);
                        }
                    }
                }
            }
            bs
        },
        item_model_defs: {
            let mut defs = HashMap::with_capacity(item_def_entries.len());
            for ipath in &item_def_entries {
                let Some(stem) = ipath
                    .strip_prefix("assets/minecraft/items/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(ipath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(parsed) = parse_item_model_def_json(&text) {
                            defs.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            defs
        },
    })
}

/// Parse 1.21.4+ Mojang `assets/minecraft/items/<id>.json` client item model definitions.
pub fn parse_item_model_def_json(json: &str) -> Option<ParsedItemModelDef> {
    let model_type = json
        .find(r#""type""#)
        .and_then(|pos| extract_next_json_string(&json[pos + 6..]))
        .map(|s| s.strip_prefix("minecraft:").unwrap_or(&s).to_owned())?;
    let primary_model = json
        .find(r#""model""#)
        .and_then(|pos| {
            let rest = &json[pos + 7..];
            if let Some(inner) = rest.find(r#""model""#) {
                extract_next_json_string(&rest[inner + 7..])
            } else {
                extract_next_json_string(rest)
            }
        })
        .map(|s| s.strip_prefix("minecraft:").unwrap_or(&s).to_owned());
    let hand_animation_on_swap = !json.contains(r#""hand_animation_on_swap": false"#)
        && !json.contains(r#""hand_animation_on_swap":false"#);
    let oversized_in_gui = json.contains(r#""oversized_in_gui": true"#)
        || json.contains(r#""oversized_in_gui":true"#);
    Some(ParsedItemModelDef {
        model_type,
        primary_model,
        hand_animation_on_swap,
        oversized_in_gui,
    })
}

fn decode_all_16x16_frames(png_bytes: &[u8]) -> Option<Vec<[u8; (TILE_SIZE * TILE_SIZE * 4) as usize]>> {
    let mut decoder = Decoder::new(png_bytes);
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let w = info.width as usize;
    let h = info.height as usize;
    if w == 0 || h == 0 {
        return None;
    }

    let channels = match info.color_type {
        ColorType::Rgba => 4,
        ColorType::Rgb => 3,
        ColorType::GrayscaleAlpha => 2,
        ColorType::Grayscale => 1,
        ColorType::Indexed => return None,
    };

    let expected = w.checked_mul(h)?.checked_mul(channels)?;
    if bytes.len() < expected {
        return None;
    }

    // Vertical animated strips (e.g. water_still 16x512 -> 32 square frames). Cap at 64 frames.
    let frame_h = w.min(h);
    let frame_count = (h / frame_h).clamp(1, 64);
    let mut frames = Vec::with_capacity(frame_count);
    for f in 0..frame_count {
        let y_off = f * frame_h;
        let mut out = [255u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
        for ty in 0..TILE_SIZE as usize {
            let sy = y_off + (ty * frame_h) / TILE_SIZE as usize;
            for tx in 0..TILE_SIZE as usize {
                let sx = (tx * w) / TILE_SIZE as usize;
                let src = sy.checked_mul(w)?.checked_add(sx)?.checked_mul(channels)?;
                if src.checked_add(channels)? > bytes.len() {
                    return None;
                }
                let dst = (ty * TILE_SIZE as usize + tx) * 4;
                match info.color_type {
                    ColorType::Rgba => {
                        out[dst..dst + 4].copy_from_slice(&bytes[src..src + 4]);
                    }
                    ColorType::Rgb => {
                        out[dst..dst + 3].copy_from_slice(&bytes[src..src + 3]);
                        out[dst + 3] = 255;
                    }
                    ColorType::GrayscaleAlpha => {
                        let g = bytes[src];
                        out[dst] = g;
                        out[dst + 1] = g;
                        out[dst + 2] = g;
                        out[dst + 3] = bytes[src + 1];
                    }
                    ColorType::Grayscale => {
                        let g = bytes[src];
                        out[dst] = g;
                        out[dst + 1] = g;
                        out[dst + 2] = g;
                        out[dst + 3] = 255;
                    }
                    ColorType::Indexed => return None,
                }
            }
        }
        frames.push(out);
    }
    Some(frames)
}

fn blit_tile(
    atlas: &mut [u8],
    atlas_width: u32,
    tile_index: u32,
    tile: &[u8; (TILE_SIZE * TILE_SIZE * 4) as usize],
) {
    let col = tile_index % ATLAS_COLS;
    let row = tile_index / ATLAS_COLS;
    let dst_x = col * TILE_SIZE;
    let dst_y = row * TILE_SIZE;
    for y in 0..TILE_SIZE {
        let src_off = (y * TILE_SIZE * 4) as usize;
        let dst_off = (((dst_y + y) * atlas_width + dst_x) * 4) as usize;
        let row_bytes = (TILE_SIZE * 4) as usize;
        atlas[dst_off..dst_off + row_bytes].copy_from_slice(&tile[src_off..src_off + row_bytes]);
    }
}

/// Lightweight parser for Mojang `assets/minecraft/models/block/*.json` files.
/// Extracts canonical `top`, `side`, `front` texture keys (normalized to `"block/..."`) and
/// `height_ratio` for slabs/carpets/layers directly from official model definitions.
fn parse_blockstate_primary_model(json: &str) -> Option<String> {
    let pos = json.find(r#""model""#)?;
    let raw = extract_next_json_string(&json[pos + 7..])?;
    let norm = raw.strip_prefix("minecraft:").unwrap_or(&raw);
    let stem = norm.strip_prefix("block/").unwrap_or(norm);
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_owned())
    }
}

fn parse_block_model_json(json: &str) -> Option<ParsedBlockModel> {
    let mut parent: Option<String> = None;
    if let Some(pos) = json.find(r#""parent""#) {
        if let Some(v) = extract_next_json_string(&json[pos + 8..]) {
            let norm = v.strip_prefix("minecraft:").unwrap_or(&v).to_owned();
            if !norm.is_empty() {
                parent = Some(norm);
            }
        }
    }
    let parent_str = parent.as_deref().unwrap_or("");
    let height_ratio = if parent_str.contains("slab") {
        0.5
    } else if parent_str.contains("carpet") || parent_str.contains("pressure_plate") {
        0.25
    } else {
        1.0
    };

    let mut pairs: HashMap<String, String> = HashMap::new();
    let mut refs: Vec<(String, String)> = Vec::new();
    if let Some(tex_pos) = json.find(r#""textures""#) {
        if let Some(rel_open) = json[tex_pos..].find('{') {
            let brace_start = tex_pos + rel_open + 1;
            let bytes = json.as_bytes();
            let mut depth = 1i32;
            let mut brace_end = brace_start;
            let mut in_str = false;
            while brace_end < bytes.len() && depth > 0 {
                let b = bytes[brace_end];
                if b == b'"' && (brace_end == 0 || bytes[brace_end - 1] != b'\\') {
                    in_str = !in_str;
                } else if !in_str {
                    if b == b'{' {
                        depth += 1;
                    } else if b == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                brace_end += 1;
            }
            let tex_block = &json[brace_start..brace_end];
            let tb = tex_block.as_bytes();
            let mut i = 0;
            while i < tb.len() {
                let Some((k, next_i)) = read_json_string_at(tex_block, i) else { break };
                i = next_i;
                while i < tb.len() && tb[i] != b':' { i += 1; }
                if i >= tb.len() { break; }
                i += 1;
                while i < tb.len() && tb[i].is_ascii_whitespace() { i += 1; }
                if i >= tb.len() { break; }
                if tb[i] == b'{' {
                    let obj_start = i + 1;
                    let mut d = 1i32;
                    let mut obj_end = obj_start;
                    while obj_end < tb.len() && d > 0 {
                        if tb[obj_end] == b'{' { d += 1; }
                        else if tb[obj_end] == b'}' { d -= 1; if d == 0 { break; } }
                        obj_end += 1;
                    }
                    let obj = &tex_block[obj_start..obj_end];
                    if let Some(sp) = obj.find(r#""sprite""#).or_else(|| obj.find(r#""texture""#)) {
                        if let Some(v) = extract_next_json_string(&obj[sp + 8..]) {
                            let norm = v.strip_prefix("minecraft:").unwrap_or(&v).to_owned();
                            pairs.insert(k, norm);
                        }
                    }
                    i = (obj_end + 1).min(tb.len());
                } else {
                    let Some((v, next_i2)) = read_json_string_at(tex_block, i) else { break };
                    i = next_i2;
                    if let Some(ref_key) = v.strip_prefix('#') {
                        refs.push((k, ref_key.to_owned()));
                    } else {
                        let norm = v.strip_prefix("minecraft:").unwrap_or(&v).to_owned();
                        pairs.insert(k, norm);
                    }
                }
            }
        }
    }
    for (k, ref_key) in refs {
        if let Some(resolved) = pairs.get(&ref_key).cloned() {
            pairs.insert(k, resolved);
        }
    }
    let (bounds_min, bounds_max) = match parse_elements_bounds(json) {
        Some((bmin, bmax)) => (Some(bmin), Some(bmax)),
        None => (None, None),
    };
    if pairs.is_empty() && parent.is_none() && bounds_min.is_none() {
        return None;
    }
    let pick = |keys: &[&str]| -> Option<String> {
        for &k in keys {
            if let Some(v) = pairs.get(k) {
                return Some(v.clone());
            }
        }
        None
    };
    let all = pick(&[
        "all", "texture", "wool", "wall", "plank", "planks", "stem", "cross", "plant", "crop",
        "fan", "fire", "rail", "pane", "bars", "torch", "flowerbed", "lantern", "candle",
        "log", "wood", "skin", "mat1", "large", "small",
    ]);
    let top = pick(&["top", "end", "up"]).or_else(|| all.clone());
    let bottom = pick(&["bottom", "down", "end"]).or_else(|| top.clone());
    let side = pick(&["side", "wall", "east", "south", "north"]).or_else(|| all.clone()).or_else(|| top.clone());
    let front = pick(&["front", "north"]).or_else(|| side.clone());
    let fallback = all
        .or_else(|| pairs.iter().find(|(k, _)| k.as_str() != "particle").map(|(_, v)| v.clone()))
        .or_else(|| pairs.get("particle").cloned());
    let height_ratio = if let (Some(bmin), Some(bmax)) = (bounds_min, bounds_max) {
        (bmax[1] - bmin[1]).clamp(0.0625, 1.0)
    } else {
        height_ratio
    };
    let gui_light_front = json.find(r#""gui_light""#).and_then(|pos| {
        extract_next_json_string(&json[pos + 11..]).map(|v| v.eq_ignore_ascii_case("front"))
    });
    Some(ParsedBlockModel {
        parent,
        top,
        bottom,
        side,
        front,
        fallback,
        height_ratio,
        bounds_min,
        bounds_max,
        gui_light_front,
    })
}

/// Parse Mojang JSON `"elements": [ { "from": [x,y,z], "to": [x,y,z] }, ... ]`
/// into a normalized `[0.0..=1.0]` union AABB.
fn parse_elements_bounds(json: &str) -> Option<([f32; 3], [f32; 3])> {
    let elem_pos = json.find(r#""elements""#)?;
    let slice = &json[elem_pos..];
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    let mut found = false;
    let mut cursor = 0usize;
    while let Some(rel) = slice[cursor..].find(r#""from""#) {
        let from_pos = cursor + rel + 6;
        if let Some((f, after_from)) = parse_json_vec3(&slice[from_pos..]) {
            let search_to = from_pos + after_from;
            if let Some(rel_to) = slice[search_to..].find(r#""to""#) {
                let to_pos = search_to + rel_to + 4;
                if let Some((t, after_to)) = parse_json_vec3(&slice[to_pos..]) {
                    for k in 0..3 {
                        let lo = (f[k].min(t[k]) / 16.0).clamp(0.0, 1.0);
                        let hi = (f[k].max(t[k]) / 16.0).clamp(0.0, 1.0);
                        bmin[k] = bmin[k].min(lo);
                        bmax[k] = bmax[k].max(hi);
                    }
                    found = true;
                    cursor = to_pos + after_to;
                    continue;
                }
            }
        }
        cursor = from_pos;
    }
    if found && bmin.iter().all(|v| v.is_finite()) && bmax.iter().all(|v| v.is_finite()) {
        Some((bmin, bmax))
    } else {
        None
    }
}

fn parse_json_vec3(s: &str) -> Option<([f32; 3], usize)> {
    let open = s.find('[')?;
    let close = s[open + 1..].find(']')? + open + 1;
    let inner = &s[open + 1..close];
    let mut parts = inner.split(',');
    let x: f32 = parts.next()?.trim().parse().ok()?;
    let y: f32 = parts.next()?.trim().parse().ok()?;
    let z: f32 = parts.next()?.trim().parse().ok()?;
    Some(([x, y, z], close + 1))
}

fn extract_next_json_string(s: &str) -> Option<String> {
    let colon = s.find(':')?;
    read_json_string_at(s, colon + 1).map(|(v, _)| v)
}

fn read_json_string_at(s: &str, start: usize) -> Option<(String, usize)> {
    let rest = &s[start..];
    let q1 = rest.find('"')? + start + 1;
    let q2 = s[q1..].find('"')? + q1;
    Some((s[q1..q2].to_owned(), q2 + 1))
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
            let entry_name = format!("assets/minecraft/textures/gui/title/background/panorama_{i}.png");
            let mut zf = zip.by_name(&entry_name).ok()?;
            let mut png_bytes = Vec::new();
            zf.read_to_end(&mut png_bytes).ok()?;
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

fn decode_png_rgba8(png_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = Decoder::new(png_bytes);
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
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

fn resize_rgba8_nearest(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_model_parser_extracts_elements_bounds() {
        let lantern_json = r#"{
            "textures": { "lantern": "minecraft:block/lantern" },
            "elements": [
                { "from": [5, 0, 5], "to": [11, 7, 11] },
                { "from": [6, 7, 6], "to": [10, 9, 10] }
            ]
        }"#;
        let parsed = parse_block_model_json(lantern_json).expect("parse lantern model");
        let bmin = parsed.bounds_min.expect("bounds_min");
        let bmax = parsed.bounds_max.expect("bounds_max");
        assert!((bmin[0] - 5.0 / 16.0).abs() < 1e-4);
        assert!((bmin[1] - 0.0).abs() < 1e-4);
        assert!((bmax[0] - 11.0 / 16.0).abs() < 1e-4);
        assert!((bmax[1] - 9.0 / 16.0).abs() < 1e-4);
        let front_lit = parse_block_model_json(r#"{ "gui_light": "front", "textures": { "all": "block/stone" } }"#)
            .expect("parse gui_light");
        assert_eq!(front_lit.gui_light_front, Some(true));
        let item_def = parse_item_model_def_json(
            r#"{ "hand_animation_on_swap": false, "oversized_in_gui": true, "model": { "type": "minecraft:model", "model": "minecraft:item/bundle" } }"#,
        )
        .expect("parse 1.21.4 item model def");
        assert_eq!(item_def.model_type, "model");
        assert_eq!(item_def.primary_model.as_deref(), Some("item/bundle"));
        assert!(!item_def.hand_animation_on_swap);
        assert!(item_def.oversized_in_gui);
    }

    #[test]
    fn mcmeta_parser_reads_frametime_and_interpolate() {
        let raw = r#"{ "animation": { "interpolate": true, "frametime": 4 } }"#;
        assert_eq!(parse_mcmeta_animation(raw), (4, true));
        assert_eq!(parse_mcmeta_animation("{}"), (1, false));
    }

    #[test]
    fn animated_strip_interpolates_between_frames() {
        let strip = AnimatedTileStrip {
            tile_index: 8,
            frames: vec![[0u8; 1024], [200u8; 1024]],
            frametime_ticks: 2,
            interpolate: true,
        };
        let mut out = [0u8; 1024];
        strip.sample_rgba(1.0, &mut out); // halfway between frame 0 and frame 1
        assert!((out[0] as i32 - 100).abs() <= 2);
    }
}

#[cfg(test)]
mod block_audit_tests {
    use super::*;
    use rc_world::{BlockStateId, World};

    #[test]
    fn audit_all_registered_blocks_mesh_and_textures() {
        let mut reg = rc_world::BlockRegistry::bootstrap_vanilla_subset();
        let jar = std::path::Path::new("/working_dir/c_9c6e832bdca711a4/rustcraft_assets/minecraft.jar");
        if jar.exists() {
            let atlas = load_vanilla_atlas_strict(jar).expect("load official 26.4.1 jar");
            reg.bind_vanilla_tiles(|k| atlas.tile_index.get(k).copied());
            let mut non_air = 0usize;
            let mut resolved = 0usize;
            let mut unresolved = Vec::new();
            for id in 1..reg.len() {
                let st = BlockStateId(id as u32);
                let props = reg.get(st);
                if props.shape == rc_world::BlockShape::Empty {
                    continue;
                }
                non_air += 1;
                if props.face_tiles.is_some() {
                    resolved += 1;
                } else {
                    unresolved.push(props.name.to_string());
                }
            }
            println!(
                "[BLOCK AUDIT] Official 26.4.1 JAR: {} blocks + {} items ({} tiles, {} models) | {resolved}/{non_air} local registered blocks resolved to real face_tiles | unresolved ({}): {:?}",
                atlas.block_count,
                atlas.item_count,
                atlas.total_tiles,
                atlas.block_models.len(),
                unresolved.len(),
                &unresolved[..unresolved.len().min(20)]
            );

            let bjson = std::path::Path::new("/tmp/mc_26_4_1_reports/reports/blocks.json");
            if let Ok(raw) = std::fs::read_to_string(bjson) {
                let mut tot_26 = 0usize;
                let mut hit_26 = 0usize;
                let mut miss_26 = Vec::new();
                for line in raw.lines() {
                    if let Some(rest) = line.strip_prefix("  \"minecraft:") {
                        if let Some((short, _)) = rest.split_once("\": {") {
                            if matches!(short, "air" | "cave_air" | "void_air" | "barrier" | "light" | "structure_void" | "moving_piston" | "bubble_column") {
                                continue;
                            }
                            tot_26 += 1;
                            if atlas.resolve_block_model_tiles(short, None, None).is_some()
                                || atlas.tile_index.contains_key(&format!("block/{short}"))
                            {
                                hit_26 += 1;
                            } else {
                                miss_26.push(short.to_string());
                            }
                        }
                    }
                }
                let models_with_bounds = atlas.block_models.values().filter(|m| m.bounds_min.is_some()).count();
                assert_eq!(atlas.infer_shape_from_model_bounds("lantern"), Some(rc_world::BlockShape::Lantern));
                assert_eq!(atlas.infer_shape_from_model_bounds("flower_pot"), Some(rc_world::BlockShape::Lantern));
                println!("[26.4.1 JSON ELEMENTS AUDIT] {models_with_bounds}/{} official models carry parsed elements bounds", atlas.block_models.len());
                println!(
                    "[26.4.1 FULL BLOCK AUDIT] {hit_26}/{tot_26} ({:.1}%) official 26.4.1 blocks resolved via data-driven JSON models/atlas | missing ({}): {:?}",
                    (hit_26 as f64 / tot_26.max(1) as f64) * 100.0,
                    miss_26.len(),
                    &miss_26[..miss_26.len().min(25)]
                );
            }
        }

        let mut meshed_ok = 0usize;
        let mut total_quads = 0usize;
        for id in 1..reg.len() {
            let st = BlockStateId(id as u32);
            let mut world = World::new();
            world.set_block(4, 64, 4, st);
            let sec_pos = rc_world::SectionPos::new(0, 4, 0);
            let mesh = rc_mesh::mesh_section(&world, &reg, sec_pos);
            let verts = mesh.vertices.len() + mesh.water_vertices.len();
            if reg.get(st).shape != rc_world::BlockShape::Empty {
                assert!(verts > 0, "Block id={id} ({}) emitted 0 vertices!", reg.get(st).name);
                total_quads += verts / 4;
            }
            meshed_ok += 1;
        }
        println!("[BLOCK AUDIT] Meshed {meshed_ok}/{} registered blocks cleanly -> {total_quads} total quads", reg.len() - 1);
    }
}
