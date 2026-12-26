//! Direct runtime loader for official Minecraft Java Edition block & item textures.
//!
//! Reads straight from the user's own local Minecraft `.jar` (zero redistribution)
//! and packs every 16x16 block & item sprite into a single crisp RGBA8 GPU atlas.

pub mod atlas_packer;
pub mod entity_atlas;
pub mod gui_icons;
pub mod mipmap;
pub mod skin_cache;
pub mod source;
pub mod armor;
pub mod bundle;
pub use bundle::{BundleContents, is_bundle_item_id, sign_ink_rgb};

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use zip::ZipArchive;

use atlas_packer::blit_tile;
use entity_atlas::decode_png_rgba8;

pub use atlas_packer::{
    ScannedResourcePack, VANILLA_26_4_1_PACK_FORMAT, build_resource_pack_stack, load_vanilla_atlas,
    load_vanilla_atlas_strict, load_vanilla_atlas_with_packs,
    load_vanilla_atlas_with_packs_and_jar, load_vanilla_atlas_with_progress,
    load_vanilla_panorama_from_stack, parse_item_model_def_json, read_pack_asset_bytes,
    scan_resource_packs_dir, validate_server_pack_zip,
};
pub use entity_atlas::{
    ArmorTrimLruCache, BannerCompositeTarget, BannerPatternMaskCache,
    DYNAMIC_ARMOR_TRIM_SLOT_COUNT, DYNAMIC_BANNER_SLOT_COUNT, DYNAMIC_CAPE_SLOT_COUNT,
    DYNAMIC_MAP_SLOT_COUNT, DYNAMIC_SKIN_SLOT_COUNT, ENTITY_ATLAS_MAX_SIZE, ENTITY_ATLAS_SIZE,
    EntityAtlasPacker, EntityAtlasRect, EntityTextureAtlas, EnvTextureImage, EnvironmentTextures,
    VanillaFontSheets, VanillaPanorama, banner_composite_atlas_key, banner_pattern_signature,
    entity_texture_key_from_zip_path, load_vanilla_panorama, normalize_banner_pattern_name,
};
pub use gui_icons::{
    GUI_ICON_ATLAS_SIZE, GUI_ICON_CELL_SIZE, GUI_ICON_GRID_DIM, GuiBlockIconAtlas,
};
pub use mipmap::{
    ATLAS_MIP_LEVELS, TileMipPyramid, generate_normal_tile_mip_pyramid,
    generate_specular_tile_mip_pyramid, generate_tile_mip_pyramid,
};
pub use skin_cache::{
    DynamicSkinPool, dynamic_cape_atlas_key, dynamic_map_atlas_key, dynamic_skin_atlas_key,
    normalize_player_cape_rgba, normalize_player_skin_rgba, upgrade_legacy_skin_64x32_to_64x64,
    uuid_hex_key,
};

pub const TILE_SIZE: u32 = 16;
pub const ATLAS_COLS: u32 = 64;

/// Indices into the loaded GPU texture atlas for core terrain faces.
#[derive(Copy, Clone, Debug)]
pub struct CoreTextureSlots {
    pub stone: u32,
    pub water_still: u32,
    pub water_flow: u32,
    pub water_overlay: u32,
    pub lava_still: u32,
    pub lava_flow: u32,
    pub destroy_stages: [u32; 10],
}

/// Semantic category of an animated `.mcmeta` tile strip for per-category Video Settings gating.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum AnimatedTileKind {
    Other,
    Water,
    Lava,
    Fire,
    Portal,
}

impl AnimatedTileKind {
    pub fn from_asset_path(path: &str) -> Self {
        let low = path.to_ascii_lowercase();
        if low.contains("water") {
            Self::Water
        } else if low.contains("lava") {
            Self::Lava
        } else if low.contains("fire")
            || low.contains("campfire")
            || (low.contains("lantern") && !low.contains("sea_lantern"))
        {
            Self::Fire
        } else if low.contains("portal") {
            Self::Portal
        } else {
            Self::Other
        }
    }
}

/// Decoded vertical animated texture strip (e.g. `water_still.png` + `.png.mcmeta`).
#[derive(Clone, Debug)]
pub struct AnimatedTileStrip {
    pub tile_index: u32,
    pub kind: AnimatedTileKind,
    pub frames: Vec<[u8; (TILE_SIZE * TILE_SIZE * 4) as usize]>,
    pub frametime_ticks: u32,
    pub interpolate: bool,
    /// Optional explicit Mojang `.png.mcmeta` `"frames"` schedule: `(frame_index, duration_ticks)`.
    /// When empty, plays `0..frames.len()` sequentially with uniform `frametime_ticks`.
    pub frame_sequence: Vec<(usize, u32)>,
}

impl AnimatedTileStrip {
    /// Sample this animated strip at the given 20 Hz Minecraft tick time into `out`.
    pub fn sample_rgba(
        &self,
        tick_20hz: f32,
        out: &mut [u8; (TILE_SIZE * TILE_SIZE * 4) as usize],
    ) {
        if self.frames.is_empty() {
            return;
        }
        let n = self.frames.len();
        if n == 1 {
            out.copy_from_slice(&self.frames[0]);
            return;
        }
        let (cur, next, frac) = if !self.frame_sequence.is_empty() {
            let total_ticks: f32 = self
                .frame_sequence
                .iter()
                .map(|&(_, dur)| dur.max(1) as f32)
                .sum();
            let mut rem = if total_ticks > 0.0 {
                tick_20hz.max(0.0) % total_ticks
            } else {
                0.0
            };
            let seq_len = self.frame_sequence.len();
            let mut chosen = 0usize;
            let mut local_frac = 0.0f32;
            for (i, &(_, dur)) in self.frame_sequence.iter().enumerate() {
                let d = dur.max(1) as f32;
                if rem < d || i + 1 == seq_len {
                    chosen = i;
                    local_frac = (rem / d).clamp(0.0, 1.0);
                    break;
                }
                rem -= d;
            }
            let cur_idx = self.frame_sequence[chosen].0 % n;
            let next_idx = self.frame_sequence[(chosen + 1) % seq_len].0 % n;
            (cur_idx, next_idx, local_frac)
        } else {
            let ft = self.frametime_ticks.max(1) as f32;
            let pos = (tick_20hz.max(0.0) / ft) % (n as f32);
            let cur_idx = (pos.floor() as usize) % n;
            let next_idx = (cur_idx + 1) % n;
            (cur_idx, next_idx, pos.fract())
        };
        if !self.interpolate || frac < 0.001 || cur == next {
            out.copy_from_slice(&self.frames[cur]);
            return;
        }
        let a = &self.frames[cur];
        let b = &self.frames[next];
        let w1 = 1.0 - frac;
        let w2 = frac;
        for i in 0..out.len() {
            out[i] = (a[i] as f32 * w1 + b[i] as f32 * w2)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
}

/// Parse Mojang `.png.mcmeta` `"animation"` metadata (`frametime` in 20 Hz ticks, `interpolate` bool,
/// and optional custom `"frames"` schedule supporting both integer indices and `{"index", "time"}` objects).
pub fn parse_mcmeta_animation_full(json: &str) -> (u32, bool, Vec<(usize, u32)>) {
    let mut frametime = 1u32;
    let mut interpolate = false;
    let mut seq = Vec::new();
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
    if let Some(pos) = json.find(r#""frames""#) {
        let rest = &json[pos + 8..];
        if let Some(open) = rest.find('[') {
            let bytes = &rest.as_bytes()[open + 1..];
            let mut i = 0usize;
            while i < bytes.len() {
                match bytes[i] {
                    b']' => break,
                    b' ' | b'\t' | b'\r' | b'\n' | b',' => i += 1,
                    b'0'..=b'9' => {
                        let start = i;
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                        if let Ok(idx) =
                            std::str::from_utf8(&bytes[start..i]).unwrap_or("").parse::<usize>()
                        {
                            seq.push((idx, frametime));
                        }
                    }
                    b'{' => {
                        let start = i + 1;
                        let mut depth = 1usize;
                        i += 1;
                        while i < bytes.len() && depth > 0 {
                            if bytes[i] == b'{' {
                                depth += 1;
                            } else if bytes[i] == b'}' {
                                depth -= 1;
                            }
                            i += 1;
                        }
                        let obj_str = std::str::from_utf8(&bytes[start..i.saturating_sub(1)])
                            .unwrap_or("");
                        let parse_u32_field = |key: &str| -> Option<u32> {
                            let p = obj_str.find(key)?;
                            let after = &obj_str[p + key.len()..];
                            let col = after.find(':')?;
                            let digs: String = after[col + 1..]
                                .chars()
                                .skip_while(|c| c.is_whitespace())
                                .take_while(|c| c.is_ascii_digit())
                                .collect();
                            digs.parse::<u32>().ok()
                        };
                        if let Some(idx) = parse_u32_field(r#""index""#) {
                            let dur = parse_u32_field(r#""time""#)
                                .map(|v| v.clamp(1, 200))
                                .unwrap_or(frametime);
                            seq.push((idx as usize, dur));
                        }
                    }
                    _ => i += 1,
                }
            }
        }
    }
    (frametime, interpolate, seq)
}

/// Parse Mojang `.png.mcmeta` `"animation"` metadata (`frametime` in 20 Hz ticks, `interpolate` bool).
pub fn parse_mcmeta_animation(json: &str) -> (u32, bool) {
    let (frametime, interpolate, _) = parse_mcmeta_animation_full(json);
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
    /// Precomputed per-tile zero-bleed mip levels 1..=4 (indexed 0..4 => mip 1..=4).
    pub mip_levels: Vec<Vec<u8>>,
    /// W71: LabPBR 1.3 normal/AO/height atlas (`*_n.png` or smart procedural default), same dimensions as `rgba`.
    pub normal_rgba: Vec<u8>,
    /// W71: Precomputed per-tile zero-bleed mip levels 1..=4 for `normal_rgba`.
    pub normal_mip_levels: Vec<Vec<u8>>,
    /// W71: LabPBR 1.3 specular/material atlas (`*_s.png` or smart procedural default), same dimensions as `rgba`.
    pub specular_rgba: Vec<u8>,
    /// W71: Precomputed per-tile zero-bleed mip levels 1..=4 for `specular_rgba`.
    pub specular_mip_levels: Vec<Vec<u8>>,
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
    /// Full F18 `rc_mesh::item_model::ItemDefinition` trees parsed from `assets/minecraft/items/*.json`.
    pub item_definitions: HashMap<String, rc_mesh::item_model::ItemDefinition>,
    /// W46: Particle sprite frame lists parsed from `assets/minecraft/particles/*.json` (`name` -> `["particle/..."]`).
    pub particle_defs: HashMap<String, Vec<String>>,
    /// Runtime-packed 2048x2048 Rgba8UnormSrgb atlas of all `textures/entity/**`, armor, painting & particle PNGs.
    pub entity_atlas: EntityTextureAtlas,
    /// Runtime-loaded environment & world-border textures (`sun`, `moon_phases`, `clouds`, `end_sky`, `rain`, `snow`, `forcefield`).
    pub env_textures: EnvironmentTextures,
    /// W61: Runtime-loaded bitmap font sheets (`ascii.png`, `nonlatin_european.png`, `accented.png`).
    pub font_sheets: VanillaFontSheets,
    /// W62: Pre-rasterized 1024x1024 3D orthographic isometric GUI block icon atlas.
    pub gui_icon_atlas: GuiBlockIconAtlas,
    /// W68: Language JSON overrides loaded from active `ResourcePackStack` (`"zh_cn"` -> key->val).
    pub lang_overrides: HashMap<String, HashMap<String, String>>,
    /// W68: Custom `sounds.json` resolved from active `ResourcePackStack`.
    pub sounds_json_override: Option<String>,
    /// W69: Official title screen splash lines loaded from `assets/minecraft/texts/splashes.txt`.
    pub splash_texts: Vec<String>,
}

/// W55: Spring-damped wobble physics for Vanilla compass & clock needle animation.
#[derive(Copy, Clone, Debug, Default)]
pub struct WobbleNeedle {
    pub rotation: f64,
    pub delta_rotation: f64,
}

impl WobbleNeedle {
    /// Step the needle toward `target` (normalized `[0.0, 1.0)` turn fraction).
    pub fn update(&mut self, target: f64, dt: f64) {
        let mut diff = target - self.rotation;
        diff = ((diff + 0.5).rem_euclid(1.0)) - 0.5;
        let step_scale = (dt * 20.0).clamp(0.1, 2.5);
        self.delta_rotation += diff * 0.1 * step_scale;
        self.delta_rotation *= 0.8_f64.powf(step_scale);
        self.rotation = (self.rotation + self.delta_rotation * step_scale).rem_euclid(1.0);
    }

    #[inline]
    pub fn frame_index(&self, frame_count: usize) -> usize {
        let fc = frame_count.max(1);
        ((self.rotation * fc as f64).floor() as usize) % fc
    }
}

/// W55: Atlas tile indices for dynamic animated items (compass, recovery_compass, clock, fishing_rod).
#[derive(Copy, Clone, Debug)]
pub struct DynamicItemTiles {
    pub compass_base: Option<u32>,
    pub compass_frames: [Option<u32>; 32],
    pub recovery_compass_base: Option<u32>,
    pub recovery_compass_frames: [Option<u32>; 32],
    pub clock_base: Option<u32>,
    pub clock_frames: [Option<u32>; 64],
    pub fishing_rod: Option<u32>,
    pub fishing_rod_cast: Option<u32>,
}

impl Default for DynamicItemTiles {
    fn default() -> Self {
        Self {
            compass_base: None,
            compass_frames: [None; 32],
            recovery_compass_base: None,
            recovery_compass_frames: [None; 32],
            clock_base: None,
            clock_frames: [None; 64],
            fishing_rod: None,
            fishing_rod_cast: None,
        }
    }
}

impl VanillaAtlas {
    /// Resolve all compass/recovery_compass/clock/fishing_rod animation frame tiles from the loaded atlas.
    pub fn dynamic_item_tiles(&self) -> DynamicItemTiles {
        let lookup = |key: &str| self.tile_index.get(key).copied();
        let mut compass_frames = [None; 32];
        for (i, slot) in compass_frames.iter_mut().enumerate() {
            *slot = lookup(&format!("item/compass_{i:02}"));
        }
        let mut recovery_compass_frames = [None; 32];
        for (i, slot) in recovery_compass_frames.iter_mut().enumerate() {
            *slot = lookup(&format!("item/recovery_compass_{i:02}"));
        }
        let mut clock_frames = [None; 64];
        for (i, slot) in clock_frames.iter_mut().enumerate() {
            *slot = lookup(&format!("item/clock_{i:02}"));
        }
        DynamicItemTiles {
            compass_base: lookup("item/compass_16").or_else(|| lookup("item/compass")),
            compass_frames,
            recovery_compass_base: lookup("item/recovery_compass_16")
                .or_else(|| lookup("item/recovery_compass")),
            recovery_compass_frames,
            clock_base: lookup("item/clock_00").or_else(|| lookup("item/clock")),
            clock_frames,
            fishing_rod: lookup("item/fishing_rod"),
            fishing_rod_cast: lookup("item/fishing_rod_cast"),
        }
    }
}

/// W52: Atlas tile indices for Vanilla ranged weapon charge/load animation states.
#[derive(Copy, Clone, Debug, Default)]
pub struct RangedWeaponTiles {
    pub bow: Option<u32>,
    pub bow_pulling: [Option<u32>; 3],
    pub crossbow_standby: Option<u32>,
    pub crossbow_pulling: [Option<u32>; 3],
    pub crossbow_arrow: Option<u32>,
    pub crossbow_firework: Option<u32>,
    pub trident: Option<u32>,
    pub totem_of_undying: Option<u32>,
}

impl VanillaAtlas {
    /// Resolve all bow, crossbow, and trident charge-stage tiles from the loaded Vanilla atlas.
    pub fn ranged_weapon_tiles(&self) -> RangedWeaponTiles {
        let lookup = |key: &str| self.tile_index.get(key).copied();
        RangedWeaponTiles {
            bow: lookup("item/bow"),
            bow_pulling: [
                lookup("item/bow_pulling_0"),
                lookup("item/bow_pulling_1"),
                lookup("item/bow_pulling_2"),
            ],
            crossbow_standby: lookup("item/crossbow_standby").or_else(|| lookup("item/crossbow")),
            crossbow_pulling: [
                lookup("item/crossbow_pulling_0"),
                lookup("item/crossbow_pulling_1"),
                lookup("item/crossbow_pulling_2"),
            ],
            crossbow_arrow: lookup("item/crossbow_arrow"),
            crossbow_firework: lookup("item/crossbow_firework"),
            trident: lookup("item/trident"),
            totem_of_undying: lookup("item/totem_of_undying"),
        }
    }
}

impl VanillaAtlas {
    /// Minimal empty atlas for headless unit tests when no `minecraft.jar` is present.
    /// Lightweight metadata-only snapshot (tile_index + item_model_defs, zero RGBA pixel memory)
    /// for runtime 26.4.1 item model evaluation in first-person hand & GUI icons (Track F2).
    pub fn metadata_snapshot(&self) -> Self {
        let mut snap = Self::empty_for_tests();
        snap.tile_index = self.tile_index.clone();
        snap.item_model_defs = self.item_model_defs.clone();
        snap.item_definitions = self.item_definitions.clone();
        snap.gui_sprites = self.gui_sprites.clone();
        snap.core = self.core;
        snap
    }

    pub fn empty_for_tests() -> Self {
        let width = ATLAS_COLS * TILE_SIZE;
        let height = TILE_SIZE;
        let mut atlas = Self {
            width,
            height,
            rgba: vec![0u8; (width * height * 4) as usize],
            mip_levels: Vec::new(),
            normal_rgba: Self::default_normal_buffer(width, height),
            normal_mip_levels: Vec::new(),
            specular_rgba: Self::default_specular_buffer(width, height),
            specular_mip_levels: Vec::new(),
            block_count: 0,
            item_count: 0,
            total_tiles: 0,
            source_jar: None,
            core: CoreTextureSlots {
                stone: 0,
                water_still: 0,
                water_flow: 0,
                water_overlay: 0,
                lava_still: 0,
                lava_flow: 0,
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
            item_definitions: HashMap::new(),
            particle_defs: HashMap::new(),
            entity_atlas: EntityTextureAtlas::empty_for_tests(),
            env_textures: EnvironmentTextures::fallback_for_tests(),
            font_sheets: VanillaFontSheets::empty_for_tests(),
            gui_icon_atlas: GuiBlockIconAtlas::empty_for_tests(),
            lang_overrides: HashMap::new(),
            sounds_json_override: None,
            splash_texts: Vec::new(),
        };
        atlas.rebuild_mipmaps();
        atlas
    }

    /// Visible checkerboard placeholder atlas allowing entry into the main menu and world
    /// when no local Minecraft `.jar` is present and online downloads are skipped (F03).
    pub fn placeholder_atlas() -> Self {
        let mut atlas = Self::empty_for_tests();
        let w = atlas.width as usize;
        let ts = TILE_SIZE as usize;
        for y in 0..ts {
            for x in 0..ts {
                let is_magenta = ((x / 4) + (y / 4)) % 2 == 0;
                let px: [u8; 4] = if is_magenta {
                    [200, 72, 200, 255]
                } else {
                    [44, 44, 52, 255]
                };
                let idx = (y * w + x) * 4;
                atlas.rgba[idx..idx + 4].copy_from_slice(&px);
            }
        }
        atlas.total_tiles = 1;
        atlas.rebuild_mipmaps();
        atlas
    }

    /// Return `(width, height)` for a given mip level (`0..ATLAS_MIP_LEVELS`).
    #[inline]
    pub fn mip_level_dims(&self, level: u32) -> (u32, u32) {
        ((self.width >> level).max(1), (self.height >> level).max(1))
    }

    fn default_normal_buffer(width: u32, height: u32) -> Vec<u8> {
        let px_count = (width as usize) * (height as usize);
        let mut buf = Vec::with_capacity(px_count * 4);
        for _ in 0..px_count {
            buf.extend_from_slice(&[128, 128, 255, 255]);
        }
        buf
    }

    fn default_specular_buffer(width: u32, height: u32) -> Vec<u8> {
        let px_count = (width as usize) * (height as usize);
        let mut buf = Vec::with_capacity(px_count * 4);
        for _ in 0..px_count {
            buf.extend_from_slice(&[38, 10, 26, 255]);
        }
        buf
    }

    /// Blit a 16x16 RGBA8 tile into an atlas buffer at `tile_idx`.
    fn blit_tile16(dst_atlas: &mut [u8], atlas_w: usize, tile_idx: u32, tile16: &[u8]) {
        let tx = (tile_idx % ATLAS_COLS) as usize * TILE_SIZE as usize;
        let ty = (tile_idx / ATLAS_COLS) as usize * TILE_SIZE as usize;
        let row_bytes = TILE_SIZE as usize * 4;
        for py in 0..TILE_SIZE as usize {
            let dst = ((ty + py) * atlas_w + tx) * 4;
            let src = py * row_bytes;
            if dst + row_bytes <= dst_atlas.len() && src + row_bytes <= tile16.len() {
                dst_atlas[dst..dst + row_bytes].copy_from_slice(&tile16[src..src + row_bytes]);
            }
        }
    }

    /// Read a 16x16 RGBA8 tile out of an atlas buffer at `tile_idx`.
    fn read_tile16(
        src_atlas: &[u8],
        atlas_w: usize,
        tile_idx: u32,
    ) -> [u8; (TILE_SIZE * TILE_SIZE * 4) as usize] {
        let mut tile16 = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
        let tx = (tile_idx % ATLAS_COLS) as usize * TILE_SIZE as usize;
        let ty = (tile_idx / ATLAS_COLS) as usize * TILE_SIZE as usize;
        let row_bytes = TILE_SIZE as usize * 4;
        for py in 0..TILE_SIZE as usize {
            let src = ((ty + py) * atlas_w + tx) * 4;
            let dst = py * row_bytes;
            if src + row_bytes <= src_atlas.len() {
                tile16[dst..dst + row_bytes].copy_from_slice(&src_atlas[src..src + row_bytes]);
            }
        }
        tile16
    }

    /// W71: Synthesize smart default LabPBR 1.3 normal/AO/height and specular/material maps
    /// for every block/item tile in the atlas using `rc_data::pbr::synthesize_tile_pbr_maps`.
    pub fn rebuild_default_pbr_maps(&mut self) {
        self.normal_rgba = Self::default_normal_buffer(self.width, self.height);
        self.specular_rgba = Self::default_specular_buffer(self.width, self.height);
        let atlas_w = self.width as usize;
        for (key, &tile_idx) in &self.tile_index {
            if !key.starts_with("block/") && !key.starts_with("item/") {
                continue;
            }
            let albedo16 = Self::read_tile16(&self.rgba, atlas_w, tile_idx);
            let (norm16, spec16) = rc_data::pbr::synthesize_tile_pbr_maps(key, &albedo16);
            Self::blit_tile16(&mut self.normal_rgba, atlas_w, tile_idx, &norm16);
            Self::blit_tile16(&mut self.specular_rgba, atlas_w, tile_idx, &spec16);
        }
    }

    /// Rebuild zero-bleed CPU mip levels 1..=4 strictly per 16x16 tile boundary
    /// for Albedo (`rgba`), LabPBR Normal (`normal_rgba`), and LabPBR Specular (`specular_rgba`).
    pub fn rebuild_mipmaps(&mut self) {
        let cols = (self.width / TILE_SIZE) as usize;
        let rows = (self.height / TILE_SIZE) as usize;
        let expected_len = (self.width as usize) * (self.height as usize) * 4;
        if self.normal_rgba.len() != expected_len {
            self.normal_rgba = Self::default_normal_buffer(self.width, self.height);
        }
        if self.specular_rgba.len() != expected_len {
            self.specular_rgba = Self::default_specular_buffer(self.width, self.height);
        }

        let make_levels = || -> Vec<Vec<u8>> {
            (1..ATLAS_MIP_LEVELS)
                .map(|lvl| {
                    let (mw, mh) = self.mip_level_dims(lvl);
                    vec![0u8; (mw * mh * 4) as usize]
                })
                .collect()
        };
        let mut levels = make_levels();
        let mut normal_levels = make_levels();
        let mut specular_levels = make_levels();

        let mut tile16 = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
        let mut norm16 = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
        let mut spec16 = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
        let atlas_w = self.width as usize;

        for row in 0..rows {
            for col in 0..cols {
                let x0 = col * TILE_SIZE as usize;
                let y0 = row * TILE_SIZE as usize;
                let len = (TILE_SIZE as usize) * 4;
                for py in 0..(TILE_SIZE as usize) {
                    let src_off = ((y0 + py) * atlas_w + x0) * 4;
                    let dst_off = py * len;
                    if src_off + len <= self.rgba.len() {
                        tile16[dst_off..dst_off + len]
                            .copy_from_slice(&self.rgba[src_off..src_off + len]);
                        norm16[dst_off..dst_off + len]
                            .copy_from_slice(&self.normal_rgba[src_off..src_off + len]);
                        spec16[dst_off..dst_off + len]
                            .copy_from_slice(&self.specular_rgba[src_off..src_off + len]);
                    }
                }
                let pyr = generate_tile_mip_pyramid(&tile16);
                let norm_pyr = generate_normal_tile_mip_pyramid(&norm16);
                let spec_pyr = generate_specular_tile_mip_pyramid(&spec16);
                for lvl in 1..ATLAS_MIP_LEVELS {
                    let (mw, _) = self.mip_level_dims(lvl);
                    let (src_mip, tile_dim) = pyr.level_slice(lvl);
                    let (src_norm, _) = norm_pyr.level_slice(lvl);
                    let (src_spec, _) = spec_pyr.level_slice(lvl);
                    let td = tile_dim as usize;
                    let mx0 = col * td;
                    let my0 = row * td;
                    let row_bytes = td * 4;
                    let dst_buf = &mut levels[(lvl - 1) as usize];
                    let dst_norm = &mut normal_levels[(lvl - 1) as usize];
                    let dst_spec = &mut specular_levels[(lvl - 1) as usize];
                    for py in 0..td {
                        let s_off = py * row_bytes;
                        let d_off = ((my0 + py) * (mw as usize) + mx0) * 4;
                        if d_off + row_bytes <= dst_buf.len() {
                            dst_buf[d_off..d_off + row_bytes]
                                .copy_from_slice(&src_mip[s_off..s_off + row_bytes]);
                            dst_norm[d_off..d_off + row_bytes]
                                .copy_from_slice(&src_norm[s_off..s_off + row_bytes]);
                            dst_spec[d_off..d_off + row_bytes]
                                .copy_from_slice(&src_spec[s_off..s_off + row_bytes]);
                        }
                    }
                }
            }
        }
        self.mip_levels = levels;
        self.normal_mip_levels = normal_levels;
        self.specular_mip_levels = specular_levels;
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

    pub fn item_definition(&self, item_id: &str) -> Option<&rc_mesh::item_model::ItemDefinition> {
        let short = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
        self.item_definitions.get(short)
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
    pub fn resolve_mc_block_model(
        &self,
        short: &str,
    ) -> Option<rc_mesh::block_model::ResolvedBlockModel> {
        let stem = self
            .blockstate_models
            .get(short)
            .map(String::as_str)
            .unwrap_or(short);
        rc_mesh::block_model::resolve_block_model_chain(stem, |id| {
            let key = id.strip_prefix("minecraft:").unwrap_or(id);
            let key = key.strip_prefix("block/").unwrap_or(key);
            self.raw_block_models.get(key).cloned()
        })
    }

    /// Pre-compile `BlockStateId -> CompiledStateModel` quad cache for all non-standard / non-cube /
    /// tinted / rotated / weighted-variant / multipart blocks from `minecraft.jar` & active resource packs.
    pub fn build_compiled_block_models(
        &self,
        registry: &rc_world::BlockRegistry,
    ) -> std::sync::Arc<rc_world::CompiledBlockModelTable> {
        use rc_mesh::block_model::{ResolvedBlockModel, resolve_block_model_chain};
        use rc_mesh::blockstate::{
            AppliedModelRef, BlockStateDefinition, bake_applied_model_quads,
        };
        use rc_world::{
            BlockShape, BlockStateId, BlockTint, CompiledBlockModelTable, CompiledStateModel,
            PrebakedModelQuad,
        };

        if self.raw_block_models.is_empty() || self.blockstate_defs.is_empty() {
            return std::sync::Arc::new(CompiledBlockModelTable::default());
        }

        let mut resolved_cache: HashMap<String, Option<ResolvedBlockModel>> =
            HashMap::with_capacity(self.raw_block_models.len());
        let mut entries: Vec<Option<CompiledStateModel>> = vec![None; registry.len()];
        let fallback_tile = self.core.stone;

        let resolve_cached = |model_id: &str,
                              cache: &mut HashMap<String, Option<ResolvedBlockModel>>|
         -> Option<ResolvedBlockModel> {
            let norm = model_id.strip_prefix("minecraft:").unwrap_or(model_id);
            let stem = norm.strip_prefix("block/").unwrap_or(norm);
            if let Some(hit) = cache.get(stem) {
                return hit.clone();
            }
            let resolved = resolve_block_model_chain(stem, |id| {
                let k = id.strip_prefix("minecraft:").unwrap_or(id);
                let k = k.strip_prefix("block/").unwrap_or(k);
                self.raw_block_models.get(k).cloned()
            });
            cache.insert(stem.to_owned(), resolved.clone());
            resolved
        };

        let is_simple_unrotated_cube =
            |model: &ResolvedBlockModel, mref: &AppliedModelRef| -> bool {
                if mref.rot_x != 0 || mref.rot_y != 0 || model.elements.len() != 1 {
                    return false;
                }
                let e = &model.elements[0];
                if e.rotation.is_some()
                    || e.from != [0.0, 0.0, 0.0]
                    || e.to != [16.0, 16.0, 16.0]
                    || e.faces.len() != 6
                {
                    return false;
                }
                e.faces.values().all(|f| {
                    f.tintindex.is_none()
                        && f.rotation == 0
                        && f.uv.is_none_or(|uv| uv == [0.0, 0.0, 16.0, 16.0])
                })
            };

        let mut lookup_tile = |tex: &str| -> u32 {
            let norm = tex.strip_prefix("minecraft:").unwrap_or(tex);
            self.tile_index
                .get(norm)
                .or_else(|| {
                    let with_block = format!("block/{norm}");
                    self.tile_index.get(&with_block)
                })
                .copied()
                .unwrap_or(fallback_tile)
        };

        let to_prebaked = |q: rc_mesh::non_cube::TexturedModelQuad| -> PrebakedModelQuad {
            PrebakedModelQuad {
                corners: q.quad.corners,
                normal: q.quad.normal,
                uvs: q.uvs,
                tile_id: q.quad.tile_idx as u16,
                cullface: q.cullface.map(|cf| cf.index() as u8),
                tint_index: q.tint_index,
                ambient_occlusion: q.ambient_occlusion,
            }
        };

        #[allow(clippy::needless_range_loop)]
        for id in 0..registry.len() {
            let props = registry.get(BlockStateId(id as u32));
            if props.shape == BlockShape::Empty || props.is_water || props.is_portal {
                continue;
            }
            let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
            let Some(def) = self.blockstate_defs.get(short) else {
                continue;
            };
            let state_props = props
                .state_properties
                .as_deref()
                .and_then(|s| BlockStateDefinition::parse_property_pairs(s).ok())
                .unwrap_or_default();

            match def {
                BlockStateDefinition::Variants(_) => {
                    let Some(cands) = def.matching_variant_entries(&state_props) else {
                        continue;
                    };
                    if cands.is_empty() {
                        continue;
                    }
                    if cands.len() == 1 {
                        let mref = &cands[0].model_ref;
                        let Some(resolved) = resolve_cached(&mref.model, &mut resolved_cache)
                        else {
                            continue;
                        };
                        // Keep ultra-fast cube mesher for plain opaque single-element untinted full cubes.
                        if props.opaque
                            && props.shape == BlockShape::FullCube
                            && props.tint == BlockTint::None
                            && is_simple_unrotated_cube(&resolved, mref)
                        {
                            continue;
                        }
                        let mut raw_quads = Vec::new();
                        bake_applied_model_quads(&resolved, mref, &mut lookup_tile, &mut raw_quads);
                        if !raw_quads.is_empty() {
                            let baked: Vec<PrebakedModelQuad> =
                                raw_quads.into_iter().map(to_prebaked).collect();
                            entries[id] =
                                Some(CompiledStateModel::Single(std::sync::Arc::from(baked)));
                        }
                    } else {
                        let mut variants: Vec<(u32, std::sync::Arc<[PrebakedModelQuad]>)> =
                            Vec::with_capacity(cands.len());
                        for cand in cands {
                            let Some(resolved) =
                                resolve_cached(&cand.model_ref.model, &mut resolved_cache)
                            else {
                                continue;
                            };
                            let mut raw_quads = Vec::new();
                            bake_applied_model_quads(
                                &resolved,
                                &cand.model_ref,
                                &mut lookup_tile,
                                &mut raw_quads,
                            );
                            if !raw_quads.is_empty() {
                                let baked: Vec<PrebakedModelQuad> =
                                    raw_quads.into_iter().map(to_prebaked).collect();
                                variants.push((cand.weight.max(1), std::sync::Arc::from(baked)));
                            }
                        }
                        if variants.len() == 1 {
                            if let Some((_, baked)) = variants.pop() {
                                entries[id] = Some(CompiledStateModel::Single(baked));
                            }
                        } else if !variants.is_empty() {
                            entries[id] =
                                Some(CompiledStateModel::Weighted(std::sync::Arc::from(variants)));
                        }
                    }
                }
                BlockStateDefinition::Multipart(cases) => {
                    let mut combined = Vec::new();
                    for case in cases {
                        let matched = match &case.when {
                            Some(cond) => cond.matches(&state_props),
                            None => true,
                        };
                        if !matched {
                            continue;
                        }
                        if let Some(first) = case.apply.first() {
                            if let Some(resolved) =
                                resolve_cached(&first.model_ref.model, &mut resolved_cache)
                            {
                                let mut raw_quads = Vec::new();
                                bake_applied_model_quads(
                                    &resolved,
                                    &first.model_ref,
                                    &mut lookup_tile,
                                    &mut raw_quads,
                                );
                                combined.extend(raw_quads.into_iter().map(to_prebaked));
                            }
                        }
                    }
                    if !combined.is_empty() {
                        entries[id] =
                            Some(CompiledStateModel::Single(std::sync::Arc::from(combined)));
                    }
                }
            }
        }

        std::sync::Arc::new(CompiledBlockModelTable::new(entries))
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
            if let Some(stem) = clean
                .strip_prefix("textures/blocks/")
                .and_then(|p| p.strip_suffix(".png"))
            {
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
            if let Some(stem) = clean
                .strip_prefix("textures/items/")
                .and_then(|p| p.strip_suffix(".png"))
            {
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
            if overlaid > 0 {
                self.rebuild_mipmaps();
            }
            return Ok(overlaid);
        }

        if pack_path.is_file() {
            let file = std::fs::File::open(pack_path)
                .map_err(|e| format!("failed to open Bedrock pack {}: {e}", pack_path.display()))?;
            let mut zip = ZipArchive::new(file).map_err(|e| {
                format!("invalid Bedrock .mcpack/.zip {}: {e}", pack_path.display())
            })?;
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
                        const MAX_OVERLAY_PNG_BYTES: usize = 32 * 1024 * 1024;
                        let mut bytes = Vec::new();
                        if std::io::Read::take(&mut zf, (MAX_OVERLAY_PNG_BYTES + 1) as u64)
                            .read_to_end(&mut bytes)
                            .is_ok()
                            && bytes.len() <= MAX_OVERLAY_PNG_BYTES
                        {
                            try_overlay_png(rel, &bytes);
                        }
                    }
                }
            }
            if overlaid > 0 {
                self.rebuild_mipmaps();
            }
            return Ok(overlaid);
        }

        Err(format!(
            "Bedrock resource pack not found: {}",
            pack_path.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::atlas_packer::parse_block_model_json;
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
        let front_lit = parse_block_model_json(
            r#"{ "gui_light": "front", "textures": { "all": "block/stone" } }"#,
        )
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
            kind: AnimatedTileKind::Water,
            frames: vec![[0u8; 1024], [200u8; 1024]],
            frametime_ticks: 2,
            interpolate: true,
            frame_sequence: Vec::new(),
        };
        let mut out = [0u8; 1024];
        strip.sample_rgba(1.0, &mut out); // halfway between frame 0 and frame 1
        assert!((out[0] as i32 - 100).abs() <= 2);
    }

    #[test]
    fn mcmeta_custom_frames_and_per_frame_time_drive_sampling() {
        let raw = r#"{ "animation": { "frametime": 2, "frames": [0, { "index": 2, "time": 4 }, 1] } }"#;
        let (ft, interp, seq) = parse_mcmeta_animation_full(raw);
        assert_eq!(ft, 2);
        assert!(!interp);
        assert_eq!(seq, vec![(0, 2), (2, 4), (1, 2)]);
        let strip = AnimatedTileStrip {
            tile_index: 9,
            kind: AnimatedTileKind::Other,
            frames: vec![[10u8; 1024], [100u8; 1024], [220u8; 1024]],
            frametime_ticks: ft,
            interpolate: interp,
            frame_sequence: seq,
        };
        let mut out = [0u8; 1024];
        strip.sample_rgba(1.0, &mut out);
        assert_eq!(out[0], 10); // t=1 -> entry 0 (frame 0, dur 2)
        strip.sample_rgba(4.0, &mut out);
        assert_eq!(out[0], 220); // t=4 -> entry 1 (frame 2, dur 4, [2..6))
        strip.sample_rgba(7.0, &mut out);
        assert_eq!(out[0], 100); // t=7 -> entry 2 (frame 1, dur 2, [6..8))
    }
}

#[cfg(test)]
mod block_audit_tests {
    use super::*;
    use rc_world::{BlockStateId, World};

    #[test]
    fn audit_all_registered_blocks_mesh_and_textures() {
        let mut reg = rc_world::BlockRegistry::bootstrap_vanilla_subset();
        let jar_path = std::env::var_os("RUSTCRAFT_TEST_JAR")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let jar = jar_path.as_path();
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
                            if matches!(
                                short,
                                "air"
                                    | "cave_air"
                                    | "void_air"
                                    | "barrier"
                                    | "light"
                                    | "structure_void"
                                    | "moving_piston"
                                    | "bubble_column"
                            ) {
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
                let models_with_bounds = atlas
                    .block_models
                    .values()
                    .filter(|m| m.bounds_min.is_some())
                    .count();
                assert_eq!(
                    atlas.infer_shape_from_model_bounds("lantern"),
                    Some(rc_world::BlockShape::Lantern)
                );
                assert_eq!(
                    atlas.infer_shape_from_model_bounds("flower_pot"),
                    Some(rc_world::BlockShape::Lantern)
                );
                println!(
                    "[26.4.1 JSON ELEMENTS AUDIT] {models_with_bounds}/{} official models carry parsed elements bounds",
                    atlas.block_models.len()
                );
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
            let short = reg
                .get(st)
                .name
                .strip_prefix("minecraft:")
                .unwrap_or(&reg.get(st).name);
            if reg.get(st).shape != rc_world::BlockShape::Empty
                && !rc_mesh::is_dynamic_block_entity_only_name(short)
            {
                assert!(
                    verts > 0,
                    "Block id={id} ({}) emitted 0 vertices!",
                    reg.get(st).name
                );
                total_quads += verts / 4;
            }
            meshed_ok += 1;
        }
        println!(
            "[BLOCK AUDIT] Meshed {meshed_ok}/{} registered blocks cleanly -> {total_quads} total quads",
            reg.len() - 1
        );
    }
}

#[cfg(test)]
mod w11_mipmap_tests {
    use super::*;

    #[test]
    fn mipmap_pyramid_preserves_cutout_alpha_coverage_and_zero_bleed() {
        // Build a 16x16 cutout leaf tile: checkerboard of opaque bright green (40, 200, 40, 255)
        // and fully transparent black (0, 0, 0, 0).
        let mut tile = [0u8; 16 * 16 * 4];
        for y in 0..16usize {
            for x in 0..16usize {
                let off = (y * 16 + x) * 4;
                if (x + y) % 2 == 0 {
                    tile[off] = 40;
                    tile[off + 1] = 200;
                    tile[off + 2] = 40;
                    tile[off + 3] = 255;
                }
            }
        }
        let pyr = generate_tile_mip_pyramid(&tile);
        assert_eq!(pyr.level1.len(), 8 * 8 * 4);
        assert_eq!(pyr.level2.len(), 4 * 4 * 4);
        assert_eq!(pyr.level3.len(), 2 * 2 * 4);
        assert_eq!(pyr.level4.len(), 4);

        // Zero transparent-black bleed & cutout alpha coverage preservation across mip levels 1..=4
        for (lvl, px) in [
            (1usize, pyr.level1.as_slice()),
            (2, pyr.level2.as_slice()),
            (3, pyr.level3.as_slice()),
            (4, pyr.level4.as_slice()),
        ] {
            assert!(
                px[1] >= 185,
                "mip level {lvl} green channel bled toward black: {}",
                px[1]
            );
            assert!(
                px[3] >= 128,
                "mip level {lvl} cutout alpha collapsed: {}",
                px[3]
            );
        }
    }
}

#[cfg(test)]
mod w21_entity_atlas_tests {
    use super::*;

    #[test]
    fn empty_for_tests_has_valid_16x16_entity_atlas() {
        let atlas = VanillaAtlas::empty_for_tests();
        assert_eq!(atlas.entity_atlas.width, 16);
        assert_eq!(atlas.entity_atlas.height, 16);
        assert_eq!(atlas.entity_atlas.rgba.len(), 16 * 16 * 4);
        assert!(atlas.entity_atlas.is_empty());
    }

    #[test]
    fn entity_atlas_packer_packs_without_overlap_and_preserves_pixels() {
        let images = vec![
            (
                "entity/creeper/creeper".to_owned(),
                64,
                32,
                vec![0x22u8; 64 * 32 * 4],
            ),
            (
                "entity/player/wide/steve".to_owned(),
                64,
                64,
                vec![0x55u8; 64 * 64 * 4],
            ),
            (
                "entity/player/slim/alex".to_owned(),
                64,
                64,
                vec![0x77u8; 64 * 64 * 4],
            ),
            (
                "entity/chest/normal".to_owned(),
                64,
                64,
                vec![0x99u8; 64 * 64 * 4],
            ),
            (
                "entity/spider_eyes".to_owned(),
                64,
                32,
                vec![0xEEu8; 64 * 32 * 4],
            ),
        ];
        let atlas = EntityTextureAtlas::pack_entries(images, 256);
        assert_eq!(atlas.width, 256);
        assert_eq!(atlas.height, 256);
        assert_eq!(atlas.len(), 5);

        let rects: Vec<EntityAtlasRect> = atlas.rects.values().copied().collect();
        for i in 0..rects.len() {
            let a = rects[i];
            assert!(a.px_x + a.px_w <= atlas.width);
            assert!(a.px_y + a.px_h <= atlas.height);
            for b in &rects[(i + 1)..] {
                let sep = a.px_x + a.px_w <= b.px_x
                    || b.px_x + b.px_w <= a.px_x
                    || a.px_y + a.px_h <= b.px_y
                    || b.px_y + b.px_h <= a.px_y;
                assert!(sep, "overlapping packed rects: {a:?} vs {b:?}");
            }
        }

        let steve = atlas.rect("entity/player/wide/steve").expect("steve rect");
        let off = ((steve.px_y as usize) * (atlas.width as usize) + (steve.px_x as usize)) * 4;
        assert_eq!(&atlas.rgba[off..off + 4], &[0x55, 0x55, 0x55, 0x55]);
        let uv0 = steve.normalized_uv(atlas.width, atlas.height, 0.0, 0.0);
        assert!((uv0[0] - steve.px_x as f32 / atlas.width as f32).abs() < 1e-6);
        assert!((uv0[1] - steve.px_y as f32 / atlas.height as f32).abs() < 1e-6);
    }

    #[test]
    fn entity_zip_path_normalization_covers_legacy_and_26_4_1_equipment() {
        assert_eq!(
            entity_texture_key_from_zip_path(
                "assets/minecraft/textures/entity/creeper/creeper.png"
            )
            .as_deref(),
            Some("entity/creeper/creeper")
        );
        assert_eq!(
            entity_texture_key_from_zip_path(
                "assets/minecraft/textures/entity/equipment/humanoid/diamond.png"
            )
            .as_deref(),
            Some("entity/equipment/humanoid/diamond")
        );
        assert_eq!(
            entity_texture_key_from_zip_path(
                "assets/minecraft/textures/models/armor/diamond_layer_1.png"
            )
            .as_deref(),
            Some("models/armor/diamond_layer_1")
        );
        assert_eq!(
            entity_texture_key_from_zip_path("assets/minecraft/textures/block/stone.png"),
            None
        );
    }

    #[test]
    fn w24_legacy_skin_64x32_upgrade_and_lru_pool() {
        let mut src = vec![0u8; 64 * 32 * 4];
        let rl_idx = (20 * 64 + 4) * 4;
        src[rl_idx..rl_idx + 4].copy_from_slice(&[255, 10, 20, 255]);
        let ra_idx = (20 * 64 + 44) * 4;
        src[ra_idx..ra_idx + 4].copy_from_slice(&[10, 20, 255, 255]);

        let upgraded = upgrade_legacy_skin_64x32_to_64x64(&src);
        assert_eq!(upgraded.len(), 64 * 64 * 4);
        let ll_idx = (52 * 64 + 23) * 4;
        assert_eq!(&upgraded[ll_idx..ll_idx + 4], &[255, 10, 20, 255]);
        let la_idx = (52 * 64 + 39) * 4;
        assert_eq!(&upgraded[la_idx..la_idx + 4], &[10, 20, 255, 255]);

        let slots = vec![
            EntityAtlasRect {
                px_x: 0,
                px_y: 0,
                px_w: 64,
                px_h: 64,
            },
            EntityAtlasRect {
                px_x: 64,
                px_y: 0,
                px_w: 64,
                px_h: 64,
            },
        ];
        let mut pool = DynamicSkinPool::new(slots, Vec::new(), Vec::new(), Vec::new());
        let u1 = [1u8; 16];
        let u2 = [2u8; 16];
        let u3 = [3u8; 16];
        let (r1, ev1) = pool.allocate_skin(u1).unwrap();
        assert_eq!(r1.px_x, 0);
        assert!(ev1.is_none());
        let (r2, ev2) = pool.allocate_skin(u2).unwrap();
        assert_eq!(r2.px_x, 64);
        assert!(ev2.is_none());
        let (r3, ev3) = pool.allocate_skin(u3).unwrap();
        assert_eq!(r3.px_x, 0);
        assert_eq!(ev3.as_deref(), Some(dynamic_skin_atlas_key(u1).as_str()));
    }

    #[test]
    fn metadata_snapshot_preserves_f18_item_definitions() {
        let mut atlas = VanillaAtlas::empty_for_tests();
        let def = rc_mesh::item_model::parse_item_definition_json(
            r#"{"model":{"type":"minecraft:model","model":"minecraft:item/crossbow"}}"#,
        )
        .unwrap();
        atlas.item_definitions.insert("crossbow".to_owned(), def);
        let snap = atlas.metadata_snapshot();
        assert!(snap.item_definition("minecraft:crossbow").is_some());
        assert!(snap.item_definition("crossbow").is_some());
    }
}
