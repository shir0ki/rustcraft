//! 20Hz fixed-tick orchestration, loader/local-server polling, atmosphere interpolation & chat/command execution.

use crate::*;

impl App {
    pub(crate) fn refresh_server_pings(&mut self) {
        let targets: Vec<(usize, String, Option<u16>, rc_proto::ServerEdition)> = self
            .settings
            .servers
            .iter()
            .enumerate()
            .take(4)
            .map(|(i, s)| {
                let (h, p) = commands::parse_host_port_explicit(&s.address);
                (i, h.to_owned(), p, s.edition)
            })
            .collect();
        self.server_pinger.ping_all(targets);
    }

    pub(crate) fn poll_loader(&mut self, dt: f32) {
        let mut finalize_msg: Option<LoadMsg> = None;
        if let Some(ls) = self.loading.as_mut() {
            while let Ok(msg) = ls.rx.try_recv() {
                match msg {
                    LoadMsg::Progress {
                        progress,
                        stage,
                        detail,
                        current,
                        total,
                        speed_mbps,
                        eta_secs,
                    } => {
                        if progress > ls.target_progress {
                            ls.target_progress = progress;
                        }
                        ls.stage = stage.clone();
                        ls.detail = detail.clone();
                        self.modern_startup_state.progress = progress.clamp(0.0, 1.0);
                        self.modern_startup_state.downloading = true;
                        self.modern_startup_state.status_text = format!("{stage}: {detail}");
                        self.vanilla_modals.wizard_progress = progress;
                        self.vanilla_modals.wizard_stage = stage;
                        self.vanilla_modals.wizard_detail = detail;
                        self.vanilla_modals.wizard_current = current;
                        self.vanilla_modals.wizard_total = total;
                        self.vanilla_modals.wizard_speed_mbps = speed_mbps;
                        self.vanilla_modals.wizard_eta_secs = eta_secs;
                        self.vanilla_modals.wizard_failed = false;
                    }
                    LoadMsg::Failed { stage, detail } => {
                        ls.stage = stage.clone();
                        ls.detail = detail.clone();
                        ls.failed = true;
                        ls.init_gpu_pending = false;
                        ls.ready_payload = None;
                        self.modern_startup_state.downloading = false;
                        self.modern_startup_state.status_text = format!("{stage}: {detail}");
                        self.vanilla_modals.wizard_stage = stage;
                        self.vanilla_modals.wizard_detail = detail.clone();
                        self.vanilla_modals.wizard_failed = true;
                        self.vanilla_modals.wizard_error = Some(detail);
                        self.screen = ScreenState::AssetSetupWizard;
                    }
                    done @ LoadMsg::Done(_) => {
                        ls.target_progress = 0.92;
                        ls.stage = "INIT GPU PIPELINES".to_owned();
                        ls.ready_payload = Some(done);
                        ls.init_gpu_pending = true;
                        self.modern_startup_state.progress = 1.0;
                        self.modern_startup_state.downloading = false;
                    }
                }
            }

            let lerp_rate = (dt * 7.5).min(1.0);
            ls.display_progress += (ls.target_progress - ls.display_progress) * lerp_rate;

            if (ls.init_gpu_pending && ls.display_progress >= 0.80)
                || (ls.ready_payload.is_some() && ls.display_progress >= 0.88)
            {
                finalize_msg = ls.ready_payload.take();
            } else if ls.init_gpu_pending {
                ls.display_progress = (ls.display_progress + dt * 1.4).min(0.92);
                if ls.display_progress >= 0.86 {
                    finalize_msg = ls.ready_payload.take();
                }
            }
        }

        if let Some(LoadMsg::Done(payload)) = finalize_msg {
            let finalize_t0 = Instant::now();
            let LoadDonePayload {
                registry,
                world,
                mesh_cache,
                spawn_pos,
                atlas,
                panorama,
                prepared_world_gpu,
                item_registry_names,
                attribute_registry_names,
                menu_registry_names,
                mob_effect_registry_names,
                entity_type_registry_names,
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
                log::info!(
                    "[audio] reloaded after auto-download -> {} vanilla SFX + {} music tracks",
                    new_audio.sfx_count,
                    new_audio.music_tracks.len()
                );
                self.audio = new_audio;
            }
            let mut registry = registry;
            self.item_model_atlas = atlas.metadata_snapshot();
            self.grass_colormap = atlas.env_textures.grass_biome_colormap();
            self.foliage_colormap = atlas.env_textures.foliage_biome_colormap();
            self.dry_foliage_colormap = atlas.env_textures.dry_foliage_biome_colormap();
            registry.bind_vanilla_tiles(|k| atlas.tile_index.get(k).copied());
            self.inventory.bind_atlas(&atlas, &registry);
            if !item_registry_names.is_empty() {
                self.inventory
                    .sync_item_registry(item_registry_names, Some(&atlas), Some(&registry));
            }
            if !attribute_registry_names.is_empty() {
                self.registry_store.register_registry_entries(
                    "minecraft:attribute".to_owned(),
                    attribute_registry_names,
                );
            }
            if !menu_registry_names.is_empty() {
                self.registry_store.register_registry_entries(
                    "minecraft:menu".to_owned(),
                    menu_registry_names,
                );
            }
            if !mob_effect_registry_names.is_empty() {
                self.registry_store.register_registry_entries(
                    "minecraft:mob_effect".to_owned(),
                    mob_effect_registry_names,
                );
            }
            if !entity_type_registry_names.is_empty() {
                self.registry_store.register_registry_entries(
                    "minecraft:entity_type".to_owned(),
                    entity_type_registry_names,
                );
            }
            self.ranged_tiles = atlas.ranged_weapon_tiles();
            self.dynamic_item_tiles = atlas.dynamic_item_tiles();
            self.world_spawn_pos = [spawn_pos.x as f32, spawn_pos.y as f32, spawn_pos.z as f32];
            self.registry = registry;
            self.invalidate_registry_arc();
            let active_lang = crate::i18n::active_lang_code();
            let _ = crate::i18n::reload_global_vanilla_base(&self.assets_root, &active_lang);
            let _ = self.i18n.reload_vanilla_base(&self.assets_root, &active_lang);
            self.rebuild_biome_tint_palette();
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
                #[cfg(feature = "offline-sandbox")]
                {
                    self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                }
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
                if let Some(prepared) = prepared_world_gpu {
                    renderer.install_prepared_world(prepared, init_meshes);
                } else {
                    let init_shader_opts = self
                        .settings
                        .shader_option_values(self.shaders.active().id());
                    renderer.finish_world_init(
                        &atlas,
                        init_meshes,
                        self.shaders.active(),
                        &init_shader_opts,
                    );
                }
                log::info!(
                    "[loader] main-thread finalize completed in {:.1}ms",
                    finalize_t0.elapsed().as_secs_f32() * 1000.0
                );
                log::info!(
                    "[upscale] mode={}, backend={}",
                    self.upscaler.label(),
                    detect_vendor_upscaler_hint(&renderer.adapter_name)
                );
                log::info!(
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
                w.set_title(&format!("Minecraft {}", rc_data::VANILLA_VERSION));
            }
        }
    }

    /// N21 (v190): Refresh Brigadier command suggestions (local root pre-filter + debounced C2S `CommandSuggest`)
    /// or online player names when pressing Tab without a `/` prefix.
    pub(crate) fn refresh_chat_suggestions(&mut self, immediate_net: bool) {
        if !immediate_net && !self.settings.video.command_suggestions {
            self.chat_suggestions.clear();
            self.chat_suggest_debounce_deadline = None;
            return;
        }
        let online_players = self.mp_hud.matching_player_names("");
        if self.chat_input.starts_with('/') {
            let local_matches =
                crate::ui::multiplayer_hud::build_local_command_and_player_suggestions(
                    &self.chat_input,
                    &self.brigadier_root_commands,
                    &online_players,
                    self.net.is_none(),
                );
            self.chat_suggestions = local_matches;
            self.chat_suggestion_idx = 0;
            if let Some(net) = self.net.as_ref() {
                if self.edition_state.edition == rc_proto::ServerEdition::Java {
                    if immediate_net {
                        self.chat_suggest_debounce_deadline = None;
                        self.chat_suggest_seq = self.chat_suggest_seq.wrapping_add(1);
                        net.send_command_suggest(self.chat_suggest_seq, self.chat_input.clone());
                    } else {
                        self.chat_suggest_debounce_deadline =
                            Some(Instant::now() + std::time::Duration::from_millis(80));
                    }
                }
            }
        } else if immediate_net {
            // Non-command Tab press: autocomplete online player names from Tab list
            self.chat_suggestions =
                crate::ui::multiplayer_hud::build_local_command_and_player_suggestions(
                    &self.chat_input,
                    &self.brigadier_root_commands,
                    &online_players,
                    self.net.is_none(),
                );
            self.chat_suggestion_idx = 0;
        } else {
            self.chat_suggestions.clear();
            self.chat_suggest_debounce_deadline = None;
        }
    }

    pub(crate) fn execute_chat_line(&mut self, line: String) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        // N21 (v190): In multiplayer / Sidecar mode, only `/rc_shader` and `/rc_upscaler` stay local;
        // all vanilla commands are sent 100% directly to the server via C2S `ChatCommand`.
        if let Some(client_cmd) = commands::parse_client_only_command(trimmed) {
            match client_cmd {
                CommandAction::SelectShader(opt_id) => {
                    let changed = match opt_id {
                        Some(id) => {
                            if self.shaders.select_by_id(&id).is_some() {
                                true
                            } else {
                                self.push_chat(format!(
                                    "UNKNOWN SHADER PACK: {id} (TRY /rc_shader list)"
                                ));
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
                _ => {}
            }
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
                self.push_chat(format!(
                    "FLY MODE: {}",
                    if self.fly_mode { "ON" } else { "OFF" }
                ));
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
            CommandAction::Connect {
                host,
                port,
                username,
            } => {
                self.push_chat(format!("CONNECTING TO {host}:{port} AS {username}..."));
                self.net = Some(NetBridge::spawn(
                    host,
                    port,
                    username,
                    None,
                    rc_proto::ServerEdition::from_port(port),
                ));
            }
            CommandAction::SetDimension(target) => {
                self.switch_dimension(target);
            }
            CommandAction::ChatReply(msg) => self.push_chat(msg),
        }
    }

    /// Poll local Java singleplayer server readiness and auto-connect NetBridge once listening.
    #[cfg(not(feature = "offline-sandbox"))]
    pub(crate) fn poll_local_server(&mut self) {}

    #[cfg(feature = "offline-sandbox")]
    pub(crate) fn poll_local_server(&mut self) {
        if let Some(boot_rx) = self.local_server_boot_rx.as_ref() {
            match boot_rx.try_recv() {
                Ok((world_cfg, Ok((srv, report)))) => {
                    self.local_server_boot_rx = None;
                    let host = srv.host.clone();
                    let port = srv.port;
                    self.integrity_report = report;
                    self.local_server = Some(srv);
                    self.pending_local_connect = Some((host.clone(), port, Instant::now()));
                    let msg = format!(
                        "本地 Java 服务端已拉起 ({host}:{port}) -> 世界: {}",
                        world_cfg.display_name
                    );
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                }
                Ok((_world_cfg, Err(err))) => {
                    self.local_server_boot_rx = None;
                    self.pending_local_world_cfg = None;
                    log::error!("[local-server] failed to start official Java server: {err}");
                    let msg = format!("本地官方 Java 服务端启动失败：{err}");
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                    self.screen = ScreenState::SingleplayerWorlds;
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.local_server_boot_rx = None;
                }
            }
        }
        if let Some(srv) = self.local_server.as_mut() {
            if let Some(err) = srv.check_failed() {
                log::error!("[local-server] {err}");
                self.local_server = None;
                self.pending_local_connect = None;
                if self.screen == ScreenState::ConnectingLocalServer {
                    if err.contains("FAILED TO BIND TO PORT")
                        && self.local_server_bind_retries < 3
                    {
                        if let Some(cfg) = self.pending_local_world_cfg.clone() {
                            self.local_server_bind_retries += 1;
                            let attempt = self.local_server_bind_retries;
                            log::warn!(
                                "[local-server] port conflict detected; retrying on a fresh ephemeral port (attempt {attempt}/3)"
                            );
                            if let Ok((new_srv, report)) =
                                local_server::LocalJavaServer::start_world_with_view_distance(
                                    &self.assets_root,
                                    &cfg,
                                    self.settings.video.render_distance as u32,
                                )
                            {
                                let host = new_srv.host.clone();
                                let port = new_srv.port;
                                self.integrity_report = report;
                                self.local_server = Some(new_srv);
                                self.pending_local_connect = Some((host, port, Instant::now()));
                                return;
                            }
                        }
                    }
                    self.pending_local_world_cfg = None;
                    log::error!("[local-server] official Java server exited early: {err}");
                    let msg = format!("本地官方 Java 服务端异常退出：{err}");
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                    self.screen = ScreenState::SingleplayerWorlds;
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
                    log::info!("[local-server] ready on {host}:{port}; connecting as {username}");
                    self.net = Some(NetBridge::spawn(
                        host.clone(),
                        port,
                        username,
                        None,
                        rc_proto::ServerEdition::Java,
                    ));
                    let folder = srv.folder_name.clone();
                    let icon_file = self
                        .assets_root
                        .join("server")
                        .join("worlds")
                        .join(&folder)
                        .join("icon.png");
                    if !icon_file.is_file() {
                        let mut preview = vec![0u8; 64 * 64 * 4];
                        for y in 0..64usize {
                            for x in 0..64usize {
                                let i = (y * 64 + x) * 4;
                                if y < 28 {
                                    preview[i] = 115;
                                    preview[i + 1] = 175;
                                    preview[i + 2] = 240;
                                } else if y < 38 {
                                    preview[i] = 88;
                                    preview[i + 1] = 158;
                                    preview[i + 2] = 68;
                                } else {
                                    preview[i] = 122;
                                    preview[i + 1] = 88;
                                    preview[i + 2] = 60;
                                }
                                preview[i + 3] = 255;
                            }
                        }
                        let _ = local_server::save_world_icon_64x64(
                            &self.assets_root,
                            &folder,
                            &preview,
                            64,
                            64,
                        );
                    }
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

    /// Rebuild the shared read-only `BiomeTintPalette` mounted on `self.registry` from the synced
    /// `RegistryData` biome table + `BiomeColormap` (`Grass`, `Foliage`, `DryFoliage`) and current
    /// `biome_blend` setting for seamless per-vertex cross-chunk biome blending in `rc-mesh`.
    pub(crate) fn rebuild_biome_tint_palette(&mut self) {
        use rc_data::colormap::{is_swamp_biome_id, srgb_u32_to_linear};
        use rc_world::{BiomeTintEntry, BiomeTintPalette};

        let grass_cm = &self.grass_colormap;
        let foliage_cm = &self.foliage_colormap;
        let dry_cm = &self.dry_foliage_colormap;
        let default_water = [0.050, 0.181, 0.776];

        let max_from_list = self
            .registry_store
            .registry_entries
            .get("minecraft:worldgen/biome")
            .map(|v| v.len())
            .unwrap_or(0);
        let max_from_map = self.registry_store.biome_by_id.len();
        let count = max_from_list.max(max_from_map).min(4096);

        let mut entries = Vec::with_capacity(count);
        for bid in 0..count {
            let entry = if let Some(be) = self.registry_store.biome_by_network_id(bid as i32) {
                let downfall = if be.has_precipitation {
                    be.downfall
                } else {
                    0.0
                };
                let grass = be.grass_color.unwrap_or_else(|| {
                    grass_cm.sample_biome_linear(&be.id, be.temperature, downfall, 0, 0)
                });
                let foliage = be.foliage_color.unwrap_or_else(|| {
                    foliage_cm.sample_biome_linear(&be.id, be.temperature, downfall, 0, 0)
                });
                let dry_foliage = be.dry_foliage_color.unwrap_or_else(|| {
                    dry_cm.sample_biome_linear(&be.id, be.temperature, downfall, 0, 0)
                });
                BiomeTintEntry {
                    grass_rgb: grass,
                    foliage_rgb: foliage,
                    dry_foliage_rgb: dry_foliage,
                    water_rgb: be.water_color,
                    is_swamp_grass: is_swamp_biome_id(&be.id),
                }
            } else if let Some(biome_id) = self
                .registry_store
                .registry_entries
                .get("minecraft:worldgen/biome")
                .and_then(|list| list.get(bid))
            {
                if let Some(a) = self.registry_store.biomes.get(biome_id) {
                    let grass = a.grass_color.unwrap_or_else(|| {
                        grass_cm.sample_biome_linear(biome_id, a.temperature, 0.4, 0, 0)
                    });
                    let foliage = a.foliage_color.unwrap_or_else(|| {
                        foliage_cm.sample_biome_linear(biome_id, a.temperature, 0.4, 0, 0)
                    });
                    let dry_foliage =
                        dry_cm.sample_biome_linear(biome_id, a.temperature, 0.4, 0, 0);
                    BiomeTintEntry {
                        grass_rgb: grass,
                        foliage_rgb: foliage,
                        dry_foliage_rgb: dry_foliage,
                        water_rgb: a.water_color,
                        is_swamp_grass: is_swamp_biome_id(biome_id),
                    }
                } else if let Some(spec) = rc_data::registries::lookup_default_biome(biome_id) {
                    let downfall = if spec.has_precipitation { 0.4 } else { 0.0 };
                    let grass = spec.grass_color.map(srgb_u32_to_linear).unwrap_or_else(|| {
                        grass_cm.sample_biome_linear(biome_id, spec.temperature, downfall, 0, 0)
                    });
                    let foliage = spec
                        .foliage_color
                        .map(srgb_u32_to_linear)
                        .unwrap_or_else(|| {
                            foliage_cm.sample_biome_linear(
                                biome_id,
                                spec.temperature,
                                downfall,
                                0,
                                0,
                            )
                        });
                    let dry_foliage =
                        dry_cm.sample_biome_linear(biome_id, spec.temperature, downfall, 0, 0);
                    BiomeTintEntry {
                        grass_rgb: grass,
                        foliage_rgb: foliage,
                        dry_foliage_rgb: dry_foliage,
                        water_rgb: srgb_u32_to_linear(spec.water_color),
                        is_swamp_grass: is_swamp_biome_id(biome_id),
                    }
                } else {
                    BiomeTintEntry {
                        grass_rgb: grass_cm.sample_biome_linear(biome_id, 0.8, 0.4, 0, 0),
                        foliage_rgb: foliage_cm.sample_biome_linear(biome_id, 0.8, 0.4, 0, 0),
                        dry_foliage_rgb: dry_cm.sample_biome_linear(biome_id, 0.8, 0.4, 0, 0),
                        water_rgb: default_water,
                        is_swamp_grass: is_swamp_biome_id(biome_id),
                    }
                }
            } else {
                BiomeTintEntry::default()
            };
            entries.push(entry);
        }

        let blend_radius = if self.settings.video.detail_biome_colors {
            (self.settings.video.biome_blend / 2).min(7)
        } else {
            0
        };
        let palette = std::sync::Arc::new(BiomeTintPalette {
            entries,
            default_entry: BiomeTintEntry::default(),
            blend_radius,
            swamp_warm_grass: srgb_u32_to_linear(0x6A7039),
            swamp_cool_grass: srgb_u32_to_linear(0x4C763C),
        });
        self.registry.set_biome_palette(palette);
        self.invalidate_registry_arc();
    }

    pub(crate) fn resolve_section_biome_tints(
        &self,
        pos: SectionPos,
    ) -> Option<([f32; 3], [f32; 3], [f32; 3])> {
        let grass_cm = &self.grass_colormap;
        let foliage_cm = &self.foliage_colormap;

        let &bid = self.section_biomes.get(&pos)?;
        let wx = pos.x * 16 + 8;
        let wz = pos.z * 16 + 8;
        let default_water = [0.050, 0.181, 0.776];
        if let Some(entry) = self.registry_store.biome_by_network_id(bid as i32) {
            let downfall = if entry.has_precipitation {
                entry.downfall
            } else {
                0.0
            };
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
            let foliage = spec
                .foliage_color
                .map(srgb_u32_to_linear)
                .unwrap_or_else(|| {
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

    /// Vanilla underwater fog visibility distance (in blocks) per biome key.
    pub(crate) fn biome_water_fog_distance(biome_id: &str) -> f32 {
        let key = biome_id.strip_prefix("minecraft:").unwrap_or(biome_id);
        match key {
            "swamp" | "mangrove_swamp" => 13.0,
            "warm_ocean" | "lukewarm_ocean" | "deep_lukewarm_ocean" => 38.0,
            "ocean" | "deep_ocean" | "cold_ocean" | "deep_cold_ocean" | "frozen_ocean"
            | "deep_frozen_ocean" => 28.0,
            "pale_garden" => 16.0,
            "river" | "frozen_river" => 22.0,
            _ => 24.0,
        }
    }

    /// Resolve `(sky_rgb, fog_rgb, water_fog_rgb, water_fog_dist)` at world coordinates `(wx, wy, wz)`
    /// from the 4x4x4 world biome grid (with `section_biomes` fallback).
    pub(crate) fn sample_biome_atmosphere_at(
        &self,
        wx: i32,
        wy: i32,
        wz: i32,
    ) -> Option<([f32; 3], [f32; 3], [f32; 3], f32)> {
        let bid: u32 = if let Some(b) = self.world.get_biome(wx, wy, wz) {
            b as u32
        } else {
            let spos = SectionPos::new(wx.div_euclid(16), wy.div_euclid(16), wz.div_euclid(16));
            *self.section_biomes.get(&spos)?
        };
        if let Some(entry) = self.registry_store.biome_by_network_id(bid as i32) {
            return Some((
                entry.sky_color,
                entry.fog_color,
                entry.water_fog_color,
                Self::biome_water_fog_distance(&entry.id),
            ));
        }
        if let Some(biome_id) = self
            .registry_store
            .registry_entries
            .get("minecraft:worldgen/biome")
            .and_then(|list| list.get(bid as usize))
        {
            if let Some(a) = self.registry_store.biomes.get(biome_id) {
                let wf = rc_data::registries::lookup_default_biome(biome_id)
                    .map(|s| rc_proto::java_registry::srgb_u32_to_linear(s.water_fog_color))
                    .unwrap_or([0.024, 0.175, 0.44]);
                return Some((
                    a.sky_color,
                    a.fog_color,
                    wf,
                    Self::biome_water_fog_distance(biome_id),
                ));
            }
            if let Some(spec) = rc_data::registries::lookup_default_biome(biome_id) {
                use rc_proto::java_registry::srgb_u32_to_linear;
                return Some((
                    srgb_u32_to_linear(spec.sky_color),
                    srgb_u32_to_linear(spec.fog_color),
                    srgb_u32_to_linear(spec.water_fog_color),
                    Self::biome_water_fog_distance(biome_id),
                ));
            }
        }
        None
    }

    /// W18: Sample a 7x3x7 neighborhood around the player camera and apply frame-rate-independent
    /// exponential damping `1 - exp(-dt * 2.5)` to sky zenith, horizon/dimension fog, and underwater fog.
    pub(crate) fn update_smoothed_atmosphere(&mut self, dt: f32) -> ([f32; 4], [f32; 4], [f32; 4]) {
        let cx = self.camera.pos.x.floor() as i32;
        let cy = self.camera.pos.y.floor() as i32;
        let cz = self.camera.pos.z.floor() as i32;
        // R65: Keep PriorityMeshPool synchronized with player section + live camera frustum,
        // throttled to focus-section transitions or 5 Hz when work is pending so we never
        // contend on the mesher mutex or rebuild the 4096-entry BinaryHeap every frame.
        let focus_sec = SectionPos::new(cx.div_euclid(16), cy.div_euclid(16), cz.div_euclid(16));
        if self.async_mesher.pending_count() > 0
            && (self.last_mesher_focus_sec != Some(focus_sec)
                || self.last_mesher_focus_at.elapsed() >= Duration::from_millis(200))
        {
            self.last_mesher_focus_sec = Some(focus_sec);
            self.last_mesher_focus_at = Instant::now();
            let aspect = self
                .window
                .as_ref()
                .map(|w| {
                    let sz = w.inner_size();
                    (sz.width.max(1) as f32) / (sz.height.max(1) as f32)
                })
                .unwrap_or(16.0 / 9.0);
            let frustum = rc_mesh::frustum::FrustumPlanes::from_view_proj(
                self.camera.view_proj(aspect).to_cols_array_2d(),
            );
            self.async_mesher
                .set_player_focus_with_frustum(focus_sec, Some(frustum));
        }

        let atmo_key = [cx >> 1, cy >> 1, cz >> 1];
        if self.last_atmo_block != Some(atmo_key) || self.cached_atmo_target.is_none() {
            let mut sky_acc = [0.0f32; 3];
            let mut fog_acc = [0.0f32; 3];
            let mut wf_acc = [0.0f32; 3];
            let mut wdist_acc = 0.0f32;
            let mut count = 0u32;

            // 7x3x7 spatial neighborhood (horizontal step 2 blocks = +-6 blocks, vertical step 2 blocks = +-2 blocks)
            for dy in -1..=1 {
                let wy = cy + dy * 2;
                for dz in -3..=3 {
                    let wz = cz + dz * 2;
                    for dx in -3..=3 {
                        let wx = cx + dx * 2;
                        if let Some((sky, fog, wf, wdist)) =
                            self.sample_biome_atmosphere_at(wx, wy, wz)
                        {
                            for c in 0..3 {
                                sky_acc[c] += sky[c];
                                fog_acc[c] += fog[c];
                                wf_acc[c] += wf[c];
                            }
                            wdist_acc += wdist;
                            count += 1;
                        }
                    }
                }
            }
            if count > 0 {
                let inv = 1.0 / count as f32;
                self.cached_atmo_target = Some((
                    [sky_acc[0] * inv, sky_acc[1] * inv, sky_acc[2] * inv],
                    [fog_acc[0] * inv, fog_acc[1] * inv, fog_acc[2] * inv],
                    [wf_acc[0] * inv, wf_acc[1] * inv, wf_acc[2] * inv],
                    wdist_acc * inv,
                ));
                self.last_atmo_block = Some(atmo_key);
            }
        }

        let Some((target_sky, target_fog, target_wf, target_wdist)) = self.cached_atmo_target
        else {
            let default_wf = [0.024, 0.175, 0.44, 24.0];
            return ([0.0; 4], [0.0; 4], default_wf);
        };

        let alpha = if !self.atmosphere_initialized {
            self.atmosphere_initialized = true;
            1.0
        } else {
            1.0 - (-dt.clamp(0.0, 0.25) * 2.5).exp()
        };

        for c in 0..3 {
            self.smoothed_sky_rgb[c] += (target_sky[c] - self.smoothed_sky_rgb[c]) * alpha;
            self.smoothed_fog_rgb[c] += (target_fog[c] - self.smoothed_fog_rgb[c]) * alpha;
            self.smoothed_water_fog_rgb[c] +=
                (target_wf[c] - self.smoothed_water_fog_rgb[c]) * alpha;
        }
        self.smoothed_water_fog_dist += (target_wdist - self.smoothed_water_fog_dist) * alpha;

        (
            [
                self.smoothed_sky_rgb[0],
                self.smoothed_sky_rgb[1],
                self.smoothed_sky_rgb[2],
                1.0,
            ],
            [
                self.smoothed_fog_rgb[0],
                self.smoothed_fog_rgb[1],
                self.smoothed_fog_rgb[2],
                1.0,
            ],
            [
                self.smoothed_water_fog_rgb[0],
                self.smoothed_water_fog_rgb[1],
                self.smoothed_water_fog_rgb[2],
                self.smoothed_water_fog_dist,
            ],
        )
    }

    pub(crate) fn particle_tile_and_tint(
        &self,
        blk: BlockStateId,
        pos: [i32; 3],
    ) -> (Option<u32>, [f32; 3]) {
        let props = self.registry.get(blk);
        let (tile, direct) = props.tile_for_face(0);
        let tex_id = if direct { Some(tile as u32) } else { None };
        let spos = SectionPos::new(
            pos[0].div_euclid(16),
            pos[1].div_euclid(16),
            pos[2].div_euclid(16),
        );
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

    /// W20: Compute smooth camera underwater submersion `[0.0..=1.0]` across the camera near-plane
    /// intersection band (`surface_y +- 0.11` blocks), accounting for protocol-indexed water levels
    /// (`8/9` still source, sloped flowing levels, waterfalls) and `waterlogged=true` blocks.
    pub(crate) fn eye_underwater_submersion(&self) -> f32 {
        let bx = self.camera.pos.x.floor() as i32;
        let by = self.camera.pos.y.floor() as i32;
        let bz = self.camera.pos.z.floor() as i32;
        let cam_y = self.camera.pos.y;
        let near_half = 0.11f32;

        let water_height = |p: &rc_world::BlockProps| -> Option<f32> {
            if p.is_water || p.is_waterlogged {
                let lvl = p.fluid_level.unwrap_or(0);
                if lvl >= 8 {
                    Some(1.0)
                } else {
                    Some((8u8.saturating_sub(lvl & 7)) as f32 / 9.0)
                }
            } else {
                None
            }
        };

        let cur = self.registry.get(self.world.get_block(bx, by, bz));
        let above = self.registry.get(self.world.get_block(bx, by + 1, bz));
        if let Some(h) = water_height(cur) {
            if water_height(above).is_some() {
                return 1.0;
            }
            let surface_y = by as f32 + h;
            let t = ((surface_y + near_half - cam_y) / (2.0 * near_half)).clamp(0.0, 1.0);
            return t * t * (3.0 - 2.0 * t);
        }
        let below = self.registry.get(self.world.get_block(bx, by - 1, bz));
        if let Some(h_below) = water_height(below) {
            let surface_y = (by - 1) as f32 + h_below;
            let t = ((surface_y + near_half - cam_y) / (2.0 * near_half)).clamp(0.0, 1.0);
            return t * t * (3.0 - 2.0 * t);
        }
        0.0
    }

    pub(crate) fn is_eye_underwater(&self) -> bool {
        self.eye_underwater_submersion() >= 0.5
    }


    /// N34/N35 (v203-v204): Resolve the player's current biome resource ID (`minecraft:...`).
    pub(crate) fn current_biome_id(&self) -> String {
        let bx = self.player.pos.x.floor() as i32;
        let by = self.player.pos.y.floor() as i32;
        let bz = self.player.pos.z.floor() as i32;
        let cx = bx.div_euclid(16);
        let cy = by.div_euclid(16);
        let cz = bz.div_euclid(16);
        self.section_biomes
            .get(&SectionPos::new(cx, cy, cz))
            .and_then(|&bid| {
                self.registry_store
                    .registry_entries
                    .get("minecraft:worldgen/biome")
                    .and_then(|list| list.get(bid as usize))
            })
            .cloned()
            .unwrap_or_else(|| {
                format!(
                    "minecraft:{}",
                    rc_data::biomes::sample_biome(bx, bz, by, 9 + crate::OVERWORLD_Y_SHIFT)
                        .def()
                        .name
                        .to_ascii_lowercase()
                        .replace(' ', "_")
                )
            })
    }

    /// N35 (v204): Compute the active situational music context for `SoundEngine::step_music_director`.
    pub(crate) fn current_music_context(&self) -> crate::audio::MusicContext {
        if matches!(
            self.screen,
            ScreenState::MainMenu
                | ScreenState::SingleplayerWorlds
                | ScreenState::CreateWorld
                | ScreenState::Multiplayer
                | ScreenState::ConnectingLocalServer
        ) {
            return crate::audio::MusicContext::Menu;
        }
        match self.dimension {
            Dimension::Nether => crate::audio::MusicContext::Nether(self.current_biome_id()),
            Dimension::TheEnd => {
                let dragon_active = self.mp_hud.boss_bars.iter().any(|b| {
                    let t = b.title.to_ascii_lowercase();
                    t.contains("dragon") || t.contains("末影龙")
                });
                if dragon_active {
                    crate::audio::MusicContext::EndDragon
                } else {
                    crate::audio::MusicContext::End
                }
            }
            Dimension::Overworld => {
                if self.is_eye_underwater() {
                    crate::audio::MusicContext::Underwater
                } else if self.inventory.mode == GameMode::Creative {
                    crate::audio::MusicContext::Creative
                } else {
                    crate::audio::MusicContext::OverworldBiome(self.current_biome_id())
                }
            }
        }
    }
}
