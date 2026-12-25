//! Minimal dark `egui` theme and CJK font registration for auxiliary launcher/settings UI.
//!
//! Palette:
//! - Window / panel background: `#14171D`
//! - Surface / widget fill:     `#1D212A`
//! - Border / hairline stroke:  `#2C3240`
//! - Accent / selection:        `#4CC38A`
//!
//! In-game 3D world rendering and the vanilla pixel HUD remain independent of `egui`.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};

pub const BG_PRIMARY: Color32 = Color32::from_rgb(0x14, 0x17, 0x1D);
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x1D, 0x21, 0x2A);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x2C, 0x32, 0x40);
pub const ACCENT_EMERALD: Color32 = Color32::from_rgb(0x4C, 0xC3, 0x8A);

/// Apply RustCraft's minimal dark `egui` theme and register the detected system CJK font
/// from `ui::unicode_font::load_cjk_font_bytes()`.
pub fn apply_minimal_dark_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(Color32::from_rgb(0xE6, 0xEA, 0xF2));
    visuals.window_fill = BG_PRIMARY;
    visuals.panel_fill = BG_PRIMARY;
    visuals.extreme_bg_color = BG_SURFACE;
    visuals.faint_bg_color = BG_SURFACE;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = ACCENT_EMERALD.gamma_multiply(0.32);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_EMERALD);
    visuals.hyperlink_color = ACCENT_EMERALD;

    visuals.widgets.noninteractive.bg_fill = BG_PRIMARY;
    visuals.widgets.noninteractive.weak_bg_fill = BG_PRIMARY;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);

    visuals.widgets.inactive.bg_fill = BG_SURFACE;
    visuals.widgets.inactive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x24, 0x29, 0x34);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x24, 0x29, 0x34);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_EMERALD);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = Color32::from_rgb(0x28, 0x30, 0x3D);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x28, 0x30, 0x3D);
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, ACCENT_EMERALD);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    ctx.set_visuals(visuals);
    register_system_cjk_font(ctx);
}

/// Register the first available system CJK font detected by `unicode_font` into `egui`.
pub fn register_system_cjk_font(ctx: &egui::Context) {
    let Some((bytes, index)) = crate::ui::unicode_font::load_cjk_font_bytes() else {
        log::warn!("[rc-app/modern_ui] no system CJK font found for egui fallback");
        return;
    };
    let mut fonts = FontDefinitions::default();
    let mut data = FontData::from_owned(bytes);
    data.index = index;
    fonts
        .font_data
        .insert("rustcraft_cjk".to_owned(), Arc::new(data));
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .push("rustcraft_cjk".to_owned());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("rustcraft_cjk".to_owned());
    ctx.set_fonts(fonts);
}

/// Returns `true` when the active screen is hosted by the minimal-dark `egui` management layer.
/// In-game 3D rendering and the vanilla pixel HUD remain strictly `false` (zero overhead).
#[inline]
pub fn is_modern_management_screen(screen: crate::ui::ScreenState) -> bool {
    matches!(
        screen,
        crate::ui::ScreenState::AssetSetupWizard
            | crate::ui::ScreenState::VideoSettings
            | crate::ui::ScreenState::ShaderPacks
    )
}

/// Integration handle tying `egui`, `egui-wgpu`, and `egui-winit` together for auxiliary UI
/// surfaces (resource wizard, offline login card, video & shader settings).
pub struct ModernUiBackend {
    pub ctx: egui::Context,
    pub state: egui_winit::State,
    pub renderer: egui_wgpu::Renderer,
}

impl ModernUiBackend {
    pub fn new(
        window: &winit::window::Window,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
    ) -> Self {
        let ctx = egui::Context::default();
        apply_minimal_dark_theme(&ctx);
        let viewport_id = ctx.viewport_id();
        let state = egui_winit::State::new(
            ctx.clone(),
            viewport_id,
            window,
            Some(window.scale_factor() as f32),
            None,
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let renderer = egui_wgpu::Renderer::new(device, surface_format, None, 1, false);
        Self {
            ctx,
            state,
            renderer,
        }
    }

    /// Forward a `winit` event (including keyboard, pointer, and IME) to `egui`.
    pub fn on_window_event(
        &mut self,
        window: &winit::window::Window,
        event: &winit::event::WindowEvent,
    ) -> egui_winit::EventResponse {
        self.state.on_window_event(window, event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_theme_sets_expected_palette() {
        let ctx = egui::Context::default();
        apply_minimal_dark_theme(&ctx);
        let visuals = ctx.style().visuals.clone();
        assert_eq!(visuals.panel_fill, BG_PRIMARY);
        assert_eq!(visuals.extreme_bg_color, BG_SURFACE);
        assert_eq!(visuals.window_stroke.color, BORDER_SUBTLE);
        assert_eq!(visuals.selection.stroke.color, ACCENT_EMERALD);
    }
}
