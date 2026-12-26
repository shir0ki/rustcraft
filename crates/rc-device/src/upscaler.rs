//! Pluggable Spatial & Temporal Upscaling Subsystem (`TAA` / `TSR` / `FSR 1.0` + Vendor Hooks).
//!
//! - **Temporal Anti-Aliasing & Temporal Super-Resolution (`TAA` / `TSR`)**:
//!   Applies 16-sample Halton(2, 3) sub-pixel projection jitter, depth-based motion
//!   reprojection (`inv_view_proj` -> `prev_view_proj`), 3×3 YCoCg variance clipping
//!   anti-ghosting, and native-resolution history accumulation followed by RCAS sharpening.
//! - **Spatial AMD FSR 1.0 (WGSL)**: Single-pass Edge-Adaptive Spatial Upsampling (EASU) +
//!   Robust Contrast-Adaptive Sharpening (RCAS) from scaled internal HDR buffer (`50%`–`77%`).
//! - **Vendor Hardware Upscalers (DLSS / XeSS / MetalFX)**: Clean capability detection &
//!   abstraction ready for native SDK interop (`nvngx_dlss`, `libxess`, `MTLFXSpatialScaler`)
//!   with automatic cross-platform WGSL TSR/FSR execution when proprietary blobs are absent.

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum UpscalerMode {
    Off,
    TaaNative,
    TsrQuality,
    TsrBalanced,
    TsrPerformance,
    FsrUltraQuality,
    FsrQuality,
    FsrBalanced,
    FsrPerformance,
}

impl UpscalerMode {
    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::TaaNative => "taa",
            Self::TsrQuality => "tsr_quality",
            Self::TsrBalanced => "tsr_balanced",
            Self::TsrPerformance => "tsr_perf",
            Self::FsrUltraQuality => "fsr_ultra",
            Self::FsrQuality => "fsr_quality",
            Self::FsrBalanced => "fsr_balanced",
            Self::FsrPerformance => "fsr_perf",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "NATIVE (100%)",
            Self::TaaNative => "TAA NATIVE (100%)",
            Self::TsrQuality => "TSR QUALITY (67%)",
            Self::TsrBalanced => "TSR BALANCED (59%)",
            Self::TsrPerformance => "TSR PERF (50%)",
            Self::FsrUltraQuality => "FSR 1.0 ULTRA (77%)",
            Self::FsrQuality => "FSR 1.0 QUALITY (67%)",
            Self::FsrBalanced => "FSR 1.0 BALANCED (59%)",
            Self::FsrPerformance => "FSR 1.0 PERF (50%)",
        }
    }

    /// Internal 3D render scale factor relative to native swapchain resolution.
    pub fn render_scale(self) -> f32 {
        match self {
            Self::Off | Self::TaaNative => 1.0,
            Self::FsrUltraQuality => 0.77,
            Self::TsrQuality | Self::FsrQuality => 0.67,
            Self::TsrBalanced | Self::FsrBalanced => 0.59,
            Self::TsrPerformance | Self::FsrPerformance => 0.50,
        }
    }

    /// True when temporal accumulation + Halton(2,3) jitter + depth reprojection is active.
    pub fn is_temporal(self) -> bool {
        matches!(
            self,
            Self::TaaNative | Self::TsrQuality | Self::TsrBalanced | Self::TsrPerformance
        )
    }

    /// True when spatial FSR 1.0 EASU+RCAS upsampling runs directly in the post pass.
    #[allow(dead_code)]
    pub fn is_spatial_fsr(self) -> bool {
        matches!(
            self,
            Self::FsrUltraQuality | Self::FsrQuality | Self::FsrBalanced | Self::FsrPerformance
        )
    }

    /// Base current-frame blend weight for temporal accumulation (lower = smoother TAA/TSR).
    pub fn temporal_alpha(self) -> f32 {
        match self {
            Self::TaaNative => 0.12,
            Self::TsrQuality => 0.14,
            Self::TsrBalanced => 0.15,
            Self::TsrPerformance => 0.17,
            _ => 1.0,
        }
    }

    /// RCAS sharpening strength (0.0 = off, higher = crisper voxel edges).
    pub fn rcas_sharpness(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::TaaNative => 0.25,
            Self::TsrQuality => 0.38,
            Self::TsrBalanced => 0.48,
            Self::TsrPerformance => 0.58,
            Self::FsrUltraQuality => 0.35,
            Self::FsrQuality => 0.50,
            Self::FsrBalanced => 0.62,
            Self::FsrPerformance => 0.72,
        }
    }

    pub fn is_active(self) -> bool {
        self != Self::Off
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::TaaNative,
            Self::TaaNative => Self::TsrQuality,
            Self::TsrQuality => Self::TsrBalanced,
            Self::TsrBalanced => Self::TsrPerformance,
            Self::TsrPerformance => Self::FsrUltraQuality,
            Self::FsrUltraQuality => Self::FsrQuality,
            Self::FsrQuality => Self::FsrBalanced,
            Self::FsrBalanced => Self::FsrPerformance,
            Self::FsrPerformance => Self::Off,
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "taa" | "taa_native" => Self::TaaNative,
            "tsr" | "tsr_quality" | "dlss" | "xess" | "metalfx" | "fsr2" => Self::TsrQuality,
            "tsr_balanced" | "tsr_bal" => Self::TsrBalanced,
            "tsr_perf" | "tsr_performance" => Self::TsrPerformance,
            "fsr_ultra" | "ultra" | "uq" => Self::FsrUltraQuality,
            "fsr_quality" | "quality" | "fsr" => Self::FsrQuality,
            "fsr_balanced" | "balanced" | "bal" => Self::FsrBalanced,
            "fsr_perf" | "perf" | "performance" => Self::FsrPerformance,
            _ => Self::Off,
        }
    }

    /// Compute internal 3D render target dimensions for a given swapchain size.
    pub fn internal_size(self, native_w: u32, native_h: u32) -> (u32, u32) {
        let scale = self.render_scale();
        let rw = ((native_w as f32 * scale).round() as u32).clamp(160, native_w.max(160));
        let rh = ((native_h as f32 * scale).round() as u32).clamp(90, native_h.max(90));
        (rw, rh)
    }

    /// 16-sample Halton(2, 3) sub-pixel jitter offset in NDC space `[-1/W, +1/W]`.
    pub fn halton_jitter_ndc(
        self,
        frame_index: u64,
        internal_w: u32,
        internal_h: u32,
    ) -> (f32, f32) {
        if !self.is_temporal() {
            return (0.0, 0.0);
        }
        const HALTON_2_3: [(f32, f32); 16] = [
            (0.500000, 0.333333),
            (0.250000, 0.666667),
            (0.750000, 0.111111),
            (0.125000, 0.444444),
            (0.625000, 0.777778),
            (0.375000, 0.222222),
            (0.875000, 0.555556),
            (0.062500, 0.888889),
            (0.562500, 0.037037),
            (0.312500, 0.370370),
            (0.812500, 0.703704),
            (0.187500, 0.148148),
            (0.687500, 0.481481),
            (0.437500, 0.814815),
            (0.937500, 0.259259),
            (0.031250, 0.592593),
        ];
        let (hx, hy) = HALTON_2_3[(frame_index as usize) & 15];
        let jx = (hx - 0.5) * 2.0 / internal_w.max(1) as f32;
        let jy = (hy - 0.5) * 2.0 / internal_h.max(1) as f32;
        (jx, jy)
    }
}

/// Detect which native vendor hardware upscaler the current GPU adapter could accelerate
/// if the proprietary vendor SDK is linked (otherwise RustCraft uses cross-platform WGSL TSR/FSR).
pub fn detect_vendor_upscaler_hint(adapter_name: &str) -> &'static str {
    let lower = adapter_name.to_ascii_lowercase();
    if lower.contains("nvidia") || lower.contains("geforce") || lower.contains("rtx") {
        "WGSL TSR/FSR (DLSS-READY HOOK)"
    } else if lower.contains("apple") {
        "WGSL TSR/FSR (METALFX-READY HOOK)"
    } else if lower.contains("intel") || lower.contains("arc") {
        "WGSL TSR/FSR (XESS-READY HOOK)"
    } else {
        "WGSL TSR + FSR 1.0"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halton_jitter_is_zero_when_non_temporal_and_bounded_when_temporal() {
        assert_eq!(
            UpscalerMode::Off.halton_jitter_ndc(5, 1280, 720),
            (0.0, 0.0)
        );
        assert_eq!(
            UpscalerMode::FsrQuality.halton_jitter_ndc(5, 858, 482),
            (0.0, 0.0)
        );
        for frame in 0..16 {
            let (jx, jy) = UpscalerMode::TsrQuality.halton_jitter_ndc(frame, 858, 482);
            assert!(jx.abs() <= 1.0 / 858.0 + 1e-6);
            assert!(jy.abs() <= 1.0 / 482.0 + 1e-6);
        }
    }

    #[test]
    fn upscaler_parse_and_cycle_cover_all_modes() {
        assert_eq!(UpscalerMode::parse("taa"), UpscalerMode::TaaNative);
        assert_eq!(UpscalerMode::parse("dlss"), UpscalerMode::TsrQuality);
        assert_eq!(UpscalerMode::parse("fsr"), UpscalerMode::FsrQuality);
        let mut m = UpscalerMode::Off;
        for _ in 0..9 {
            m = m.cycle();
        }
        assert_eq!(m, UpscalerMode::Off);
    }
}
