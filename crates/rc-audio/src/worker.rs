//! Non-blocking `rc-audio` playback thread, LRU SFX cache, and voice management.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source, SpatialSink};

use crate::settings::{AudioSettings, SoundCategory};

use super::dsp::{
    UnderwaterLowPass, linear_attenuation, step_fade_in_progress, step_fade_out_progress,
    unit_sphere_spatial_emitter,
};

const MAX_CACHED_SFX_BYTES: u64 = 256 * 1024;
const MAX_LRU_ENTRIES: usize = 64;
/// N36 (v205): Raised to 64 concurrent voices so dense Note Block orchestras never drop notes.
const MAX_ACTIVE_VOICES: usize = 64;
/// F39 (v119): Cap simultaneous instances of the same sound event to prevent clipping/starvation.
const MAX_CONCURRENT_SAME_EVENT_VOICES: usize = 8;
/// N35 (v204): 16 KB streaming read buffer keeps per-track resident RAM well under 128 KB.
const STREAM_BUF_BYTES: usize = 16 * 1024;
pub const JUKEBOX_MAX_DIST: f32 = 64.0;
/// Bounded command channel capacity preventing unbounded heap growth on SFX bursts.
pub const AUDIO_CMD_QUEUE_CAPACITY: usize = 512;
const MUSIC_BASE_VOL: f32 = 0.28;

pub enum AudioCmd {
    PlaySfx {
        path: PathBuf,
        /// Raw pre-gain base volume (`0.0..=1.0`); multiplied live by `cur_settings.category_gain(category)`.
        base_vol: f32,
        pitch: f32,
        stream: bool,
        category: SoundCategory,
        event_id: String,
        apply_lpf: bool,
    },
    PlaySfx3D {
        path: PathBuf,
        /// Raw pre-gain base volume (`0.0..=1.0`).
        base_vol: f32,
        max_dist: f32,
        global_audible: bool,
        pitch: f32,
        stream: bool,
        category: SoundCategory,
        event_id: String,
        entity_id: Option<i32>,
        emitter: [f32; 3],
        listener_pos: [f32; 3],
        left_ear: [f32; 3],
        right_ear: [f32; 3],
    },
    UpdateListener {
        pos: [f32; 3],
        left_ear: [f32; 3],
        right_ear: [f32; 3],
        underwater: bool,
        underwater_loop_path: Option<PathBuf>,
    },
    UpdateEntityPos {
        entity_id: i32,
        emitter: [f32; 3],
        listener_pos: [f32; 3],
        left_ear: [f32; 3],
        right_ear: [f32; 3],
    },
    StopSounds {
        category: Option<SoundCategory>,
        sound_name: Option<String>,
    },
    UpdateElytraWind {
        active: bool,
        base_vol: f32,
        pitch: f32,
        path: Option<PathBuf>,
    },
    SetBiomeAmbientLoop {
        event_id: Option<String>,
        path: Option<PathBuf>,
        base_vol: f32,
    },
    PlayMusicTrack {
        path: PathBuf,
        fade_secs: f32,
    },
    FadeOutMusic {
        fade_secs: f32,
    },
    /// N37 (v206): Real-time 10-channel mixer update across all active sinks.
    UpdateVolumes(AudioSettings),
    ToggleMusic,
    PlayJukebox {
        block_pos: [i32; 3],
        event_id: String,
        path: PathBuf,
        base_vol: f32,
        listener_pos: [f32; 3],
        left_ear: [f32; 3],
        right_ear: [f32; 3],
    },
    StopJukebox {
        block_pos: [i32; 3],
    },
    /// P0-F10-01: Stop all world-scoped loops (jukeboxes, elytra, underwater, biome ambient, fading sinks).
    StopAllWorldLoops,
    /// N39 (v208): Hot-plug / `F3+S` / `F3+T` safe `OutputStream` teardown & rebuild.
    ReloadDevice,
}

struct ActiveVoice {
    category: SoundCategory,
    event_id: String,
    base_vol: f32,
    sink: Sink,
}

struct ActiveSpatialVoice {
    category: SoundCategory,
    event_id: String,
    entity_id: Option<i32>,
    emitter: [f32; 3],
    base_vol: f32,
    max_dist: f32,
    global_audible: bool,
    sink: SpatialSink,
}

struct ActiveJukebox {
    block_pos: [i32; 3],
    event_id: String,
    emitter: [f32; 3],
    base_vol: f32,
    sink: SpatialSink,
}

struct FadingSink {
    sink: Sink,
    start_vol: f32,
    elapsed: f32,
    duration: f32,
}

/// N31 (v200): LRU cache for `< 256 KB` high-frequency short SFX stored as `Arc<[u8]>`.
struct SfxLruCache {
    entries: HashMap<PathBuf, (u64, Arc<[u8]>)>,
    tick: u64,
}

impl SfxLruCache {
    fn new() -> Self {
        Self {
            entries: HashMap::with_capacity(MAX_LRU_ENTRIES),
            tick: 0,
        }
    }

    fn get_or_load(&mut self, path: &Path, force_stream: bool) -> Option<Arc<[u8]>> {
        if force_stream {
            return None;
        }
        self.tick = self.tick.wrapping_add(1);
        if let Some((last_used, data)) = self.entries.get_mut(path) {
            *last_used = self.tick;
            return Some(Arc::clone(data));
        }
        let meta = fs::metadata(path).ok()?;
        if meta.len() == 0 || meta.len() >= MAX_CACHED_SFX_BYTES {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let arc: Arc<[u8]> = Arc::from(bytes.into_boxed_slice());
        if self.entries.len() >= MAX_LRU_ENTRIES {
            if let Some(evict_key) = self
                .entries
                .iter()
                .min_by_key(|(_, (t, _))| *t)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&evict_key);
            }
        }
        self.entries
            .insert(path.to_path_buf(), (self.tick, Arc::clone(&arc)));
        Some(arc)
    }
}

/// N39 (v208): Encapsulates all mutable audio-thread state so hot-plug device teardown and
/// headless no-audio-device fallback are completely atomic and leak-free.
struct AudioWorkerState {
    output: Option<(OutputStream, OutputStreamHandle)>,
    underwater_flag: Arc<AtomicBool>,
    cur_settings: AudioSettings,
    cur_listener_pos: [f32; 3],
    music_on: bool,
    music_sink: Option<Sink>,
    current_music_path: Option<PathBuf>,
    music_fade_in: Option<(f32, f32)>,
    fading_sinks: Vec<FadingSink>,
    elytra_sink: Option<(f32, Sink)>,
    underwater_sink: Option<(f32, Sink)>,
    biome_ambient_sink: Option<(String, f32, Sink)>,
    active_sinks: Vec<ActiveVoice>,
    active_spatial: Vec<ActiveSpatialVoice>,
    active_jukeboxes: Vec<ActiveJukebox>,
    lru: SfxLruCache,
    consecutive_stream_errors: u8,
}

impl AudioWorkerState {
    fn new() -> Self {
        Self {
            output: OutputStream::try_default().ok(),
            underwater_flag: Arc::new(AtomicBool::new(false)),
            cur_settings: AudioSettings::default(),
            cur_listener_pos: [0.0; 3],
            music_on: true,
            music_sink: None,
            current_music_path: None,
            music_fade_in: None,
            fading_sinks: Vec::new(),
            elytra_sink: None,
            underwater_sink: None,
            biome_ambient_sink: None,
            active_sinks: Vec::with_capacity(MAX_ACTIVE_VOICES),
            active_spatial: Vec::with_capacity(MAX_ACTIVE_VOICES),
            active_jukeboxes: Vec::new(),
            lru: SfxLruCache::new(),
            consecutive_stream_errors: 0,
        }
    }

    #[inline]
    fn handle(&self) -> Option<&OutputStreamHandle> {
        self.output.as_ref().map(|(_, h)| h)
    }

    /// N37 (v206): Recompute effective volume on every active sink/spatial sink/ambient/music channel.
    fn apply_volumes(&mut self, cfg: AudioSettings) {
        self.cur_settings = cfg;
        for v in &self.active_sinks {
            let eff = (v.base_vol * self.cur_settings.category_gain(v.category)).clamp(0.0, 1.0);
            v.sink.set_volume(eff);
        }
        for v in &self.active_spatial {
            let att = linear_attenuation(
                self.cur_listener_pos,
                v.emitter,
                v.max_dist,
                v.global_audible,
            );
            let eff =
                (v.base_vol * self.cur_settings.category_gain(v.category) * att).clamp(0.0, 1.0);
            v.sink.set_volume(eff);
        }
        let rec_gain = self.cur_settings.category_gain(SoundCategory::Records);
        for jb in &self.active_jukeboxes {
            let att =
                linear_attenuation(self.cur_listener_pos, jb.emitter, JUKEBOX_MAX_DIST, false);
            jb.sink
                .set_volume((jb.base_vol * rec_gain * att).clamp(0.0, 1.0));
        }
        if let Some((base_vol, s)) = &self.elytra_sink {
            let g = self.cur_settings.category_gain(SoundCategory::Players);
            s.set_volume((*base_vol * g).clamp(0.0, 1.0));
        }
        if let Some((base_vol, s)) = &self.underwater_sink {
            let g = self.cur_settings.category_gain(SoundCategory::Ambient);
            s.set_volume((*base_vol * g).clamp(0.0, 1.0));
        }
        if let Some((_, base_vol, s)) = &self.biome_ambient_sink {
            let g = self.cur_settings.category_gain(SoundCategory::Ambient);
            s.set_volume((*base_vol * g).clamp(0.0, 1.0));
        }
        if self.cur_settings.master == 0 {
            for fs in self.fading_sinks.drain(..) {
                fs.sink.stop();
            }
        }
        if let Some(ms) = &self.music_sink {
            if self.cur_settings.is_music_muted() || !self.music_on {
                // Mute AND pause OGG decoding to save CPU
                ms.set_volume(0.0);
                ms.pause();
            } else {
                let duck = if self.active_jukeboxes.is_empty() {
                    1.0
                } else {
                    0.0
                };
                let target =
                    (MUSIC_BASE_VOL * self.cur_settings.category_gain(SoundCategory::Music) * duck)
                        .clamp(0.0, 1.0);
                ms.set_volume(target);
                ms.play();
            }
        }
    }

    /// N39 (v208): Safely drop all active sinks and the old `OutputStream`, rebuild
    /// `OutputStream::try_default()`, and automatically resume background music if available.
    /// F39 (v119): Enforce per-event and global concurrent voice limits (`MAX_ACTIVE_VOICES`),
    /// stealing the oldest duplicate or quietest active voice when a louder/higher-priority sound arrives.
    fn acquire_voice_slot(&mut self, incoming_eff_vol: f32, event_id: &str) -> bool {
        self.active_sinks.retain(|v| !v.sink.empty());
        self.active_spatial.retain(|v| !v.sink.empty());

        if !event_id.is_empty() {
            let same_2d = self
                .active_sinks
                .iter()
                .filter(|v| v.event_id == event_id)
                .count();
            let same_3d = self
                .active_spatial
                .iter()
                .filter(|v| v.event_id == event_id)
                .count();
            if same_2d + same_3d >= MAX_CONCURRENT_SAME_EVENT_VOICES {
                if let Some(pos) = self
                    .active_spatial
                    .iter()
                    .position(|v| v.event_id == event_id)
                {
                    let evicted = self.active_spatial.remove(pos);
                    evicted.sink.stop();
                } else if let Some(pos) = self
                    .active_sinks
                    .iter()
                    .position(|v| v.event_id == event_id)
                {
                    let evicted = self.active_sinks.remove(pos);
                    evicted.sink.stop();
                }
            }
        }

        if self.active_sinks.len() + self.active_spatial.len() < MAX_ACTIVE_VOICES {
            return true;
        }

        let mut quietest_2d: Option<(usize, f32)> = None;
        for (i, v) in self.active_sinks.iter().enumerate() {
            let vol = v.sink.volume();
            if quietest_2d.is_none_or(|(_, qv)| vol < qv) {
                quietest_2d = Some((i, vol));
            }
        }
        let mut quietest_3d: Option<(usize, f32)> = None;
        for (i, v) in self.active_spatial.iter().enumerate() {
            let vol = v.sink.volume();
            if quietest_3d.is_none_or(|(_, qv)| vol < qv) {
                quietest_3d = Some((i, vol));
            }
        }

        match (quietest_2d, quietest_3d) {
            (Some((i2, v2)), Some((i3, v3))) => {
                if v3 <= v2 && incoming_eff_vol > v3 {
                    let evicted = self.active_spatial.swap_remove(i3);
                    evicted.sink.stop();
                    true
                } else if incoming_eff_vol > v2 {
                    let evicted = self.active_sinks.swap_remove(i2);
                    evicted.sink.stop();
                    true
                } else {
                    false
                }
            }
            (Some((i2, v2)), None) if incoming_eff_vol > v2 => {
                let evicted = self.active_sinks.swap_remove(i2);
                evicted.sink.stop();
                true
            }
            (None, Some((i3, v3))) if incoming_eff_vol > v3 => {
                let evicted = self.active_spatial.swap_remove(i3);
                evicted.sink.stop();
                true
            }
            _ => false,
        }
    }

    fn reload_device(&mut self) {
        for v in self.active_sinks.drain(..) {
            v.sink.stop();
        }
        for v in self.active_spatial.drain(..) {
            v.sink.stop();
        }
        for jb in self.active_jukeboxes.drain(..) {
            jb.sink.stop();
        }
        for fs in self.fading_sinks.drain(..) {
            fs.sink.stop();
        }
        if let Some(ms) = self.music_sink.take() {
            ms.stop();
        }
        if let Some((_, es)) = self.elytra_sink.take() {
            es.stop();
        }
        if let Some((_, us)) = self.underwater_sink.take() {
            us.stop();
        }
        if let Some((_, _, bs)) = self.biome_ambient_sink.take() {
            bs.stop();
        }
        self.music_fade_in = None;
        self.consecutive_stream_errors = 0;

        // Release old hardware audio stream cleanly before re-opening default output device
        self.output = None;
        self.output = OutputStream::try_default().ok();

        // Auto-resume background music on the new device if not muted
        if let (Some(path), Some((_, handle))) = (&self.current_music_path, &self.output) {
            if self.music_on && !self.cur_settings.is_music_muted() {
                if let Ok(sink) = Sink::try_new(handle) {
                    if enqueue_file_streaming(&sink, path) {
                        let vol = (MUSIC_BASE_VOL
                            * self.cur_settings.category_gain(SoundCategory::Music))
                        .clamp(0.0, 1.0);
                        sink.set_volume(vol);
                        self.music_sink = Some(sink);
                    }
                }
            }
        }
    }

    fn note_stream_error(&mut self) {
        self.consecutive_stream_errors = self.consecutive_stream_errors.saturating_add(1);
        if self.consecutive_stream_errors >= 2 {
            self.reload_device();
        }
    }
}

pub fn spawn_audio_worker(
    rx: mpsc::Receiver<AudioCmd>,
    music_flag_worker: Arc<AtomicBool>,
) -> bool {
    thread::Builder::new()
        .name("rc-audio".to_owned())
        .spawn(move || {
            let mut st = AudioWorkerState::new();
            let mut last_fade_tick = Instant::now();

            loop {
                let now = Instant::now();
                let fade_dt = now.saturating_duration_since(last_fade_tick).as_secs_f32();
                last_fade_tick = now;

                st.active_sinks.retain(|v| !v.sink.empty());
                st.active_spatial.retain(|v| !v.sink.empty());
                st.active_jukeboxes.retain(|jb| !jb.sink.empty());
                music_flag_worker.store(
                    st.music_sink.as_ref().is_some_and(|s| !s.empty()),
                    Ordering::Relaxed,
                );

                // Step smooth fades using real wall-clock dt (2.0s crossfades / ducking).
                st.fading_sinks.retain_mut(|fs| {
                    let (vol, done) =
                        step_fade_out_progress(fs.start_vol, &mut fs.elapsed, fs.duration, fade_dt);
                    if done || fs.sink.empty() {
                        fs.sink.stop();
                        false
                    } else {
                        fs.sink.set_volume(vol);
                        true
                    }
                });
                if let (Some(ms), Some((elapsed, dur))) = (&st.music_sink, &mut st.music_fade_in) {
                    let (frac, done) = step_fade_in_progress(elapsed, *dur, fade_dt);
                    let duck = if st.active_jukeboxes.is_empty() {
                        1.0
                    } else {
                        0.0
                    };
                    let target =
                        MUSIC_BASE_VOL * st.cur_settings.category_gain(SoundCategory::Music);
                    ms.set_volume((target * frac * duck).clamp(0.0, 1.0));
                    if done {
                        st.music_fade_in = None;
                    }
                }

                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(AudioCmd::ReloadDevice) => {
                        st.reload_device();
                    }
                    Ok(AudioCmd::UpdateVolumes(cfg)) => {
                        st.apply_volumes(cfg);
                    }
                    Ok(AudioCmd::PlaySfx {
                        path,
                        base_vol,
                        pitch,
                        stream,
                        category,
                        event_id,
                        apply_lpf,
                    }) => {
                        let eff =
                            (base_vol * st.cur_settings.category_gain(category)).clamp(0.0, 1.0);
                        if eff > 0.001 && st.acquire_voice_slot(eff, &event_id) {
                            if let Some(handle) = st.handle() {
                                match Sink::try_new(handle) {
                                    Ok(sink) => {
                                        st.consecutive_stream_errors = 0;
                                        sink.set_volume(eff);
                                        sink.set_speed(pitch.clamp(0.5, 2.0));
                                        let appended = if let Some(cached) =
                                            st.lru.get_or_load(&path, stream)
                                        {
                                            if let Ok(source) = Decoder::new(Cursor::new(cached)) {
                                                if apply_lpf {
                                                    sink.append(UnderwaterLowPass::new(
                                                        source.convert_samples::<f32>(),
                                                        Arc::clone(&st.underwater_flag),
                                                    ));
                                                } else {
                                                    sink.append(source);
                                                }
                                                true
                                            } else {
                                                false
                                            }
                                        } else {
                                            enqueue_file_streaming_lpf(
                                                &sink,
                                                &path,
                                                apply_lpf.then(|| Arc::clone(&st.underwater_flag)),
                                            )
                                        };
                                        if appended {
                                            st.active_sinks.push(ActiveVoice {
                                                category,
                                                event_id,
                                                base_vol,
                                                sink,
                                            });
                                        }
                                    }
                                    Err(_) => st.note_stream_error(),
                                }
                            }
                        }
                    }
                    Ok(AudioCmd::PlaySfx3D {
                        path,
                        base_vol,
                        max_dist,
                        global_audible,
                        pitch,
                        stream,
                        category,
                        event_id,
                        entity_id,
                        emitter,
                        listener_pos,
                        left_ear,
                        right_ear,
                    }) => {
                        st.cur_listener_pos = listener_pos;
                        let att =
                            linear_attenuation(listener_pos, emitter, max_dist, global_audible);
                        let eff_vol = (base_vol * st.cur_settings.category_gain(category) * att)
                            .clamp(0.0, 1.0);
                        if eff_vol > 0.001 && st.acquire_voice_slot(eff_vol, &event_id) {
                            let spatial_emitter =
                                unit_sphere_spatial_emitter(listener_pos, emitter, global_audible);
                            if let Some(handle) = st.handle() {
                                match SpatialSink::try_new(
                                    handle,
                                    spatial_emitter,
                                    left_ear,
                                    right_ear,
                                ) {
                                    Ok(sink) => {
                                        st.consecutive_stream_errors = 0;
                                        sink.set_volume(eff_vol);
                                        sink.set_speed(pitch.clamp(0.5, 2.0));
                                        let appended = if let Some(cached) =
                                            st.lru.get_or_load(&path, stream)
                                        {
                                            if let Ok(source) = Decoder::new(Cursor::new(cached)) {
                                                sink.append(UnderwaterLowPass::new(
                                                    source.convert_samples::<f32>(),
                                                    Arc::clone(&st.underwater_flag),
                                                ));
                                                true
                                            } else {
                                                false
                                            }
                                        } else if let Ok(file) = File::open(&path) {
                                            if let Ok(source) = Decoder::new(
                                                BufReader::with_capacity(STREAM_BUF_BYTES, file),
                                            ) {
                                                sink.append(UnderwaterLowPass::new(
                                                    source.convert_samples::<f32>(),
                                                    Arc::clone(&st.underwater_flag),
                                                ));
                                                true
                                            } else {
                                                false
                                            }
                                        } else {
                                            false
                                        };
                                        if appended {
                                            st.active_spatial.push(ActiveSpatialVoice {
                                                category,
                                                event_id,
                                                entity_id,
                                                emitter,
                                                base_vol,
                                                max_dist,
                                                global_audible,
                                                sink,
                                            });
                                        }
                                    }
                                    Err(_) => st.note_stream_error(),
                                }
                            }
                        }
                    }
                    Ok(AudioCmd::UpdateListener {
                        pos,
                        left_ear,
                        right_ear,
                        underwater,
                        underwater_loop_path,
                    }) => {
                        st.cur_listener_pos = pos;
                        st.underwater_flag.store(underwater, Ordering::Relaxed);

                        for v in &st.active_spatial {
                            let spatial_emitter =
                                unit_sphere_spatial_emitter(pos, v.emitter, v.global_audible);
                            v.sink.set_emitter_position(spatial_emitter);
                            v.sink.set_left_ear_position(left_ear);
                            v.sink.set_right_ear_position(right_ear);
                            let att =
                                linear_attenuation(pos, v.emitter, v.max_dist, v.global_audible);
                            let gain = st.cur_settings.category_gain(v.category);
                            v.sink.set_volume((v.base_vol * gain * att).clamp(0.0, 1.0));
                        }

                        let rec_gain = st.cur_settings.category_gain(SoundCategory::Records);
                        st.active_jukeboxes.retain(|jb| {
                            let att = linear_attenuation(pos, jb.emitter, JUKEBOX_MAX_DIST, false);
                            if att <= 0.001 {
                                jb.sink.stop();
                                false
                            } else {
                                let spatial_emitter =
                                    unit_sphere_spatial_emitter(pos, jb.emitter, false);
                                jb.sink.set_emitter_position(spatial_emitter);
                                jb.sink.set_left_ear_position(left_ear);
                                jb.sink.set_right_ear_position(right_ear);
                                jb.sink
                                    .set_volume((jb.base_vol * rec_gain * att).clamp(0.0, 1.0));
                                true
                            }
                        });

                        let amb_gain = st.cur_settings.category_gain(SoundCategory::Ambient);
                        if underwater && amb_gain > 0.001 {
                            let need_start =
                                st.underwater_sink.as_ref().is_none_or(|(_, s)| s.empty());
                            if need_start {
                                if let (Some(p), Some(handle)) = (underwater_loop_path, st.handle())
                                {
                                    if let Ok(sink) = Sink::try_new(handle) {
                                        if let Ok(file) = File::open(&p) {
                                            if let Ok(source) = Decoder::new(
                                                BufReader::with_capacity(STREAM_BUF_BYTES, file),
                                            ) {
                                                let base_v = 0.45f32;
                                                sink.append(source.repeat_infinite());
                                                sink.set_volume(
                                                    (base_v * amb_gain).clamp(0.0, 1.0),
                                                );
                                                st.underwater_sink = Some((base_v, sink));
                                            }
                                        }
                                    }
                                }
                            } else if let Some((base_v, us)) = st.underwater_sink.as_ref() {
                                us.set_volume((*base_v * amb_gain).clamp(0.0, 1.0));
                            }
                        } else if let Some((_, us)) = st.underwater_sink.take() {
                            st.fading_sinks.push(FadingSink {
                                start_vol: us.volume(),
                                sink: us,
                                elapsed: 0.0,
                                duration: 0.4,
                            });
                        }
                    }
                    Ok(AudioCmd::UpdateEntityPos {
                        entity_id,
                        emitter,
                        listener_pos,
                        left_ear,
                        right_ear,
                    }) => {
                        st.cur_listener_pos = listener_pos;
                        for v in &mut st.active_spatial {
                            if v.entity_id == Some(entity_id) {
                                v.emitter = emitter;
                                let spatial_emitter = unit_sphere_spatial_emitter(
                                    listener_pos,
                                    emitter,
                                    v.global_audible,
                                );
                                v.sink.set_emitter_position(spatial_emitter);
                                v.sink.set_left_ear_position(left_ear);
                                v.sink.set_right_ear_position(right_ear);
                                let att = linear_attenuation(
                                    listener_pos,
                                    emitter,
                                    v.max_dist,
                                    v.global_audible,
                                );
                                let gain = st.cur_settings.category_gain(v.category);
                                v.sink.set_volume((v.base_vol * gain * att).clamp(0.0, 1.0));
                            }
                        }
                    }
                    Ok(AudioCmd::StopSounds {
                        category,
                        sound_name,
                    }) => {
                        let norm_target = sound_name
                            .as_deref()
                            .map(|n| n.trim().strip_prefix("minecraft:").unwrap_or(n.trim()));
                        let matches = |v_cat: SoundCategory, v_ev: &str| {
                            let cat_ok =
                                category.is_none_or(|c| c == SoundCategory::Master || c == v_cat);
                            let name_ok = norm_target.is_none_or(|t| {
                                let vn = v_ev.strip_prefix("minecraft:").unwrap_or(v_ev);
                                vn == t
                            });
                            cat_ok && name_ok
                        };
                        st.active_sinks.retain(|v| {
                            if matches(v.category, &v.event_id) {
                                v.sink.stop();
                                false
                            } else {
                                true
                            }
                        });
                        st.active_spatial.retain(|v| {
                            if matches(v.category, &v.event_id) {
                                v.sink.stop();
                                false
                            } else {
                                true
                            }
                        });
                        st.active_jukeboxes.retain(|jb| {
                            let hit = matches(SoundCategory::Records, &jb.event_id)
                                || matches(SoundCategory::Records, "music_disc");
                            if hit {
                                jb.sink.stop();
                                false
                            } else {
                                true
                            }
                        });
                        let music_name_hit =
                            norm_target.is_none_or(|t| t == "music" || t.starts_with("music."));
                        if category
                            .is_none_or(|c| c == SoundCategory::Master || c == SoundCategory::Music)
                            && music_name_hit
                        {
                            if let Some(ms) = st.music_sink.take() {
                                ms.stop();
                            }
                            st.current_music_path = None;
                        }
                        if matches(SoundCategory::Players, "item.elytra.flying") {
                            if let Some((_, es)) = st.elytra_sink.take() {
                                es.stop();
                            }
                        }
                        if matches(SoundCategory::Ambient, "ambient.underwater.loop") {
                            if let Some((_, us)) = st.underwater_sink.take() {
                                us.stop();
                            }
                        }
                        if let Some((ref ev, _, _)) = st.biome_ambient_sink {
                            if matches(SoundCategory::Ambient, ev) {
                                if let Some((_, _, bs)) = st.biome_ambient_sink.take() {
                                    bs.stop();
                                }
                            }
                        }
                    }
                    Ok(AudioCmd::UpdateElytraWind {
                        active,
                        base_vol,
                        pitch,
                        path,
                    }) => {
                        let eff = (base_vol
                            * st.cur_settings.category_gain(SoundCategory::Players))
                        .clamp(0.0, 1.0);
                        if !active || eff <= 0.001 {
                            if let Some((_, es)) = st.elytra_sink.take() {
                                es.stop();
                            }
                        } else {
                            let need_new = st.elytra_sink.as_ref().is_none_or(|(_, s)| s.empty());
                            if need_new {
                                if let (Some(p), Some(handle)) = (path, st.handle()) {
                                    if let Ok(sink) = Sink::try_new(handle) {
                                        if let Some(cached) = st.lru.get_or_load(&p, false) {
                                            if let Ok(source) = Decoder::new(Cursor::new(cached)) {
                                                sink.append(source.repeat_infinite());
                                                sink.set_volume(eff);
                                                sink.set_speed(pitch.clamp(0.5, 2.0));
                                                st.elytra_sink = Some((base_vol, sink));
                                            }
                                        } else if let Ok(file) = File::open(&p) {
                                            if let Ok(source) = Decoder::new(
                                                BufReader::with_capacity(STREAM_BUF_BYTES, file),
                                            ) {
                                                sink.append(source.repeat_infinite());
                                                sink.set_volume(eff);
                                                sink.set_speed(pitch.clamp(0.5, 2.0));
                                                st.elytra_sink = Some((base_vol, sink));
                                            }
                                        }
                                    }
                                }
                            } else if let Some((bv, es)) = st.elytra_sink.as_mut() {
                                *bv = base_vol;
                                es.set_volume(eff);
                                es.set_speed(pitch.clamp(0.5, 2.0));
                            }
                        }
                    }
                    Ok(AudioCmd::SetBiomeAmbientLoop {
                        event_id,
                        path,
                        base_vol,
                    }) => {
                        let eff = (base_vol
                            * st.cur_settings.category_gain(SoundCategory::Ambient))
                        .clamp(0.0, 1.0);
                        match (event_id, path) {
                            (Some(ev), Some(p)) if eff > 0.001 => {
                                let same = st
                                    .biome_ambient_sink
                                    .as_ref()
                                    .is_some_and(|(cur, _, s)| cur == &ev && !s.empty());
                                if same {
                                    if let Some((_, bv, s)) = &mut st.biome_ambient_sink {
                                        *bv = base_vol;
                                        s.set_volume(eff);
                                    }
                                } else {
                                    if let Some((_, _, old)) = st.biome_ambient_sink.take() {
                                        st.fading_sinks.push(FadingSink {
                                            start_vol: old.volume(),
                                            sink: old,
                                            elapsed: 0.0,
                                            duration: 1.5,
                                        });
                                    }
                                    if let Some(handle) = st.handle() {
                                        if let Ok(sink) = Sink::try_new(handle) {
                                            if let Ok(file) = File::open(&p) {
                                                if let Ok(source) =
                                                    Decoder::new(BufReader::with_capacity(
                                                        STREAM_BUF_BYTES,
                                                        file,
                                                    ))
                                                {
                                                    sink.append(source.repeat_infinite());
                                                    sink.set_volume(eff);
                                                    st.biome_ambient_sink =
                                                        Some((ev, base_vol, sink));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {
                                if let Some((_, _, old)) = st.biome_ambient_sink.take() {
                                    st.fading_sinks.push(FadingSink {
                                        start_vol: old.volume(),
                                        sink: old,
                                        elapsed: 0.0,
                                        duration: 1.5,
                                    });
                                }
                            }
                        }
                    }
                    Ok(AudioCmd::PlayMusicTrack { path, fade_secs }) => {
                        st.current_music_path = Some(path.clone());
                        if let Some(old) = st.music_sink.take() {
                            st.fading_sinks.push(FadingSink {
                                start_vol: old.volume(),
                                sink: old,
                                elapsed: 0.0,
                                duration: fade_secs.max(0.25),
                            });
                        }
                        if st.music_on
                            && !st.cur_settings.is_music_muted()
                            && st.active_jukeboxes.is_empty()
                        {
                            if let Some(handle) = st.handle() {
                                match Sink::try_new(handle) {
                                    Ok(sink) => {
                                        st.consecutive_stream_errors = 0;
                                        if enqueue_file_streaming(&sink, &path) {
                                            let target_vol = (MUSIC_BASE_VOL
                                                * st.cur_settings
                                                    .category_gain(SoundCategory::Music))
                                            .clamp(0.0, 1.0);
                                            if fade_secs > 0.05 {
                                                sink.set_volume(0.0);
                                                st.music_fade_in = Some((0.0, fade_secs));
                                            } else {
                                                sink.set_volume(target_vol);
                                                st.music_fade_in = None;
                                            }
                                            st.music_sink = Some(sink);
                                            music_flag_worker.store(true, Ordering::Relaxed);
                                        }
                                    }
                                    Err(_) => st.note_stream_error(),
                                }
                            }
                        }
                    }
                    Ok(AudioCmd::FadeOutMusic { fade_secs }) => {
                        st.music_fade_in = None;
                        st.current_music_path = None;
                        if let Some(old) = st.music_sink.take() {
                            st.fading_sinks.push(FadingSink {
                                start_vol: old.volume(),
                                sink: old,
                                elapsed: 0.0,
                                duration: fade_secs.max(0.1),
                            });
                        }
                        music_flag_worker.store(false, Ordering::Relaxed);
                    }
                    Ok(AudioCmd::ToggleMusic) => {
                        st.music_on = !st.music_on;
                        if let Some(sink) = &st.music_sink {
                            if st.music_on && !st.cur_settings.is_music_muted() {
                                sink.play();
                            } else {
                                sink.pause();
                            }
                        }
                    }
                    Ok(AudioCmd::PlayJukebox {
                        block_pos,
                        event_id,
                        path,
                        base_vol,
                        listener_pos,
                        left_ear,
                        right_ear,
                    }) => {
                        st.cur_listener_pos = listener_pos;
                        st.active_jukeboxes.retain(|jb| {
                            if jb.block_pos == block_pos {
                                jb.sink.stop();
                                false
                            } else {
                                true
                            }
                        });
                        if let Some(old) = st.music_sink.take() {
                            st.fading_sinks.push(FadingSink {
                                start_vol: old.volume(),
                                sink: old,
                                elapsed: 0.0,
                                duration: 1.0,
                            });
                            music_flag_worker.store(false, Ordering::Relaxed);
                        }
                        let emitter = [
                            block_pos[0] as f32 + 0.5,
                            block_pos[1] as f32 + 0.5,
                            block_pos[2] as f32 + 0.5,
                        ];
                        let att =
                            linear_attenuation(listener_pos, emitter, JUKEBOX_MAX_DIST, false);
                        let rec_gain = st.cur_settings.category_gain(SoundCategory::Records);
                        let eff = (base_vol * rec_gain * att).clamp(0.0, 1.0);
                        if eff > 0.001 {
                            if let Some(handle) = st.handle() {
                                let spatial_emitter =
                                    unit_sphere_spatial_emitter(listener_pos, emitter, false);
                                match SpatialSink::try_new(
                                    handle,
                                    spatial_emitter,
                                    left_ear,
                                    right_ear,
                                ) {
                                    Ok(sink) => {
                                        st.consecutive_stream_errors = 0;
                                        if let Ok(file) = File::open(&path) {
                                            if let Ok(source) = Decoder::new(
                                                BufReader::with_capacity(STREAM_BUF_BYTES, file),
                                            ) {
                                                sink.set_volume(eff);
                                                sink.append(UnderwaterLowPass::new(
                                                    source.convert_samples::<f32>(),
                                                    Arc::clone(&st.underwater_flag),
                                                ));
                                                st.active_jukeboxes.push(ActiveJukebox {
                                                    block_pos,
                                                    event_id,
                                                    emitter,
                                                    base_vol,
                                                    sink,
                                                });
                                            }
                                        }
                                    }
                                    Err(_) => st.note_stream_error(),
                                }
                            }
                        }
                    }
                    Ok(AudioCmd::StopJukebox { block_pos }) => {
                        st.active_jukeboxes.retain(|jb| {
                            if jb.block_pos == block_pos {
                                jb.sink.stop();
                                false
                            } else {
                                true
                            }
                        });
                    }
                    Ok(AudioCmd::StopAllWorldLoops) => {
                        for v in st.active_spatial.drain(..) {
                            v.sink.stop();
                        }
                        for jb in st.active_jukeboxes.drain(..) {
                            jb.sink.stop();
                        }
                        if let Some((_, es)) = st.elytra_sink.take() {
                            es.stop();
                        }
                        if let Some((_, us)) = st.underwater_sink.take() {
                            us.stop();
                        }
                        if let Some((_, _, bs)) = st.biome_ambient_sink.take() {
                            bs.stop();
                        }
                        for fs in st.fading_sinks.drain(..) {
                            fs.sink.stop();
                        }
                        st.underwater_flag.store(false, Ordering::Relaxed);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .is_ok()
}

fn enqueue_file_streaming(sink: &Sink, path: &Path) -> bool {
    if let Ok(file) = File::open(path) {
        if let Ok(source) = Decoder::new(BufReader::with_capacity(STREAM_BUF_BYTES, file)) {
            sink.append(source);
            return true;
        }
    }
    false
}

fn enqueue_file_streaming_lpf(
    sink: &Sink,
    path: &Path,
    underwater_flag: Option<Arc<AtomicBool>>,
) -> bool {
    if let Ok(file) = File::open(path) {
        if let Ok(source) = Decoder::new(BufReader::with_capacity(STREAM_BUF_BYTES, file)) {
            if let Some(flag) = underwater_flag {
                sink.append(UnderwaterLowPass::new(
                    source.convert_samples::<f32>(),
                    flag,
                ));
            } else {
                sink.append(source);
            }
            return true;
        }
    }
    false
}
