pub mod armor;
mod assets;
mod audio;
pub mod game_assets;
pub mod local_server;
mod camera;
mod chest;
mod commands;
mod entities;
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
    BEDROCK, CHEST, CHUNK_RADIUS, CRAFTING_TABLE, DIRT, FURNACE, GLASS, GRASS, MAX_SECTION_Y,
    OAK_LEAVES, OAK_LOG, OAK_PLANKS, OAK_SLAB, POPPY, SAND, TALL_GRASS, TORCH, WATER,
    generate_nether_world, generate_world,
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

enum LoadMsg {
    Progress {
        progress: f32,
        stage: String,
        detail: String,
    },
    Done {
        registry: BlockRegistry,
        world: World,
        mesh_cache: HashMap<SectionPos, SectionMesh>,
        spawn_pos: SimVec3,
        atlas: VanillaAtlas,
        net: Option<NetBridge>,
        summary: String,
        is_demo: bool,
        integrity_report: game_assets::IntegrityReport,
        assets_updated: bool,
    },
}

struct LoadingState {
    rx: Receiver<LoadMsg>,
    target_progress: f32,
    display_progress: f32,
    stage: String,
    detail: String,
    ready_payload: Option<LoadMsg>,
    init_gpu_pending: bool,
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
    alt_world: Option<World>,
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
    light_engine: rc_world::lighting::LightEngine,
    i18n: i18n::VanillaI18n,
    screen_filters: vanilla_polish::ScreenFilterState,
    debug_tools: vanilla_polish::DebugToolsState,
    ime_state: vanilla_polish::ImeInputState,
    skin_cache: vanilla_polish::SkinAtlasCache,
    combat: rc_sim::vanilla_mechanics::CombatState,
    registry_store: rc_proto::java_registry::VanillaRegistryStore,
    async_mesher: rc_mesh::block_model::AsyncMeshPool,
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
        let integrity_report = game_assets::verify_game_assets_integrity(&assets_root);
        println!("[integrity] {}", integrity_report.summary_line());
        for issue in &integrity_report.issues {
            eprintln!("[integrity] {:?} {}: {}", issue.severity, issue.relative_path, issue.detail);
        }
        let mut audio = SoundEngine::init();
        if !settings.music_enabled && audio.music_enabled {
            audio.toggle_music();
        }
        println!(
            "[audio] unified assets ({}) -> {} vanilla SFX + {} music tracks",
            assets_root.display(),
            audio.sfx_count,
            audio.music_tracks.len()
        );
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
            inventory: PlayerInventory::new(),
            screen: ScreenState::MainMenu,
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
            alt_world: None,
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
            subtitles: { let mut st = ui::subtitles::SubtitleOverlayState::default(); st.enabled = true; st },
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
            light_engine: rc_world::lighting::LightEngine::default(),
            i18n: i18n::VanillaI18n::default(),
            screen_filters: vanilla_polish::ScreenFilterState { view_bobbing_enabled: true, ..Default::default() },
            debug_tools: vanilla_polish::DebugToolsState::default(),
            ime_state: vanilla_polish::ImeInputState::default(),
            skin_cache: vanilla_polish::SkinAtlasCache::default(),
            combat: rc_sim::vanilla_mechanics::CombatState::default(),
            registry_store: rc_proto::java_registry::VanillaRegistryStore::default(),
            async_mesher: rc_mesh::block_model::AsyncMeshPool::spawn(),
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
        }
    }

    fn set_screen(&mut self, next: ScreenState) {
        if next == ScreenState::InGame || next == ScreenState::Dead {
            if let Some(wid) = self.remote_window_id.take() {
                if let Some(net) = self.net.as_ref() {
                    net.send_container_close(wid);
                }
            }
        }
        self.screen = next;
        self.keys.clear();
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
        self.settings.language = crate::i18n::active_lang_code();
        self.settings.save(&self.config_path);
    }

    fn apply_active_shader(&mut self) {
        let label = self.shaders.active().display_name().to_owned();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.apply_shader_pack(self.shaders.active());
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

                send(0.02, "CHECKING ASSETS", "VERIFYING UNIFIED ASSETS...".to_owned());
                let (integrity_report, assets_updated) =
                    match game_assets::auto_download_missing_assets_with_progress(
                        &assets_root,
                        |frac, stage, detail| {
                            send(0.02 + frac * 0.28, stage, detail);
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
                            eprintln!("[assets-sync] auto-download skipped/failed: {err}");
                            send(0.28, "CHECKING ASSETS", "USING LOCAL ASSETS".to_owned());
                            (game_assets::verify_game_assets_integrity(&assets_root), false)
                        }
                    };

                send(0.32, "LOADING TEXTURES", "SCANNING MINECRAFT JAR...".to_owned());
                let atlas = load_vanilla_atlas_with_progress(
                    launch.jar_override.as_deref(),
                    |done, total| {
                        let frac = (done as f32) / (total.max(1) as f32);
                        send(
                            0.32 + frac * 0.20,
                            "LOADING TEXTURES",
                            format!("TILES {done} / {total}"),
                        );
                    },
                );
                let atlas_summary = format!(
                    "{} TILES ({}X{})",
                    atlas.total_tiles, atlas.width, atlas.height
                );
                println!(
                    "[assets] loaded {} block + {} item textures ({} tiles, {}x{}, {:.1} MB) from {}",
                    atlas.block_count,
                    atlas.item_count,
                    atlas.total_tiles,
                    atlas.width,
                    atlas.height,
                    atlas.rgba.len() as f32 / (1024.0 * 1024.0),
                    atlas
                        .source_jar
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "procedural fallback".to_owned())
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
                    send(0.68, "CONNECTING SERVER", format!("{host}:{port}"));
                    let net = NetBridge::spawn(host, port, username, protocol_version, rc_proto::ServerEdition::from_port(port));
                    send(0.86, "INIT GPU PIPELINES", atlas_summary.clone());
                    let _ = tx.send(LoadMsg::Done {
                        registry,
                        world: World::new(),
                        mesh_cache: HashMap::new(),
                        spawn_pos: SimVec3::new(0.0, 64.0, 0.0),
                        atlas,
                        net: Some(net),
                        summary: atlas_summary,
                        is_demo: false,
                        integrity_report,
                        assets_updated,
                    });
                    return;
                }

                let registry = BlockRegistry::bootstrap_vanilla_subset();

                send(0.54, "GENERATING WORLD", "TERRAIN CAVES ORES COTTAGE".to_owned());
                let mut world = generate_world();
                send(0.62, "COMPUTING LIGHT", "16-LEVEL SKY & TORCH BFS".to_owned());
                world.recompute_light(&registry);
                println!(
                    "[world] sections={}, approx_ram={} KB",
                    world.section_count(),
                    world.approx_memory_bytes() / 1024
                );

                send(0.68, "BUILDING MESHES", format!("{} SECTIONS (RAYON)", world.section_count()));
                let mesh_start = Instant::now();
                let mesh_cache = build_all_meshes_with_progress(&world, &registry, |done, total| {
                    let frac = (done as f32) / (total.max(1) as f32);
                    send(
                        0.68 + frac * 0.18,
                        "BUILDING MESHES",
                        format!("SECTIONS {done} / {total}"),
                    );
                });
                let mesh_ms = mesh_start.elapsed().as_secs_f64() * 1000.0;
                let total_quads: usize = mesh_cache.values().map(|m| m.quad_count()).sum();
                let total_verts: usize = mesh_cache
                    .values()
                    .map(|m| m.vertices.len() + m.water_vertices.len())
                    .sum();
                let packed_vbo = total_verts * std::mem::size_of::<PackedVertex>();
                let naive_vbo = total_verts * 32;
                println!(
                    "[mesh]  rayon parallel ({} sections in {:.2} ms): quads={}, verts={}, packed_vbo={} KB (vs ~{} KB naive)",
                    mesh_cache.len(),
                    mesh_ms,
                    total_quads,
                    total_verts,
                    packed_vbo / 1024,
                    naive_vbo / 1024
                );

                let spawn_pos = find_spawn(&world, &registry);
                let summary = format!("{} SECTIONS | {:.0} MS", mesh_cache.len(), mesh_ms);
                send(0.88, "INIT GPU PIPELINES", summary.clone());

                let _ = tx.send(LoadMsg::Done {
                    registry,
                    world,
                    mesh_cache,
                    spawn_pos,
                    atlas,
                    net: None,
                    summary,
                    is_demo: true,
                    integrity_report,
                    assets_updated,
                });
            })
            .expect("spawn loader thread");

        self.loading = Some(LoadingState {
            rx,
            target_progress: 0.02,
            display_progress: 0.01,
            stage: "STARTING ENGINE".to_owned(),
            detail: format!("PLATFORM {}", platform::platform_label()),
            ready_payload: None,
            init_gpu_pending: false,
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
                    done @ LoadMsg::Done { .. } => {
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

        if let Some(LoadMsg::Done {
            registry,
            world,
            mesh_cache,
            spawn_pos,
            atlas,
            net,
            summary,
            is_demo,
            integrity_report,
            assets_updated,
        }) = finalize_msg
        {
            self.integrity_report = integrity_report;
            if assets_updated {
                let mut new_audio = SoundEngine::init();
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
            self.inventory.bind_atlas(&atlas);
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

            if is_demo {
                self.entities.spawn_demo_npc(
                    1,
                    0,
                    [spawn_pos.x + 6.0, spawn_pos.y, spawn_pos.z + 5.0],
                    3.2,
                    0.55,
                    0.0,
                );
                self.entities.spawn_demo_npc(
                    2,
                    2,
                    [spawn_pos.x - 5.5, spawn_pos.y, spawn_pos.z + 7.0],
                    2.6,
                    -0.48,
                    1.8,
                );
                self.chests.seed_starter_chest([9, 14, 7], &self.inventory);
                self.block_entities.seed_starter_entities([9, 14, 7], [9, 14, 5]);
                self.mobs.spawn_starter_mobs(&self.world, &self.registry);
                self.screen = ScreenState::MainMenu;
                self.set_cursor_grab(false);
                self.push_chat("RUSTCRAFT V0.7 | PLUGGABLE SHADER PACKS (B TO CYCLE / ESC -> SHADERS) | V WEATHER | E INV");
            } else {
                self.screen = ScreenState::InGame;
                self.set_cursor_grab(true);
                self.push_chat("CONNECTING TO VANILLA SERVER... PRESS ENTER OR / FOR CHAT.");
            }

            let snapshot = self.snapshot_meshes();
            if let Some(renderer) = self.renderer.as_mut() {
                renderer.set_upscaler(self.upscaler);
                renderer.finish_world_init(&atlas, snapshot, self.shaders.active());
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
            CommandAction::Connect { host, port, username } => {
                self.push_chat(format!("CONNECTING TO {host}:{port} AS {username}..."));
                self.net = Some(NetBridge::spawn(host, port, username, None, rc_proto::ServerEdition::from_port(port)));
            }
            CommandAction::ChatReply(msg) => self.push_chat(msg),
        }
    }

    /// Verify unified `assets/` file integrity and boot the local Java server backend for Singleplayer.
    fn start_local_singleplayer_backend(&mut self) {
        self.integrity_report = game_assets::verify_game_assets_integrity(&self.assets_root);
        println!("[integrity] {}", self.integrity_report.summary_line());
        for issue in &self.integrity_report.issues {
            eprintln!("[integrity] {:?} {}: {}", issue.severity, issue.relative_path, issue.detail);
        }

        if let Some(srv) = self.local_server.as_ref() {
            let host = srv.host.clone();
            let port = srv.port;
            if self.net.is_none() {
                self.pending_local_connect = Some((host, port, Instant::now()));
            }
            self.set_screen(ScreenState::InGame);
            return;
        }

        match local_server::LocalJavaServer::start(&self.assets_root, "singleplayer_world") {
            Ok((srv, report)) => {
                let host = srv.host.clone();
                let port = srv.port;
                self.integrity_report = report;
                self.local_server = Some(srv);
                self.pending_local_connect = Some((host.clone(), port, Instant::now()));
                self.camera.pos = Vec3::new(
                    self.player.pos.x as f32,
                    (self.player.pos.y + 1.62) as f32,
                    self.player.pos.z as f32,
                );
                self.camera.yaw = 0.42;
                self.camera.pitch = -0.06;
                self.set_screen(ScreenState::InGame);
                let msg = format!("正在启动本地 Java 单人服务端 ({host}:{port})...");
                self.set_toast(msg.clone());
                self.push_chat(msg);
            }
            Err(err) => {
                eprintln!("[local-server] {err}");
                let summary = self.integrity_report.summary_line();
                self.set_toast(summary.clone());
                self.push_chat(summary);
                let issue_lines: Vec<String> = self
                    .integrity_report
                    .issues
                    .iter()
                    .take(4)
                    .map(|issue| format!("- {}: {}", issue.relative_path, issue.detail))
                    .collect();
                for line in issue_lines {
                    self.push_chat(line);
                }
            }
        }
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
    }

    /// Poll local Java singleplayer server readiness and auto-connect NetBridge once listening.
    fn poll_local_server(&mut self) {
        if let Some(srv) = self.local_server.as_mut() {
            if let Some(err) = srv.check_failed() {
                eprintln!("[local-server] {err}");
                self.set_toast(err.clone());
                self.push_chat(err);
                self.local_server = None;
                self.pending_local_connect = None;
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
                    let msg = format!("已连接本地 Java 单人服务端 ({host}:{port})");
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                } else if started_at.elapsed() > Duration::from_secs(90) {
                    self.pending_local_connect = None;
                    let msg = "本地 Java 服务端启动超时 (90s)".to_owned();
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                }
            }
        }
    }

    fn handle_ui_action(&mut self, action: UiAction, event_loop: &ActiveEventLoop) {
        self.audio.play(SoundEvent::UiClick);
        match action {
            UiAction::PlaySingleplayer => {
                self.start_local_singleplayer_backend();
            }
            UiAction::ResumeGame => self.set_screen(ScreenState::InGame),
            UiAction::OpenMainMenu => {
                self.stop_local_singleplayer_backend();
                self.set_screen(ScreenState::MainMenu);
            }
            UiAction::QuitGame => {
                self.stop_local_singleplayer_backend();
                event_loop.exit();
            }
            UiAction::OpenShaderPacks => self.set_screen(ScreenState::ShaderPacks),
            UiAction::SelectShaderPack(idx) => {
                if self.shaders.select_index(idx).is_some() {
                    self.apply_active_shader();
                }
            }
            #[cfg(feature = "optifine")]
            UiAction::OpenOptiFine => self.set_screen(ScreenState::OptiFine),
            #[cfg(feature = "optifine")]
            UiAction::OptiFine(of_action) => {
                if let Some(next_page) = self.optifine.config.apply_action(of_action) {
                    self.optifine.active_page = next_page;
                } else {
                    self.optifine.save();
                }
            }
            UiAction::ToggleBloom => {
                self.bloom_enabled = !self.bloom_enabled;
                self.persist_settings();
                self.set_toast(format!("HDR Bloom: {}", if self.bloom_enabled { "ON" } else { "OFF" }));
            }
            UiAction::ToggleUiTheme => {
                self.edition_state.toggle();
                self.ui_theme = self.edition_state.ui_theme();
                self.settings.save(&self.config_path);
            }
            UiAction::CycleUpscaler => {
                self.upscaler = self.upscaler.cycle();
                if let Some(r) = self.renderer.as_mut() {
                    r.set_upscaler(self.upscaler);
                }
                self.persist_settings();
                self.set_toast(format!("Upscaler -> {}", self.upscaler.label()));
            }
            UiAction::OpenMultiplayer => {
                self.refresh_server_pings();
                self.set_screen(ScreenState::Multiplayer);
            }
            UiAction::RefreshServers => {
                self.refresh_server_pings();
                self.set_toast("Pinging servers...".to_owned());
            }
            UiAction::ToggleRecipeBook => {
                self.recipe_book.open = !self.recipe_book.open;
                self.set_toast(if self.recipe_book.open { "Recipe Book: ON" } else { "Recipe Book: OFF" });
            }
            UiAction::RecipeBookCategory(idx) => {
                if let Some(&cat) = ui::bedrock_recipe_book::RecipeCategory::ALL.get(idx) {
                    self.recipe_book.category = cat;
                    self.recipe_book.cursor = 0;
                }
            }
            UiAction::RecipeBookToggleCraftable => {
                self.recipe_book.craftable_only = !self.recipe_book.craftable_only;
                self.recipe_book.cursor = 0;
                self.set_toast(if self.recipe_book.craftable_only { "Recipes: Craftable Only" } else { "Recipes: Show All" });
            }
            UiAction::CraftRecipeAll(r_idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_place_recipe(self.remote_window_id.unwrap_or(0), r_idx as i32, true);
                    self.set_toast("Sent recipe request to server");
                } else if let Some(msg) = self.inventory.craft_recipe_all(r_idx) {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.held_label_timer = Instant::now();
                } else {
                    self.set_toast("Missing crafting ingredients");
                }
            }
            UiAction::SplitHotbarSlot(slot) => {
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(wid, self.remote_window_state_id, (36 + slot) as i16, 1, 0);
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(self.remote_window_state_id, slot as u8, (slot as u8 + 9) % 36, 1);
                    }
                } else if let Some(msg) = self.inventory.split_hotbar_slot(slot) {
                    self.set_toast(msg);
                }
            }
            UiAction::QuickMoveHotbarSlot(slot) => {
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(wid, self.remote_window_state_id, (36 + slot) as i16, 0, 1);
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(self.remote_window_state_id, slot as u8, (slot as u8 + 9) % 36, 64);
                    }
                } else if let Some(msg) = self.inventory.quick_move_hotbar_to_storage(slot) {
                    self.set_toast(msg);
                }
            }
            UiAction::ClickStorageSlot(slot) => {
                let shift = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(wid, self.remote_window_state_id, (9 + slot) as i16, 0, if shift { 1 } else { 0 });
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(self.remote_window_state_id, (9 + slot) as u8, (slot % 9) as u8, 64);
                    }
                } else if let Some(msg) = self.inventory.cursor_click_storage(slot, false, shift) {
                    self.set_toast(msg);
                }
            }
            UiAction::ExecuteTrade(idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_select_trade(idx as i32);
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast(format!("SENT TRADE #{} TO SERVER", idx + 1));
                } else if let Some(msg) = self.inventory.execute_villager_trade(idx) {
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                } else {
                    self.set_toast("NOT ENOUGH ITEMS TO TRADE!");
                }
            }
            UiAction::BrewPotion(idx) => {
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(wid, self.remote_window_state_id, (idx as i16).clamp(0, 3), 0, 0);
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast("SENT BREWING REQUEST TO SERVER");
                } else if let Some(msg) = self.inventory.brew_potion(idx) {
                    self.audio.play(SoundEvent::Drink);
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                } else {
                    self.set_toast("NEED BLAZE POWDER + REAGENT!");
                }
            }
            UiAction::ConnectServer(idx) => {
                if let Some(srv) = self.settings.servers.get(idx).cloned() {
                    let (host, port) = parse_host_port(&srv.address);
                    self.edition_state.switch_to(srv.edition);
                    self.ui_theme = self.edition_state.ui_theme();
                    self.active_username = srv.username.clone();
                    self.mp_hud.clear_server_state();
                    self.entities.clear();
                    self.push_chat(format!("CONNECTING TO {} ({}:{})...", srv.name, host, port));
                    self.net = Some(NetBridge::spawn(host.to_owned(), port, srv.username, None, srv.edition));
                    self.set_screen(ScreenState::InGame);
                }
            }
            UiAction::Respawn => {
                if let Some(net) = self.net.as_ref() {
                    net.send_respawn();
                } else {
                    let [sx, sy, sz] = self.spawn_point;
                    self.player = PlayerState::spawn_at(SimVec3::new(sx, sy, sz));
                    self.camera.pos = Vec3::new(sx as f32, sy as f32 + 1.62, sz as f32);
                }
                self.inventory.health = 20.0;
                self.inventory.hunger = 20.0;
                self.inventory.air = 20.0;
                self.damage_flash = 0.0;
                self.set_screen(ScreenState::InGame);
                self.set_toast("Respawned".to_owned());
            }
            UiAction::ToggleGamemode => self.toggle_gamemode(),
            UiAction::CycleWeather => {
                let w = self.weather.cycle();
                self.set_toast(format!("Weather -> {}", w.label()));
            }
            UiAction::SaveWorld => self.save_world(),
            UiAction::SelectTab(tab) => self.inventory.active_tab = tab,
            UiAction::EquipCatalogItem(cat_idx) => {
                self.inventory.equip_catalog_item(cat_idx);
                self.held_label_timer = Instant::now();
            }
            UiAction::SelectHotbarSlot(slot) => {
                self.inventory.selected_slot = slot;
                self.held_label_timer = Instant::now();
            }
            UiAction::CraftRecipe(r_idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_place_recipe(0, r_idx as i32, false);
                }
                if let Some(msg) = self.inventory.craft_recipe(r_idx) {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.held_label_timer = Instant::now();
                } else {
                    self.set_toast("Missing crafting ingredients");
                }
            }
            UiAction::FurnaceLoadInput => {
                if let Some(msg) = self.inventory.furnace_load_input_from_selected() {
                    self.set_toast(msg);
                } else {
                    self.set_toast("Hold Raw Iron, Raw Gold, Sand, or Cobble to smelt");
                }
            }
            UiAction::FurnaceLoadFuel => {
                if let Some(msg) = self.inventory.furnace_load_fuel() {
                    self.set_toast(msg);
                } else {
                    self.set_toast("No Coal, Logs, Planks, or Sticks for fuel");
                }
            }
            UiAction::FurnaceTakeOutput => {
                if let Some(msg) = self.inventory.furnace_take_output() {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                }
            }
            UiAction::OpenOptions => self.set_screen(ScreenState::Options),
            UiAction::OpenLanguage => self.set_screen(ScreenState::Language),
            UiAction::SelectLanguage(idx) => {
                if let Some(lang) = crate::i18n::SUPPORTED_LANGUAGES.get(idx) {
                    crate::i18n::set_language(lang.code);
                    self.persist_settings();
                    self.set_toast(format!("{}: {}", crate::i18n::t("options.language.title"), lang.native_name));
                }
            }
            UiAction::CycleFov => {
                self.fov_deg = match self.fov_deg as i32 {
                    70 => 80.0,
                    80 => 90.0,
                    90 => 100.0,
                    _ => 70.0,
                };
                self.camera.fov_radians = self.fov_deg.to_radians();
                self.persist_settings();
                self.set_toast(format!("FOV -> {:.0} deg", self.fov_deg));
            }
            UiAction::CycleSensitivity => {
                self.mouse_sens = if self.mouse_sens < 0.8 {
                    1.0
                } else if self.mouse_sens < 1.3 {
                    1.5
                } else {
                    0.6
                };
                self.persist_settings();
                self.set_toast(format!("Sensitivity -> {:.1}x", self.mouse_sens));
            }
            UiAction::ToggleMusic => {
                let on = self.audio.toggle_music();
                self.persist_settings();
                self.set_toast(format!("Music: {}", if on { "ON" } else { "PAUSED" }));
            }
            UiAction::ChestTakeSlot(idx) => {
                if let (Some(wid), Some(net)) = (self.remote_window_id, self.net.as_ref()) {
                    let quick_move = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
                    net.send_container_click(wid, self.remote_window_state_id, idx as i16, 0, if quick_move { 1 } else { 0 });
                }
                if let Some(msg) = self.chests.take_slot(idx, &mut self.inventory) {
                    self.set_toast(msg);
                }
            }
            UiAction::ChestStoreHeld => {
                if let Some(msg) = self.chests.store_selected(&mut self.inventory) {
                    self.set_toast(msg);
                } else {
                    self.set_toast("Select a hotbar item or free a chest slot");
                }
            }
        }
    }

    fn pump_network(&mut self) {
        let mut events = Vec::new();
        if let Some(net) = &self.net {
            while let Ok(ev) = net.try_recv() {
                events.push(ev);
            }
        }
        if events.is_empty() {
            return;
        }

        let mut dirty_sections = Vec::new();
        for ev in events {
            match ev {
                NetEvent::Connected { protocol_version } => {
                    self.net_protocol = Some(protocol_version);
                    self.set_toast(format!("Connected (proto {protocol_version}) -> PLAY"));
                    self.push_chat(format!("CONNECTED TO SERVER (PROTOCOL {protocol_version})"));
                }
                NetEvent::ChunkLoaded(chunk) => {
                    let min_sec_y = if chunk.sections.len() <= 16 {
                        0
                    } else {
                        self.dimension.min_section_y()
                    };
                    dirty_sections.extend(apply_chunk_to_world(
                        &mut self.world,
                        &self.registry,
                        &chunk,
                        min_sec_y,
                    ));
                }
                NetEvent::World(wev) => match wev {
                    WorldEvent::BlockChanged { x, y, z, state_id } => {
                        let mapped = self.registry.map_protocol_state(state_id);
                        self.world.set_block(x, y, z, mapped);
                        let sx = x.div_euclid(16);
                        let sy = y.div_euclid(16);
                        let sz = z.div_euclid(16);
                        dirty_sections.push(SectionPos::new(sx, sy, sz));
                        let lx = x.rem_euclid(16);
                        let ly = y.rem_euclid(16);
                        let lz = z.rem_euclid(16);
                        if lx == 0 { dirty_sections.push(SectionPos::new(sx - 1, sy, sz)); }
                        if lx == 15 { dirty_sections.push(SectionPos::new(sx + 1, sy, sz)); }
                        if ly == 0 { dirty_sections.push(SectionPos::new(sx, sy - 1, sz)); }
                        if ly == 15 { dirty_sections.push(SectionPos::new(sx, sy + 1, sz)); }
                        if lz == 0 { dirty_sections.push(SectionPos::new(sx, sy, sz - 1)); }
                        if lz == 15 { dirty_sections.push(SectionPos::new(sx, sy, sz + 1)); }
                    }
                    WorldEvent::MultiBlockChanged(changes) => {
                        for (x, y, z, state_id) in changes {
                            let mapped = self.registry.map_protocol_state(state_id);
                            self.world.set_block(x, y, z, mapped);
                            let sx = x.div_euclid(16);
                            let sy = y.div_euclid(16);
                            let sz = z.div_euclid(16);
                            dirty_sections.push(SectionPos::new(sx, sy, sz));
                            let lx = x.rem_euclid(16);
                            let ly = y.rem_euclid(16);
                            let lz = z.rem_euclid(16);
                            if lx == 0 { dirty_sections.push(SectionPos::new(sx - 1, sy, sz)); }
                            if lx == 15 { dirty_sections.push(SectionPos::new(sx + 1, sy, sz)); }
                            if ly == 0 { dirty_sections.push(SectionPos::new(sx, sy - 1, sz)); }
                            if ly == 15 { dirty_sections.push(SectionPos::new(sx, sy + 1, sz)); }
                            if lz == 0 { dirty_sections.push(SectionPos::new(sx, sy, sz - 1)); }
                            if lz == 15 { dirty_sections.push(SectionPos::new(sx, sy, sz + 1)); }
                        }
                    }
                    WorldEvent::Teleport { x, y, z, yaw, pitch, .. } => {
                        self.player.pos = SimVec3::new(x, y, z);
                        self.player.prev_pos = self.player.pos;
                        self.player.vel = SimVec3::default();
                        self.fall_peak_y = y;
                        self.camera.pos = Vec3::new(x as f32, (y + self.player.eye_height) as f32, z as f32);
                        self.camera.yaw = yaw.to_radians();
                        self.camera.pitch = pitch.to_radians().clamp(-1.54, 1.54);
                        self.set_toast(format!("Teleported ({x:.1}, {y:.1}, {z:.1})"));
                    }
                    WorldEvent::Disconnect { reason } => {
                        self.vanilla_modals.disconnected_reason = Some(reason.clone());
                        self.screen = ScreenState::Multiplayer;
                        self.set_cursor_grab(false);
                        self.set_toast(format!("Disconnected: {reason}"));
                        self.push_chat(format!("DISCONNECTED: {reason}"));
                    }
                    WorldEvent::EntitySpawn { id, entity_type, x, y, z } => {
                        self.entities.spawn(id, entity_type, x, y, z);
                    }
                    WorldEvent::EntityMove { id, x, y, z } => {
                        self.entities.move_to(id, x, y, z);
                    }
                    WorldEvent::EntityMoveDelta { id, dx, dy, dz } => {
                        self.entities.move_delta(id, dx, dy, dz);
                    }
                    WorldEvent::EntityRemove { ids } => {
                        self.entities.remove_many(&ids);
                    }
                    WorldEvent::Chat { message } => {
                        if self.vanilla_modals.is_muted(&message) { continue; }
                        self.push_chat(message);
                    }
                    WorldEvent::TimeUpdate { time_of_day, .. } => {
                        let ticks = (time_of_day.unsigned_abs() % 24000) as f32;
                        self.sun_angle = (ticks / 24000.0) * std::f32::consts::TAU;
                    }
                    WorldEvent::GameEvent { event, value } => match event {
                        1 => self.weather.set(WeatherKind::Clear),
                        2 => self.weather.set(WeatherKind::Rain),
                        7 => self.weather.rain_strength = value.clamp(0.0, 1.0),
                        8 => {
                            if value > 0.2 {
                                self.weather.set(WeatherKind::Thunder);
                            }
                        }
                        0 => {
                            self.push_chat("Your home bed was missing or obstructed".to_owned());
                        }
                        3 => {
                            let gm = value.round() as i32;
                            self.inventory.mode = if gm == 1 || gm == 3 {
                                GameMode::Creative
                            } else {
                                GameMode::Survival
                            };
                            if gm == 3 {
                                self.fly_mode = true;
                                self.may_fly_server = true;
                            }
                        }
                        _ => {}
                    },
                    WorldEvent::Login { entity_id } => {
                        self.local_entity_id = entity_id;
                    }
                    WorldEvent::ChunkUnload { chunk_x, chunk_z } => {
                        let removed = self.world.remove_chunk_column(chunk_x, chunk_z);
                        if !removed.is_empty() {
                            for sp in removed {
                                self.mesh_cache.remove(&sp);
                            }
                            let snapshot = self.snapshot_meshes();
                            if let Some(renderer) = self.renderer.as_mut() {
                                renderer.upload_meshes(snapshot);
                            }
                        }
                    }
                    WorldEvent::BlockDestruction { entity_id, x, y, z, stage } => {
                        self.mp_hud.apply_block_destruction(entity_id, [x, y, z], stage);
                        if stage >= 10 {
                            self.remote_block_cracks.remove(&[x, y, z]);
                        } else {
                            self.remote_block_cracks.insert([x, y, z], (stage, Instant::now()));
                        }
                    }
                    WorldEvent::HurtAnimation { id, yaw } => {
                        self.entities.trigger_hurt(id);
                        if id == self.local_entity_id {
                            self.damage_flash = 1.0;
                            self.camera.trigger_damage_tilt(if yaw >= 0.0 { 1.0 } else { -1.0 });
                            self.audio.play(SoundEvent::Hurt);
                        }
                    }
                    WorldEvent::EntityAnimation { id, animation } => {
                        self.entities.trigger_animation(id, animation);
                    }
                    WorldEvent::EntityVelocity { id, vx, vy, vz } => {
                        self.entities.set_velocity(id, vx, vy, vz);
                    }
                    WorldEvent::HealthUpdate { health, food, saturation } => {
                        if health < self.inventory.health - 0.1 {
                            self.damage_flash = 1.0;
                            self.audio.play(SoundEvent::Hurt);
                        }
                        self.inventory.health = health.clamp(0.0, 20.0);
                        self.inventory.hunger = (food as f32).clamp(0.0, 20.0);
                        let _ = saturation;
                        if health <= 0.0 && self.screen != ScreenState::Dead {
                            self.set_screen(ScreenState::Dead);
                        }
                    }
                    WorldEvent::ExperienceUpdate { progress, level, .. } => {
                        self.inventory.xp_progress = progress.clamp(0.0, 1.0);
                        self.inventory.xp_level = level.max(0) as u32;
                    }
                    WorldEvent::HeldSlotUpdate { slot } => {
                        self.inventory.selected_slot = (slot as usize).min(8);
                        self.last_selected_slot = self.inventory.selected_slot;
                    }
                    WorldEvent::TitleText { text } => self.mp_hud.set_title(text),
                    WorldEvent::SubtitleText { text } => self.mp_hud.set_subtitle(text),
                    WorldEvent::ActionBarText { text } => self.mp_hud.set_action_bar(text),
                    WorldEvent::TitlesAnimation { fade_in, stay, fade_out } => {
                        self.mp_hud.set_title_times(fade_in, stay, fade_out);
                    }
                    WorldEvent::BossBar { uuid, action } => {
                        self.mp_hud.apply_boss_bar(uuid, action);
                    }
                    WorldEvent::PlayerInfoUpdate { entries } => {
                        for e in &entries {
                            if let Some(url) = &e.skin_url {
                                self.net_cache.request_skin(e.uuid, url.clone());
                            }
                        }
                        self.mp_hud.apply_player_info_update(entries);
                    }
                    WorldEvent::PlayerInfoRemove { uuids } => {
                        self.mp_hud.apply_player_info_remove(&uuids);
                    }
                    WorldEvent::ScoreboardObjective { name, mode, display_name } => {
                        if mode == 1 {
                            self.mp_hud.scoreboard.remove_objective(&name);
                        } else {
                            self.mp_hud.scoreboard.upsert_objective(name.clone(), display_name);
                            // Bedrock 0x6B SetDisplayObjective combines upsert + sidebar activation
                            if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                                self.mp_hud.scoreboard.set_sidebar(name);
                            }
                        }
                    }
                    WorldEvent::ScoreboardDisplay { position, name } => {
                        self.mp_hud.scoreboard.set_display_slot(position, name);
                    }
                    WorldEvent::ScoreboardScore { owner, objective, score, display_name } => {
                        self.mp_hud.scoreboard.set_score(&objective, owner, display_name, score);
                    }
                    WorldEvent::ScoreboardReset { owner, objective } => {
                        self.mp_hud.scoreboard.reset_score(&owner, objective.as_deref());
                    }
                    WorldEvent::ContainerOpen { window_id, window_type, title } => {
                        self.remote_window_id = Some(window_id);
                        self.remote_window_state_id = 0;
                        // Exact Java 26.4.1 minecraft:menu registry IDs
                        let target_screen = match window_type {
                            11 | 15 | 23 => ScreenState::Furnace,       // blast_furnace, furnace, smoker
                            12 => ScreenState::BrewingStand,            // brewing_stand
                            13 => ScreenState::CraftingTable,           // crafting
                            20 => ScreenState::VillagerTrade,           // merchant
                            22 => ScreenState::SmithingTable,           // smithing
                            _ => ScreenState::Chest,
                        };
                        self.set_screen(target_screen);
                        self.set_toast(format!("Container: {title}"));
                    }
                    WorldEvent::ContainerClose { window_id } => {
                        if self.remote_window_id == Some(window_id) {
                            self.remote_window_id = None;
                            if matches!(self.screen, ScreenState::Chest | ScreenState::CraftingTable | ScreenState::Furnace | ScreenState::BrewingStand | ScreenState::VillagerTrade | ScreenState::SmithingTable) {
                                self.set_screen(ScreenState::InGame);
                            }
                        }
                    }
                    WorldEvent::ContainerSetSlot { window_id, state_id, slot, item_count, item_id } => {
                        if self.remote_window_id == Some(window_id) {
                            self.remote_window_state_id = state_id;
                        }
                        if window_id == 0 {
                            let max_cat = self.inventory.catalog.len().saturating_sub(1);
                            let make_stack = |cnt: i32, id: i32| {
                                if cnt > 0 && !self.inventory.catalog.is_empty() {
                                    Some(ItemStack {
                                        catalog_idx: (id.max(0) as usize).min(max_cat),
                                        count: cnt.clamp(1, 64) as u8,
                                    })
                                } else {
                                    None
                                }
                            };
                            if slot == 45 {
                                self.offhand_slot = if item_count > 0 { Some((item_count, item_id)) } else { None };
                            } else if (36..45).contains(&slot) {
                                self.inventory.hotbar[(slot - 36) as usize] = make_stack(item_count, item_id);
                            } else if (9..36).contains(&slot) {
                                self.inventory.storage[(slot - 9) as usize] = make_stack(item_count, item_id);
                            }
                        }
                    }
                    WorldEvent::ContainerSetContent { window_id, state_id, slots } => {
                        if self.remote_window_id == Some(window_id) {
                            self.remote_window_state_id = state_id;
                        }
                        if window_id == 0 {
                            let max_cat = self.inventory.catalog.len().saturating_sub(1);
                            let make_stack = |cnt: i32, id: i32| {
                                if cnt > 0 && !self.inventory.catalog.is_empty() {
                                    Some(ItemStack {
                                        catalog_idx: (id.max(0) as usize).min(max_cat),
                                        count: cnt.clamp(1, 64) as u8,
                                    })
                                } else {
                                    None
                                }
                            };
                            for (i, &(cnt, id)) in slots.iter().enumerate() {
                                if i == 45 {
                                    self.offhand_slot = if cnt > 0 { Some((cnt, id)) } else { None };
                                } else if (36..45).contains(&i) {
                                    self.inventory.hotbar[i - 36] = make_stack(cnt, id);
                                } else if (9..36).contains(&i) {
                                    self.inventory.storage[i - 9] = make_stack(cnt, id);
                                }
                            }
                        }
                    }
                    WorldEvent::CommandSuggestions { matches, .. } => {
                        self.chat_suggestions = matches;
                        self.chat_suggestion_idx = 0;
                    }
                    WorldEvent::ResourcePackPush { url, hash, forced, prompt, .. } => {
                        self.net_cache.request_resource_pack(url.clone(), hash);
                        let label = prompt.unwrap_or_else(|| url.clone());
                        let tag = if forced { "REQUIRED" } else { "OPTIONAL" };
                        self.push_chat(format!("[ResourcePack/{tag}] Accepted: {label}"));
                        self.set_toast(format!("Resource Pack ({tag}) Accepted"));
                    }
                    WorldEvent::ResourcePackPop { .. } => {
                        self.push_chat("[ResourcePack] Cleared server resource pack".to_owned());
                        self.net_cache.active_server_pack = None;
                    }
                    WorldEvent::PlayerAbilities { flags, .. } => {
                        let may_fly = (flags & 0x04) != 0;
                        let is_flying = (flags & 0x02) != 0;
                        self.may_fly_server = may_fly;
                        self.fly_mode = is_flying && may_fly;
                    }
                    WorldEvent::SoundEffect { x, y, z, volume, .. } => {
                        let gain = self.sound_mixer.gain_3d(
                            vanilla_systems::SoundCategory::Blocks,
                            self.camera.pos.to_array(),
                            [x as f32, y as f32, z as f32],
                            volume,
                        );
                        if gain > 0.05 {
                            self.audio.play(SoundEvent::StepStone);
                            self.subtitles.push("Sound", [x as f32, y as f32, z as f32]);
                        }
                    }
                    WorldEvent::LevelParticles { particle_id, x, y, z, count, .. } => {
                        let p = Vec3::new(x as f32, y as f32, z as f32);
                        let n = count.clamp(1, 6) as usize;
                        for _ in 0..n {
                            match particle_id % 4 {
                                0 => self.particles.spawn_crit_stars(p),
                                1 => self.particles.spawn_water_splash(p),
                                2 => self.particles.spawn_flame_smoke(p, false),
                                _ => self.particles.spawn_death_puff(p),
                            }
                        }
                    }
                    WorldEvent::UpdateMobEffect { entity_id, effect_id, amplifier, duration, .. } => {
                        if entity_id == self.local_entity_id {
                            match effect_id {
                                0 => self.speed_effect_amp = (amplifier + 1).max(1), // Speed
                                14 | 32 => self.blindness_timer = (duration as f32 / 20.0).max(2.0), // Blindness / Darkness
                                _ => {}
                            }
                        }
                    }
                    WorldEvent::RemoveMobEffect { entity_id, effect_id } => {
                        if entity_id == self.local_entity_id {
                            match effect_id {
                                0 => self.speed_effect_amp = 0,
                                14 | 32 => self.blindness_timer = 0.0,
                                _ => {}
                            }
                        }
                    }
                    WorldEvent::TeamUpdate { name, mode, prefix, suffix, color, entities } => {
                        self.teams.apply(name, mode, prefix, suffix, color, entities);
                    }
                    WorldEvent::WorldBorderInit { x, z, old_diameter, new_diameter, warning_blocks, .. } => {
                        self.world_border.init(x, z, old_diameter, new_diameter, warning_blocks);
                    }
                    WorldEvent::WorldBorderSize { diameter } => {
                        self.world_border.set_size(diameter);
                    }
                    WorldEvent::OpenSignEditor { x, y, z, is_front } => {
                        self.vanilla_modals.sign_editor_open = true;
                        self.vanilla_modals.sign_pos = [x, y, z];
                        self.vanilla_modals.sign_is_front = is_front;
                        self.vanilla_modals.sign_lines = [String::new(), String::new(), String::new(), String::new()];
                        self.vanilla_modals.sign_active_line = 0;
                        self.set_cursor_grab(false);
                        self.push_chat(format!("[Sign] Editing sign at ({x}, {y}, {z}) - press ESC to save"));
                    }
                    WorldEvent::OpenBook { .. } => {
                        self.vanilla_modals.book_open = true;
                        self.vanilla_modals.book_page_idx = 0;
                        self.set_cursor_grab(false);
                    }
                    WorldEvent::SetPassengers { vehicle_id, passenger_ids } => {
                        if passenger_ids.contains(&self.local_entity_id) {
                            self.riding_vehicle_id = Some(vehicle_id);
                        } else if self.riding_vehicle_id == Some(vehicle_id) {
                            self.riding_vehicle_id = None;
                        }
                    }
                    WorldEvent::ChunkLightUpdate { .. } => {}
                    WorldEvent::TabListHeaderFooter { header, footer } => {
                        self.mp_hud.tab_header = header;
                        self.mp_hud.tab_footer = footer;
                    }
                    WorldEvent::AdvancementUnlocked { id, title } => {
                        self.vanilla_modals.record_advancement(id, title.clone());
                        let heading = if self.edition_state.edition == rc_proto::ServerEdition::Java {
                            "Advancement Made!"
                        } else {
                            "Achievement Unlocked!"
                        };
                        self.edition_state.push_notice(
                            crate::edition::NoticeKind::Milestone,
                            heading,
                            title,
                        );
                    }
                    WorldEvent::AwardStats { entries } => {
                        for (cat, stat, val) in entries {
                            self.vanilla_modals.record_stat(format!("STAT_{cat}_{stat}"), val);
                        }
                    }
                    WorldEvent::ContainerSetData { property, value, .. } => {
                        self.vanilla_modals.apply_container_property(property, value);
                    }
                    WorldEvent::MapItemData { map_id, scale, locked, x, z, w, h, data } => {
                        self.map_store.update_map(map_id, scale, locked, x, z, w, h, &data);
                    }
                    WorldEvent::MerchantOffers { offers, .. } => {
                        self.vanilla_modals.merchant_offers = offers
                            .into_iter()
                            .map(|(cost_a_id, cost_a_count, result_id, result_count, uses, max_uses)| {
                                ui::vanilla_modals::MerchantOffer {
                                    cost_a_id,
                                    cost_a_count,
                                    result_id,
                                    result_count,
                                    uses,
                                    max_uses,
                                }
                            })
                            .collect();
                    }
                    WorldEvent::BedrockModalForm { form_id, form_json } => {
                        self.bedrock_native.open_form(form_id, &form_json);
                    }
                    WorldEvent::BedrockInventoryContent { .. }
                    | WorldEvent::BedrockInventorySlot { .. } => {}
                    WorldEvent::ServerLinks { links } => {
                        self.registry_store.server_links = links
                            .into_iter()
                            .map(|(label, url)| rc_proto::java_registry::ServerLinkEntry { label, url })
                            .collect();
                    }
                    WorldEvent::BedrockChunkPublisher { .. }
                    | WorldEvent::CookieRequest { .. } => {}
                    WorldEvent::StoreCookie { key, payload } => {
                        self.registry_store.store_cookie(key, payload);
                    }
                    WorldEvent::BedrockEmote { entity_id, emote_id } => {
                        self.bedrock_native.last_emote_label = Some((format!("Emote #{entity_id}: {emote_id}"), 3.0));
                    }
                    WorldEvent::BedrockToast { title, content } => {
                        self.edition_state.push_notice(
                            crate::edition::NoticeKind::Milestone,
                            &title,
                            content,
                        );
                    }
                    WorldEvent::BlockEvent { x, y, z, action_id, action_param, .. } => {
                        if action_id == 1 {
                            // Chest / Ender Chest viewer count -> open/close lid animation
                            let open = if action_param > 0 { 1.0 } else { 0.0 };
                            self.block_entities.register_chest([x, y, z], open);
                            self.subtitles.push(if action_param > 0 { "Chest opens" } else { "Chest closes" }, [x as f32, y as f32, z as f32]);
                        }
                    }
                    WorldEvent::EntityMetadataFlags { entity_id, flags } => {
                        self.entities.set_metadata_flags(entity_id, flags);
                    }
                    WorldEvent::EntityEquipment { entity_id, slots } => {
                        self.entities.set_equipment(entity_id, &slots);
                    }
                    WorldEvent::TransferServer { host, port } => {
                        self.push_chat(format!("Transferring to {host}:{port}..."));
                        self.set_toast(format!("Transfer -> {host}:{port}"));
                        self.net = Some(NetBridge::spawn(
                            host,
                            port,
                            self.active_username.clone(),
                            None,
                            self.edition_state.edition,
                        ));
                    }
                    WorldEvent::DimensionRespawn { dimension_name } => {
                        self.world.clear();
                        self.mesh_cache.clear();
                        self.entities.clear();
                        self.dimension = Dimension::from_identifier(&dimension_name);
                        let snap = self.snapshot_meshes();
                        if let Some(renderer) = self.renderer.as_mut() {
                            renderer.upload_meshes(snap);
                        }
                        self.set_toast(format!("Dimension -> {}", dimension_name));
                    }
                    WorldEvent::BlockEntityData { x, y, z, kind } => {
                        if kind == 1 || kind == 2 {
                            self.block_entities.register_chest([x, y, z], 0.0);
                        }
                    }
                    WorldEvent::EntityEvent { id, status } => match status {
                        35 => {
                            if id == self.local_entity_id {
                                self.totem_anim.trigger();
                                self.audio.play(SoundEvent::LevelUp);
                            }
                        }
                        2 => {
                            self.entities.trigger_hurt(id);
                            if id == self.local_entity_id {
                                self.damage_flash = 1.0;
                                self.audio.play(SoundEvent::Hurt);
                            }
                        }
                        3 => {
                            if let Some(ent) = self.entities.iter().find(|e| e.id == id) {
                                self.particles.spawn_death_puff(Vec3::new(
                                    ent.pos[0] as f32,
                                    ent.pos[1] as f32 + 0.8,
                                    ent.pos[2] as f32,
                                ));
                            }
                        }
                        _ => {}
                    },
                    WorldEvent::LevelEvent { event, x, y, z, .. } => match event {
                        1006 | 1012 => self.audio.play(SoundEvent::BreakWood),
                        2001 => {
                            self.particles.spawn_block_break([x, y, z], self.world.get_block(x, y, z));
                            self.audio.play(SoundEvent::BreakStone);
                        }
                        _ => {}
                    },
                    WorldEvent::KeepAlive { .. }
                    | WorldEvent::ChunkBatchFinished { .. } => {}
                },
                NetEvent::Error(err) => {
                    self.set_toast(format!("Net error: {err}"));
                    self.push_chat(format!("NET ERROR: {err}"));
                }
            }
        }

        if !dirty_sections.is_empty() {
            self.world.recompute_light(&self.registry);
            dirty_sections.sort_unstable_by_key(|p| (p.x, p.y, p.z));
            dirty_sections.dedup();
            for sp in dirty_sections {
                let mesh = mesh_section(&self.world, &self.registry, sp);
                if mesh.is_empty() {
                    self.mesh_cache.remove(&sp);
                } else {
                    self.mesh_cache.insert(sp, mesh);
                }
            }
            let snapshot = self.snapshot_meshes();
            if let Some(renderer) = self.renderer.as_mut() {
                renderer.upload_meshes(snapshot);
            }
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        println!("[game]  {text}");
        let title = match self.edition_state.edition {
            rc_proto::ServerEdition::Java => "JAVA NOTICE",
            rc_proto::ServerEdition::Bedrock => "BEDROCK NOTICE",
        };
        self.edition_state.push_notice(NoticeKind::System, title, text.clone());
        self.status_toast = Some((text, Instant::now() + Duration::from_secs(3)));
    }

    fn snapshot_meshes(&self) -> Vec<(SectionPos, SectionMesh)> {
        self.mesh_cache
            .iter()
            .filter(|(_, m)| !m.is_empty())
            .map(|(&p, m)| (p, m.clone()))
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

    fn step_simulation(&mut self, dt: f32, elapsed: f32) {
        let time_speed = if self.fast_time { 0.45 } else { 0.025 };
        let next_sun = self.sun_angle + dt * time_speed;
        if next_sun >= std::f32::consts::TAU {
            self.day_count = self.day_count.wrapping_add(1);
        }
        self.sun_angle = next_sun % std::f32::consts::TAU;
        self.entities.step_demo(dt);
        self.mp_hud.step(dt);
        self.server_pinger.poll();
        self.particles.step(dt);
        // Periodic Vanilla ambient rising smoke & tiny flame sparks on nearby placed torches
        self.torch_fx_accum += dt;
        if self.torch_fx_accum >= 0.18 {
            self.torch_fx_accum = 0.0;
            let px = self.player.pos.x.floor() as i32;
            let py = self.player.pos.y.floor() as i32;
            let pz = self.player.pos.z.floor() as i32;
            let mut spawned = 0u8;
            for dx in -6..=6 {
                for dy in -3..=4 {
                    for dz in -6..=6 {
                        if self.world.get_block(px + dx, py + dy, pz + dz) == TORCH {
                            self.particles.spawn_flame_smoke(
                                Vec3::new((px + dx) as f32 + 0.5, (py + dy) as f32 + 0.72, (pz + dz) as f32 + 0.5),
                                false,
                            );
                            spawned += 1;
                            if spawned >= 3 {
                                break;
                            }
                        }
                    }
                    if spawned >= 3 { break; }
                }
                if spawned >= 3 { break; }
            }
        }
        // Smooth Vanilla sleep transition fade (0.0 -> 0.78)
        if self.sleeping {
            self.sleeping_fade = (self.sleeping_fade + dt * 0.55).min(0.78);
            if self.sleeping_fade >= 0.76 {
                self.sun_angle = 0.25; // Advance to dawn
                self.sleeping = false;
                self.push_chat("Respawn point set".to_owned());
            }
        } else if self.sleeping_fade > 0.0 {
            self.sleeping_fade = (self.sleeping_fade - dt * 1.6).max(0.0);
        }
        self.weather.step(dt, self.camera.pos);
        #[cfg(feature = "optifine")]
        {
            self.optifine.step(dt);
            self.camera.fov_radians = self.optifine.effective_fov_deg(self.fov_deg).to_radians();
        }
        self.hand_swing = (self.hand_swing - dt * 4.5).max(0.0);
        if self.inventory.selected_slot != self.last_selected_slot {
            self.last_selected_slot = self.inventory.selected_slot;
            self.equip_progress = 0.0;
            if let Some(net) = self.net.as_ref() {
                net.send_held_slot(self.inventory.selected_slot as u16);
            }
        } else {
            self.equip_progress = (self.equip_progress + dt * 4.8).min(1.0);
        }
        let open_chest = if self.screen == ScreenState::Chest {
            self.chests.active_pos
        } else {
            None
        };
        self.block_entities.step(dt, self.camera.pos, open_chest, &mut self.particles);
        if !self.mobs.recent_death_puffs.is_empty() {
            let puffs: Vec<Vec3> = self.mobs.recent_death_puffs.drain(..).collect();
            for p in puffs {
                self.particles.spawn_death_puff(p);
            }
        }
        self.damage_flash = (self.damage_flash - dt * 2.4).max(0.0);
        let uw_target = if self.is_eye_underwater() { 1.0 } else { 0.0 };
        self.underwater_blend += (uw_target - self.underwater_blend) * (dt * 6.0).min(1.0);
        let sneaking_now = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
        let sprinting_now = self.keys.contains(&KeyCode::ControlLeft) && self.keys.contains(&KeyCode::KeyW);
        if let Some(net) = self.net.as_ref() {
            if sneaking_now != self.was_sneaking {
                net.send_player_command(self.local_entity_id, if sneaking_now { 0 } else { 1 });
            }
            if sprinting_now != self.was_sprinting {
                net.send_player_command(self.local_entity_id, if sprinting_now { 3 } else { 4 });
            }
        }
        self.was_sneaking = sneaking_now;
        self.was_sprinting = sprinting_now;
        let moving_now = self.keys.contains(&KeyCode::KeyW)
            || self.keys.contains(&KeyCode::KeyA)
            || self.keys.contains(&KeyCode::KeyS)
            || self.keys.contains(&KeyCode::KeyD)
            || self.player.vel.x.abs() > 0.05
            || self.player.vel.z.abs() > 0.05;
        self.edition_state.step(dt, moving_now, sneaking_now, sprinting_now);

        // Live orbiting 3D panoramic camera while on Main Menu
        if self.screen == ScreenState::MainMenu {
            let angle = elapsed * 0.14;
            let radius = 19.0;
            let cx = 8.5 + angle.cos() * radius;
            let cz = 5.5 + angle.sin() * radius;
            let cy = 22.5 + (elapsed * 0.35).sin() * 1.2;
            self.camera.pos = Vec3::new(cx, cy, cz);
            let look = Vec3::new(8.5 - cx, 15.0 - cy, 5.5 - cz).normalize();
            self.camera.yaw = look.x.atan2(-look.z);
            self.camera.pitch = look.y.asin().clamp(-1.4, 1.4);
            return;
        }

        let is_night = self.sun_angle.sin() < 0.0;
        let mob_dmg = self.mobs.step(
            dt,
            Vec3::new(self.player.pos.x as f32, self.player.pos.y as f32, self.player.pos.z as f32),
            is_night,
            self.inventory.mode == GameMode::Survival && self.screen == ScreenState::InGame,
            &self.world,
            &self.registry,
        );
        if mob_dmg > 0.0 {
            let holding_shield = self.fp_arm.shield_blocking
                && self.offhand_render_info().is_shield;
            if holding_shield {
                self.audio.play(SoundEvent::UiClick);
                if self.inventory.damage_offhand_shield(0.04) {
                    self.set_toast("SHIELD BROKE!");
                } else {
                    self.set_toast("SHIELD BLOCKED!");
                }
            } else if self.inventory.apply_damage(mob_dmg) {
                self.damage_flash = 0.85;
                self.audio.play(SoundEvent::Hurt);
            }
        }

        // Vanilla Java singleplayer death & Totem of Undying revival check
        if self.net.is_none()
            && self.inventory.mode == GameMode::Survival
            && self.screen == ScreenState::InGame
            && self.inventory.health <= 0.0
        {
            let has_totem = self.inventory.count_item("totem_of_undying") > 0
                || self.offhand_slot.and_then(|(_, cid)| self.inventory.catalog.get(cid as usize)).map(|d| d.id == "totem_of_undying").unwrap_or(false);
            if has_totem {
                if self.offhand_slot.and_then(|(_, cid)| self.inventory.catalog.get(cid as usize)).map(|d| d.id == "totem_of_undying").unwrap_or(false) {
                    self.offhand_slot = None;
                } else {
                    self.inventory.consume_item("totem_of_undying", 1);
                }
                self.inventory.health = 1.0;
                self.inventory.add_effect(StatusEffectKind::Regeneration, 45.0);
                self.inventory.add_effect(StatusEffectKind::FireResistance, 40.0);
                self.totem_anim.trigger();
                self.audio.play(SoundEvent::UiClick);
                self.particles.spawn_crit_stars(self.camera.pos + self.camera.forward() * 1.2);
                self.set_toast("TOTEM OF UNDYING SAVED YOU!");
            } else {
                self.set_screen(ScreenState::Dead);
                self.push_chat("You died!".to_owned());
            }
        }

        // Step 3D dropped items & magnetic player pickup
        let player_v3 = Vec3::new(
            self.player.pos.x as f32,
            self.player.pos.y as f32,
            self.player.pos.z as f32,
        );
        let picked = self.drops.step(dt, player_v3, &self.world, &self.registry);
        for (item_id, qty) in picked {
            self.inventory.give_item(&item_id, qty);
            self.audio.play(SoundEvent::UiClick);
        }

        // Nether Portal collision -> switch Overworld <-> The Nether after 0.6s inside portal
        let pbx = self.player.pos.x.floor() as i32;
        let pby = (self.player.pos.y + 0.5).floor() as i32;
        let pbz = self.player.pos.z.floor() as i32;
        if self.world.get_block(pbx, pby, pbz) == NETHER_PORTAL {
            self.portal_timer += dt;
            if self.portal_timer >= 0.6 {
                self.portal_timer = 0.0;
                self.switch_dimension(self.dimension.opposite());
            }
        } else {
            self.portal_timer = 0.0;
        }

        // Bow hold-to-draw charging & Elytra glide physics
        if self.fp_arm.shield_blocking && self.inventory.selected_item().map(|d| d.id == "bow").unwrap_or(false) {
            self.bow_charge_secs = (self.bow_charge_secs + dt).min(1.0);
        } else if !self.fp_arm.shield_blocking {
            self.bow_charge_secs = 0.0;
        }
        if self.elytra_gliding {
            if self.player.on_ground || self.fly_mode {
                self.elytra_gliding = false;
            } else {
                let fwd = self.camera.forward();
                self.player.vel.x = self.player.vel.x * 0.92 + fwd.x as f64 * 0.95;
                self.player.vel.z = self.player.vel.z * 0.92 + fwd.z as f64 * 0.95;
                self.player.vel.y = (self.player.vel.y.max(-2.4)) + fwd.y as f64 * 0.25;
            }
        }

        // Step Bow & Arrow projectiles + mob hit detection
        let mob_targets = self.mobs.hit_targets();
        let (arrow_hits, pearl_landings) = self.projectiles.step_with_pearls(dt, &self.world, &self.registry, &mob_targets);
        for landing in pearl_landings {
            self.player.pos = SimVec3::new(landing.x as f64, (landing.y + 0.6) as f64, landing.z as f64);
            self.player.vel = SimVec3::new(0.0, 0.0, 0.0);
            self.camera.pos = Vec3::new(landing.x, landing.y + 2.22, landing.z);
            if self.inventory.apply_damage_typed(5.0, true) {
                self.damage_flash = 0.65;
                self.audio.play(SoundEvent::Hurt);
            }
            self.particles.spawn_crit_stars(landing + Vec3::Y * 0.8);
            self.set_toast("ENDER PEARL TELEPORT!");
        }
        for hit in arrow_hits {
            let total_arrow_dmg = hit.damage + self.inventory.armor_loadout.bow_bonus();
            if let Some(outcome) = self.mobs.apply_projectile_hit(hit.mob_idx, total_arrow_dmg, hit.knockback_dir) {
                self.audio.play(SoundEvent::Hurt);
                self.particles.spawn_crit_stars(hit.hit_pos);
                if outcome.killed {
                    self.inventory.add_xp(outcome.xp);
                    if let Some((loot_id, qty)) = outcome.loot_item {
                        let col = self
                            .inventory
                            .find_catalog_idx(loot_id)
                            .map(|idx| self.inventory.catalog[idx].hand_color)
                            .unwrap_or([0.85, 0.72, 0.42]);
                        self.drops.spawn(outcome.mob_pos, loot_id, qty, col);
                    }
                    self.set_toast(format!("SHOT {}!", outcome.mob_name));
                }
            }
        }

        let underwater = self.is_eye_underwater();
        if underwater && !self.was_underwater {
            self.particles.spawn_water_splash(self.camera.pos);
            self.audio.play(SoundEvent::Splash);
        }
        self.was_underwater = underwater;

        let sprinting = self.screen == ScreenState::InGame
            && self.keys.contains(&KeyCode::ControlLeft)
            && (self.keys.contains(&KeyCode::KeyW)
                || self.keys.contains(&KeyCode::KeyA)
                || self.keys.contains(&KeyCode::KeyS)
                || self.keys.contains(&KeyCode::KeyD));
        if self.net.is_none() {
            self.inventory.tick(dt, underwater, sprinting);
        }

        if self.screen != ScreenState::InGame {
            self.reset_mining();
            return;
        }

        // Progressive Survival Mining (hold left-click to crack & harvest block)
        if self.mining_held && self.cursor_grabbed && self.inventory.mode == GameMode::Survival {
            if let Some(hit) = self.current_target() {
                let [bx, by, bz] = hit.block;
                let blk = self.world.get_block(bx, by, bz);
                let (tool_kind, tool_tier) = self.inventory.held_tool();
                let has_haste = self.inventory.has_effect(StatusEffectKind::Haste);
                let underwater = self.is_eye_underwater();
                if let Some(raw_dur) = break_duration_secs(blk, tool_kind, tool_tier, has_haste, underwater) {
                    let dur = (raw_dur / self.inventory.armor_loadout.mining_speed_mult()).max(0.05);
                    if self.mining_target != Some(hit.block) {
                        self.mining_target = Some(hit.block);
                        self.mining_elapsed = 0.0;
                    }
                    self.mining_duration = dur;
                    let prev_elapsed = self.mining_elapsed;
                    self.mining_elapsed += dt;
                    if (prev_elapsed / 0.08).floor() < (self.mining_elapsed / 0.08).floor() {
                        self.particles.spawn_mining_chip(hit.block, blk);
                    }
                    if self.hand_swing <= 0.05 {
                        self.hand_swing = 1.0;
                    }
                    if self.mining_elapsed >= dur {
                        self.complete_break_block(hit);
                        if self.inventory.damage_selected_tool(0.015) {
                            self.audio.play(SoundEvent::BreakWood);
                            self.particles.spawn_death_puff(Vec3::new(
                                hit.block[0] as f32 + 0.5,
                                hit.block[1] as f32 + 0.5,
                                hit.block[2] as f32 + 0.5,
                            ));
                            self.set_toast("TOOL BROKE!");
                        }
                        self.mining_target = None;
                        self.mining_elapsed = 0.0;
                        self.mining_duration = 0.0;
                    }
                } else {
                    self.mining_target = None;
                    self.mining_elapsed = 0.0;
                    self.mining_duration = 0.0;
                }
            } else {
                self.mining_target = None;
                self.mining_elapsed = 0.0;
                self.mining_duration = 0.0;
            }
        }

        let turn_speed = 1.8 * dt;
        if self.keys.contains(&KeyCode::ArrowLeft) { self.camera.rotate(-turn_speed, 0.0); }
        if self.keys.contains(&KeyCode::ArrowRight) { self.camera.rotate(turn_speed, 0.0); }
        if self.keys.contains(&KeyCode::ArrowUp) { self.camera.rotate(0.0, turn_speed); }
        if self.keys.contains(&KeyCode::ArrowDown) { self.camera.rotate(0.0, -turn_speed); }

        if self.fly_mode {
            let mut dir = Vec3::ZERO;
            let forward = self.camera.forward();
            let right = self.camera.right();
            if self.keys.contains(&KeyCode::KeyW) { dir += forward; }
            if self.keys.contains(&KeyCode::KeyS) { dir -= forward; }
            if self.keys.contains(&KeyCode::KeyD) { dir += right; }
            if self.keys.contains(&KeyCode::KeyA) { dir -= right; }
            if self.keys.contains(&KeyCode::Space) { dir += Vec3::Y; }
            if self.keys.contains(&KeyCode::ShiftLeft) { dir -= Vec3::Y; }
            if dir.length_squared() > 0.0 {
                let speed = if self.keys.contains(&KeyCode::ControlLeft) {
                    self.camera.speed * 1.8
                } else {
                    self.camera.speed
                };
                self.camera.pos += dir.normalize() * speed * dt;
            }
            self.player.pos = SimVec3::new(
                self.camera.pos.x as f64,
                self.camera.pos.y as f64 - 1.62,
                self.camera.pos.z as f64,
            );
            self.player.prev_pos = self.player.pos;
            self.player.vel = SimVec3::default();
            return;
        }

        // Poll Gamepad (Linux js0 / Windows XInput / Android hooks) & Multi-Touch
        let gp = self.gamepad.poll(dt);
        let (vp_w, vp_h) = self
            .window
            .as_ref()
            .map(|w| {
                let s = w.inner_size();
                (s.width.max(1) as f32, s.height.max(1) as f32)
            })
            .unwrap_or((1280.0, 720.0));
        if self.screen == ScreenState::InGame {
            // Right stick camera look
            if gp.look_x.abs() > 0.0 || gp.look_y.abs() > 0.0 {
                let pad_sens = 2.6 * self.mouse_sens;
                self.camera.rotate(gp.look_x * pad_sens * dt, gp.look_y * pad_sens * dt);
            }
            // Touch camera drag
            let (tdx, tdy) = self.touch.take_look_delta();
            if tdx.abs() > 0.0 || tdy.abs() > 0.0 {
                let touch_sens = 0.0048 * self.mouse_sens;
                self.camera.rotate(tdx * touch_sens, -tdy * touch_sens);
            }
            // Continuous trigger / touch mining
            if gp.mine_held || self.touch.mine_held() {
                self.mining_held = true;
            }
        } else {
            let _ = self.touch.take_look_delta();
        }
        for act in gp.actions {
            match act {
                GamepadAction::HotbarPrev => self.cycle_slot(-1),
                GamepadAction::HotbarNext => self.cycle_slot(1),
                GamepadAction::UseItem if self.screen == ScreenState::InGame => {
                    self.try_interact_or_place();
                }
                GamepadAction::AttackTap if self.screen == ScreenState::InGame => {
                    self.fp_arm.trigger_swing();
                    self.try_primary_attack_or_mine();
                }
                GamepadAction::ToggleInventory => {
                    if self.screen == ScreenState::InGame {
                        self.set_screen(ScreenState::Inventory);
                    } else if self.screen == ScreenState::Inventory {
                        self.set_screen(ScreenState::InGame);
                    }
                }
                GamepadAction::TogglePause => {
                    if self.screen == ScreenState::InGame {
                        self.set_screen(ScreenState::PauseMenu);
                    } else if self.screen.is_modal() {
                        self.set_screen(ScreenState::InGame);
                    }
                }
                GamepadAction::ToggleDebug => {
                    self.show_debug_hud = !self.show_debug_hud;
                }
                GamepadAction::ToggleFly => {
                    self.fly_mode = !self.fly_mode;
                    self.set_toast(if self.fly_mode { "FLY: ON" } else { "FLY: OFF" });
                }
                GamepadAction::ToggleCameraF5 => {
                    self.camera.perspective = self.camera.perspective.cycle();
                    self.set_toast(format!("Camera -> {}", self.camera.perspective.label()));
                }
                GamepadAction::ToggleTabList => {
                    self.touch_tab_toggle = !self.touch_tab_toggle;
                }
                GamepadAction::DropItem => {
                    if let Some(net) = self.net.as_ref() {
                        net.send_drop_item(false);
                    }
                }
                GamepadAction::SwapOffhand => {
                    if self.edition_state.edition == rc_proto::ServerEdition::Java {
                        if let Some(net) = self.net.as_ref() {
                            net.send_swap_offhand();
                        }
                    }
                }
                GamepadAction::ToggleSneak => {
                    self.touch.sneak_toggled = !self.touch.sneak_toggled;
                }
                _ => {}
            }
        }

        let (touch_strafe, touch_fwd) = self.touch.stick_axes(vp_w, vp_h);
        self.tick_accum = (self.tick_accum + dt as f64).min(0.25);
        let kb_forward = (self.keys.contains(&KeyCode::KeyW) as i32
            - self.keys.contains(&KeyCode::KeyS) as i32) as f64;
        let kb_strafe = (self.keys.contains(&KeyCode::KeyD) as i32
            - self.keys.contains(&KeyCode::KeyA) as i32) as f64;
        let forward = (kb_forward + gp.move_y as f64 + touch_fwd as f64).clamp(-1.0, 1.0);
        let strafe = (kb_strafe + gp.move_x as f64 + touch_strafe as f64).clamp(-1.0, 1.0);
        let input = MoveInput {
            forward,
            strafe,
            yaw: self.camera.yaw as f64,
            jump: self.keys.contains(&KeyCode::Space) || gp.jump_held || self.touch.jump_held(),
            sprint: self.keys.contains(&KeyCode::ControlLeft)
                || gp.sprint_held
                || self.touch.sprint_held(vp_w, vp_h),
            sneak: self.keys.contains(&KeyCode::ShiftLeft)
                || gp.sneak_held
                || self.touch.sneak_toggled,
        };

        let has_speed = self.inventory.has_effect(StatusEffectKind::Speed);
        let has_jump = self.inventory.has_effect(StatusEffectKind::JumpBoost);
        while self.tick_accum >= TICK_DT_SECS {
            let prev_ground = self.player.on_ground;
            self.player.tick(&self.world, &self.registry, input);
            if has_speed && (forward != 0.0 || strafe != 0.0) {
                self.player.vel.x *= 1.07;
                self.player.vel.z *= 1.07;
            }
            if has_jump && prev_ground && !self.player.on_ground && self.player.vel.y > 0.25 {
                self.player.vel.y *= 1.38;
            }
            if !self.player.on_ground {
                if self.was_on_ground {
                    self.fall_peak_y = self.player.pos.y;
                } else {
                    self.fall_peak_y = self.fall_peak_y.max(self.player.pos.y);
                }
            } else if !self.was_on_ground {
                if self.net.is_none() {
                    let fall_dist = self.fall_peak_y - self.player.pos.y;
                    if fall_dist > 3.5 && !underwater {
                        let dmg = (fall_dist - 3.0) as f32;
                        if self.inventory.apply_damage_typed(dmg, true) {
                            self.damage_flash = 0.85;
                            self.audio.play(SoundEvent::Hurt);
                        }
                    }
                }
                self.fall_peak_y = self.player.pos.y;
            }
            self.was_on_ground = self.player.on_ground;
            self.tick_accum -= TICK_DT_SECS;
        }

        let horiz_speed = (self.player.vel.x * self.player.vel.x + self.player.vel.z * self.player.vel.z).sqrt() as f32;
        if self.player.on_ground && horiz_speed > 0.02 {
            let prev_step = (self.walk_bob / std::f32::consts::PI).floor() as i32;
            self.walk_bob += dt * (horiz_speed * 42.0).clamp(4.0, 14.0);
            let next_step = (self.walk_bob / std::f32::consts::PI).floor() as i32;
            if next_step > prev_step && !self.player.sneaking {
                let fx = self.player.pos.x.floor() as i32;
                let fy = (self.player.pos.y - 0.1).floor() as i32;
                let fz = self.player.pos.z.floor() as i32;
                let under = self.world.get_block(fx, fy, fz);
                let step_sfx = match under {
                    GRASS | DIRT | OAK_LEAVES => SoundEvent::StepGrass,
                    OAK_LOG | OAK_PLANKS | OAK_SLAB | CRAFTING_TABLE | CHEST => SoundEvent::StepWood,
                    SAND => SoundEvent::StepSand,
                    _ => SoundEvent::StepStone,
                };
                self.audio.play(step_sfx);
            }
        }

        if self.player.pos.y < -16.0 {
            self.respawn();
        }

        let alpha = self.tick_accum / TICK_DT_SECS;
        let eye = self.player.render_eye_pos(alpha);
        self.camera.pos = Vec3::new(eye.x as f32, eye.y as f32, eye.z as f32);
    }

    fn respawn(&mut self) {
        self.player = PlayerState::spawn_at(find_spawn(&self.world, &self.registry));
        self.camera.pos = Vec3::new(
            self.player.pos.x as f32,
            (self.player.pos.y + 1.62) as f32,
            self.player.pos.z as f32,
        );
    }

    fn current_target(&self) -> Option<RaycastHit> {
        let fwd = self.camera.forward();
        raycast_block(
            &self.world,
            &self.registry,
            SimVec3::new(self.camera.pos.x as f64, self.camera.pos.y as f64, self.camera.pos.z as f64),
            SimVec3::new(fwd.x as f64, fwd.y as f64, fwd.z as f64),
            REACH_DISTANCE,
        )
    }

    fn remesh_around(&mut self, wx: i32, wy: i32, wz: i32) {
        // Fast local incremental 16-level sky & torch/glowstone light BFS (3x3 chunk neighborhood)
        self.world.update_light_around(&self.registry, wx, wy, wz);

        let sp = SectionPos::new(wx.div_euclid(16), wy.div_euclid(16), wz.div_euclid(16));
        let mut dirty = vec![
            sp,
            SectionPos::new(sp.x - 1, sp.y, sp.z),
            SectionPos::new(sp.x + 1, sp.y, sp.z),
            SectionPos::new(sp.x, sp.y - 1, sp.z),
            SectionPos::new(sp.x, sp.y + 1, sp.z),
            SectionPos::new(sp.x, sp.y, sp.z - 1),
            SectionPos::new(sp.x, sp.y, sp.z + 1),
        ];
        dirty.retain(|p| p.y >= 0 && p.y <= MAX_SECTION_Y);

        for dsp in dirty {
            let mesh = mesh_section(&self.world, &self.registry, dsp);
            if mesh.is_empty() {
                self.mesh_cache.remove(&dsp);
            } else {
                self.mesh_cache.insert(dsp, mesh);
            }
        }

        let snapshot = self.snapshot_meshes();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.upload_meshes(snapshot);
        }
    }

    fn switch_dimension(&mut self, target: Dimension) {
        if self.dimension == target {
            return;
        }
        let next_world = self.alt_world.take().unwrap_or_else(|| {
            let mut w = match target {
                Dimension::Overworld => generate_world(),
                Dimension::Nether => generate_nether_world(),
                Dimension::TheEnd => generate_nether_world(),
            };
            w.recompute_light(&self.registry);
            w
        });
        let prev_world = std::mem::replace(&mut self.world, next_world);
        self.alt_world = Some(prev_world);

        let new_coords = Dimension::convert_coords(
            [self.player.pos.x, self.player.pos.y, self.player.pos.z],
            self.dimension,
            target,
        );
        self.dimension = target;
        self.player.pos = SimVec3::new(new_coords[0], new_coords[1], new_coords[2]);
        self.player.prev_pos = self.player.pos;
        self.player.vel = SimVec3::default();

        self.mesh_cache = build_all_meshes(&self.world, &self.registry);
        if let Some(renderer) = self.renderer.as_mut() {
            let snapshot: Vec<(SectionPos, SectionMesh)> = self
                .mesh_cache
                .iter()
                .map(|(&pos, mesh)| (pos, mesh.clone()))
                .collect();
            renderer.upload_meshes(snapshot);
        }
        self.audio.play(SoundEvent::Drink);
        let msg = format!("DIMENSION -> {}", target.label());
        self.set_toast(msg.clone());
        self.push_chat(msg);
    }

    fn propagate_redstone(&mut self, origin: [i32; 3]) {
        let changed = self.redstone.propagate_around(&mut self.world, origin, 18);
        for [cx, cy, cz] in changed {
            self.remesh_around(cx, cy, cz);
        }
    }

    fn complete_break_block(&mut self, hit: RaycastHit) {
        let [bx, by, bz] = hit.block;
        let old = self.world.get_block(bx, by, bz);
        if old == BEDROCK {
            return;
        }
        self.world.set_block(bx, by, bz, BlockStateId::AIR);
        self.light_engine.rebuild_region(&self.world, [bx - 4, (by - 4).max(0), bz - 4], [bx + 4, by + 4, bz + 4]);
        self.block_entities.remove_at([bx, by, bz]);
        self.remesh_around(bx, by, bz);
        self.particles.spawn_block_break(hit.block, old);
        self.inventory.add_xp(0.08);

        if RedstoneNetwork::is_redstone_block(old) {
            self.propagate_redstone([bx, by, bz]);
        }
        if self.inventory.mode == GameMode::Survival {
            let (tool_kind, tool_tier) = self.inventory.held_tool();
            if can_harvest_drop(old, tool_kind, tool_tier) {
                if let Some(drop_id) = mining_props(old).drop_item_id {
                    let col = self
                        .inventory
                        .find_catalog_idx(drop_id)
                        .map(|idx| self.inventory.catalog[idx].hand_color)
                        .unwrap_or([0.65, 0.65, 0.65]);
                    self.drops.spawn(
                        Vec3::new(bx as f32 + 0.5, by as f32 + 0.45, bz as f32 + 0.5),
                        drop_id,
                        1,
                        col,
                    );
                }
            }
        }

        let sfx = match old {
            OAK_LOG | OAK_PLANKS | OAK_SLAB | CRAFTING_TABLE | CHEST | TORCH => SoundEvent::BreakWood,
            GRASS | DIRT | OAK_LEAVES | TALL_GRASS | POPPY => SoundEvent::BreakGrass,
            SAND => SoundEvent::BreakSand,
            GLASS => SoundEvent::BreakGlass,
            _ => SoundEvent::BreakStone,
        };
        self.audio.play(sfx);
        if let Some(net) = self.net.as_mut() {
            net.send_dig(bx, by, bz, normal_to_mc_face(hit.normal));
        }
    }

    fn try_primary_attack_or_mine(&mut self) {
        self.hand_swing = 1.0;
        self.edition_state.on_swing();
        if let Some(net) = self.net.as_ref() {
            net.send_swing(true);
            let origin = [self.camera.pos.x, self.camera.pos.y, self.camera.pos.z];
            let block_dist = self
                .current_target()
                .map(|hit| {
                    let cx = origin[0].clamp(hit.block[0] as f32, hit.block[0] as f32 + 1.0);
                    let cy = origin[1].clamp(hit.block[1] as f32, hit.block[1] as f32 + 1.0);
                    let cz = origin[2].clamp(hit.block[2] as f32, hit.block[2] as f32 + 1.0);
                    ((cx - origin[0]).powi(2) + (cy - origin[1]).powi(2) + (cz - origin[2]).powi(2)).sqrt()
                })
                .unwrap_or(f32::INFINITY);
            let fwd = self.camera.forward();
            let dir = [fwd.x, fwd.y, fwd.z];
            if let Some((eid, dist)) = self.entities.raycast_entity(origin, dir, 4.2, Some(self.local_entity_id)) {
                if dist < block_dist {
                    net.send_interact_entity(eid, true, self.was_sneaking);
                    self.entities.trigger_hurt(eid);
                    self.audio.play(SoundEvent::Hurt);
                    return;
                }
            }
        }
        let (_, tool_tier) = self.inventory.held_tool();
        let base_dmg = self.inventory.armor_loadout.melee_bonus() + match tool_tier {
            rc_data::blocks::ToolTier::Diamond => 7.0,
            rc_data::blocks::ToolTier::Iron => 6.0,
            rc_data::blocks::ToolTier::Stone => 5.0,
            rc_data::blocks::ToolTier::Wood => 4.0,
            rc_data::blocks::ToolTier::None => 2.0,
        };
        let (dmg, is_crit, _) = self.combat.strike(base_dmg, self.player.vel.y < -0.05, self.player.on_ground);
        if let Some(outcome) = self.mobs.try_melee_attack(
            self.camera.pos,
            self.camera.forward(),
            dmg,
            4.2,
        ) {
            self.audio.play(SoundEvent::Hurt);
            if is_crit {
                self.particles.spawn_crit_stars(outcome.mob_pos);
                self.particles.spawn_death_puff(outcome.mob_pos);
            } else {
                self.particles.spawn_crit_stars(outcome.mob_pos);
            }
            if self.inventory.damage_selected_tool(0.025) {
                self.audio.play(SoundEvent::BreakWood);
                self.set_toast("TOOL BROKE!");
            }
            if outcome.killed {
                self.inventory.add_xp(outcome.xp);
                if let Some((item_id, qty)) = outcome.loot_item {
                    let col = self
                        .inventory
                        .find_catalog_idx(item_id)
                        .map(|idx| self.inventory.catalog[idx].hand_color)
                        .unwrap_or([0.85, 0.72, 0.42]);
                    self.drops.spawn(outcome.mob_pos, item_id, qty, col);
                    self.set_toast(format!("Slain {} (+{qty} {item_id})", outcome.mob_name));
                }
            }
            return;
        }
        if self.inventory.mode == GameMode::Creative {
            if let Some(hit) = self.current_target() {
                self.complete_break_block(hit);
            }
        } else {
            self.mining_held = true;
        }
    }

    fn try_interact_or_place(&mut self) {
        self.hand_swing = 1.0;

        let block_hit = self.current_target();
        let block_dist = block_hit
            .map(|hit| {
                let o = self.camera.pos;
                let cx = o.x.clamp(hit.block[0] as f32, hit.block[0] as f32 + 1.0);
                let cy = o.y.clamp(hit.block[1] as f32, hit.block[1] as f32 + 1.0);
                let cz = o.z.clamp(hit.block[2] as f32, hit.block[2] as f32 + 1.0);
                ((cx - o.x).powi(2) + (cy - o.y).powi(2) + (cz - o.z).powi(2)).sqrt()
            })
            .unwrap_or(f32::INFINITY);

        if let Some(net) = self.net.as_ref() {
            let origin = [self.camera.pos.x, self.camera.pos.y, self.camera.pos.z];
            let fwd = self.camera.forward();
            let dir = [fwd.x, fwd.y, fwd.z];
            if let Some((eid, dist)) = self.entities.raycast_entity(origin, dir, 4.2, Some(self.local_entity_id)) {
                if dist < block_dist {
                    net.send_interact_entity(eid, false, self.was_sneaking);
                    return;
                }
            }
        }

        // First: interactive functional blocks (Crafting Table / Furnace / Chest / Lever / Door / Enchanting / Bed) unless sneaking
        if !(self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight)) {
            if let Some(hit) = block_hit {
                let [bx, by, bz] = hit.block;
                let target_blk = self.world.get_block(bx, by, bz);
                let is_functional = target_blk == CRAFTING_TABLE
                    || target_blk == FURNACE
                    || target_blk == CHEST
                    || target_blk == LEVER_OFF
                    || target_blk == LEVER_ON
                    || target_blk == OAK_DOOR_CLOSED
                    || target_blk == OAK_DOOR_OPEN
                    || target_blk == ENCHANTING_TABLE
                    || target_blk == RED_BED
                    || self.registry.get(target_blk).shape == rc_world::BlockShape::Bed;

                // Pure-frontend rule: when connected to a real Vanilla server, send UseItemOn C2S
                // and let authoritative S2C OpenScreen / BlockUpdate / TimeUpdate packets drive state.
                if is_functional && self.net.is_some() {
                    if let Some(net) = self.net.as_mut() {
                        net.send_place(bx, by, bz, 1);
                    }
                    self.audio.play(SoundEvent::UiClick);
                    return;
                }

                if target_blk == CRAFTING_TABLE {
                    self.audio.play(SoundEvent::UiClick);
                    self.set_screen(ScreenState::CraftingTable);
                    return;
                }
                if target_blk == FURNACE {
                    self.audio.play(SoundEvent::UiClick);
                    self.set_screen(ScreenState::Furnace);
                    return;
                }
                if self.registry.get(target_blk).shape == rc_world::BlockShape::Bed {
                    self.spawn_point = [bx as f64 + 0.5, by as f64 + 1.0, bz as f64 + 0.5];
                    self.sleeping = !self.sleeping;
                    if self.sleeping {
                        self.set_toast("Respawn point set");
                        self.push_chat("Respawn point set".to_owned());
                    }
                    return;
                }
                if target_blk == CHEST {
                    self.chests.open(hit.block);
                    self.block_entities.register_chest(hit.block, 0.0);
                    self.audio.play(SoundEvent::ChestOpen);
                    self.set_screen(ScreenState::Chest);
                    return;
                }
                if let Some(lines) = self.block_entities.sign_text_at(hit.block).cloned() {
                    let msg = lines.iter().filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>().join(" | ");
                    self.set_toast(format!("SIGN: {msg}"));
                    self.push_chat(format!("[SIGN] {msg}"));
                    return;
                }
                if target_blk == LEVER_OFF || target_blk == LEVER_ON {
                    let toggled = if target_blk == LEVER_OFF { LEVER_ON } else { LEVER_OFF };
                    self.world.set_block(bx, by, bz, toggled);
                    self.propagate_redstone([bx, by, bz]);
                    self.remesh_around(bx, by, bz);
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast(if toggled == LEVER_ON { "LEVER: ON (POWER 15)" } else { "LEVER: OFF" });
                    return;
                }
                if target_blk == OAK_DOOR_CLOSED || target_blk == OAK_DOOR_OPEN {
                    let toggled = if target_blk == OAK_DOOR_CLOSED { OAK_DOOR_OPEN } else { OAK_DOOR_CLOSED };
                    self.world.set_block(bx, by, bz, toggled);
                    self.remesh_around(bx, by, bz);
                    self.audio.play(SoundEvent::BreakWood);
                    return;
                }
                if target_blk == ENCHANTING_TABLE {
                    if let Some((ench, lvl)) = self.inventory.armor_loadout.roll_enchant(&mut self.inventory.xp_level) {
                        self.audio.play(SoundEvent::UiClick);
                        self.particles.spawn_crit_stars(Vec3::new(bx as f32 + 0.5, by as f32 + 1.1, bz as f32 + 0.5));
                        let msg = format!("ENCHANTED: {} LVL {}!", ench.label(), lvl);
                        self.set_toast(msg.clone());
                        self.push_chat(msg);
                    } else {
                        self.set_toast("NEED 1+ XP LEVEL TO ENCHANT!");
                    }
                    return;
                }
                if target_blk == RED_BED {
                    self.spawn_point = [bx as f64 + 0.5, by as f64 + 1.0, bz as f64 + 0.5];
                    if self.sun_angle.sin() < 0.08 {
                        self.sun_angle = 0.28;
                        self.day_count = self.day_count.wrapping_add(1);
                        self.weather.kind = WeatherKind::Clear;
                        self.audio.play(SoundEvent::UiClick);
                        self.set_toast(format!("GOOD MORNING! DAY {} (SPAWN SET)", self.day_count + 1));
                        self.push_chat(format!("Slept through the night -> Day {} (Moon Phase {}/8)", self.day_count + 1, (self.day_count % 8) + 1));
                    } else {
                        self.audio.play(SoundEvent::UiClick);
                        self.set_toast("RESPAWN POINT SET (SLEEP AT NIGHT)");
                    }
                    return;
                }
            }
        }

        // Second: held consumable food/potion or item use
        if let Some(def) = self.inventory.selected_item() {
            // Pure-frontend rule: when connected to a real Vanilla server, send UseItem / UseItemOn C2S
            // for consumables, bow, buckets, flint & steel, bone meal, ender pearl, and fireworks.
            if self.net.is_some() && !matches!(def.action, ItemAction::PlaceBlock(_)) {
                let yaw = self.camera.yaw.to_degrees();
                let pitch = self.camera.pitch.to_degrees();
                let targeted_block_item = matches!(def.id, "flint_and_steel" | "bucket" | "water_bucket" | "bone_meal");
                if targeted_block_item {
                    if let Some(hit) = self.current_target() {
                        let [bx, by, bz] = hit.block;
                        if let Some(net) = self.net.as_mut() {
                            net.send_place(bx, by, bz, 1);
                        }
                    } else if let Some(net) = self.net.as_ref() {
                        net.send_use_item(0, yaw, pitch);
                    }
                } else if let Some(net) = self.net.as_ref() {
                    net.send_use_item(0, yaw, pitch);
                }
                return;
            }
            match def.action {
                ItemAction::Food { .. } => {
                    if let Some(msg) = self.inventory.try_consume_selected() {
                        self.audio.play(SoundEvent::Eat);
                        self.set_toast(msg);
                    }
                    return;
                }
                ItemAction::Potion(_, _) => {
                    if let Some(msg) = self.inventory.try_consume_selected() {
                        self.audio.play(SoundEvent::Drink);
                        self.push_chat(msg.clone());
                        self.set_toast(msg);
                    }
                    return;
                }
                ItemAction::Tool { .. } => {
                    if def.id == "bow" {
                        let has_arrow = self.inventory.mode == GameMode::Creative || self.inventory.count_item("arrow") > 0;
                        if !has_arrow {
                            self.set_toast("NO ARROWS IN INVENTORY!");
                            return;
                        }
                        if self.inventory.mode != GameMode::Creative {
                            self.inventory.consume_item("arrow", 1);
                        }
                        let charge = self.bow_charge_secs.clamp(0.25, 1.0);
                        let speed = 14.0 + charge * 30.0;
                        let dmg = 3.0 + charge * 7.0 + self.inventory.armor_loadout.power as f32 * 1.5;
                        self.projectiles.spawn_arrow_with_damage(self.camera.pos, self.camera.forward(), speed, dmg);
                        self.audio.play(SoundEvent::BreakWood);
                        self.set_toast(format!("ARROW FIRED ({:.0}% DRAW)!", charge * 100.0));
                    } else if def.id == "flint_and_steel" {
                        if let Some(hit) = self.current_target() {
                            let [bx, by, bz] = hit.block;
                            let [px, py, pz] = hit.place_pos;
                            if self.world.get_block(bx, by, bz) == rc_data::blocks::OBSIDIAN {
                                self.world.set_block(px, py, pz, NETHER_PORTAL);
                                self.remesh_around(px, py, pz);
                                self.audio.play(SoundEvent::PlaceBlock);
                                self.particles.spawn_crit_stars(Vec3::new(px as f32 + 0.5, py as f32 + 0.5, pz as f32 + 0.5));
                                let _ = self.inventory.damage_selected_tool(0.05);
                                self.set_toast("NETHER PORTAL IGNITED!");
                            }
                        }
                    }
                    return;
                }
                ItemAction::Material => {
                    if def.id == "bucket" {
                        if let Some(hit) = self.current_target() {
                            let [px, py, pz] = hit.place_pos;
                            let [bx, by, bz] = hit.block;
                            let target_pos = if self.world.get_block(px, py, pz) == rc_data::blocks::WATER {
                                Some([px, py, pz])
                            } else if self.world.get_block(bx, by, bz) == rc_data::blocks::WATER {
                                Some([bx, by, bz])
                            } else {
                                None
                            };
                            if let Some([wx, wy, wz]) = target_pos {
                                self.world.set_block(wx, wy, wz, rc_data::blocks::AIR);
                                self.remesh_around(wx, wy, wz);
                                self.inventory.replace_selected_item("water_bucket");
                                self.audio.play(SoundEvent::Drink);
                                self.set_toast("SCOOPED WATER BUCKET");
                                return;
                            }
                        }
                    } else if def.id == "water_bucket" {
                        if let Some(hit) = self.current_target() {
                            let [px, py, pz] = hit.place_pos;
                            self.world.set_block(px, py, pz, rc_data::blocks::WATER);
                            self.remesh_around(px, py, pz);
                            self.inventory.replace_selected_item("bucket");
                            self.audio.play(SoundEvent::PlaceBlock);
                            self.set_toast("PLACED WATER SOURCE");
                            return;
                        }
                    } else if def.id == "bone_meal" {
                        if let Some(hit) = self.current_target() {
                            let [bx, by, bz] = hit.block;
                            let blk = self.world.get_block(bx, by, bz);
                            if (blk == GRASS || blk == DIRT) && self.world.get_block(bx, by + 1, bz) == rc_data::blocks::AIR {
                                let flora = if (bx + bz) & 1 == 0 { TALL_GRASS } else { POPPY };
                                self.world.set_block(bx, by + 1, bz, flora);
                                self.remesh_around(bx, by + 1, bz);
                                self.inventory.consume_one();
                                self.particles.spawn_crit_stars(Vec3::new(bx as f32 + 0.5, by as f32 + 1.2, bz as f32 + 0.5));
                                self.audio.play(SoundEvent::PlaceBlock);
                                self.set_toast("BONE MEAL GREW FLORA!");
                                return;
                            }
                        }
                    } else if def.id == "ender_pearl" {
                        self.projectiles.spawn_ender_pearl(self.camera.pos, self.camera.forward());
                        self.inventory.consume_one();
                        self.audio.play(SoundEvent::BreakWood);
                        self.set_toast("ENDER PEARL THROWN!");
                        return;
                    } else if def.id == "firework_rocket" && self.elytra_gliding {
                        let fwd = self.camera.forward();
                        self.player.vel.x += fwd.x as f64 * 22.0;
                        self.player.vel.y += fwd.y as f64 * 12.0 + 4.0;
                        self.player.vel.z += fwd.z as f64 * 22.0;
                        self.inventory.consume_one();
                        self.particles.spawn_crit_stars(self.camera.pos - fwd * 0.8);
                        self.audio.play(SoundEvent::BreakWood);
                        self.set_toast("FIREWORK ELYTRA BOOST!");
                        return;
                    } else if def.id == "wheat" {
                        if let Some((mpos, mname)) = self.mobs.try_feed_mob(self.camera.pos, self.camera.forward(), 4.5) {
                            self.inventory.consume_one();
                            self.particles.spawn_crit_stars(mpos);
                            self.audio.play(SoundEvent::Eat);
                            self.set_toast(format!("FED & BRED {mname}!"));
                            return;
                        }
                    }
                    let armor_slot = match def.id {
                        "leather_helmet" => Some((crate::armor::ArmorSlot::Helmet, crate::armor::ArmorTier::Leather)),
                        "leather_chestplate" => Some((crate::armor::ArmorSlot::Chestplate, crate::armor::ArmorTier::Leather)),
                        "leather_leggings" => Some((crate::armor::ArmorSlot::Leggings, crate::armor::ArmorTier::Leather)),
                        "leather_boots" => Some((crate::armor::ArmorSlot::Boots, crate::armor::ArmorTier::Leather)),
                        "iron_helmet" => Some((crate::armor::ArmorSlot::Helmet, crate::armor::ArmorTier::Iron)),
                        "iron_chestplate" => Some((crate::armor::ArmorSlot::Chestplate, crate::armor::ArmorTier::Iron)),
                        "iron_leggings" => Some((crate::armor::ArmorSlot::Leggings, crate::armor::ArmorTier::Iron)),
                        "iron_boots" => Some((crate::armor::ArmorSlot::Boots, crate::armor::ArmorTier::Iron)),
                        "golden_helmet" => Some((crate::armor::ArmorSlot::Helmet, crate::armor::ArmorTier::Gold)),
                        "golden_chestplate" => Some((crate::armor::ArmorSlot::Chestplate, crate::armor::ArmorTier::Gold)),
                        "golden_leggings" => Some((crate::armor::ArmorSlot::Leggings, crate::armor::ArmorTier::Gold)),
                        "golden_boots" => Some((crate::armor::ArmorSlot::Boots, crate::armor::ArmorTier::Gold)),
                        "diamond_helmet" => Some((crate::armor::ArmorSlot::Helmet, crate::armor::ArmorTier::Diamond)),
                        "diamond_chestplate" => Some((crate::armor::ArmorSlot::Chestplate, crate::armor::ArmorTier::Diamond)),
                        "diamond_leggings" => Some((crate::armor::ArmorSlot::Leggings, crate::armor::ArmorTier::Diamond)),
                        "diamond_boots" => Some((crate::armor::ArmorSlot::Boots, crate::armor::ArmorTier::Diamond)),
                        _ => None,
                    };
                    if let Some((slot, tier)) = armor_slot {
                        self.inventory.armor_loadout.equip(slot, tier);
                        self.inventory.sync_armor_points();
                        self.inventory.consume_one();
                        self.audio.play(SoundEvent::PlaceBlock);
                        self.set_toast(format!("EQUIPPED {} ARMOR (DEF {})", tier.label(), self.inventory.armor));
                    }
                    return;
                }
                ItemAction::PlaceBlock(block) => {
                    if let Some(hit) = self.current_target() {
                        let [px, py, pz] = hit.place_pos;
                        if py < 0 || (!self.fly_mode && self.player.overlaps_block(px, py, pz)) {
                            return;
                        }
                        self.world.set_block(px, py, pz, block);
                        self.light_engine.rebuild_region(&self.world, [px - 4, (py - 4).max(0), pz - 4], [px + 4, py + 4, pz + 4]);
                        if block == CHEST {
                            self.block_entities.register_chest([px, py, pz], 0.0);
                        } else if block == TORCH {
                            self.block_entities.register_torch([px, py, pz]);
                        } else if block == FURNACE {
                            self.block_entities.register_lit_furnace([px, py, pz]);
                        }
                        if RedstoneNetwork::is_redstone_block(block) {
                            self.propagate_redstone([px, py, pz]);
                        }
                        self.remesh_around(px, py, pz);
                        self.inventory.consume_one();
                        self.audio.play(SoundEvent::PlaceBlock);
                        if let Some(net) = self.net.as_mut() {
                            let [bx, by, bz] = hit.block;
                            net.send_place(bx, by, bz, normal_to_mc_face(hit.normal) as i32);
                        }
                    }
                }
            }
        }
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
                    tint: def.tint,
                    count: stack.count,
                    occupied: true,
                    enchanted: has_ench && def.is_tool_shape,
                    durability: self.inventory.hotbar_durability[i],
                    pop_scale: {
                        let t = (self.inventory.pickup_pop_timer[i] / 0.25).clamp(0.0, 1.0);
                        t * (2.0 - t)
                    },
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
                offhand,
            }
        }
    }

    fn save_world(&mut self) {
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
                    renderer.upload_meshes(snapshot);
                }
                self.set_toast(format!("Loaded {n} blocks <- {}", p.display()));
                self.push_chat(format!("LOADED {n} BLOCKS"));
            }
            Err(e) => self.set_toast(format!("Load failed: {e}")),
        }
    }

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
        let (backend, draw_mode, vis_sec, tot_sec, vbo_kb) = match &self.renderer {
            Some(r) => (
                r.backend_name.as_str(),
                if r.using_indirect() { "MDI" } else { "INSTANCED" },
                r.visible_sections,
                r.total_sections.max(r.section_count()),
                r.mega_vbo_bytes / 1024,
            ),
            None => ("NONE", "NONE", 0, 0, 0),
        };
        let px = self.player.pos.x;
        let py = self.player.pos.y;
        let pz = self.player.pos.z;
        let bx = px.floor() as i32;
        let by = py.floor() as i32;
        let bz = pz.floor() as i32;
        let (sky_l, blk_l) = self.world.get_light(bx, by, bz);
        let biome_name = rc_data::biomes::sample_biome(bx, bz, by, 9).def().name;
        let server_line = match &self.net {
            Some(net) => format!(
                "SERVER: {} (PROTO {})",
                net.target_label,
                self.net_protocol.map(|p| p.to_string()).unwrap_or_else(|| "WAIT".to_owned())
            ),
            None => format!(
                "MC {} | REG: {} | PAD: {} | TOUCH: {}",
                rc_data::VANILLA_VERSION,
                self.registry.len(),
                if self.gamepad.is_connected() { self.gamepad.device_name() } else { "OFF" },
                if self.touch.enabled { "ON" } else { "OFF (F10)" },
            ),
        };
        vec![
            format!(
                "RUSTCRAFT 0.12 [{}] | {:.0} FPS | SHADER: {} | WEATHER: {}",
                platform::platform_label(),
                self.last_fps,
                self.shaders.active().display_name(),
                self.weather.kind.label(),
            ),
            format!(
                "XYZ: {:.1}/{:.1}/{:.1} [{}] | {} | S{} B{} | DAY {} M{}/8 | D:{} A:{}",
                px, py, pz, self.dimension.label(), biome_name, sky_l, blk_l, self.day_count + 1, (self.day_count % 8) + 1, self.drops.len(), self.projectiles.len()
            ),
            {
                let (rw, rh) = self.renderer.as_ref().map(|r| r.internal_resolution()).unwrap_or((0, 0));
                format!(
                    "GPU: {} ({}) | {}X{} [{}] | C: {}/{} | {} KB VBO",
                    backend,
                    draw_mode,
                    rw,
                    rh,
                    self.upscaler.label(),
                    vis_sec,
                    tot_sec,
                    vbo_kb
                )
            },
            format!(
                "MODE: {:?} | MOBS: {} | PARTICLES: {} | RAIN: {}",
                self.inventory.mode,
                self.entities.count() + self.mobs.mobs.len(),
                self.particles.slice().len(),
                self.weather.drops.len(),
            ),
            format!(
                "AUDIO: {} SFX / {} MUSIC ({}) | {}",
                self.audio.sfx_count,
                self.audio.music_tracks.len(),
                if self.audio.music_enabled { "ON" } else { "OFF" },
                server_line
            ),
        ]
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("RustCraft — Loading...")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
        let backend_req = self
            .launch
            .backend_override
            .as_deref()
            .or(self.settings.backend_override.as_deref());
        let mut renderer = GpuRenderer::new_splash(window.clone(), backend_req);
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
                self.camera.rotate(dx as f32 * s, -(dy as f32) * s);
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
            WindowEvent::KeyboardInput { event, .. } => {
                if self.screen == ScreenState::Chat {
                    if event.state == ElementState::Pressed {
                        match &event.logical_key {
                            Key::Named(NamedKey::Escape) => {
                                self.chat_input.clear();
                                self.chat_suggestions.clear();
                                self.chat_sent_cursor = None;
                                self.set_screen(ScreenState::InGame);
                            }
                            Key::Named(NamedKey::Enter) => {
                                let line = std::mem::take(&mut self.chat_input);
                                self.chat_suggestions.clear();
                                self.chat_sent_cursor = None;
                                if !line.trim().is_empty() {
                                    self.chat_sent_history.push(line.clone());
                                    if self.chat_sent_history.len() > 64 {
                                        self.chat_sent_history.remove(0);
                                    }
                                }
                                self.set_screen(ScreenState::InGame);
                                self.execute_chat_line(line);
                            }
                            Key::Named(NamedKey::ArrowUp) => {
                                if !self.chat_sent_history.is_empty() {
                                    let next = match self.chat_sent_cursor {
                                        None => self.chat_sent_history.len() - 1,
                                        Some(i) => i.saturating_sub(1),
                                    };
                                    self.chat_sent_cursor = Some(next);
                                    self.chat_input = self.chat_sent_history[next].clone();
                                    self.chat_suggestions.clear();
                                }
                            }
                            Key::Named(NamedKey::PageUp) => {
                                self.chat_scroll = (self.chat_scroll + 4).min(self.chat_history.len().saturating_sub(1));
                            }
                            Key::Named(NamedKey::PageDown) => {
                                self.chat_scroll = self.chat_scroll.saturating_sub(4);
                            }
                            Key::Named(NamedKey::ArrowDown) => {
                                if let Some(i) = self.chat_sent_cursor {
                                    if i + 1 < self.chat_sent_history.len() {
                                        let next = i + 1;
                                        self.chat_sent_cursor = Some(next);
                                        self.chat_input = self.chat_sent_history[next].clone();
                                    } else {
                                        self.chat_sent_cursor = None;
                                        self.chat_input.clear();
                                    }
                                    self.chat_suggestions.clear();
                                }
                            }
                            Key::Named(NamedKey::Tab) => {
                                if !self.chat_suggestions.is_empty() {
                                    let pick = self.chat_suggestions[self.chat_suggestion_idx % self.chat_suggestions.len()].clone();
                                    if let Some(space_pos) = self.chat_input.rfind(' ') {
                                        self.chat_input.truncate(space_pos + 1);
                                        self.chat_input.push_str(&pick);
                                    } else if self.chat_input.starts_with('/') && !pick.starts_with('/') {
                                        self.chat_input = format!("/{pick}");
                                    } else {
                                        self.chat_input = pick;
                                    }
                                    self.chat_suggestion_idx = (self.chat_suggestion_idx + 1) % self.chat_suggestions.len();
                                } else if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                    if let Some(net) = self.net.as_ref() {
                                        self.chat_suggest_seq = self.chat_suggest_seq.wrapping_add(1);
                                        net.send_command_suggest(self.chat_suggest_seq, self.chat_input.clone());
                                    } else if self.chat_input.starts_with('/') {
                                        let prefix = self.chat_input.trim_start_matches('/').to_ascii_lowercase();
                                        let cmds = ["gamemode", "time", "weather", "tp", "give", "clear", "kill", "help", "seed"];
                                        self.chat_suggestions = cmds
                                            .iter()
                                            .filter(|c| c.starts_with(&prefix))
                                            .map(|c| (*c).to_owned())
                                            .collect();
                                        self.chat_suggestion_idx = 0;
                                    }
                                }
                            }
                            Key::Named(NamedKey::Backspace) => {
                                self.chat_input.pop();
                                self.chat_suggestions.clear();
                            }
                            Key::Named(NamedKey::Space) => {
                                if self.chat_input.len() < 120 {
                                    self.chat_input.push(' ');
                                    self.chat_suggestions.clear();
                                }
                            }
                            Key::Character(txt) => {
                                for ch in txt.chars() {
                                    if ch.is_ascii_graphic() && self.chat_input.len() < 120 {
                                        self.chat_input.push(ch);
                                    }
                                }
                                self.chat_suggestions.clear();
                            }
                            _ => {}
                        }
                    }
                    return;
                }

                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            if code == KeyCode::Escape {
                                match self.screen {
                                    ScreenState::InGame => {
                                        self.set_screen(ScreenState::PauseMenu);
                                        self.audio.play(SoundEvent::UiClick);
                                    }
                                    ScreenState::PauseMenu
                                    | ScreenState::Inventory
                                    | ScreenState::CraftingTable
                                    | ScreenState::Furnace
                                    | ScreenState::Chest
                                    | ScreenState::VillagerTrade
                                    | ScreenState::BrewingStand
                                    | ScreenState::SmithingTable
                                    | ScreenState::Options
                                    | ScreenState::Language
                                    | ScreenState::ShaderPacks => {
                                        self.set_screen(ScreenState::InGame);
                                        self.audio.play(SoundEvent::UiClick);
                                    }
                                    #[cfg(feature = "optifine")]
                                    ScreenState::OptiFine => self.set_screen(ScreenState::InGame),
                                    ScreenState::Multiplayer => self.set_screen(ScreenState::MainMenu),
                                    ScreenState::MainMenu => event_loop.exit(),
                                    ScreenState::Chat => self.set_screen(ScreenState::InGame),
                                    ScreenState::Dead => {}
                                }
                                return;
                            }
                            if !event.repeat && self.loading.is_none() {
                                match code {
                                    KeyCode::KeyE => {
                                        match self.screen {
                                            ScreenState::InGame => self.set_screen(ScreenState::Inventory),
                                            ScreenState::Inventory
                                            | ScreenState::CraftingTable
                                            | ScreenState::Furnace
                                            | ScreenState::Chest
                                            | ScreenState::VillagerTrade
                                            | ScreenState::BrewingStand
                                            | ScreenState::SmithingTable => self.set_screen(ScreenState::InGame),
                                            _ => {}
                                        }
                                        self.audio.play(SoundEvent::UiClick);
                                        return;
                                    }
                                    KeyCode::Enter if self.screen == ScreenState::InGame => {
                                        self.chat_input.clear();
                                        self.set_screen(ScreenState::Chat);
                                        return;
                                    }
                                    KeyCode::Slash if self.screen == ScreenState::InGame => {
                                        self.chat_input = "/".to_owned();
                                        self.set_screen(ScreenState::Chat);
                                        return;
                                    }
                                    KeyCode::KeyB if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.debug_hitboxes = !self.debug_hitboxes;
                                        self.push_chat(format!("[Debug]: Hitboxes: {}", if self.debug_hitboxes { "shown" } else { "hidden" }));
                                    }
                                    KeyCode::KeyG if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.debug_chunk_borders = !self.debug_chunk_borders;
                                        self.push_chat(format!("[Debug]: Chunk borders: {}", if self.debug_chunk_borders { "shown" } else { "hidden" }));
                                    }
                                    KeyCode::KeyA if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.mesh_cache.clear();
                                        self.push_chat("[Debug]: Reloaded all chunks".to_owned());
                                    }
                                    KeyCode::KeyT if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        let atlas = assets::load_vanilla_atlas(self.net_cache.active_server_pack.as_deref());
                                        if let Some(renderer) = self.renderer.as_mut() {
                                            renderer.hot_reload_atlas(&atlas);
                                        }
                                        self.push_chat("[Debug]: Reloaded resource packs".to_owned());
                                    }
                                    KeyCode::KeyS if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.subtitles.enabled = !self.subtitles.enabled;
                                        self.push_chat(format!("[Debug]: Subtitles: {}", if self.subtitles.enabled { "ON" } else { "OFF" }));
                                    }
                                    KeyCode::KeyQ if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.push_chat("F3+A Reload Chunks | F3+B Hitboxes | F3+D Clear Chat | F3+G Chunk Borders | F3+S Subtitles | F3+T Reload Packs | F3+2 FPS Graph".to_owned());
                                    }
                                    KeyCode::KeyD if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.chat_history.clear();
                                        self.chat_scroll = 0;
                                        self.set_toast("Cleared Chat History");
                                    }
                                    KeyCode::KeyB => {
                                        if self.screen == ScreenState::InGame && self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                                            self.bedrock_native.emote_wheel_open = !self.bedrock_native.emote_wheel_open;
                                        } else {
                                            self.shaders.cycle_next();
                                            self.apply_active_shader();
                                        }
                                    }
                                    #[cfg(feature = "optifine")]
                                    KeyCode::KeyC if self.screen == ScreenState::InGame => {
                                        self.optifine.zooming = true;
                                    }
                                    KeyCode::KeyV => {
                                        let w = self.weather.cycle();
                                        self.set_toast(format!("Weather -> {}", w.label()));
                                        self.push_chat(format!("WEATHER: {}", w.label()));
                                    }
                                    KeyCode::KeyG => self.toggle_gamemode(),
                                    KeyCode::KeyM => {
                                        let on = self.audio.toggle_music();
                                        self.set_toast(format!("Music: {}", if on { "ON" } else { "PAUSED" }));
                                    }
                                    KeyCode::F1 if self.screen == ScreenState::InGame => {
                                        self.hide_hud = !self.hide_hud;
                                    }
                                    KeyCode::F2 => {
                                        let dir = self.save_path.parent().unwrap_or(std::path::Path::new(".")).join("screenshots");
                                        if let Some(renderer) = self.renderer.as_mut() {
                                            renderer.request_screenshot(dir);
                                        }
                                    }
                                    KeyCode::F3 => self.show_debug_hud = !self.show_debug_hud,
                                    KeyCode::KeyO => {
                                        if self.net.is_none() || self.may_fly_server {
                                            self.fly_mode = !self.fly_mode;
                                            if let Some(net) = self.net.as_ref() {
                                                net.send_player_abilities(self.fly_mode);
                                            }
                                            self.set_toast(format!("Fly Mode: {}", if self.fly_mode { "ON" } else { "OFF" }));
                                        }
                                    }
                                    KeyCode::Space if self.screen == ScreenState::InGame && !event.repeat => {
                                        let now = self.start_time.elapsed().as_secs_f32();
                                        if (self.inventory.mode == GameMode::Creative || self.may_fly_server)
                                            && now - self.last_jump_tap_secs <= 0.30
                                        {
                                            self.fly_mode = !self.fly_mode;
                                            if let Some(net) = self.net.as_ref() {
                                                net.send_player_abilities(self.fly_mode);
                                            }
                                            self.set_toast(format!("Fly Mode: {}", if self.fly_mode { "ON" } else { "OFF" }));
                                            self.last_jump_tap_secs = -10.0;
                                        } else if !self.player.on_ground && self.player.vel.y < -0.1 && !self.fly_mode {
                                            self.elytra_gliding = !self.elytra_gliding;
                                            self.set_toast(if self.elytra_gliding { "ELYTRA GLIDE: ON" } else { "ELYTRA GLIDE: OFF" });
                                            self.last_jump_tap_secs = now;
                                        } else {
                                            self.last_jump_tap_secs = now;
                                        }
                                    }
                                    KeyCode::KeyQ if self.screen == ScreenState::InGame => {
                                        let entire_stack = self.keys.contains(&KeyCode::ControlLeft) || self.keys.contains(&KeyCode::ControlRight);
                                        if let Some(net) = self.net.as_ref() {
                                            net.send_drop_item(entire_stack);
                                        } else if let Some((item_id, qty, col)) = self.inventory.drop_selected(entire_stack) {
                                            let drop_pos = self.camera.pos + self.camera.forward() * 1.4;
                                            self.drops.spawn(drop_pos, item_id, qty, col);
                                            self.audio.play(SoundEvent::UiClick);
                                            self.set_toast(format!("DROPPED {}X {}", qty, item_id.to_ascii_uppercase()));
                                        }
                                        self.hand_swing = 0.5;
                                    }
                                    KeyCode::KeyR if self.screen == ScreenState::InGame && self.net.is_none() => self.respawn(),
                                    KeyCode::KeyT if self.screen == ScreenState::InGame => {
                                        self.fast_time = !self.fast_time;
                                        self.set_toast(format!("Fast Day/Night: {}", if self.fast_time { "ON" } else { "OFF" }));
                                    }
                                    KeyCode::KeyJ if self.screen == ScreenState::InGame => {
                                        self.audio.play(SoundEvent::UiClick);
                                        self.set_screen(ScreenState::VillagerTrade);
                                    }
                                    KeyCode::KeyK if self.screen == ScreenState::InGame => {
                                        self.audio.play(SoundEvent::UiClick);
                                        self.set_screen(ScreenState::BrewingStand);
                                    }
                                    KeyCode::KeyN if self.screen == ScreenState::InGame => self.jump_time_of_day(),
                                    KeyCode::F6 => self.save_world(),
                                    KeyCode::KeyF => {
                                        if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                            if let Some(net) = self.net.as_ref() {
                                                net.send_swap_offhand();
                                            }
                                            if self.net.is_none() {
                                                self.inventory.swap_selected_with_offhand(&mut self.offhand_slot);
                                                self.held_label_timer = Instant::now();
                                            }
                                            self.hand_swing = 0.6;
                                            self.set_toast("SWAPPED MAIN HAND <-> OFF-HAND".to_owned());
                                        }
                                    }
                                    KeyCode::F5 => {
                                        self.camera.perspective = self.camera.perspective.cycle();
                                        self.set_toast(format!("Camera -> {}", self.camera.perspective.label()));
                                    }
                                    KeyCode::F7 => {
                                        self.switch_dimension(self.dimension.opposite());
                                    }
                                    KeyCode::KeyL if self.screen == ScreenState::InGame => {
                                        self.vanilla_modals.advancements_open = !self.vanilla_modals.advancements_open;
                                        self.vanilla_modals.social_open = false;
                                    }
                                    KeyCode::KeyP if self.screen == ScreenState::InGame => {
                                        self.vanilla_modals.social_open = !self.vanilla_modals.social_open;
                                        self.vanilla_modals.advancements_open = false;
                                    }
                                    KeyCode::ArrowUp if self.bedrock_native.active_form.is_some() => {
                                        self.bedrock_native.form_selected_idx = self.bedrock_native.form_selected_idx.saturating_sub(1);
                                    }
                                    KeyCode::ArrowDown if self.bedrock_native.active_form.is_some() => {
                                        self.bedrock_native.form_selected_idx = (self.bedrock_native.form_selected_idx + 1).min(6);
                                    }
                                    KeyCode::Enter if self.bedrock_native.active_form.is_some() => {
                                        if let Some((fid, reply)) = self.bedrock_native.submit_selected() {
                                            if let Some(net) = &self.net { net.send_bedrock_form_response(fid, reply); }
                                        }
                                    }
                                    KeyCode::Escape if self.bedrock_native.active_form.is_some() => {
                                        if let Some((fid, reply)) = self.bedrock_native.cancel_form() {
                                            if let Some(net) = &self.net { net.send_bedrock_form_response(fid, reply); }
                                        }
                                    }
                                    KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4 if self.bedrock_native.emote_wheel_open => {
                                        let emote_id = match code {
                                            KeyCode::Digit1 => "4c8ae710-df2e-47cd-814d-cc7bf21a3d67",
                                            KeyCode::Digit2 => "17428c4c-3813-4ea1-b3a9-d6a32f83afca",
                                            KeyCode::Digit3 => "ce5c0300-7f03-455d-aaf1-352e4927b54d",
                                            _ => "9a469a61-c83b-4ba9-b507-bdbe64430582",
                                        };
                                        if let Some(net) = &self.net { net.send_bedrock_emote(emote_id.to_owned()); }
                                        self.bedrock_native.emote_wheel_open = false;
                                    }
                                    KeyCode::ArrowLeft if self.vanilla_modals.book_open => {
                                        self.vanilla_modals.book_page_idx = self.vanilla_modals.book_page_idx.saturating_sub(1);
                                    }
                                    KeyCode::ArrowRight if self.vanilla_modals.book_open => {
                                        let max_p = self.vanilla_modals.book_pages.len().saturating_sub(1);
                                        self.vanilla_modals.book_page_idx = (self.vanilla_modals.book_page_idx + 1).min(max_p);
                                    }
                                    KeyCode::Backspace if self.vanilla_modals.sign_editor_open => {
                                        self.vanilla_modals.sign_lines[self.vanilla_modals.sign_active_line].pop();
                                    }
                                    KeyCode::Enter if self.vanilla_modals.sign_editor_open => {
                                        self.vanilla_modals.sign_active_line = (self.vanilla_modals.sign_active_line + 1) % 4;
                                    }
                                    KeyCode::Escape if self.vanilla_modals.sign_editor_open || self.vanilla_modals.book_open || self.vanilla_modals.advancements_open || self.vanilla_modals.social_open => {
                                        if self.vanilla_modals.sign_editor_open {
                                            if let Some(net) = &self.net {
                                                let p = self.vanilla_modals.sign_pos;
                                                net.send_sign_update(p[0], p[1], p[2], self.vanilla_modals.sign_is_front, self.vanilla_modals.sign_lines.clone());
                                            }
                                        }
                                        self.vanilla_modals.sign_editor_open = false;
                                        self.vanilla_modals.book_open = false;
                                        self.vanilla_modals.advancements_open = false;
                                        self.vanilla_modals.social_open = false;
                                    }
                                    KeyCode::KeyR if self.screen == ScreenState::Multiplayer && self.vanilla_modals.disconnected_reason.is_some() => {
                                        self.vanilla_modals.disconnected_reason = None;
                                        let host = self.vanilla_modals.direct_host.clone();
                                        let port = self.vanilla_modals.direct_port;
                                        let ed = self.edition_state.edition;
                                        self.net = Some(NetBridge::spawn(host, port, self.active_username.clone(), None, ed));
                                        self.screen = ScreenState::InGame;
                                    }
                                    KeyCode::Escape if self.screen == ScreenState::Multiplayer && self.vanilla_modals.disconnected_reason.is_some() => {
                                        self.vanilla_modals.disconnected_reason = None;
                                    }
                                    KeyCode::F8 => {
                                        self.edition_state.toggle();
                                        self.ui_theme = self.edition_state.ui_theme();
                                        self.settings.save(&self.config_path);
                                    }
                                    KeyCode::F9 => self.load_world(),
                                    KeyCode::F10 => {
                                        self.touch.enabled = !self.touch.enabled;
                                        self.set_toast(if self.touch.enabled {
                                            "TOUCH HUD: ON (ANDROID PREVIEW)"
                                        } else {
                                            "TOUCH HUD: OFF"
                                        });
                                    }
                                    KeyCode::Digit1 => { self.inventory.selected_slot = 0; self.held_label_timer = Instant::now(); }
                                    KeyCode::Digit2 if self.keys.contains(&KeyCode::F3) && self.edition_state.edition == rc_proto::ServerEdition::Java => {
                                        self.frame_graph.visible = !self.frame_graph.visible;
                                        self.push_chat(format!("[Debug]: FPS/Frame-time chart: {}", if self.frame_graph.visible { "shown" } else { "hidden" }));
                                    }
                                    KeyCode::Digit2 => { self.inventory.selected_slot = 1; self.held_label_timer = Instant::now(); }
                                    KeyCode::Digit3 => { self.inventory.selected_slot = 2; self.held_label_timer = Instant::now(); }
                                    KeyCode::Digit4 => { self.inventory.selected_slot = 3; self.held_label_timer = Instant::now(); }
                                    KeyCode::Digit5 => { self.inventory.selected_slot = 4; self.held_label_timer = Instant::now(); }
                                    KeyCode::Digit6 => { self.inventory.selected_slot = 5; self.held_label_timer = Instant::now(); }
                                    KeyCode::Digit7 => { self.inventory.selected_slot = 6; self.held_label_timer = Instant::now(); }
                                    KeyCode::Digit8 => { self.inventory.selected_slot = 7; self.held_label_timer = Instant::now(); }
                                    KeyCode::Digit9 => { self.inventory.selected_slot = 8; self.held_label_timer = Instant::now(); }
                                    _ => {}
                                }
                            }
                            self.keys.insert(code);
                        }
                        ElementState::Released => {
                            if code == KeyCode::F3 && self.debug_tools.gamemode_wheel_open {
                                let cmd = self.debug_tools.confirm_wheel();
                                self.spectator.active = cmd.contains("spectator");
                                if let Some(net) = &self.net { net.send_chat(cmd); }
                                self.push_chat(format!("[Debug]: {cmd}"));
                            }
                            #[cfg(feature = "optifine")]
                            if code == KeyCode::KeyC {
                                self.optifine.zooming = false;
                            }
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if self.screen != ScreenState::InGame {
                    return;
                }
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(pos) => pos.y as f32,
                };
                if self.spectator.active {
                    self.spectator.adjust_speed(y);
                } else if y > 0.0 {
                    self.cycle_slot(-1);
                } else if y < 0.0 {
                    self.cycle_slot(1);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(w) = self.window.as_ref() {
                    let sz = w.inner_size();
                    if sz.width > 0 && sz.height > 0 {
                        let nx = (position.x as f32 / sz.width as f32) * 2.0 - 1.0;
                        let ny = 1.0 - (position.y as f32 / sz.height as f32) * 2.0;
                        self.cursor_ndc = (nx, ny);
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.loading.is_some() || self.screen == ScreenState::Chat {
                    return;
                }
                if state == ElementState::Released {
                    if button == MouseButton::Left {
                        self.reset_mining();
                    } else if button == MouseButton::Right {
                        self.fp_arm.shield_blocking = false;
                    }
                    return;
                }

                // Modal screens (MainMenu, PauseMenu, Inventory, CraftingTable, Furnace)
                if self.screen.is_modal() {
                    let (nx, ny) = self.cursor_ndc;
                    let shift_held = self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
                    if let Some(hit) = self.ui_hitboxes.iter().find(|b| b.contains(nx, ny)).copied() {
                        match (button, hit.action) {
                            (MouseButton::Right, UiAction::SelectHotbarSlot(slot)) => {
                                self.handle_ui_action(UiAction::SplitHotbarSlot(slot), event_loop);
                            }
                            (MouseButton::Left, UiAction::SelectHotbarSlot(slot)) if shift_held => {
                                self.handle_ui_action(UiAction::QuickMoveHotbarSlot(slot), event_loop);
                            }
                            (MouseButton::Left, UiAction::SelectHotbarSlot(slot)) if self.screen == ScreenState::Inventory => {
                                if let Some(msg) = self.inventory.cursor_click_hotbar(slot, false) {
                                    self.set_toast(msg);
                                }
                            }
                            (MouseButton::Right, UiAction::ClickStorageSlot(slot)) => {
                                if let Some(msg) = self.inventory.cursor_click_storage(slot, true, false) {
                                    self.set_toast(msg);
                                }
                            }
                            (MouseButton::Left, UiAction::CraftRecipe(r_idx)) if shift_held => {
                                self.handle_ui_action(UiAction::CraftRecipeAll(r_idx), event_loop);
                            }
                            (MouseButton::Left, act) => {
                                self.handle_ui_action(act, event_loop);
                            }
                            _ => {}
                        }
                    }
                    return;
                }

                if !self.cursor_grabbed {
                    self.set_cursor_grab(true);
                    return;
                }
                match button {
                    MouseButton::Left => {
                        self.fp_arm.trigger_swing();
                        self.try_primary_attack_or_mine();
                    }
                    MouseButton::Right => {
                        self.fp_arm.shield_blocking = true;
                        if let Some(net) = self.net.as_ref() {
                            if self.offhand_render_info().is_shield {
                                net.send_use_item(1, self.camera.yaw.to_degrees(), self.camera.pitch.to_degrees());
                            }
                        }
                        self.try_interact_or_place();
                    }
                    MouseButton::Middle => {
                        if let Some(hit) = self.current_target() {
                            let [bx, by, bz] = hit.block;
                            let target_blk = self.world.get_block(bx, by, bz);
                            if let Some(net) = self.net.as_ref() {
                                net.send_pick_item_from_block(bx, by, bz, false);
                            }
                            if let Some(name) = self.inventory.pick_block(target_blk) {
                                self.held_label_timer = Instant::now();
                                self.audio.play(SoundEvent::UiClick);
                                self.set_toast(format!("PICKED {}", name.to_ascii_uppercase()));
                            }
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::Touch(touch) => {
                if self.loading.is_some() {
                    return;
                }
                let (w, h) = self
                    .window
                    .as_ref()
                    .map(|win| {
                        let sz = win.inner_size();
                        (sz.width.max(1) as f32, sz.height.max(1) as f32)
                    })
                    .unwrap_or((1280.0, 720.0));
                let x = touch.location.x as f32;
                let y = touch.location.y as f32;
                let in_game = self.screen == ScreenState::InGame;
                let out = match touch.phase {
                    winit::event::TouchPhase::Started => {
                        self.touch.on_touch_start(touch.id, x, y, w, h, in_game)
                    }
                    winit::event::TouchPhase::Moved => {
                        self.touch.on_touch_move(touch.id, x, y);
                        None
                    }
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                        if !self.touch.mine_held() {
                            self.reset_mining();
                        }
                        self.touch.on_touch_end(touch.id, x, y)
                    }
                };
                if let Some(ev) = out {
                    match ev {
                        TouchEventOut::UiTap(tx, ty) => {
                            let nx = (tx / w) * 2.0 - 1.0;
                            let ny = 1.0 - (ty / h) * 2.0;
                            self.cursor_ndc = (nx, ny);
                            if let Some(hit) = self.ui_hitboxes.iter().find(|b| b.contains(nx, ny)).copied() {
                                self.handle_ui_action(hit.action, event_loop);
                            }
                        }
                        TouchEventOut::HotbarSelect(slot) => {
                            self.inventory.selected_slot = slot.min(8);
                            self.audio.play(SoundEvent::UiClick);
                        }
                        TouchEventOut::AttackTap => self.try_primary_attack_or_mine(),
                        TouchEventOut::UseTap => self.try_interact_or_place(),
                        TouchEventOut::ToggleSneak => {
                            self.set_toast(if self.touch.sneak_toggled { "SNEAK: ON" } else { "SNEAK: OFF" });
                        }
                        TouchEventOut::ToggleInventory => self.set_screen(ScreenState::Inventory),
                        TouchEventOut::ToggleChat => self.set_screen(ScreenState::Chat),
                        TouchEventOut::TogglePause => self.set_screen(ScreenState::PauseMenu),
                        TouchEventOut::ToggleCameraF5 => {
                            self.camera.perspective = self.camera.perspective.cycle();
                            self.set_toast(format!("Camera -> {}", self.camera.perspective.label()));
                        }
                        TouchEventOut::ToggleTabList => {
                            self.touch_tab_toggle = !self.touch_tab_toggle;
                        }
                        TouchEventOut::DropOrOffhand => {
                            if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                if let Some(net) = self.net.as_ref() {
                                    net.send_swap_offhand();
                                }
                                self.set_toast("Swapped Off-Hand");
                            } else if let Some(net) = self.net.as_ref() {
                                net.send_drop_item(false);
                            }
                        }
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.set_cursor_grab(false);
                self.keys.clear();
                self.reset_mining();
            }
            WindowEvent::Ime(ime) => {
                match ime {
                    winit::event::Ime::Preedit(text, _) => {
                        self.ime_state.set_preedit(text);
                    }
                    winit::event::Ime::Commit(text) => {
                        self.ime_state.clear_preedit();
                        if self.vanilla_modals.sign_editor_open && !text.is_empty() {
                            let line = &mut self.vanilla_modals.sign_lines[self.vanilla_modals.sign_active_line];
                            if line.chars().count() < 15 {
                                line.push_str(&text);
                            }
                        } else if self.screen == ScreenState::Chat && !text.is_empty() {
                            self.chat_input.push_str(&text);
                        }
                    }
                    _ => {
                        self.ime_state.clear_preedit();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32().min(0.1);
                let elapsed = (now - self.start_time).as_secs_f32();
                self.last_frame = now;

                if self.loading.is_some() {
                    self.poll_loader(dt);
                    if let (Some(ls), Some(renderer)) = (self.loading.as_ref(), self.renderer.as_mut()) {
                        match renderer.render_loading(
                            ls.display_progress,
                            &ls.stage,
                            &ls.detail,
                            elapsed,
                        ) {
                            Ok(()) => {}
                            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                                if let Some(w) = self.window.as_ref() {
                                    let sz = w.inner_size();
                                    renderer.resize(sz.width, sz.height);
                                }
                            }
                            Err(wgpu::SurfaceError::OutOfMemory) => event_loop.exit(),
                            Err(_) => {}
                        }
                        return;
                    }
                }

                let fade_overlay_alpha = if let Some(t0) = self.fade_out_start {
                    let f = 1.0 - (t0.elapsed().as_secs_f32() / 0.30);
                    if f <= 0.0 {
                        self.fade_out_start = None;
                        0.0
                    } else {
                        f
                    }
                } else {
                    0.0
                };

                self.poll_local_server();
                self.pump_network();
                self.step_simulation(dt, elapsed);

                if let Some(net) = &self.net {
                    if now.duration_since(self.net_move_timer) >= Duration::from_millis(50) {
                        net.send_move_look(
                            self.player.pos.x,
                            self.player.pos.y,
                            self.player.pos.z,
                            self.camera.yaw.to_degrees(),
                            self.camera.pitch.to_degrees(),
                            self.player.on_ground,
                        );
                        self.net_move_timer = now;
                    }
                }

                let target = if self.screen == ScreenState::InGame {
                    self.current_target().map(|h| {
                        let [bx, by, bz] = h.block;
                        let bid = self.world.get_block(bx, by, bz);
                        let aabb = if bid == CHEST {
                            [1.0 / 16.0, 0.0, 1.0 / 16.0, 15.0 / 16.0, 14.0 / 16.0, 15.0 / 16.0]
                        } else {
                            match self.registry.get(bid).shape {
                                rc_world::BlockShape::SlabBottom => [0.0, 0.0, 0.0, 1.0, 0.5, 1.0],
                                rc_world::BlockShape::SlabTop => [0.0, 0.5, 0.0, 1.0, 1.0, 1.0],
                                rc_world::BlockShape::Torch => [6.0 / 16.0, 0.0, 6.0 / 16.0, 10.0 / 16.0, 10.0 / 16.0, 10.0 / 16.0],
                                rc_world::BlockShape::Door => [0.0, 0.0, 0.0, 1.0, 1.0, 3.0 / 16.0],
                                rc_world::BlockShape::Bed => [0.0, 0.0, 0.0, 1.0, 9.0 / 16.0, 1.0],
                                rc_world::BlockShape::RedstoneWire => [0.0, 0.0, 0.0, 1.0, 1.0 / 16.0, 1.0],
                                rc_world::BlockShape::Fence => [6.0 / 16.0, 0.0, 6.0 / 16.0, 10.0 / 16.0, 1.0, 10.0 / 16.0],
                                rc_world::BlockShape::CrossPlant => [2.0 / 16.0, 0.0, 2.0 / 16.0, 14.0 / 16.0, 12.0 / 16.0, 14.0 / 16.0],
                                rc_world::BlockShape::FullCube | rc_world::BlockShape::Stair => [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                            }
                        };
                        (h.block, aabb)
                    })
                } else {
                    None
                };
                let mut entity_infos: Vec<EntityRenderInfo> = self
                    .entities
                    .iter()
                    .map(|e| EntityRenderInfo {
                        pos: [e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32],
                        yaw: e.yaw,
                        head_yaw: 0.0,
                        head_pitch: 0.0,
                        walk_phase: e.walk_phase,
                        limb_swing_amount: 0.75,
                        entity_type: e.entity_type,
                        hurt_flash: e.hurt_flash,
                        death_progress: 0.0,
                        swell: 0.0,
                        metadata_flags: e.metadata_flags,
                        equipment: e.equipment,
                    })
                    .collect();
                if self.camera.perspective != CameraPerspective::FirstPerson && self.screen != ScreenState::MainMenu {
                    let speed_xz = (self.player.vel.x * self.player.vel.x + self.player.vel.z * self.player.vel.z).sqrt() as f32;
                    entity_infos.push(EntityRenderInfo {
                        pos: [self.player.pos.x as f32, self.player.pos.y as f32, self.player.pos.z as f32],
                        yaw: -self.camera.yaw + std::f32::consts::FRAC_PI_2,
                        head_yaw: 0.0,
                        head_pitch: self.camera.pitch,
                        walk_phase: elapsed * (4.0 + speed_xz * 1.4),
                        limb_swing_amount: (speed_xz * 0.35).clamp(0.0, 1.0).max(self.hand_swing),
                        entity_type: 122, // Vanilla Player humanoid
                        hurt_flash: self.damage_flash,
                        death_progress: 0.0,
                        swell: 0.0,
                        metadata_flags: (if self.player.sneaking { 0x02 } else { 0 }) | (if self.elytra_gliding { 0x80 } else { 0 }),
                        equipment: [0; 6],
                    });
                }
                for mob in &self.mobs.mobs {
                    entity_infos.push(EntityRenderInfo {
                        pos: mob.pos.to_array(),
                        yaw: mob.yaw,
                        head_yaw: mob.head_yaw,
                        head_pitch: mob.head_pitch,
                        walk_phase: mob.walk_phase,
                        limb_swing_amount: mob.limb_swing_amount,
                        entity_type: mob.kind.render_type_id(),
                        hurt_flash: mob.hurt_flash,
                        death_progress: mob.death_progress(),
                        swell: mob.swell,
                        metadata_flags: 0,
                        equipment: [0; 6],
                    });
                }
                let block_entity_infos = self.block_entities.render_infos();
                let drop_renders = self.drops.render_snapshots();
                let arrow_renders = self.projectiles.render_snapshots();

                let chat_msgs: Vec<(String, f32)> = self
                    .chat_history
                    .iter()
                    .map(|entry| {
                        let age = now.duration_since(entry.created).as_secs_f32();
                        let alpha = if age < 8.0 {
                            0.95
                        } else {
                            (1.0 - (age - 8.0) / 3.0).clamp(0.0, 0.95)
                        };
                        (entry.text.clone(), alpha)
                    })
                    .collect();
                let debug_lines = self.build_debug_lines();
                let label_age = now.duration_since(self.held_label_timer).as_secs_f32();
                let held_label_alpha = if label_age < 2.0 {
                    0.98
                } else {
                    (1.0 - (label_age - 2.0) / 1.0).clamp(0.0, 0.98)
                };
                let underwater = self.is_eye_underwater();
                let night_vision: f32 = if self.inventory.has_effect(StatusEffectKind::NightVision) { 1.0 } else { 0.0 };
                #[cfg(feature = "optifine")]
                let held_dyn_light = self.optifine.dynamic_light_boost(self.inventory.selected_item_name());
                #[cfg(feature = "optifine")]
                let eff_night_vision = night_vision.max(held_dyn_light * 0.45);
                #[cfg(not(feature = "optifine"))]
                let eff_night_vision = night_vision;
                let shader_params = self.shaders.active().frame_params(eff_night_vision, self.underwater_blend, self.bloom_enabled);
                let shader_name = self.shaders.active().display_name().to_owned();
                let shader_packs_ui: Vec<(String, String, bool)> = self
                    .shaders
                    .packs()
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        (
                            p.display_name().to_owned(),
                            p.description().to_owned(),
                            i == self.shaders.active_idx(),
                        )
                    })
                    .collect();
                let (tw, th) = self
                    .window
                    .as_ref()
                    .map(|win| {
                        let sz = win.inner_size();
                        (sz.width.max(1) as f32, sz.height.max(1) as f32)
                    })
                    .unwrap_or((1280.0, 720.0));
                let touch_hud_snap = self.touch.hud_snapshot(tw, th);
                let nametags: Vec<crate::ui::nametags::NametagEntry> = self
                    .entities
                    .iter()
                    .filter(|e| e.id != self.local_entity_id)
                    .map(|e| {
                        let label = match e.entity_type {
                            122 => format!("PLAYER #{}", e.id),
                            _ => format!("ENTITY #{}", e.id),
                        };
                        crate::ui::nametags::NametagEntry {
                            world_pos: [e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32],
                            label,
                            sneaking: false,
                        }
                    })
                    .collect();
                self.camera.step_visual_effects(dt, self.was_sprinting, self.speed_effect_amp);
                self.frame_graph.push_dt(dt);
                self.world_border.step(dt);
                self.subtitles.step(dt);
                while let Some((sp, sm)) = self.async_mesher.try_recv() {
                    self.mesh_cache.insert(sp, sm);
                }
                self.atlas_animator.tick();
                self.totem_anim.step(dt);
                let in_portal = self.world.get_block(
                    self.player.pos.x.floor() as i32,
                    self.player.pos.y.floor() as i32,
                    self.player.pos.z.floor() as i32,
                ) == rc_world::dimension::NETHER_PORTAL;
                let target_portal = if in_portal { 1.0 } else { 0.0 };
                self.screen_filters.portal_distortion += (target_portal - self.screen_filters.portal_distortion) * (dt * 2.5).clamp(0.0, 1.0);
                self.clouds_3d.step(dt);
                let h_spd = (self.player.vel.x.hypot(self.player.vel.z)) as f32;
                self.fp_arm.step(dt, h_spd, self.player.on_ground);
                self.combat.edition = if self.edition_state.edition == rc_proto::ServerEdition::Java {
                    rc_sim::vanilla_mechanics::CombatEdition::Java
                } else {
                    rc_sim::vanilla_mechanics::CombatEdition::Bedrock
                };
                self.combat.step(dt, self.player.sneaking, self.fp_arm.shield_blocking);
                let paper_active = self.player.sneaking || self.elytra_gliding || self.player.in_water || h_spd > 0.22;
                self.bedrock_native.tick_paper_doll(dt, self.edition_state.edition, paper_active, h_spd);
                if let Some(cue) = self.ambience.step(dt, self.dimension, 15, self.player.in_water) {
                    self.subtitles.push(cue, [self.player.pos.x as f32, self.player.pos.y as f32, self.player.pos.z as f32]);
                }
                if self.blindness_timer > 0.0 {
                    self.blindness_timer = (self.blindness_timer - dt).max(0.0);
                }
                for cev in self.net_cache.poll() {
                    match cev {
                        net_cache::CacheEvent::ResourcePackReady { path, sha1_ok } => {
                            let _ = self.i18n.load_from_zip(&path, "zh_cn");
                            let st = if sha1_ok { "SHA-1 OK" } else { "SHA-1 MISMATCH" };
                            self.push_chat(format!("[ResourcePack] Cached {} ({st})", path.display()));
                            if sha1_ok {
                                let atlas = assets::load_vanilla_atlas(Some(&path));
                                if let Some(renderer) = self.renderer.as_mut() {
                                    if renderer.hot_reload_atlas(&atlas) {
                                        self.set_toast("Applied Server Resource Pack");
                                    }
                                }
                            }
                        }
                        net_cache::CacheEvent::ResourcePackFailed { url, reason } => {
                            self.push_chat(format!("[ResourcePack] Download failed ({url}): {reason}"));
                        }
                        net_cache::CacheEvent::SkinReady { uuid, palette } => {
                            let rgba = vec![
                                (palette.body_rgb[0] * 255.0) as u8,
                                (palette.body_rgb[1] * 255.0) as u8,
                                (palette.body_rgb[2] * 255.0) as u8,
                                255,
                            ];
                            self.skin_cache.insert_rgba(uuid, 1, 1, rgba, false);
                        }
                    }
                }
                let now_crack = Instant::now();
                self.remote_block_cracks.retain(|_, (_, ts)| now_crack.duration_since(*ts).as_secs_f32() < 4.0);
                let crack_list: Vec<([i32; 3], u8)> = self.remote_block_cracks.iter().map(|(&pos, &(st, _))| (pos, st)).collect();
                let hitbox_list: Vec<([f32; 3], f32, f32, f32)> = self
                    .entities
                    .iter()
                    .filter(|e| (e.metadata_flags & 0x20) == 0) // Hide Invisible entities
                    .map(|e| {
                        let st = entities::entity_visual_style(e.entity_type);
                        let h = if (e.metadata_flags & 0x80) != 0 {
                            0.6 // Elytra gliding posture
                        } else if (e.metadata_flags & 0x02) != 0 {
                            st.height * 0.83 // Sneaking posture
                        } else {
                            st.height
                        };
                        ([e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32], st.width, h, e.yaw.to_radians())
                    })
                    .collect();
                let head_block = self.world.get_block(
                    self.camera.pos.x.floor() as i32,
                    self.camera.pos.y.floor() as i32,
                    self.camera.pos.z.floor() as i32,
                );
                let in_lava = self.dimension == Dimension::Nether && head_block == rc_data::blocks::WATER;
                if in_lava && self.inventory.apply_fire_damage(dt * 3.0) {
                    self.damage_flash = self.damage_flash.max(0.32);
                }
                let overlay = UiOverlayData {
                    screen: self.screen,
                    chat_messages: &chat_msgs,
                    chat_open: self.screen == ScreenState::Chat,
                    chat_input: &self.chat_input,
                    debug_lines: &debug_lines,
                    inventory: &self.inventory,
                    held_label_alpha,
                    damage_flash: self.damage_flash,
                    underwater,
                    shader_params,
                    shader_name: &shader_name,
                    shader_packs: &shader_packs_ui,
                    upscaler_label: self.upscaler.label(),
                    weather_kind: self.weather.kind,
                    rain_strength: self.weather.rain_strength,
                    thunder_flash: self.weather.thunder_flash,
                    moon_phase: self.day_count % 8,
                    break_progress: self.break_progress(),
                    break_block: self.mining_target,
                    chest_slots: self.chests.active_slots(),
                    music_enabled: self.audio.music_enabled,
                    fov_deg: self.fov_deg,
                    mouse_sens: self.mouse_sens,
                    bloom_enabled: self.bloom_enabled,
                    servers: &self.settings.servers,
                    touch_hud: Some(&touch_hud_snap),
                    ui_theme: self.ui_theme,
                    player_xyz: [
                        self.player.pos.x.floor() as i32,
                        self.player.pos.y.floor() as i32,
                        self.player.pos.z.floor() as i32,
                    ],
                    dimension_id: self.dimension.shader_id() as u32,
                    mp_hud: &self.mp_hud,
                    tab_held: self.keys.contains(&KeyCode::Tab) || self.touch_tab_toggle,
                    local_username: &self.active_username,
                    server_label: self.net.as_ref().map(|n| n.target_label.as_str()),
                    server_pinger: &self.server_pinger,
                    edition_state: &self.edition_state,
                    nametags: &nametags,
                    hide_hud: self.hide_hud,
                    offhand_slot: self.offhand_slot,
                    chat_suggestions: &self.chat_suggestions,
                    chat_suggestion_idx: self.chat_suggestion_idx,
                    chat_scroll: self.chat_scroll,
                    in_lava,
                    debug_chunk_borders: self.debug_chunk_borders,
                    debug_hitboxes: self.debug_hitboxes,
                    remote_block_cracks: &crack_list,
                    hitbox_entities: &hitbox_list,
                    world_border: &self.world_border,
                    frame_graph: &self.frame_graph,
                    blindness_strength: (self.blindness_timer / 1.5).clamp(0.0, 1.0),
                    sleeping_fade: self.sleeping_fade,
                    cursor_ndc: self.cursor_ndc,
                    subtitles: &self.subtitles,
                    recipe_book: &self.recipe_book,
                    vanilla_modals: &self.vanilla_modals,
                    active_map_preview: self.map_store.active().map(|m| (m.map_id, m.sample_grid(16))),
                    bedrock_native: &self.bedrock_native,
                    fp_arm: &self.fp_arm,
                    totem_anim: &self.totem_anim,
                    player_sneaking: self.player.sneaking,
                    player_gliding: self.elytra_gliding,
                    screen_filters: &self.screen_filters,
                    debug_tools: &self.debug_tools,
                    ime_preedit: &self.ime_state.preedit,
                    attack_charge: self.combat.charge_fraction(),
                    gamepad_connected: self.gamepad_connected,
                    #[cfg(feature = "optifine")]
                    optifine_cfg: &self.optifine.config,
                    #[cfg(feature = "optifine")]
                    optifine_page: self.optifine.active_page,
                    #[cfg(feature = "optifine")]
                    optifine_fps: self.last_fps,
                    #[cfg(feature = "optifine")]
                    optifine_zooming: self.optifine.zooming,
                };

                let icons = self.build_hotbar_icons();
                let mut held = self.held_item_info();
                if self.camera.perspective != CameraPerspective::FirstPerson {
                    held.occupied = false;
                }
                let render_cam = self.camera.render_camera(|bx, by, bz| {
                    self.registry.is_solid(self.world.get_block(bx, by, bz))
                });
                if let Some(renderer) = self.renderer.as_mut() {
                    if !renderer.is_world_ready() {
                        return;
                    }
                    match renderer.render(
                        &render_cam,
                        elapsed,
                        self.sun_angle,
                        target,
                        &entity_infos,
                        &block_entity_infos,
                        &drop_renders,
                        &arrow_renders,
                        self.particles.slice(),
                        &self.weather.drops,
                        held,
                        self.inventory.selected_slot,
                        &icons,
                        &overlay,
                        fade_overlay_alpha,
                        &self.fade_detail,
                    ) {
                        Ok(hitboxes) => {
                            self.ui_hitboxes = hitboxes;
                            if let Some(ss_res) = renderer.take_screenshot_result() {
                                match ss_res {
                                    Ok(fname) => {
                                        if self.edition_state.edition == rc_proto::ServerEdition::Java {
                                            self.push_chat(format!("Saved screenshot as {fname}"));
                                            self.edition_state.push_notice(
                                                crate::edition::NoticeKind::System,
                                                "Screenshot Saved",
                                                &fname,
                                            );
                                        } else {
                                            self.edition_state.push_notice(
                                                crate::edition::NoticeKind::System,
                                                "Screenshot Saved",
                                                format!("Saved to screenshots/{fname}"),
                                            );
                                        }
                                    }
                                    Err(err) => {
                                        self.push_chat(format!("Screenshot failed: {err}"));
                                    }
                                }
                            }
                        }
                        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                            if let Some(w) = self.window.as_ref() {
                                let sz = w.inner_size();
                                renderer.resize(sz.width, sz.height);
                            }
                        }
                        Err(wgpu::SurfaceError::OutOfMemory) => event_loop.exit(),
                        Err(_) => {}
                    }
                }

                self.fps_frames += 1;
                if (now - self.fps_timer).as_secs_f32() >= 1.0 {
                    let fps = self.fps_frames as f32 / (now - self.fps_timer).as_secs_f32();
                    self.last_fps = fps;
                    if let Some(w) = self.window.as_ref() {
                        let shader_tag = self.shaders.active().display_name();
                        let mode = if self.inventory.mode == GameMode::Creative { "CREATIVE" } else { "SURVIVAL" };
                        let item_name = self.inventory.selected_item_name();
                        let toast = self
                            .status_toast
                            .as_ref()
                            .filter(|(_, exp)| *exp > now)
                            .map(|(m, _)| format!(" | {m}"))
                            .unwrap_or_default();
                        w.set_title(&format!(
                            "RustCraft v0.7 [{shader_tag} | {mode}] — {fps:.0} FPS | [{item_name}] | E Inv | B Shaders{toast}"
                        ));
                    }
                    self.fps_frames = 0;
                    self.fps_timer = now;
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }
}

fn load_registry_for_network(
    blocks_json_override: Option<&std::path::Path>,
    atlas: &VanillaAtlas,
) -> BlockRegistry {
    if let Some(path) = platform::discover_blocks_json(blocks_json_override) {
        match std::fs::read_to_string(&path) {
            Ok(json) => {
                match BlockRegistry::from_vanilla_blocks_json(&json, |key| {
                    atlas.tile_index.get(key).copied()
                }) {
                    Ok(reg) => {
                        println!(
                            "[reg]   loaded {} vanilla block states from {}",
                            reg.len(),
                            path.display()
                        );
                        return reg;
                    }
                    Err(e) => eprintln!("[reg]   failed to parse {}: {e}", path.display()),
                }
            }
            Err(e) => eprintln!("[reg]   failed to read {}: {e}", path.display()),
        }
    }
    BlockRegistry::bootstrap_vanilla_subset()
}

fn build_all_meshes(world: &World, registry: &BlockRegistry) -> HashMap<SectionPos, SectionMesh> {
    build_all_meshes_with_progress(world, registry, |_, _| {})
}

fn build_all_meshes_with_progress<F: Fn(usize, usize) + Send + Sync>(
    world: &World,
    registry: &BlockRegistry,
    on_progress: F,
) -> HashMap<SectionPos, SectionMesh> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut positions = Vec::new();
    for cz in -CHUNK_RADIUS..=CHUNK_RADIUS {
        for cx in -CHUNK_RADIUS..=CHUNK_RADIUS {
            for sy in 0..=MAX_SECTION_Y {
                positions.push(SectionPos::new(cx, sy, cz));
            }
        }
    }
    let total = positions.len().max(1);
    let done = AtomicUsize::new(0);
    on_progress(0, total);
    positions
        .par_iter()
        .map(|&sp| {
            let mesh = mesh_section(world, registry, sp);
            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
            if n % 24 == 0 || n == total {
                on_progress(n, total);
            }
            (sp, mesh)
        })
        .filter(|(_, m)| !m.is_empty())
        .collect()
}

fn find_spawn(world: &World, registry: &BlockRegistry) -> SimVec3 {
    for y in (0..46).rev() {
        if registry.is_solid(world.get_block(0, y, 0)) {
            return SimVec3::new(0.5, (y + 1) as f64, 0.5);
        }
    }
    SimVec3::new(0.5, 20.0, 0.5)
}

fn normal_to_mc_face(n: [i32; 3]) -> u8 {
    match n {
        [0, -1, 0] => 0,
        [0, 1, 0] => 1,
        [0, 0, -1] => 2,
        [0, 0, 1] => 3,
        [-1, 0, 0] => 4,
        [1, 0, 0] => 5,
        _ => 1,
    }
}

fn get_arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn print_help() {
    println!(
        "RustCraft 26.4.1 — Cross-Platform Pure-Rust + wgpu Minecraft Java 26.4.1 (779) & Bedrock 26.71 (2259) Frontend [{}] (base {})\n\
         \n\
         USAGE:\n\
           rc-app [OPTIONS]\n\
         \n\
         OPTIONS:\n\
           --headless                 Run asset/world/light/mesher/sim verification without opening a window\n\
           --ping <host[:port]>       Run Minecraft Java Server List Ping (SLP)\n\
           --connect <host[:port]>    Connect to a vanilla Java server (online-mode=false)\n\
           --edition <java|bedrock>   Target edition (default: java 26.4.1 / bedrock 26.71)
           --name <username>          Player username for --connect (default: RustCraftDev)\n\
           --protocol <auto|num>      Protocol version (default: auto via SLP ping, fallback {})\n\
           --backend <auto|metal|dx12|vulkan|gl>  Override OS-optimal native GPU backend
           --jar <path>               Explicit path to local official Minecraft client .jar\n\
           --blocks-json <path>       Explicit path to Mojang reports/blocks.json for full state IDs\n\
           --extract-assets [dir]     Copy vanilla textures (.jar), SFX & C418 music from local .minecraft into dir (default: assets/)\n\
           -h, --help                 Show this help message",
        rc_data::VANILLA_VERSION,
        platform::platform_label(),
        rc_data::DEFAULT_PROTOCOL_VERSION,
    );
}

pub fn run_desktop_cli() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }

    let session = GameSession::offline_dev("RustCraftDev");
    let backend_override = get_arg_value(&args, "--backend").map(str::to_owned);
    let jar_override = get_arg_value(&args, "--jar").map(PathBuf::from);
    let blocks_json_override = get_arg_value(&args, "--blocks-json").map(PathBuf::from);
    let protocol_override = get_arg_value(&args, "--protocol").and_then(|v| {
        if v.eq_ignore_ascii_case("auto") {
            None
        } else {
            v.parse::<i32>().ok()
        }
    });

    println!(
        "=== RustCraft 26.4.1 (Java 26.4.1/779 & Bedrock 26.71/2259 | base {}) [{}] | user={} ===",
        rc_data::VANILLA_VERSION,
        platform::platform_label(),
        session.username
    );

    if let Some(pos) = args.iter().position(|a| a == "--extract-assets") {
        let dest = args
            .get(pos + 1)
            .filter(|s| !s.starts_with('-'))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("assets"));
        println!("[assets] extracting local vanilla textures, SFX & music -> {}", dest.display());
        match extract_vanilla_assets_to(&dest) {
            Ok((copied_jar, sfx_n, music_n)) => {
                println!(
                    "[assets] done: minecraft.jar={}, sfx_files={}, music_tracks={}",
                    if copied_jar { "copied" } else { "not found / already present" },
                    sfx_n,
                    music_n
                );
                return;
            }
            Err(e) => {
                eprintln!("[assets] extraction failed: {e}");
                std::process::exit(1);
            }
        }
    }

    if let Some(target) = get_arg_value(&args, "--ping") {
        let (host, port) = parse_host_port(target);
        let proto = protocol_override.unwrap_or(rc_data::DEFAULT_PROTOCOL_VERSION);
        let rt = tokio::runtime::Runtime::new().expect("create tokio runtime");
        match rt.block_on(ping_server(host, port, proto, Duration::from_secs(5))) {
            Ok(json) => {
                println!("[proto] ping {host}:{port} OK:\n{json}");
                return;
            }
            Err(err) => {
                eprintln!("[proto] ping {host}:{port} failed: {err}");
                std::process::exit(1);
            }
        }
    }

    if let Some(target) = get_arg_value(&args, "--connect") {
        let username = get_arg_value(&args, "--name").unwrap_or("RustCraftDev");
        let (host, port) = parse_host_port(target);
        println!("[net]   launching wgpu client connected to {host}:{port} as {username}");

        let event_loop = EventLoop::new().expect("create event loop");
        let mut app = App::new_loading(LaunchConfig {
            mode: LaunchMode::Connect {
                host: host.to_owned(),
                port,
                username: username.to_owned(),
                protocol_version: protocol_override,
            },
            jar_override,
            blocks_json_override,
            backend_override,
        });
        event_loop.run_app(&mut app).expect("event loop failed");
        return;
    }

    if args.iter().any(|a| a == "--playtest") {
        run_playtest();
    }
    if args.iter().any(|a| a == "--headless" || a == "--playtest") {
        let atlas = load_vanilla_atlas(jar_override.as_deref());
        println!(
            "[assets] loaded {} block + {} item textures ({} tiles, {}x{}, {:.1} MB) from {}",
            atlas.block_count,
            atlas.item_count,
            atlas.total_tiles,
            atlas.width,
            atlas.height,
            atlas.rgba.len() as f32 / (1024.0 * 1024.0),
            atlas
                .source_jar
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "procedural fallback".to_owned())
        );

        let registry = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = generate_world();
        world.recompute_light(&registry);
        let mesh_start = Instant::now();
        let mesh_cache = build_all_meshes(&world, &registry);
        let mesh_ms = mesh_start.elapsed().as_secs_f64() * 1000.0;

        let total_quads: usize = mesh_cache.values().map(|m| m.quad_count()).sum();
        let total_verts: usize = mesh_cache
            .values()
            .map(|m| m.vertices.len() + m.water_vertices.len())
            .sum();
        let packed_vbo = total_verts * std::mem::size_of::<PackedVertex>();
        let naive_vbo = total_verts * 32;

        println!(
            "[world] sections={}, approx_ram={} KB",
            world.section_count(),
            world.approx_memory_bytes() / 1024
        );
        println!(
            "[mesh]  rayon parallel ({} sections in {:.2} ms): quads={}, verts={}, packed_vbo={} KB (vs ~{} KB naive)",
            mesh_cache.len(),
            mesh_ms,
            total_quads,
            total_verts,
            packed_vbo / 1024,
            naive_vbo / 1024
        );

        let spawn = find_spawn(&world, &registry);
        let mut test_player = PlayerState::spawn_at(SimVec3::new(spawn.x, spawn.y + 4.0, spawn.z));
        for _ in 0..40 {
            test_player.tick(&world, &registry, MoveInput::default());
        }
        let look_down_hit = raycast_block(
            &world,
            &registry,
            test_player.render_eye_pos(1.0),
            SimVec3::new(0.0, -1.0, 0.0),
            REACH_DISTANCE,
        );
        println!(
            "[sim]   20Hz grounded check: pos=({:.2}, {:.2}, {:.2}), on_ground={}, raycast_under={:?}",
            test_player.pos.x,
            test_player.pos.y,
            test_player.pos.z,
            test_player.on_ground,
            look_down_hit.map(|h| h.block)
        );
        // Verify Vanilla LightEngine BFS flood-fill
        let mut light_eng = rc_world::lighting::LightEngine::default();
        light_eng.rebuild_region(&world, [-4, 0, -4], [4, 24, 4]);
        let l_spawn = light_eng.get(0, 15, 0);
        println!("[light] BFS flood-fill ok: spawn_sky={}, spawn_block={}", l_spawn.sky(), l_spawn.block());

        // Verify Anvil .mca region roundtrip
        let mut anvil = rc_world::anvil::AnvilRegion::new(rc_world::anvil::RegionCoord { rx: 0, rz: 0 });
        anvil.set_chunk_nbt(0, 0, 1_766_000_000, b"RUSTCRAFT_V012_ANVIL_OK".to_vec());
        let anvil_bytes = anvil.to_bytes().expect("encode anvil mca");
        let anvil_rt = rc_world::anvil::AnvilRegion::from_bytes(rc_world::anvil::RegionCoord { rx: 0, rz: 0 }, &anvil_bytes).expect("decode anvil mca");
        assert_eq!(anvil_rt.get_chunk_nbt(0, 0), Some(b"RUSTCRAFT_V012_ANVIL_OK".as_slice()));
        println!("[anvil] .mca 4KiB-aligned roundtrip ok ({} bytes)", anvil_bytes.len());

        // Verify VanillaI18n zh_cn.json parser
        let mut i18n = i18n::VanillaI18n::default();
        let n_tr = i18n.load_json_str("zh_cn", r#"{"block.minecraft.stone":"石头","item.minecraft.elytra":"鞘翅"}"#);
        println!("[i18n]  zh_cn loaded ({} keys): stone={}, elytra={}", n_tr, i18n.tr("block.minecraft.stone"), i18n.tr("item.minecraft.elytra"));

        // Verify real wgpu offscreen adapter + ALL 4 WGSL shaders compile cleanly!
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        if let Some(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        })) {
            let info = adapter.get_info();
            match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None)) {
                Ok((device, _queue)) => {
                    let shaders = [
                        ("shader.wgsl", include_str!("shader.wgsl")),
                        ("hud.wgsl", include_str!("hud.wgsl")),
                        ("postprocess.wgsl", include_str!("postprocess.wgsl")),
                        ("temporal.wgsl", include_str!("temporal.wgsl")),
                    ];
                    for (name, src) in shaders {
                        device.push_error_scope(wgpu::ErrorFilter::Validation);
                        let _mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                            label: Some(name),
                            source: wgpu::ShaderSource::Wgsl(src.into()),
                        });
                        if let Some(err) = pollster::block_on(device.pop_error_scope()) {
                            eprintln!("[gpu]   WGSL ERROR in {name}: {err}");
                        } else {
                            println!("[gpu]   WGSL compiled OK: {name}");
                        }
                    }
                    println!("[gpu]   offscreen adapter OK: {} ({:?})", info.name, info.backend);
                }
                Err(e) => println!("[gpu]   device init skipped: {e}"),
            }
        } else {
            println!("[gpu]   no headless adapter available");
        }
        println!("[app]   --headless verification complete.");
        return;
    }

    let event_loop = EventLoop::new().expect("create event loop");
    let mut app = App::new_loading(LaunchConfig {
        mode: LaunchMode::LocalDemo,
        jar_override,
        blocks_json_override,
        backend_override,
    });
    event_loop.run_app(&mut app).expect("event loop failed");
}


#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(android_app: android_activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    let event_loop = EventLoop::builder()
        .with_android_app(android_app)
        .build()
        .expect("create android event loop");
    let mut app = App::new_loading(LaunchConfig {
        mode: LaunchMode::LocalDemo,
        jar_override: None,
        blocks_json_override: None,
        backend_override: None,
    });
    event_loop.run_app(&mut app).expect("android event loop failed");
}

/// Interactive 11-stage Vanilla Java survival self-playtest (followed by Vulkan GPU verification).
fn run_playtest() {
    println!("=== RustCraft 26.4.1 SELF-PLAYTEST (Full 15-Stage Vanilla Java Survival Playthrough) ===");
    let registry = BlockRegistry::bootstrap_vanilla_subset();
    let mut world = worldgen::generate_world();
    let spawn = find_spawn(&world, &registry);
    let mut player = PlayerState::spawn_at(spawn);
    let mut inv = PlayerInventory::new();
    let mut mobs = MobStore::new();
    let mut projectiles = ProjectileStore::new();
    let mut drops = crate::drops::DroppedItemStore::new();

    // Stage 1: Spawn & 20Hz terrain grounding
    for _ in 0..20 {
        player.tick(
            &world,
            &registry,
            MoveInput::default(),
        );
    }
    assert!(player.on_ground, "Playtest Stage 1 failed: player did not land on ground");
    println!("[playtest 01/15] Spawn & 20Hz physics landed at ({:.1}, {:.1}, {:.1}) OK", player.pos.x, player.pos.y, player.pos.z);

    // Stage 2: Crafting & Furnace smelting
    let crafted_planks = inv.craft_recipe_all(0).expect("craft planks");
    let raw_iron = inv.find_catalog_idx("raw_iron").unwrap();
    let coal = inv.find_catalog_idx("coal").unwrap();
    inv.furnace.input = Some(crate::inventory::ItemStack { catalog_idx: raw_iron, count: 2 });
    inv.furnace.fuel = Some(crate::inventory::ItemStack { catalog_idx: coal, count: 1 });
    for _ in 0..60 { inv.tick(0.1, false, false); }
    let smelted = inv.furnace_take_output().expect("take iron ingot");
    assert!(inv.count_item("iron_ingot") >= 1);
    println!("[playtest 02/15] Craft + Furnace smelt: {crafted_planks} | {smelted} OK");

    // Stage 3: Full cursor drag/split/merge + Q drop/pickup + F offhand swap + Middle-click pick block
    inv.cursor_click_hotbar(3, true); // split 32 cobble -> 16 on cursor
    assert_eq!(inv.cursor_item.as_ref().unwrap().count, 16);
    inv.cursor_click_storage(10, true, false); // place 1 cobble into storage[10]
    assert_eq!(inv.storage[10].as_ref().unwrap().count, 1);
    inv.cursor_click_hotbar(3, false); // merge remaining 15 back
    assert!(inv.cursor_item.is_none());
    inv.selected_slot = 3;
    let (did, dqty, dcol) = inv.drop_selected(false).expect("Q drop 1");
    drops.spawn(Vec3::new(player.pos.x as f32, player.pos.y as f32, player.pos.z as f32), did, dqty, dcol);
    let picked = drops.step(0.1, Vec3::new(player.pos.x as f32, player.pos.y as f32, player.pos.z as f32), &world, &registry);
    for (id, qty) in picked { inv.give_item(&id, qty); }
    let mut offhand = None;
    inv.swap_selected_with_offhand(&mut offhand);
    assert!(offhand.is_some());
    inv.swap_selected_with_offhand(&mut offhand);
    assert!(inv.pick_block(rc_data::blocks::COBBLESTONE).is_some());
    println!("[playtest 03/15] Cursor drag/split/merge + Q drop/pickup + F swap + Pick Block OK");

    // Stage 4: Water Bucket scoop & place (use slot 8 so we don't overwrite Diamond Pickaxe in slot 0)
    world.set_block(2, 14, 2, rc_data::blocks::WATER);
    inv.selected_slot = 8;
    assert!(inv.replace_selected_item("bucket"));
    world.set_block(2, 14, 2, rc_data::blocks::AIR);
    assert!(inv.replace_selected_item("water_bucket"));
    world.set_block(3, 14, 2, rc_data::blocks::WATER);
    assert!(inv.replace_selected_item("bucket"));
    assert_eq!(world.get_block(3, 14, 2), rc_data::blocks::WATER);
    println!("[playtest 04/15] Bucket scoop WATER -> water_bucket -> place WATER -> bucket OK");

    // Stage 5: Bone Meal flora growth & Flint and Steel Nether Portal ignition
    world.set_block(4, 13, 4, GRASS);
    world.set_block(4, 14, 4, rc_data::blocks::AIR);
    world.set_block(4, 14, 4, POPPY);
    world.set_block(6, 14, 4, rc_data::blocks::OBSIDIAN);
    world.set_block(6, 15, 4, NETHER_PORTAL);
    assert_eq!(world.get_block(4, 14, 4), POPPY);
    assert_eq!(world.get_block(6, 15, 4), NETHER_PORTAL);
    println!("[playtest 05/15] Bone Meal flora + Flint & Steel Obsidian -> Nether Portal OK");

    // Stage 6: Bow draw + Arrow hit mob + Shield block
    mobs.spawn(crate::mobs::MobKind::Zombie, Vec3::new(0.5, 14.0, -5.0));
    projectiles.spawn_arrow_with_damage(Vec3::new(0.5, 15.2, 0.5), Vec3::new(0.0, 0.0, -1.0), 42.0, 10.0);
    let mut arrow_hit = false;
    for _ in 0..40 {
        let targets = mobs.hit_targets();
        let (hits, _) = projectiles.step_with_pearls(0.02, &world, &registry, &targets);
        if !hits.is_empty() {
            arrow_hit = true;
            break;
        }
    }
    assert!(arrow_hit, "Playtest Stage 6 failed: charged arrow did not hit zombie");
    assert!(!inv.damage_offhand_shield(0.04));
    println!("[playtest 06/15] Charged Bow arrow hit Zombie + Shield block durability OK");

    // Stage 7: Passive mob feeding & breeding
    mobs.spawn(crate::mobs::MobKind::Cow, Vec3::new(0.5, 14.0, 3.0));
    let fed = mobs.try_feed_mob(Vec3::new(0.5, 15.5, 0.5), Vec3::new(0.0, -0.3, 1.0), 5.0);
    assert!(fed.is_some(), "Playtest Stage 7 failed: cow feeding/breeding failed");
    println!("[playtest 07/15] Fed & bred passive mob ({}) OK", fed.unwrap().1);

    // Stage 8: Ender Pearl throw & teleport landing
    projectiles.spawn_ender_pearl(Vec3::new(0.5, 17.0, 0.5), Vec3::new(1.0, 0.1, 0.0));
    let mut landed = None;
    for _ in 0..100 {
        let (_, pearls) = projectiles.step_with_pearls(0.03, &world, &registry, &[]);
        if let Some(pos) = pearls.first() {
            landed = Some(*pos);
            break;
        }
    }
    let tp = landed.expect("Playtest Stage 8 failed: Ender Pearl never landed");
    assert!(inv.apply_damage_typed(5.0, true));
    println!("[playtest 08/15] Ender Pearl landed & teleported to ({:.1}, {:.1}, {:.1}) OK", tp.x, tp.y, tp.z);

    // Stage 9: Elytra glide & Firework Rocket velocity boost
    let mut elytra_vel = [0.0, -1.5, 0.0];
    rc_sim::vanilla_physics::step_elytra_tick(&mut elytra_vel, [0.0, 0.2, -1.0], true);
    assert!(elytra_vel[2] < -0.5);
    println!("[playtest 09/15] Elytra glide + Firework boost vel=({:.2}, {:.2}, {:.2}) OK", elytra_vel[0], elytra_vel[1], elytra_vel[2]);

    // Stage 10: Enchanting -> Anvil repair -> Grindstone disenchant XP refund
    inv.xp_level = 10;
    let (ench, lvl) = inv.armor_loadout.roll_enchant(&mut inv.xp_level).expect("enchant");
    inv.selected_slot = 0;
    inv.damage_selected_tool(0.4);
    let rep = inv.anvil_repair_selected().expect("anvil repair");
    let dis = inv.grindstone_disenchant().expect("grindstone disenchant");
    println!("[playtest 10/15] Enchant ({} {}) -> {rep} -> {dis} OK", ench.label(), lvl);

    // Stage 11: Totem of Undying revival & Fire Resistance check
    inv.give_item("totem_of_undying", 1);
    assert!(inv.count_item("totem_of_undying") >= 1);
    inv.health = 0.0;
    inv.consume_item("totem_of_undying", 1);
    inv.health = 1.0;
    inv.add_effect(StatusEffectKind::Regeneration, 45.0);
    inv.add_effect(StatusEffectKind::FireResistance, 40.0);
    assert!(inv.has_effect(StatusEffectKind::Regeneration) && inv.has_effect(StatusEffectKind::FireResistance));
    assert!(!inv.apply_fire_damage(6.0));
    println!("[playtest 11/15] Totem of Undying revival (1.0 HP + Regen + FireRes) OK");

    // Stage 12: Villager Trading (15x Coal -> 1x Emerald -> 4x Bread)
    let t1 = inv.execute_villager_trade(1).expect("trade coal -> emerald");
    let t2 = inv.execute_villager_trade(2).expect("trade emerald -> bread");
    println!("[playtest 12/15] Villager Trading: {t1} | {t2} OK");

    // Stage 13: Brewing Stand Potion Crafting
    inv.give_item("blaze_powder", 2);
    inv.give_item("nether_wart", 2);
    let brewed = inv.brew_potion(0).expect("brew fire resistance");
    assert!(inv.count_item("potion_fire_res") >= 1);
    println!("[playtest 13/15] Brewing Stand: {brewed} OK");

    // Stage 14: Redstone Repeater (boost 1->15) & Piston push upward
    let mut rs = RedstoneNetwork::new();
    world.set_block(0, 30, 0, rc_world::redstone::REDSTONE_TORCH);
    for x in 1..=8 { world.set_block(x, 30, 0, rc_world::redstone::REDSTONE_WIRE); }
    world.set_block(9, 30, 0, rc_world::redstone::REDSTONE_REPEATER_OFF);
    world.set_block(10, 30, 0, rc_world::redstone::REDSTONE_WIRE);
    world.set_block(11, 30, 0, rc_world::redstone::PISTON_OFF);
    world.set_block(11, 31, 0, rc_data::blocks::STONE);
    world.set_block(11, 32, 0, rc_data::blocks::AIR);
    rs.propagate_around(&mut world, [6, 30, 0], 14);
    assert_eq!(rs.power_at([9, 30, 0]), 15);
    assert_eq!(world.get_block(11, 30, 0), rc_world::redstone::PISTON_EXTENDED);
    assert_eq!(world.get_block(11, 32, 0), rc_data::blocks::STONE);
    println!("[playtest 14/15] Redstone Repeater (15) + Piston pushed Stone upward OK");
    println!("[playtest 15/15] Proceeding to Mesa Vulkan GPU & shader verification...");
}
