//! Window lifecycle (`winit::ApplicationHandler`), async asset/world loading, screen transitions & settings persistence.

use crate::*;

impl App {
    pub(crate) fn set_screen(&mut self, next: ScreenState) {
        if next == ScreenState::InGame
            || next == ScreenState::Dead
            || next == ScreenState::PauseMenu
        {
            if let Some(mut held) = self.inventory.cursor_item.take() {
                let cap = self.inventory.catalog[held.catalog_idx].max_stack;
                for slot in self
                    .inventory
                    .hotbar
                    .iter_mut()
                    .chain(self.inventory.storage.iter_mut())
                {
                    if held.count == 0 {
                        break;
                    }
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
                    for slot in self
                        .inventory
                        .hotbar
                        .iter_mut()
                        .chain(self.inventory.storage.iter_mut())
                    {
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
        let leaving_modern = crate::ui::modern_ui::is_modern_management_screen(self.screen)
            && !crate::ui::modern_ui::is_modern_management_screen(next);
        self.screen = next;
        match next {
            ScreenState::ShaderPacks => {
                self.modern_video_state.active_tab =
                    crate::ui::modern_video::VideoSettingsTab::Shaders;
            }
            ScreenState::VideoSettings
                if self.modern_video_state.active_tab
                    == crate::ui::modern_video::VideoSettingsTab::Shaders =>
            {
                self.modern_video_state.active_tab =
                    crate::ui::modern_video::VideoSettingsTab::General;
            }
            _ => {}
        }
        self.reset_all_held_inputs();
        self.set_cursor_grab(next.captures_cursor());
        if leaving_modern {
            if let Some(window) = self.window.as_ref() {
                window.set_ime_allowed(false);
            }
            self.ime_allowed_cached = false;
            self.ime_cursor_cached = (-1, -1);
        }
        self.sync_os_ime();
    }

    /// P1-F7-01: Idempotently clear all held keys, mining/shield-blocking, drag states,
    /// touch contacts, and IME preedit across focus loss, screen transitions, and app suspend.
    pub(crate) fn reset_all_held_inputs(&mut self) {
        self.keys.clear();
        self.touch.cancel_all();
        self.reset_mining();
        self.fp_arm.shield_blocking = false;
        self.active_slider_drag = None;
        self.vanilla_modals.advancements_dragging = false;
        self.inventory.cancel_quick_craft();
        self.ime_state.clear_preedit();
    }

    /// Clear all held keys, drag states, IME preedit, and cursor-grab flags on window focus loss.
    pub(crate) fn reset_input_on_focus_lost(&mut self) {
        self.window_focused = false;
        self.reset_all_held_inputs();
        self.cursor_grabbed = false;
        self.cursor_grab_confined = false;
        self.last_cursor_phys = None;
        self.skip_first_mouse_motion = false;
    }

    /// N41 (v210): Strictly disable OS IME during 3D gameplay so `WASD` never pops up a Pinyin
    /// candidate box, and enable IME + update `set_ime_cursor_area` whenever a text box is focused.
    pub(crate) fn sync_os_ime(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        // Modern management screens (`egui`) exclusively own OS IME state via `egui-winit`.
        if crate::ui::modern_ui::is_modern_management_screen(self.screen) {
            return;
        }
        let preedit_chars = self.ime_state.preedit.chars().count() as f32;
        let (should_allow, cursor_norm) = if self.vanilla_modals.sign_editor_open {
            let line_idx = self.vanilla_modals.sign_active_line.min(3);
            let chars =
                self.vanilla_modals.sign_lines[line_idx].chars().count() as f32 + preedit_chars;
            (
                true,
                (
                    0.42 + (chars * 0.008).min(0.22),
                    0.36 + line_idx as f32 * 0.055,
                ),
            )
        } else if self.vanilla_modals.book_open && self.vanilla_modals.book_editable {
            if self.vanilla_modals.book_signing {
                let chars = self.vanilla_modals.book_title.chars().count() as f32 + preedit_chars;
                (true, (0.42 + (chars * 0.008).min(0.18), 0.44))
            } else {
                let page_len = self
                    .vanilla_modals
                    .book_pages
                    .get(self.vanilla_modals.book_page_idx)
                    .map(|p| p.chars().count())
                    .unwrap_or(0) as f32
                    + preedit_chars;
                let row = (page_len / 22.0).floor().min(10.0);
                let col = page_len % 22.0;
                (true, (0.41 + (col * 0.007).min(0.18), 0.34 + row * 0.032))
            }
        } else if self.screen == ScreenState::Chat {
            let chars = (self.chat_editor.cursor() as f32 + preedit_chars).min(62.0);
            (true, (0.04 + (chars * 0.0075).min(0.55), 0.91))
        } else if self.screen == ScreenState::Anvil {
            let chars = self.vanilla_modals.anvil_rename.chars().count() as f32 + preedit_chars;
            (true, (0.44 + (chars * 0.007).min(0.24), 0.31))
        } else if self.screen == ScreenState::EditWorld {
            let chars = self.vanilla_modals.edit_world_name.chars().count() as f32 + preedit_chars;
            (true, (0.35 + (chars * 0.008).min(0.30), 0.44))
        } else if self.screen == ScreenState::CreateWorld {
            #[cfg(feature = "offline-sandbox")]
            {
                let (chars, y) = if self.create_world_seed_focused {
                    (
                        self.create_world_draft.seed.chars().count() as f32 + preedit_chars,
                        0.72,
                    )
                } else {
                    (
                        self.create_world_draft.display_name.chars().count() as f32 + preedit_chars,
                        0.32,
                    )
                };
                (true, (0.35 + (chars * 0.008).min(0.30), y))
            }
            #[cfg(not(feature = "offline-sandbox"))]
            {
                (false, (0.5, 0.5))
            }
        } else if matches!(
            self.screen,
            ScreenState::EditServer | ScreenState::DirectConnect
        ) {
            let (chars, y) =
                if self.screen == ScreenState::DirectConnect || self.server_form_addr_focused {
                    (
                        self.server_form_addr.chars().count() as f32 + preedit_chars,
                        0.56,
                    )
                } else {
                    (
                        self.server_form_name.chars().count() as f32 + preedit_chars,
                        0.36,
                    )
                };
            (true, (0.35 + (chars * 0.008).min(0.30), y))
        } else if self.screen == ScreenState::Language {
            let chars = self.language_search.chars().count() as f32 + preedit_chars;
            (true, (0.35 + (chars * 0.008).min(0.28), 0.20))
        } else {
            #[cfg(feature = "bedrock-experimental")]
            if matches!(
                self.screen,
                ScreenState::Inventory | ScreenState::CraftingTable
            ) && self.recipe_book.open
                && self.recipe_book.search_focused
            {
                let chars = self.recipe_book.search_query.chars().count() as f32;
                (true, (0.22 + (chars * 0.008).min(0.18), 0.28))
            } else {
                (false, (0.0, 0.0))
            }
            #[cfg(not(feature = "bedrock-experimental"))]
            (false, (0.0, 0.0))
        };

        if self.ime_allowed_cached != should_allow {
            window.set_ime_allowed(should_allow);
            self.ime_allowed_cached = should_allow;
            if !should_allow {
                self.ime_state.clear_preedit();
                self.ime_cursor_cached = (-1, -1);
            }
        }
        if should_allow {
            let sz = window.inner_size();
            let px = (cursor_norm.0.clamp(0.02, 0.94) * sz.width as f32) as i32;
            let py = (cursor_norm.1.clamp(0.04, 0.94) * sz.height as f32) as i32;
            if self.ime_cursor_cached != (px, py) {
                window.set_ime_cursor_area(
                    winit::dpi::PhysicalPosition::new(px, py),
                    winit::dpi::PhysicalSize::new(2, 26),
                );
                self.ime_cursor_cached = (px, py);
            }
        }
    }

    pub(crate) fn persist_settings(&mut self) {
        self.settings.fov_deg = self.fov_deg;
        self.settings.mouse_sens = self.mouse_sens;
        self.settings.shader_pack = self.shaders.active().id().to_owned();
        self.settings.upscaler = self.upscaler.id().to_owned();
        self.settings.bloom_enabled = self.bloom_enabled;
        self.settings.music_enabled = self.audio.music_enabled;
        self.settings.ui_theme = self.ui_theme.as_cfg_str().to_owned();
        self.settings.language = crate::i18n::active_lang_code();
        self.settings.save(&self.config_path);
        self.sync_client_information_to_server();
    }

    pub(crate) fn sync_client_information_to_server(&self) {
        if let Some(net) = &self.net {
            net.send_client_information(rc_proto::ClientInfoSettings {
                locale: self.settings.language.clone(),
                view_distance: self.settings.video.render_distance.clamp(2, 32),
                chat_mode: self.settings.video.chat_visibility.min(2),
                chat_colors: self.settings.video.chat_colors,
                displayed_skin_parts: self.settings.video.skin_layers_mask & 0x7F,
                main_hand_left: self.settings.controls.main_hand_left,
                enable_text_filtering: false,
                allow_server_listings: true,
                particle_status: self.settings.video.particles.min(2),
            });
        }
    }

    pub(crate) fn apply_active_shader(&mut self) {
        let label = self.shaders.active().display_name().to_owned();
        let pack_id = self.shaders.active().id().to_owned();
        let opt_vals = self.settings.shader_option_values(&pack_id);
        if let Some(renderer) = self.renderer.as_mut() {
            if let Err(err) = renderer.apply_shader_pack(self.shaders.active(), &opt_vals) {
                let fallback_label = self
                    .shaders
                    .record_fallback(&pack_id, &err)
                    .display_name()
                    .to_owned();
                log::warn!(
                    "[shaders] failed to load '{label}': {err}; rolled back to '{fallback_label}'"
                );
                self.set_toast(format!("光影加载失败，已回退至 {fallback_label}"));
                self.push_chat(format!("SHADER ERROR ({label}): {err} -> {fallback_label}"));
                return;
            }
        }
        self.persist_settings();
        self.set_toast(format!("Shader -> {label}"));
        self.push_chat(format!("SHADER PACK: {label}"));
    }

    pub(crate) fn spawn_loader(&mut self) {
        self.spawn_loader_with_options(true, false);
    }

    pub(crate) fn spawn_placeholder_loader(&mut self) {
        let (tx, rx) = mpsc::channel::<LoadMsg>();
        let assets_root = self.assets_root.clone();
        let blocks_json_override = self.launch.blocks_json_override.clone();
        std::thread::Builder::new()
            .name("rc-loader-placeholder".to_owned())
            .spawn(move || {
                let atlas = assets::VanillaAtlas::placeholder_atlas();
                let summary = format!(
                    "{} TILES ({}X{}) [PLACEHOLDER]",
                    atlas.total_tiles, atlas.width, atlas.height
                );
                let registry = load_registry_for_network(blocks_json_override.as_deref(), &atlas);
                let integrity_report = assets::source::IntegrityReport {
                    root: assets_root,
                    ..Default::default()
                };
                let _ = tx.send(LoadMsg::Done(Box::new(LoadDonePayload {
                    registry,
                    world: World::new(),
                    mesh_cache: HashMap::new(),
                    spawn_pos: SimVec3::new(0.0, 64.0, 0.0),
                    atlas,
                    panorama: None,
                    prepared_world_gpu: None,
                    item_registry_names: Vec::new(),
                    attribute_registry_names: Vec::new(),
                    menu_registry_names: Vec::new(),
                    mob_effect_registry_names: Vec::new(),
                    entity_type_registry_names: Vec::new(),
                    net: None,
                    summary,
                    integrity_report,
                    assets_updated: false,
                })));
            })
            .expect("spawn placeholder loader thread");
        self.loading = Some(LoadingState {
            rx,
            target_progress: 0.85,
            display_progress: 0.85,
            stage: "INIT GPU PIPELINES".to_owned(),
            detail: "正在以基础占位纹理初始化渲染管线...".to_owned(),
            ready_payload: None,
            init_gpu_pending: false,
            failed: false,
        });
    }

    pub(crate) fn spawn_loader_with_options(
        &mut self,
        allow_online_download: bool,
        allow_partial_local: bool,
    ) {
        let (tx, rx) = mpsc::channel::<LoadMsg>();
        let launch = self.launch.clone();
        let assets_root = self.assets_root.clone();
        let auth_store = self
            .config_path
            .with_file_name("rustcraft_auth_session.json");
        self.auth_worker.start_silent_refresh_on_boot(auth_store);
        let has_verified_license = self.has_verified_license_or_bypass();
        let gpu_init_ctx = self.renderer.as_ref().map(|r| r.world_init_context());
        let init_shader_opts = self
            .settings
            .shader_option_values(self.shaders.active().id());
        let init_world_wgsl = self
            .shaders
            .active()
            .world_wgsl_with_options(&init_shader_opts)
            .into_owned();
        let init_post_wgsl = self
            .shaders
            .active()
            .post_wgsl_with_options(&init_shader_opts)
            .into_owned();
        let init_shader_hash = rc_renderer::hash_shader_sources(
            &init_world_wgsl,
            &init_post_wgsl,
            &self.shaders.active().extra_post_passes(&init_shader_opts),
        );

        std::thread::Builder::new()
            .name("rc-loader".to_owned())
            .spawn(move || {
                let t_loader_start = Instant::now();
                let send = |progress: f32, stage: &str, detail: String| {
                    let _ = tx.send(LoadMsg::Progress {
                        progress,
                        stage: stage.to_owned(),
                        detail,
                        current: 0,
                        total: 0,
                        speed_mbps: 0.0,
                        eta_secs: None,
                    });
                };

                send(
                    0.02,
                    "CHECKING ASSETS",
                    "正在检测本地与启动器资源完整性...".to_owned(),
                );
                let (integrity_report, assets_updated) = if allow_online_download {
                    match assets::source::auto_download_missing_assets_with_metrics(
                        &assets_root,
                        has_verified_license,
                        |u| {
                            let _ = tx.send(LoadMsg::Progress {
                                progress: 0.02 + u.frac * 0.68,
                                stage: u.stage,
                                detail: u.detail,
                                current: u.current,
                                total: u.total,
                                speed_mbps: u.speed_mbps,
                                eta_secs: u.eta_secs,
                            });
                        },
                    ) {
                        Ok(sync) => {
                            let updated = sync.downloaded_client_jar
                                || sync.downloaded_server_jar
                                || sync.downloaded_sfx > 0
                                || sync.downloaded_music > 0;
                            if updated {
                                log::info!(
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
                            log::error!("[assets-sync] download failed: {err}");
                            let _ = tx.send(LoadMsg::Failed {
                                stage: "DOWNLOAD FAILED".to_owned(),
                                detail: err,
                            });
                            return;
                        }
                    }
                } else {
                    (
                        assets::source::verify_game_assets_integrity(&assets_root),
                        true,
                    )
                };

                let core_files_ok = integrity_report.textures_ok
                    && integrity_report.server_jar_ok
                    && integrity_report.music_ok;
                if !core_files_ok && !allow_partial_local && launch.jar_override.is_none() {
                    let _ = tx.send(LoadMsg::Failed {
                        stage: "DOWNLOAD FAILED".to_owned(),
                        detail: integrity_report.summary_line(),
                    });
                    return;
                }

                send(
                    0.74,
                    "LOADING TEXTURES",
                    "正在从客户端 JAR 载入原版材质、语言包与全景...".to_owned(),
                );
                if let Some(jar_lang_path) = assets::source::resolve_textures_jar(
                    &assets_root,
                    launch.jar_override.as_deref(),
                ) {
                    if jar_lang_path.is_file() {
                        let _ = i18n::overlay_from_zip(&jar_lang_path);
                    }
                }
                let t_atlas = Instant::now();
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
                log::info!(
                    "[assets] loaded {} block + {} item textures ({} tiles, {}x{}, {:.1} MB), panorama={} from {} (took {:.0}ms)",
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
                        .unwrap_or_else(|| "none".to_owned()),
                    t_atlas.elapsed().as_secs_f32() * 1000.0
                );

                let t_blocks = Instant::now();
                let ensured_blocks = {
                    let need_reports = !assets_root.join("blocks.json").is_file()
                        || !assets_root.join("registries.json").is_file();
                    if need_reports {
                        send(
                            0.89,
                            "GENERATING BLOCK REGISTRY",
                            "正在从服务端提取原版 26.4.1 方块与物品注册表 (仅首次)...".to_owned(),
                        );
                    }
                    assets::source::ensure_vanilla_blocks_json(&assets_root)
                };
                let resolved_blocks_json = platform::discover_blocks_json(
                    launch.blocks_json_override.as_deref(),
                )
                .or(ensured_blocks);
                let item_registry_names =
                    assets::source::load_vanilla_registry_table(&assets_root, "minecraft:item");
                let attribute_registry_names = assets::source::load_vanilla_registry_table(
                    &assets_root,
                    "minecraft:attribute",
                );
                let menu_registry_names =
                    assets::source::load_vanilla_registry_table(&assets_root, "minecraft:menu");
                let mob_effect_registry_names = assets::source::load_vanilla_registry_table(
                    &assets_root,
                    "minecraft:mob_effect",
                );
                let entity_type_registry_names = assets::source::load_vanilla_registry_table(
                    &assets_root,
                    "minecraft:entity_type",
                );
                log::info!(
                    "[loader] blocks.json & registries.json resolved in {:.0}ms -> items={}, attributes={}, menus={}, effects={}, entities={}",
                    t_blocks.elapsed().as_secs_f32() * 1000.0,
                    item_registry_names.len(),
                    attribute_registry_names.len(),
                    menu_registry_names.len(),
                    mob_effect_registry_names.len(),
                    entity_type_registry_names.len()
                );

                let t_reg = Instant::now();
                let registry = load_registry_for_network(resolved_blocks_json.as_deref(), &atlas);
                log::info!(
                    "[loader] block registry built in {:.0}ms",
                    t_reg.elapsed().as_secs_f32() * 1000.0
                );

                send(
                    0.92,
                    "INIT GPU PIPELINES",
                    "正在后台编译着色器管线与上传材质图集...".to_owned(),
                );
                let prepared_world_gpu = gpu_init_ctx.as_ref().map(|ctx| {
                    GpuRenderer::build_world_gpu_offthread(
                        ctx,
                        &atlas,
                        &init_world_wgsl,
                        &init_post_wgsl,
                        init_shader_hash,
                    )
                });
                log::info!(
                    "[loader] background startup pipeline finished in {:.0}ms total",
                    t_loader_start.elapsed().as_secs_f32() * 1000.0
                );

                if let LaunchMode::Connect {
                    host,
                    port,
                    username,
                    protocol_version,
                } = launch.mode
                {
                    send(0.96, "CONNECTING SERVER", format!("{host}:{port}"));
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
                        prepared_world_gpu,
                        item_registry_names,
                        attribute_registry_names,
                        menu_registry_names,
                        mob_effect_registry_names,
                        entity_type_registry_names,
                        net: Some(net),
                        summary: atlas_summary,
                        integrity_report,
                        assets_updated,
                    })));
                    return;
                }

                // Pure Vanilla entry: ZERO built-in mini/demo world!
                // Opens Main Menu directly with official Mojang panorama; worlds are created & run by local Java server.
                send(0.98, "READY", atlas_summary.clone());
                let _ = tx.send(LoadMsg::Done(Box::new(LoadDonePayload {
                    registry,
                    world: World::new(),
                    mesh_cache: HashMap::new(),
                    spawn_pos: SimVec3::new(0.0, 64.0, 0.0),
                    atlas,
                    panorama,
                    prepared_world_gpu,
                    item_registry_names,
                    attribute_registry_names,
                    menu_registry_names,
                    mob_effect_registry_names,
                    entity_type_registry_names,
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
            detail: format!(
                "PLATFORM {} | 正在检测统一资源目录 assets/",
                platform::platform_label()
            ),
            ready_payload: None,
            init_gpu_pending: false,
            failed: false,
        });
    }

    /// Verify unified `assets/` file integrity and launch a Singleplayer world bound directly
    /// to the local Java Minecraft server backend (`assets/server/server.jar`) on a background thread
    /// so clicking "Play World" never freezes the UI main thread.
    #[cfg(feature = "offline-sandbox")]
    pub(crate) fn launch_local_java_world(&mut self, world_cfg: local_server::LocalWorldConfig) {
        self.stop_local_singleplayer_backend();
        self.local_server_boot_rx = None;
        self.local_server_bind_retries = 0;
        self.pending_local_world_cfg = Some(world_cfg.clone());
        self.world = World::new();
        self.mesh_cache.clear();
        self.pending_bulk_net.clear();
        self.net_pkt_prev = (0, 0);
        self.net_rx_pps = 0.0;
        self.net_tx_pps = 0.0;
        self.section_biomes.clear();
        self.atmosphere_initialized = false;
        self.last_atmo_block = None;
        self.cached_atmo_target = None;
        self.screen = ScreenState::ConnectingLocalServer;
        self.set_cursor_grab(false);

        let assets_root = self.assets_root.clone();
        let render_dist = self.settings.video.render_distance as u32;
        let cfg_for_thread = world_cfg.clone();
        let (tx, rx) = mpsc::channel();
        self.local_server_boot_rx = Some(rx);
        let msg = format!("正在启动本地 Java 服务端 -> 世界: {}", world_cfg.display_name);
        self.set_toast(msg.clone());
        self.push_chat(msg);

        let _ = std::thread::Builder::new()
            .name("rc-local-server-boot".to_owned())
            .spawn(move || {
                let res = local_server::LocalJavaServer::start_world_with_view_distance(
                    &assets_root,
                    &cfg_for_thread,
                    render_dist,
                );
                let _ = tx.send((cfg_for_thread, res));
            });
    }

    #[cfg(feature = "offline-sandbox")]
    #[allow(dead_code)]
    pub(crate) fn launch_builtin_local_world(
        &mut self,
        world_cfg: &local_server::LocalWorldConfig,
    ) {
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
        self.edition_state
            .notices
            .retain(|n| !n.body.contains("正在启动本地 Java 服务端"));
        self.chat_history
            .retain(|entry| !entry.text.contains("正在启动本地 Java 服务端"));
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
    /// P0-F10-01: Reset all world-scoped transient state shared across dimension switches,
    /// server transfers, and disconnects (audio loops, remote containers, cursor_item, weather,
    /// entities, block entities, particles, predictions, meshing queue, and renderer caches).
    pub(crate) fn reset_transient_world_state(&mut self, clear_hud_state: bool) {
        self.cancel_all_queued_mesh_tasks();
        self.pending_bulk_net.clear();
        self.world.clear();
        self.mesh_cache.clear();
        self.section_biomes.clear();
        self.block_entities.clear();
        self.entities.clear();
        self.remote_block_cracks.clear();
        self.block_predictions.clear();

        let max_particles = self.particles.max_particles;
        self.particles = crate::particles::ParticleStore::new();
        self.particles.max_particles = max_particles;

        self.weather = crate::weather::WeatherState::default();
        self.atmosphere_initialized = false;
        self.last_water_sort_block = None;
        self.mining_held = false;
        self.mining_target = None;
        self.mining_elapsed = 0.0;
        self.fp_arm.shield_blocking = false;
        self.riding_vehicle_id = None;
        self.riding_vehicle_vel = rc_sim::Vec3::default();
        self.horse_jump_charge = 0.0;
        self.horse_jump_charging = false;

        self.inventory.active_container = None;
        self.inventory.cursor_item = None;
        self.inventory.cancel_quick_craft();
        self.audio.stop_all_world_loops();
        self.world_border = Default::default();
        self.subtitles = Default::default();

        if clear_hud_state {
            self.mp_hud.clear_server_state();
            self.chat_suggestions.clear();
            self.chat_suggestion_idx = 0;
            self.vanilla_modals.resource_pack_prompt = None;
            crate::net_dispatch::PLAYER_INVENTORY_STATE_ID.store(0, std::sync::atomic::Ordering::Release);
            self.remote_window_state_id = 0;
            self.net_cache.clear();
        }
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.clear_world_cache();
        }
    }

    pub(crate) fn clear_session_data(&mut self, keep_cookies: bool) {
        let had_pack = self.net_cache.active_server_pack.take().is_some();
        self.reset_transient_world_state(true);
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
        // GPU world cache already cleared by `reset_transient_world_state(true)`.
        if had_pack {
            self.spawn_async_atlas_reload(None, None, "已恢复默认原版材质包".to_owned());
        }
    }

    pub(crate) fn spawn_async_atlas_reload(
        &mut self,
        pack_path: Option<PathBuf>,
        server_pack_uuid: Option<[u8; 16]>,
        toast: String,
    ) {
        if server_pack_uuid.is_some() {
            self.active_server_pack_path = pack_path.clone();
        }
        let server_pack = pack_path.or_else(|| self.active_server_pack_path.clone());
        let rp_dir = self.resource_packs_dir();
        let scanned = if self.scanned_resource_packs.is_empty() {
            assets::scan_resource_packs_dir(&rp_dir)
        } else {
            self.scanned_resource_packs.clone()
        };
        let user_pack_paths: Vec<PathBuf> = self
            .settings
            .selected_resource_packs
            .iter()
            .filter_map(|id| {
                scanned
                    .iter()
                    .find(|p| &p.id == id)
                    .map(|p| p.path.clone())
                    .or_else(|| {
                        let cand = rp_dir.join(id);
                        cand.exists().then_some(cand)
                    })
            })
            .collect();
        let (tx, rx) = mpsc::channel();
        self.atlas_reload_rx = Some(rx);
        let reg_snapshot = self.registry.clone();
        let jar_override = self.launch.jar_override.clone();
        let _ = std::thread::Builder::new()
            .name("rc-atlas-reload".to_owned())
            .spawn(move || {
                let atlas = assets::load_vanilla_atlas_with_packs_and_jar(
                    jar_override.as_deref(),
                    server_pack.as_deref(),
                    &user_pack_paths,
                    &scanned,
                );
                let compiled_models = atlas.build_compiled_block_models(&reg_snapshot);
                let _ = tx.send((atlas, compiled_models, server_pack_uuid, toast));
            });
    }

    /// Gracefully stop the local Java singleplayer server (`stop\n`) and disconnect NetBridge.
    pub(crate) fn stop_local_singleplayer_backend(&mut self) {
        self.pending_local_connect = None;
        self.vanilla_modals.lan_active_port = None;
        #[cfg(feature = "offline-sandbox")]
        if let Some(mut srv) = self.local_server.take() {
            self.set_toast("正在保存世界...");
            log::info!("[local-server] saving & stopping local Java singleplayer backend...");
            srv.stop();
        }
        self.net = None;
        self.net_protocol = None;
        self.clear_session_data(false);
    }

    /// N43 (v212): Center cursor inside window (used on Confined fallback and menu/inventory release).
    pub(crate) fn center_cursor_in_window(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let sz = window.inner_size();
        if sz.width > 0 && sz.height > 0 {
            let cx = sz.width as f64 * 0.5;
            let cy = sz.height as f64 * 0.5;
            let _ = window.set_cursor_position(winit::dpi::PhysicalPosition::new(cx, cy));
            self.last_cursor_phys = Some((cx, cy));
            self.cursor_ndc = (0.0, 0.0);
        }
    }

    pub(crate) fn set_cursor_grab(&mut self, grab: bool) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        if grab {
            let was_grabbed = self.cursor_grabbed;
            if window.set_cursor_grab(CursorGrabMode::Locked).is_ok() {
                window.set_cursor_visible(false);
                self.cursor_grabbed = true;
                self.cursor_grab_confined = false;
                self.last_cursor_phys = None;
                if !was_grabbed {
                    self.skip_first_mouse_motion = true;
                }
            } else if window.set_cursor_grab(CursorGrabMode::Confined).is_ok() {
                window.set_cursor_visible(false);
                self.cursor_grabbed = true;
                self.cursor_grab_confined = true;
                self.center_cursor_in_window();
                if !was_grabbed {
                    self.skip_first_mouse_motion = true;
                }
            }
        } else {
            // Track D1 anti-regression: never force-center the cursor when releasing grab
            // (opening menus, clicking UI buttons, or losing window focus).
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            self.cursor_grabbed = false;
            self.cursor_grab_confined = false;
        }
    }

    /// N46 (v215): Instant borderless fullscreen toggle (`F11`) + persist window state to `settings.json`.
    pub(crate) fn toggle_fullscreen(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let currently_fs = window.fullscreen().is_some();
        if currently_fs {
            window.set_fullscreen(None);
            self.settings.window_fullscreen = false;
        } else {
            // Save windowed geometry before entering borderless fullscreen
            if !window.is_maximized() {
                let sz = window.inner_size();
                if sz.width >= 320 && sz.height >= 240 {
                    self.settings.window_width = sz.width;
                    self.settings.window_height = sz.height;
                }
                if let Ok(pos) = window.outer_position() {
                    self.settings.window_x = Some(pos.x);
                    self.settings.window_y = Some(pos.y);
                }
            }
            window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
            self.settings.window_fullscreen = true;
        }
        self.persist_settings();
    }

    /// N46 (v215): Snapshot current window geometry/maximized/fullscreen state into settings & persist.
    pub(crate) fn capture_window_state(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let is_fs = window.fullscreen().is_some();
        let is_max = window.is_maximized();
        self.settings.window_fullscreen = is_fs;
        self.settings.window_maximized = is_max;
        if !is_fs && !is_max {
            let sz = window.inner_size();
            if sz.width >= 320 && sz.height >= 240 {
                self.settings.window_width = sz.width;
                self.settings.window_height = sz.height;
            }
            if let Ok(pos) = window.outer_position() {
                self.settings.window_x = Some(pos.x);
                self.settings.window_y = Some(pos.y);
            }
        }
    }

    pub(crate) fn save_world(&mut self) {
        #[cfg(feature = "offline-sandbox")]
        {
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
        #[cfg(not(feature = "offline-sandbox"))]
        {
            self.set_toast("纯前端模式由服务端负责存档保存");
        }
    }

    pub(crate) fn load_world(&mut self) {
        #[cfg(feature = "offline-sandbox")]
        {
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
        #[cfg(not(feature = "offline-sandbox"))]
        {
            self.set_toast("纯前端模式不支持本地离线读档");
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes()
            .with_title(format!("Minecraft {}", rc_data::VANILLA_VERSION))
            .with_window_icon(build_grass_block_window_icon())
            .with_inner_size(winit::dpi::PhysicalSize::new(
                self.settings.window_width.clamp(320, 7680),
                self.settings.window_height.clamp(240, 4320),
            ))
            .with_min_inner_size(winit::dpi::LogicalSize::new(320.0, 240.0))
            .with_maximized(self.settings.window_maximized);
        if let (Some(wx), Some(wy)) = (self.settings.window_x, self.settings.window_y) {
            attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(wx, wy));
        }
        if self.settings.window_fullscreen {
            attrs = attrs.with_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        }
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(err) => {
                let msg = format!("failed to create application window: {err}");
                log::error!("[lifecycle] {msg}");
                platform::log_blackbox("ERROR", &msg);
                event_loop.exit();
                return;
            }
        };
        let base_dir = self
            .save_path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        platform::install_crash_panic_hook(&base_dir);
        let backend_req = self
            .launch
            .backend_override
            .as_deref()
            .or(self.settings.backend_override.as_deref());
        platform::log_blackbox(
            "INFO",
            &format!(
                "Lifecycle resumed: window={}x{}, backend_override={}",
                self.settings.window_width,
                self.settings.window_height,
                backend_req.unwrap_or("auto")
            ),
        );
        let mut renderer = match GpuRenderer::try_new_splash(window.clone(), backend_req) {
            Ok(r) => r,
            Err(err) => {
                log::error!("[lifecycle] GPU initialization failed: {err}");
                platform::log_blackbox("ERROR", &format!("GPU initialization failed: {err}"));
                event_loop.exit();
                return;
            }
        };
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
        self.reset_all_held_inputs();
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if self.cursor_grabbed
            && self.screen == ScreenState::InGame
            && self.settings.controls.raw_input
        {
            if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
                if self.skip_first_mouse_motion {
                    self.skip_first_mouse_motion = false;
                    return;
                }
                let zoom = self.camera.spyglass_sensitivity_scale();
                let (dyaw, dpitch) = camera::mojang_mouse_delta_radians(
                    dx,
                    dy,
                    self.mouse_sens,
                    self.settings.controls.invert_mouse,
                    zoom,
                );
                self.camera.apply_look_delta(dyaw, dpitch);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                platform::log_blackbox(
                    "INFO",
                    "Lifecycle CloseRequested: persisting settings and exiting cleanly",
                );
                self.capture_window_state();
                self.persist_settings();
                event_loop.exit();
            }
            WindowEvent::Moved(pos) => {
                if let Some(w) = self.window.as_ref() {
                    if w.fullscreen().is_none() && !w.is_maximized() {
                        self.settings.window_x = Some(pos.x);
                        self.settings.window_y = Some(pos.y);
                    }
                }
            }
            WindowEvent::Focused(focused) => {
                if crate::ui::modern_ui::is_modern_management_screen(self.screen) {
                    if let (Some(w), Some(r)) = (self.window.as_ref(), self.renderer.as_mut()) {
                        let _ = r.on_modern_ui_event(w, &WindowEvent::Focused(focused));
                    }
                }
                if focused {
                    self.window_focused = true;
                } else {
                    if let Some(w) = self.window.as_ref() {
                        let _ = w.set_cursor_grab(CursorGrabMode::None);
                        w.set_cursor_visible(true);
                    }
                    self.reset_input_on_focus_lost();
                }
            }
            WindowEvent::Resized(new_size) => {
                let ev_t0 = Instant::now();
                self.window_minimized = new_size.width == 0 || new_size.height == 0;
                if new_size.width > 0 && new_size.height > 0 {
                    crate::ui::theme::set_active_gui_viewport(
                        new_size.width,
                        new_size.height,
                        self.settings.video.gui_scale,
                    );
                    self.capture_window_state();
                }
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(new_size.width, new_size.height);
                }
                if crate::ui::modern_ui::is_modern_management_screen(self.screen) {
                    if let (Some(w), Some(r)) = (self.window.as_ref(), self.renderer.as_mut()) {
                        let _ = r.on_modern_ui_event(w, &WindowEvent::Resized(new_size));
                    }
                }
                let ev_ms = ev_t0.elapsed().as_secs_f32() * 1000.0;
                if ev_ms >= 100.0 {
                    log::warn!(
                        "[stall] WindowEvent::Resized({}x{}) took {:.1}ms (loading={})",
                        new_size.width,
                        new_size.height,
                        ev_ms,
                        self.loading.is_some()
                    );
                }
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                inner_size_writer,
            } => {
                // N48 (v217): Real-time macOS Retina / Windows HiDPI reconfiguration for Surface/Depth/HDR/Bloom/GUI
                platform::log_blackbox(
                    "INFO",
                    &format!("Window scale factor changed to {scale_factor:.2}"),
                );
                if let Some(w) = self.window.as_ref() {
                    let sz = w.inner_size();
                    if sz.width > 0 && sz.height > 0 {
                        crate::ui::theme::set_active_gui_viewport(
                            sz.width,
                            sz.height,
                            self.settings.video.gui_scale,
                        );
                        if let Some(renderer) = self.renderer.as_mut() {
                            renderer.resize(sz.width, sz.height);
                        }
                    }
                    if crate::ui::modern_ui::is_modern_management_screen(self.screen) {
                        if let Some(r) = self.renderer.as_mut() {
                            let ev = WindowEvent::ScaleFactorChanged {
                                scale_factor,
                                inner_size_writer,
                            };
                            let _ = r.on_modern_ui_event(w, &ev);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => self.handle_redraw_requested(event_loop),
            other => {
                if crate::ui::modern_ui::is_modern_management_screen(self.screen) {
                    let consumed_by_egui = if let (Some(w), Some(r)) =
                        (self.window.as_ref(), self.renderer.as_mut())
                    {
                        r.on_modern_ui_event(w, &other)
                    } else {
                        false
                    };
                    // Always clear key/drag state on release even while in modern UI.
                    match &other {
                        WindowEvent::KeyboardInput { event, .. }
                            if event.state == ElementState::Released =>
                        {
                            if let PhysicalKey::Code(code) = event.physical_key {
                                self.keys.remove(&code);
                            }
                        }
                        WindowEvent::MouseInput {
                            state: ElementState::Released,
                            ..
                        } => {
                            self.active_slider_drag = None;
                            self.vanilla_modals.advancements_dragging = false;
                        }
                        _ => {}
                    }
                    if consumed_by_egui || should_block_modern_ui_event(&other) {
                        return;
                    }
                }
                self.handle_input_event(event_loop, other);
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if crate::ui::modern_ui::is_modern_management_screen(self.screen) {
            let needs_periodic_poll = self.loading.is_some()
                || (self.screen == ScreenState::AssetSetupWizard
                    && !self.vanilla_modals.wizard_failed);
            if needs_periodic_poll {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                    Instant::now() + std::time::Duration::from_millis(50),
                ));
                if self.last_frame.elapsed() >= std::time::Duration::from_millis(50) {
                    if let Some(w) = self.window.as_ref() {
                        w.request_redraw();
                    }
                }
            } else {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            }
            return;
        }
        if self.loading.is_some() {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                Instant::now() + std::time::Duration::from_millis(16),
            ));
            if self.last_frame.elapsed() >= std::time::Duration::from_millis(16) {
                if let Some(w) = self.window.as_ref() {
                    w.request_redraw();
                }
            }
            return;
        }
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }
}

/// Procedurally render a crisp 32x32 isometric grass-block window & taskbar icon.
fn build_grass_block_window_icon() -> Option<winit::window::Icon> {
    const W: usize = 32;
    const H: usize = 32;
    let mut out = vec![0u8; W * H * 4];
    let cx = (W as f32) * 0.5;
    let cy = (H as f32) * 0.5;
    let half_w = (W as f32) * 0.44;
    let half_h = half_w * 0.52;
    let side_h = half_w * 0.96;
    let hash2 = |x: i32, y: i32| -> u32 {
        let mut v = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263);
        v = (v ^ (v >> 13)).wrapping_mul(1274126177);
        v ^ (v >> 16)
    };
    for py in 0..H {
        for px in 0..W {
            let x = px as f32 + 0.5 - cx;
            let y = py as f32 + 0.5 - (cy - side_h * 0.48);
            let ty = y - half_h;
            if x.abs() / half_w + ty.abs() / half_h <= 1.0 {
                let u = ((x / half_w + ty / half_h) * 0.5 + 0.5).clamp(0.0, 0.999);
                let v = ((ty / half_h - x / half_w) * 0.5 + 0.5).clamp(0.0, 0.999);
                let n = (hash2((u * 8.0) as i32, (v * 8.0) as i32) & 31) as i32 - 16;
                let i = (py * W + px) * 4;
                out[i] = (106 + n).clamp(72, 142) as u8;
                out[i + 1] = (176 + n).clamp(138, 212) as u8;
                out[i + 2] = (62 + n / 2).clamp(40, 88) as u8;
                out[i + 3] = 255;
            } else if x.abs() <= half_w {
                let is_left = x < 0.0;
                let fx = x.abs() / half_w;
                let top_edge = half_h * (2.0 - fx);
                let bot_edge = top_edge + side_h;
                if y >= top_edge && y <= bot_edge {
                    let v = ((y - top_edge) / side_h).clamp(0.0, 0.999);
                    let tx = (fx * 8.0) as i32;
                    let ty_px = (v * 8.0) as i32;
                    let overhang = 0.22
                        + ((hash2(tx + if is_left { 11 } else { 29 }, 3) & 7) as f32) * 0.025;
                    let shade = if is_left { 0.84_f32 } else { 0.66_f32 };
                    let n = (hash2(tx + if is_left { 0 } else { 17 }, ty_px) & 31) as i32 - 16;
                    let (br, bg, bb) = if v < overhang {
                        (
                            (96 + n).clamp(64, 132) as f32,
                            (164 + n).clamp(124, 198) as f32,
                            (54 + n / 2).clamp(36, 78) as f32,
                        )
                    } else {
                        (
                            (134 + n).clamp(92, 166) as f32,
                            (96 + n).clamp(64, 124) as f32,
                            (67 + n / 2).clamp(44, 92) as f32,
                        )
                    };
                    let i = (py * W + px) * 4;
                    out[i] = (br * shade) as u8;
                    out[i + 1] = (bg * shade) as u8;
                    out[i + 2] = (bb * shade) as u8;
                    out[i + 3] = 255;
                }
            }
        }
    }
    winit::window::Icon::from_rgba(out, W as u32, H as u32).ok()
}

#[cfg(test)]
mod focus_tests {
    use super::*;

    #[test]
    fn focus_lost_resets_keys_drags_preedit_and_cursor_grab() {
        let mut app = App::new_loading(LaunchConfig {
            mode: LaunchMode::LocalDemo,
            jar_override: None,
            blocks_json_override: None,
            backend_override: None,
        });
        app.window_focused = true;
        app.keys.insert(KeyCode::KeyW);
        app.keys.insert(KeyCode::Space);
        app.cursor_grabbed = true;
        app.cursor_grab_confined = true;
        app.last_cursor_phys = Some((100.0, 200.0));
        app.active_slider_drag = Some(ActiveSliderDrag {
            target: SliderDragTarget::Audio(0),
            track_x0: -0.2,
            track_x1: 0.2,
        });
        app.vanilla_modals.advancements_dragging = true;
        app.inventory.quick_craft.active = true;
        app.inventory.quick_craft.slots.push(36);
        app.ime_state.preedit = "nihao".to_owned();

        app.reset_input_on_focus_lost();

        assert!(!app.window_focused);
        assert!(app.keys.is_empty());
        assert!(!app.cursor_grabbed);
        assert!(!app.cursor_grab_confined);
        assert_eq!(app.last_cursor_phys, None);
        assert!(app.active_slider_drag.is_none());
        assert!(!app.vanilla_modals.advancements_dragging);
        assert!(!app.inventory.quick_craft.active);
        assert!(app.inventory.quick_craft.slots.is_empty());
        assert!(app.ime_state.preedit.is_empty());
    }
}

/// Returns `true` when a `WindowEvent` is an interactive pointer/wheel/keyboard event
/// that must never penetrate from a modern `egui` management screen into game/vanilla UI input.
pub(crate) fn should_block_modern_ui_event(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::MouseWheel { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::KeyboardInput { .. }
    )
}

#[cfg(test)]
mod modern_ui_input_isolation_tests {
    use super::should_block_modern_ui_event;
    use winit::event::{MouseScrollDelta, TouchPhase, WindowEvent};

    #[test]
    fn modern_ui_blocks_pointer_and_wheel_passthrough() {
        let wheel = WindowEvent::MouseWheel {
            device_id: winit::event::DeviceId::dummy(),
            delta: MouseScrollDelta::LineDelta(0.0, 1.0),
            phase: TouchPhase::Moved,
        };
        assert!(should_block_modern_ui_event(&wheel));

        let moved = WindowEvent::CursorMoved {
            device_id: winit::event::DeviceId::dummy(),
            position: winit::dpi::PhysicalPosition::new(100.0, 200.0),
        };
        assert!(should_block_modern_ui_event(&moved));

        // Window lifecycle events (e.g., Focused, CloseRequested) must NOT be blocked.
        assert!(!should_block_modern_ui_event(&WindowEvent::Focused(false)));
        assert!(!should_block_modern_ui_event(&WindowEvent::CloseRequested));
    }
}
