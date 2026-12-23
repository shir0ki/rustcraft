pub mod armor;
pub mod assets;
mod audio;
mod auth_worker;
pub mod game_assets;
pub mod local_server;
mod camera;
mod chest;
mod commands;
mod ambient_fx;
mod cli;
mod frame_render;
mod input;
mod interaction;
mod net_dispatch;
mod simulation;
mod ui_actions;

pub use cli::run_desktop_cli;
#[cfg(target_os = "android")]
pub use cli::android_main;
use cli::{
    build_all_meshes, find_spawn, load_registry_for_network,
    normal_to_mc_face,
};
mod entities;
mod entity_meshes;
mod mobs;
pub mod inventory;
mod net_bridge;
mod server_pinger;
mod particles;
mod platform;
pub mod renderer;
pub mod screenshot;
mod debug_overlays;
mod net_cache;
mod vanilla_systems;
pub mod i18n;
mod vanilla_atmosphere;
mod vanilla_models;
mod vanilla_polish;
mod vanilla_sounds;
mod vanilla_visuals;
mod settings;
#[cfg(feature = "optifine")]
mod optifine;
mod shaders;
pub mod ui;
mod block_entities;
pub mod drops;
mod edition;
mod frustum;
mod gamepad;
mod projectiles;
mod touch;
mod upscaler;
pub mod weather;
pub mod worldgen;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::Vec3;
use rayon::prelude::*;
use rc_auth::GameSession;
use rc_data::blocks::{
    ENCHANTING_TABLE, LEVER_OFF, LEVER_ON, NETHER_PORTAL, OAK_DOOR_CLOSED, OAK_DOOR_OPEN,
    RED_BED, break_duration_secs,
    can_harvest_drop, mining_props,
};
use rc_mesh::{PackedVertex, SectionMesh, mesh_section};
use rc_proto::{WorldEvent, ping_server};
use rc_sim::{MoveInput, PlayerState, RaycastHit, TICK_DT_SECS, Vec3 as SimVec3, raycast_block};
use rc_world::dimension::Dimension;
use rc_world::redstone::RedstoneNetwork;
use rc_world::{BlockRegistry, BlockStateId, SectionPos, World};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

use crate::assets::{VanillaAtlas, load_vanilla_atlas, load_vanilla_atlas_with_progress};
use crate::audio::{SoundEngine, SoundEvent, extract_vanilla_assets_to};
use crate::camera::{Camera, CameraPerspective};
use crate::server_pinger::ServerPinger;
use crate::block_entities::BlockEntityStore;
use crate::drops::DroppedItemStore;
use crate::edition::{EditionState, NoticeKind};
use crate::gamepad::{GamepadAction, GamepadManager};
use crate::projectiles::ProjectileStore;
use crate::touch::{TouchController, TouchEventOut};
use crate::chest::ChestStore;
use crate::commands::{CommandAction, parse_host_port, parse_local_command};
use crate::entities::EntityStore;
use crate::mobs::MobStore;
use crate::inventory::{GameMode, ItemAction, ItemStack, PlayerInventory, StatusEffectKind};
use crate::net_bridge::{NetBridge, NetEvent, apply_chunk_to_world};
use crate::particles::ParticleStore;
use crate::renderer::{EntityRenderInfo, GpuRenderer, HeldItemRenderInfo, HotbarIcon, OffhandRenderInfo, UiOverlayData};
use crate::settings::ClientSettings;
use crate::shaders::ShaderRegistry;
use crate::ui::multiplayer_hud::MultiplayerHudState;
use crate::ui::theme::UiTheme;
use crate::ui::{ScreenState, UiAction, UiHitbox};
use crate::upscaler::{UpscalerMode, detect_vendor_upscaler_hint};
use crate::weather::{WeatherKind, WeatherState};
use crate::worldgen::{
    CHEST, CHUNK_RADIUS, CRAFTING_TABLE, DIRT, FURNACE, GLASS, GRASS, MAX_SECTION_Y,
    OAK_LEAVES, OAK_LOG, OAK_PLANKS, OAK_SLAB, POPPY, SAND, TALL_GRASS, TORCH, WATER,
    generate_end_world, generate_nether_world, generate_world,
};

const REACH_DISTANCE: f64 = 6.0;

#[derive(Clone)]
struct LaunchConfig {
    mode: LaunchMode,
    jar_override: Option<PathBuf>,
    blocks_json_override: Option<PathBuf>,
    backend_override: Option<String>,
}

#[derive(Clone)]
enum LaunchMode {
    LocalDemo,
    Connect {
        host: String,
        port: u16,
        username: String,
        protocol_version: Option<i32>,
    },
}

struct LoadDonePayload {
    registry: BlockRegistry,
    world: World,
    mesh_cache: HashMap<SectionPos, SectionMesh>,
    spawn_pos: SimVec3,
    atlas: VanillaAtlas,
    panorama: Option<crate::assets::VanillaPanorama>,
    net: Option<NetBridge>,
    summary: String,
    integrity_report: game_assets::IntegrityReport,
    assets_updated: bool,
}

enum LoadMsg {
    Progress {
        progress: f32,
        stage: String,
        detail: String,
    },
    Failed {
        stage: String,
        detail: String,
    },
    Done(Box<LoadDonePayload>),
}

struct LoadingState {
    rx: Receiver<LoadMsg>,
    target_progress: f32,
    display_progress: f32,
    stage: String,
    detail: String,
    ready_payload: Option<LoadMsg>,
    init_gpu_pending: bool,
    failed: bool,
}

struct ChatEntry {
    text: String,
    created: Instant,
}

struct App {
    launch: LaunchConfig,
    window: Option<Arc<Window>>,
    renderer: Option<GpuRenderer>,
    loading: Option<LoadingState>,
    fade_out_start: Option<Instant>,
    fade_detail: String,
    registry: BlockRegistry,
    world: World,
    mesh_cache: HashMap<SectionPos, SectionMesh>,
    section_biomes: HashMap<SectionPos, u32>,
    inventory: PlayerInventory,
    screen: ScreenState,
    ui_hitboxes: Vec<UiHitbox>,
    cursor_ndc: (f32, f32),
    weather: WeatherState,
    chests: ChestStore,
    block_entities: BlockEntityStore,
    drops: DroppedItemStore,
    gamepad: GamepadManager,
    touch: TouchController,
    ui_theme: UiTheme,
    edition_state: EditionState,
    remote_window_id: Option<i32>,
    remote_window_state_id: i32,
    projectiles: ProjectileStore,
    redstone: RedstoneNetwork,
    day_count: u32,
    spawn_point: [f64; 3],
    dimension: Dimension,
    dim_worlds: HashMap<Dimension, (World, BlockEntityStore, ChestStore)>,
    reconciliation: rc_sim::reconciliation::ReconciliationState,
    auth_worker: auth_worker::AuthWorker,
    portal_timer: f32,
    mobs: MobStore,
    fov_deg: f32,
    mouse_sens: f32,
    particles: ParticleStore,
    audio: SoundEngine,
    settings: ClientSettings,
    config_path: PathBuf,
    shaders: ShaderRegistry,
    upscaler: UpscalerMode,
    #[cfg(feature = "optifine")]
    optifine: crate::optifine::OptiFineRuntime,
    bloom_enabled: bool,
    hand_swing: f32,
    equip_progress: f32,
    last_selected_slot: usize,
    walk_bob: f32,
    held_label_timer: Instant,
    damage_flash: f32,
    was_on_ground: bool,
    fall_peak_y: f64,
    was_underwater: bool,
    underwater_blend: f32,
    mining_held: bool,
    mining_target: Option<[i32; 3]>,
    mining_elapsed: f32,
    mining_duration: f32,
    player: PlayerState,
    camera: Camera,
    fly_mode: bool,
    fly_speed_mult: f32,
    /// 1.18 Singleplayer World Autosave Indicator countdown (seconds remaining)
    autosave_indicator_timer: f32,
    cursor_grabbed: bool,
    keys: HashSet<KeyCode>,
    sun_angle: f32,
    fast_time: bool,
    start_time: Instant,
    last_frame: Instant,
    tick_accum: f64,
    fps_timer: Instant,
    fps_frames: u32,
    last_fps: f32,
    status_toast: Option<(String, Instant)>,
    net: Option<NetBridge>,
    net_protocol: Option<i32>,
    net_move_timer: Instant,
    local_entity_id: i32,
    was_sneaking: bool,
    was_sprinting: bool,
    active_username: String,
    mp_hud: MultiplayerHudState,
    server_pinger: ServerPinger,
    entities: EntityStore,
    chat_input: String,
    chat_history: Vec<ChatEntry>,
    show_debug_hud: bool,
    hide_hud: bool,
    offhand_slot: Option<(i32, i32)>,
    chat_sent_history: Vec<String>,
    chat_sent_cursor: Option<usize>,
    chat_suggestions: Vec<String>,
    chat_suggestion_idx: usize,
    chat_suggest_seq: i32,
    chat_scroll: usize,
    debug_chunk_borders: bool,
    debug_hitboxes: bool,
    may_fly_server: bool,
    speed_effect_amp: i32,
    touch_tab_toggle: bool,
    remote_block_cracks: HashMap<[i32; 3], (u8, Instant)>,
    net_cache: net_cache::NetAssetCache,
    teams: vanilla_systems::TeamRegistry,
    world_border: vanilla_systems::WorldBorderState,
    frame_graph: vanilla_systems::FrameTimeGraph,
    #[allow(dead_code)]
    keybinds: vanilla_systems::KeybindConfig,
    sound_mixer: vanilla_systems::SoundMixerConfig,
    riding_vehicle_id: Option<i32>,
    #[allow(dead_code)]
    lan_servers: Vec<rc_proto::lan_discovery::LanServer>,
    recipe_book: ui::bedrock_recipe_book::BedrockRecipeBookState,
    subtitles: ui::subtitles::SubtitleOverlayState,
    vanilla_modals: ui::vanilla_modals::VanillaModalState,
    atlas_animator: vanilla_visuals::AnimatedAtlasDriver,
    map_store: vanilla_visuals::MapCanvasStore,
    elytra_gliding: bool,
    last_jump_tap_secs: f32,
    bow_charge_secs: f32,
    bedrock_native: ui::bedrock_native::BedrockNativeUiState,
    fp_arm: vanilla_models::FirstPersonArmState,
    spectator: vanilla_models::SpectatorState,
    totem_anim: vanilla_atmosphere::TotemPopAnim,
    clouds_3d: vanilla_atmosphere::FancyCloudLayer,
    ambience: vanilla_sounds::VanillaAmbienceState,
    i18n: i18n::VanillaI18n,
    screen_filters: vanilla_polish::ScreenFilterState,
    debug_tools: vanilla_polish::DebugToolsState,
    ime_state: vanilla_polish::ImeInputState,
    skin_cache: vanilla_polish::SkinAtlasCache,
    combat: rc_sim::vanilla_mechanics::CombatState,
    registry_store: rc_proto::java_registry::VanillaRegistryStore,
    async_mesher: rc_mesh::async_pool::PriorityMeshPool,
    atlas_reload_rx: Option<mpsc::Receiver<(assets::VanillaAtlas, Option<[u8; 16]>, String)>>,
    blindness_timer: f32,
    sleeping: bool,
    sleeping_fade: f32,
    torch_fx_accum: f32,
    gamepad_connected: bool,
    save_path: PathBuf,
    assets_root: PathBuf,
    integrity_report: game_assets::IntegrityReport,
    local_server: Option<local_server::LocalJavaServer>,
    pending_local_connect: Option<(String, u16, Instant)>,
    pending_local_world_cfg: Option<local_server::LocalWorldConfig>,
    local_worlds: Vec<local_server::LocalWorldSummary>,
    selected_world_idx: usize,
    pending_delete_world: Option<String>,
    create_world_draft: local_server::LocalWorldConfig,
    create_world_seed_focused: bool,
    nav_stack: Vec<ScreenState>,
    language_search: String,
    language_scroll: usize,
    world_search: String,
    world_scroll: usize,
    selected_server_idx: usize,
    connecting_mp_name: Option<String>,
    connecting_mp_status: String,
    server_form_editing_idx: Option<usize>,
    server_form_name: String,
    server_form_addr: String,
    server_form_addr_focused: bool,
    force_unicode_font: bool,
    sodium_video_tab: u8,
    last_iris_shader_id: String,
    keybind_scroll: usize,
    keybind_listening: Option<usize>,
    sneak_toggled_on: bool,
    sprint_toggled_on: bool,
}

impl App {
    fn new_loading(launch: LaunchConfig) -> Self {
        let now = Instant::now();
        let save_path = platform::resolve_save_path();
        let config_path = ClientSettings::config_path_from_save(&save_path);
        let settings = ClientSettings::load(&config_path);
        crate::i18n::set_language(&settings.language);
        let mut shader_dirs: Vec<PathBuf> = vec![PathBuf::from("shaders")];
        if let Some(data_dir) = platform::user_data_dir() {
            shader_dirs.push(data_dir.join("shaders"));
        }
        let shader_dir_refs: Vec<&std::path::Path> = shader_dirs.iter().map(|p| p.as_path()).collect();
        let shaders = ShaderRegistry::discover(&shader_dir_refs, &settings.shader_pack);
        let upscaler = UpscalerMode::parse(&settings.upscaler);
        #[cfg(feature = "optifine")]
        let optifine = crate::optifine::OptiFineRuntime::load_from_save(&save_path);
        println!(
            "[shaders] active=\"{}\" ({} packs available)",
            shaders.active().display_name(),
            shaders.packs().len()
        );
        let assets_root = game_assets::unified_assets_root();
        // Defer JAR lang overlay & SHA-256 asset integrity verification to `spawn_loader()`
        // so the native splash window opens instantaneously (<0.3s) with a live progress bar.
        let integrity_report = game_assets::IntegrityReport {
            root: assets_root.clone(),
            ..Default::default()
        };
        let mut audio = SoundEngine::init();
        audio.apply_settings(&settings.audio);
        if !settings.music_enabled && audio.music_enabled {
            audio.toggle_music();
        }
        println!(
            "[audio] unified assets ({}) -> {} vanilla SFX + {} music tracks",
            assets_root.display(),
            audio.sfx_count,
            audio.music_tracks.len()
        );
        let init_subtitles = settings.audio.show_subtitles;
        Self {
            launch,
            window: None,
            renderer: None,
            loading: None,
            fade_out_start: None,
            fade_detail: String::new(),
            registry: BlockRegistry::bootstrap_vanilla_subset(),
            world: World::new(),
            mesh_cache: HashMap::new(),
            section_biomes: HashMap::new(),
            inventory: PlayerInventory::new_empty_survival(),
            screen: ScreenState::MainMenu,
            sodium_video_tab: 0,
            last_iris_shader_id: "bsl".to_owned(),
            keybind_scroll: 0,
            keybind_listening: None,
            sneak_toggled_on: false,
            sprint_toggled_on: false,
            ui_hitboxes: Vec::new(),
            cursor_ndc: (0.0, 0.0),
            weather: WeatherState::new(),
            chests: ChestStore::new(),
            block_entities: BlockEntityStore::new(),
            drops: DroppedItemStore::new(),
            gamepad: GamepadManager::new(),
            touch: TouchController::new(),
            ui_theme: UiTheme::from_cfg_str(&settings.ui_theme),
            edition_state: EditionState::from_theme(UiTheme::from_cfg_str(&settings.ui_theme)),
            remote_window_id: None,
            remote_window_state_id: 0,
            projectiles: ProjectileStore::new(),
            redstone: RedstoneNetwork::new(),
            day_count: 0,
            spawn_point: [8.5, 16.0, 8.5],
            dimension: Dimension::Overworld,
            dim_worlds: HashMap::new(),
            reconciliation: rc_sim::reconciliation::ReconciliationState::new(),
            auth_worker: auth_worker::AuthWorker::new(),
            portal_timer: 0.0,
            mobs: MobStore::new(),
            fov_deg: settings.fov_deg,
            mouse_sens: settings.mouse_sens,
            particles: ParticleStore::new(),
            audio,
            shaders,
            upscaler,
            #[cfg(feature = "optifine")]
            optifine,
            bloom_enabled: settings.bloom_enabled,
            settings,
            config_path,
            hand_swing: 0.0,
            equip_progress: 1.0,
            last_selected_slot: 0,
            walk_bob: 0.0,
            held_label_timer: now,
            damage_flash: 0.0,
            was_on_ground: true,
            fall_peak_y: 20.0,
            was_underwater: false,
            underwater_blend: 0.0,
            mining_held: false,
            mining_target: None,
            mining_elapsed: 0.0,
            mining_duration: 0.0,
            player: PlayerState::spawn_at(SimVec3::new(0.5, 20.0, 0.5)),
            camera: Camera::new(Vec3::new(0.5, 21.62, 0.5), 0.42, -0.06),
            fly_mode: false,
            fly_speed_mult: 1.0,
            autosave_indicator_timer: 0.0,
            cursor_grabbed: false,
            keys: HashSet::new(),
            sun_angle: 0.72,
            fast_time: false,
            start_time: now,
            last_frame: now,
            tick_accum: 0.0,
            fps_timer: now,
            fps_frames: 0,
            last_fps: 0.0,
            status_toast: None,
            net: None,
            net_protocol: None,
            net_move_timer: now,
            local_entity_id: 0,
            was_sneaking: false,
            was_sprinting: false,
            active_username: "Player".to_owned(),
            mp_hud: MultiplayerHudState::new(),
            server_pinger: ServerPinger::new(),
            entities: EntityStore::new(),
            chat_input: String::new(),
            chat_history: Vec::new(),
            show_debug_hud: false,
            hide_hud: false,
            offhand_slot: None,
            chat_sent_history: Vec::new(),
            chat_sent_cursor: None,
            chat_suggestions: Vec::new(),
            chat_suggestion_idx: 0,
            chat_suggest_seq: 1,
            chat_scroll: 0,
            debug_chunk_borders: false,
            debug_hitboxes: false,
            may_fly_server: true,
            speed_effect_amp: 0,
            touch_tab_toggle: false,
            remote_block_cracks: HashMap::new(),
            net_cache: net_cache::NetAssetCache::new(save_path.parent().unwrap_or(std::path::Path::new("."))),
            teams: vanilla_systems::TeamRegistry::default(),
            world_border: vanilla_systems::WorldBorderState::default(),
            frame_graph: vanilla_systems::FrameTimeGraph::default(),
            keybinds: vanilla_systems::KeybindConfig::load(
                &save_path.parent().unwrap_or(std::path::Path::new(".")).join("keybinds.cfg"),
            ),
            sound_mixer: vanilla_systems::SoundMixerConfig::default(),
            riding_vehicle_id: None,
            lan_servers: Vec::new(),
            recipe_book: ui::bedrock_recipe_book::BedrockRecipeBookState::default(),
            subtitles: { let mut st = ui::subtitles::SubtitleOverlayState::default(); st.enabled = init_subtitles; st },
            vanilla_modals: ui::vanilla_modals::VanillaModalState::default(),
            atlas_animator: vanilla_visuals::AnimatedAtlasDriver::default(),
            map_store: vanilla_visuals::MapCanvasStore::default(),
            elytra_gliding: false,
            last_jump_tap_secs: -10.0,
            bow_charge_secs: 0.0,
            bedrock_native: ui::bedrock_native::BedrockNativeUiState::default(),
            fp_arm: vanilla_models::FirstPersonArmState::default(),
            spectator: vanilla_models::SpectatorState::default(),
            totem_anim: vanilla_atmosphere::TotemPopAnim::default(),
            clouds_3d: vanilla_atmosphere::FancyCloudLayer::default(),
            ambience: vanilla_sounds::VanillaAmbienceState::default(),
            i18n: i18n::VanillaI18n::default(),
            screen_filters: vanilla_polish::ScreenFilterState { view_bobbing_enabled: true, ..Default::default() },
            debug_tools: vanilla_polish::DebugToolsState::default(),
            ime_state: vanilla_polish::ImeInputState::default(),
            skin_cache: vanilla_polish::SkinAtlasCache::default(),
            combat: rc_sim::vanilla_mechanics::CombatState::default(),
            registry_store: rc_proto::java_registry::VanillaRegistryStore::default(),
            async_mesher: rc_mesh::async_pool::PriorityMeshPool::new(),
            atlas_reload_rx: None,
            blindness_timer: 0.0,
            sleeping: false,
            sleeping_fade: 0.0,
            torch_fx_accum: 0.0,
            gamepad_connected: false,
            save_path,
            assets_root,
            integrity_report,
            local_server: None,
            pending_local_connect: None,
            pending_local_world_cfg: None,
            local_worlds: Vec::new(),
            selected_world_idx: 0,
            pending_delete_world: None,
            create_world_draft: local_server::LocalWorldConfig::default(),
            create_world_seed_focused: false,
            nav_stack: Vec::new(),
            language_search: String::new(),
            language_scroll: 0,
            world_search: String::new(),
            world_scroll: 0,
            selected_server_idx: usize::MAX,
            connecting_mp_name: None,
            connecting_mp_status: String::new(),
            server_form_editing_idx: None,
            server_form_name: "Minecraft 服务器".to_owned(),
            server_form_addr: "127.0.0.1:25565".to_owned(),
            server_form_addr_focused: true,
            force_unicode_font: true,
        }
    }

    fn is_sneaking(&self) -> bool {
        if self.settings.controls.sneak_toggle {
            self.sneak_toggled_on
        } else {
            self.settings.controls.is_action_pressed(5, &self.keys)
        }
    }

    fn is_sprinting(&self) -> bool {
        let forward_held = self.settings.controls.is_action_pressed(0, &self.keys);
        if self.settings.controls.sprint_toggle {
            self.sprint_toggled_on && forward_held
        } else {
            self.settings.controls.is_action_pressed(6, &self.keys) && forward_held
        }
    }

    fn set_screen(&mut self, next: ScreenState) {
        if next == ScreenState::InGame || next == ScreenState::Dead || next == ScreenState::PauseMenu {
            if let Some(mut held) = self.inventory.cursor_item.take() {
                let cap = self.inventory.catalog[held.catalog_idx].max_stack;
                for slot in self.inventory.hotbar.iter_mut().chain(self.inventory.storage.iter_mut()) {
                    if held.count == 0 { break; }
                    if let Some(st) = slot.as_mut() {
                        if st.catalog_idx == held.catalog_idx && st.count < cap {
                            let add = (cap - st.count).min(held.count);
                            st.count += add;
                            held.count -= add;
                        }
                    }
                }
                if held.count > 0 {
                    let mut pending = Some(held);
                    for slot in self.inventory.hotbar.iter_mut().chain(self.inventory.storage.iter_mut()) {
                        if slot.is_none() {
                            *slot = pending.take();
                            break;
                        }
                    }
                }
            }
            if let Some(wid) = self.remote_window_id.take() {
                if let Some(net) = self.net.as_ref() {
                    net.send_container_close(wid);
                }
            }
        }
        self.screen = next;
        self.keys.clear();
        self.touch.cancel_all();
        self.reset_mining();
        self.set_cursor_grab(next.captures_cursor());
    }

    fn persist_settings(&mut self) {
        self.settings.fov_deg = self.fov_deg;
        self.settings.mouse_sens = self.mouse_sens;
        self.settings.shader_pack = self.shaders.active().id().to_owned();
        self.settings.upscaler = self.upscaler.id().to_owned();
        self.settings.bloom_enabled = self.bloom_enabled;
        self.settings.music_enabled = self.audio.music_enabled;
        self.settings.ui_theme = self.ui_theme.as_cfg_str().to_owned();
        self.settings.language = crate::i18n::active_lang_code();
        self.settings.save(&self.config_path);
    }

    fn apply_active_shader(&mut self) {
        let label = self.shaders.active().display_name().to_owned();
        if let Some(renderer) = self.renderer.as_mut() {
            if let Err(err) = renderer.apply_shader_pack(self.shaders.active()) {
                eprintln!("[shaders] failed to load '{label}': {err}");
                self.set_toast(format!("光影加载失败，已保留当前渲染管线: {label}"));
                self.push_chat(format!("SHADER ERROR ({label}): {err}"));
                return;
            }
        }
        self.persist_settings();
        self.set_toast(format!("Shader -> {label}"));
        self.push_chat(format!("SHADER PACK: {label}"));
    }

    fn reset_mining(&mut self) {
        self.mining_held = false;
        self.mining_target = None;
        self.mining_elapsed = 0.0;
        self.mining_duration = 0.0;
    }

    fn break_progress(&self) -> f32 {
        if self.mining_target.is_some() && self.mining_duration > 0.01 {
            (self.mining_elapsed / self.mining_duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn refresh_server_pings(&mut self) {
        let targets: Vec<(usize, String, u16, rc_proto::ServerEdition)> = self
            .settings
            .servers
            .iter()
            .enumerate()
            .take(4)
            .map(|(i, s)| {
                let (h, p) = parse_host_port(&s.address);
                (i, h.to_owned(), p, s.edition)
            })
            .collect();
        self.server_pinger.ping_all(targets);
    }

    fn push_chat(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        println!("[chat]  {text}");
        self.chat_history.push(ChatEntry {
            text,
            created: Instant::now(),
        });
        if self.chat_history.len() > 64 {
            self.chat_history.remove(0);
        }
    }

    fn spawn_loader(&mut self) {
        let (tx, rx) = mpsc::channel::<LoadMsg>();
        let launch = self.launch.clone();
        let assets_root = self.assets_root.clone();

        std::thread::Builder::new()
            .name("rc-loader".to_owned())
            .spawn(move || {
                let send = |progress: f32, stage: &str, detail: String| {
                    let _ = tx.send(LoadMsg::Progress {
                        progress,
                        stage: stage.to_owned(),
                        detail,
                    });
                };

                send(0.02, "CHECKING ASSETS", "正在检测统一目录 assets/ 文件完整性...".to_owned());
                let (integrity_report, assets_updated) =
                    match game_assets::auto_download_missing_assets_with_progress(
                        &assets_root,
                        |frac, stage, detail| {
                            send(0.02 + frac * 0.68, stage, detail);
                        },
                    ) {
                        Ok(sync) => {
                            let updated = sync.downloaded_client_jar
                                || sync.downloaded_server_jar
                                || sync.downloaded_sfx > 0
                                || sync.downloaded_music > 0;
                            if updated {
                                println!(
                                    "[assets-sync] synced {}: client_jar={}, server_jar={}, sfx={}, music={}",
                                    sync.version_id,
                                    sync.downloaded_client_jar,
                                    sync.downloaded_server_jar,
                                    sync.downloaded_sfx,
                                    sync.downloaded_music
                                );
                            }
                            (sync.report, updated)
                        }
                        Err(err) => {
                            eprintln!("[assets-sync] download failed: {err}");
                            let _ = tx.send(LoadMsg::Failed {
                                stage: "DOWNLOAD FAILED".to_owned(),
                                detail: err,
                            });
                            return;
                        }
                    };

                // Strict HMCL gate: do NOT load any game window if textures/server/music are still missing!
                let core_files_ok = integrity_report.textures_ok
                    && integrity_report.server_jar_ok
                    && integrity_report.music_ok;
                if !core_files_ok && launch.jar_override.is_none() {
                    let _ = tx.send(LoadMsg::Failed {
                        stage: "DOWNLOAD FAILED".to_owned(),
                        detail: integrity_report.summary_line(),
                    });
                    return;
                }

                send(0.74, "LOADING TEXTURES", "正在从官方 assets/minecraft.jar 载入材质与全景...".to_owned());
                let jar_lang_path = assets_root.join("minecraft.jar");
                if jar_lang_path.is_file() {
                    let _ = i18n::overlay_from_zip(&jar_lang_path);
                }
                let atlas = load_vanilla_atlas_with_progress(
                    launch.jar_override.as_deref(),
                    |done, total| {
                        let frac = (done as f32) / (total.max(1) as f32);
                        send(
                            0.74 + frac * 0.14,
                            "LOADING TEXTURES",
                            format!("TILES {done} / {total}"),
                        );
                    },
                );
                let panorama = atlas
                    .source_jar
                    .as_deref()
                    .and_then(crate::assets::load_vanilla_panorama);
                let atlas_summary = format!(
                    "{} TILES ({}X{})",
                    atlas.total_tiles, atlas.width, atlas.height
                );
                println!(
                    "[assets] loaded {} block + {} item textures ({} tiles, {}x{}, {:.1} MB), panorama={} from {}",
                    atlas.block_count,
                    atlas.item_count,
                    atlas.total_tiles,
                    atlas.width,
                    atlas.height,
                    atlas.rgba.len() as f32 / (1024.0 * 1024.0),
                    panorama.is_some(),
                    atlas
                        .source_jar
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "none".to_owned())
                );

                if let LaunchMode::Connect {
                    host,
                    port,
                    username,
                    protocol_version,
                } = launch.mode
                {
                    let registry = load_registry_for_network(
                        launch.blocks_json_override.as_deref(),
                        &atlas,
                    );
                    send(0.90, "CONNECTING SERVER", format!("{host}:{port}"));
                    let net = NetBridge::spawn(
                        host,
                        port,
                        username,
                        protocol_version,
                        rc_proto::ServerEdition::from_port(port),
                    );
                    let _ = tx.send(LoadMsg::Done(Box::new(LoadDonePayload {
                        registry,
                        world: World::new(),
                        mesh_cache: HashMap::new(),
                        spawn_pos: SimVec3::new(0.0, 64.0, 0.0),
                        atlas,
                        panorama,
                        net: Some(net),
                        summary: atlas_summary,
                                    integrity_report,
                        assets_updated,
                    })));
                    return;
                }

                // Pure Vanilla entry: ZERO built-in mini/demo world!
                // Opens Main Menu directly with official Mojang panorama; worlds are created & run by local Java server.
                let registry = load_registry_for_network(
                    launch.blocks_json_override.as_deref(),
                    &atlas,
                );
                send(0.92, "INIT GPU PIPELINES", atlas_summary.clone());
                let _ = tx.send(LoadMsg::Done(Box::new(LoadDonePayload {
                    registry,
                    world: World::new(),
                    mesh_cache: HashMap::new(),
                    spawn_pos: SimVec3::new(0.0, 64.0, 0.0),
                    atlas,
                    panorama,
                    net: None,
                    summary: atlas_summary,
                            integrity_report,
                    assets_updated,
                })));
            })
            .expect("spawn loader thread");

        self.loading = Some(LoadingState {
            rx,
            target_progress: 0.02,
            display_progress: 0.01,
            stage: "CHECKING ASSETS".to_owned(),
            detail: format!("PLATFORM {} | 正在检测统一资源目录 assets/", platform::platform_label()),
            ready_payload: None,
            init_gpu_pending: false,
            failed: false,
        });
    }

    fn poll_loader(&mut self, dt: f32) {
        let mut finalize_msg: Option<LoadMsg> = None;
        if let Some(ls) = self.loading.as_mut() {
            while let Ok(msg) = ls.rx.try_recv() {
                match msg {
                    LoadMsg::Progress { progress, stage, detail } => {
                        if progress > ls.target_progress {
                            ls.target_progress = progress;
                        }
                        ls.stage = stage;
                        ls.detail = detail;
                    }
                    LoadMsg::Failed { stage, detail } => {
                        ls.stage = stage;
                        ls.detail = detail;
                        ls.failed = true;
                        ls.init_gpu_pending = false;
                        ls.ready_payload = None;
                    }
                    done @ LoadMsg::Done(_) => {
                        ls.target_progress = 0.92;
                        ls.stage = "INIT GPU PIPELINES".to_owned();
                        ls.ready_payload = Some(done);
                        ls.init_gpu_pending = true;
                    }
                }
            }

            let lerp_rate = (dt * 7.5).min(1.0);
            ls.display_progress += (ls.target_progress - ls.display_progress) * lerp_rate;

            if ls.init_gpu_pending && ls.display_progress >= 0.80 {
                finalize_msg = ls.ready_payload.take();
            } else if ls.ready_payload.is_some() && ls.display_progress >= 0.88 {
                finalize_msg = ls.ready_payload.take();
            } else if ls.init_gpu_pending {
                ls.display_progress = (ls.display_progress + dt * 1.4).min(0.92);
                if ls.display_progress >= 0.86 {
                    finalize_msg = ls.ready_payload.take();
                }
            }
        }

        if let Some(LoadMsg::Done(payload)) = finalize_msg {
            let LoadDonePayload {
                registry,
                world,
                mesh_cache,
                spawn_pos,
                atlas,
                panorama,
                net,
                summary,
                integrity_report,
                assets_updated,
            } = *payload;
            self.integrity_report = integrity_report;
            if assets_updated {
                let mut new_audio = SoundEngine::init();
                new_audio.apply_settings(&self.settings.audio);
                if !self.settings.music_enabled && new_audio.music_enabled {
                    new_audio.toggle_music();
                }
                println!(
                    "[audio] reloaded after auto-download -> {} vanilla SFX + {} music tracks",
                    new_audio.sfx_count,
                    new_audio.music_tracks.len()
                );
                self.audio = new_audio;
            }
            let mut registry = registry;
            registry.bind_vanilla_tiles(|k| atlas.tile_index.get(k).copied());
            self.inventory.bind_atlas(&atlas, &registry);
            self.registry = registry;
            self.world = world;
            self.mesh_cache = mesh_cache;
            self.player = PlayerState::spawn_at(spawn_pos);
            self.fall_peak_y = spawn_pos.y;
            self.held_label_timer = Instant::now();
            self.camera = Camera::new(
                Vec3::new(
                    spawn_pos.x as f32,
                    (spawn_pos.y + 1.62) as f32,
                    spawn_pos.z as f32,
                ),
                0.42,
                -0.06,
            );
            self.camera.fov_radians = self.fov_deg.to_radians();
            self.net = net;

            if self.net.is_some() {
                self.screen = ScreenState::InGame;
                self.set_cursor_grab(true);
                self.push_chat("CONNECTING TO VANILLA SERVER... PRESS ENTER OR / FOR CHAT.");
            } else {
                self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                self.screen = ScreenState::MainMenu;
                self.set_cursor_grab(false);
            }

            let snapshot = self.snapshot_meshes();
            if let Some(renderer) = self.renderer.as_mut() {
                renderer.set_upscaler(self.upscaler);
                if let Some(pano) = panorama.as_ref() {
                    renderer.set_vanilla_panorama(pano);
                }
                let init_meshes = snapshot.into_iter().map(|(p, m, _)| (p, m)).collect();
                renderer.finish_world_init(&atlas, init_meshes, self.shaders.active());
                println!(
                    "[upscale] mode={}, backend={}",
                    self.upscaler.label(),
                    detect_vendor_upscaler_hint(&renderer.adapter_name)
                );
                println!(
                    "[gpu]   backend={}, adapter=\"{}\", draw_mode={}, sections={}, mega_vbo={} KB",
                    renderer.backend_name,
                    renderer.adapter_name,
                    if renderer.using_indirect() {
                        "MULTI_DRAW_INDIRECT"
                    } else {
                        "INSTANCED_FALLBACK"
                    },
                    renderer.section_count(),
                    renderer.mega_vbo_bytes / 1024
                );
            }
            self.fade_detail = summary;
            self.fade_out_start = Some(Instant::now());
            self.loading = None;
            self.last_frame = Instant::now();
            self.fps_timer = Instant::now();
            if let Some(w) = self.window.as_ref() {
                w.set_title(&format!(
                    "RustCraft v0.7 [{}] — Main Menu | E Inv | B Shaders | V Weather | G Mode | F3 Debug",
                    self.shaders.active().display_name()
                ));
            }
        }
    }

    fn execute_chat_line(&mut self, line: String) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(net) = &self.net {
            net.send_chat(trimmed.to_owned());
            self.push_chat(format!("<YOU> {trimmed}"));
            return;
        }

        match parse_local_command(trimmed) {
            CommandAction::SelectShader(opt_id) => {
                let changed = match opt_id {
                    Some(id) => {
                        if self.shaders.select_by_id(&id).is_some() {
                            true
                        } else {
                            self.push_chat(format!("UNKNOWN SHADER PACK: {id} (TRY /SHADER LIST)"));
                            false
                        }
                    }
                    None => {
                        self.shaders.cycle_next();
                        true
                    }
                };
                if changed {
                    self.apply_active_shader();
                }
            }
            CommandAction::SetUpscaler(arg) => {
                self.upscaler = match arg.as_deref() {
                    Some(s) => UpscalerMode::parse(s),
                    None => self.upscaler.cycle(),
                };
                if let Some(r) = self.renderer.as_mut() {
                    r.set_upscaler(self.upscaler);
                }
                self.persist_settings();
                self.set_toast(format!("Upscaler -> {}", self.upscaler.label()));
                self.push_chat(format!("UPSCALER: {}", self.upscaler.label()));
            }
            CommandAction::ListShaders => {
                let names: Vec<String> = self
                    .shaders
                    .packs()
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        if i == self.shaders.active_idx() {
                            format!("[{}]", p.id().to_ascii_uppercase())
                        } else {
                            p.id().to_ascii_uppercase()
                        }
                    })
                    .collect();
                self.push_chat(format!("SHADERS: {}", names.join(" | ")));
            }
            CommandAction::SetGamemode(val) => match val {
                Some(GameMode::Creative) => {
                    self.inventory.mode = GameMode::Creative;
                    self.fly_mode = true;
                    self.push_chat("GAMEMODE: CREATIVE");
                }
                Some(GameMode::Survival) => {
                    self.inventory.mode = GameMode::Survival;
                    self.fly_mode = false;
                    self.push_chat("GAMEMODE: SURVIVAL");
                }
                None => self.toggle_gamemode(),
            },
            CommandAction::SetWeather(val) => {
                let next = match val {
                    Some(k) => {
                        self.weather.set(k);
                        k
                    }
                    None => self.weather.cycle(),
                };
                self.set_toast(format!("Weather -> {}", next.label()));
                self.push_chat(format!("WEATHER SET TO {}", next.label()));
            }
            CommandAction::GiveItem(id, count) => {
                if self.inventory.give_item(&id, count) {
                    self.push_chat(format!("GAVE {count}X {}", id.to_ascii_uppercase()));
                } else {
                    self.push_chat(format!("UNKNOWN ITEM ID: {id}"));
                }
            }
            CommandAction::EffectGive(kind, secs) => {
                self.inventory.add_effect(kind, secs);
                self.push_chat(format!("APPLIED {} FOR {:.0}S", kind.label(), secs));
            }
            CommandAction::EffectClear => {
                self.inventory.clear_effects();
                self.push_chat("CLEARED ALL STATUS EFFECTS");
            }
            CommandAction::ToggleMusic => {
                let on = self.audio.toggle_music();
                self.push_chat(format!("MUSIC: {}", if on { "ON" } else { "PAUSED" }));
            }
            CommandAction::ToggleFly => {
                self.fly_mode = !self.fly_mode;
                self.push_chat(format!("FLY MODE: {}", if self.fly_mode { "ON" } else { "OFF" }));
            }
            CommandAction::Respawn => {
                self.respawn();
                self.push_chat("RESPAWNED AT ORIGIN");
            }
            CommandAction::SaveWorld => self.save_world(),
            CommandAction::LoadWorld => self.load_world(),
            CommandAction::SetSunAngle(angle, label) => {
                self.sun_angle = angle;
                self.push_chat(format!("TIME SET TO {label}"));
            }
            CommandAction::Teleport(x, y, z) => {
                self.player.pos = SimVec3::new(x, y, z);
                self.player.prev_pos = self.player.pos;
                self.camera.pos = Vec3::new(x as f32, (y + 1.62) as f32, z as f32);
                self.push_chat(format!("TELEPORTED TO {x:.1} {y:.1} {z:.1}"));
            }
            CommandAction::Kill => {
                self.inventory.health = 0.0;
                self.player.vel = SimVec3::new(0.0, 0.0, 0.0);
                self.damage_flash = 0.0;
                self.set_screen(ScreenState::Dead);
                self.push_chat("KILLED PLAYER");
            }
            CommandAction::SetBlock(x, y, z, block_id) => {
                if !(-64..=319).contains(&y) {
                    self.push_chat(format!("Y OUT OF WORLD BOUNDS (-64..=319): {y}"));
                } else if let Some(state_id) = self.registry.find_by_name(&block_id) {
                    let bname = self.registry.get(state_id).name.clone();
                    self.world.set_block(x, y, z, state_id);
                    self.remesh_around(x, y, z);
                    self.push_chat(format!("SET BLOCK ({x}, {y}, {z}) -> {bname}"));
                } else {
                    self.push_chat(format!("UNKNOWN BLOCK: {block_id}"));
                }
            }
            CommandAction::SetDifficulty(level) => {
                let lvl = level.min(3);
                self.settings.video.difficulty = lvl;
                self.persist_settings();
                let label = match lvl {
                    0 => "PEACEFUL",
                    1 => "EASY",
                    2 => "NORMAL",
                    _ => "HARD",
                };
                self.push_chat(format!("DIFFICULTY SET TO {label}"));
            }
            CommandAction::Connect { host, port, username } => {
                self.push_chat(format!("CONNECTING TO {host}:{port} AS {username}..."));
                self.net = Some(NetBridge::spawn(host, port, username, None, rc_proto::ServerEdition::from_port(port)));
            }
            CommandAction::SetDimension(target) => {
                self.switch_dimension(target);
            }
            CommandAction::ChatReply(msg) => self.push_chat(msg),
        }
    }

    /// Verify unified `assets/` file integrity and launch a Singleplayer world bound directly
    /// to the local Java Minecraft server backend (`assets/server/server.jar`).
    fn launch_local_java_world(&mut self, world_cfg: local_server::LocalWorldConfig) {
        self.stop_local_singleplayer_backend();
        self.integrity_report = game_assets::verify_game_assets_integrity(&self.assets_root);
        println!("[integrity] {}", self.integrity_report.summary_line());

        match local_server::LocalJavaServer::start_world(&self.assets_root, &world_cfg) {
            Ok((srv, report)) => {
                let host = srv.host.clone();
                let port = srv.port;
                self.integrity_report = report;
                self.local_server = Some(srv);
                self.pending_local_connect = Some((host.clone(), port, Instant::now()));
                self.pending_local_world_cfg = Some(world_cfg.clone());
                self.world = World::new();
                self.mesh_cache.clear();
        self.section_biomes.clear();
                self.screen = ScreenState::ConnectingLocalServer;
                self.set_cursor_grab(false);
                let msg = format!("正在启动本地 Java 服务端 ({host}:{port}) -> 世界: {}", world_cfg.display_name);
                self.set_toast(msg.clone());
                self.push_chat(msg);
            }
            Err(err) => {
                eprintln!("[local-server] external Java server unavailable ({err}); launching built-in local voxel world");
                self.launch_builtin_local_world(&world_cfg);
            }
        }
    }

    fn launch_builtin_local_world(&mut self, world_cfg: &local_server::LocalWorldConfig) {
        self.world = generate_world();
        self.world.recompute_light(&self.registry);
        self.mesh_cache.clear();
        for sp in self.world.section_positions() {
            let mesh = mesh_section(&self.world, &self.registry, sp);
            if !mesh.is_empty() {
                self.mesh_cache.insert(sp, mesh);
            }
        }
        let snapshot = self.snapshot_meshes();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.upload_meshes_with_biomes(snapshot);
        }
        self.spawn_point = [0.5, 68.0, 0.5];
        for y in (1..=95).rev() {
            if self.world.get_block(0, y, 0) != BlockStateId::AIR {
                self.spawn_point = [0.5, (y + 1) as f64, 0.5];
                break;
            }
        }
        let [sx, sy, sz] = self.spawn_point;
        self.player = PlayerState::spawn_at(SimVec3::new(sx, sy, sz));
        self.camera.pos = Vec3::new(sx as f32, sy as f32 + 1.62, sz as f32);
        // Populate starter passive & hostile Overworld mobs
        self.mobs.spawn_starter_mobs(&self.world, &self.registry);
        // Clear any leftover "starting local Java server" toast or chat line from fallback
        self.edition_state.notices.retain(|n| !n.body.contains("正在启动本地 Java 服务端"));
        self.chat_history.retain(|entry| !entry.text.contains("正在启动本地 Java 服务端"));
        self.inventory.mode = match world_cfg.gamemode {
            local_server::WorldGameMode::Creative => {
                self.fly_mode = true;
                GameMode::Creative
            }
            local_server::WorldGameMode::Survival | local_server::WorldGameMode::Hardcore => {
                self.fly_mode = false;
                let mut fresh = PlayerInventory::new_empty_survival();
                fresh.hud_sprites = self.inventory.hud_sprites.clone();
                fresh.resolved_tiles = self.inventory.resolved_tiles.clone();
                fresh.block_icon_faces = self.inventory.block_icon_faces.clone();
                fresh.atlas_bound = self.inventory.atlas_bound;
                self.inventory = fresh;
                self.offhand_slot = None;
                GameMode::Survival
            }
        };
        self.sun_angle = 0.45; // Crisp Vanilla morning
        self.set_screen(ScreenState::InGame);
        self.set_cursor_grab(true);
        self.set_toast(format!("已加载本地世界: {}", world_cfg.display_name));
    }

    /// Unload active world, entities, block cracks, server registries/tags/links,
    /// chat suggestions, and any applied server resource pack (restoring the default atlas).
    /// When `keep_cookies` is `true` (for `TransferServer`), proxy cookies are preserved.
    fn clear_session_data(&mut self, keep_cookies: bool) {
        let had_pack = self.net_cache.active_server_pack.take().is_some();
        self.world.clear();
        self.mesh_cache.clear();
        self.entities.clear();
        self.remote_block_cracks.clear();
        self.chat_suggestions.clear();
        self.chat_suggestion_idx = 0;
        self.registry_store.registry_entries.clear();
        self.registry_store.block_tags.clear();
        self.registry_store.biomes.clear();
        self.registry_store.biome_entries.clear();
        self.registry_store.biome_by_id.clear();
        self.registry_store.dimension_types.clear();
        self.registry_store.dimension_type_by_id.clear();
        self.registry_store.enchantments.clear();
        self.registry_store.enchantment_id_by_name.clear();
        self.registry_store.damage_types.clear();
        self.registry_store.damage_type_id_by_name.clear();
        self.registry_store.server_links.clear();
        if !keep_cookies {
            self.registry_store.cookies.clear();
        }
        if had_pack {
            let lang = self.i18n.lang_code.clone();
            let _ = self.i18n.reload_vanilla_base(&self.assets_root, &lang);
        }
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.upload_meshes(Vec::new());
        }
        if had_pack {
            self.spawn_async_atlas_reload(None, None, "已恢复默认原版材质包".to_owned());
        }
    }

    /// Load a Vanilla/custom resource pack atlas on a background thread so `F3+T`,
    /// server pack pushes, and disconnects never stall the render thread.
    pub(crate) fn spawn_async_atlas_reload(
        &mut self,
        pack_path: Option<PathBuf>,
        server_pack_uuid: Option<[u8; 16]>,
        toast: String,
    ) {
        let (tx, rx) = mpsc::channel();
        self.atlas_reload_rx = Some(rx);
        let _ = std::thread::Builder::new()
            .name("rc-atlas-reload".to_owned())
            .spawn(move || {
                let atlas = assets::load_vanilla_atlas(pack_path.as_deref());
                let _ = tx.send((atlas, server_pack_uuid, toast));
            });
    }

    /// Gracefully stop the local Java singleplayer server (`stop\n`) and disconnect NetBridge.
    fn stop_local_singleplayer_backend(&mut self) {
        self.pending_local_connect = None;
        if let Some(mut srv) = self.local_server.take() {
            println!("[local-server] stopping local Java singleplayer backend...");
            srv.stop();
        }
        self.net = None;
        self.net_protocol = None;
        self.clear_session_data(false);
    }

    /// Poll local Java singleplayer server readiness and auto-connect NetBridge once listening.
    fn poll_local_server(&mut self) {
        if let Some(srv) = self.local_server.as_mut() {
            if let Some(err) = srv.check_failed() {
                eprintln!("[local-server] {err}");
                self.local_server = None;
                self.pending_local_connect = None;
                if self.screen == ScreenState::ConnectingLocalServer {
                    if let Some(cfg) = self.pending_local_world_cfg.take() {
                        eprintln!("[local-server] Java server exited early; seamlessly falling back to built-in Rust voxel world");
                        self.launch_builtin_local_world(&cfg);
                    } else {
                        self.set_toast(err.clone());
                        self.push_chat(err);
                        self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                        self.screen = ScreenState::SingleplayerWorlds;
                    }
                } else {
                    self.set_toast(err.clone());
                    self.push_chat(err);
                }
                return;
            }
            if let Some((host, port, started_at)) = self.pending_local_connect.clone() {
                if srv.is_ready() {
                    self.pending_local_connect = None;
                    let username = self.active_username.clone();
                    println!("[local-server] ready on {host}:{port}; connecting as {username}");
                    self.net = Some(NetBridge::spawn(
                        host.clone(),
                        port,
                        username,
                        None,
                        rc_proto::ServerEdition::Java,
                    ));
                    self.set_screen(ScreenState::InGame);
                    let msg = format!("已连接本地 Java 单人服务端 ({host}:{port})");
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                } else if started_at.elapsed() > Duration::from_secs(120) {
                    self.pending_local_connect = None;
                    let msg = "本地 Java 服务端启动超时 (120s)".to_owned();
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.stop_local_singleplayer_backend();
                    self.screen = ScreenState::SingleplayerWorlds;
                }
            }
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        println!("[game]  {text}");
        if !self.settings.video.toasts_enabled { return; }
        // Match Vanilla Minecraft Java Edition: only pop top-right Toasts for real system alerts,
        // errors/disconnects, screenshots, resource packs, Realms, or advancement/recipe unlocks.
        let lower = text.to_ascii_lowercase();
        let is_vanilla_toast = lower.contains("failed")
            || lower.contains("error")
            || lower.contains("disconnect")
            || lower.contains("timeout")
            || lower.contains("screenshot")
            || lower.contains("resource pack")
            || lower.contains("realms")
            || lower.contains("advancement")
            || text.contains("失败")
            || text.contains("错误")
            || text.contains("超时")
            || text.contains("断开")
            || text.contains("资源包")
            || text.contains("截图")
            || text.contains("进度");
        if is_vanilla_toast {
            self.edition_state.push_notice(NoticeKind::System, "系统通知", text.clone());
            self.status_toast = Some((text, Instant::now() + Duration::from_secs(3)));
        }
    }

    pub(crate) fn active_mojang_session(&self) -> Option<rc_proto::mojang_auth::MojangSessionConfig> {
        let sess = &self.vanilla_modals.realms_session;
        let token = sess.access_token.as_ref()?.trim();
        let uuid = sess.uuid.trim().replace('-', "");
        if token.is_empty() || uuid.len() != 32 {
            return None;
        }
        Some(rc_proto::mojang_auth::MojangSessionConfig {
            username: sess.username.clone(),
            profile_uuid: uuid,
            access_token: token.to_owned(),
        })
    }

    fn resolve_section_biome_tints(&self, pos: SectionPos) -> Option<([f32; 3], [f32; 3], [f32; 3])> {
        use std::sync::OnceLock;
        use rc_data::colormap::{BiomeColormap, ColormapKind};

        static GRASS_CM: OnceLock<BiomeColormap> = OnceLock::new();
        static FOLIAGE_CM: OnceLock<BiomeColormap> = OnceLock::new();
        let grass_cm = GRASS_CM.get_or_init(|| BiomeColormap::analytic_fallback(ColormapKind::Grass));
        let foliage_cm = FOLIAGE_CM.get_or_init(|| BiomeColormap::analytic_fallback(ColormapKind::Foliage));

        let &bid = self.section_biomes.get(&pos)?;
        let wx = pos.x * 16 + 8;
        let wz = pos.z * 16 + 8;
        let default_water = [0.050, 0.181, 0.776];
        if let Some(entry) = self.registry_store.biome_by_network_id(bid as i32) {
            let downfall = if entry.has_precipitation { 0.4 } else { 0.0 };
            let grass = entry.grass_color.unwrap_or_else(|| {
                grass_cm.sample_biome_linear(&entry.id, entry.temperature, downfall, wx, wz)
            });
            let foliage = entry.foliage_color.unwrap_or_else(|| {
                foliage_cm.sample_biome_linear(&entry.id, entry.temperature, downfall, wx, wz)
            });
            return Some((grass, foliage, entry.water_color));
        }
        let biome_id = self
            .registry_store
            .registry_entries
            .get("minecraft:worldgen/biome")
            .and_then(|list| list.get(bid as usize))?;
        if let Some(a) = self.registry_store.biomes.get(biome_id) {
            let grass = a.grass_color.unwrap_or_else(|| {
                grass_cm.sample_biome_linear(biome_id, a.temperature, 0.4, wx, wz)
            });
            let foliage = a.foliage_color.unwrap_or_else(|| {
                foliage_cm.sample_biome_linear(biome_id, a.temperature, 0.4, wx, wz)
            });
            return Some((grass, foliage, a.water_color));
        }
        if let Some(spec) = rc_data::registries::lookup_default_biome(biome_id) {
            use rc_proto::java_registry::srgb_u32_to_linear;
            let downfall = if spec.has_precipitation { 0.4 } else { 0.0 };
            let grass = spec.grass_color.map(srgb_u32_to_linear).unwrap_or_else(|| {
                grass_cm.sample_biome_linear(biome_id, spec.temperature, downfall, wx, wz)
            });
            let foliage = spec.foliage_color.map(srgb_u32_to_linear).unwrap_or_else(|| {
                foliage_cm.sample_biome_linear(biome_id, spec.temperature, downfall, wx, wz)
            });
            return Some((grass, foliage, srgb_u32_to_linear(spec.water_color)));
        }
        Some((
            grass_cm.sample_biome_linear(biome_id, 0.8, 0.4, wx, wz),
            foliage_cm.sample_biome_linear(biome_id, 0.8, 0.4, wx, wz),
            default_water,
        ))
    }

    fn current_biome_atmosphere(&self) -> ([f32; 4], [f32; 4]) {
        let bx = self.player.pos.x.floor() as i32;
        let by = self.player.pos.y.floor() as i32;
        let bz = self.player.pos.z.floor() as i32;
        let spos = SectionPos::new(bx.div_euclid(16), by.div_euclid(16), bz.div_euclid(16));
        if let Some(&bid) = self.section_biomes.get(&spos) {
            if let Some(entry) = self.registry_store.biome_by_network_id(bid as i32) {
                return (
                    [entry.sky_color[0], entry.sky_color[1], entry.sky_color[2], 1.0],
                    [entry.fog_color[0], entry.fog_color[1], entry.fog_color[2], 1.0],
                );
            }
            if let Some(biome_id) = self
                .registry_store
                .registry_entries
                .get("minecraft:worldgen/biome")
                .and_then(|list| list.get(bid as usize))
            {
                if let Some(a) = self.registry_store.biomes.get(biome_id) {
                    return (
                        [a.sky_color[0], a.sky_color[1], a.sky_color[2], 1.0],
                        [a.fog_color[0], a.fog_color[1], a.fog_color[2], 1.0],
                    );
                }
                if let Some(spec) = rc_data::registries::lookup_default_biome(biome_id) {
                    use rc_proto::java_registry::srgb_u32_to_linear;
                    let sky = srgb_u32_to_linear(spec.sky_color);
                    let fog = srgb_u32_to_linear(spec.fog_color);
                    return ([sky[0], sky[1], sky[2], 1.0], [fog[0], fog[1], fog[2], 1.0]);
                }
            }
        }
        ([0.0; 4], [0.0; 4])
    }

    fn particle_tile_and_tint(&self, blk: BlockStateId, pos: [i32; 3]) -> (Option<u32>, [f32; 3]) {
        let props = self.registry.get(blk);
        let (tile, direct) = props.tile_for_face(0);
        let tex_id = if direct { Some(tile as u32) } else { None };
        let spos = SectionPos::new(pos[0].div_euclid(16), pos[1].div_euclid(16), pos[2].div_euclid(16));
        let tint = match props.tint {
            rc_world::BlockTint::Grass => self
                .resolve_section_biome_tints(spos)
                .map(|(g, _, _)| g)
                .unwrap_or([0.283, 0.511, 0.100]),
            rc_world::BlockTint::Foliage => self
                .resolve_section_biome_tints(spos)
                .map(|(_, f, _)| f)
                .unwrap_or([0.138, 0.435, 0.032]),
            rc_world::BlockTint::Water => self
                .resolve_section_biome_tints(spos)
                .map(|(_, _, w)| w)
                .unwrap_or([0.050, 0.181, 0.776]),
            rc_world::BlockTint::None => [1.0, 1.0, 1.0],
        };
        (tex_id, tint)
    }

    fn snapshot_meshes(&self) -> Vec<(SectionPos, SectionMesh, Option<([f32; 3], [f32; 3], [f32; 3])>)> {
        self.mesh_cache
            .iter()
            .filter(|(_, m)| !m.is_empty())
            .map(|(&p, m)| (p, m.clone(), self.resolve_section_biome_tints(p)))
            .collect()
    }

    fn set_cursor_grab(&mut self, grab: bool) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        if grab {
            let ok = window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
                .is_ok();
            if ok {
                window.set_cursor_visible(false);
                self.cursor_grabbed = true;
            }
        } else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            self.cursor_grabbed = false;
        }
    }

    fn is_eye_underwater(&self) -> bool {
        let bx = self.camera.pos.x.floor() as i32;
        let by = self.camera.pos.y.floor() as i32;
        let bz = self.camera.pos.z.floor() as i32;
        self.world.get_block(bx, by, bz) == WATER
    }

    fn toggle_gamemode(&mut self) {
        self.inventory.mode = match self.inventory.mode {
            GameMode::Survival => {
                self.fly_mode = true;
                GameMode::Creative
            }
            GameMode::Creative => {
                self.fly_mode = false;
                GameMode::Survival
            }
        };
        let label = if self.inventory.mode == GameMode::Creative { "CREATIVE" } else { "SURVIVAL" };
        self.set_toast(format!("Gamemode -> {label}"));
        self.push_chat(format!("GAMEMODE: {label}"));
    }

    fn cycle_slot(&mut self, delta: i32) {
        self.fp_arm.on_slot_changed();
        self.inventory.selected_slot =
            (self.inventory.selected_slot as i32 + delta).rem_euclid(9) as usize;
        self.held_label_timer = Instant::now();
    }

    fn has_active_enchant(&self) -> bool {
        self.inventory.armor_loadout.sharpness > 0
            || self.inventory.armor_loadout.efficiency > 0
            || self.inventory.armor_loadout.power > 0
            || self.inventory.armor_loadout.unbreaking > 0
    }

    fn build_hotbar_icons(&self) -> [HotbarIcon; 9] {
        let has_ench = self.has_active_enchant();
        std::array::from_fn(|i| {
            if let Some(stack) = &self.inventory.hotbar[i] {
                let def = &self.inventory.catalog[stack.catalog_idx];
                HotbarIcon {
                    tile_idx: self.inventory.tile_for_catalog(stack.catalog_idx),
                    tint: self.inventory.icon_tint(stack.catalog_idx),
                    count: stack.count,
                    occupied: true,
                    enchanted: has_ench && def.is_tool_shape,
                    durability: self.inventory.hotbar_durability[i],
                    pop_scale: {
                        let t = (self.inventory.pickup_pop_timer[i] / 0.25).clamp(0.0, 1.0);
                        t * (2.0 - t)
                    },
                    block_faces: self.inventory.block_icon_faces(stack.catalog_idx),
                }
            } else {
                HotbarIcon {
                    tile_idx: 0,
                    tint: [1.0, 1.0, 1.0],
                    count: 0,
                    occupied: false,
                    enchanted: false,
                    durability: None,
                    pop_scale: 0.0,
                    block_faces: None,
                }
            }
        })
    }

    fn offhand_render_info(&self) -> OffhandRenderInfo {
        let Some((count, item_id)) = self.offhand_slot else {
            return OffhandRenderInfo::default();
        };
        if count <= 0 {
            return OffhandRenderInfo::default();
        }
        let cat_idx = (item_id.max(0) as usize) % self.inventory.catalog.len().max(1);
        let def = &self.inventory.catalog[cat_idx];
        let name_low = def.name.to_ascii_lowercase();
        let is_shield = name_low.contains("shield");
        let is_tool = def.is_tool_shape || name_low.contains("torch");
        OffhandRenderInfo {
            occupied: true,
            tile_idx: self.inventory.tile_for_catalog(cat_idx),
            tint: def.tint,
            is_tool,
            is_shield,
            enchanted: self.has_active_enchant() && def.is_tool_shape,
        }
    }

    fn held_item_info(&self) -> HeldItemRenderInfo {
        let offhand = self.offhand_render_info();
        if let Some(stack) = &self.inventory.hotbar[self.inventory.selected_slot] {
            let def = &self.inventory.catalog[stack.catalog_idx];
            HeldItemRenderInfo {
                color: def.hand_color,
                tile_idx: self.inventory.tile_for_catalog(stack.catalog_idx),
                tint: def.tint,
                is_tool: def.is_tool_shape,
                enchanted: self.has_active_enchant() && def.is_tool_shape,
                occupied: true,
                swing_progress: self.hand_swing,
                bob_phase: self.walk_bob,
                equip_progress: self.equip_progress,
                main_hand_left: self.settings.controls.main_hand_left,
                offhand,
            }
        } else {
            HeldItemRenderInfo {
                color: [0.86, 0.68, 0.54],
                tile_idx: 0,
                tint: [1.0, 1.0, 1.0],
                is_tool: false,
                enchanted: false,
                occupied: false,
                swing_progress: self.hand_swing,
                bob_phase: self.walk_bob,
                equip_progress: self.equip_progress,
                main_hand_left: self.settings.controls.main_hand_left,
                offhand,
            }
        }
    }

    fn save_world(&mut self) {
        self.autosave_indicator_timer = 2.4;
        let p = self.save_path.clone();
        match self.world.save_to_file(&p) {
            Ok(n) => {
                self.set_toast(format!("Saved {n} blocks -> {}", p.display()));
                self.push_chat(format!("SAVED {n} BLOCKS"));
            }
            Err(e) => self.set_toast(format!("Save failed: {e}")),
        }
    }

    fn load_world(&mut self) {
        let p = self.save_path.clone();
        match World::load_from_file(&p) {
            Ok((mut loaded, n)) => {
                loaded.recompute_light(&self.registry);
                self.world = loaded;
                self.mesh_cache = build_all_meshes(&self.world, &self.registry);
                let snapshot = self.snapshot_meshes();
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.upload_meshes_with_biomes(snapshot);
                }
                self.set_toast(format!("Loaded {n} blocks <- {}", p.display()));
                self.push_chat(format!("LOADED {n} BLOCKS"));
            }
            Err(e) => self.set_toast(format!("Load failed: {e}")),
        }
    }

    #[allow(dead_code)]
    fn jump_time_of_day(&mut self) {
        let stops = [0.72_f32, 1.48, 0.08, 4.71];
        let next = stops
            .iter()
            .find(|&&a| a > self.sun_angle + 0.25)
            .copied()
            .unwrap_or(stops[0]);
        self.sun_angle = next;
        let label = if next < 0.25 {
            "Sunset"
        } else if next < 1.0 {
            "Morning"
        } else if next < 2.0 {
            "Noon"
        } else {
            "Night"
        };
        self.set_toast(format!("Time -> {label}"));
    }

    fn build_debug_lines(&self) -> Vec<String> {
        // F3 technical debug overlay is Java Edition exclusive; Bedrock uses Position pill + Paper Doll
        if !self.show_debug_hud || self.edition_state.edition != rc_proto::ServerEdition::Java {
            return Vec::new();
        }
        let (backend, adapter_name, draw_mode, vis_sec, tot_sec, vbo_kb, rw, rh) = match &self.renderer {
            Some(r) => {
                let (w, h) = r.internal_resolution();
                (
                    r.backend_name.as_str(),
                    r.adapter_name.as_str(),
                    if r.using_indirect() { "MDI" } else { "INSTANCED" },
                    r.visible_sections,
                    r.total_sections.max(r.section_count()),
                    r.mega_vbo_bytes / 1024,
                    w,
                    h,
                )
            }
            None => ("NONE", "NONE", "NONE", 0, 0, 0, 0, 0),
        };
        let px = self.player.pos.x;
        let py = self.player.pos.y;
        let pz = self.player.pos.z;
        let bx = px.floor() as i32;
        let by = py.floor() as i32;
        let bz = pz.floor() as i32;
        let lx = bx.rem_euclid(16);
        let ly = by.rem_euclid(16);
        let lz = bz.rem_euclid(16);
        let cx = bx.div_euclid(16);
        let cy = by.div_euclid(16);
        let cz = bz.div_euclid(16);
        let rx = cx.rem_euclid(32);
        let rz = cz.rem_euclid(32);
        let reg_x = cx.div_euclid(32);
        let reg_z = cz.div_euclid(32);

        let (sky_l, blk_l) = self.world.get_light(bx, by, bz);
        let max_l = sky_l.max(blk_l);

        let yaw_deg = ((self.camera.yaw.to_degrees() + 180.0).rem_euclid(360.0)) - 180.0;
        let pitch_deg = (-self.camera.pitch.to_degrees()).clamp(-90.0, 90.0);
        let (cardinal, axis_desc) = {
            let a = yaw_deg.rem_euclid(360.0);
            if !(45.0..315.0).contains(&a) {
                ("south", "Towards positive Z")
            } else if a < 135.0 {
                ("west", "Towards negative X")
            } else if a < 225.0 {
                ("north", "Towards negative Z")
            } else {
                ("east", "Towards positive X")
            }
        };

        let server_biome = self
            .section_biomes
            .get(&SectionPos::new(cx, cy, cz))
            .and_then(|&bid| {
                self.registry_store
                    .registry_entries
                    .get("minecraft:worldgen/biome")
                    .and_then(|list| list.get(bid as usize))
            })
            .cloned();
        let biome_id = server_biome.unwrap_or_else(|| {
            format!(
                "minecraft:{}",
                rc_data::biomes::sample_biome(bx, bz, by, 9 + crate::worldgen::OVERWORLD_Y_SHIFT)
                    .def()
                    .name
                    .to_ascii_lowercase()
                    .replace(' ', "_")
            )
        });

        let fps_str = if self.last_fps < 10.0 {
            format!("{:.1}", self.last_fps)
        } else {
            format!("{:.0}", self.last_fps)
        };
        let fps_cap = if self.settings.video.max_fps >= 260 {
            "inf".to_owned()
        } else {
            self.settings.video.max_fps.to_string()
        };
        let vsync_str = if self.settings.video.vsync { "vsync " } else { "" };
        let clouds_str = match self.settings.video.clouds {
            0 => "clouds: off",
            1 => "fast-clouds",
            _ => "fancy-clouds",
        };
        let server_line = match &self.net {
            Some(net) => format!(
                "\"{}\" server (proto {}) @ {:.1} ms ticks",
                net.target_label,
                self.net_protocol.map(|p| p.to_string()).unwrap_or_else(|| "?".to_owned()),
                1000.0 / self.last_fps.max(1.0)
            ),
            None => format!(
                "Integrated server @ {:.1} ms ticks",
                1000.0 / self.last_fps.max(1.0)
            ),
        };
        let dim_id = match self.dimension {
            Dimension::Overworld => "minecraft:overworld",
            Dimension::Nether => "minecraft:the_nether",
            _ => "minecraft:the_end",
        };
        let ent_count = self.entities.count() + self.mobs.mobs.len() + 1;
        let chunk_cols = self.mesh_cache.len() / 8;

        let mut lines = vec![
            format!("Minecraft {} (RustCraft {}/vanilla)", rc_data::VANILLA_VERSION, rc_data::VANILLA_VERSION),
            format!("{fps_str} fps T: {fps_cap} {vsync_str}{clouds_str} B: {}", self.settings.video.biome_blend),
            server_line,
            format!("C: {vis_sec}/{tot_sec} (s) D: {}, pC: 000, pU: 00, aB: 00", self.settings.video.render_distance),
            format!("E: {ent_count}/{ent_count}, B: 0, SD: {}", self.settings.video.simulation_distance),
            format!("P: {}. T: {ent_count} | Drops: {} | Arrows: {}", self.particles.slice().len(), self.drops.len(), self.projectiles.len()),
            format!("{dim_id} FC: {chunk_cols}"),
            String::new(),
            if self.settings.video.reduced_debug_info {
                "Reduced Debug Info: ON".to_owned()
            } else {
                format!("XYZ: {px:.3} / {py:.5} / {pz:.3}")
            },
            format!("Speed: {:.3} b/t (26.3)", (self.player.vel.x.hypot(self.player.vel.z) / 20.0)),
            if self.settings.video.reduced_debug_info { String::new() } else { format!("Block: {bx} {by} {bz} [{lx} {ly} {lz}]") },
            if self.settings.video.reduced_debug_info { String::new() } else { format!("Chunk: {cx} {cy} {cz} [{rx} {rz} in r.{reg_x}.{reg_z}.mca]") },
            if self.settings.video.reduced_debug_info { String::new() } else { format!("Facing: {cardinal} ({axis_desc}) ({yaw_deg:.1} / {pitch_deg:.1})") },
            if self.settings.video.reduced_debug_info { String::new() } else { format!("Client Light: {max_l} ({sky_l} sky, {blk_l} block)") },
            if self.settings.video.reduced_debug_info { String::new() } else { format!("Biome: {biome_id}") },
            if self.settings.video.reduced_debug_info { String::new() } else { format!("Local Difficulty: 1.50 // 0.00 (Day {})", self.day_count) },
            format!("Sounds: {} SFX / {} Music ({})", self.audio.sfx_count, self.audio.music_tracks.len(), if self.audio.music_enabled { "ON" } else { "OFF" }),
            // Right column ("R|" prefix — matches Minecraft Wiki Java Edition F3 right panel)
            format!("R|Rust: wgpu 24 ({})", platform::platform_label()),
            format!("R|Mem: {:.1} MB VBO | Registry: {} states", vbo_kb as f32 / 1024.0, self.registry.len()),
            format!("R|Display: {rw}x{rh} @ 60Hz ({})", self.upscaler.label()),
            format!("R|GPU: {adapter_name}"),
            format!("R|Backend: {backend} ({draw_mode})"),
            format!("R|Shader: {} | Weather: {}", self.shaders.active().display_name(), self.weather.kind.label()),
            format!("R|Mode: {:?} | Moon: {}/8", self.inventory.mode, (self.day_count % 8) + 1),
        ];

        if let Some(hit) = self.current_target() {
            let [tx, ty, tz] = hit.block;
            let st = self.world.get_block(tx, ty, tz);
            let props = self.registry.get(st);
            lines.push("R|".to_owned());
            lines.push(format!("R|Targeted Block: {tx}, {ty}, {tz}"));
            lines.push(format!("R|{}", props.name));
            lines.push(format!(
                "R|solid: {} | opaque: {} | translucent: {}",
                props.solid, props.opaque, props.is_translucent
            ));
        }
        lines
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("RustCraft — Loading...")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(320.0, 240.0));
        let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
        let backend_req = self
            .launch
            .backend_override
            .as_deref()
            .or(self.settings.backend_override.as_deref());
        let mut renderer = GpuRenderer::new_splash(window.clone(), backend_req);
        renderer.set_vsync(self.settings.video.vsync);
        let _ = renderer.render_loading(0.02, "STARTING ENGINE", "INITIALIZING WGPU...", 0.0);
        self.window = Some(window);
        self.renderer = Some(renderer);
        self.start_time = Instant::now();
        self.last_frame = Instant::now();
        self.fps_timer = Instant::now();
        self.spawn_loader();
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.set_cursor_grab(false);
        self.keys.clear();
        self.reset_mining();
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if self.cursor_grabbed && self.screen == ScreenState::InGame {
            if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
                #[cfg(feature = "optifine")]
                let s = 0.0028 * self.mouse_sens * self.optifine.sensitivity_scale();
                #[cfg(not(feature = "optifine"))]
                let s = 0.0028 * self.mouse_sens;
                let pitch_sign = if self.settings.controls.invert_mouse { 1.0 } else { -1.0 };
                self.camera.rotate(dx as f32 * s, (dy as f32) * s * pitch_sign);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(new_size.width, new_size.height);
                }
            }
            WindowEvent::RedrawRequested => self.handle_redraw_requested(event_loop),
            other => self.handle_input_event(event_loop, other),
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }
}
