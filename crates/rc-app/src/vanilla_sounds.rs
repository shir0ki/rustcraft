//! Pure-Vanilla Sound Material, Cave/Nether Ambience, Underwater Low-Pass & Note Block / Jukebox Engine.

#![allow(dead_code)]

use rc_world::BlockStateId;
use rc_world::dimension::Dimension;

/// Vanilla block sound material groups (distinct pitch, grain, and volume envelopes).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BlockSoundMaterial {
    Grass,
    Stone,
    Wood,
    Sand,
    Snow,
    Glass,
    Metal,
    Water,
}

impl BlockSoundMaterial {
    pub fn from_block(id: BlockStateId) -> Self {
        match id.0 {
            1 | 2 | 9 => Self::Grass,
            3 | 12 | 34 | 36 => Self::Stone,
            4 | 5 | 6 | 17 => Self::Wood,
            10 | 37 => Self::Sand,
            11 => Self::Snow,
            8 => Self::Glass,
            24 | 25 => Self::Metal,
            7 => Self::Water,
            _ => Self::Stone,
        }
    }

    /// Base synthesis profile `(base_freq_hz, decay_ms, noise_mix)`.
    pub fn acoustic_profile(self) -> (f32, f32, f32) {
        match self {
            Self::Grass => (140.0, 55.0, 0.72),
            Self::Stone => (210.0, 48.0, 0.45),
            Self::Wood => (290.0, 62.0, 0.28),
            Self::Sand => (165.0, 75.0, 0.85),
            Self::Snow => (190.0, 68.0, 0.80),
            Self::Glass => (1180.0, 95.0, 0.35),
            Self::Metal => (620.0, 120.0, 0.18),
            Self::Water => (340.0, 110.0, 0.65),
        }
    }
}

/// Vanilla Note Block 16 instruments determined by the block directly underneath.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum NoteBlockInstrument {
    Harp,
    Bass,
    Snare,
    Hat,
    BaseDrum,
    Bell,
    Flute,
    Chime,
    Guitar,
    Xylophone,
    IronXylophone,
    CowBell,
    Didgeridoo,
    Bit,
    Banjo,
    Pling,
}

/// Exact Vanilla Note Block 25-semitone frequency (`note = 0..=24`, F#3 = 185 Hz to F#5 = 740 Hz).
#[inline]
pub fn note_block_frequency_hz(note: u8) -> f32 {
    let clamped = note.min(24) as f32;
    369.9944 * 2.0f32.powf((clamped - 12.0) / 12.0)
}

/// Vanilla Cave / Nether ambience & Jukebox playback tracker + underwater low-pass state.
#[derive(Clone, Debug)]
pub struct VanillaAmbienceState {
    pub cave_mood: f32,
    pub nether_timer_secs: f32,
    pub underwater_lowpass: f32,
    pub active_jukebox_disc: Option<&'static str>,
    pub jukebox_pos: Option<[i32; 3]>,
}

impl Default for VanillaAmbienceState {
    fn default() -> Self {
        Self {
            cave_mood: 0.0,
            nether_timer_secs: 18.0,
            underwater_lowpass: 0.0,
            active_jukebox_disc: None,
            jukebox_pos: None,
        }
    }
}

impl VanillaAmbienceState {
    /// Advance ambience timers at frame dt; returns an ambient cue label if a cave/nether sound should trigger.
    pub fn step(
        &mut self,
        dt: f32,
        dimension: Dimension,
        sky_light: u8,
        underwater: bool,
    ) -> Option<&'static str> {
        let target_lp = if underwater { 1.0 } else { 0.0 };
        self.underwater_lowpass += (target_lp - self.underwater_lowpass) * (dt * 6.0).clamp(0.0, 1.0);

        if dimension == Dimension::Nether {
            self.nether_timer_secs -= dt;
            if self.nether_timer_secs <= 0.0 {
                self.nether_timer_secs = 28.0;
                return Some("Nether wastes ambience");
            }
        } else if dimension == Dimension::Overworld && sky_light <= 2 {
            // Vanilla Cave Mood accumulates in dark enclosed spaces and triggers eerie ambience at 1.0
            self.cave_mood = (self.cave_mood + dt * 0.025).min(1.0);
            if self.cave_mood >= 1.0 {
                self.cave_mood = 0.0;
                return Some("Eerie cave noise");
            }
        } else {
            self.cave_mood = (self.cave_mood - dt * 0.05).max(0.0);
        }
        None
    }

    pub fn play_jukebox(&mut self, pos: [i32; 3], disc_name: &'static str) {
        self.jukebox_pos = Some(pos);
        self.active_jukebox_disc = Some(disc_name);
    }

    pub fn stop_jukebox(&mut self) {
        self.jukebox_pos = None;
        self.active_jukebox_disc = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_block_octave_is_exact_2x() {
        let low = note_block_frequency_hz(0);
        let mid = note_block_frequency_hz(12);
        let high = note_block_frequency_hz(24);
        assert!((mid / low - 2.0).abs() < 0.001);
        assert!((high / mid - 2.0).abs() < 0.001);
    }
}
