//! Fixed-timestep player physics, mobs, projectiles, weather, ambient FX & audio listener step for `App`.

use super::*;

impl App {
    pub(crate) fn step_simulation(&mut self, dt: f32, elapsed: f32) {
        // Exact Vanilla Minecraft 20-minute full day cycle (TAU / 1200.0 rad/s), paused in PauseMenu
        if self.screen != ScreenState::PauseMenu && self.net.is_none() {
            let time_speed = if self.fast_time { 0.18 } else { std::f32::consts::TAU / 1200.0 };
            let next_sun = self.sun_angle + dt * time_speed;
            if next_sun >= std::f32::consts::TAU {
                self.day_count = self.day_count.wrapping_add(1);
                self.inventory.villager_trader.restock();
                self.inventory.villager_trader.reset_daily_restocks();
            }
            self.sun_angle = next_sun % std::f32::consts::TAU;
        }
        self.entities.step_demo(dt);
        self.mp_hud.step(dt);
        self.server_pinger.poll();
        self.particles.step(dt);
        if self.autosave_indicator_timer > 0.0 {
            self.autosave_indicator_timer = (self.autosave_indicator_timer - dt).max(0.0);
        }
        // Periodic Vanilla ambient FX (torches, campfire smoke plumes, sulfur hot-spring steam & canopy leaves)
        self.torch_fx_accum += dt;
        if self.torch_fx_accum >= 0.18 {
            self.torch_fx_accum = 0.0;
            let holding_barrier = self.inventory.selected_item_name().to_ascii_lowercase().contains("barrier");
            ambient_fx::step_nearby_ambient_fx(
                &self.world,
                &self.registry,
                Vec3::new(
                    self.player.pos.x as f32,
                    self.player.pos.y as f32,
                    self.player.pos.z as f32,
                ),
                &mut self.particles,
                holding_barrier,
            );
        }
        let open_chest = if self.screen == ScreenState::Chest {
            if let Some(pos) = self.chests.active_pos {
                let blk = self.world.get_block(pos[0], pos[1], pos[2]);
                let is_chest = blk == rc_data::blocks::CHEST
                    || self.registry.get(blk).name.to_ascii_lowercase().contains("chest");
                if is_chest {
                    Some(pos)
                } else {
                    self.chests.active_pos = None;
                    self.screen = ScreenState::InGame;
                    self.block_entities.remove_at(pos);
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        self.block_entities.step(dt, self.camera.pos, open_chest, &mut self.particles);
        if !self.block_entities.completed_campfire_drops.is_empty() {
            let cooked: Vec<([i32; 3], &'static str)> =
                self.block_entities.completed_campfire_drops.drain(..).collect();
            for (pos, item_id) in cooked {
                let col = self
                    .inventory
                    .find_catalog_idx(item_id)
                    .map(|idx| self.inventory.catalog[idx].hand_color)
                    .unwrap_or([0.78, 0.48, 0.28]);
                self.drops.spawn(
                    Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32 + 0.65, pos[2] as f32 + 0.5),
                    item_id,
                    1,
                    col,
                );
            }
        }
        let hopper_ready: Vec<[i32; 3]> =
            self.block_entities.hopper_transfer_ready.drain(..).collect();
        if self.net.is_none() {
            // Tick all background per-coordinate furnaces (non-active coordinates)
            for (&fpos, fstate) in &mut self.block_entities.furnaces {
                if self.block_entities.active_furnace_pos != Some(fpos) {
                    crate::inventory::PlayerInventory::step_furnace_state(
                        fstate,
                        &self.inventory.catalog,
                        dt,
                    );
                }
            }

            // Real Vanilla hopper item transfers (0.4s cooldown): pull from chest/furnace/drops above -> push below
            for [hx, hy, hz] in hopper_ready {
                let above = [hx, hy + 1, hz];
                let below = [hx, hy - 1, hz];
                let below_blk = self.world.get_block(below[0], below[1], below[2]);
                let below_name = self.registry.get(below_blk).name.to_ascii_lowercase();
                let below_is_chest = below_blk == rc_data::blocks::CHEST || below_name.contains("chest");
                let below_is_furnace = below_blk == rc_data::blocks::FURNACE
                    || below_name.contains("furnace")
                    || below_name.contains("smoker");
                if !below_is_chest && !below_is_furnace {
                    continue;
                }
                if below_is_furnace
                    && self.block_entities.active_furnace_pos != Some(below)
                    && !self.block_entities.furnaces.contains_key(&below)
                {
                    let variant = if below_name.contains("blast_furnace") {
                        crate::block_entities::FurnaceVariant::BlastFurnace
                    } else if below_name.contains("smoker") {
                        crate::block_entities::FurnaceVariant::Smoker
                    } else {
                        crate::block_entities::FurnaceVariant::Furnace
                    };
                    self.block_entities.register_furnace_state(below, variant);
                }

                // Helper to probe whether `below` can accept `cat_idx`
                let can_push_below = |cat_idx: usize,
                                      chests: &crate::chest::ChestStore,
                                      be: &crate::block_entities::BlockEntityStore,
                                      active_f: &crate::inventory::FurnaceState,
                                      cat: &[crate::inventory::ItemDef]|
                 -> bool {
                    let Some(def) = cat.get(cat_idx) else {
                        return false;
                    };
                    if below_is_chest {
                        return chests.can_insert_one_at(below, cat_idx, def.max_stack);
                    }
                    let f = if be.active_furnace_pos == Some(below) {
                        Some(active_f)
                    } else {
                        be.furnaces.get(&below)
                    };
                    let Some(f) = f else {
                        return false;
                    };
                    if f.variant.accepts_input(def.id) {
                        match &f.input {
                            None => true,
                            Some(st) => st.catalog_idx == cat_idx && st.count < 64,
                        }
                    } else if rc_data::recipes::fuel_burn_secs(def.id) > 0.0 {
                        match &f.fuel {
                            None => true,
                            Some(st) => st.catalog_idx == cat_idx && st.count < 64,
                        }
                    } else {
                        false
                    }
                };

                // 1) Try pulling from chest above, 2) furnace output above, 3) dropped item above
                let above_blk = self.world.get_block(above[0], above[1], above[2]);
                let above_name = self.registry.get(above_blk).name.to_ascii_lowercase();
                let above_is_chest = above_blk == rc_data::blocks::CHEST || above_name.contains("chest");
                let above_is_furnace = above_blk == rc_data::blocks::FURNACE
                    || above_name.contains("furnace")
                    || above_name.contains("smoker");

                let pulled_cat: Option<usize> = if above_is_chest {
                    self.chests
                        .peek_first_item(above)
                        .filter(|&cid| {
                            can_push_below(
                                cid,
                                &self.chests,
                                &self.block_entities,
                                &self.inventory.furnace,
                                &self.inventory.catalog,
                            )
                        })
                        .and_then(|_| self.chests.take_one_from(above))
                } else if above_is_furnace {
                    let peek_out = if self.block_entities.active_furnace_pos == Some(above) {
                        self.inventory.furnace.output.as_ref().map(|s| s.catalog_idx)
                    } else {
                        self.block_entities
                            .furnaces
                            .get(&above)
                            .and_then(|f| f.output.as_ref().map(|s| s.catalog_idx))
                    };
                    if let Some(cid) = peek_out.filter(|&cid| {
                        can_push_below(
                            cid,
                            &self.chests,
                            &self.block_entities,
                            &self.inventory.furnace,
                            &self.inventory.catalog,
                        )
                    }) {
                        let f_mut = if self.block_entities.active_furnace_pos == Some(above) {
                            Some(&mut self.inventory.furnace)
                        } else {
                            self.block_entities.furnaces.get_mut(&above)
                        };
                        if let Some(f) = f_mut {
                            if let Some(out) = f.output.as_mut() {
                                if out.count > 1 {
                                    out.count -= 1;
                                } else {
                                    f.output = None;
                                }
                            }
                        }
                        Some(cid)
                    } else {
                        None
                    }
                } else if let Some(drop_id) = self.drops.take_one_above([hx, hy, hz]) {
                    if let Some(cid) = self.inventory.find_catalog_idx(&drop_id) {
                        if can_push_below(
                            cid,
                            &self.chests,
                            &self.block_entities,
                            &self.inventory.furnace,
                            &self.inventory.catalog,
                        ) {
                            Some(cid)
                        } else {
                            let col = self.inventory.catalog[cid].hand_color;
                            self.drops.spawn(
                                Vec3::new(hx as f32 + 0.5, hy as f32 + 1.1, hz as f32 + 0.5),
                                &drop_id,
                                1,
                                col,
                            );
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some(cid) = pulled_cat {
                    let def = &self.inventory.catalog[cid];
                    if below_is_chest {
                        self.chests.insert_one_at(below, cid, def.max_stack);
                    } else if below_is_furnace {
                        let f_mut = if self.block_entities.active_furnace_pos == Some(below) {
                            Some(&mut self.inventory.furnace)
                        } else {
                            self.block_entities.furnaces.get_mut(&below)
                        };
                        if let Some(f) = f_mut {
                            if f.variant.accepts_input(def.id) {
                                match f.input.as_mut() {
                                    Some(st) if st.catalog_idx == cid && st.count < 64 => st.count += 1,
                                    None => f.input = Some(crate::inventory::ItemStack { catalog_idx: cid, count: 1 }),
                                    _ => {}
                                }
                            } else if rc_data::recipes::fuel_burn_secs(def.id) > 0.0 {
                                match f.fuel.as_mut() {
                                    Some(st) if st.catalog_idx == cid && st.count < 64 => st.count += 1,
                                    None => f.fuel = Some(crate::inventory::ItemStack { catalog_idx: cid, count: 1 }),
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }

            let player_pos_v3 = Vec3::new(
                self.player.pos.x as f32,
                self.player.pos.y as f32,
                self.player.pos.z as f32,
            );
            for (beacon_lvl, primary_effect) in
                self.block_entities.player_beacon_effects(player_pos_v3)
            {
                self.inventory.add_effect(primary_effect, 9.0);
                if beacon_lvl >= 4 {
                    self.inventory.add_effect(StatusEffectKind::Regeneration, 9.0);
                }
            }
            let pbx_w = self.player.pos.x.floor() as i32;
            let pby_w = self.player.pos.y.floor() as i32;
            let pbz_w = self.player.pos.z.floor() as i32;
            let biome_now = rc_data::biomes::sample_biome(
                pbx_w,
                pbz_w,
                pby_w,
                9 + crate::worldgen::OVERWORLD_Y_SHIFT,
            );
            // Cache column roof Y lazily per (wx, wz) in this frame so 420 raindrops don't rescan the world
            let mut roof_cache = std::collections::HashMap::<(i32, i32), f32>::with_capacity(64);
            let world_ref = &self.world;
            let struck = self.weather.step_in_biome(dt, self.camera.pos, biome_now, |wx, wz| {
                *roof_cache.entry((wx, wz)).or_insert_with(|| {
                    for y in (-64..=120).rev() {
                        if world_ref.get_block(wx, y, wz) != BlockStateId::AIR {
                            return (y + 1) as f32;
                        }
                    }
                    -64.0
                })
            });
            if struck {
                let hash = ((elapsed.to_bits() as u64).wrapping_mul(6364136223846793005)) ^ (self.day_count as u64);
                let ox = ((hash & 0x1F) as i32) - 16;
                let oz = (((hash >> 8) & 0x1F) as i32) - 16;
                let strike_pos = crate::weather::resolve_lightning_strike(
                    [pbx_w.saturating_add(ox), pby_w, pbz_w.saturating_add(oz)],
                    &self.block_entities.lightning_rods,
                );
                let sp = [
                    strike_pos[0] as f32 + 0.5,
                    strike_pos[1] as f32 + 1.0,
                    strike_pos[2] as f32 + 0.5,
                ];
                self.particles.spawn_crit_stars(Vec3::from_array(sp));
                let dx = strike_pos[0] as i64 - pbx_w as i64;
                let dz = strike_pos[2] as i64 - pbz_w as i64;
                if dx * dx + dz * dz <= 36 {
                    self.audio.play_at(SoundEvent::Hurt, sp);
                }
            }
        }
        if !self.mobs.recent_death_puffs.is_empty() {
            let puffs: Vec<Vec3> = self.mobs.recent_death_puffs.drain(..).collect();
            for p in puffs {
                self.particles.spawn_death_puff(p);
            }
        }
        if !self.mobs.recent_explosions.is_empty() {
            let explosions: Vec<Vec3> = self.mobs.recent_explosions.drain(..).collect();
            for p in explosions {
                self.particles.spawn_death_puff(p);
                self.audio.play(SoundEvent::Hurt);
            }
        }
        self.damage_flash = (self.damage_flash - dt * 2.4).max(0.0);
        let uw_target = if self.is_eye_underwater() { 1.0 } else { 0.0 };
        self.underwater_blend += (uw_target - self.underwater_blend) * (dt * 6.0).min(1.0);
        let sneaking_now = self.is_sneaking();
        let sprinting_now = self.is_sprinting();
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
        let moving_now = self.settings.controls.is_action_pressed(0, &self.keys)
            || self.settings.controls.is_action_pressed(1, &self.keys)
            || self.settings.controls.is_action_pressed(2, &self.keys)
            || self.settings.controls.is_action_pressed(3, &self.keys)
            || self.player.vel.x.abs() > 0.05
            || self.player.vel.z.abs() > 0.05;
        self.edition_state.step(dt, moving_now, sneaking_now, sprinting_now);

        // Live orbiting 3D panoramic camera while on Main Menu
        if self.screen == ScreenState::MainMenu {
            let angle = elapsed * 0.025;
            let radius = 19.0;
            let cx = 8.5 + angle.cos() * radius;
            let cz = 5.5 + angle.sin() * radius;
            let cy = 22.5 + (elapsed * 0.08).sin() * 0.6;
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
            if let Some(outcome) = self.mobs.apply_projectile_hit(
                hit.mob_idx,
                total_arrow_dmg,
                hit.knockback_dir,
                &self.world,
                &self.registry,
            ) {
                self.audio.play(SoundEvent::Hurt);
                self.particles.spawn_crit_stars(hit.hit_pos);
                if outcome.killed {
                    self.inventory.add_xp_points(outcome.xp);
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
            && self.is_sprinting()
            && (self.settings.controls.is_action_pressed(0, &self.keys)
                || self.settings.controls.is_action_pressed(1, &self.keys)
                || self.settings.controls.is_action_pressed(2, &self.keys)
                || self.settings.controls.is_action_pressed(3, &self.keys));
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
                        let (tid, tint) = self.particle_tile_and_tint(blk, hit.block); self.particles.spawn_mining_chip_textured(hit.block, blk, tid, tint);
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

        self.audio.set_listener(self.camera.pos.to_array(), self.camera.right().to_array());
        if self.fly_mode {
            let mut dir = Vec3::ZERO;
            let forward = self.camera.forward();
            let right = self.camera.right();
            if self.settings.controls.is_action_pressed(0, &self.keys) { dir += forward; }
            if self.settings.controls.is_action_pressed(1, &self.keys) { dir -= forward; }
            if self.settings.controls.is_action_pressed(3, &self.keys) { dir += right; }
            if self.settings.controls.is_action_pressed(2, &self.keys) { dir -= right; }
            if self.settings.controls.is_action_pressed(4, &self.keys) { dir += Vec3::Y; }
            if self.settings.controls.is_action_pressed(5, &self.keys) { dir -= Vec3::Y; }
            if dir.length_squared() > 0.0 {
                let base_speed = self.camera.speed * self.fly_speed_mult;
                let speed = if self.settings.controls.is_action_pressed(6, &self.keys) {
                    base_speed * 1.8
                } else {
                    base_speed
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
            self.fall_peak_y = self.player.pos.y;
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
        let kb_forward = (self.settings.controls.is_action_pressed(0, &self.keys) as i32
            - self.settings.controls.is_action_pressed(1, &self.keys) as i32) as f64;
        let kb_strafe = (self.settings.controls.is_action_pressed(3, &self.keys) as i32
            - self.settings.controls.is_action_pressed(2, &self.keys) as i32) as f64;
        let forward = (kb_forward + gp.move_y as f64 + touch_fwd as f64).clamp(-1.0, 1.0);
        let strafe = (kb_strafe + gp.move_x as f64 + touch_strafe as f64).clamp(-1.0, 1.0);
        let sprint_kb = if self.settings.controls.sprint_toggle {
            self.sprint_toggled_on
        } else {
            self.settings.controls.is_action_pressed(6, &self.keys)
        };
        let sneak_kb = if self.settings.controls.sneak_toggle {
            self.sneak_toggled_on
        } else {
            self.settings.controls.is_action_pressed(5, &self.keys)
        };
        let input = MoveInput {
            forward,
            strafe,
            yaw: self.camera.yaw as f64,
            jump: self.settings.controls.is_action_pressed(4, &self.keys)
                || gp.jump_held
                || self.touch.jump_held()
                || (self.settings.controls.auto_jump
                    && self.player.on_ground
                    && forward > 0.15
                    && {
                        let fwd = self.camera.forward();
                        let hlen = (fwd.x * fwd.x + fwd.z * fwd.z).sqrt().max(0.001);
                        let ax = (self.player.pos.x + (fwd.x / hlen) as f64 * 0.65).floor() as i32;
                        let ay = self.player.pos.y.floor() as i32;
                        let az = (self.player.pos.z + (fwd.z / hlen) as f64 * 0.65).floor() as i32;
                        let b0 = self.world.get_block(ax, ay, az);
                        let b1 = self.world.get_block(ax, ay + 1, az);
                        let b2 = self.world.get_block(ax, ay + 2, az);
                        self.registry.is_solid(b0) && !self.registry.is_solid(b1) && !self.registry.is_solid(b2)
                    }),
            sprint: sprint_kb || gp.sprint_held || self.touch.sprint_held(vp_w, vp_h),
            sneak: sneak_kb || gp.sneak_held || self.touch.sneak_toggled,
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
            let fx_p = self.player.pos.x.floor() as i32;
            let fy_p = self.player.pos.y.floor() as i32;
            let fz_p = self.player.pos.z.floor() as i32;
            let feet_blk = self.world.get_block(fx_p, fy_p, fz_p);
            let body_blk = self.world.get_block(fx_p, (self.player.pos.y + 0.9).floor() as i32, fz_p);
            let feet_in_water = feet_blk == WATER;
            let feet_name = self.registry.get(feet_blk).name.as_ref();
            let body_name = self.registry.get(body_blk).name.as_ref();
            let special_surface = if feet_name.contains("ladder")
                || feet_name.contains("vine")
                || body_name.contains("ladder")
                || body_name.contains("vine")
            {
                rc_sim::vanilla_physics::SurfaceKind::LadderOrVine
            } else if feet_name.contains("cobweb") || body_name.contains("cobweb") {
                rc_sim::vanilla_physics::SurfaceKind::Cobweb
            } else if feet_in_water {
                let below_name = self.registry.get(self.world.get_block(fx_p, fy_p - 1, fz_p)).name.as_ref();
                if below_name.contains("soul_sand") {
                    rc_sim::vanilla_physics::SurfaceKind::BubbleUp
                } else if below_name.contains("magma") {
                    rc_sim::vanilla_physics::SurfaceKind::BubbleDown
                } else {
                    rc_sim::vanilla_physics::SurfaceKind::Normal
                }
            } else {
                rc_sim::vanilla_physics::SurfaceKind::Normal
            };
            if special_surface != rc_sim::vanilla_physics::SurfaceKind::Normal {
                let mut v = [self.player.vel.x, self.player.vel.y, self.player.vel.z];
                rc_sim::vanilla_physics::step_special_vertical(
                    &mut v,
                    special_surface,
                    input.jump || (forward > 0.1 && !input.sneak),
                    input.sneak,
                );
                self.player.vel = SimVec3::new(v[0], v[1], v[2]);
                self.fall_peak_y = self.player.pos.y;
            }
            if underwater || feet_in_water {
                self.fall_peak_y = self.player.pos.y;
                // 1.13 Update Aquatic: sprint-swimming propulsion along look vector
                if input.sprint && underwater && forward > 0.0 {
                    let look_dir = self.camera.forward();
                    self.player.vel.x += look_dir.x as f64 * 0.028;
                    self.player.vel.y += look_dir.y as f64 * 0.022;
                    self.player.vel.z += look_dir.z as f64 * 0.028;
                }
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
                    if fall_dist > 3.5 && !underwater && !feet_in_water {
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

        if self.net.is_some() {
            let delta = SimVec3::new(
                self.player.pos.x - self.player.prev_pos.x,
                self.player.pos.y - self.player.prev_pos.y,
                self.player.pos.z - self.player.prev_pos.z,
            );
            let posture = if self.elytra_gliding {
                rc_sim::reconciliation::MovementPosture::Elytra
            } else if self.is_eye_underwater() {
                rc_sim::reconciliation::MovementPosture::Swim
            } else if self.player.sneaking {
                rc_sim::reconciliation::MovementPosture::Sneak
            } else if sprinting {
                rc_sim::reconciliation::MovementPosture::Sprint
            } else {
                rc_sim::reconciliation::MovementPosture::Walk
            };
            let clamped = rc_sim::reconciliation::clamp_step_for_server(
                delta,
                posture,
                self.player.on_ground,
            );
            self.player.pos = SimVec3::new(
                self.player.prev_pos.x + clamped.x,
                self.player.prev_pos.y + clamped.y,
                self.player.prev_pos.z + clamped.z,
            );
        }

        self.reconciliation.decay_visual_offset(dt as f64);
        let alpha = self.tick_accum / TICK_DT_SECS;
        let eye = self.player.render_eye_pos(alpha);
        let is_swimming = self.is_eye_underwater() && sprinting && forward > 0.0;
        let eye_y = if is_swimming {
            // 1.13 Update Aquatic: 1-block horizontal swimming eye height
            self.player.pos.y + 0.62
        } else if self.settings.video.instant_sneak {
            self.player.pos.y
                + if self.player.sneaking {
                    rc_sim::PLAYER_SNEAK_EYE_HEIGHT
                } else {
                    rc_sim::PLAYER_EYE_HEIGHT
                }
        } else {
            eye.y
        };
        let smooth_eye = self
            .reconciliation
            .smoothed_render_pos(SimVec3::new(eye.x, eye_y, eye.z));
        self.camera.pos = Vec3::new(smooth_eye.x as f32, smooth_eye.y as f32, smooth_eye.z as f32);
    }
}
