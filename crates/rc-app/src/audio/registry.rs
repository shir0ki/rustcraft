//! Sound events, music contexts, jukebox discs, note blocks, and vanilla audio discovery.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::settings::SoundCategory;

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum SoundEvent {
    BreakStone,
    BreakWood,
    BreakGrass,
    BreakSand,
    BreakGlass,
    StepStone,
    StepWood,
    StepGrass,
    StepSand,
    PlaceBlock,
    ChestOpen,
    ChestClose,
    LevelUp,
    Eat,
    Drink,
    UiClick,
    Splash,
    Hurt,
}

impl SoundEvent {
    pub fn category(self) -> SoundCategory {
        match self {
            SoundEvent::BreakStone
            | SoundEvent::BreakWood
            | SoundEvent::BreakGrass
            | SoundEvent::BreakSand
            | SoundEvent::BreakGlass
            | SoundEvent::PlaceBlock
            | SoundEvent::ChestOpen
            | SoundEvent::ChestClose => SoundCategory::Blocks,
            SoundEvent::StepStone
            | SoundEvent::StepWood
            | SoundEvent::StepGrass
            | SoundEvent::StepSand
            | SoundEvent::LevelUp
            | SoundEvent::Eat
            | SoundEvent::Drink
            | SoundEvent::Splash
            | SoundEvent::Hurt => SoundCategory::Players,
            SoundEvent::UiClick => SoundCategory::Ui,
        }
    }
}

/// Map Java Edition `SoundSource (0..=9)` wire enum to client `SoundCategory`.
pub fn sound_category_from_proto(source_id: i32) -> SoundCategory {
    match source_id {
        1 => SoundCategory::Music,
        2 => SoundCategory::Records,
        3 => SoundCategory::Weather,
        4 => SoundCategory::Blocks,
        5 => SoundCategory::Hostile,
        6 => SoundCategory::Neutral,
        7 => SoundCategory::Players,
        8 => SoundCategory::Ambient,
        9 => SoundCategory::Ui,
        _ => SoundCategory::Master,
    }
}

pub(super) fn map_data_category(cat: rc_data::sounds::SoundCategory) -> SoundCategory {
    match cat {
        rc_data::sounds::SoundCategory::Music => SoundCategory::Music,
        rc_data::sounds::SoundCategory::Records => SoundCategory::Records,
        rc_data::sounds::SoundCategory::Weather => SoundCategory::Weather,
        rc_data::sounds::SoundCategory::Blocks => SoundCategory::Blocks,
        rc_data::sounds::SoundCategory::Hostile => SoundCategory::Hostile,
        rc_data::sounds::SoundCategory::Neutral => SoundCategory::Neutral,
        rc_data::sounds::SoundCategory::Players => SoundCategory::Players,
        rc_data::sounds::SoundCategory::Ambient => SoundCategory::Ambient,
        rc_data::sounds::SoundCategory::Master | rc_data::sounds::SoundCategory::Voice => {
            SoundCategory::Ui
        }
    }
}

/// N35 (v204): Situational music playback context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MusicContext {
    Menu,
    Creative,
    Underwater,
    OverworldBiome(String),
    Nether(String),
    EndDragon,
    End,
}

impl MusicContext {
    pub fn sound_event_id(&self) -> &'static str {
        match self {
            MusicContext::Menu => "minecraft:music.menu",
            MusicContext::Creative => "minecraft:music.creative",
            MusicContext::Underwater => "minecraft:music.under_water",
            MusicContext::OverworldBiome(b) => {
                let short = b.strip_prefix("minecraft:").unwrap_or(b.as_str());
                match short {
                    "cherry_grove" => "minecraft:music.overworld.cherry_grove",
                    "deep_dark" => "minecraft:music.overworld.deep_dark",
                    "lush_caves" => "minecraft:music.overworld.lush_caves",
                    "frozen_peaks" => "minecraft:music.overworld.frozen_peaks",
                    "jagged_peaks" => "minecraft:music.overworld.jagged_peaks",
                    "snowy_slopes" => "minecraft:music.overworld.snowy_slopes",
                    "grove" => "minecraft:music.overworld.grove",
                    "pale_garden" => "minecraft:music.overworld.pale_garden",
                    "meadow" => "minecraft:music.overworld.meadow",
                    "dripstone_caves" => "minecraft:music.overworld.dripstone_caves",
                    "stony_peaks" => "minecraft:music.overworld.stony_peaks",
                    "swamp" | "mangrove_swamp" => "minecraft:music.overworld.swamp",
                    "jungle" | "sparse_jungle" | "bamboo_jungle" => {
                        "minecraft:music.overworld.jungle"
                    }
                    "badlands" | "eroded_badlands" | "wooded_badlands" => {
                        "minecraft:music.overworld.badlands"
                    }
                    "desert" => "minecraft:music.overworld.desert",
                    "forest" | "birch_forest" | "old_growth_birch_forest" | "flower_forest" => {
                        "minecraft:music.overworld.forest"
                    }
                    _ => "minecraft:music.game",
                }
            }
            MusicContext::Nether(b) => {
                let short = b.strip_prefix("minecraft:").unwrap_or(b.as_str());
                match short {
                    "crimson_forest" => "minecraft:music.nether.crimson_forest",
                    "warped_forest" => "minecraft:music.nether.warped_forest",
                    "soul_sand_valley" => "minecraft:music.nether.soul_sand_valley",
                    "basalt_deltas" => "minecraft:music.nether.basalt_deltas",
                    _ => "minecraft:music.nether.nether_wastes",
                }
            }
            MusicContext::EndDragon => "minecraft:music.dragon",
            MusicContext::End => "minecraft:music.end",
        }
    }
}

/// N36 (v205): Vanilla Jukebox disc metadata.
#[derive(Copy, Clone, Debug)]
pub struct JukeboxDiscInfo {
    pub sound_event: &'static str,
    pub display_name: &'static str,
}

/// Map `LevelEvent 1010` / `JukeboxSong` registry/item IDs to vanilla music disc events & titles.
pub fn jukebox_disc_by_id(record_id: i32) -> Option<JukeboxDiscInfo> {
    if record_id <= 0 {
        return None;
    }
    const DISCS: &[JukeboxDiscInfo] = &[
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.13",
            display_name: "C418 - 13",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.cat",
            display_name: "C418 - cat",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.blocks",
            display_name: "C418 - blocks",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.chirp",
            display_name: "C418 - chirp",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.far",
            display_name: "C418 - far",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.mall",
            display_name: "C418 - mall",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.mellohi",
            display_name: "C418 - mellohi",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.stal",
            display_name: "C418 - stal",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.strad",
            display_name: "C418 - strad",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.ward",
            display_name: "C418 - ward",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.11",
            display_name: "C418 - 11",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.wait",
            display_name: "C418 - wait",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.pigstep",
            display_name: "Lena Raine - Pigstep",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.otherside",
            display_name: "Lena Raine - otherside",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.5",
            display_name: "Samuel Åberg - 5",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.relic",
            display_name: "Aaron Cherof - Relic",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.creator",
            display_name: "Lena Raine - Creator",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.creator_music_box",
            display_name: "Lena Raine - Creator (Music Box)",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.precipice",
            display_name: "Aaron Cherof - Precipice",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.tears",
            display_name: "Amos Roddy - Tears",
        },
        JukeboxDiscInfo {
            sound_event: "minecraft:music_disc.lava_chicken",
            display_name: "Hyper Potions - Lava Chicken",
        },
    ];
    let idx = ((record_id - 1) as usize) % DISCS.len();
    Some(DISCS[idx])
}

/// N36/N40: Vanilla Note Block semitone frequency curve (`0..=24` -> `0.5..=2.0`, `12 -> 1.0`).
#[inline]
pub fn note_block_pitch(note: u8) -> f32 {
    2.0_f32.powf((note.min(24) as f32 - 12.0) / 12.0)
}

/// N36 (v205): Map all 16 Vanilla Note Block instrument IDs (`0..=15`) to sound event IDs.
pub fn note_block_instrument_event(instrument_id: u8) -> &'static str {
    match instrument_id & 0x0F {
        0 => "minecraft:block.note_block.harp",
        1 => "minecraft:block.note_block.basedrum",
        2 => "minecraft:block.note_block.snare",
        3 => "minecraft:block.note_block.hat",
        4 => "minecraft:block.note_block.bass",
        5 => "minecraft:block.note_block.flute",
        6 => "minecraft:block.note_block.bell",
        7 => "minecraft:block.note_block.guitar",
        8 => "minecraft:block.note_block.chime",
        9 => "minecraft:block.note_block.xylophone",
        10 => "minecraft:block.note_block.iron_xylophone",
        11 => "minecraft:block.note_block.cow_bell",
        12 => "minecraft:block.note_block.didgeridoo",
        13 => "minecraft:block.note_block.bit",
        14 => "minecraft:block.note_block.banjo",
        _ => "minecraft:block.note_block.pling",
    }
}

/// Infer the Vanilla Note Block instrument (`0..=15`) from the block underneath.
pub fn note_block_instrument_from_block_below(block_name: &str) -> u8 {
    let s = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
    if s == "gold_block" {
        6 // bell
    } else if s == "clay" {
        5 // flute
    } else if s.contains("wool") {
        7 // guitar
    } else if s == "packed_ice" {
        8 // chime
    } else if s == "bone_block" {
        9 // xylophone
    } else if s == "iron_block" {
        10 // iron_xylophone
    } else if s == "soul_sand" {
        11 // cow_bell
    } else if s == "pumpkin" {
        12 // didgeridoo
    } else if s == "emerald_block" {
        13 // bit
    } else if s == "hay_block" {
        14 // banjo
    } else if s == "glowstone" {
        15 // pling
    } else if s.contains("glass") || s == "sea_lantern" || s == "beacon" {
        3 // hat
    } else if s.contains("sand") || s == "gravel" || s.contains("concrete_powder") {
        2 // snare
    } else if s.contains("planks") || s.contains("log") || s.contains("wood") || s.contains("chest")
    {
        4 // bass
    } else if s.contains("stone")
        || s.contains("deepslate")
        || s.contains("brick")
        || s.contains("obsidian")
        || s.contains("netherrack")
        || s.contains("quartz")
        || s.contains("terracotta")
        || s.contains("concrete")
    {
        1 // basedrum
    } else {
        0 // harp
    }
}

/// Ensure the unified `assets/` directory structure exists and return `(has_jar, sfx_count, music_count)`
/// strictly from the unified directory (never scavenging from external launchers).
pub fn extract_vanilla_assets_to(dest_dir: &Path) -> Result<(bool, usize, usize), String> {
    crate::assets::source::ensure_unified_layout(dest_dir);
    let report = crate::assets::source::verify_game_assets_integrity(dest_dir);
    Ok((report.textures_ok, report.sfx_count, report.music_count))
}

pub(super) fn event_folder_name(ev: SoundEvent) -> &'static str {
    match ev {
        SoundEvent::BreakStone => "dig_stone",
        SoundEvent::BreakWood => "dig_wood",
        SoundEvent::BreakGrass => "dig_grass",
        SoundEvent::BreakSand => "dig_sand",
        SoundEvent::BreakGlass => "dig_glass",
        SoundEvent::StepStone => "step_stone",
        SoundEvent::StepWood => "step_wood",
        SoundEvent::StepGrass => "step_grass",
        SoundEvent::StepSand => "step_sand",
        SoundEvent::PlaceBlock => "place",
        SoundEvent::ChestOpen => "chest_open",
        SoundEvent::ChestClose => "chest_close",
        SoundEvent::LevelUp => "levelup",
        SoundEvent::Eat => "eat",
        SoundEvent::Drink => "drink",
        SoundEvent::UiClick => "ui_click",
        SoundEvent::Splash => "splash",
        SoundEvent::Hurt => "hurt",
    }
}

fn all_sound_events() -> [SoundEvent; 18] {
    [
        SoundEvent::BreakStone,
        SoundEvent::BreakWood,
        SoundEvent::BreakGrass,
        SoundEvent::BreakSand,
        SoundEvent::BreakGlass,
        SoundEvent::StepStone,
        SoundEvent::StepWood,
        SoundEvent::StepGrass,
        SoundEvent::StepSand,
        SoundEvent::PlaceBlock,
        SoundEvent::ChestOpen,
        SoundEvent::ChestClose,
        SoundEvent::LevelUp,
        SoundEvent::Eat,
        SoundEvent::Drink,
        SoundEvent::UiClick,
        SoundEvent::Splash,
        SoundEvent::Hurt,
    ]
}

/// Strictly discover SFX and music ONLY inside the single unified `assets/` directory
/// (`assets/sounds/<event>/`, `assets/sounds/music/`, and `assets/music/`).
/// Never falls back to `.minecraft`, PrismLauncher, or other external folders.
pub(super) fn discover_vanilla_audio() -> (HashMap<SoundEvent, Vec<PathBuf>>, Vec<PathBuf>) {
    let mut sfx: HashMap<SoundEvent, Vec<PathBuf>> = HashMap::new();
    let mut music: Vec<PathBuf> = Vec::new();

    let root = crate::assets::source::unified_assets_root();
    let sounds_dir = root.join("sounds");
    if sounds_dir.is_dir() {
        for ev in all_sound_events() {
            collect_audio_files(
                &sounds_dir.join(event_folder_name(ev)),
                sfx.entry(ev).or_default(),
            );
        }
        collect_audio_files(&sounds_dir.join("music"), &mut music);
    }
    let direct_music = root.join("music");
    if direct_music.is_dir() {
        collect_audio_files(&direct_music, &mut music);
    }

    // Remove empty event entries and map PlaceBlock -> BreakStone if absent.
    sfx.retain(|_, v| !v.is_empty());
    if !sfx.contains_key(&SoundEvent::PlaceBlock) {
        if let Some(stone) = sfx.get(&SoundEvent::BreakStone).cloned() {
            sfx.insert(SoundEvent::PlaceBlock, stone);
        }
    }
    music.sort();
    music.dedup();
    (sfx, music)
}

fn collect_audio_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("ogg" | "wav" | "OGG" | "WAV")
            ) && crate::assets::source::validate_audio_magic(p)
        })
        .collect();
    paths.sort();
    out.extend(paths);
}
