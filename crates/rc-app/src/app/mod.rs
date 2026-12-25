//! Application core decomposed into `state`, `lifecycle`, and `tick`.

pub(crate) mod lifecycle;
pub(crate) mod state;
pub(crate) mod tick;

pub(crate) use state::*;

pub(crate) use std::collections::{HashMap, HashSet};
pub(crate) use std::path::PathBuf;
pub(crate) use std::sync::Arc;
pub(crate) use std::sync::mpsc::{self, Receiver};
pub(crate) use std::time::{Duration, Instant};

pub(crate) use glam::Vec3;
pub(crate) use rayon::prelude::*;
pub(crate) use rc_data::blocks::{
    ENCHANTING_TABLE, LEVER_OFF, LEVER_ON, NETHER_PORTAL, OAK_DOOR_CLOSED, OAK_DOOR_OPEN, RED_BED,
    can_harvest_drop, mining_props,
};
pub(crate) use rc_mesh::{PackedVertex, SectionMesh, mesh_section};
pub(crate) use rc_proto::{WorldEvent, ping_server};
pub(crate) use rc_sim::{
    MoveInput, PlayerState, RaycastHit, TICK_DT_SECS, Vec3 as SimVec3, raycast_block,
};
pub(crate) use rc_world::dimension::Dimension;
#[cfg(feature = "offline-sandbox")]
pub(crate) use rc_world::redstone::RedstoneNetwork;
pub(crate) use rc_world::{BlockRegistry, BlockStateId, SectionPos, World};
pub(crate) use winit::application::ApplicationHandler;
pub(crate) use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent,
};
pub(crate) use winit::event_loop::{ActiveEventLoop, EventLoop};
pub(crate) use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
pub(crate) use winit::window::{CursorGrabMode, Window, WindowId};

pub(crate) use crate::assets::{
    VanillaAtlas, load_vanilla_atlas, load_vanilla_atlas_with_progress,
};
pub(crate) use crate::audio::{SoundEngine, SoundEvent, extract_vanilla_assets_to};
pub(crate) use crate::block_entities::BlockEntityStore;
pub(crate) use crate::camera::{Camera, CameraPerspective};
pub(crate) use crate::chest::ChestStore;
pub(crate) use crate::commands::{CommandAction, parse_host_port, parse_local_command};
pub(crate) use crate::drops::DroppedItemStore;
pub(crate) use crate::edition::{EditionState, NoticeKind};
pub(crate) use crate::entities::EntityStore;
pub(crate) use crate::gamepad::{GamepadAction, GamepadManager};
pub(crate) use crate::inventory::{GameMode, ItemAction, PlayerInventory, StatusEffectKind};
#[cfg(feature = "offline-sandbox")]
pub(crate) use crate::mobs::MobStore;
pub(crate) use crate::net_bridge::{NetBridge, NetEvent, apply_chunk_to_world};
pub(crate) use crate::particles::ParticleStore;
pub(crate) use crate::projectiles::ProjectileStore;
pub(crate) use crate::renderer::{
    EntityRenderInfo, GpuRenderer, HeldItemRenderInfo, HotbarIcon, OffhandRenderInfo, UiOverlayData,
};
pub(crate) use crate::server_pinger::ServerPinger;
pub(crate) use crate::settings::ClientSettings;
pub(crate) use crate::shaders::ShaderRegistry;
pub(crate) use crate::touch::{TouchController, TouchEventOut};
pub(crate) use crate::ui::multiplayer_hud::MultiplayerHudState;
pub(crate) use crate::ui::theme::UiTheme;
pub(crate) use crate::ui::{ScreenState, UiAction, UiHitbox};
pub(crate) use crate::upscaler::{UpscalerMode, detect_vendor_upscaler_hint};
pub(crate) use crate::weather::{WeatherKind, WeatherState};
#[cfg(feature = "offline-sandbox")]
pub(crate) use crate::worldgen::{generate_end_world, generate_nether_world, generate_world};
pub(crate) use rc_data::blocks::{
    CHEST, CRAFTING_TABLE, DIRT, FURNACE, GRASS, POPPY, TALL_GRASS, TORCH, WATER,
};
