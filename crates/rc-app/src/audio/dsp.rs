//! Audio DSP filters, spatial attenuation, and wall-clock fade curves.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rodio::Source;

pub(super) const UNDERWATER_LPF_CUTOFF_HZ: f32 = 420.0;

/// N34/F39: Lightweight 1st-order IIR low-pass filter (`~650 Hz`) toggled live by `underwater_flag`
/// with a 25 ms anti-click wet/dry crossfade on water surface transitions.
pub(super) struct UnderwaterLowPass<S> {
    inner: S,
    underwater: Arc<AtomicBool>,
    alpha: f32,
    wet: f32,
    wet_step: f32,
    channels: usize,
    ch_idx: usize,
    prev: [f32; 8],
}

impl<S: Source<Item = f32>> UnderwaterLowPass<S> {
    pub(super) fn new(inner: S, underwater: Arc<AtomicBool>) -> Self {
        let sr = inner.sample_rate().max(8000) as f32;
        let rc = 1.0 / (std::f32::consts::TAU * UNDERWATER_LPF_CUTOFF_HZ);
        let dt = 1.0 / sr;
        let alpha = (dt / (rc + dt)).clamp(0.01, 1.0);
        let channels = (inner.channels() as usize).clamp(1, 8);
        let init_wet = if underwater.load(Ordering::Relaxed) {
            1.0
        } else {
            0.0
        };
        // 25 ms linear wet/dry crossfade per channel frame to avoid audible clicks on dive/surface
        let wet_step = (1.0 / (sr * 0.025)).clamp(1e-5, 1.0);
        Self {
            inner,
            underwater,
            alpha,
            wet: init_wet,
            wet_step,
            channels,
            ch_idx: 0,
            prev: [0.0; 8],
        }
    }
}

impl<S: Source<Item = f32>> Iterator for UnderwaterLowPass<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let x = self.inner.next()?;
        let c = self.ch_idx;
        self.ch_idx = (c + 1) % self.channels;
        if c == 0 {
            let target = if self.underwater.load(Ordering::Relaxed) {
                1.0
            } else {
                0.0
            };
            if (self.wet - target).abs() <= self.wet_step {
                self.wet = target;
            } else if self.wet < target {
                self.wet = (self.wet + self.wet_step).min(1.0);
            } else {
                self.wet = (self.wet - self.wet_step).max(0.0);
            }
        }
        let y = self.prev[c] + self.alpha * (x - self.prev[c]);
        self.prev[c] = y;
        if self.wet <= 0.0 {
            Some(x)
        } else if self.wet >= 1.0 {
            Some(y * 0.85)
        } else {
            Some(x * (1.0 - self.wet) + (y * 0.85) * self.wet)
        }
    }
}

impl<S: Source<Item = f32>> Source for UnderwaterLowPass<S> {
    #[inline]
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    #[inline]
    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    #[inline]
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
}

/// Pure wall-clock fade-out stepper used by both the audio worker and unit tests.
#[inline]
pub(super) fn step_fade_out_progress(
    start_vol: f32,
    elapsed: &mut f32,
    duration: f32,
    dt: f32,
) -> (f32, bool) {
    *elapsed += dt.max(0.0);
    let dur = duration.max(0.001);
    if *elapsed >= dur {
        (0.0, true)
    } else {
        let t = 1.0 - (*elapsed / dur).clamp(0.0, 1.0);
        ((start_vol * t).clamp(0.0, 1.0), false)
    }
}

/// Pure wall-clock fade-in stepper used by both the audio worker and unit tests.
#[inline]
pub(super) fn step_fade_in_progress(elapsed: &mut f32, duration: f32, dt: f32) -> (f32, bool) {
    *elapsed += dt.max(0.0);
    let frac = (*elapsed / duration.max(0.05)).clamp(0.0, 1.0);
    (frac, frac >= 1.0)
}

#[inline]
pub(super) fn linear_attenuation(
    listener: [f32; 3],
    emitter: [f32; 3],
    max_dist: f32,
    global: bool,
) -> f32 {
    if global {
        return 1.0;
    }
    let dx = emitter[0] - listener[0];
    let dy = emitter[1] - listener[1];
    let dz = emitter[2] - listener[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if max_dist <= 0.001 {
        return 0.0;
    }
    (1.0 - dist / max_dist).clamp(0.0, 1.0)
}
