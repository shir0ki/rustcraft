//! Audio DSP filters, spatial attenuation, and wall-clock fade curves.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rodio::Source;

pub const UNDERWATER_LPF_CUTOFF_HZ: f32 = 420.0;

/// N34/F39: Lightweight 1st-order IIR low-pass filter (`~650 Hz`) toggled live by `underwater_flag`
/// with a 25 ms anti-click wet/dry crossfade on water surface transitions.
pub struct UnderwaterLowPass<S> {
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
    pub fn new(inner: S, underwater: Arc<AtomicBool>) -> Self {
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

/// P0-F9-01: Normalize a 3D emitter position onto a unit sphere around `listener_pos`
/// so `rodio::SpatialSink` computes stereo panning without stacking a second distance
/// attenuation curve on top of Vanilla's `linear_attenuation`.
#[inline]
pub fn unit_sphere_spatial_emitter(
    listener_pos: [f32; 3],
    emitter: [f32; 3],
    global_audible: bool,
) -> [f32; 3] {
    if global_audible {
        return listener_pos;
    }
    let dx = emitter[0] - listener_pos[0];
    let dy = emitter[1] - listener_pos[1];
    let dz = emitter[2] - listener_pos[2];
    let dist_sq = dx * dx + dy * dy + dz * dz;
    if !dist_sq.is_finite() || dist_sq < 1e-8 {
        return listener_pos;
    }
    let inv = dist_sq.sqrt().recip();
    [
        listener_pos[0] + dx * inv,
        listener_pos[1] + dy * inv,
        listener_pos[2] + dz * inv,
    ]
}

/// Pure wall-clock fade-out stepper used by both the audio worker and unit tests.
#[inline]
pub fn step_fade_out_progress(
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
pub fn step_fade_in_progress(elapsed: &mut f32, duration: f32, dt: f32) -> (f32, bool) {
    *elapsed += dt.max(0.0);
    let frac = (*elapsed / duration.max(0.05)).clamp(0.0, 1.0);
    (frac, frac >= 1.0)
}

#[inline]
pub fn linear_attenuation(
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

#[cfg(test)]
mod p0_f9_01_spatial_tests {
    use super::*;

    #[test]
    fn unit_sphere_spatial_emitter_preserves_right_pan_and_unit_radius() {
        let listener = [10.0, 64.0, 10.0];
        let far_right = [10.0, 64.0, 22.0]; // +Z is right when facing +X
        let norm = unit_sphere_spatial_emitter(listener, far_right, false);
        let dx = norm[0] - listener[0];
        let dy = norm[1] - listener[1];
        let dz = norm[2] - listener[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        assert!((dist - 1.0).abs() < 1e-5);
        assert!(dz > 0.99);

        let global = unit_sphere_spatial_emitter(listener, far_right, true);
        assert_eq!(global, listener);

        // Close emitter (< 1.0 block) is still normalized to unit radius, and moved listener keeps global centered.
        let near_right = [10.0, 64.0, 10.25];
        let norm_near = unit_sphere_spatial_emitter(listener, near_right, false);
        let nd = ((norm_near[0] - listener[0]).powi(2)
            + (norm_near[1] - listener[1]).powi(2)
            + (norm_near[2] - listener[2]).powi(2))
        .sqrt();
        assert!((nd - 1.0).abs() < 1e-5);
        let moved_listener = [25.0, 70.0, -5.0];
        assert_eq!(
            unit_sphere_spatial_emitter(moved_listener, far_right, true),
            moved_listener
        );
    }
}
