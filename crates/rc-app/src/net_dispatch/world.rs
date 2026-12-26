//! World, chunk, block, light, sound & particle network event handlers.

use super::push_dirty_sections_for_block;
use super::super::*;

impl App {
    pub(super) fn dispatch_world_event(
        &mut self,
        wev: WorldEvent,
        dirty_sections: &mut Vec<SectionPos>,
        server_lit_cols: &mut std::collections::HashSet<(i32, i32)>,
    ) -> Option<WorldEvent> {
        match wev {
            WorldEvent::BlockChanged { x, y, z, state_id } => {
                let mapped = self.registry.map_protocol_state(state_id);
                self.block_predictions.confirm_server_block([x, y, z]);
                if self.mining_target == Some([x, y, z]) {
                    self.mining_target = None;
                    self.mining_elapsed = 0.0;
                    self.mining_duration = 0.0;
                }
                self.world.set_block(x, y, z, mapped);
                let has_sky = self.dimension == Dimension::Overworld;
                self.world
                    .update_block_light_fast(&self.registry, x, y, z, has_sky);
                self.block_entities
                    .sync_block_entity_from_props([x, y, z], self.registry.get(mapped));
                push_dirty_sections_for_block(dirty_sections, &self.world, x, y, z);
            }
            WorldEvent::MultiBlockChanged(changes) => {
                let has_sky = self.dimension == Dimension::Overworld;
                let update_light = changes.len() <= 64;
                for (x, y, z, state_id) in changes {
                    let mapped = self.registry.map_protocol_state(state_id);
                    self.block_predictions.confirm_server_block([x, y, z]);
                    if self.mining_target == Some([x, y, z]) {
                        self.mining_target = None;
                        self.mining_elapsed = 0.0;
                        self.mining_duration = 0.0;
                    }
                    self.world.set_block(x, y, z, mapped);
                    if update_light {
                        self.world
                            .update_block_light_fast(&self.registry, x, y, z, has_sky);
                    }
                    self.block_entities
                        .sync_block_entity_from_props([x, y, z], self.registry.get(mapped));
                    push_dirty_sections_for_block(dirty_sections, &self.world, x, y, z);
                }
            }
            WorldEvent::BlockChangedAck { sequence } => {
                let has_sky = self.dimension == Dimension::Overworld;
                for ([x, y, z], prev_state) in self.block_predictions.ack_up_to(sequence) {
                    self.world.set_block(x, y, z, prev_state);
                    self.world
                        .update_block_light_fast(&self.registry, x, y, z, has_sky);
                    self.block_entities
                        .sync_block_entity_from_props([x, y, z], self.registry.get(prev_state));
                    push_dirty_sections_for_block(dirty_sections, &self.world, x, y, z);
                }
            }
            WorldEvent::Teleport {
                x,
                y,
                z,
                vx,
                vy,
                vz,
                yaw,
                pitch,
                relatives,
                teleport_id,
            } => {
                let corr = rc_sim::reconciliation::ServerCorrection {
                    teleport_id,
                    x,
                    y,
                    z,
                    vx,
                    vy,
                    vz,
                    yaw,
                    pitch,
                    relatives,
                };
                self.apply_synchronized_player_position(&corr);
            }
            WorldEvent::Disconnect { reason, component } => {
                let spans = crate::i18n::flatten_text_or_component(&reason, component.as_ref());
                let localized = rc_proto::text_component::spans_plain_text(&spans);
                let display_reason = if localized.is_empty() {
                    reason
                } else {
                    localized
                };
                self.net = None;
                self.net_protocol = None;
                self.clear_session_data(false);
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, true);
                self.mp_hud.disconnect_reason = Some(display_reason.clone());
                self.mp_hud.disconnect_spans = Some(spans.clone());
                self.vanilla_modals.disconnected_reason = Some(display_reason.clone());
                self.vanilla_modals.disconnected_spans = Some(spans.clone());
                self.vanilla_modals.resource_pack_prompt = None;
                self.screen = ScreenState::Multiplayer;
                self.set_cursor_grab(false);
                self.set_toast(format!("Disconnected: {display_reason}"));
                self.push_chat_styled(
                    format!("Disconnected: {display_reason}"),
                    spans,
                    rc_proto::ChatTrustKind::System,
                );
            }
            WorldEvent::TimeUpdate { time_of_day, .. } => {
                let ticks = (time_of_day.unsigned_abs() % 24000) as f32;
                self.sun_angle = (ticks / 24000.0) * std::f32::consts::TAU;
            }
            WorldEvent::GameEvent { event, value } => match event {
                1 => self.weather.set(WeatherKind::Clear),
                2 => self.weather.set(WeatherKind::Rain),
                7 => {
                    if value.is_finite() {
                        self.weather.rain_strength = value.clamp(0.0, 1.0);
                    }
                }
                8 => {
                    if value > 0.2 {
                        self.weather.set(WeatherKind::Thunder);
                    } else if self.weather.rain_strength > 0.2 {
                        self.weather.set(WeatherKind::Rain);
                    } else {
                        self.weather.set(WeatherKind::Clear);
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
                self.unload_chunk_column_sync(chunk_x, chunk_z, dirty_sections, server_lit_cols);
            }
            WorldEvent::BlockDestruction {
                entity_id,
                x,
                y,
                z,
                stage,
            } => {
                self.mp_hud
                    .apply_block_destruction(entity_id, [x, y, z], stage);
                if stage >= 10 {
                    self.remote_block_cracks.remove(&[x, y, z]);
                } else {
                    self.remote_block_cracks
                        .insert([x, y, z], (stage, Instant::now()));
                }
            }
            WorldEvent::Explosion { x, y, z, knockback } => {
                self.gamepad.trigger_rumble(
                    crate::gamepad::RumblePreset::Explosion,
                    self.settings.controls.gamepad_rumble,
                );
                if let Some([kx, ky, kz]) = knockback {
                    // N17 (v186): Accumulate explosion / wind-charge knockback onto player velocity
                    self.player.vel.x += kx;
                    self.player.vel.y += ky;
                    self.player.vel.z += kz;
                }
                self.particles
                    .spawn_death_puff(Vec3::new(x as f32, y as f32, z as f32));
                self.audio.play(SoundEvent::Hurt);
            }
            WorldEvent::ResourcePackPush {
                uuid,
                url,
                hash,
                forced,
                prompt,
            } => {
                if !net_cache::NetAssetCache::is_valid_pack_url(&url) {
                    self.push_chat(format!("[ResourcePack] 已拦截非法资源包 URL: {url}"));
                    if let Some(net) = self.net.as_ref() {
                        net.send_resource_pack_response(uuid, 2); // FAILED_DOWNLOAD
                    }
                } else {
                    let tag = if forced { "必选" } else { "可选" };
                    self.vanilla_modals.resource_pack_prompt =
                        Some(ui::vanilla_modals::ResourcePackPromptState {
                            uuid,
                            url: url.clone(),
                            hash,
                            forced,
                            prompt,
                        });
                    self.set_cursor_grab(false);
                    self.set_toast(format!("服务器推送{tag}资源包，请确认"));
                }
            }
            WorldEvent::ResourcePackPop { uuid } => {
                if let Some(ref pending) = self.vanilla_modals.resource_pack_prompt {
                    if uuid.is_none() || uuid == Some(pending.uuid) {
                        self.vanilla_modals.resource_pack_prompt = None;
                    }
                }
                let had_pack = self.net_cache.active_server_pack.take().is_some();
                self.push_chat("[ResourcePack] Cleared server resource pack".to_owned());
                if had_pack {
                    let lang = self.i18n.lang_code.clone();
                    let _ = self.i18n.reload_vanilla_base(&self.assets_root, &lang);
                    self.spawn_async_atlas_reload(
                        None,
                        None,
                        "Restored Default Resource Pack".to_owned(),
                    );
                }
            }
            WorldEvent::PlayerAbilities { flags, .. } => {
                let may_fly = (flags & 0x04) != 0;
                let is_flying = (flags & 0x02) != 0;
                self.may_fly_server = may_fly;
                self.fly_mode = is_flying && may_fly;
            }
            WorldEvent::SoundEffect {
                sound_id,
                sound_name,
                fixed_range,
                category,
                x,
                y,
                z,
                volume,
                pitch,
                seed,
            } => {
                let pos = [x as f32, y as f32, z as f32];
                let cat = crate::audio::sound_category_from_proto(category);
                let event_id_owned: Option<String> = sound_name
                    .or_else(|| {
                        self.registry_store
                            .resolve_sound_event_name(sound_id)
                            .map(str::to_owned)
                    })
                    .or_else(|| {
                        self.audio
                            .sound_registry
                            .event_id_by_index(sound_id)
                            .map(str::to_owned)
                    });
                if let Some(ref eid) = event_id_owned {
                    let _ = self.audio.play_server_sound(
                        eid,
                        cat,
                        Some(pos),
                        None,
                        volume,
                        pitch,
                        seed as u64,
                        fixed_range,
                    );
                }
            }
            WorldEvent::SoundEntity {
                sound_id,
                sound_name,
                fixed_range,
                category,
                entity_id,
                volume,
                pitch,
                seed,
            } => {
                let pos = if entity_id == self.local_entity_id {
                    self.camera.pos.to_array()
                } else {
                    self.entities
                        .get(entity_id)
                        .map(|ent| [ent.pos[0] as f32, ent.pos[1] as f32, ent.pos[2] as f32])?
                };
                let cat = crate::audio::sound_category_from_proto(category);
                let event_id_owned: Option<String> = sound_name
                    .or_else(|| {
                        self.registry_store
                            .resolve_sound_event_name(sound_id)
                            .map(str::to_owned)
                    })
                    .or_else(|| {
                        self.audio
                            .sound_registry
                            .event_id_by_index(sound_id)
                            .map(str::to_owned)
                    });
                if let Some(ref eid) = event_id_owned {
                    let _ = self.audio.play_server_sound(
                        eid,
                        cat,
                        Some(pos),
                        Some(entity_id),
                        volume,
                        pitch,
                        seed as u64,
                        fixed_range,
                    );
                }
            }
            WorldEvent::StopSound {
                category,
                sound_name,
            } => {
                let cat = category.map(crate::audio::sound_category_from_proto);
                self.audio.stop_sounds(cat, sound_name.as_deref());
            }
            WorldEvent::LevelParticles {
                particle_id,
                x,
                y,
                z,
                ox,
                oy,
                oz,
                speed,
                count,
                extra,
            } => {
                let p = Vec3::new(x as f32, y as f32, z as f32);
                let off = Vec3::new(ox, oy, oz);
                let dynamic_pname = self
                    .registry_store
                    .resolve_particle_type_name(particle_id)
                    .map(|s| s.strip_prefix("minecraft:").unwrap_or(s));
                let (color_override, scale_override) = match extra {
                    rc_proto::ParticleExtra::Dust { rgb, scale } => (Some(rgb), scale),
                    rc_proto::ParticleExtra::ColorRgba(rgba) => {
                        let r = ((rgba >> 16) & 0xFF) as f32 / 255.0;
                        let g = ((rgba >> 8) & 0xFF) as f32 / 255.0;
                        let b = (rgba & 0xFF) as f32 / 255.0;
                        (Some([r, g, b]), 1.0)
                    }
                    _ => (None, 1.0),
                };
                if let rc_proto::ParticleExtra::BlockState(raw_state) = extra {
                    let bp = [x.floor() as i32, y.floor() as i32, z.floor() as i32];
                    let mapped = self.registry.map_protocol_state(raw_state.max(0) as u32);
                    let (tile_idx, tint) = self.particle_tile_and_tint(mapped, bp);
                    self.particles
                        .spawn_block_break_textured(bp, mapped, tile_idx, tint);
                } else if let Some(pname) = dynamic_pname {
                    let n = count.clamp(1, 12) as usize;
                    for _ in 0..n {
                        self.particles.spawn_named_particle(
                            pname,
                            p,
                            off,
                            speed,
                            color_override,
                            scale_override,
                        );
                    }
                }
            }
            WorldEvent::WorldBorderInit {
                x,
                z,
                old_diameter,
                new_diameter,
                speed_ms,
                warning_blocks,
            } => {
                self.world_border
                    .init(x, z, old_diameter, new_diameter, speed_ms, warning_blocks);
            }
            WorldEvent::WorldBorderCenter { x, z } => {
                self.world_border.set_center(x, z);
            }
            WorldEvent::WorldBorderSize { diameter } => {
                self.world_border.set_size(diameter);
            }
            WorldEvent::WorldBorderLerpSize {
                old_diameter,
                new_diameter,
                speed_ms,
            } => {
                self.world_border
                    .lerp_size(old_diameter, new_diameter, speed_ms);
            }
            WorldEvent::ChunkLightUpdate {
                chunk_x,
                chunk_z,
                light,
                ..
            } => {
                let dim_key = match self.dimension {
                    Dimension::Overworld => "minecraft:overworld",
                    Dimension::Nether => "minecraft:the_nether",
                    Dimension::TheEnd => "minecraft:the_end",
                };
                let min_sec_y = self
                    .registry_store
                    .dimension_type_by_name(dim_key)
                    .map(|d| d.min_y.div_euclid(16))
                    .unwrap_or_else(|| self.dimension.min_section_y());
                if let Some(light_data) = light {
                    let sky_secs = light_data.sky_sections(min_sec_y);
                    let block_secs = light_data.block_sections(min_sec_y);
                    for &(sy, data) in &sky_secs {
                        let sp = rc_world::SectionPos::new(chunk_x, sy, chunk_z);
                        match data {
                            Some(rc_proto::light_packet::CompactNibbleArray::Uniform(lvl)) => {
                                self.world.apply_sky_light_uniform(sp, *lvl);
                            }
                            Some(rc_proto::light_packet::CompactNibbleArray::Dense(buf)) => {
                                self.world.apply_sky_light_section(sp, buf);
                            }
                            None => self.world.clear_sky_light_section(sp),
                        }
                    }
                    for &(sy, data) in &block_secs {
                        let sp = rc_world::SectionPos::new(chunk_x, sy, chunk_z);
                        match data {
                            Some(rc_proto::light_packet::CompactNibbleArray::Uniform(lvl)) => {
                                self.world.apply_block_light_uniform(sp, *lvl);
                            }
                            Some(rc_proto::light_packet::CompactNibbleArray::Dense(buf)) => {
                                self.world.apply_block_light_section(sp, buf);
                            }
                            None => self.world.clear_block_light_section(sp),
                        }
                    }
                    server_lit_cols.insert((chunk_x, chunk_z));
                    let mut touched_ys = std::collections::HashSet::new();
                    for &(sy, _) in &sky_secs {
                        touched_ys.insert(sy);
                    }
                    for &(sy, _) in &block_secs {
                        touched_ys.insert(sy);
                    }
                    for sy in touched_ys {
                        for (dx, dy, dz) in [
                            (0, 0, 0),
                            (-1, 0, 0),
                            (1, 0, 0),
                            (0, -1, 0),
                            (0, 1, 0),
                            (0, 0, -1),
                            (0, 0, 1),
                        ] {
                            let sp = rc_world::SectionPos::new(chunk_x + dx, sy + dy, chunk_z + dz);
                            if self.world.section(sp).is_some_and(|s| !s.is_empty()) {
                                dirty_sections.push(sp);
                            }
                        }
                    }
                } else {
                    for sy in -4..=20 {
                        let sp = rc_world::SectionPos::new(chunk_x, sy, chunk_z);
                        if self.world.section(sp).is_some() {
                            dirty_sections.push(sp);
                        }
                    }
                }
            }
            WorldEvent::BedrockChunkPublisher { .. } => {}
            WorldEvent::CookieRequest { key } => {
                if let Some(net) = self.net.as_ref() {
                    let payload = self.registry_store.get_cookie(&key).map(|v| v.to_vec());
                    net.send_cookie_response(key, payload);
                }
            }
            WorldEvent::StoreCookie { key, payload } => {
                self.registry_store.store_cookie(key, payload);
            }
            WorldEvent::BlockEvent {
                x,
                y,
                z,
                action_id,
                action_param,
                ..
            } => {
                let st = self.world.get_block(x, y, z);
                let props = self.registry.get(st);
                let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                if short == "note_block" {
                    // N36 (v205): Note Block 16 instruments + 0..=24 semitone pitch formula
                    let inst = if action_id == 0 {
                        let below = self.world.get_block(x, y - 1, z);
                        let below_name = self.registry.get(below).name.as_ref();
                        crate::audio::note_block_instrument_from_block_below(below_name)
                    } else {
                        action_id
                    };
                    let note = action_param.clamp(0, 24);
                    self.audio.play_note_block([x, y, z], inst, note);
                    self.subtitles.push(
                        "Note Block plays",
                        [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5],
                    );
                } else if short == "piston" || short == "sticky_piston" {
                    let dir = match action_param & 7 {
                        0 => [0, -1, 0],
                        1 => [0, 1, 0],
                        2 => [0, 0, -1],
                        3 => [0, 0, 1],
                        4 => [-1, 0, 0],
                        _ => [1, 0, 0],
                    };
                    let extending = action_id == 0;
                    let col = if short == "sticky_piston" {
                        [0.46, 0.66, 0.34]
                    } else {
                        [0.68, 0.56, 0.36]
                    };
                    self.block_entities
                        .trigger_piston_move([x, y, z], dir, extending, col);
                } else if action_id == 1 {
                    if short == "bell" {
                        self.block_entities
                            .sync_block_entity_from_props([x, y, z], props);
                        self.block_entities
                            .trigger_bell_ring([x, y, z], action_param);
                        self.subtitles
                            .push("Bell rings", [x as f32, y as f32, z as f32]);
                    } else {
                        if rc_mesh::is_chest_block_entity_name(short)
                            || rc_mesh::is_shulker_box_block_entity_name(short)
                        {
                            self.block_entities
                                .sync_block_entity_from_props([x, y, z], props);
                        }
                        self.block_entities
                            .set_container_open_count([x, y, z], action_param);
                        let sub = if rc_mesh::is_shulker_box_block_entity_name(short) {
                            if action_param > 0 {
                                "Shulker Box opens"
                            } else {
                                "Shulker Box closes"
                            }
                        } else if action_param > 0 {
                            "Chest opens"
                        } else {
                            "Chest closes"
                        };
                        self.subtitles.push(sub, [x as f32, y as f32, z as f32]);
                    }
                }
            }
            WorldEvent::StartConfiguration => {
                // N27/F34: Clear old world, VRAM, entities, HUD & container state while TCP stays open.
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, true);
                self.set_toast("正在动态重新配置服务器状态...");
            }
            WorldEvent::TransferServer { host, port } => {
                self.push_chat(format!("Transferring to {host}:{port} (Intent=3)..."));
                self.set_toast(format!("跨服跳转 -> {host}:{port}"));
                let cookies = self.registry_store.cookies.clone();
                let mojang_sess = self.active_mojang_session();
                self.clear_session_data(true);
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, true);
                self.net = Some(NetBridge::spawn_transfer(
                    host,
                    port,
                    self.active_username.clone(),
                    None,
                    self.edition_state.edition,
                    cookies,
                    mojang_sess,
                ));
            }
            WorldEvent::DimensionRespawn { dimension_name, .. } => {
                self.clear_transient_world_caches(dirty_sections, server_lit_cols, false);
                self.dimension = Dimension::from_identifier(&dimension_name);
                self.set_toast(format!("Dimension -> {}", dimension_name));
            }
            WorldEvent::BlockEntityData {
                x,
                y,
                z,
                kind,
                sign_text,
                banner_patterns,
                campfire_items,
                spawner_entity,
                command_block,
                structure_block,
            } => {
                let st = self.world.get_block(x, y, z);
                let props = self.registry.get(st);
                let bname = props.name.as_ref();
                let short = bname.strip_prefix("minecraft:").unwrap_or(bname);
                if rc_mesh::is_dynamic_block_entity_only_name(short) || short == "enchanting_table"
                {
                    self.block_entities
                        .sync_block_entity_from_props([x, y, z], props);
                } else if bname.contains("banner") {
                    let color = if bname.contains("light_blue") {
                        [0.23, 0.70, 0.85]
                    } else if bname.contains("light_gray") {
                        [0.62, 0.62, 0.59]
                    } else if bname.contains("orange") {
                        [0.98, 0.50, 0.11]
                    } else if bname.contains("magenta") {
                        [0.78, 0.31, 0.74]
                    } else if bname.contains("yellow") {
                        [0.92, 0.78, 0.20]
                    } else if bname.contains("lime") {
                        [0.50, 0.78, 0.15]
                    } else if bname.contains("pink") {
                        [0.95, 0.55, 0.67]
                    } else if bname.contains("gray") {
                        [0.28, 0.31, 0.32]
                    } else if bname.contains("cyan") {
                        [0.09, 0.61, 0.62]
                    } else if bname.contains("purple") {
                        [0.54, 0.20, 0.72]
                    } else if bname.contains("blue") {
                        [0.22, 0.36, 0.78]
                    } else if bname.contains("brown") {
                        [0.51, 0.33, 0.20]
                    } else if bname.contains("green") {
                        [0.24, 0.56, 0.22]
                    } else if bname.contains("red") {
                        [0.78, 0.20, 0.18]
                    } else if bname.contains("black") {
                        [0.14, 0.14, 0.16]
                    } else {
                        [0.90, 0.88, 0.84]
                    };
                    self.block_entities.register_banner([x, y, z], 0.0, color);
                } else {
                    let is_chest_be = self
                        .registry_store
                        .resolve_block_entity_type_name(kind)
                        .map(|n| {
                            let s = n.strip_prefix("minecraft:").unwrap_or(n);
                            matches!(s, "chest" | "trapped_chest" | "ender_chest" | "copper_chest")
                        })
                        .unwrap_or(kind == 1 || kind == 2);
                    if is_chest_be || bname.contains("chest") {
                        self.block_entities.register_chest([x, y, z], 0.0);
                    }
                }
                if let Some(nbt) = sign_text {
                    self.block_entities.set_sign_nbt_text([x, y, z], &nbt);
                    if self.vanilla_modals.sign_editor_open
                        && self.vanilla_modals.sign_pos == [x, y, z]
                        && self.vanilla_modals.sign_lines.iter().all(|l| l.is_empty())
                    {
                        self.vanilla_modals.sign_lines = if self.vanilla_modals.sign_is_front {
                            nbt.front_text.lines.clone()
                        } else {
                            nbt.back_text.lines.clone()
                        };
                    }
                }
                if !banner_patterns.is_empty() {
                    self.block_entities
                        .set_banner_patterns([x, y, z], banner_patterns);
                }
                if campfire_items.iter().any(|s| s.is_some()) {
                    self.block_entities
                        .set_campfire_items([x, y, z], campfire_items);
                }
                if let Some(ent_id) = spawner_entity {
                    let is_trial = short == "trial_spawner";
                    self.block_entities
                        .set_spawner_entity([x, y, z], ent_id, is_trial);
                }
                if let Some(cmd_nbt) = command_block {
                    let mode = match short {
                        "chain_command_block" => 0,
                        "repeating_command_block" => 1,
                        _ => 2,
                    };
                    let conditional = props
                        .state_properties
                        .as_deref()
                        .is_some_and(|p| p.contains("conditional=true"));
                    self.block_entities.set_command_block_nbt(
                        [x, y, z],
                        &cmd_nbt,
                        mode,
                        conditional,
                    );
                    if self.vanilla_modals.cmd_block_open
                        && self.vanilla_modals.cmd_block_pos == [x, y, z]
                        && self.vanilla_modals.cmd_block_command.is_empty()
                    {
                        let data = self.block_entities.command_blocks.get(&[x, y, z]).cloned();
                        self.vanilla_modals
                            .open_command_block([x, y, z], mode, data.as_ref());
                    }
                }
                if let Some(sb_nbt) = structure_block {
                    self.block_entities
                        .set_structure_block_nbt([x, y, z], &sb_nbt);
                    if self.vanilla_modals.struct_block_open
                        && self.vanilla_modals.struct_block_pos == [x, y, z]
                    {
                        let data = self
                            .block_entities
                            .structure_blocks
                            .get(&[x, y, z])
                            .cloned();
                        self.vanilla_modals
                            .open_structure_block([x, y, z], data.as_ref());
                    }
                }
            }
            WorldEvent::LevelEvent {
                event,
                x,
                y,
                z,
                data,
            } => match event {
                1006 | 1012 => self.audio.play(SoundEvent::BreakWood),
                1010 => {
                    // N36 (v205): Jukebox play record — strictly via dynamic `minecraft:jukebox_song` registry name
                    let title_opt = self
                        .registry_store
                        .resolve_jukebox_song_name(data)
                        .and_then(|song_name| self.audio.play_jukebox([x, y, z], song_name));
                    if let Some(title) = title_opt {
                        self.mp_hud.set_action_bar(format!("正在播放：{}", title));
                        self.subtitles.push(
                            format!("Jukebox: {title}"),
                            [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5],
                        );
                    } else {
                        self.audio.stop_jukebox([x, y, z]);
                    }
                }
                1011 => {
                    // N36 (v205): Jukebox stop record
                    self.audio.stop_jukebox([x, y, z]);
                }
                2001 => {
                    let b = self.world.get_block(x, y, z);
                    let (tid, tint) = self.particle_tile_and_tint(b, [x, y, z]);
                    self.particles
                        .spawn_block_break_textured([x, y, z], b, tid, tint);
                    let grp = crate::vanilla_sounds::BlockSoundGroup::from_block_name(
                        self.registry.get(b).name.as_ref(),
                    );
                    self.audio.play_block_sound(
                        grp,
                        crate::vanilla_sounds::BlockSoundKind::Break,
                        [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5],
                    );
                }
                _ => {}
            },
            WorldEvent::KeepAlive { .. }
            | WorldEvent::Ping { .. }
            | WorldEvent::ChunkBatchFinished { .. } => {}
            other => return Some(other),
        }
        None
    }

}
