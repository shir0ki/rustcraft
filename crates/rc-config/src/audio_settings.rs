//! Per-channel sound category and spatial audio settings.

/// Vanilla Minecraft sound categories for per-channel volume mixing and 3D spatial audio.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum SoundCategory {
    Master,
    Music,
    Records,
    Weather,
    Blocks,
    Hostile,
    Neutral,
    Players,
    Ambient,
    Voice,
    Ui,
}

/// Vanilla Minecraft Java Edition Music & Sounds + 3D Directional Audio (HRTF) settings.
#[derive(Clone, Debug)]
pub struct AudioSettings {
    pub master: u8,              // 0..=100
    pub music: u8,               // 0..=100
    pub records: u8,             // 0..=100
    pub weather: u8,             // 0..=100
    pub blocks: u8,              // 0..=100
    pub hostile: u8,             // 0..=100
    pub neutral: u8,             // 0..=100
    pub players: u8,             // 0..=100
    pub ambient: u8,             // 0..=100
    pub voice: u8,               // 0..=100
    pub ui_volume: u8,           // 0..=100 (1.21.6 UI sound category)
    pub music_frequency: u8,     // 0=Frequent, 1=Normal, 2=Sparse (1.21.6)
    pub directional_audio: bool, // 3D Spatial / HRTF audio
    pub show_subtitles: bool,
    pub audio_device_idx: u8, // 0=System Default, 1=Stereo Headphones (HRTF), 2=Desktop Speakers
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master: 100,
            music: 100,
            records: 100,
            weather: 100,
            blocks: 100,
            hostile: 100,
            neutral: 100,
            players: 100,
            ambient: 100,
            voice: 100,
            ui_volume: 100,
            music_frequency: 1,
            directional_audio: true,
            show_subtitles: true,
            audio_device_idx: 0,
        }
    }
}

impl AudioSettings {
    pub fn category_gain(&self, cat: SoundCategory) -> f32 {
        let m = (self.master.min(100) as f32) / 100.0;
        let c = match cat {
            SoundCategory::Master => 1.0,
            SoundCategory::Music => (self.music.min(100) as f32) / 100.0,
            SoundCategory::Records => (self.records.min(100) as f32) / 100.0,
            SoundCategory::Weather => (self.weather.min(100) as f32) / 100.0,
            SoundCategory::Blocks => (self.blocks.min(100) as f32) / 100.0,
            SoundCategory::Hostile => (self.hostile.min(100) as f32) / 100.0,
            SoundCategory::Neutral => (self.neutral.min(100) as f32) / 100.0,
            SoundCategory::Players => (self.players.min(100) as f32) / 100.0,
            SoundCategory::Ambient => (self.ambient.min(100) as f32) / 100.0,
            SoundCategory::Voice => (self.voice.min(100) as f32) / 100.0,
            SoundCategory::Ui => (self.ui_volume.min(100) as f32) / 100.0,
        };
        (m * c).clamp(0.0, 1.0)
    }

    /// N37 (v206): True when either Master or Music slider is at 0% (allows pausing OGG decoding).
    #[inline]
    pub fn is_music_muted(&self) -> bool {
        self.master == 0 || self.music == 0
    }

    pub fn device_label(&self) -> &'static str {
        match self.audio_device_idx {
            1 => "立体声耳机 (HRTF)",
            2 => "桌面扬声器 (双声道)",
            _ => "系统默认",
        }
    }

    pub fn music_frequency_label(&self) -> &'static str {
        match self.music_frequency {
            0 => "频繁",
            2 => "稀疏",
            _ => "默认",
        }
    }

    pub fn apply_option_click(&mut self, opt_id: u8) {
        let step = |v: &mut u8| {
            *v = if *v >= 100 { 0 } else { (*v + 10).min(100) };
        };
        match opt_id {
            0 => step(&mut self.master),
            1 => step(&mut self.music),
            2 => step(&mut self.records),
            3 => step(&mut self.weather),
            4 => step(&mut self.blocks),
            5 => step(&mut self.hostile),
            6 => step(&mut self.neutral),
            7 => step(&mut self.players),
            8 => step(&mut self.ambient),
            9 => step(&mut self.voice),
            10 => self.directional_audio = !self.directional_audio,
            11 => self.show_subtitles = !self.show_subtitles,
            12 => self.audio_device_idx = (self.audio_device_idx + 1) % 3,
            13 => step(&mut self.ui_volume),
            14 => self.music_frequency = (self.music_frequency + 1) % 3,
            _ => {}
        }
    }

    /// R52 (v52): Continuous slider drag update for volume channels (`ratio` in `0.0..=1.0`).
    pub fn apply_slider_ratio(&mut self, opt_id: u8, ratio: f32) -> bool {
        let next = (ratio.clamp(0.0, 1.0) * 100.0).round() as u8;
        let slot: Option<&mut u8> = match opt_id {
            0 => Some(&mut self.master),
            1 => Some(&mut self.music),
            2 => Some(&mut self.records),
            3 => Some(&mut self.weather),
            4 => Some(&mut self.blocks),
            5 => Some(&mut self.hostile),
            6 => Some(&mut self.neutral),
            7 => Some(&mut self.players),
            8 => Some(&mut self.ambient),
            9 => Some(&mut self.voice),
            13 => Some(&mut self.ui_volume),
            _ => None,
        };
        if let Some(target) = slot {
            if *target != next {
                *target = next;
                return true;
            }
        }
        false
    }
}
