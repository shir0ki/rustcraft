//! Core `App` state struct, launch/loading/chat types, initialization & HUD/render helpers.

use crate::*;

pub(crate) const OVERWORLD_Y_SHIFT: i32 = 53;

pub(crate) const REACH_DISTANCE: f64 = 6.0;

#[derive(Clone)]
pub(crate) struct LaunchConfig {
    pub(crate) mode: LaunchMode,
    pub(crate) jar_override: Option<PathBuf>,
    pub(crate) blocks_json_override: Option<PathBuf>,
    pub(crate) backend_override: Option<String>,
}

#[derive(Clone)]
pub(crate) enum LaunchMode {
    LocalDemo,
    Connect {
        host: String,
        port: u16,
        username: String,
        protocol_version: Option<i32>,
    },
}

pub(crate) struct LoadDonePayload {
    pub(crate) registry: BlockRegistry,
    pub(crate) world: World,
    pub(crate) mesh_cache: HashMap<SectionPos, SectionMesh>,
    pub(crate) spawn_pos: SimVec3,
    pub(crate) atlas: VanillaAtlas,
    pub(crate) panorama: Option<crate::assets::VanillaPanorama>,
    pub(crate) prepared_world_gpu: Option<rc_renderer::PreparedWorldGpu>,
    pub(crate) item_registry_names: Vec<String>,
    pub(crate) attribute_registry_names: Vec<String>,
    pub(crate) menu_registry_names: Vec<String>,
    pub(crate) mob_effect_registry_names: Vec<String>,
    pub(crate) entity_type_registry_names: Vec<String>,
    pub(crate) net: Option<NetBridge>,
    pub(crate) summary: String,
    pub(crate) integrity_report: assets::source::IntegrityReport,
    pub(crate) assets_updated: bool,
}

pub(crate) enum LoadMsg {
    Progress {
        progress: f32,
        stage: String,
        detail: String,
        current: usize,
        total: usize,
        speed_mbps: f32,
        eta_secs: Option<u64>,
    },
    Failed {
        stage: String,
        detail: String,
    },
    Done(Box<LoadDonePayload>),
}

pub(crate) struct LoadingState {
    pub(crate) rx: Receiver<LoadMsg>,
    pub(crate) target_progress: f32,
    pub(crate) display_progress: f32,
    pub(crate) stage: String,
    pub(crate) detail: String,
    pub(crate) ready_payload: Option<LoadMsg>,
    pub(crate) init_gpu_pending: bool,
    pub(crate) failed: bool,
}

#[derive(Copy, Clone, Debug)]
pub(crate) enum SliderDragTarget {
    Video(crate::settings::VideoOption),
    Audio(u8),
}

#[derive(Copy, Clone, Debug)]
pub(crate) struct ActiveSliderDrag {
    pub(crate) target: SliderDragTarget,
    pub(crate) track_x0: f32,
    pub(crate) track_x1: f32,
}

pub(crate) struct ChatEntry {
    pub(crate) text: String,
    pub(crate) spans: Vec<rc_proto::text_component::StyledTextSpan>,
    pub(crate) trust: rc_proto::ChatTrustKind,
    pub(crate) created: Instant,
}

/// N05 (v174): Persistent per-frame scratch buffers owned by `App`, cleared via `.clear()` each frame
/// to retain heap capacity and eliminate steady-state per-frame `Vec` allocations.
#[derive(Default)]
pub(crate) struct FrameScratchBuffers {
    pub(crate) entity_infos: Vec<EntityRenderInfo>,
    pub(crate) block_entity_infos: Vec<block_entities::BlockEntityRenderInfo>,
    pub(crate) drop_renders: Vec<drops::DroppedItemRender>,
    pub(crate) arrow_renders: Vec<projectiles::ArrowRender>,
    pub(crate) chat_msgs: Vec<ui::hud::ChatLineView>,
    pub(crate) debug_lines: Vec<String>,
    pub(crate) shader_packs_ui: Vec<(String, String, bool)>,
    pub(crate) nametags: Vec<ui::nametags::NametagEntry>,
    pub(crate) crack_list: Vec<([i32; 3], u8)>,
    pub(crate) hitbox_list: Vec<([f32; 3], f32, f32, f32)>,
}

pub(crate) struct App {
    pub(crate) launch: LaunchConfig,
    pub(crate) window: Option<Arc<Window>>,
    pub(crate) renderer: Option<GpuRenderer>,
    pub(crate) loading: Option<LoadingState>,
    pub(crate) fade_out_start: Option<Instant>,
    pub(crate) fade_detail: String,
    pub(crate) registry: BlockRegistry,
    pub(crate) registry_arc: Option<Arc<BlockRegistry>>,
    pub(crate) last_weather_rebuild: Option<([i32; 3], i32, bool)>,
    pub(crate) last_mesher_focus_sec: Option<SectionPos>,
    pub(crate) last_mesher_focus_at: Instant,
    pub(crate) last_atmo_block: Option<[i32; 3]>,
    pub(crate) cached_atmo_target: Option<([f32; 3], [f32; 3], [f32; 3], f32)>,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) local_server_boot_rx: Option<
        mpsc::Receiver<(
            local_server::LocalWorldConfig,
            Result<(local_server::LocalJavaServer, assets::source::IntegrityReport), String>,
        )>,
    >,
    pub(crate) world: World,
    pub(crate) mesh_cache: HashMap<SectionPos, SectionMesh>,
    pub(crate) section_biomes: HashMap<SectionPos, u32>,
    /// W18: Spatially (7x3x7) + temporally exponentially smoothed atmosphere colors & underwater fog distance.
    pub(crate) smoothed_sky_rgb: [f32; 3],
    pub(crate) smoothed_fog_rgb: [f32; 3],
    pub(crate) smoothed_water_fog_rgb: [f32; 3],
    pub(crate) smoothed_water_fog_dist: f32,
    pub(crate) atmosphere_initialized: bool,
    pub(crate) inventory: PlayerInventory,
    pub(crate) screen: ScreenState,
    pub(crate) ui_hitboxes: Vec<UiHitbox>,
    pub(crate) chat_span_hitboxes: Vec<crate::ui::multiplayer_hud::ChatSpanHitbox>,
    pub(crate) cursor_ndc: (f32, f32),
    pub(crate) weather: WeatherState,
    pub(crate) chests: ChestStore,
    pub(crate) block_entities: BlockEntityStore,
    pub(crate) drops: DroppedItemStore,
    pub(crate) gamepad: GamepadManager,
    pub(crate) touch: TouchController,
    pub(crate) ui_theme: UiTheme,
    pub(crate) edition_state: EditionState,
    pub(crate) remote_window_id: Option<i32>,
    pub(crate) remote_window_state_id: i32,
    pub(crate) projectiles: ProjectileStore,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) redstone: RedstoneNetwork,
    pub(crate) day_count: u32,
    pub(crate) spawn_point: [f64; 3],
    pub(crate) dimension: Dimension,
    pub(crate) dim_worlds: HashMap<Dimension, (World, BlockEntityStore, ChestStore)>,
    pub(crate) reconciliation: rc_sim::reconciliation::ReconciliationState,
    pub(crate) auth_worker: auth_worker::AuthWorker,
    pub(crate) portal_timer: f32,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) mobs: MobStore,
    pub(crate) fov_deg: f32,
    pub(crate) mouse_sens: f32,
    pub(crate) particles: ParticleStore,
    pub(crate) audio: SoundEngine,
    pub(crate) ambient_audio: ambient_fx::AmbientAudioDirector,
    pub(crate) settings: ClientSettings,
    pub(crate) config_path: PathBuf,
    pub(crate) shaders: ShaderRegistry,
    pub(crate) upscaler: UpscalerMode,
    pub(crate) bloom_enabled: bool,
    pub(crate) hand_swing: f32,
    pub(crate) equip_progress: f32,
    pub(crate) last_selected_slot: usize,
    pub(crate) walk_bob: f32,
    pub(crate) move_dist: f32,
    pub(crate) next_step_dist: f32,
    pub(crate) held_label_timer: Instant,
    pub(crate) damage_flash: f32,
    pub(crate) was_on_ground: bool,
    pub(crate) fall_peak_y: f64,
    pub(crate) was_underwater: bool,
    pub(crate) underwater_blend: f32,
    pub(crate) mining_held: bool,
    pub(crate) mining_target: Option<[i32; 3]>,
    pub(crate) mining_elapsed: f32,
    pub(crate) mining_duration: f32,
    pub(crate) player: PlayerState,
    pub(crate) camera: Camera,
    pub(crate) fly_mode: bool,
    pub(crate) fly_speed_mult: f32,
    /// 1.18 Singleplayer World Autosave Indicator countdown (seconds remaining)
    pub(crate) autosave_indicator_timer: f32,
    pub(crate) cursor_grabbed: bool,
    /// N43 (v212): True when platform lacked Locked grab and fell back to Confined + center reset.
    pub(crate) cursor_grab_confined: bool,
    /// N43 (v212): Last physical cursor position for non-Raw-Input relative look delta.
    pub(crate) last_cursor_phys: Option<(f64, f64)>,
    /// P1-F7-03: Discard the first raw `DeviceEvent::MouseMotion` delta after transitioning
    /// from ungrabbed -> grabbed to prevent camera whip-snapping.
    pub(crate) skip_first_mouse_motion: bool,
    /// N44 (v213): Vanilla F3 chord state machine preventing accidental debug HUD toggle on F3 release.
    pub(crate) f3_chord: input::F3ChordState,
    /// N45 (v214): Edge flag so bow full-charge rumble fires once per draw.
    pub(crate) bow_full_rumbled: bool,
    pub(crate) keys: HashSet<KeyCode>,
    pub(crate) sun_angle: f32,
    pub(crate) fast_time: bool,
    pub(crate) start_time: Instant,
    pub(crate) last_frame: Instant,
    pub(crate) tick_accum: f64,
    pub(crate) fps_timer: Instant,
    pub(crate) fps_frames: u32,
    pub(crate) last_fps: f32,
    pub(crate) status_toast: Option<(String, Instant)>,
    pub(crate) net: Option<NetBridge>,
    pub(crate) net_protocol: Option<i32>,
    pub(crate) net_move_timer: Instant,
    pub(crate) local_entity_id: i32,
    pub(crate) was_sneaking: bool,
    pub(crate) was_sprinting: bool,
    pub(crate) active_username: String,
    pub(crate) mp_hud: MultiplayerHudState,
    pub(crate) server_pinger: ServerPinger,
    pub(crate) entities: EntityStore,
    pub(crate) chat_input: String,
    pub(crate) chat_history: Vec<ChatEntry>,
    pub(crate) show_debug_hud: bool,
    pub(crate) hide_hud: bool,
    pub(crate) offhand_slot: Option<(i32, i32)>,
    pub(crate) chat_sent_history: Vec<String>,
    pub(crate) chat_sent_cursor: Option<usize>,
    pub(crate) chat_suggestions: Vec<String>,
    pub(crate) chat_suggestion_idx: usize,
    pub(crate) brigadier_root_commands: Vec<String>,
    pub(crate) chat_suggest_debounce_deadline: Option<Instant>,
    pub(crate) block_predictions: interaction::BlockPredictionTracker,
    pub(crate) haste_level: u8,
    pub(crate) mining_fatigue_level: u8,
    pub(crate) chat_suggest_seq: i32,
    pub(crate) chat_scroll: usize,
    pub(crate) debug_chunk_borders: bool,
    pub(crate) debug_hitboxes: bool,
    pub(crate) may_fly_server: bool,
    pub(crate) speed_effect_amp: i32,
    pub(crate) touch_tab_toggle: bool,
    pub(crate) remote_block_cracks: HashMap<[i32; 3], (u8, Instant)>,
    pub(crate) net_cache: net_cache::NetAssetCache,
    pub(crate) teams: vanilla_systems::TeamRegistry,
    pub(crate) world_border: vanilla_systems::WorldBorderState,
    pub(crate) frame_graph: vanilla_systems::FrameTimeGraph,
    pub(crate) riding_vehicle_id: Option<i32>,
    pub(crate) riding_vehicle_vel: SimVec3,
    pub(crate) riding_vehicle_yaw: f32,
    pub(crate) horse_jump_charge: f32,
    pub(crate) horse_jump_charging: bool,
    pub(crate) last_vehicle_input_flags: u8,
    pub(crate) local_chest_elytra_intact: bool,
    pub(crate) elytra_firework_boost_ticks: u8,
    #[cfg(feature = "bedrock-experimental")]
    pub(crate) recipe_book: ui::bedrock_recipe_book::BedrockRecipeBookState,
    pub(crate) subtitles: ui::subtitles::SubtitleOverlayState,
    pub(crate) vanilla_modals: ui::vanilla_modals::VanillaModalState,
    pub(crate) scanned_resource_packs: Vec<assets::ScannedResourcePack>,
    pub(crate) resource_packs_snapshot: Vec<String>,
    pub(crate) active_server_pack_path: Option<PathBuf>,
    pub(crate) map_store: vanilla_visuals::MapCanvasStore,
    pub(crate) elytra_gliding: bool,
    pub(crate) last_jump_tap_secs: f32,
    pub(crate) last_forward_tap_secs: f32,
    pub(crate) double_tap_sprinting: bool,
    pub(crate) mining_face: u8,
    pub(crate) death_anim_secs: f32,
    pub(crate) bow_charge_secs: f32,
    pub(crate) crossbow_charge_secs: f32,
    pub(crate) crossbow_charged: renderer::CrossbowProjectile,
    pub(crate) trident_charge_secs: f32,
    pub(crate) trident_riptide_timer: f32,
    pub(crate) ranged_tiles: assets::RangedWeaponTiles,
    pub(crate) shield_block_blend: f32,
    pub(crate) item_use_secs: f32,
    pub(crate) eat_crumb_accum: f32,
    pub(crate) dynamic_item_tiles: assets::DynamicItemTiles,
    pub(crate) compass_wobble: assets::WobbleNeedle,
    pub(crate) recovery_wobble: assets::WobbleNeedle,
    pub(crate) clock_wobble: assets::WobbleNeedle,
    /// Lightweight metadata-only atlas snapshot for 26.4.1 item model evaluation (Track F2).
    pub(crate) item_model_atlas: assets::VanillaAtlas,
    /// Official 256×256 biome colormaps loaded from JAR / resource pack stack (falls back to analytic).
    pub(crate) grass_colormap: rc_data::colormap::BiomeColormap,
    pub(crate) foliage_colormap: rc_data::colormap::BiomeColormap,
    pub(crate) dry_foliage_colormap: rc_data::colormap::BiomeColormap,
    pub(crate) last_compass_frame: Option<usize>,
    pub(crate) last_recovery_frame: Option<usize>,
    pub(crate) last_clock_frame: Option<usize>,
    pub(crate) fishing_cast_active: bool,
    pub(crate) fishing_bobber_pos: Option<Vec3>,
    pub(crate) world_spawn_pos: [f32; 3],
    #[cfg(feature = "bedrock-experimental")]
    pub(crate) bedrock_native: ui::bedrock_native::BedrockNativeUiState,
    pub(crate) fp_arm: vanilla_models::FirstPersonArmState,
    pub(crate) spectator: vanilla_models::SpectatorState,
    pub(crate) totem_anim: vanilla_atmosphere::TotemPopAnim,
    pub(crate) ambience: vanilla_sounds::VanillaAmbienceState,
    pub(crate) i18n: i18n::VanillaI18n,
    pub(crate) screen_filters: vanilla_polish::ScreenFilterState,
    pub(crate) debug_tools: vanilla_polish::DebugToolsState,
    pub(crate) ime_state: vanilla_polish::ImeInputState,
    pub(crate) ime_allowed_cached: bool,
    pub(crate) ime_cursor_cached: (i32, i32),
    pub(crate) chat_editor: input::TextEditBuffer,
    pub(crate) combat: rc_sim::vanilla_mechanics::CombatState,
    pub(crate) registry_store: rc_proto::java_registry::VanillaRegistryStore,
    pub(crate) async_mesher: rc_mesh::async_pool::PriorityMeshPool,
    pub(crate) atlas_reload_rx: Option<
        mpsc::Receiver<(
            assets::VanillaAtlas,
            std::sync::Arc<rc_world::CompiledBlockModelTable>,
            Option<[u8; 16]>,
            String,
        )>,
    >,
    pub(crate) blindness_timer: f32,
    pub(crate) darkness_timer: f32,
    pub(crate) nausea_timer: f32,
    pub(crate) sleeping: bool,
    pub(crate) sleeping_fade: f32,
    pub(crate) torch_fx_accum: f32,
    pub(crate) gamepad_connected: bool,
    pub(crate) save_path: PathBuf,
    pub(crate) assets_root: PathBuf,
    pub(crate) integrity_report: assets::source::IntegrityReport,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) local_server: Option<local_server::LocalJavaServer>,
    pub(crate) pending_local_connect: Option<(String, u16, Instant)>,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) local_server_bind_retries: u8,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) pending_local_world_cfg: Option<local_server::LocalWorldConfig>,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) local_worlds: Vec<local_server::LocalWorldSummary>,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) selected_world_idx: usize,
    pub(crate) pending_delete_world: Option<String>,
    #[cfg(feature = "offline-sandbox")]
    pub(crate) create_world_draft: local_server::LocalWorldConfig,
    pub(crate) create_world_seed_focused: bool,
    pub(crate) nav_stack: Vec<ScreenState>,
    pub(crate) language_search: String,
    pub(crate) language_scroll: usize,
    pub(crate) world_search: String,
    pub(crate) world_scroll: usize,
    pub(crate) selected_server_idx: usize,
    pub(crate) connecting_mp_name: Option<String>,
    pub(crate) connecting_mp_status: String,
    pub(crate) server_form_editing_idx: Option<usize>,
    pub(crate) server_form_name: String,
    pub(crate) server_form_addr: String,
    pub(crate) server_form_addr_focused: bool,
    pub(crate) force_unicode_font: bool,
    pub(crate) active_slider_drag: Option<ActiveSliderDrag>,
    pub(crate) last_water_sort_block: Option<[i32; 3]>,
    pub(crate) last_shader_pack_id: String,
    pub(crate) shader_options_page: usize,
    pub(crate) keybind_scroll: usize,
    pub(crate) keybind_listening: Option<usize>,
    pub(crate) sneak_toggled_on: bool,
    pub(crate) sprint_toggled_on: bool,
    pub(crate) frame_scratch: FrameScratchBuffers,
    pub(crate) window_focused: bool,
    pub(crate) window_minimized: bool,
    pub(crate) pending_bulk_net: Vec<NetEvent>,
    pub(crate) frame_metrics: debug_overlays::FrameMetricsRing,
    pub(crate) net_pkt_prev: (u64, u64),
    pub(crate) net_rx_pps: f32,
    pub(crate) net_tx_pps: f32,
    pub(crate) modern_startup_state: ui::modern_startup::ModernStartupState,
    pub(crate) modern_video_state: ui::modern_video::ModernVideoState,
    /// Temporary dev-only bypass flag (`dev-offline` && `!release-strict`) for testing without MS OAuth.
    pub(crate) dev_auth_bypass: bool,
}

impl App {
    pub(crate) fn new_loading(launch: LaunchConfig) -> Self {
        let now = Instant::now();
        let save_path = platform::resolve_save_path();
        let config_path = ClientSettings::config_path_from_save(&save_path);
        let settings = ClientSettings::load(&config_path);
        crate::i18n::set_language(&settings.language);
        let mut shader_dirs: Vec<PathBuf> = vec![
            PathBuf::from("shaderpacks"),
            PathBuf::from("shaders"),
            save_path.with_file_name("shaderpacks"),
        ];
        if let Some(data_dir) = platform::user_data_dir() {
            shader_dirs.push(data_dir.join("shaderpacks"));
            shader_dirs.push(data_dir.join("shaders"));
        }
        let shader_dir_refs: Vec<&std::path::Path> =
            shader_dirs.iter().map(|p| p.as_path()).collect();
        let shaders = ShaderRegistry::discover(&shader_dir_refs, &settings.shader_pack);
        let upscaler = UpscalerMode::parse(&settings.upscaler);
        log::info!(
            "[shaders] active=\"{}\" ({} packs available)",
            shaders.active().display_name(),
            shaders.packs().len()
        );
        // N49 (v218): Initialize rolling 4 MB blackbox logger, `log` crate bridge & crash-save panic hook once.
        {
            struct BlackboxLogger;
            impl log::Log for BlackboxLogger {
                fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
                    let target = metadata.target();
                    let is_ours = target.starts_with("rc_") || target.starts_with("rustcraft");
                    if is_ours {
                        metadata.level() <= log::Level::Info
                    } else {
                        metadata.level() <= log::Level::Warn
                    }
                }
                fn log(&self, record: &log::Record<'_>) {
                    if !self.enabled(record.metadata()) {
                        return;
                    }
                    let level = match record.level() {
                        log::Level::Error => "ERROR",
                        log::Level::Warn => "WARN",
                        log::Level::Info => "INFO",
                        log::Level::Debug => "DEBUG",
                        log::Level::Trace => "TRACE",
                    };
                    platform::log_blackbox(level, &format!("{}", record.args()));
                }
                fn flush(&self) {}
            }
            static BLACKBOX_LOGGER: BlackboxLogger = BlackboxLogger;
            static LOG_BRIDGE_ONCE: std::sync::Once = std::sync::Once::new();
            static PANIC_HOOK_ONCE: std::sync::Once = std::sync::Once::new();
            let base_dir = save_path
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            platform::init_blackbox_logger(&base_dir);
            LOG_BRIDGE_ONCE.call_once(|| {
                if log::set_logger(&BLACKBOX_LOGGER).is_ok() {
                    log::set_max_level(log::LevelFilter::Info);
                }
            });
            PANIC_HOOK_ONCE.call_once(|| {
                let prev_hook = std::panic::take_hook();
                std::panic::set_hook(Box::new(move |info| {
                    #[cfg(feature = "offline-sandbox")]
                    let saved = local_server::emergency_stop_active_server();
                    #[cfg(not(feature = "offline-sandbox"))]
                    let saved = false;
                    let summary = format!("{info}");
                    let bt = format!("{}", std::backtrace::Backtrace::force_capture());
                    platform::log_blackbox("FATAL", &format!("PANIC: {summary}"));
                    if let Some(report_path) = platform::write_crash_report(&summary, &bt, saved) {
                        platform::log_blackbox(
                            "FATAL",
                            &format!("Crash report written to {}", report_path.display()),
                        );
                    }
                    prev_hook(info);
                }));
            });
        }
        // N51 (v220): Propagate settings.json proxy override to asset downloader & auth transport.
        assets::source::set_configured_proxy_override(settings.proxy_override());
        let assets_root = assets::source::unified_assets_root();
        // Defer JAR lang overlay & SHA-256 asset integrity verification to `spawn_loader()`
        // so the native splash window opens instantaneously (<0.3s) with a live progress bar.
        let integrity_report = assets::source::IntegrityReport {
            root: assets_root.clone(),
            ..Default::default()
        };
        if !settings.asset_mirror_url.trim().is_empty() {
            assets::source::set_configured_asset_mirror(Some(
                settings.asset_mirror_url.trim().to_owned(),
            ));
        }
        if !settings.custom_asset_source.trim().is_empty() {
            let pb = PathBuf::from(settings.custom_asset_source.trim());
            if pb.exists() {
                assets::source::set_configured_custom_asset_source(Some(pb));
            }
        }
        let asset_download_auto_enabled = assets::source::auto_download_enabled_by_default();
        log::info!(
            "[assets] auto_download={}, mirror={}",
            asset_download_auto_enabled,
            assets::source::asset_mirror_base()
                .as_deref()
                .unwrap_or("none")
        );
        let mut audio = SoundEngine::init();
        audio.apply_settings(&settings.audio);
        if !settings.music_enabled && audio.music_enabled {
            audio.toggle_music();
        }
        log::info!(
            "[audio] unified assets ({}) -> {} vanilla SFX + {} music tracks",
            assets_root.display(),
            audio.sfx_count,
            audio.music_tracks.len()
        );
        let init_subtitles = settings.audio.show_subtitles;
        let init_muted_players: HashSet<String> = settings.muted_players.iter().cloned().collect();
        let init_muted_uuids: HashSet<[u8; 16]> = settings.muted_uuids.iter().copied().collect();
        Self {
            launch,
            window: None,
            renderer: None,
            loading: None,
            fade_out_start: None,
            fade_detail: String::new(),
            registry: BlockRegistry::bootstrap_vanilla_subset(),
            registry_arc: None,
            last_weather_rebuild: None,
            last_mesher_focus_sec: None,
            last_mesher_focus_at: Instant::now(),
            last_atmo_block: None,
            cached_atmo_target: None,
            #[cfg(feature = "offline-sandbox")]
            local_server_boot_rx: None,
            world: World::new(),
            mesh_cache: HashMap::new(),
            section_biomes: HashMap::new(),
            smoothed_sky_rgb: [0.185, 0.390, 1.00],
            smoothed_fog_rgb: [0.50, 0.67, 1.00],
            smoothed_water_fog_rgb: [0.024, 0.175, 0.44],
            smoothed_water_fog_dist: 24.0,
            atmosphere_initialized: false,
            inventory: PlayerInventory::new_empty_survival(),
            screen: ScreenState::MainMenu,
            active_slider_drag: None,
            last_water_sort_block: None,
            last_shader_pack_id: "standard_pbr".to_owned(),
            shader_options_page: 0,
            keybind_scroll: 0,
            keybind_listening: None,
            sneak_toggled_on: false,
            sprint_toggled_on: false,
            ui_hitboxes: Vec::new(),
            chat_span_hitboxes: Vec::new(),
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
            #[cfg(feature = "offline-sandbox")]
            redstone: RedstoneNetwork::new(),
            day_count: 0,
            spawn_point: [8.5, 16.0, 8.5],
            dimension: Dimension::Overworld,
            dim_worlds: HashMap::new(),
            reconciliation: rc_sim::reconciliation::ReconciliationState::new(),
            auth_worker: auth_worker::AuthWorker::new(),
            portal_timer: 0.0,
            #[cfg(feature = "offline-sandbox")]
            mobs: MobStore::new(),
            fov_deg: settings.fov_deg,
            mouse_sens: settings.mouse_sens,
            particles: ParticleStore::new(),
            audio,
            ambient_audio: ambient_fx::AmbientAudioDirector::default(),
            shaders,
            upscaler,
            bloom_enabled: settings.bloom_enabled,
            settings,
            config_path,
            hand_swing: 0.0,
            equip_progress: 1.0,
            last_selected_slot: 0,
            walk_bob: 0.0,
            move_dist: 0.0,
            next_step_dist: 1.0,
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
            cursor_grab_confined: false,
            last_cursor_phys: None,
            skip_first_mouse_motion: false,
            f3_chord: input::F3ChordState::default(),
            bow_full_rumbled: false,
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
            brigadier_root_commands: Vec::new(),
            chat_suggest_debounce_deadline: None,
            block_predictions: interaction::BlockPredictionTracker::new(),
            haste_level: 0,
            mining_fatigue_level: 0,
            chat_suggest_seq: 1,
            chat_scroll: 0,
            debug_chunk_borders: false,
            debug_hitboxes: false,
            may_fly_server: true,
            speed_effect_amp: 0,
            touch_tab_toggle: false,
            remote_block_cracks: HashMap::new(),
            net_cache: net_cache::NetAssetCache::new(
                save_path.parent().unwrap_or(std::path::Path::new(".")),
            ),
            teams: vanilla_systems::TeamRegistry::default(),
            world_border: vanilla_systems::WorldBorderState::default(),
            frame_graph: vanilla_systems::FrameTimeGraph::default(),
            riding_vehicle_id: None,
            riding_vehicle_vel: SimVec3::default(),
            riding_vehicle_yaw: 0.0,
            horse_jump_charge: 0.0,
            horse_jump_charging: false,
            last_vehicle_input_flags: 0,
            local_chest_elytra_intact: false,
            elytra_firework_boost_ticks: 0,
            #[cfg(feature = "bedrock-experimental")]
            recipe_book: ui::bedrock_recipe_book::BedrockRecipeBookState::default(),
            subtitles: {
                let mut st = ui::subtitles::SubtitleOverlayState::default();
                st.enabled = init_subtitles;
                st
            },
            vanilla_modals: ui::vanilla_modals::VanillaModalState {
                muted_players: init_muted_players,
                muted_uuids: init_muted_uuids,
                ..Default::default()
            },
            scanned_resource_packs: Vec::new(),
            resource_packs_snapshot: Vec::new(),
            active_server_pack_path: None,
            map_store: vanilla_visuals::MapCanvasStore::default(),
            elytra_gliding: false,
            last_jump_tap_secs: -10.0,
            last_forward_tap_secs: -10.0,
            double_tap_sprinting: false,
            mining_face: 1,
            death_anim_secs: 0.0,
            bow_charge_secs: 0.0,
            crossbow_charge_secs: 0.0,
            crossbow_charged: renderer::CrossbowProjectile::None,
            trident_charge_secs: 0.0,
            trident_riptide_timer: 0.0,
            ranged_tiles: assets::RangedWeaponTiles::default(),
            shield_block_blend: 0.0,
            item_use_secs: 0.0,
            eat_crumb_accum: 0.0,
            dynamic_item_tiles: assets::DynamicItemTiles::default(),
            compass_wobble: assets::WobbleNeedle::default(),
            recovery_wobble: assets::WobbleNeedle::default(),
            clock_wobble: assets::WobbleNeedle::default(),
            item_model_atlas: assets::VanillaAtlas::empty_for_tests(),
            grass_colormap: rc_data::colormap::BiomeColormap::analytic_fallback(
                rc_data::colormap::ColormapKind::Grass,
            ),
            foliage_colormap: rc_data::colormap::BiomeColormap::analytic_fallback(
                rc_data::colormap::ColormapKind::Foliage,
            ),
            dry_foliage_colormap: rc_data::colormap::BiomeColormap::analytic_fallback(
                rc_data::colormap::ColormapKind::DryFoliage,
            ),
            last_compass_frame: None,
            last_recovery_frame: None,
            last_clock_frame: None,
            fishing_cast_active: false,
            fishing_bobber_pos: None,
            world_spawn_pos: [0.0, 64.0, 0.0],
            #[cfg(feature = "bedrock-experimental")]
            bedrock_native: ui::bedrock_native::BedrockNativeUiState::default(),
            fp_arm: vanilla_models::FirstPersonArmState::default(),
            spectator: vanilla_models::SpectatorState::default(),
            totem_anim: vanilla_atmosphere::TotemPopAnim::default(),
            ambience: vanilla_sounds::VanillaAmbienceState::default(),
            i18n: i18n::VanillaI18n::default(),
            screen_filters: vanilla_polish::ScreenFilterState {
                view_bobbing_enabled: true,
                ..Default::default()
            },
            debug_tools: vanilla_polish::DebugToolsState::default(),
            ime_state: vanilla_polish::ImeInputState::default(),
            ime_allowed_cached: false,
            ime_cursor_cached: (-1, -1),
            chat_editor: input::TextEditBuffer::new(256),
            combat: rc_sim::vanilla_mechanics::CombatState::default(),
            registry_store: rc_proto::java_registry::VanillaRegistryStore::default(),
            async_mesher: rc_mesh::async_pool::PriorityMeshPool::new(),
            atlas_reload_rx: None,
            blindness_timer: 0.0,
            darkness_timer: 0.0,
            nausea_timer: 0.0,
            sleeping: false,
            sleeping_fade: 0.0,
            torch_fx_accum: 0.0,
            gamepad_connected: false,
            save_path,
            assets_root,
            integrity_report,
            #[cfg(feature = "offline-sandbox")]
            local_server: None,
            pending_local_connect: None,
            #[cfg(feature = "offline-sandbox")]
            local_server_bind_retries: 0,
            #[cfg(feature = "offline-sandbox")]
            pending_local_world_cfg: None,
            #[cfg(feature = "offline-sandbox")]
            local_worlds: Vec::new(),
            #[cfg(feature = "offline-sandbox")]
            selected_world_idx: 0,
            pending_delete_world: None,
            #[cfg(feature = "offline-sandbox")]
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
            frame_scratch: FrameScratchBuffers::default(),
            window_focused: true,
            window_minimized: false,
            pending_bulk_net: Vec::new(),
            frame_metrics: debug_overlays::FrameMetricsRing::new(),
            net_pkt_prev: (0, 0),
            net_rx_pps: 0.0,
            net_tx_pps: 0.0,
            modern_startup_state: ui::modern_startup::ModernStartupState::default(),
            modern_video_state: ui::modern_video::ModernVideoState::default(),
            dev_auth_bypass: false,
        }
    }

    pub(crate) fn is_sneaking(&self) -> bool {
        if self.settings.controls.sneak_toggle {
            self.sneak_toggled_on
        } else {
            self.settings.controls.is_action_pressed(5, &self.keys)
        }
    }

    pub(crate) fn is_sprinting(&self) -> bool {
        let forward_held = self.settings.controls.is_action_pressed(0, &self.keys);
        if !forward_held {
            return false;
        }
        if self.double_tap_sprinting {
            return true;
        }
        if self.settings.controls.sprint_toggle {
            self.sprint_toggled_on
        } else {
            self.settings.controls.is_action_pressed(6, &self.keys)
        }
    }

    /// N17 (v186): Returns true if chest slot holds an unbroken Elytra (server-synced slot 6 or local inventory).
    pub(crate) fn has_intact_elytra(&self) -> bool {
        if self.local_chest_elytra_intact {
            return true;
        }
        self.inventory.hotbar.iter().flatten().any(|st| {
            let def = &self.inventory.catalog[st.catalog_idx];
            let intact = st
                .components
                .as_ref()
                .is_none_or(|c| match (c.damage, c.max_damage) {
                    (Some(dmg), Some(max_d)) => dmg < max_d.saturating_sub(1),
                    _ => true,
                });
            def.id == "elytra" && intact
        })
    }

    /// N17 (v186): Returns `Some(0)` (mainhand) or `Some(1)` (offhand) if holding a firework rocket.
    pub(crate) fn held_firework_rocket_hand(&self) -> Option<i32> {
        if let Some(st) = self.inventory.hotbar[self.inventory.selected_slot].as_ref() {
            if self.inventory.catalog[st.catalog_idx].id == "firework_rocket" {
                return Some(0);
            }
        }
        if let Some((cnt, item_id)) = self.offhand_slot {
            if cnt > 0 && !self.inventory.catalog.is_empty() {
                let (cat_idx, resolved) = self.inventory.resolve_protocol_item_id(item_id);
                let is_fw = resolved.as_deref() == Some("firework_rocket")
                    || self
                        .inventory
                        .catalog
                        .get(cat_idx)
                        .is_some_and(|d| d.id == "firework_rocket");
                if is_fw {
                    return Some(1);
                }
            }
        }
        None
    }

    pub(crate) fn reset_mining(&mut self) {
        if let Some([bx, by, bz]) = self.mining_target.take() {
            if let Some(net) = self.net.as_mut() {
                let _ = net.send_dig_action(1, bx, by, bz, self.mining_face);
            }
        }
        self.mining_held = false;
        self.mining_elapsed = 0.0;
        self.mining_duration = 0.0;
    }

    pub(crate) fn break_progress(&self) -> f32 {
        if self.mining_target.is_some() && self.mining_duration > 0.01 {
            (self.mining_elapsed / self.mining_duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub(crate) fn push_chat(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        let spans = crate::i18n::flatten_text_or_component(&text, None);
        self.push_chat_styled(text, spans, rc_proto::ChatTrustKind::System);
    }

    pub(crate) fn push_chat_styled(
        &mut self,
        text: String,
        spans: Vec<rc_proto::text_component::StyledTextSpan>,
        trust: rc_proto::ChatTrustKind,
    ) {
        log::info!("[chat]  {text}");
        self.chat_history.push(ChatEntry {
            text,
            spans,
            trust,
            created: Instant::now(),
        });
        if self.chat_history.len() > 100 {
            self.chat_history.remove(0);
        }
    }

    /// Load a Vanilla/custom resource pack atlas on a background thread so `F3+T`,
    /// server pack pushes, and disconnects never stall the render thread.
    pub(crate) fn resource_packs_dir(&self) -> PathBuf {
        self.assets_root
            .parent()
            .unwrap_or(&self.assets_root)
            .join("resourcepacks")
    }

    pub(crate) fn set_toast(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        log::info!("[game]  {text}");
        if !self.settings.video.toasts_enabled {
            return;
        }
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
            self.edition_state
                .push_notice(NoticeKind::System, "系统通知", text.clone());
            self.status_toast = Some((text, Instant::now() + Duration::from_secs(3)));
        }
    }

    /// Return a cached `Arc<BlockRegistry>` in O(1) for async meshing workers,
    /// avoiding deep-cloning 26,000+ block states on the render main thread every frame.
    pub(crate) fn shared_registry(&mut self) -> Arc<BlockRegistry> {
        if let Some(arc) = &self.registry_arc {
            return Arc::clone(arc);
        }
        let arc = Arc::new(self.registry.clone());
        self.registry_arc = Some(Arc::clone(&arc));
        arc
    }

    #[inline]
    pub(crate) fn invalidate_registry_arc(&mut self) {
        self.registry_arc = None;
    }

    #[inline]
    pub(crate) fn has_verified_license_or_bypass(&self) -> bool {
        self.active_mojang_session().is_some()
            || (cfg!(all(feature = "dev-offline", not(feature = "release-strict")))
                && self.dev_auth_bypass)
    }

    pub(crate) fn active_mojang_session(
        &self,
    ) -> Option<rc_proto::mojang_auth::MojangSessionConfig> {
        let sess = &self.vanilla_modals.realms_session;
        let token = sess.access_token.as_ref()?.trim();
        let uuid = sess.uuid.trim().replace('-', "");
        if token.is_empty() || uuid.len() != 32 {
            return None;
        }
        let chat_cert =
            sess.chat_certificate
                .as_ref()
                .map(|c| rc_proto::mojang_auth::MojangChatCert {
                    private_key_pem: c.private_key_pem.clone(),
                    public_key_pem: c.public_key_pem.clone(),
                    public_key_signature_v2: c.public_key_signature_v2.clone(),
                    expires_at_unix: c.expires_at_unix,
                });
        Some(rc_proto::mojang_auth::MojangSessionConfig {
            username: sess.username.clone(),
            profile_uuid: uuid,
            access_token: token.to_owned(),
            chat_cert,
        })
    }

    pub(crate) fn snapshot_meshes(
        &self,
    ) -> Vec<(
        SectionPos,
        SectionMesh,
        Option<([f32; 3], [f32; 3], [f32; 3])>,
    )> {
        self.mesh_cache
            .iter()
            .filter(|(_, m)| !m.is_empty())
            .map(|(&p, m)| (p, m.clone(), self.resolve_section_biome_tints(p)))
            .collect()
    }

    pub(crate) fn toggle_gamemode(&mut self) {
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
        let label = if self.inventory.mode == GameMode::Creative {
            "CREATIVE"
        } else {
            "SURVIVAL"
        };
        self.set_toast(format!("Gamemode -> {label}"));
        self.push_chat(format!("GAMEMODE: {label}"));
    }

    pub(crate) fn cycle_slot(&mut self, delta: i32) {
        self.fp_arm.on_slot_changed();
        self.inventory.selected_slot =
            (self.inventory.selected_slot as i32 + delta).rem_euclid(9) as usize;
        self.held_label_timer = Instant::now();
        self.sync_held_slot_to_server();
    }

    /// Sync active hotbar slot (`0..=8`) to the authoritative server via C2S `SetCarriedItem`
    /// whenever `selected_slot` diverges from `last_selected_slot`.
    pub(crate) fn sync_held_slot_to_server(&mut self) {
        if self.inventory.selected_slot != self.last_selected_slot {
            self.last_selected_slot = self.inventory.selected_slot;
            self.equip_progress = 0.0;
            if let Some(net) = self.net.as_ref() {
                net.send_held_slot(self.inventory.selected_slot as u16);
            }
        }
    }

    pub(crate) fn has_active_enchant(&self) -> bool {
        self.inventory.armor_loadout.sharpness > 0
            || self.inventory.armor_loadout.efficiency > 0
            || self.inventory.armor_loadout.power > 0
            || self.inventory.armor_loadout.unbreaking > 0
    }

    pub(crate) fn build_hotbar_icons(&self) -> [HotbarIcon; 9] {
        let has_ench = self.has_active_enchant();
        std::array::from_fn(|i| {
            if let Some(stack) = &self.inventory.hotbar[i] {
                let def = &self.inventory.catalog[stack.catalog_idx];
                let layers = self
                    .inventory
                    .item_icon_layers(stack.catalog_idx, stack.components.as_ref());
                let is_selected = i == self.inventory.selected_slot;
                let dynamic_tile = if is_selected && def.id == "bow" && self.bow_charge_secs > 0.001
                {
                    let stage = if self.bow_charge_secs >= 0.90 {
                        2
                    } else if self.bow_charge_secs >= 0.65 {
                        1
                    } else {
                        0
                    };
                    self.ranged_tiles.bow_pulling[stage]
                        .or(self.ranged_tiles.bow)
                        .unwrap_or(layers.layer0_tile)
                } else if is_selected && def.id == "crossbow" {
                    match self.crossbow_charged {
                        renderer::CrossbowProjectile::Firework => self
                            .ranged_tiles
                            .crossbow_firework
                            .unwrap_or(layers.layer0_tile),
                        renderer::CrossbowProjectile::Arrow => self
                            .ranged_tiles
                            .crossbow_arrow
                            .unwrap_or(layers.layer0_tile),
                        renderer::CrossbowProjectile::None if self.crossbow_charge_secs > 0.001 => {
                            let stage = if self.crossbow_charge_secs >= 0.95 {
                                2
                            } else if self.crossbow_charge_secs >= 0.58 {
                                1
                            } else {
                                0
                            };
                            self.ranged_tiles.crossbow_pulling[stage].unwrap_or(layers.layer0_tile)
                        }
                        renderer::CrossbowProjectile::None => layers.layer0_tile,
                    }
                } else if is_selected && def.id == "fishing_rod" && self.fishing_cast_active {
                    self.dynamic_item_tiles
                        .fishing_rod_cast
                        .unwrap_or(layers.layer0_tile)
                } else if let Ok(eval_app) =
                    crate::assets::gui_icons::evaluate_item_icon_appearance(
                        &self.item_model_atlas,
                        self.item_model_atlas.item_definition(def.id),
                        def.id,
                        Some(&self.inventory.bundle_contents),
                        self.compass_wobble.rotation as f32,
                        self.clock_wobble.rotation as f32,
                    )
                {
                    // Prefer live F18/F19 evaluated tile for dynamic/item-definition items
                    // (compass, clock, bundle, custom range_dispatch/select) when resolved.
                    if (self.item_model_atlas.item_definition(def.id).is_some()
                        || matches!(def.id, "compass" | "recovery_compass" | "clock")
                        || crate::inventory::tooltip::is_bundle_item_id(def.id))
                        && eval_app.primary_tile.is_some()
                    {
                        eval_app.primary_tile.unwrap_or(layers.layer0_tile)
                    } else {
                        layers.layer0_tile
                    }
                } else {
                    layers.layer0_tile
                };
                let glint_override = stack
                    .components
                    .as_ref()
                    .and_then(|c| c.enchantment_glint_override);
                let stack_ench = stack
                    .components
                    .as_ref()
                    .map(|c| c.has_glint())
                    .unwrap_or(false);
                let enchanted = match glint_override {
                    Some(v) => v,
                    None => stack_ench || (has_ench && def.is_tool_shape),
                };
                HotbarIcon {
                    tile_idx: dynamic_tile,
                    tint: layers.layer0_tint,
                    count: stack.count,
                    occupied: true,
                    enchanted,
                    durability: self.inventory.hotbar_durability[i],
                    pop_scale: {
                        let t = (self.inventory.pickup_pop_timer[i] / 0.25).clamp(0.0, 1.0);
                        t * (2.0 - t)
                    },
                    block_faces: self.inventory.block_icon_faces(stack.catalog_idx),
                    overlay_tile: layers.layer1,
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
                    overlay_tile: None,
                }
            }
        })
    }

    pub(crate) fn offhand_render_info(&self) -> OffhandRenderInfo {
        let Some((count, item_id)) = self.offhand_slot else {
            return OffhandRenderInfo::default();
        };
        if count <= 0 || self.inventory.catalog.is_empty() {
            return OffhandRenderInfo::default();
        }
        let (cat_idx, resolved_name) = self.inventory.resolve_protocol_item_id(item_id);
        let cat_idx = cat_idx.min(self.inventory.catalog.len() - 1);
        let def = &self.inventory.catalog[cat_idx];
        let name_low = resolved_name
            .as_deref()
            .unwrap_or(def.name)
            .to_ascii_lowercase();
        let is_shield = name_low.contains("shield");
        let is_tool = def.is_tool_shape || name_low.contains("torch");
        OffhandRenderInfo {
            occupied: true,
            tile_idx: self.inventory.tile_for_catalog(cat_idx),
            tint: def.tint,
            is_tool,
            is_shield,
            shield_pattern_sig: None,
            enchanted: self.has_active_enchant() && def.is_tool_shape,
        }
    }

    pub(crate) fn local_player_skin_uuid(&self) -> [u8; 16] {
        let raw = self
            .vanilla_modals
            .realms_session
            .uuid
            .trim()
            .replace('-', "");
        if raw.len() == 32 {
            let mut out = [0u8; 16];
            for i in 0..16 {
                if let Ok(b) = u8::from_str_radix(&raw[i * 2..i * 2 + 2], 16) {
                    out[i] = b;
                } else {
                    return [0u8; 16];
                }
            }
            out
        } else {
            [0u8; 16]
        }
    }

    pub(crate) fn held_item_info(&self) -> HeldItemRenderInfo {
        let offhand = self.offhand_render_info();
        let player_skin_uuid = self.local_player_skin_uuid();
        let player_skin_seed = if player_skin_uuid != [0u8; 16] {
            u64::from_le_bytes(player_skin_uuid[0..8].try_into().unwrap_or([0; 8]))
                ^ u64::from_le_bytes(player_skin_uuid[8..16].try_into().unwrap_or([0; 8]))
        } else {
            0
        };
        let player_skin_slim = self.net_cache.skin_is_slim(&player_skin_uuid);
        if let Some(stack) = &self.inventory.hotbar[self.inventory.selected_slot] {
            let def = &self.inventory.catalog[stack.catalog_idx];
            let block_state = match def.action {
                rc_data::items::ItemAction::PlaceBlock(bs) => Some(bs),
                _ => None,
            };
            let is_handheld_item = matches!(def.action, rc_data::items::ItemAction::Tool { .. })
                || def.is_tool_shape
                || def.id.contains("fishing_rod")
                || def.id.contains("sword")
                || def.id.contains("pickaxe")
                || def.id.contains("axe")
                || def.id.contains("shovel")
                || def.id.contains("hoe")
                || def.id.contains("trident")
                || def.id.contains("torch");
            let display_kind = if block_state.is_some() {
                rc_mesh::item_model::ItemDisplayKind::Block
            } else if is_handheld_item {
                rc_mesh::item_model::ItemDisplayKind::Handheld
            } else {
                rc_mesh::item_model::ItemDisplayKind::Generated
            };
            let base_tile = self.inventory.tile_for_catalog(stack.catalog_idx);
            let icon_layers = self
                .inventory
                .item_icon_layers(stack.catalog_idx, stack.components.as_ref());
            let mut composite_layers: [Option<(u32, [f32; 3])>; 3] = [None; 3];
            if let Some(overlay_t) = icon_layers.layer1 {
                composite_layers[0] = Some((icon_layers.layer0_tile, icon_layers.layer0_tint));
                composite_layers[1] = Some(overlay_t);
            }
            let (tile_idx, ranged_state) = if def.id == "bow" {
                let pull = self.bow_charge_secs;
                let t = if pull > 0.001 {
                    let stage = if pull >= 0.90 {
                        2
                    } else if pull >= 0.65 {
                        1
                    } else {
                        0
                    };
                    self.ranged_tiles.bow_pulling[stage]
                        .or(self.ranged_tiles.bow)
                        .unwrap_or(base_tile)
                } else {
                    self.ranged_tiles.bow.unwrap_or(base_tile)
                };
                (
                    t,
                    renderer::RangedWeaponState::Bow {
                        charge: (pull / 1.0).clamp(0.0, 1.0),
                        pull_time: pull,
                    },
                )
            } else if def.id == "crossbow" {
                let pull = self.crossbow_charge_secs;
                let t = match self.crossbow_charged {
                    renderer::CrossbowProjectile::Firework => self
                        .ranged_tiles
                        .crossbow_firework
                        .or(self.ranged_tiles.crossbow_standby)
                        .unwrap_or(base_tile),
                    renderer::CrossbowProjectile::Arrow => self
                        .ranged_tiles
                        .crossbow_arrow
                        .or(self.ranged_tiles.crossbow_standby)
                        .unwrap_or(base_tile),
                    renderer::CrossbowProjectile::None => {
                        if pull > 0.001 {
                            let stage = if pull >= 0.95 {
                                2
                            } else if pull >= 0.58 {
                                1
                            } else {
                                0
                            };
                            self.ranged_tiles.crossbow_pulling[stage]
                                .or(self.ranged_tiles.crossbow_standby)
                                .unwrap_or(base_tile)
                        } else {
                            self.ranged_tiles.crossbow_standby.unwrap_or(base_tile)
                        }
                    }
                };
                (
                    t,
                    renderer::RangedWeaponState::Crossbow {
                        pulling: pull.clamp(0.0, 1.0),
                        charged: self.crossbow_charged,
                    },
                )
            } else if def.id == "trident" {
                let t = self.ranged_tiles.trident.unwrap_or(base_tile);
                (
                    t,
                    renderer::RangedWeaponState::Trident {
                        charge: self.trident_charge_secs.clamp(0.0, 1.0),
                        riptide_spin: (self.trident_riptide_timer / 1.0).clamp(0.0, 1.0),
                    },
                )
            } else if def.id == "fishing_rod" {
                let t = if self.fishing_cast_active {
                    self.dynamic_item_tiles
                        .fishing_rod_cast
                        .or(self.dynamic_item_tiles.fishing_rod)
                        .unwrap_or(base_tile)
                } else {
                    self.dynamic_item_tiles.fishing_rod.unwrap_or(base_tile)
                };
                (t, renderer::RangedWeaponState::None)
            } else {
                (base_tile, renderer::RangedWeaponState::None)
            };
            let mut info = HeldItemRenderInfo {
                color: def.hand_color,
                tile_idx,
                tint: def.tint,
                is_tool: block_state.is_none()
                    && (def.is_tool_shape
                        || display_kind == rc_mesh::item_model::ItemDisplayKind::Generated
                        || display_kind == rc_mesh::item_model::ItemDisplayKind::Handheld),
                display_kind,
                block_state,
                enchanted: self.has_active_enchant() && def.is_tool_shape,
                occupied: true,
                swing_progress: self.hand_swing,
                bob_phase: self.walk_bob,
                equip_progress: self.equip_progress,
                main_hand_left: self.settings.controls.main_hand_left,
                player_skin_uuid,
                player_skin_seed,
                player_skin_slim,
                player_skin_layers: self.settings.video.skin_layers_mask & 0x7F,
                ranged_state,
                weapon_time: self.start_time.elapsed().as_secs_f32(),
                is_shield: def.id.contains("shield")
                    || def.name.to_ascii_lowercase().contains("shield"),
                shield_pattern_sig: stack
                    .components
                    .as_ref()
                    .filter(|c| !c.banner_patterns.is_empty())
                    .map(|c| {
                        let layers: Vec<rc_proto::BannerPatternLayer> = c
                            .banner_patterns
                            .iter()
                            .map(|l| rc_proto::BannerPatternLayer {
                                pattern: l.pattern.clone(),
                                color: rc_proto::item_components::dye_color_name(l.color)
                                    .to_ascii_lowercase()
                                    .replace(' ', "_"),
                            })
                            .collect();
                        crate::assets::banner_pattern_signature([1.0, 1.0, 1.0], &layers)
                    }),
                shield_block_blend: self.shield_block_blend,
                hand_use_pose: if self.item_use_secs > 0.001 {
                    if matches!(def.action, rc_data::items::ItemAction::Food { .. }) {
                        renderer::HandUsePose::EatDrink {
                            time: self.item_use_secs,
                            is_drink: false,
                        }
                    } else if matches!(def.action, rc_data::items::ItemAction::Potion(_, _))
                        || def.id.contains("milk")
                        || def.id.contains("potion")
                    {
                        renderer::HandUsePose::EatDrink {
                            time: self.item_use_secs,
                            is_drink: true,
                        }
                    } else if def.id == "brush" {
                        renderer::HandUsePose::Brush {
                            time: self.item_use_secs,
                        }
                    } else if def.id == "goat_horn" {
                        renderer::HandUsePose::GoatHorn {
                            time: self.item_use_secs,
                        }
                    } else {
                        renderer::HandUsePose::None
                    }
                } else {
                    renderer::HandUsePose::None
                },
                fishing_bobber_pos: if def.id == "fishing_rod" && self.fishing_cast_active {
                    self.fishing_bobber_pos.map(|p| p.to_array())
                } else {
                    None
                },
                active_map: if def.id == "filled_map"
                    || def.id == "map"
                    || def.name.to_ascii_lowercase().contains("map")
                {
                    let canvas = self.map_store.active();
                    let map_id = canvas.map(|c| c.map_id).unwrap_or(0);
                    let mut markers = [renderer::MapMarkerInfo::default(); 8];
                    let mut marker_count = 0usize;
                    if let Some(c) = canvas {
                        for d in c.decorations.iter().take(8) {
                            markers[marker_count] = renderer::MapMarkerInfo {
                                icon_type: d.icon_type,
                                x: (d.x as f32 / 128.0).clamp(-1.0, 1.0),
                                z: (d.z as f32 / 128.0).clamp(-1.0, 1.0),
                                rot_rad: (d.rot as f32 / 16.0) * std::f32::consts::TAU,
                            };
                            marker_count += 1;
                        }
                    }
                    Some(renderer::ActiveMapRenderInfo {
                        map_id,
                        player_yaw: self.camera.yaw,
                        markers,
                        marker_count,
                    })
                } else {
                    None
                },
                offhand,
                composite_layers,
            };
            let bundle = Some(&self.inventory.bundle_contents);
            let item_def = self.item_model_atlas.item_definition(def.id);
            let _ = crate::entity_meshes::first_person::sync_held_item_with_full_state(
                &mut info,
                &self.item_model_atlas,
                item_def,
                def.id,
                bundle,
                self.compass_wobble.rotation as f32,
                self.clock_wobble.rotation as f32,
            );
            info
        } else {
            HeldItemRenderInfo {
                color: [0.86, 0.68, 0.54],
                tile_idx: 0,
                tint: [1.0, 1.0, 1.0],
                is_tool: false,
                display_kind: rc_mesh::item_model::ItemDisplayKind::Generated,
                block_state: None,
                enchanted: false,
                occupied: false,
                swing_progress: self.hand_swing,
                bob_phase: self.walk_bob,
                equip_progress: self.equip_progress,
                main_hand_left: self.settings.controls.main_hand_left,
                player_skin_uuid,
                player_skin_seed,
                player_skin_slim,
                player_skin_layers: self.settings.video.skin_layers_mask & 0x7F,
                ranged_state: renderer::RangedWeaponState::None,
                weapon_time: self.start_time.elapsed().as_secs_f32(),
                is_shield: false,
                shield_pattern_sig: None,
                shield_block_blend: self.shield_block_blend,
                hand_use_pose: renderer::HandUsePose::None,
                active_map: None,
                fishing_bobber_pos: None,
                offhand,
                composite_layers: [None; 3],
            }
        }
    }

    pub(crate) fn fill_debug_lines(&self, lines: &mut Vec<String>) {
        lines.clear();
        // F3 technical debug overlay is Java Edition exclusive; Bedrock uses Position pill + Paper Doll
        if !self.show_debug_hud || self.edition_state.edition != rc_proto::ServerEdition::Java {
            return;
        }
        let (backend, adapter_name, draw_mode, vis_sec, tot_sec, occ_stats, slab_mb, rw, rh) =
            match &self.renderer {
                Some(r) => {
                    let (w, h) = r.internal_resolution();
                    (
                        r.backend_name.as_str(),
                        r.adapter_name.as_str(),
                        if r.using_indirect() {
                            "MDI"
                        } else {
                            "INSTANCED"
                        },
                        r.visible_sections,
                        r.total_sections.max(r.section_count()),
                        r.occlusion_stats,
                        r.slab_pool_bytes() as f32 / (1024.0 * 1024.0),
                        w,
                        h,
                    )
                }
                None => (
                    "NONE",
                    "NONE",
                    "NONE",
                    0,
                    0,
                    rc_mesh::OcclusionStats::default(),
                    0.0,
                    0,
                    0,
                ),
            };
        let mesh_q_depth = self.async_mesher.pending_count();
        let loaded_chunks = self.world.loaded_chunk_count();
        let rtt_ms = self
            .mp_hud
            .players
            .values()
            .next()
            .map(|p| p.ping_ms)
            .unwrap_or(0);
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
                rc_data::biomes::sample_biome(bx, bz, by, 9 + crate::OVERWORLD_Y_SHIFT)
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
        let fps_cap = if self.settings.video.max_fps == 0 || self.settings.video.max_fps >= 260 {
            "inf".to_owned()
        } else {
            self.settings.video.max_fps.to_string()
        };
        let vsync_str = if self.settings.video.vsync {
            "vsync "
        } else {
            ""
        };
        let clouds_str = match self.settings.video.clouds {
            0 => "clouds: off",
            1 => "fast-clouds",
            _ => "fancy-clouds",
        };
        let server_line = match &self.net {
            Some(net) => format!(
                "\"{}\" server (proto {}) @ {:.1} ms ticks",
                net.target_label,
                self.net_protocol
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "?".to_owned()),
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
        #[cfg(feature = "offline-sandbox")]
        let local_mob_count = self.mobs.mobs.len();
        #[cfg(not(feature = "offline-sandbox"))]
        let local_mob_count = 0usize;
        let ent_count = self.entities.count() + local_mob_count + 1;
        let chunk_cols = self.mesh_cache.len() / 8;

        lines.extend([
            format!("Minecraft {} (RustCraft {}/vanilla)", rc_data::VANILLA_VERSION, rc_data::VANILLA_VERSION),
            format!("{fps_str} fps T: {fps_cap} {vsync_str}{clouds_str} B: {}", self.settings.video.biome_blend),
            server_line,
            format!("C: {vis_sec}/{tot_sec} (s) D: {}, pC: 000, pU: 00, aB: 00", self.settings.video.render_distance),
            crate::debug_overlays::format_section_occlusion_line(occ_stats),
            format!("Chunks: {loaded_chunks} | MeshQ: {mesh_q_depth} | Net: {rtt_ms} ms ({:.0} rx / {:.0} tx pkt/s)", self.net_rx_pps, self.net_tx_pps),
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
            format!("Sounds: {} SFX / {} Music ({}) | Mood: {}%", self.audio.sfx_count, self.audio.music_tracks.len(), if self.audio.music_enabled { "ON" } else { "OFF" }, self.ambient_audio.mood_percent()),
            // Right column ("R|" prefix — matches Minecraft Wiki Java Edition F3 right panel)
            format!("R|Rust: wgpu 24 ({})", platform::platform_label()),
            format!(
                "R|GpuArena: {:.1}/{:.1} MiB ({:.0}%) | Draws: {} | Registry: {} states",
                self.frame_metrics.snapshot.arena_used_mib(),
                self.frame_metrics.snapshot.arena_capacity_mib().max(slab_mb),
                self.frame_metrics.snapshot.arena_utilization_pct(),
                self.frame_metrics.snapshot.draw_calls,
                self.registry.len()
            ),
            format!(
                "R|FPS: {:.0} avg / {:.0} 1% low | MeshQ: {}",
                self.frame_metrics.avg_fps(),
                self.frame_metrics.one_percent_low_fps(),
                mesh_q_depth
            ),
            format!("R|Display: {rw}x{rh} @ 60Hz ({})", self.upscaler.label()),
            format!("R|GPU: {adapter_name}"),
            format!("R|Backend: {backend} ({draw_mode})"),
            format!("R|Shader: {} | Weather: {}", self.shaders.active().display_name(), self.weather.kind.label()),
            format!("R|Mode: {:?} | Moon: {}/8", self.inventory.mode, (self.day_count % 8) + 1),
        ]);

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
    }
}
