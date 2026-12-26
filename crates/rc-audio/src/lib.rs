//! Pure-Rust spatial audio DSP, mixer settings, vanilla sound registry,
//! non-blocking `rodio` playback worker, and runtime OGG/WAV sound engine.
#![allow(clippy::too_many_arguments)]

pub mod dsp;
pub mod engine;
pub mod registry;
pub use rc_config::audio_settings as settings;
pub mod vanilla_sounds;
pub mod worker;

pub use engine::SoundEngine;
pub use registry::{
    MusicContext, SoundEvent, extract_vanilla_assets_to, jukebox_disc_by_name,
    note_block_instrument_from_block_below, sound_category_from_proto,
};
pub use settings::{AudioSettings, SoundCategory};

#[cfg(test)]
mod n40_audio_tests {
    use super::dsp::{linear_attenuation, step_fade_in_progress, step_fade_out_progress};
    use super::registry::{
        jukebox_disc_by_name, note_block_instrument_event, note_block_pitch,
    };
    use super::worker::AudioCmd;
    use std::sync::mpsc::{self, TrySendError};

    #[test]
    fn jukebox_disc_resolves_by_canonical_registry_name() {
        assert_eq!(
            jukebox_disc_by_name("minecraft:pigstep").map(|d| d.sound_event),
            Some("minecraft:music_disc.pigstep")
        );
        assert_eq!(
            jukebox_disc_by_name("creator_music_box").map(|d| d.sound_event),
            Some("minecraft:music_disc.creator_music_box")
        );
        assert_eq!(
            jukebox_disc_by_name("minecraft:music_disc.lava_chicken").map(|d| d.display_name),
            Some("Hyper Potions - Lava Chicken")
        );
        assert!(jukebox_disc_by_name("minecraft:nonexistent_disc").is_none());
    }

    #[test]
    fn note_block_semitone_curve_and_16_instruments() {
        assert!((note_block_pitch(0) - 0.5).abs() < 1e-6);
        assert!((note_block_pitch(12) - 1.0).abs() < 1e-6);
        assert!((note_block_pitch(24) - 2.0).abs() < 1e-6);
        // Clamped above 24
        assert!((note_block_pitch(30) - 2.0).abs() < 1e-6);
        // Strictly monotonically increasing across 0..=24
        for n in 0..24u8 {
            assert!(note_block_pitch(n) < note_block_pitch(n + 1));
        }
        // All 16 instruments map to distinct vanilla note_block events
        let mut uniq = std::collections::HashSet::new();
        for inst in 0..16u8 {
            let ev = note_block_instrument_event(inst);
            assert!(ev.starts_with("minecraft:block.note_block."));
            assert!(uniq.insert(ev));
        }
        assert_eq!(uniq.len(), 16);
    }

    #[test]
    fn linear_attenuation_and_jukebox_disc_lookup() {
        // Normal sound: linear decay over 16 blocks
        assert!(
            (linear_attenuation([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 16.0, false) - 1.0).abs() < 1e-6
        );
        assert!(
            (linear_attenuation([0.0, 0.0, 0.0], [8.0, 0.0, 0.0], 16.0, false) - 0.5).abs() < 1e-6
        );
        assert!(
            (linear_attenuation([0.0, 0.0, 0.0], [16.0, 0.0, 0.0], 16.0, false) - 0.0).abs() < 1e-6
        );
        // Thunder (global_audible = true): full volume even 5000 blocks away
        assert!(
            (linear_attenuation([0.0, 0.0, 0.0], [5000.0, 0.0, 0.0], 16.0, true) - 1.0).abs()
                < 1e-6
        );
        // Jukebox discs resolve strictly by canonical `minecraft:jukebox_song` name
        assert!(jukebox_disc_by_name("minecraft:nonexistent").is_none());
        let d13 = jukebox_disc_by_name("minecraft:13").expect("disc 13");
        assert_eq!(d13.sound_event, "minecraft:music_disc.13");
        let pigstep = jukebox_disc_by_name("minecraft:pigstep").expect("pigstep");
        assert_eq!(pigstep.sound_event, "minecraft:music_disc.pigstep");
    }

    #[test]
    fn wall_clock_fade_does_not_jump_on_high_frequency_wakes() {
        let mut fade_out_elapsed = 0.0f32;
        let mut fade_in_elapsed = 0.0f32;
        let duration = 2.0f32;

        // Simulate 100 rapid AudioCmd wakeups spanning only 0.10s total wall-clock time.
        let dt_per_wake = 0.001f32;
        let mut last_out_vol = 1.0f32;
        let mut last_in_frac = 0.0f32;
        for _ in 0..100 {
            let (v, done_out) =
                step_fade_out_progress(1.0, &mut fade_out_elapsed, duration, dt_per_wake);
            assert!(
                !done_out,
                "2.0s fade-out must not finish after 0.10s of wall-clock dt"
            );
            last_out_vol = v;

            let (f, done_in) = step_fade_in_progress(&mut fade_in_elapsed, duration, dt_per_wake);
            assert!(
                !done_in,
                "2.0s fade-in must not finish after 0.10s of wall-clock dt"
            );
            last_in_frac = f;
        }
        assert!(
            (last_out_vol - 0.95).abs() < 1e-3,
            "expected ~0.95 after 0.1s/2.0s fade-out, got {last_out_vol}"
        );
        assert!(
            (last_in_frac - 0.05).abs() < 1e-3,
            "expected ~0.05 after 0.1s/2.0s fade-in, got {last_in_frac}"
        );

        // Advance remaining 1.90s to completion.
        let (final_out, done_out) =
            step_fade_out_progress(1.0, &mut fade_out_elapsed, duration, 1.95);
        assert!(done_out);
        assert_eq!(final_out, 0.0);

        let (final_in, done_in) = step_fade_in_progress(&mut fade_in_elapsed, duration, 1.95);
        assert!(done_in);
        assert_eq!(final_in, 1.0);
    }

    #[test]
    fn bounded_audio_cmd_channel_drops_without_blocking() {
        let (tx, _rx) = mpsc::sync_channel::<AudioCmd>(4);
        for _ in 0..16 {
            let res = tx.try_send(AudioCmd::ToggleMusic);
            assert!(res.is_ok() || matches!(res, Err(TrySendError::Full(_))));
        }
        // Must fill to exactly capacity and reject overflow non-blockingly.
        assert!(matches!(
            tx.try_send(AudioCmd::ToggleMusic),
            Err(TrySendError::Full(_))
        ));
    }
}
