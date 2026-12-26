//! Pure configuration, localization (`i18n`), OS path discovery, and log/secret redaction helpers.
//!
//! Intentionally free of GPU (`wgpu`), windowing (`winit`), UI (`egui`), audio (`rodio`),
//! async runtime (`tokio`), and authentication (`rc-auth`) dependencies.

pub mod audio_settings;
pub mod i18n;
pub mod paths;
pub mod redact;

pub mod settings;
