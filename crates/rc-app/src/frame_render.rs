//! Per-frame timing, camera/HUD/overlay snapshot assembly, and GPU render dispatch for `App`.

use super::*;

impl App {
    pub(crate) fn handle_redraw_requested(&mut self, event_loop: &ActiveEventLoop) {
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
                        rc_world::BlockShape::WallShelf => [0.0, 0.5, 0.0, 1.0, 11.0 / 16.0, 1.0],
                        rc_world::BlockShape::Empty => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                        rc_world::BlockShape::FullCube | rc_world::BlockShape::Stair => [0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                        rc_world::BlockShape::Portal => [0.0, 0.0, 0.375, 1.0, 1.0, 0.625],
                        rc_world::BlockShape::Lantern => [5.0 / 16.0, 0.0, 5.0 / 16.0, 11.0 / 16.0, 9.0 / 16.0, 11.0 / 16.0],
                        rc_world::BlockShape::Pane => [0.0, 0.0, 7.0 / 16.0, 1.0, 1.0, 9.0 / 16.0],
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
            let tier_id = |slot: Option<crate::armor::ArmorTier>| -> i32 {
                match slot {
                    Some(crate::armor::ArmorTier::Leather) => 1,
                    Some(crate::armor::ArmorTier::Iron) => 2,
                    Some(crate::armor::ArmorTier::Gold) => 3,
                    Some(crate::armor::ArmorTier::Diamond) => 4,
                    None => 0,
                }
            };
            let arm = &self.inventory.armor_loadout.slots;
            let chest = if self.elytra_gliding { 7 } else { tier_id(arm[1]) };
            entity_infos.push(EntityRenderInfo {
                pos: [self.player.pos.x as f32, self.player.pos.y as f32, self.player.pos.z as f32],
                yaw: -self.camera.yaw + std::f32::consts::FRAC_PI_2,
                head_yaw: 0.0,
                head_pitch: self.camera.pitch,
                walk_phase: elapsed * (4.0 + speed_xz * 1.4),
                limb_swing_amount: (speed_xz * 0.35).clamp(0.0, 1.0).max(self.hand_swing),
                entity_type: 161, // Official 26.4.1 minecraft:player
                hurt_flash: self.damage_flash,
                death_progress: 0.0,
                swell: 0.0,
                metadata_flags: (if self.player.sneaking { 0x02 } else { 0 }) | (if self.elytra_gliding { 0x80 } else { 0 }),
                equipment: [0, 0, tier_id(arm[0]), chest, tier_id(arm[2]), tier_id(arm[3])],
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
            .filter(|e| e.id != self.local_entity_id && e.entity_type == 161)
            .map(|e| crate::ui::nametags::NametagEntry {
                world_pos: [e.pos[0] as f32, e.pos[1] as f32, e.pos[2] as f32],
                label: format!("PLAYER #{}", e.id),
                sneaking: false,
            })
            .collect();
        self.camera.fov_effects_scale = if self.settings.video.fov_effects { self.settings.video.fov_effects_scale as f32 / 100.0 } else { 0.0 };
        self.camera.step_visual_effects(
            dt,
            self.was_sprinting && self.settings.video.fov_effects,
            if self.settings.video.fov_effects { self.speed_effect_amp } else { 0 },
        );
        self.frame_graph.push_dt(dt);
        let frame_ms = (dt * 1000.0).clamp(0.1, 100.0);
        let mesh_share = 0.06 + (self.mesh_cache.len() as f32 * 0.0005).min(0.22);
        let sim_share = 0.08 + (self.mobs.mobs.len() as f32 * 0.004).min(0.18);
        let ui_share = if self.screen.is_modal() { 0.16 } else { 0.09 };
        let world_share = (1.0 - mesh_share - sim_share - ui_share).max(0.20);
        self.frame_graph.push_breakdown(
            frame_ms * world_share,
            frame_ms * mesh_share,
            frame_ms * sim_share,
            frame_ms * ui_share,
        );
        if let Some(ping_ms) = self.mp_hud.players.values().next().map(|p| p.ping_ms as f32) {
            self.frame_graph.push_ping(ping_ms);
        }
        self.world_border.step(dt);
        self.subtitles.step(dt);
        while let Some(ev) = self.auth_worker.try_recv() {
            match ev {
                crate::auth_worker::AuthEvent::Status(msg) => {
                    self.vanilla_modals.realms_status = msg;
                }
                crate::auth_worker::AuthEvent::DeviceCode {
                    verification_uri,
                    user_code,
                } => {
                    self.set_toast(format!("设备码: {user_code}"));
                    self.vanilla_modals.realms_device_code = Some((verification_uri, user_code));
                }
                crate::auth_worker::AuthEvent::LoggedIn(session) => {
                    self.active_username = session.username.clone();
                    self.vanilla_modals
                        .set_microsoft_profile(session.username.clone(), session.uuid.clone());
                    self.vanilla_modals.realms_session = session;
                    self.vanilla_modals.realms_device_code = None;
                    self.vanilla_modals.realms_auth_step = None;
                    self.set_toast(format!("Microsoft 正版登录成功: {}", self.active_username));
                }
                crate::auth_worker::AuthEvent::RealmsListed(list) => {
                    self.vanilla_modals.realms_list = list;
                    self.vanilla_modals.realms_auth_step = None;
                }
                crate::auth_worker::AuthEvent::RealmJoinReady(endpoint) => {
                    self.vanilla_modals.realms_auth_step = None;
                    self.clear_session_data(true);
                    self.net = Some(NetBridge::spawn_with_session(
                        endpoint.host.clone(),
                        endpoint.port,
                        self.vanilla_modals.realms_session.username.clone(),
                        None,
                        rc_proto::ServerEdition::Java,
                        std::collections::HashMap::new(),
                        self.active_mojang_session(),
                    ));
                    self.set_screen(ScreenState::InGame);
                    self.set_toast(format!("正在连接官方 Realm: {}", endpoint.name));
                }
                crate::auth_worker::AuthEvent::Error(err) => {
                    self.vanilla_modals.realms_auth_step = None;
                    self.vanilla_modals.realms_status = err.clone();
                    self.set_toast(err);
                }
            }
        }
        let batch = self.async_mesher.try_recv_batch(16);
        for (sp, sm) in batch {
            let tints = self.resolve_section_biome_tints(sp);
            if let Some(renderer) = self.renderer.as_mut() {
                renderer.upsert_section_mesh(sp, &sm, tints);
            }
            if sm.is_empty() {
                self.mesh_cache.remove(&sp);
            } else {
                self.mesh_cache.insert(sp, sm);
            }
        }
        if let Some(rx) = &self.atlas_reload_rx {
            if let Ok((atlas, server_uuid, toast)) = rx.try_recv() {
                self.atlas_reload_rx = None;
                let ok = if let Some(renderer) = self.renderer.as_mut() {
                    renderer.hot_reload_atlas(&atlas)
                } else {
                    true
                };
                if ok {
                    self.set_toast(toast);
                }
                if let Some(uuid) = server_uuid {
                    if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(uuid, if ok { 0 } else { 6 });
                    }
                }
            }
        }
        self.atlas_animator.tick();
        self.totem_anim.step(dt);
        let pbx_f = self.player.pos.x.floor() as i32;
        let pby_f = self.player.pos.y.floor() as i32;
        let pbz_f = self.player.pos.z.floor() as i32;
        let feet_blk = self.world.get_block(pbx_f, pby_f, pbz_f);
        let head_blk_f = self.world.get_block(pbx_f, (self.player.pos.y + 1.4).floor() as i32, pbz_f);
        let in_portal = feet_blk == rc_world::dimension::NETHER_PORTAL;
        let dist_scale = self.settings.video.distortion_effects as f32 / 100.0;
        let target_portal = if in_portal { dist_scale } else { 0.0 };
        self.screen_filters.portal_distortion += (target_portal - self.screen_filters.portal_distortion) * (dt * 2.5).clamp(0.0, 1.0);
        let in_powder_snow = self.registry.get(feet_blk).name.contains("powder_snow")
            || self.registry.get(head_blk_f).name.contains("powder_snow");
        if in_powder_snow {
            self.screen_filters.powder_snow_freeze = (self.screen_filters.powder_snow_freeze + dt / 7.0).min(1.0);
        } else {
            self.screen_filters.powder_snow_freeze = (self.screen_filters.powder_snow_freeze - dt / 2.0).max(0.0);
        }
        // 1.17 Spyglass smooth zoom & scope overlay when holding C in-game (outside F3 debug chord)
        let spyglass_active = self.screen == ui::ScreenState::InGame
            && self.keys.contains(&winit::keyboard::KeyCode::KeyC)
            && !self.keys.contains(&winit::keyboard::KeyCode::F3);
        let target_spy = if spyglass_active { 1.0 } else { 0.0 };
        self.screen_filters.spyglass_zoom += (target_spy - self.screen_filters.spyglass_zoom) * (dt * 12.0).clamp(0.0, 1.0);
        if self.screen_filters.spyglass_zoom < 0.002 {
            self.screen_filters.spyglass_zoom = 0.0;
        }
        self.camera.spyglass_zoom = self.screen_filters.spyglass_zoom;
        if self.settings.video.clouds > 0 {
            self.clouds_3d.step(dt);
        }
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
        let (amb_sky, _) = self.world.get_light(pbx_f, (self.player.pos.y + 1.62).floor() as i32, pbz_f);
        if let Some(cue) = self.ambience.step(dt, self.dimension, amb_sky, self.player.in_water) {
            self.subtitles.push(cue, [self.player.pos.x as f32, self.player.pos.y as f32, self.player.pos.z as f32]);
        }
        if self.blindness_timer > 0.0 {
            self.blindness_timer = (self.blindness_timer - dt).max(0.0);
        }
        for cev in self.net_cache.poll() {
            match cev {
                net_cache::CacheEvent::ResourcePackReady { uuid, path, sha1_ok, .. } => {
                    let lang = self.i18n.lang_code.clone();
                    let _ = self.i18n.load_from_zip(&path, &lang);
                    let st = if sha1_ok { "SHA-1 OK" } else { "SHA-1 MISMATCH" };
                    self.push_chat(format!("[ResourcePack] Cached {} ({st})", path.display()));
                    if sha1_ok {
                        self.spawn_async_atlas_reload(
                            Some(path),
                            Some(uuid),
                            "已应用服务端资源包".to_owned(),
                        );
                    } else if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(uuid, 2); // FAILED_DOWNLOAD (hash mismatch)
                    }
                }
                net_cache::CacheEvent::ResourcePackFailed { uuid, url, reason } => {
                    self.push_chat(format!("[ResourcePack] Download failed ({url}): {reason}"));
                    if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(uuid, 2); // FAILED_DOWNLOAD
                    }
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
        let (cam_sky, _) = self.world.get_light(
            self.camera.pos.x.floor() as i32,
            self.camera.pos.y.floor() as i32,
            self.camera.pos.z.floor() as i32,
        );
        let camera_sky_exposure = (cam_sky as f32 / 15.0).clamp(0.0, 1.0);
        let (biome_sky_col, biome_fog_col) = self.current_biome_atmosphere();
        let overlay = UiOverlayData {
            screen: self.screen,
            in_world_session: self.net.is_some() || !self.mesh_cache.is_empty() || self.nav_stack.contains(&ScreenState::PauseMenu),
            chat_messages: &chat_msgs,
            chat_open: self.screen == ScreenState::Chat,
            chat_input: &self.chat_input,
            debug_lines: &debug_lines,
            inventory: &self.inventory,
            held_label_alpha,
            damage_flash: self.damage_flash,
            underwater,
            camera_sky_exposure,
            shader_params: {
                let mut sp = shader_params;
                sp.world_params[3] *= self.settings.video.exposure_scale();
                if !self.settings.video.detail_underwater_fog {
                    sp.world_params[2] = 0.0;
                }
                sp
            },
            shader_name: &shader_name,
            shader_packs: &shader_packs_ui,
            upscaler_label: self.upscaler.label(),
            weather_kind: self.weather.kind,
            rain_strength: if self.settings.video.detail_rain_snow { self.weather.rain_strength } else { 0.0 },
            thunder_flash: self.weather.thunder_flash,
            moon_phase: self.day_count % 8,
            break_progress: self.break_progress(),
            break_block: self.mining_target,
            biome_sky_color: biome_sky_col,
            biome_fog_color: biome_fog_col,
            chest_slots: self.chests.active_slots(),
            music_enabled: self.audio.music_enabled,
            fov_deg: self.fov_deg,
            mouse_sens: self.mouse_sens,
            bloom_enabled: self.bloom_enabled,
            sodium_video_tab: self.sodium_video_tab,
            sodium_video: &self.settings.video,
            audio_settings: &self.settings.audio,
            control_settings: &self.settings.controls,
            keybind_scroll: self.keybind_scroll,
            keybind_listening: self.keybind_listening,
            current_fps: self.last_fps,
            servers: &self.settings.servers,
            touch_hud: Some(&touch_hud_snap),
            ui_theme: self.ui_theme,
            player_xyz: [
                self.player.pos.x.floor() as i32,
                self.player.pos.y.floor() as i32,
                self.player.pos.z.floor() as i32,
            ],
            dimension_id: self.dimension.shader_id() as u32,
            hand_light_level: {
                let held_id = self.inventory.hotbar[self.inventory.selected_slot]
                    .as_ref()
                    .and_then(|s| self.inventory.catalog.get(s.catalog_idx))
                    .map(|d| d.id)
                    .unwrap_or("");
                match held_id {
                    "torch" | "wall_torch" | "campfire" => 14,
                    "lantern" | "glowstone" | "sea_lantern" | "shroomlight" | "jack_o_lantern"
                    | "lava_bucket" | "beacon" | "end_rod" | "ochre_froglight"
                    | "verdant_froglight" | "pearlescent_froglight" | "copper_bulb" => 15,
                    "soul_torch" | "soul_lantern" | "soul_campfire" | "crying_obsidian" => 10,
                    "blaze_rod" | "glow_berries" | "glow_ink_sac" => 11,
                    "redstone_torch" | "magma_block" => 7,
                    _ => 0,
                }
            },
            hand_light_soul: self.inventory.hotbar[self.inventory.selected_slot]
                .as_ref()
                .and_then(|s| self.inventory.catalog.get(s.catalog_idx))
                .is_some_and(|d| {
                    matches!(
                        d.id,
                        "soul_torch" | "soul_lantern" | "soul_campfire" | "sea_lantern"
                    )
                }),
            mp_hud: &self.mp_hud,
            tab_held: self.settings.controls.is_action_pressed(13, &self.keys) || self.touch_tab_toggle,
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
            local_worlds: &self.local_worlds,
            selected_world_idx: self.selected_world_idx,
            pending_delete_world: self.pending_delete_world.as_deref(),
            create_world_draft: &self.create_world_draft,
            create_world_seed_focused: self.create_world_seed_focused,
            connecting_world_name: self
                .local_server
                .as_ref()
                .map(|s| s.world_name.as_str())
                .or(self.connecting_mp_name.as_deref())
                .unwrap_or(&self.create_world_draft.display_name),
            connecting_status: &self
                .local_server
                .as_ref()
                .map(|s| s.latest_status())
                .unwrap_or_else(|| {
                    if !self.connecting_mp_status.is_empty() {
                        self.connecting_mp_status.clone()
                    } else {
                        "正在启动本地 Java 服务端...".to_owned()
                    }
                }),
            language_search: &self.language_search,
            language_scroll: self.language_scroll,
            world_search: &self.world_search,
            world_scroll: self.world_scroll,
            selected_server_idx: self.selected_server_idx,
            server_form_name: &self.server_form_name,
            server_form_addr: &self.server_form_addr,
            server_form_addr_focused: self.server_form_addr_focused,
            force_unicode_font: self.force_unicode_font,
            debug_tools: &self.debug_tools,
            ime_preedit: &self.ime_state.preedit,
            attack_charge: self.combat.charge_fraction(),
            gamepad_connected: self.gamepad_connected,
            autosave_indicator_timer: self.autosave_indicator_timer,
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
        let held = self.held_item_info();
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
                match self.settings.video.particles {
                    0 => self.particles.slice(),
                    1 => {
                        let pts = self.particles.slice();
                        &pts[..pts.len() / 2]
                    }
                    _ => &[],
                },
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

        if self.settings.video.max_fps > 0 {
            let target = Duration::from_secs_f64(1.0 / self.settings.video.max_fps as f64);
            let spent = now.elapsed();
            if spent < target {
                std::thread::sleep(target - spent);
            }
        }
    }
}
