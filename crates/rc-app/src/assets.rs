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
    pub dirt: u32,
    pub grass_top: u32,
    pub grass_side: u32,
    pub sand: u32,
    pub oak_log_side: u32,
    pub oak_log_top: u32,
    pub oak_leaves: u32,
    pub water_still: u32,
    pub oak_planks: u32,
    pub cobblestone: u32,
    pub glass: u32,
    pub bedrock: u32,
    pub coal_ore: u32,
    pub iron_ore: u32,
    pub gold_ore: u32,
    pub diamond_ore: u32,
    pub bricks: u32,
    pub crafting_table_side: u32,
    pub crafting_table_top: u32,
    pub torch: u32,
    pub furnace_front: u32,
    pub furnace_side: u32,
    pub furnace_top: u32,
    pub chest: u32,
    pub glowstone: u32,
    pub tall_grass: u32,
    pub poppy: u32,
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
    /// Multi-frame animated tiles parsed from resource packs / JAR `.png.mcmeta` strips.
    pub animated_tiles: Vec<AnimatedTileStrip>,
}

/// Load every vanilla block & item texture from the local Minecraft JAR into a single RGBA8 atlas.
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
    on_progress(1, 1);
    build_fallback_atlas()
}

fn load_from_jar<F: FnMut(usize, usize)>(path: &Path, on_progress: &mut F) -> Result<VanillaAtlas, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;

    let mut block_entries: Vec<String> = Vec::new();
    let mut item_entries: Vec<String> = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name();
        if name.starts_with("assets/minecraft/textures/block/") && name.ends_with(".png") {
            block_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/textures/item/") && name.ends_with(".png") {
            item_entries.push(name.to_owned());
        }
    }
    block_entries.sort();
    item_entries.sort();

    let total_expected = (block_entries.len() + item_entries.len()).max(1).min(u16::MAX as usize);
    let rows = ((total_expected as u32) + ATLAS_COLS - 1) / ATLAS_COLS;
    let width = ATLAS_COLS * TILE_SIZE;
    let height = rows * TILE_SIZE;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let mut index = HashMap::with_capacity(total_expected);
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

    let lookup = |key: &str| index.get(key).copied().unwrap_or(0);
    let core = CoreTextureSlots {
        stone: lookup("block/stone"),
        dirt: lookup("block/dirt"),
        grass_top: lookup("block/grass_block_top"),
        grass_side: lookup("block/grass_block_side"),
        sand: lookup("block/sand"),
        oak_log_side: lookup("block/oak_log"),
        oak_log_top: lookup("block/oak_log_top"),
        oak_leaves: lookup("block/oak_leaves"),
        water_still: lookup("block/water_still"),
        oak_planks: lookup("block/oak_planks"),
        cobblestone: lookup("block/cobblestone"),
        glass: lookup("block/glass"),
        bedrock: lookup("block/bedrock"),
        coal_ore: lookup("block/coal_ore"),
        iron_ore: lookup("block/iron_ore"),
        gold_ore: lookup("block/gold_ore"),
        diamond_ore: lookup("block/diamond_ore"),
        bricks: lookup("block/bricks"),
        crafting_table_side: lookup("block/crafting_table_side"),
        crafting_table_top: lookup("block/crafting_table_top"),
        torch: lookup("block/torch"),
        furnace_front: index.get("block/furnace_front_on").or_else(|| index.get("block/furnace_front")).copied().unwrap_or(0),
        furnace_side: lookup("block/furnace_side"),
        furnace_top: lookup("block/furnace_top"),
        chest: index.get("block/barrel_side").or_else(|| index.get("block/oak_planks")).copied().unwrap_or(0),
        glowstone: lookup("block/glowstone"),
        tall_grass: index.get("block/short_grass").or_else(|| index.get("block/grass")).copied().unwrap_or(0),
        poppy: lookup("block/poppy"),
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
        animated_tiles,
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

fn build_fallback_atlas() -> VanillaAtlas {
    let width = ATLAS_COLS * TILE_SIZE;
    let height = TILE_SIZE;
    let mut rgba = vec![255u8; (width * height * 4) as usize];
    let entries: [(&str, [u8; 4]); 28] = [
        ("block/stone", [133, 138, 145, 255]),
        ("block/dirt", [125, 87, 56, 255]),
        ("block/grass_block_top", [87, 172, 65, 255]),
        ("block/grass_block_side", [110, 118, 60, 255]),
        ("block/sand", [218, 200, 134, 255]),
        ("block/oak_log", [108, 74, 41, 255]),
        ("block/oak_log_top", [150, 115, 72, 255]),
        ("block/oak_leaves", [56, 130, 50, 255]),
        ("block/water_still", [45, 115, 210, 255]),
        ("block/oak_planks", [162, 130, 78, 255]),
        ("block/cobblestone", [128, 128, 128, 255]),
        ("block/glass", [210, 235, 248, 120]),
        ("block/bedrock", [80, 80, 84, 255]),
        ("block/coal_ore", [62, 64, 68, 255]),
        ("block/iron_ore", [168, 138, 118, 255]),
        ("block/gold_ore", [222, 192, 68, 255]),
        ("block/diamond_ore", [88, 218, 224, 255]),
        ("block/bricks", [150, 92, 74, 255]),
        ("block/crafting_table_side", [140, 100, 62, 255]),
        ("block/crafting_table_top", [168, 126, 76, 255]),
        ("block/torch", [255, 200, 72, 255]),
        ("block/furnace_front", [102, 104, 110, 255]),
        ("block/furnace_side", [122, 124, 130, 255]),
        ("block/furnace_top", [116, 118, 124, 255]),
        ("block/barrel_side", [154, 112, 58, 255]),
        ("block/glowstone", [246, 212, 118, 255]),
        ("block/short_grass", [76, 162, 58, 255]),
        ("block/poppy", [218, 48, 48, 255]),
    ];
    let mut tile_index = HashMap::with_capacity(entries.len());
    for (idx, (name, c)) in entries.iter().enumerate() {
        let mut tile = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
        for px in tile.chunks_exact_mut(4) {
            px.copy_from_slice(c);
        }
        blit_tile(&mut rgba, width, idx as u32, &tile);
        tile_index.insert((*name).to_owned(), idx as u32);
    }
    VanillaAtlas {
        width,
        height,
        rgba,
        block_count: 0,
        item_count: 0,
        total_tiles: 28,
        source_jar: None,
        core: CoreTextureSlots {
            stone: 0,
            dirt: 1,
            grass_top: 2,
            grass_side: 3,
            sand: 4,
            oak_log_side: 5,
            oak_log_top: 6,
            oak_leaves: 7,
            water_still: 8,
            oak_planks: 9,
            cobblestone: 10,
            glass: 11,
            bedrock: 12,
            coal_ore: 13,
            iron_ore: 14,
            gold_ore: 15,
            diamond_ore: 16,
            bricks: 17,
            crafting_table_side: 18,
            crafting_table_top: 19,
            torch: 20,
            furnace_front: 21,
            furnace_side: 22,
            furnace_top: 23,
            chest: 24,
            glowstone: 25,
            tall_grass: 26,
            poppy: 27,
        },
        tile_index,
        animated_tiles: vec![build_procedural_water_strip(8)],
    }
}

/// Synthesize an 8-frame Vanilla-style animated `water_still` strip for fallback mode.
fn build_procedural_water_strip(tile_index: u32) -> AnimatedTileStrip {
    let mut frames = Vec::with_capacity(8);
    for f in 0..8usize {
        let mut tile = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
        let phase = (f as f32 / 8.0) * std::f32::consts::TAU;
        for y in 0..TILE_SIZE as usize {
            for x in 0..TILE_SIZE as usize {
                let w = (x as f32 * 0.75 + phase).sin() * 0.5 + (y as f32 * 0.60 - phase).cos() * 0.5;
                let r = (42.0 + w * 14.0).clamp(24.0, 72.0) as u8;
                let g = (112.0 + w * 22.0).clamp(86.0, 152.0) as u8;
                let b = (206.0 + w * 24.0).clamp(176.0, 240.0) as u8;
                let idx = (y * TILE_SIZE as usize + x) * 4;
                tile[idx] = r;
                tile[idx + 1] = g;
                tile[idx + 2] = b;
                tile[idx + 3] = 230;
            }
        }
        frames.push(tile);
    }
    AnimatedTileStrip {
        tile_index,
        frames,
        frametime_ticks: 2,
        interpolate: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
