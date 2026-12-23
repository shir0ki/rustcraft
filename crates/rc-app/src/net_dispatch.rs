//! Multiplayer network event pump & world/entity/HUD state synchronization for `App`.

use super::*;

impl App {
    pub(crate) fn pump_network(&mut self) {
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
        let mut server_lit_cols: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
        for ev in events {
            match ev {
                NetEvent::Connected { protocol_version } => {
                    self.net_protocol = Some(protocol_version);
                    self.connecting_mp_name = None;
                    self.connecting_mp_status.clear();
                    if self.screen == ScreenState::ConnectingLocalServer {
                        self.set_screen(ScreenState::InGame);
                    }
                    self.set_toast(format!("Connected (proto {protocol_version}) -> PLAY"));
                    self.push_chat(format!("CONNECTED TO SERVER (PROTOCOL {protocol_version})"));
                }
                NetEvent::RegistrySynced(synced) => {
                    for (k, v) in synced.registry_entries {
                        self.registry_store.register_registry_entries(k, v);
                    }
                    for (k, v) in synced.biomes {
                        self.registry_store.register_biome(k, v);
                    }
                    for (_, entry) in synced.biome_entries {
                        self.registry_store.register_biome_entry(entry);
                    }
                    for (_, entry) in synced.dimension_types {
                        self.registry_store.register_dimension_type(entry);
                    }
                    for entry in synced.enchantments {
                        self.registry_store.register_enchantment(entry);
                    }
                    for entry in synced.damage_types {
                        self.registry_store.register_damage_type(entry);
                    }
                    for (tag, ids) in synced.block_tags {
                        self.registry_store.register_tag(tag, ids.into_iter().collect());
                    }
                    for (k, v) in synced.cookies {
                        self.registry_store.store_cookie(k, v);
                    }
                    if !self.registry_store.biomes.is_empty()
                        || !self.registry_store.dimension_types.is_empty()
                    {
                        println!(
                            "[reg]   synced {} biomes, {} dims, {} enchants, {} damage_types",
                            self.registry_store.biomes.len(),
                            self.registry_store.dimension_types.len(),
                            self.registry_store.enchantments.len(),
                            self.registry_store.damage_types.len()
                        );
                    }
                }
                NetEvent::ChunkLoaded(chunk) => {
                    let min_sec_y = if chunk.sections.len() <= 16 {
                        0
                    } else {
                        self.dimension.min_section_y()
                    };
                    for (idx, sec) in chunk.sections.iter().enumerate() {
                        if let Some(bid) = sec.primary_biome {
                            self.section_biomes.insert(
                                SectionPos::new(chunk.chunk_x, min_sec_y + idx as i32, chunk.chunk_z),
                                bid,
                            );
                        }
                    }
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
                    WorldEvent::Teleport { x, y, z, yaw, pitch, teleport_id } => {
                        let corr = rc_sim::reconciliation::ServerCorrection {
                            teleport_id,
                            x,
                            y,
                            z,
                            vx: 0.0,
                            vy: 0.0,
                            vz: 0.0,
                            yaw,
                            pitch,
                            relatives: 0,
                        };
                        let outcome = self.reconciliation.apply_server_correction(
                            &corr,
                            self.player.pos,
                            self.player.vel,
                            self.camera.yaw.to_degrees(),
                            self.camera.pitch.to_degrees(),
                        );
                        let _ = self.reconciliation.take_pending_teleport_confirm();
                        self.player.pos = outcome.resolved_pos;
                        self.player.prev_pos = outcome.resolved_pos;
                        self.player.vel = outcome.resolved_vel;
                        self.fall_peak_y = outcome.resolved_pos.y;
                        let smooth = self.reconciliation.smoothed_render_pos(outcome.resolved_pos);
                        self.camera.pos = Vec3::new(
                            smooth.x as f32,
                            (smooth.y + self.player.eye_height) as f32,
                            smooth.z as f32,
                        );
                        self.camera.yaw = outcome.resolved_yaw.to_radians();
                        self.camera.pitch = outcome.resolved_pitch.to_radians().clamp(-1.54, 1.54);
                        if outcome.hard_snapped {
                            self.set_toast(format!(
                                "Teleported ({:.1}, {:.1}, {:.1})",
                                outcome.resolved_pos.x, outcome.resolved_pos.y, outcome.resolved_pos.z
                            ));
                        }
                    }
                    WorldEvent::Disconnect { reason } => {
                        self.net = None;
                        self.net_protocol = None;
                        self.clear_session_data(false);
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
                        let localized = crate::i18n::localize_server_chat(&message);
                        if self.vanilla_modals.is_muted(&localized) { continue; }
                        self.push_chat(localized);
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
                        let removed_count = self.world.unload_chunk_column(chunk_x, chunk_z);
                        if removed_count > 0 {
                            self.mesh_cache.retain(|sp, _| sp.x != chunk_x || sp.z != chunk_z);
                            let mut cols = std::collections::HashSet::with_capacity(1);
                            cols.insert((chunk_x, chunk_z));
                            if let Some(renderer) = self.renderer.as_mut() {
                                renderer.remove_chunk_columns(&cols);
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
                            let tilt_scale = self.settings.video.damage_tilt as f32 / 100.0;
                            self.camera.trigger_damage_tilt_scaled(if yaw >= 0.0 { 1.0 } else { -1.0 }, tilt_scale);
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
                        self.inventory.saturation = saturation.clamp(0.0, 20.0);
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
                    WorldEvent::ResourcePackPush { uuid, url, hash, forced, prompt } => {
                        self.net_cache.request_resource_pack(uuid, url.clone(), hash);
                        let label = prompt.unwrap_or_else(|| url.clone());
                        let tag = if forced { "REQUIRED" } else { "OPTIONAL" };
                        self.push_chat(format!("[ResourcePack/{tag}] Accepted: {label}"));
                        self.set_toast(format!("Resource Pack ({tag}) Accepted"));
                    }
                    WorldEvent::ResourcePackPop { .. } => {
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
                    WorldEvent::CustomPayload { channel, data } => {
                        if channel == "minecraft:brand" {
                            let mut c = 0usize;
                            if let Ok(brand) = rc_proto::read_string(&data, &mut c, 256) {
                                self.push_chat(format!("[Server] Brand: {brand}"));
                            }
                        }
                    }
                    WorldEvent::UpdateRecipes { property_set_count, stonecutter_count } => {
                        self.push_chat(format!(
                            "[Recipes] Synced {property_set_count} property sets, {stonecutter_count} stonecutter recipes"
                        ));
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
                    WorldEvent::ChunkLightUpdate { chunk_x, chunk_z, light, .. } => {
                        let min_sec_y = self.dimension.min_section_y();
                        if let Some(light_data) = light {
                            let sky_secs = light_data.sky_sections(min_sec_y);
                            let block_secs = light_data.block_sections(min_sec_y);
                            self.world.apply_server_chunk_light(
                                chunk_x,
                                chunk_z,
                                &sky_secs,
                                &block_secs,
                            );
                            server_lit_cols.insert((chunk_x, chunk_z));
                            let mut touched_ys = std::collections::HashSet::new();
                            for &(sy, _) in &sky_secs {
                                touched_ys.insert(sy);
                            }
                            for &(sy, _) in &block_secs {
                                touched_ys.insert(sy);
                            }
                            for sy in touched_ys {
                                let sp = rc_world::SectionPos::new(chunk_x, sy, chunk_z);
                                if self.world.section(sp).is_some() {
                                    dirty_sections.push(sp);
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
                        match self.screen {
                            ScreenState::Furnace => match property {
                                0 => self.inventory.furnace.burn_remaining = (value.max(0) as f32) / 20.0,
                                1 => self.inventory.furnace.burn_max = (value.max(1) as f32) / 20.0,
                                2 => self.inventory.furnace.smelt_progress = (value.max(0) as f32) / 20.0,
                                3 => self.inventory.furnace.smelt_duration = (value.max(1) as f32) / 20.0,
                                _ => {}
                            },
                            ScreenState::BrewingStand => match property {
                                0 => {
                                    let ticks_left = value.clamp(0, 400) as f32;
                                    self.inventory.brewing_stand.brew_secs =
                                        (400.0 - ticks_left) / 20.0;
                                }
                                1 => {
                                    self.inventory.brewing_stand.fuel_uses = value.clamp(0, 20) as u8;
                                }
                                _ => {}
                            },
                            _ => {}
                        }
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
                        let cookies = self.registry_store.cookies.clone();
                        self.clear_session_data(true);
                        self.net = Some(NetBridge::spawn_with_cookies(
                            host,
                            port,
                            self.active_username.clone(),
                            None,
                            self.edition_state.edition,
                            cookies,
                        ));
                    }
                    WorldEvent::DimensionRespawn { dimension_name } => {
                        self.world.clear();
                        self.mesh_cache.clear();
                        self.entities.clear();
                        self.remote_block_cracks.clear();
                        self.dimension = Dimension::from_identifier(&dimension_name);
                        let snap = self.snapshot_meshes();
                        if let Some(renderer) = self.renderer.as_mut() {
                            renderer.upload_meshes_with_biomes(snap);
                        }
                        self.set_toast(format!("Dimension -> {}", dimension_name));
                    }
                    WorldEvent::BlockEntityData { x, y, z, kind } => {
                        let st = self.world.get_block(x, y, z);
                        let bname = self.registry.get(st).name.as_ref();
                        if bname.contains("copper_chest") {
                            self.block_entities.register_chest_ex([x, y, z], 0.0, true);
                        } else if bname.contains("banner") {
                            let color = if bname.contains("red") {
                                [0.78, 0.20, 0.18]
                            } else if bname.contains("blue") {
                                [0.22, 0.36, 0.78]
                            } else if bname.contains("yellow") {
                                [0.92, 0.78, 0.20]
                            } else if bname.contains("green") {
                                [0.24, 0.56, 0.22]
                            } else if bname.contains("black") {
                                [0.14, 0.14, 0.16]
                            } else {
                                [0.90, 0.88, 0.84]
                            };
                            self.block_entities.register_banner([x, y, z], 0.0, color);
                        } else if kind == 1 || kind == 2 || bname.contains("chest") {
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
                            let b = self.world.get_block(x, y, z); let (tid, tint) = self.particle_tile_and_tint(b, [x, y, z]); self.particles.spawn_block_break_textured([x, y, z], b, tid, tint);
                            self.audio.play(SoundEvent::BreakStone);
                        }
                        _ => {}
                    },
                    WorldEvent::KeepAlive { .. }
                    | WorldEvent::ChunkBatchFinished { .. } => {}
                },
                NetEvent::Error(err) => {
                    self.set_toast(format!("连接失败: {err}"));
                    self.push_chat(format!("NET ERROR: {err}"));
                    if self.connecting_mp_name.take().is_some() || self.screen == ScreenState::ConnectingLocalServer {
                        self.connecting_mp_status.clear();
                        self.net = None;
                        self.vanilla_modals.disconnected_reason = Some(err);
                        self.set_screen(ScreenState::Multiplayer);
                    }
                }
            }
        }

        if !dirty_sections.is_empty() {
            dirty_sections.sort_unstable_by_key(|p| (p.x, p.y, p.z));
            dirty_sections.dedup();
            let has_sky = self.dimension == rc_world::dimension::Dimension::Overworld;
            let local_light_sections: Vec<SectionPos> = dirty_sections
                .iter()
                .copied()
                .filter(|sp| !server_lit_cols.contains(&(sp.x, sp.z)))
                .collect();
            if local_light_sections.len() > 24 && server_lit_cols.is_empty() {
                self.world.recompute_light_with_sky(&self.registry, has_sky);
            } else if !local_light_sections.is_empty() {
                let mut seen_cols: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
                for &sp in &local_light_sections {
                    if seen_cols.insert((sp.x, sp.z)) {
                        self.world.update_light_around_with_sky(
                            &self.registry,
                            sp.x * 16 + 8,
                            sp.y * 16 + 8,
                            sp.z * 16 + 8,
                            has_sky,
                        );
                    }
                }
            }
            let pcx = (self.player.pos.x.floor() as i32).div_euclid(16);
            let pcy = (self.player.pos.y.floor() as i32).div_euclid(16);
            let pcz = (self.player.pos.z.floor() as i32).div_euclid(16);
            self.async_mesher.set_player_focus(SectionPos::new(pcx, pcy, pcz));
            if dirty_sections.len() >= 8 {
                let reg_arc = std::sync::Arc::new(self.registry.clone());
                for sp in dirty_sections {
                    let window = std::sync::Arc::new(self.world.section_window(sp));
                    self.async_mesher.submit(sp, window, std::sync::Arc::clone(&reg_arc));
                }
            } else {
                let built: Vec<(SectionPos, SectionMesh)> = dirty_sections
                    .into_iter()
                    .map(|sp| (sp, mesh_section(&self.world, &self.registry, sp)))
                    .collect();
                for (sp, mesh) in built {
                    let tints = self.resolve_section_biome_tints(sp);
                    if let Some(renderer) = self.renderer.as_mut() {
                        renderer.upsert_section_mesh(sp, &mesh, tints);
                    }
                    if mesh.is_empty() {
                        self.mesh_cache.remove(&sp);
                    } else {
                        self.mesh_cache.insert(sp, mesh);
                    }
                }
            }
            // Reclaim far-away chunks, pending mesh jobs & GPU meshes beyond render distance (+2 buffer)
            let keep_radius = (self.settings.video.render_distance as i32).clamp(6, 32) + 2;
            self.async_mesher.cancel_outside(pcx, pcz, keep_radius);
            let unloaded = self.world.unload_chunks_outside(pcx, pcz, keep_radius);
            if !unloaded.is_empty() {
                let unloaded_set: std::collections::HashSet<(i32, i32)> = unloaded.into_iter().collect();
                self.mesh_cache.retain(|sp, _| !unloaded_set.contains(&(sp.x, sp.z)));
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.remove_chunk_columns(&unloaded_set);
                }
            }
        }
    }
}
