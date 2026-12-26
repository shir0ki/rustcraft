//! OS platform integration, crash/blackbox logging, diagnostics overlays,
//! skin/resource-pack disk caches, capture helpers, and optional local vanilla server manager.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod capture;
pub mod debug_overlays;
#[cfg(feature = "offline-sandbox")]
pub mod local_server;
pub mod net_cache;
pub mod platform;
pub mod world_mode;

pub use world_mode::WorldGameMode;
