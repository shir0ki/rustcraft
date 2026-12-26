#![allow(clippy::too_many_arguments, clippy::type_complexity)]
use rc_gameplay::ambient_fx;
pub use rc_assets::armor;
pub mod assets {
    pub use rc_assets::*;
    pub use rc_hud::vanilla_ui_sprites;
}
pub use rc_audio as audio;
pub use rc_net::auth_worker;
use rc_gameplay::camera;
use rc_entity_meshes::chest;
mod cli;
use rc_gameplay::commands;
mod frame_render;
mod input;
mod interaction;
#[cfg(feature = "offline-sandbox")]
pub use rc_platform::local_server;
mod net_dispatch;
mod simulation;
mod ui_actions;

#[cfg(target_os = "android")]
pub use cli::android_main;
use cli::{build_all_meshes, find_spawn, load_registry_for_network, normal_to_mc_face};
use rc_entity_meshes::block_entities;
use rc_platform::debug_overlays;
pub use rc_gameplay::drops;
use rc_ui::edition;
use rc_gameplay::entities;
use rc_entity_meshes::entity_meshes;
use rc_device::gamepad;
pub use rc_config::i18n;
pub use rc_inventory as inventory;
#[cfg(feature = "offline-sandbox")]
use rc_gameplay::mobs;
pub use rc_net::net_bridge;
use rc_platform::net_cache;
use rc_gameplay::particles;
use rc_platform::platform;
use rc_gameplay::projectiles;
pub use rc_renderer as renderer;
pub use rc_renderer::screenshot;
pub use rc_net::server_pinger;
mod settings {
    pub use crate::input::keybinds::mouse_button_to_bind_name;
    pub use rc_config::settings::*;
}
pub use rc_shaders as shaders;
use rc_device::touch;
pub use rc_ui as ui;
use rc_device::upscaler;
use rc_hud::vanilla_atmosphere;
use rc_hud::vanilla_models;
use rc_ui::vanilla_polish;
pub use rc_audio::vanilla_sounds;
use rc_hud::vanilla_systems;
use rc_gameplay::vanilla_visuals;
pub use rc_gameplay::weather;
#[cfg(feature = "offline-sandbox")]
pub use rc_gameplay::worldgen;

mod app;

pub(crate) use app::*;
pub(crate) use input::keybinds::ControlSettingsInputExt;
pub use cli::run_desktop_cli;

/// Primary desktop entrypoint for RustCraft.
pub fn run() {
    cli::run_desktop_cli();
}
