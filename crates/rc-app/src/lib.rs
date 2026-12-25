#![allow(clippy::too_many_arguments, clippy::type_complexity)]
mod ambient_fx;
pub mod armor;
pub mod assets;
mod audio;
mod auth_worker;
mod camera;
mod chest;
mod cli;
mod commands;
mod frame_render;
mod input;
mod interaction;
#[cfg(feature = "offline-sandbox")]
pub mod local_server;
mod net_dispatch;
mod simulation;
mod ui_actions;

#[cfg(target_os = "android")]
pub use cli::android_main;
use cli::{build_all_meshes, find_spawn, load_registry_for_network, normal_to_mc_face};
mod block_entities;
mod debug_overlays;
pub mod drops;
mod edition;
mod entities;
mod entity_meshes;
mod gamepad;
pub use rc_config::i18n;
pub mod inventory;
#[cfg(feature = "offline-sandbox")]
mod mobs;
mod net_bridge;
mod net_cache;
mod particles;
mod platform;
mod projectiles;
pub mod renderer;
pub mod screenshot;
mod server_pinger;
mod settings;
pub mod shaders;
mod touch;
pub mod ui;
mod upscaler;
mod vanilla_atmosphere;
mod vanilla_models;
mod vanilla_polish;
mod vanilla_sounds;
mod vanilla_systems;
mod vanilla_visuals;
pub mod weather;
#[cfg(feature = "offline-sandbox")]
pub mod worldgen;

mod app;

pub(crate) use app::*;
pub use cli::run_desktop_cli;

/// Primary desktop entrypoint for RustCraft.
pub fn run() {
    cli::run_desktop_cli();
}
