//! Vanilla Minecraft sound & music pack loader + runtime OGG/WAV playback engine.
//!
//! Zero redistribution: dynamically reads sound effects and C418/vanilla music tracks
//! straight from the user's legal local `.minecraft/assets/indexes/*.json` + `objects/`,
//! or from a portable `assets/sounds/` folder extracted via `--extract-assets`.
//! Includes Vanilla pitch randomization (`0.88..1.12`) and material-aware footsteps.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;

use rodio::{Decoder, OutputStream, Sink};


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

enum AudioCmd {
    PlaySfx(PathBuf, f32, f32),
    ToggleMusic,
}

pub struct SoundEngine {
    tx: Option<Sender<AudioCmd>>,
    sfx_map: HashMap<SoundEvent, Vec<PathBuf>>,
    pub music_tracks: Vec<PathBuf>,
    pub sfx_count: usize,
    pub music_enabled: bool,
    rng: u64,
}

impl SoundEngine {
    /// Discover local vanilla OGG/WAV sounds & music and start the non-blocking audio thread.
    pub fn init() -> Self {
        let (sfx_map, music_tracks) = discover_vanilla_audio();
        let sfx_count: usize = sfx_map.values().map(Vec::len).sum();
        let music_list = music_tracks.clone();

        let (tx, rx) = mpsc::channel::<AudioCmd>();
        let spawn_ok = thread::Builder::new()
            .name("rc-audio".to_owned())
            .spawn(move || {
                let Ok((_stream, stream_handle)) = OutputStream::try_default() else {
                    return;
                };
                let music_sink = Sink::try_new(&stream_handle).ok();
                let mut music_on = true;
                let mut track_idx = 0usize;

                if let (Some(sink), Some(first)) = (&music_sink, music_list.first()) {
                    sink.set_volume(0.28);
                    enqueue_file(sink, first);
                    track_idx = 1;
                }

                loop {
                    match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                        Ok(AudioCmd::PlaySfx(path, vol, pitch)) => {
                            if let Ok(sink) = Sink::try_new(&stream_handle) {
                                sink.set_volume(vol);
                                sink.set_speed(pitch);
                                enqueue_file(&sink, &path);
                                sink.detach();
                            }
                        }
                        Ok(AudioCmd::ToggleMusic) => {
                            music_on = !music_on;
                            if let Some(sink) = &music_sink {
                                if music_on {
                                    sink.play();
                                } else {
                                    sink.pause();
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if music_on {
                                if let Some(sink) = &music_sink {
                                    if sink.empty() && !music_list.is_empty() {
                                        let p = &music_list[track_idx % music_list.len()];
                                        enqueue_file(sink, p);
                                        track_idx = track_idx.wrapping_add(1);
                                    }
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .is_ok();

        Self {
            tx: if spawn_ok { Some(tx) } else { None },
            sfx_map,
            music_tracks,
            sfx_count,
            music_enabled: true,
            rng: 0x517C_C1B7_2722_0A95,
        }
    }

    pub fn play(&mut self, event: SoundEvent) {
        let Some(tx) = &self.tx else { return };
        let Some(list) = self.sfx_map.get(&event) else { return };
        if list.is_empty() {
            return;
        }
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let idx = ((self.rng >> 32) as usize) % list.len();
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let r = ((self.rng >> 40) as f32) / ((1u32 << 24) as f32);

        let (vol, pitch) = match event {
            SoundEvent::StepStone | SoundEvent::StepWood | SoundEvent::StepGrass | SoundEvent::StepSand => {
                (0.24, 0.90 + r * 0.20)
            }
            SoundEvent::UiClick | SoundEvent::LevelUp => (0.50, 1.0),
            SoundEvent::ChestOpen | SoundEvent::ChestClose => (0.48, 0.94 + r * 0.12),
            _ => (0.55, 0.88 + r * 0.24),
        };
        let _ = tx.send(AudioCmd::PlaySfx(list[idx].clone(), vol, pitch));
    }

    pub fn toggle_music(&mut self) -> bool {
        self.music_enabled = !self.music_enabled;
        if let Some(tx) = &self.tx {
            let _ = tx.send(AudioCmd::ToggleMusic);
        }
        self.music_enabled
    }
}

fn enqueue_file(sink: &Sink, path: &Path) {
    if let Ok(file) = File::open(path) {
        if let Ok(source) = Decoder::new(BufReader::new(file)) {
            sink.append(source);
        }
    }
}

/// Ensure the unified `assets/` directory structure exists and return `(has_jar, sfx_count, music_count)`
/// strictly from the unified directory (never scavenging from external launchers).
pub fn extract_vanilla_assets_to(dest_dir: &Path) -> Result<(bool, usize, usize), String> {
    crate::game_assets::ensure_unified_layout(dest_dir);
    let report = crate::game_assets::verify_game_assets_integrity(dest_dir);
    Ok((report.textures_ok, report.sfx_count, report.music_count))
}

fn event_folder_name(ev: SoundEvent) -> &'static str {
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
fn discover_vanilla_audio() -> (HashMap<SoundEvent, Vec<PathBuf>>, Vec<PathBuf>) {
    let mut sfx: HashMap<SoundEvent, Vec<PathBuf>> = HashMap::new();
    let mut music: Vec<PathBuf> = Vec::new();

    let root = crate::game_assets::unified_assets_root();
    let sounds_dir = root.join("sounds");
    if sounds_dir.is_dir() {
        for ev in all_sound_events() {
            collect_audio_files(&sounds_dir.join(event_folder_name(ev)), sfx.entry(ev).or_default());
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
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("ogg" | "wav" | "OGG" | "WAV")
            ) && crate::game_assets::validate_audio_magic(p)
        })
        .collect();
    paths.sort();
    out.extend(paths);
}
