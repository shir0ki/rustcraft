//! Integer-pixel-aligned Vanilla GUI viewport scaling, high-contrast toggle, and UI theme enums.

use std::sync::atomic::{AtomicBool, Ordering};

static HIGH_CONTRAST_MODE: AtomicBool = AtomicBool::new(false);

/// Set 1.19.4 Accessibility High Contrast UI theme mode (applied across buttons & panels).
pub fn set_high_contrast(enabled: bool) {
    HIGH_CONTRAST_MODE.store(enabled, Ordering::Relaxed);
}

/// Returns true when 1.19.4 Accessibility High Contrast UI theme is active.
pub fn is_high_contrast() -> bool {
    HIGH_CONTRAST_MODE.load(Ordering::Relaxed)
}

/// W70: Integer-pixel-aligned Vanilla GUI virtual coordinate system `(gui_w, gui_h) = (physical_w / scale, physical_h / scale)`.
/// Shared identically by all HUD bars (`182×22`), container panels (`176×166`), text baselines, and mouse/touch hit-testing
/// across 1080p / 2K / 4K / macOS Retina displays at any window size or `gui_scale` (`0=Auto`, `1..=4`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GuiViewport {
    pub physical_w: u32,
    pub physical_h: u32,
    pub scale: u32,
    pub gui_w: f32,
    pub gui_h: f32,
    pub px_ndc: f32,
    pub py_ndc: f32,
}

impl GuiViewport {
    /// Compute exact Vanilla integer GUI scale (`0=Auto`, `1..=4`) so logical dimensions remain >= 320×240.
    pub fn compute(physical_w: u32, physical_h: u32, gui_scale_setting: u8) -> Self {
        let pw = physical_w.max(1);
        let ph = physical_h.max(1);
        let mut scale = 1u32;
        let max_scale = if gui_scale_setting == 0 {
            6u32
        } else {
            (gui_scale_setting as u32).clamp(1, 4)
        };
        while scale < max_scale && pw / (scale + 1) >= 320 && ph / (scale + 1) >= 240 {
            scale += 1;
        }
        let gui_w = pw as f32 / scale as f32;
        let gui_h = ph as f32 / scale as f32;
        Self {
            physical_w: pw,
            physical_h: ph,
            scale,
            gui_w,
            gui_h,
            px_ndc: 2.0 / gui_w,
            py_ndc: 2.0 / gui_h,
        }
    }

    #[inline]
    pub fn aspect(&self) -> f32 {
        (self.physical_w as f32 / self.physical_h.max(1) as f32).max(0.5)
    }

    /// Snap an NDC X coordinate to the nearest exact physical pixel boundary.
    #[inline]
    pub fn snap_ndc_x(&self, nx: f32) -> f32 {
        let pw = self.physical_w as f32;
        let px = ((nx * 0.5 + 0.5) * pw).round();
        (px / pw) * 2.0 - 1.0
    }

    /// Snap an NDC Y coordinate to the nearest exact physical pixel boundary.
    #[inline]
    pub fn snap_ndc_y(&self, ny: f32) -> f32 {
        let ph = self.physical_h as f32;
        let py = ((0.5 - ny * 0.5) * ph).round();
        1.0 - (py / ph) * 2.0
    }

    /// Convert top-left logical GUI coordinates `(gx, gy)` to integer-snapped NDC `(nx, ny)`.
    #[inline]
    pub fn gui_to_ndc(&self, gx: f32, gy: f32) -> (f32, f32) {
        let nx = -1.0 + gx * self.px_ndc;
        let ny = 1.0 - gy * self.py_ndc;
        (self.snap_ndc_x(nx), self.snap_ndc_y(ny))
    }

    /// Convert NDC `(nx, ny)` back into top-left logical GUI coordinates `(gx, gy)`.
    #[inline]
    pub fn ndc_to_gui(&self, nx: f32, ny: f32) -> (f32, f32) {
        ((nx + 1.0) / self.px_ndc, (1.0 - ny) / self.py_ndc)
    }

    /// Convert physical window cursor position `(px, py)` (top-left origin) to NDC `(nx, ny)`.
    #[inline]
    pub fn physical_to_ndc(&self, px: f32, py: f32) -> (f32, f32) {
        let nx = (px / self.physical_w as f32) * 2.0 - 1.0;
        let ny = 1.0 - (py / self.physical_h as f32) * 2.0;
        (nx, ny)
    }

    /// Convert physical window cursor position `(px, py)` directly to logical GUI pixels `(gx, gy)`.
    #[inline]
    pub fn physical_to_gui(&self, px: f32, py: f32) -> (f32, f32) {
        (px / self.scale as f32, py / self.scale as f32)
    }
}

static ACTIVE_GUI_W: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1280);
static ACTIVE_GUI_H: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(720);
static ACTIVE_GUI_SCALE_SETTING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Update the active frame's physical resolution & `gui_scale` (`0=Auto`, `1..=4`).
pub fn set_active_gui_viewport(physical_w: u32, physical_h: u32, gui_scale_setting: u8) {
    ACTIVE_GUI_W.store(physical_w.max(1), Ordering::Relaxed);
    ACTIVE_GUI_H.store(physical_h.max(1), Ordering::Relaxed);
    ACTIVE_GUI_SCALE_SETTING.store(gui_scale_setting, Ordering::Relaxed);
}

/// Read the active frame's integer-aligned [`GuiViewport`].
pub fn active_gui_viewport() -> GuiViewport {
    GuiViewport::compute(
        ACTIVE_GUI_W.load(Ordering::Relaxed),
        ACTIVE_GUI_H.load(Ordering::Relaxed),
        ACTIVE_GUI_SCALE_SETTING.load(Ordering::Relaxed),
    )
}

/// Active logical GUI pixel height in NDC (`2.0 * scale / physical_h`).
#[inline]
pub fn vanilla_gui_px() -> f32 {
    active_gui_viewport().py_ndc
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum UiTheme {
    Java,
    Bedrock,
}

impl UiTheme {
    /// Default to Bedrock UI on Android/mobile and Java UI on Desktop.
    pub fn platform_default() -> Self {
        if cfg!(target_os = "android") {
            Self::Bedrock
        } else {
            Self::Java
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Java => Self::Bedrock,
            Self::Bedrock => Self::Java,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Java => "Java",
            Self::Bedrock => "Bedrock",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Java => "Java",
            Self::Bedrock => "Bedrock",
        }
    }

    pub fn as_cfg_str(self) -> &'static str {
        match self {
            Self::Java => "java",
            Self::Bedrock => "bedrock",
        }
    }

    pub fn from_cfg_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "bedrock" | "pe" | "oreui" => Self::Bedrock,
            "java" | "classic" => Self::Java,
            _ => Self::platform_default(),
        }
    }
}

/// Visual role of a button for theme-appropriate color & bevel styling.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ButtonStyle {
    Normal,
    Primary,
    Danger,
    Disabled,
}
