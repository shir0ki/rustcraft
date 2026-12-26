//! Public `SoundEngine` facade: listener tracking, music director, subtitles, and SFX dispatch.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};

use rc_assets::source::AssetObjectIndex;
use crate::settings::{AudioSettings, SoundCategory};
use crate::vanilla_sounds::{BlockSoundGroup, BlockSoundKind};

use super::dsp::linear_attenuation;
use super::registry::{
    MusicContext, SoundEvent, discover_vanilla_audio, event_folder_name, jukebox_disc_by_name,
    map_data_category, note_block_instrument_event, note_block_pitch,
};
use super::worker::{AUDIO_CMD_QUEUE_CAPACITY, AudioCmd, JUKEBOX_MAX_DIST, spawn_audio_worker};

pub struct SoundEngine {
    tx: Option<SyncSender<AudioCmd>>,
    sfx_map: HashMap<SoundEvent, Vec<PathBuf>>,
    pub sound_registry: rc_data::sounds::SoundRegistry,
    pub object_index: AssetObjectIndex,
    assets_root: PathBuf,
    sounds_root: PathBuf,
    pub music_tracks: Vec<PathBuf>,
    pub sfx_count: usize,
    pub music_enabled: bool,
    pub settings: AudioSettings,
    listener_pos: [f32; 3],
    listener_right: [f32; 3],
    listener_forward: [f32; 3],
    underwater: bool,
    elytra_active: bool,
    active_biome_ambient: Option<String>,
    // N35 (v204): Situational music director state
    music_ctx: Option<MusicContext>,
    music_silence_timer: f32,
    music_track_playing_flag: Arc<AtomicBool>,
    /// R55 (v55): Human-readable title of the currently playing background music track.
    pub current_music_track: Option<String>,
    // N36 (v205): Active jukebox blocks (for music ducking)
    active_jukeboxes: HashMap<[i32; 3], String>,
    // N38 (v207): Pending translated 3D subtitles drained into `SubtitleOverlayState` each frame
    pending_subtitles: Vec<(String, [f32; 3])>,
    rng: u64,
}

impl SoundEngine {
    /// Discover local vanilla OGG/WAV sounds, `assets/indexes/*.json` hash objects, and
    /// `assets/minecraft/sounds.json`, then start the non-blocking `rc-audio` playback thread
    /// (gracefully degrading to a silent no-op consumer if no audio device is present).
    pub fn init() -> Self {
        let assets_root = rc_assets::source::unified_assets_root();
        let sounds_root = assets_root.join("sounds");
        let object_index = AssetObjectIndex::discover(&assets_root);

        let sound_registry = [
            assets_root.join("minecraft").join("sounds.json"),
            sounds_root.join("sounds.json"),
            assets_root.join("sounds.json"),
        ]
        .into_iter()
        .chain(object_index.resolve("minecraft/sounds.json"))
        .find_map(|p| fs::read_to_string(p).ok())
        .and_then(|raw| rc_data::sounds::SoundRegistry::parse_sounds_json(&raw).ok())
        .unwrap_or_default();

        let (sfx_map, music_tracks) = discover_vanilla_audio();
        let sfx_count: usize = sfx_map.values().map(Vec::len).sum::<usize>() + sound_registry.len();
        let music_track_playing_flag = Arc::new(AtomicBool::new(false));
        let music_flag_worker = Arc::clone(&music_track_playing_flag);

        let (tx, rx) = mpsc::sync_channel::<AudioCmd>(AUDIO_CMD_QUEUE_CAPACITY);
        let spawn_ok = spawn_audio_worker(rx, music_flag_worker);

        Self {
            tx: if spawn_ok { Some(tx) } else { None },
            sfx_map,
            sound_registry,
            object_index,
            assets_root,
            sounds_root,
            music_tracks,
            sfx_count,
            music_enabled: true,
            settings: AudioSettings::default(),
            listener_pos: [0.0, 0.0, 0.0],
            listener_right: [1.0, 0.0, 0.0],
            listener_forward: [0.0, 0.0, -1.0],
            underwater: false,
            elytra_active: false,
            active_biome_ambient: None,
            music_ctx: None,
            music_silence_timer: 0.5,
            music_track_playing_flag,
            current_music_track: None,
            active_jukeboxes: HashMap::new(),
            pending_subtitles: Vec::new(),
            rng: 0x517C_C1B7_2722_0A95,
        }
    }

    /// Non-blocking bounded send: drops commands when the channel is full to prevent OOM
    /// or frame stalls under heavy SFX bursts.
    #[inline]
    fn try_send_cmd(&self, cmd: AudioCmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(cmd);
        }
    }

    /// N39 (v208) / P2-F9-02: Safely teardown & recreate the audio output device
    /// (hot-plug / `F3+S` / `F3+T`), resetting main-thread loop flags so continuous loops
    /// automatically restart on the next tick.
    pub fn reload_device(&mut self) {
        self.underwater = false;
        self.elytra_active = false;
        self.active_biome_ambient = None;
        self.active_jukeboxes.clear();
        self.try_send_cmd(AudioCmd::ReloadDevice);
    }

    /// P0-F10-01: Stop all world-scoped loops & spatial voices on dimension change / disconnect.
    pub fn stop_all_world_loops(&mut self) {
        self.underwater = false;
        self.elytra_active = false;
        self.active_biome_ambient = None;
        self.active_jukeboxes.clear();
        self.pending_subtitles.clear();
        self.try_send_cmd(AudioCmd::StopAllWorldLoops);
    }

    /// N38 (v207): Resolve & translate the `sounds.json` `"subtitle"` key for `event_id` via `i18n::t`.
    pub fn subtitle_for_event(&self, event_id: &str) -> Option<String> {
        let key = self.sound_registry.subtitle_key(event_id)?;
        let translated = rc_config::i18n::t(key);
        if !translated.is_empty() && translated != key {
            Some(translated)
        } else {
            // Human-readable fallback if lang pack does not contain the subtitle key
            let clean = key
                .strip_prefix("subtitles.")
                .unwrap_or(key)
                .replace(['.', '_'], " ");
            Some(clean)
        }
    }

    /// F29 (v109): Fallback subtitle label for local `SoundEvent` emitters played via `play_at`.
    pub fn subtitle_for_local_event(event: SoundEvent) -> Option<&'static str> {
        match event {
            SoundEvent::BreakStone
            | SoundEvent::BreakWood
            | SoundEvent::BreakGrass
            | SoundEvent::BreakSand
            | SoundEvent::BreakGlass => Some("方块破坏"),
            SoundEvent::PlaceBlock => Some("方块放置"),
            SoundEvent::StepStone
            | SoundEvent::StepWood
            | SoundEvent::StepGrass
            | SoundEvent::StepSand => Some("脚步声"),
            SoundEvent::ChestOpen => Some("箱子打开"),
            SoundEvent::ChestClose => Some("箱子关闭"),
            SoundEvent::LevelUp => Some("升级"),
            SoundEvent::Eat => Some("进食"),
            SoundEvent::Drink => Some("饮用"),
            SoundEvent::Splash => Some("水花飞溅"),
            SoundEvent::Hurt => Some("生物受伤"),
            SoundEvent::UiClick => None,
        }
    }

    /// N38 (v207): Drain queued translated 3D subtitles into `SubtitleOverlayState`.
    pub fn drain_subtitles(&mut self) -> Vec<(String, [f32; 3])> {
        std::mem::take(&mut self.pending_subtitles)
    }

    /// N34 (v203): Update live 3D audio listener transform (`pos`, `right`, `forward`) and
    /// underwater low-pass/loop state each frame.
    pub fn set_listener(
        &mut self,
        pos: [f32; 3],
        right: [f32; 3],
        forward: [f32; 3],
        underwater: bool,
    ) {
        self.listener_pos = pos;
        self.listener_right = right;
        self.listener_forward = forward;
        let underwater_changed = self.underwater != underwater;
        self.underwater = underwater;
        let (left_ear, right_ear) = self.ear_positions();
        let underwater_loop_path = if underwater && underwater_changed {
            self.resolve_event_path("minecraft:ambient.underwater.loop")
        } else {
            None
        };
        self.active_jukeboxes.retain(|pos_b, _| {
            let em = [
                pos_b[0] as f32 + 0.5,
                pos_b[1] as f32 + 0.5,
                pos_b[2] as f32 + 0.5,
            ];
            linear_attenuation(pos, em, JUKEBOX_MAX_DIST, false) > 0.001
        });
        self.try_send_cmd(AudioCmd::UpdateListener {
            pos,
            left_ear,
            right_ear,
            underwater,
            underwater_loop_path,
        });
    }

    /// N37 (v206): Apply updated 10-channel mixer volumes & 3D settings live across all active sinks.
    pub fn apply_settings(&mut self, cfg: &AudioSettings) {
        self.settings = cfg.clone();
        self.try_send_cmd(AudioCmd::UpdateVolumes(cfg.clone()));
    }

    fn ear_positions(&self) -> ([f32; 3], [f32; 3]) {
        let ear_half = if self.settings.audio_device_idx == 1 {
            0.35
        } else {
            0.25
        };
        let p = self.listener_pos;
        let r = self.listener_right;
        let f = self.listener_forward;
        let fwd_bias = if self.settings.audio_device_idx == 1 {
            0.04
        } else {
            0.0
        };
        (
            [
                p[0] - r[0] * ear_half + f[0] * fwd_bias,
                p[1] - r[1] * ear_half + f[1] * fwd_bias,
                p[2] - r[2] * ear_half + f[2] * fwd_bias,
            ],
            [
                p[0] + r[0] * ear_half + f[0] * fwd_bias,
                p[1] + r[1] * ear_half + f[1] * fwd_bias,
                p[2] + r[2] * ear_half + f[2] * fwd_bias,
            ],
        )
    }

    fn next_rng(&mut self) -> u64 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng
    }

    /// N31 (v200): Resolve a `SoundRegistry` resource path (e.g. `dig/stone1` or
    /// `minecraft:sounds/dig/stone1.ogg`) across both:
    /// 1. Direct flat layout (`assets/sounds/minecraft/<path>.ogg`, `assets/sounds/<path>.ogg`)
    /// 2. Official hashed object index (`assets/indexes/<ver>.json` -> `assets/objects/<hh>/<hash>`)
    pub fn resolve_sound_file(&self, resource_path: &str) -> Option<PathBuf> {
        let mut norm = resource_path
            .strip_prefix("minecraft:")
            .unwrap_or(resource_path)
            .trim_start_matches('/');
        if let Some(stripped) = norm.strip_prefix("sounds/") {
            norm = stripped;
        }
        if let Some(stripped) = norm.strip_suffix(".ogg").or_else(|| norm.strip_suffix(".wav")) {
            norm = stripped;
        }
        for ext in ["ogg", "wav"] {
            let direct_mc = self
                .sounds_root
                .join("minecraft")
                .join(format!("{norm}.{ext}"));
            if direct_mc.is_file() {
                return Some(direct_mc);
            }
            let direct_flat = self.sounds_root.join(format!("{norm}.{ext}"));
            if direct_flat.is_file() {
                return Some(direct_flat);
            }
            let mc_assets = self
                .assets_root
                .join("minecraft")
                .join("sounds")
                .join(format!("{norm}.{ext}"));
            if mc_assets.is_file() {
                return Some(mc_assets);
            }
        }
        let vpath = format!("minecraft/sounds/{norm}.ogg");
        if let Some(obj) = self.object_index.resolve(&vpath) {
            return Some(obj);
        }
        None
    }

    /// Merge resource-pack `assets/minecraft/sounds.json` overlays into the active `SoundRegistry`.
    #[allow(dead_code)]
    pub fn merge_sounds_json(&mut self, json: &str) {
        if let Ok(()) = self.sound_registry.merge_sounds_json(json) {
            self.sfx_count = self.sfx_map.values().map(Vec::len).sum::<usize>()
                + self.sound_registry.len();
        }
    }

    fn resolve_event_path(&mut self, event_id: &str) -> Option<PathBuf> {
        let seed = self.next_rng();
        let resolved = self.sound_registry.resolve_sound_event(event_id, seed)?;
        self.resolve_sound_file(&resolved.resource_path)
    }

    /// N32 (v201) + N34 (v203) + N37/N38: Play a server-routed `Sound` / `SoundEntity` packet with
    /// exact linear 3D attenuation (`16 * max(volume, 1.0)`, thunder `>= 1000` global), live
    /// category-gain mixing, and translated subtitle queuing.
    #[allow(clippy::too_many_arguments)]
    pub fn play_server_sound(
        &mut self,
        event_id: &str,
        category: SoundCategory,
        emitter: Option<[f32; 3]>,
        entity_id: Option<i32>,
        volume: f32,
        pitch: f32,
        seed: u64,
        fixed_range: Option<f32>,
    ) -> bool {
        if !volume.is_finite() || volume <= 0.0 || !pitch.is_finite() || pitch <= 0.0 {
            return false;
        }
        let emitter = emitter.filter(|p| p.iter().all(|v| v.is_finite()));
        let fixed_range = fixed_range.filter(|r| r.is_finite() && *r > 0.0);
        let global_audible = volume >= 1000.0;
        let max_dist = fixed_range.unwrap_or_else(|| 16.0 * volume.max(1.0));
        // F29 (v109): Queue directional 3D subtitles before hardware/audio-file checks so
        // accessibility subtitles still render in headless or muted-device environments.
        if let Some(pos) = emitter {
            let att = linear_attenuation(self.listener_pos, pos, max_dist, global_audible);
            if att > 0.001 {
                if self.pending_subtitles.len() < 64 {
                    if let Some(sub) = self.subtitle_for_event(event_id) {
                        self.pending_subtitles.push((sub, pos));
                    }
                }
            } else {
                return true;
            }
        }
        if self.tx.is_none() {
            return false;
        }
        let gain = self.settings.category_gain(category);
        if gain <= 0.001 || volume <= 0.001 {
            return false;
        }
        let Some(resolved) = self.sound_registry.resolve_sound_event(event_id, seed) else {
            return false;
        };
        let Some(path) = self.resolve_sound_file(&resolved.resource_path) else {
            return false;
        };
        let raw_pitch = resolved.pitch * pitch;
        let final_pitch = if raw_pitch.is_finite() {
            raw_pitch.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let raw_vol = if global_audible {
            resolved.volume
        } else {
            resolved.volume * volume.min(1.0)
        };
        let base_vol = if raw_vol.is_finite() {
            raw_vol.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Some(pos) = emitter {
            let att = linear_attenuation(self.listener_pos, pos, max_dist, global_audible);
            if att <= 0.001 {
                return true;
            }
            if self.settings.directional_audio {
                let (left_ear, right_ear) = self.ear_positions();
                self.try_send_cmd(AudioCmd::PlaySfx3D {
                    path,
                    base_vol,
                    max_dist,
                    global_audible,
                    pitch: final_pitch,
                    stream: resolved.stream,
                    category,
                    event_id: event_id.to_owned(),
                    entity_id,
                    emitter: pos,
                    listener_pos: self.listener_pos,
                    left_ear,
                    right_ear,
                });
                return true;
            }
            self.try_send_cmd(AudioCmd::PlaySfx {
                path,
                base_vol: (base_vol * att).clamp(0.0, 1.0),
                pitch: final_pitch,
                stream: resolved.stream,
                category,
                event_id: event_id.to_owned(),
                apply_lpf: category != SoundCategory::Ui,
            });
            return true;
        }
        self.try_send_cmd(AudioCmd::PlaySfx {
            path,
            base_vol,
            pitch: final_pitch,
            stream: resolved.stream,
            category,
            event_id: event_id.to_owned(),
            apply_lpf: category != SoundCategory::Ui,
        });
        true
    }

    /// N32 (v201): Update live 3D position for any active `SoundEntity` following `entity_id`.
    pub fn update_entity_sound_pos(&self, entity_id: i32, emitter: [f32; 3]) {
        if self.tx.is_some() {
            let (left_ear, right_ear) = self.ear_positions();
            self.try_send_cmd(AudioCmd::UpdateEntityPos {
                entity_id,
                emitter,
                listener_pos: self.listener_pos,
                left_ear,
                right_ear,
            });
        }
    }

    /// N32 (v201) / P1-F9-01: Handle `StopSound (0x71)` packet by optional category and/or sound
    /// event name, keeping main-thread active loop flags synchronized with the worker.
    pub fn stop_sounds(&mut self, category: Option<SoundCategory>, sound_name: Option<&str>) {
        let norm_target = sound_name
            .map(|n| n.trim().strip_prefix("minecraft:").unwrap_or(n.trim()));
        let cat_matches = |c: SoundCategory| {
            category.is_none_or(|req| req == SoundCategory::Master || req == c)
        };
        if cat_matches(SoundCategory::Records)
            && norm_target.is_none_or(|t| t == "music_disc" || t.starts_with("music_disc."))
        {
            self.active_jukeboxes.clear();
        }
        if cat_matches(SoundCategory::Music)
            && norm_target.is_none_or(|t| t == "music" || t.starts_with("music."))
        {
            self.current_music_track = None;
        }
        if cat_matches(SoundCategory::Players)
            && norm_target.is_none_or(|t| t == "item.elytra.flying")
        {
            self.elytra_active = false;
        }
        if cat_matches(SoundCategory::Ambient) {
            if let Some(ref cur) = self.active_biome_ambient {
                let cn = cur.strip_prefix("minecraft:").unwrap_or(cur);
                if norm_target.is_none_or(|t| cn == t) {
                    self.active_biome_ambient = None;
                }
            }
        }
        self.try_send_cmd(AudioCmd::StopSounds {
            category,
            sound_name: sound_name.map(str::to_owned),
        });
    }

    /// N33 (v202): Play a full 19-material `BlockSoundGroup` sound (`Break`/`Step`/`Place`/`Hit`/`Fall`).
    pub fn play_block_sound(
        &mut self,
        group: BlockSoundGroup,
        kind: BlockSoundKind,
        pos: [f32; 3],
    ) {
        let seed = self.next_rng();
        let jitter = (((seed % 1000) as f32) / 1000.0) * 2.0 - 1.0; // [-1.0, +1.0)
        let (vol, pitch) = match kind {
            BlockSoundKind::Break => (1.0, 0.80 + jitter * 0.06),
            BlockSoundKind::Place => (1.0, 0.82 + jitter * 0.06),
            BlockSoundKind::Step => (0.15, 1.0 + jitter * 0.07),
            BlockSoundKind::Hit => (0.25, 0.52 + jitter * 0.05),
            BlockSoundKind::Fall => (0.50, 0.75 + jitter * 0.05),
        };
        let cat = match kind {
            BlockSoundKind::Step | BlockSoundKind::Fall => SoundCategory::Players,
            _ => SoundCategory::Blocks,
        };
        let event_id = group.event_id(kind);
        if self.play_server_sound(event_id, cat, Some(pos), None, vol, pitch, seed, None) {
            return;
        }
        self.play_at(group.fallback_sfx(kind), pos);
    }

    /// N33 (v202): Modulate `minecraft:item.elytra.flying` wind sound volume & pitch in real time.
    pub fn update_elytra_wind(&mut self, gliding: bool, speed_bps: f32) {
        if self.tx.is_none() {
            return;
        }
        if !gliding {
            if self.elytra_active {
                self.elytra_active = false;
                self.try_send_cmd(AudioCmd::UpdateElytraWind {
                    active: false,
                    base_vol: 0.0,
                    pitch: 1.0,
                    path: None,
                });
            }
            return;
        }
        if !speed_bps.is_finite() {
            return;
        }
        let norm_speed = (speed_bps / 32.0).clamp(0.0, 1.5);
        let base_vol = (norm_speed * norm_speed * 0.65).clamp(0.0, 0.85);
        let pitch = (0.75 + norm_speed * 0.55).clamp(0.7, 1.55);
        let eff = base_vol * self.settings.category_gain(SoundCategory::Players);
        if eff <= 0.001 {
            if self.elytra_active {
                self.elytra_active = false;
                self.try_send_cmd(AudioCmd::UpdateElytraWind {
                    active: false,
                    base_vol: 0.0,
                    pitch: 1.0,
                    path: None,
                });
            }
            return;
        }
        let path = if !self.elytra_active {
            self.resolve_event_path("minecraft:item.elytra.flying")
        } else {
            None
        };
        self.elytra_active = true;
        self.try_send_cmd(AudioCmd::UpdateElytraWind {
            active: true,
            base_vol,
            pitch,
            path,
        });
    }

    /// N34 (v203): Start or switch the continuous Nether biome ambient loop (`ambient.<biome>.loop`).
    pub fn set_biome_ambient_loop(&mut self, event_id: Option<&str>) {
        let target = event_id.map(str::to_owned);
        if self.active_biome_ambient == target {
            return;
        }
        self.active_biome_ambient = target.clone();
        let path = target.as_deref().and_then(|ev| self.resolve_event_path(ev));
        self.try_send_cmd(AudioCmd::SetBiomeAmbientLoop {
            event_id: target,
            path,
            base_vol: 0.42,
        });
    }

    /// N34 (v203): Play a 3D ambient one-shot (`ambient.cave`, Nether biome `additions`).
    pub fn play_ambient_3d(&mut self, event_id: &str, pos: [f32; 3], volume: f32, pitch: f32) {
        let seed = self.next_rng();
        let _ = self.play_server_sound(
            event_id,
            SoundCategory::Ambient,
            Some(pos),
            None,
            volume,
            pitch,
            seed,
            None,
        );
    }

    /// R55 (v55): Format a music resource file path into a clean display track name.
    pub fn format_music_track_name(path: &Path, ctx: &MusicContext) -> String {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let looks_like_sha1 = stem.len() == 40 && stem.bytes().all(|b| b.is_ascii_hexdigit());
        if stem.is_empty() || looks_like_sha1 {
            return match ctx {
                MusicContext::Menu => "Menu Soundtrack".to_owned(),
                MusicContext::Creative => "Creative Soundtrack".to_owned(),
                MusicContext::Underwater => "Underwater Ambience".to_owned(),
                MusicContext::OverworldBiome(_) => "Overworld Soundtrack".to_owned(),
                MusicContext::Nether(_) => "Nether Soundtrack".to_owned(),
                MusicContext::EndDragon => "End Boss Theme".to_owned(),
                MusicContext::End => "The End Soundtrack".to_owned(),
            };
        }
        let mut words = Vec::new();
        for part in stem.split(|c: char| c == '_' || c == '-' || c.is_whitespace()) {
            if part.is_empty() {
                continue;
            }
            let mut chars = part.chars();
            if let Some(first) = chars.next() {
                let mut w = String::new();
                for u in first.to_uppercase() {
                    w.push(u);
                }
                w.push_str(chars.as_str());
                words.push(w);
            }
        }
        if words.is_empty() {
            "Background Music".to_owned()
        } else {
            words.join(" ")
        }
    }

    /// R55 (v55): Currently playing background music track name, or `None` when stopped/muted.
    pub fn active_music_track(&self) -> Option<&str> {
        if !self.music_enabled
            || self.settings.is_music_muted()
            || !self.music_track_playing_flag.load(Ordering::Relaxed)
        {
            return None;
        }
        self.current_music_track.as_deref()
    }

    /// N35 (v204): Step the situational streaming OGG music director every frame.
    pub fn step_music_director(&mut self, dt: f32, ctx: MusicContext) {
        if !self.music_enabled || self.settings.is_music_muted() {
            self.current_music_track = None;
            return;
        }
        let ctx_changed = self.music_ctx.as_ref() != Some(&ctx);
        if ctx_changed {
            let was_menu = self.music_ctx.as_ref() == Some(&MusicContext::Menu);
            self.music_ctx = Some(ctx.clone());
            self.current_music_track = None;
            self.try_send_cmd(AudioCmd::FadeOutMusic { fade_secs: 2.0 });
            if ctx == MusicContext::Menu {
                self.music_silence_timer = 0.2;
            } else if was_menu {
                self.music_silence_timer = 3.5;
            } else {
                self.music_silence_timer = 2.2;
            }
            return;
        }

        if !self.active_jukeboxes.is_empty()
            || self.music_track_playing_flag.load(Ordering::Relaxed)
        {
            return;
        }

        self.music_silence_timer -= dt;
        if self.music_silence_timer > 0.0 {
            return;
        }

        let primary_ev = ctx.sound_event_id();
        let path = self
            .resolve_event_path(primary_ev)
            .or_else(|| {
                if matches!(ctx, MusicContext::OverworldBiome(_)) {
                    self.resolve_event_path("minecraft:music.game")
                } else {
                    None
                }
            })
            .or_else(|| {
                if self.music_tracks.is_empty() {
                    None
                } else {
                    let idx = (self.next_rng() as usize) % self.music_tracks.len();
                    Some(self.music_tracks[idx].clone())
                }
            });

        if let Some(track_path) = path {
            let formatted = Self::format_music_track_name(&track_path, &ctx);
            if self.tx.is_some() {
                self.try_send_cmd(AudioCmd::PlayMusicTrack {
                    path: track_path,
                    fade_secs: 1.5,
                });
                self.current_music_track = Some(formatted);
            }
        } else {
            self.current_music_track = None;
        }

        let r = ((self.next_rng() >> 16) & 0xFFFF) as f32 / 65535.0;
        let base_delay = match ctx {
            MusicContext::Menu => 1.0 + r * 3.0,
            MusicContext::EndDragon => 0.5,
            _ => 120.0 + r * 180.0,
        };
        let freq_mult = match self.settings.music_frequency {
            0 => 0.5,
            2 => 1.75,
            _ => 1.0,
        };
        self.music_silence_timer = (base_delay * freq_mult).max(0.5);
    }

    /// Start a 64-block 3D streaming Jukebox disc strictly from the dynamic `minecraft:jukebox_song`
    /// registry resource name synced during Configuration.
    pub fn play_jukebox(&mut self, block_pos: [i32; 3], song_name: &str) -> Option<&'static str> {
        let disc = jukebox_disc_by_name(song_name)?;
        let path = self.resolve_event_path(disc.sound_event);
        let rec_audible = self.settings.category_gain(SoundCategory::Records) > 0.001;
        if rec_audible {
            self.active_jukeboxes
                .insert(block_pos, disc.display_name.to_owned());
        }
        let jb_pos = [
            block_pos[0] as f32 + 0.5,
            block_pos[1] as f32 + 0.5,
            block_pos[2] as f32 + 0.5,
        ];
        if linear_attenuation(self.listener_pos, jb_pos, JUKEBOX_MAX_DIST, false) > 0.001 {
            self.pending_subtitles
                .push((format!("唱片播放: {}", disc.display_name), jb_pos));
        }
        if let (true, true, Some(p)) = (rec_audible, self.tx.is_some(), path) {
            let (left_ear, right_ear) = self.ear_positions();
            self.try_send_cmd(AudioCmd::PlayJukebox {
                block_pos,
                event_id: disc.sound_event.to_owned(),
                path: p,
                base_vol: 1.0,
                listener_pos: self.listener_pos,
                left_ear,
                right_ear,
            });
        }
        Some(disc.display_name)
    }

    /// N36 (v205): Stop an active Jukebox at `block_pos`.
    pub fn stop_jukebox(&mut self, block_pos: [i32; 3]) {
        self.active_jukeboxes.remove(&block_pos);
        self.try_send_cmd(AudioCmd::StopJukebox { block_pos });
    }

    /// N36 (v205): Play a Note Block with any of the 16 vanilla instruments and `0..=24` semitone
    /// pitch formula `2.0_f32.powf((note as f32 - 12.0) / 12.0)`.
    pub fn play_note_block(&mut self, block_pos: [i32; 3], instrument_id: u8, note: u8) {
        let pitch = note_block_pitch(note);
        let event_id = note_block_instrument_event(instrument_id);
        let pos = [
            block_pos[0] as f32 + 0.5,
            block_pos[1] as f32 + 0.5,
            block_pos[2] as f32 + 0.5,
        ];
        let seed = self.next_rng();
        if !self.play_server_sound(
            event_id,
            SoundCategory::Records,
            Some(pos),
            None,
            3.0,
            pitch,
            seed,
            Some(48.0),
        ) {
            self.play_at(SoundEvent::UiClick, pos);
        }
    }

    /// Play any Vanilla `sounds.json` sound event by resource location.
    pub fn play_vanilla_event(&mut self, event_id: &str, emitter: Option<[f32; 3]>) -> bool {
        let seed = self.next_rng();
        let cat = map_data_category(rc_data::sounds::classify_sound_event(event_id));
        self.play_server_sound(event_id, cat, emitter, None, 1.0, 1.0, seed, None)
    }

    pub fn play(&mut self, event: SoundEvent) {
        if self.tx.is_none() {
            return;
        }
        let cat_gain = self.settings.category_gain(event.category());
        if cat_gain <= 0.001 {
            return;
        }
        let r = self.next_rng();
        let Some(path) = self
            .sfx_map
            .get(&event)
            .filter(|l| !l.is_empty())
            .map(|l| l[(r as usize) % l.len()].clone())
        else {
            return;
        };
        let base_vol = match event {
            SoundEvent::StepStone
            | SoundEvent::StepWood
            | SoundEvent::StepGrass
            | SoundEvent::StepSand => 0.35,
            SoundEvent::UiClick => 0.45,
            SoundEvent::Eat | SoundEvent::Drink => 0.55,
            _ => 0.72,
        };
        let pitch = 0.92 + (((r >> 16) & 0xFF) as f32 / 255.0) * 0.16;
        self.try_send_cmd(AudioCmd::PlaySfx {
            path,
            base_vol,
            pitch,
            stream: false,
            category: event.category(),
            event_id: event_folder_name(event).to_owned(),
            apply_lpf: event.category() != SoundCategory::Ui,
        });
    }

    /// Play a Vanilla SFX at a 3D world position using real-time binaural HRTF panning.
    pub fn play_at(&mut self, event: SoundEvent, emitter: [f32; 3]) {
        if let Some(sub) = Self::subtitle_for_local_event(event) {
            if linear_attenuation(self.listener_pos, emitter, 16.0, false) > 0.001 {
                self.pending_subtitles.push((sub.to_owned(), emitter));
            }
        }
        if !self.settings.directional_audio {
            self.play(event);
            return;
        }
        if self.tx.is_none() {
            return;
        }
        let cat_gain = self.settings.category_gain(event.category());
        if cat_gain <= 0.001 {
            return;
        }
        let r = self.next_rng();
        let Some(path) = self
            .sfx_map
            .get(&event)
            .filter(|l| !l.is_empty())
            .map(|l| l[(r as usize) % l.len()].clone())
        else {
            return;
        };
        let base_vol = match event {
            SoundEvent::StepStone
            | SoundEvent::StepWood
            | SoundEvent::StepGrass
            | SoundEvent::StepSand => 0.42,
            SoundEvent::UiClick => 0.45,
            SoundEvent::Eat | SoundEvent::Drink => 0.58,
            _ => 0.80,
        };
        let pitch = 0.92 + (((r >> 16) & 0xFF) as f32 / 255.0) * 0.16;
        let (left_ear, right_ear) = self.ear_positions();
        self.try_send_cmd(AudioCmd::PlaySfx3D {
            path,
            base_vol,
            max_dist: 16.0,
            global_audible: false,
            pitch,
            stream: false,
            category: event.category(),
            event_id: event_folder_name(event).to_owned(),
            entity_id: None,
            emitter,
            listener_pos: self.listener_pos,
            left_ear,
            right_ear,
        });
    }

    pub fn toggle_music(&mut self) -> bool {
        if let Some(tx) = &self.tx {
            if matches!(
                tx.try_send(AudioCmd::ToggleMusic),
                Err(TrySendError::Disconnected(_))
            ) {
                self.tx = None;
                return self.music_enabled;
            }
        }
        self.music_enabled = !self.music_enabled;
        self.music_enabled
    }
}

#[cfg(test)]
mod resolve_sound_file_tests {
    use super::*;

    #[test]
    fn resolve_sound_file_strips_duplicate_sounds_prefix_and_ogg_suffix() {
        let tmp = std::env::temp_dir().join("rc_audio_resolve_test");
        let ogg_dir = tmp.join("minecraft").join("sounds").join("dig");
        let _ = fs::create_dir_all(&ogg_dir);
        let ogg_path = ogg_dir.join("stone1.ogg");
        let _ = fs::write(&ogg_path, b"OggS");

        let engine = SoundEngine {
            tx: None,
            sfx_map: HashMap::new(),
            sound_registry: rc_data::sounds::SoundRegistry::default(),
            object_index: AssetObjectIndex::default(),
            assets_root: tmp.clone(),
            sounds_root: tmp.join("sounds"),
            music_tracks: Vec::new(),
            sfx_count: 0,
            music_enabled: false,
            settings: AudioSettings::default(),
            listener_pos: [0.0; 3],
            listener_right: [1.0, 0.0, 0.0],
            listener_forward: [0.0, 0.0, -1.0],
            underwater: false,
            elytra_active: false,
            active_biome_ambient: None,
            music_ctx: None,
            music_silence_timer: 0.0,
            music_track_playing_flag: Arc::new(AtomicBool::new(false)),
            current_music_track: None,
            active_jukeboxes: HashMap::new(),
            pending_subtitles: Vec::new(),
            rng: 1,
        };

        assert_eq!(
            engine.resolve_sound_file("minecraft:sounds/dig/stone1.ogg"),
            Some(ogg_path.clone())
        );
        assert_eq!(engine.resolve_sound_file("dig/stone1"), Some(ogg_path));
        let _ = fs::remove_dir_all(&tmp);
    }
}
