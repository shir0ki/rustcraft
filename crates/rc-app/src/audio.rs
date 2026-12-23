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

use rodio::{Decoder, OutputStream, Sink, SpatialSink};
use crate::settings::{AudioSettings, SoundCategory};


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

enum AudioCmd {
    PlaySfx(PathBuf, f32, f32),
    PlaySfx3D {
        path: PathBuf,
        vol: f32,
        pitch: f32,
        emitter: [f32; 3],
        left_ear: [f32; 3],
        right_ear: [f32; 3],
    },
    SetMusicVolume(f32),
    ToggleMusic,
}

pub struct SoundEngine {
    tx: Option<Sender<AudioCmd>>,
    sfx_map: HashMap<SoundEvent, Vec<PathBuf>>,
    pub sound_registry: rc_data::sounds::SoundRegistry,
    sounds_root: PathBuf,
    pub music_tracks: Vec<PathBuf>,
    pub sfx_count: usize,
    pub music_enabled: bool,
    pub settings: AudioSettings,
    listener_pos: [f32; 3],
    listener_right: [f32; 3],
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
                const MAX_ACTIVE_VOICES: usize = 24;
                let music_sink = Sink::try_new(&stream_handle).ok();
                let mut active_sinks: Vec<Sink> = Vec::with_capacity(MAX_ACTIVE_VOICES);
                let mut active_spatial: Vec<SpatialSink> = Vec::with_capacity(MAX_ACTIVE_VOICES);
                let mut music_on = true;
                let mut track_idx = 0usize;

                if let (Some(sink), Some(first)) = (&music_sink, music_list.first()) {
                    sink.set_volume(0.28);
                    enqueue_file(sink, first);
                    track_idx = 1;
                }

                loop {
                    active_sinks.retain(|s| !s.empty());
                    active_spatial.retain(|s| !s.empty());
                    match rx.recv_timeout(std::time::Duration::from_secs(2)) {
                        Ok(AudioCmd::PlaySfx(path, vol, pitch)) => {
                            let vol = vol.clamp(0.0, 1.0);
                            if vol > 0.001 && active_sinks.len() + active_spatial.len() < MAX_ACTIVE_VOICES {
                                if let Ok(sink) = Sink::try_new(&stream_handle) {
                                    sink.set_volume(vol);
                                    sink.set_speed(pitch);
                                    enqueue_file(&sink, &path);
                                    if !sink.empty() {
                                        active_sinks.push(sink);
                                    }
                                }
                            }
                        }
                        Ok(AudioCmd::PlaySfx3D { path, vol, pitch, emitter, left_ear, right_ear }) => {
                            let vol = vol.clamp(0.0, 1.0);
                            if vol > 0.001 && active_sinks.len() + active_spatial.len() < MAX_ACTIVE_VOICES {
                                if let Ok(file) = File::open(&path) {
                                    if let Ok(source) = Decoder::new(BufReader::new(file)) {
                                        if let Ok(sink) = SpatialSink::try_new(&stream_handle, emitter, left_ear, right_ear) {
                                            sink.set_volume(vol);
                                            sink.set_speed(pitch);
                                            sink.append(source);
                                            active_spatial.push(sink);
                                        }
                                    }
                                }
                            }
                        }
                        Ok(AudioCmd::SetMusicVolume(vol)) => {
                            if let Some(sink) = &music_sink {
                                sink.set_volume(vol.clamp(0.0, 1.0));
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

        let sounds_root = crate::game_assets::unified_assets_root().join("sounds");
        let sound_registry = [
            sounds_root.join("sounds.json"),
            crate::game_assets::unified_assets_root().join("sounds.json"),
        ]
        .into_iter()
        .find_map(|p| fs::read_to_string(p).ok())
        .and_then(|raw| rc_data::sounds::SoundRegistry::parse_sounds_json(&raw).ok())
        .unwrap_or_default();

        Self {
            tx: if spawn_ok { Some(tx) } else { None },
            sfx_map,
            sound_registry,
            sounds_root,
            music_tracks,
            sfx_count,
            music_enabled: true,
            settings: AudioSettings::default(),
            listener_pos: [0.0, 0.0, 0.0],
            listener_right: [1.0, 0.0, 0.0],
            rng: 0x517C_C1B7_2722_0A95,
        }
    }

    /// Update live 3D audio listener transform from the player camera each frame.
    pub fn set_listener(&mut self, pos: [f32; 3], right: [f32; 3]) {
        self.listener_pos = pos;
        self.listener_right = right;
    }

    /// Apply updated Vanilla Music & Sounds + 3D Directional Audio settings live.
    pub fn apply_settings(&mut self, cfg: &AudioSettings) {
        self.settings = cfg.clone();
        let music_vol = 0.28 * self.settings.category_gain(SoundCategory::Music);
        if let Some(tx) = &self.tx {
            let _ = tx.send(AudioCmd::SetMusicVolume(music_vol));
        }
    }

    /// Resolve and play any Vanilla `sounds.json` sound event (e.g. `minecraft:block.stone.break`)
    /// respecting the user's per-category volume sliders and optional 3D spatial positioning.
    #[allow(dead_code)]
    pub fn play_vanilla_event(&mut self, event_id: &str, emitter: Option<[f32; 3]>) -> bool {
        let Some(tx) = &self.tx else { return false };
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let Some(resolved) = self.sound_registry.resolve_sound_event(event_id, self.rng) else {
            return false;
        };
        let cat = match rc_data::sounds::classify_sound_event(event_id) {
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
        };
        let gain = self.settings.category_gain(cat);
        if gain <= 0.001 {
            return false;
        }
        let rel = resolved
            .resource_path
            .strip_prefix("minecraft:sounds/")
            .or_else(|| resolved.resource_path.strip_prefix("sounds/"))
            .unwrap_or(&resolved.resource_path);
        let path = self.sounds_root.join(rel);
        if !path.is_file() {
            return false;
        }
        let vol = (resolved.volume * gain).clamp(0.0, 1.0);
        let pitch = resolved.pitch.clamp(0.5, 2.0);
        if let Some(pos) = emitter {
            if self.settings.directional_audio {
                let ear_half = 0.20;
                let left_ear = [
                    self.listener_pos[0] - self.listener_right[0] * ear_half,
                    self.listener_pos[1] - self.listener_right[1] * ear_half,
                    self.listener_pos[2] - self.listener_right[2] * ear_half,
                ];
                let right_ear = [
                    self.listener_pos[0] + self.listener_right[0] * ear_half,
                    self.listener_pos[1] + self.listener_right[1] * ear_half,
                    self.listener_pos[2] + self.listener_right[2] * ear_half,
                ];
                let _ = tx.send(AudioCmd::PlaySfx3D {
                    path,
                    vol,
                    pitch,
                    emitter: pos,
                    left_ear,
                    right_ear,
                });
                return true;
            }
        }
        let _ = tx.send(AudioCmd::PlaySfx(path, vol, pitch));
        true
    }

    pub fn play(&mut self, event: SoundEvent) {
        let gain = self.settings.category_gain(event.category());
        if gain <= 0.001 {
            return;
        }
        let Some(tx) = &self.tx else { return };
        let Some(list) = self.sfx_map.get(&event) else { return };
        if list.is_empty() {
            return;
        }
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let idx = ((self.rng >> 32) as usize) % list.len();
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let r = ((self.rng >> 40) as f32) / ((1u32 << 24) as f32);

        let (base_vol, pitch) = match event {
            SoundEvent::StepStone | SoundEvent::StepWood | SoundEvent::StepGrass | SoundEvent::StepSand => {
                (0.24, 0.90 + r * 0.20)
            }
            SoundEvent::UiClick | SoundEvent::LevelUp => (0.50, 1.0),
            SoundEvent::ChestOpen | SoundEvent::ChestClose => (0.48, 0.94 + r * 0.12),
            _ => (0.55, 0.88 + r * 0.24),
        };
        let _ = tx.send(AudioCmd::PlaySfx(list[idx].clone(), base_vol * gain, pitch));
    }

    /// Play a world-space sound using real 3D Spatial Audio (rodio::SpatialSink) when
    /// `directional_audio` is enabled, or distance-attenuated stereo when disabled.
    pub fn play_at(&mut self, event: SoundEvent, emitter: [f32; 3]) {
        let gain = self.settings.category_gain(event.category());
        if gain <= 0.001 {
            return;
        }
        let dx = emitter[0] - self.listener_pos[0];
        let dy = emitter[1] - self.listener_pos[1];
        let dz = emitter[2] - self.listener_pos[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        // Vanilla Minecraft 16-block rolloff radius
        let atten = (1.0 - dist / 16.0).clamp(0.0, 1.0);
        if atten <= 0.005 {
            return;
        }
        let Some(tx) = &self.tx else { return };
        let Some(list) = self.sfx_map.get(&event) else { return };
        if list.is_empty() {
            return;
        }
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let idx = ((self.rng >> 32) as usize) % list.len();
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        let r = ((self.rng >> 40) as f32) / ((1u32 << 24) as f32);

        let (base_vol, pitch) = match event {
            SoundEvent::StepStone | SoundEvent::StepWood | SoundEvent::StepGrass | SoundEvent::StepSand => {
                (0.24, 0.90 + r * 0.20)
            }
            SoundEvent::ChestOpen | SoundEvent::ChestClose => (0.48, 0.94 + r * 0.12),
            _ => (0.55, 0.88 + r * 0.24),
        };
        if self.settings.directional_audio {
            // Stereo ear separation scaled for crisp headphone/speaker 3D panning
            let ear_half = if self.settings.audio_device_idx == 1 { 0.35 } else { 0.22 };
            let rlen = (self.listener_right[0] * self.listener_right[0]
                + self.listener_right[1] * self.listener_right[1]
                + self.listener_right[2] * self.listener_right[2])
                .sqrt()
                .max(1e-4);
            let rx = (self.listener_right[0] / rlen) * ear_half;
            let ry = (self.listener_right[1] / rlen) * ear_half;
            let rz = (self.listener_right[2] / rlen) * ear_half;
            let left_ear = [self.listener_pos[0] - rx, self.listener_pos[1] - ry, self.listener_pos[2] - rz];
            let right_ear = [self.listener_pos[0] + rx, self.listener_pos[1] + ry, self.listener_pos[2] + rz];
            // rodio::SpatialSink applies its own distance attenuation; avoid double-attenuating.
            let vol = (base_vol * gain).clamp(0.0, 1.0);
            let _ = tx.send(AudioCmd::PlaySfx3D {
                path: list[idx].clone(),
                vol,
                pitch,
                emitter,
                left_ear,
                right_ear,
            });
        } else {
            let vol = (base_vol * gain * atten).clamp(0.0, 1.0);
            let _ = tx.send(AudioCmd::PlaySfx(list[idx].clone(), vol, pitch));
        }
    }

    pub fn toggle_music(&mut self) -> bool {
        if let Some(tx) = &self.tx {
            if tx.send(AudioCmd::ToggleMusic).is_err() {
                self.tx = None;
                return self.music_enabled;
            }
        }
        self.music_enabled = !self.music_enabled;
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
