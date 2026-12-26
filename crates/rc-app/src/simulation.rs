//! Fixed-timestep player physics, mobs, projectiles, weather, ambient FX & audio listener step for `App`.

use super::*;

impl App {
    pub(crate) fn step_simulation(&mut self, dt: f32, elapsed: f32) {
        // Exact Vanilla Minecraft 20-minute full day cycle (TAU / 1200.0 rad/s), paused in PauseMenu
        if self.screen != ScreenState::PauseMenu && self.net.is_none() {
            let time_speed = if self.fast_time {
                0.18
            } else {
                std::f32::consts::TAU / 1200.0
            };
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
        // N35 (v204): Step situational streaming OGG music director on all screens (including Main Menu)
        let music_ctx = self.current_music_context();
        self.audio.step_music_director(dt, music_ctx);
        {
            let world_ref = &self.world;
            let reg_ref = &self.registry;
            self.particles.step_with_ground(dt, |bx, by, bz| {
                let b = world_ref.get_block(bx, by, bz);
                b != BlockStateId::AIR && reg_ref.get(b).solid
            });
        }
        if self.autosave_indicator_timer > 0.0 {
            self.autosave_indicator_timer = (self.autosave_indicator_timer - dt).max(0.0);
        }
        // Periodic Vanilla ambient FX (torches, campfire smoke plumes, sulfur hot-spring steam & canopy leaves)
        self.torch_fx_accum += dt;
        if self.torch_fx_accum >= 0.18 {
            self.torch_fx_accum = 0.0;
            let holding_barrier = self
                .inventory
                .selected_item_name()
                .to_ascii_lowercase()
                .contains("barrier");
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
                    || self
                        .registry
                        .get(blk)
                        .name
                        .to_ascii_lowercase()
                        .contains("chest");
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
        self.block_entities
            .step(dt, self.camera.pos, open_chest, &mut self.particles);
        if !self.block_entities.completed_campfire_drops.is_empty() {
            let cooked: Vec<([i32; 3], &'static str)> =
                std::mem::take(&mut self.block_entities.completed_campfire_drops);
            if self.net.is_none() {
            for (pos, item_id) in cooked {
                let col = self
                    .inventory
                    .find_catalog_idx(item_id)
                    .map(|idx| self.inventory.catalog[idx].hand_color)
                    .unwrap_or([0.78, 0.48, 0.28]);
                self.drops.spawn(
                    Vec3::new(
                        pos[0] as f32 + 0.5,
                        pos[1] as f32 + 0.65,
                        pos[2] as f32 + 0.5,
                    ),
                    item_id,
                    1,
                    col,
                );
            }
            }
        }
        let hopper_ready: Vec<[i32; 3]> =
            std::mem::take(&mut self.block_entities.hopper_transfer_ready);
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
                let below_is_chest =
                    below_blk == rc_data::blocks::CHEST || below_name.contains("chest");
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
                let above_is_chest =
                    above_blk == rc_data::blocks::CHEST || above_name.contains("chest");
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
                        self.inventory
                            .furnace
                            .output
                            .as_ref()
                            .map(|s| s.catalog_idx)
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
                                    Some(st) if st.catalog_idx == cid && st.count < 64 => {
                                        st.count += 1
                                    }
                                    None => {
                                        f.input = Some(crate::inventory::ItemStack {
                                            catalog_idx: cid,
                                            count: 1,
                                            components: None,
                                        })
                                    }
                                    _ => {}
                                }
                            } else if rc_data::recipes::fuel_burn_secs(def.id) > 0.0 {
                                match f.fuel.as_mut() {
                                    Some(st) if st.catalog_idx == cid && st.count < 64 => {
                                        st.count += 1
                                    }
                                    None => {
                                        f.fuel = Some(crate::inventory::ItemStack {
                                            catalog_idx: cid,
                                            count: 1,
                                            components: None,
                                        })
                                    }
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
                    self.inventory
                        .add_effect(StatusEffectKind::Regeneration, 9.0);
                }
            }
            let pbx_w = self.player.pos.x.floor() as i32;
            let pby_w = self.player.pos.y.floor() as i32;
            let pbz_w = self.player.pos.z.floor() as i32;
            let biome_now =
                rc_data::biomes::sample_biome(pbx_w, pbz_w, pby_w, 9 + crate::OVERWORLD_Y_SHIFT);
            // Cache column roof Y lazily per (wx, wz) in this frame so 420 raindrops don't rescan the world
            let mut roof_cache = std::collections::HashMap::<(i32, i32), f32>::with_capacity(64);
            let world_ref = &self.world;
            let struck = self
                .weather
                .step_in_biome(dt, self.camera.pos, biome_now, |wx, wz| {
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
                let hash = ((elapsed.to_bits() as u64).wrapping_mul(6364136223846793005))
                    ^ (self.day_count as u64);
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
                self.weather.spawn_lightning_bolt(Vec3::from_array(sp));
                self.particles.spawn_crit_stars(Vec3::from_array(sp));
                let dx = strike_pos[0] as i64 - pbx_w as i64;
                let dz = strike_pos[2] as i64 - pbz_w as i64;
                if dx * dx + dz * dz <= 36 {
                    self.audio.play_at(SoundEvent::Hurt, sp);
                }
            }
            // W44: High-frequency raindrop ground/water splashes & lava steam sizzles within 12 blocks
            if self.dimension == Dimension::Overworld
                && self.settings.video.detail_rain_snow
                && self.weather.rain_strength > 0.10
            {
                let samples = ((self.weather.rain_strength * 10.0) as usize).max(2);
                let base_hash = (elapsed.to_bits() as u64).wrapping_mul(6364136223846793005);
                let mut lava_sizzled = false;
                for s in 0..samples {
                    let h = base_hash.wrapping_add((s as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
                    let ox = ((h & 0x1F) as i32 % 25) - 12;
                    let oz = (((h >> 8) & 0x1F) as i32 % 25) - 12;
                    let wx = pbx_w + ox;
                    let wz = pbz_w + oz;
                    let b_col =
                        rc_data::biomes::sample_biome(wx, wz, pby_w, 9 + crate::OVERWORLD_Y_SHIFT);
                    if crate::weather::precipitation_for_biome(b_col, true)
                        != crate::weather::PrecipitationKind::Rain
                    {
                        continue;
                    }
                    let y_hi = (pby_w + 20).min(319);
                    let y_lo = (pby_w - 16).max(-64);
                    for y in (y_lo..=y_hi).rev() {
                        let blk = self.world.get_block(wx, y, wz);
                        if blk != BlockStateId::AIR {
                            let props = self.registry.get(blk);
                            let short =
                                props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
                            let fx = wx as f32 + (((h >> 16) & 0xFF) as f32 / 255.0);
                            let fz = wz as f32 + (((h >> 24) & 0xFF) as f32 / 255.0);
                            let top = Vec3::new(fx, (y + 1) as f32, fz);
                            if short == "lava" {
                                self.particles.spawn_lava_rain_sizzle(top);
                                if !lava_sizzled && ((h >> 32) & 0x07) == 0 {
                                    self.audio.play_at(SoundEvent::Splash, top.to_array());
                                    lava_sizzled = true;
                                }
                            } else if props.solid || props.is_water {
                                self.particles.spawn_rain_splash(top);
                            }
                            break;
                        }
                    }
                }
            }
        } else {
            self.weather.decay_lightning_bolts(dt);
        }
        #[cfg(feature = "offline-sandbox")]
        if !self.mobs.recent_death_puffs.is_empty() {
            let puffs: Vec<Vec3> = std::mem::take(&mut self.mobs.recent_death_puffs);
            for p in puffs {
                self.particles.spawn_death_puff(p);
            }
        }
        #[cfg(feature = "offline-sandbox")]
        if !self.mobs.recent_explosions.is_empty() {
            let explosions: Vec<Vec3> = std::mem::take(&mut self.mobs.recent_explosions);
            for p in explosions {
                self.particles.spawn_death_puff(p);
                self.audio.play(SoundEvent::Hurt);
            }
        }
        self.damage_flash = (self.damage_flash - dt * 2.4).max(0.0);
        let uw_target = self.eye_underwater_submersion();
        let uw_alpha = 1.0 - (-dt.clamp(0.0, 0.25) * 14.0).exp();
        self.underwater_blend += (uw_target - self.underwater_blend) * uw_alpha;
        let sneaking_now = self.is_sneaking();
        let sprinting_now = self.is_sprinting() || self.player.swimming;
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
        self.edition_state
            .step(dt, moving_now, sneaking_now, sprinting_now);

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

        #[cfg(feature = "offline-sandbox")]
        let mob_dmg = if self.net.is_none() {
            let is_night = self.sun_angle.sin() < 0.0;
            self.mobs.step(
                dt,
                Vec3::new(
                    self.player.pos.x as f32,
                    self.player.pos.y as f32,
                    self.player.pos.z as f32,
                ),
                is_night,
                self.inventory.mode == GameMode::Survival && self.screen == ScreenState::InGame,
                &self.world,
                &self.registry,
            )
        } else {
            0.0
        };
        #[cfg(not(feature = "offline-sandbox"))]
        let mob_dmg = 0.0f32;
        if mob_dmg > 0.0 {
            let holding_shield =
                self.fp_arm.shield_blocking && self.offhand_render_info().is_shield;
            if holding_shield {
                self.audio.play(SoundEvent::UiClick);
                if self.inventory.damage_offhand_shield(0.04) {
                    self.set_toast("SHIELD BROKE!");
                } else {
                    self.set_toast("SHIELD BLOCKED!");
                }
            } else if self.inventory.apply_damage(mob_dmg) {
                self.damage_flash = 0.85;
                self.gamepad.trigger_rumble(
                    crate::gamepad::RumblePreset::Damage,
                    self.settings.controls.gamepad_rumble,
                );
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
                || self
                    .offhand_slot
                    .and_then(|(_, cid)| self.inventory.catalog.get(cid as usize))
                    .map(|d| d.id == "totem_of_undying")
                    .unwrap_or(false);
            if has_totem {
                if self
                    .offhand_slot
                    .and_then(|(_, cid)| self.inventory.catalog.get(cid as usize))
                    .map(|d| d.id == "totem_of_undying")
                    .unwrap_or(false)
                {
                    self.offhand_slot = None;
                } else {
                    self.inventory.consume_item("totem_of_undying", 1);
                }
                self.inventory.health = 1.0;
                self.inventory
                    .add_effect(StatusEffectKind::Regeneration, 45.0);
                self.inventory
                    .add_effect(StatusEffectKind::FireResistance, 40.0);
                self.totem_anim.trigger();
                self.audio.play(SoundEvent::UiClick);
                self.particles.spawn_totem_of_undying(Vec3::new(
                    self.player.pos.x as f32,
                    self.player.pos.y as f32 + 0.9,
                    self.player.pos.z as f32,
                ));
                self.set_toast("TOTEM OF UNDYING SAVED YOU!");
            } else {
                self.set_screen(ScreenState::Dead);
                self.push_chat("You died!".to_owned());
            }
        }

        // Step 3D dropped items & magnetic player pickup (offline sandbox only; servers own item entities)
        if self.net.is_none() {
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
        }

        // W52: Bow / Crossbow / Trident hold-to-draw charging, 15% bow FOV zoom & Riptide spin
        let sel_id = self.inventory.selected_item().map(|d| d.id);
        if self.fp_arm.shield_blocking && sel_id == Some("bow") {
            self.bow_charge_secs = (self.bow_charge_secs + dt).min(1.0);
            if self.bow_charge_secs >= 1.0 && !self.bow_full_rumbled {
                self.bow_full_rumbled = true;
                self.gamepad.trigger_rumble(
                    crate::gamepad::RumblePreset::BowFullCharge,
                    self.settings.controls.gamepad_rumble,
                );
            }
        } else {
            self.bow_charge_secs = 0.0;
            self.bow_full_rumbled = false;
        }
        let target_bow_zoom = (self.bow_charge_secs / 1.0).clamp(0.0, 1.0);
        self.camera.bow_charge += (target_bow_zoom - self.camera.bow_charge) * (dt * 10.0).min(1.0);

        if self.fp_arm.shield_blocking
            && sel_id == Some("crossbow")
            && self.crossbow_charged == crate::renderer::CrossbowProjectile::None
        {
            self.crossbow_charge_secs = (self.crossbow_charge_secs + dt).min(1.0);
            if self.crossbow_charge_secs >= 1.0 {
                let loaded = if self.inventory.count_item("firework_rocket") > 0 {
                    crate::renderer::CrossbowProjectile::Firework
                } else {
                    crate::renderer::CrossbowProjectile::Arrow
                };
                self.crossbow_charged = loaded;
                self.crossbow_charge_secs = 0.0;
                self.audio.play(SoundEvent::BreakWood);
            }
        } else {
            self.crossbow_charge_secs = 0.0;
        }

        if self.fp_arm.shield_blocking && sel_id == Some("trident") {
            self.trident_charge_secs = (self.trident_charge_secs + dt).min(1.0);
        } else {
            self.trident_charge_secs = 0.0;
        }

        if self.trident_riptide_timer > 0.0 {
            self.trident_riptide_timer = (self.trident_riptide_timer - dt).max(0.0);
            let fwd = self.camera.forward();
            let boost = 18.0_f64;
            self.player.vel.x = fwd.x as f64 * boost;
            self.player.vel.y = (fwd.y as f64 * boost).max(-4.0);
            self.player.vel.z = fwd.z as f64 * boost;
            // Spiral roll around longitudinal view axis during Riptide dash
            self.camera.damage_tilt_roll = (self.trident_riptide_timer * 24.0).sin() * 0.45;
        }
        // W53: 0.12s smooth shield block blend + Eating/Drinking/Brush/GoatHorn continuous use & 4-tick food crumbs
        let sel_item_info = self.inventory.hotbar[self.inventory.selected_slot]
            .as_ref()
            .map(|st| {
                let def = &self.inventory.catalog[st.catalog_idx];
                let tile = self.inventory.tile_for_catalog(st.catalog_idx);
                (def.id, def.action, tile, def.tint)
            });
        let main_is_shield = sel_item_info
            .map(|(id, _, _, _)| id.contains("shield"))
            .unwrap_or(false);
        let off_is_shield = self.offhand_render_info().is_shield;
        let is_eating_or_drinking = sel_item_info
            .map(|(id, act, _, _)| {
                matches!(
                    act,
                    rc_data::items::ItemAction::Food { .. }
                        | rc_data::items::ItemAction::Potion(_, _)
                ) || id.contains("milk")
                    || id.contains("potion")
            })
            .unwrap_or(false);
        let is_brush_or_horn = sel_item_info
            .map(|(id, _, _, _)| id == "brush" || id == "goat_horn")
            .unwrap_or(false);
        let using_ranged = matches!(sel_id, Some("bow" | "crossbow" | "trident"));

        if self.fp_arm.shield_blocking && (is_eating_or_drinking || is_brush_or_horn) {
            self.item_use_secs += dt;
            if let Some((_id, act, tile, tint)) = sel_item_info {
                if matches!(act, rc_data::items::ItemAction::Food { .. }) {
                    self.eat_crumb_accum += dt;
                    // Every 4 ticks (0.20s) emit food crumb particles from mouth
                    if self.eat_crumb_accum >= 0.20 {
                        self.eat_crumb_accum -= 0.20;
                        self.particles.spawn_food_crumbs(
                            self.camera.pos,
                            self.camera.forward().normalize_or_zero(),
                            self.camera.right().normalize_or_zero(),
                            tile,
                            tint,
                        );
                    }
                }
            }
        } else {
            self.item_use_secs = 0.0;
            self.eat_crumb_accum = 0.0;
        }

        let want_shield_block = self.fp_arm.shield_blocking
            && (main_is_shield || off_is_shield)
            && !using_ranged
            && !is_eating_or_drinking
            && !is_brush_or_horn;
        let shield_rate = dt / 0.12;
        if want_shield_block {
            self.shield_block_blend = (self.shield_block_blend + shield_rate).min(1.0);
        } else {
            self.shield_block_blend = (self.shield_block_blend - shield_rate).max(0.0);
        }

        if self.elytra_gliding && self.fly_mode {
            self.elytra_gliding = false;
            self.elytra_firework_boost_ticks = 0;
        }

        // Step Bow & Arrow projectiles + mob hit detection (offline sandbox only; servers own projectiles)
        #[cfg(feature = "offline-sandbox")]
        let mob_targets = if self.net.is_none() {
            self.mobs.hit_targets()
        } else {
            Vec::new()
        };
        #[cfg(not(feature = "offline-sandbox"))]
        let mob_targets: Vec<(usize, Vec3, f32)> = Vec::new();
        let (arrow_hits, pearl_landings) = if self.net.is_none() {
            self.projectiles
                .step_with_pearls(dt, &self.world, &self.registry, &mob_targets)
        } else {
            (Vec::new(), Vec::new())
        };
        for landing in pearl_landings {
            self.player.pos =
                SimVec3::new(landing.x as f64, (landing.y + 0.6) as f64, landing.z as f64);
            self.player.vel = SimVec3::new(0.0, 0.0, 0.0);
            self.camera.pos = Vec3::new(landing.x, landing.y + 2.22, landing.z);
            if self.inventory.apply_damage_typed(5.0, true) {
                self.damage_flash = 0.65;
                self.audio.play(SoundEvent::Hurt);
            }
            self.particles.spawn_crit_stars(landing + Vec3::Y * 0.8);
            self.set_toast("ENDER PEARL TELEPORT!");
        }
        #[cfg(not(feature = "offline-sandbox"))]
        for hit in &arrow_hits {
            let _ = (hit.mob_idx, hit.hit_pos, hit.knockback_dir, hit.damage);
        }
        #[cfg(feature = "offline-sandbox")]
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

        // N21 (v190): Flush debounced Brigadier `CommandSuggest` request while chat is open
        if self.screen == ScreenState::Chat {
            if let Some(deadline) = self.chat_suggest_debounce_deadline {
                if Instant::now() >= deadline {
                    self.chat_suggest_debounce_deadline = None;
                    if let Some(net) = self.net.as_ref() {
                        if self.chat_input.starts_with('/') {
                            self.chat_suggest_seq = self.chat_suggest_seq.wrapping_add(1);
                            net.send_command_suggest(
                                self.chat_suggest_seq,
                                self.chat_input.clone(),
                            );
                        }
                    }
                }
            }
        }

        // N19 (v188): Progressive Survival Mining using exact `calc_dig_progress_per_tick`
        if self.mining_held && self.cursor_grabbed && self.inventory.mode == GameMode::Survival {
            if let Some(hit) = self.current_target() {
                let [bx, by, bz] = hit.block;
                let blk = self.world.get_block(bx, by, bz);
                let (tool_kind, tool_tier) = self.inventory.held_tool();
                let dig_tool = match tool_kind {
                    rc_data::blocks::ToolKind::Pickaxe => rc_world::DigToolKind::Pickaxe,
                    rc_data::blocks::ToolKind::Axe => rc_world::DigToolKind::Axe,
                    rc_data::blocks::ToolKind::Shovel => rc_world::DigToolKind::Shovel,
                    rc_data::blocks::ToolKind::Sword => rc_world::DigToolKind::Sword,
                    rc_data::blocks::ToolKind::Hand => rc_world::DigToolKind::Hand,
                };
                let held_id = self.inventory.hotbar[self.inventory.selected_slot]
                    .as_ref()
                    .map(|st| self.inventory.catalog[st.catalog_idx].id)
                    .unwrap_or("");
                let dig_tier = if held_id.starts_with("netherite_") {
                    5
                } else if held_id.starts_with("golden_") {
                    6
                } else {
                    tool_tier as u8
                };
                let eff_lvl = self
                    .inventory
                    .hotbar
                    .get(self.inventory.selected_slot)
                    .and_then(|s| s.as_ref())
                    .map(|s| s.enchantment_level("efficiency"))
                    .filter(|&lvl| lvl > 0)
                    .unwrap_or(self.inventory.armor_loadout.efficiency);
                let haste_lvl = if self.haste_level > 0 {
                    self.haste_level
                } else if self.inventory.has_effect(StatusEffectKind::Haste) {
                    1
                } else {
                    0
                };
                let underwater = self.is_eye_underwater();
                let spec = rc_world::block_dig_spec(self.registry.get(blk).name.as_ref());
                let prog = crate::interaction::calc_dig_progress_per_tick(
                    spec,
                    crate::interaction::DigContext {
                        tool_kind: dig_tool,
                        tool_tier: dig_tier,
                        efficiency_level: eff_lvl,
                        haste_level: haste_lvl,
                        mining_fatigue_level: self.mining_fatigue_level,
                        in_water: underwater,
                        has_aqua_affinity: self
                            .inventory
                            .protocol_slot_get(5)
                            .is_some_and(|h| h.enchantment_level("aqua_affinity") > 0),
                        on_ground: self.player.on_ground,
                    },
                );
                if prog > 0.0 {
                    let dur = if prog >= 1.0 {
                        0.0
                    } else {
                        (1.0 / (prog * 20.0)).max(0.05)
                    };
                    if self.mining_target != Some(hit.block) {
                        self.mining_target = Some(hit.block);
                        self.mining_elapsed = 0.0;
                    }
                    self.mining_duration = dur;
                    let prev_elapsed = self.mining_elapsed;
                    self.mining_elapsed += dt;
                    if (prev_elapsed / 0.08).floor() < (self.mining_elapsed / 0.08).floor() {
                        let (tid, tint) = self.particle_tile_and_tint(blk, hit.block);
                        self.particles
                            .spawn_mining_chip_textured(hit.block, blk, tid, tint);
                    }
                    // N33 (v202): Vanilla mining hit sound every 4 ticks (0.20s)
                    if (prev_elapsed / 0.20).floor() < (self.mining_elapsed / 0.20).floor() {
                        let blk_name = self.registry.get(blk).name.as_ref();
                        let group =
                            crate::vanilla_sounds::BlockSoundGroup::from_block_name(blk_name);
                        self.audio.play_block_sound(
                            group,
                            crate::vanilla_sounds::BlockSoundKind::Hit,
                            [
                                hit.block[0] as f32 + 0.5,
                                hit.block[1] as f32 + 0.5,
                                hit.block[2] as f32 + 0.5,
                            ],
                        );
                    }
                    if self.hand_swing <= 0.05 {
                        self.hand_swing = 1.0;
                    }
                    if self.mining_elapsed >= dur {
                        self.complete_break_block(hit);
                        if self.net.is_none() && self.inventory.damage_selected_tool(0.015) {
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
        if self.keys.contains(&KeyCode::ArrowLeft) {
            self.camera.rotate(-turn_speed, 0.0);
        }
        if self.keys.contains(&KeyCode::ArrowRight) {
            self.camera.rotate(turn_speed, 0.0);
        }
        if self.keys.contains(&KeyCode::ArrowUp) {
            self.camera.rotate(0.0, turn_speed);
        }
        if self.keys.contains(&KeyCode::ArrowDown) {
            self.camera.rotate(0.0, -turn_speed);
        }

        // N34 (v203): Update 3D binaural listener transform (`pos`, `right`, `forward`) & underwater LPF/loop
        self.audio.set_listener(
            self.camera.pos.to_array(),
            self.camera.right().to_array(),
            self.camera.forward().to_array(),
            self.is_eye_underwater(),
        );
        if self.fly_mode {
            let mut dir = Vec3::ZERO;
            let forward = self.camera.forward();
            let right = self.camera.right();
            if self.settings.controls.is_action_pressed(0, &self.keys) {
                dir += forward;
            }
            if self.settings.controls.is_action_pressed(1, &self.keys) {
                dir -= forward;
            }
            if self.settings.controls.is_action_pressed(3, &self.keys) {
                dir += right;
            }
            if self.settings.controls.is_action_pressed(2, &self.keys) {
                dir -= right;
            }
            if self.settings.controls.is_action_pressed(4, &self.keys) {
                dir += Vec3::Y;
            }
            if self.settings.controls.is_action_pressed(5, &self.keys) {
                dir -= Vec3::Y;
            }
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
                self.camera
                    .apply_look_delta(gp.look_x * pad_sens * dt, gp.look_y * pad_sens * dt);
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
        let in_modal = self.screen.is_modal();
        let is_container = matches!(
            self.screen,
            ScreenState::Inventory
                | ScreenState::CraftingTable
                | ScreenState::Furnace
                | ScreenState::Chest
        );
        for act in gp.actions {
            match act {
                // N45 (v214): D-Pad magnetic focus navigation across menus & inventory grids
                GamepadAction::NavUp
                | GamepadAction::NavDown
                | GamepadAction::NavLeft
                | GamepadAction::NavRight
                    if in_modal =>
                {
                    let dir = match act {
                        GamepadAction::NavUp => (0.0, 1.0),
                        GamepadAction::NavDown => (0.0, -1.0),
                        GamepadAction::NavLeft => (-1.0, 0.0),
                        _ => (1.0, 0.0),
                    };
                    if let Some(idx) = crate::ui::screens::find_magnetic_hitbox(
                        &self.ui_hitboxes,
                        self.cursor_ndc,
                        dir,
                    ) {
                        let hb = self.ui_hitboxes[idx];
                        self.cursor_ndc = (0.5 * (hb.x0 + hb.x1), 0.5 * (hb.y0 + hb.y1));
                        self.audio.play(SoundEvent::UiClick);
                    }
                }
                // N45 (v214): Modal container actions — A=pickup/place, X=half/single, Y=quick-move, B=close
                GamepadAction::UiConfirmA if is_container => {
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc)
                    {
                        if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                            self.dispatch_container_click(proto_slot, 0, 0);
                            self.audio.play(SoundEvent::UiClick);
                        }
                    }
                }
                GamepadAction::UiHalfX if is_container => {
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc)
                    {
                        if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                            self.dispatch_container_click(proto_slot, 1, 0);
                            self.audio.play(SoundEvent::UiClick);
                        }
                    }
                }
                GamepadAction::UiQuickMoveY if is_container => {
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc)
                    {
                        if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                            self.dispatch_container_click(proto_slot, 0, 1);
                            self.audio.play(SoundEvent::UiClick);
                        }
                    }
                }
                GamepadAction::UiCancelB if in_modal => {
                    if is_container || self.screen == ScreenState::PauseMenu {
                        self.set_screen(ScreenState::InGame);
                    } else {
                        self.pop_screen();
                    }
                    self.audio.play(SoundEvent::UiClick);
                }
                GamepadAction::HotbarPrev if !in_modal => self.cycle_slot(-1),
                GamepadAction::HotbarNext if !in_modal => self.cycle_slot(1),
                GamepadAction::UseItem if self.screen == ScreenState::InGame => {
                    self.try_interact_or_place();
                }
                GamepadAction::AttackTap if self.screen == ScreenState::InGame => {
                    self.fp_arm.trigger_swing();
                    self.try_primary_attack_or_mine();
                }
                GamepadAction::ToggleInventory if !is_container => {
                    if self.screen == ScreenState::InGame {
                        self.set_screen(ScreenState::Inventory);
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
                GamepadAction::ToggleFly if !in_modal => {
                    self.fly_mode = !self.fly_mode;
                    self.set_toast(if self.fly_mode { "FLY: ON" } else { "FLY: OFF" });
                }
                GamepadAction::ToggleCameraF5 if !in_modal => {
                    self.camera.perspective = self.camera.perspective.cycle();
                    self.set_toast(format!("Camera -> {}", self.camera.perspective.label()));
                }
                GamepadAction::ToggleSneak if !in_modal => {
                    self.touch.sneak_toggled = !self.touch.sneak_toggled;
                }
                _ => {}
            }
        }

        let (touch_strafe, touch_fwd) = self.touch.stick_axes(vp_w, vp_h);
        self.tick_accum = (self.tick_accum + dt as f64).min(0.25);
        let kb_forward = (self.settings.controls.is_action_pressed(0, &self.keys) as i32
            - self.settings.controls.is_action_pressed(1, &self.keys) as i32)
            as f64;
        let kb_strafe = (self.settings.controls.is_action_pressed(3, &self.keys) as i32
            - self.settings.controls.is_action_pressed(2, &self.keys) as i32)
            as f64;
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
                        self.registry.is_solid(b0)
                            && !self.registry.is_solid(b1)
                            && !self.registry.is_solid(b2)
                    }),
            sprint: sprint_kb || gp.sprint_held || self.touch.sprint_held(vp_w, vp_h),
            sneak: sneak_kb || gp.sneak_held || self.touch.sneak_toggled,
            wearing_leather_boots: self.inventory.armor_loadout.slots
                [crate::armor::ArmorSlot::Boots as usize]
                == Some(crate::armor::ArmorTier::Leather),
            is_nether: self.dimension == Dimension::Nether,
        };

        let has_speed = self.inventory.has_effect(StatusEffectKind::Speed);
        let has_jump = self.inventory.has_effect(StatusEffectKind::JumpBoost);
        if has_jump && self.player.effects.jump_boost_amp.is_none() && self.net.is_none() {
            self.player.effects.jump_boost_amp = Some(0);
        } else if !has_jump && self.net.is_none() {
            self.player.effects.jump_boost_amp = None;
        }
        while self.tick_accum >= TICK_DT_SECS {
            let mut p_flags = 0u8;
            if input.forward > 0.1 {
                p_flags |= 0x01;
            }
            if input.forward < -0.1 {
                p_flags |= 0x02;
            }
            if input.strafe < -0.1 {
                p_flags |= 0x04;
            }
            if input.strafe > 0.1 {
                p_flags |= 0x08;
            }
            if input.jump {
                p_flags |= 0x10;
            }
            if input.sneak {
                p_flags |= 0x20;
            }
            if input.sprint {
                p_flags |= 0x40;
            }
            if p_flags != self.last_vehicle_input_flags
                || (self.riding_vehicle_id.is_some() && input.sneak)
            {
                if let Some(net) = self.net.as_ref() {
                    net.send_player_input(p_flags);
                }
                self.last_vehicle_input_flags = p_flags;
            }
            if let Some(vid) = self.riding_vehicle_id {
                // N18 (v187): Vehicle riding & piloting closed loop (Boats/Rafts + Horse jump charge + Shift dismount)
                if let Some(ent) = self.entities.get(vid).cloned() {
                    let is_boat_or_raft = matches!(ent.entity_type, 10..=23)
                        || self
                            .registry
                            .get(self.world.get_block(
                                ent.pos[0].floor() as i32,
                                (ent.pos[1] - 0.1).floor() as i32,
                                ent.pos[2].floor() as i32,
                            ))
                            .is_water;
                    if is_boat_or_raft {
                        // Boat/raft steering & water/ice friction physics
                        let turn_delta = (input.strafe as f32) * (4.0_f32.to_radians());
                        self.riding_vehicle_yaw += turn_delta;
                        let (sin_y, cos_y) = (self.riding_vehicle_yaw as f64).sin_cos();
                        let thrust = if input.forward > 0.1 {
                            0.04
                        } else if input.forward < -0.1 {
                            -0.005
                        } else {
                            0.0
                        };
                        self.riding_vehicle_vel.x += cos_y * thrust;
                        self.riding_vehicle_vel.z += sin_y * thrust;

                        let bx = ent.pos[0].floor() as i32;
                        let by = (ent.pos[1] - 0.1).floor() as i32;
                        let bz = ent.pos[2].floor() as i32;
                        let under_props = self.registry.get(self.world.get_block(bx, by, bz));
                        let drag = if under_props.is_water {
                            0.90
                        } else {
                            let slip = rc_sim::vanilla_physics::block_slipperiness(
                                under_props.name.as_ref(),
                            );
                            if slip > 0.9 { slip } else { 0.45 }
                        };
                        self.riding_vehicle_vel.x *= drag;
                        self.riding_vehicle_vel.z *= drag;

                        // P1-F5-04: Separate-axis shore collision sweep (boat half-width ~0.68) prevents clipping into banks.
                        let boat_hw = 0.68_f64;
                        let boat_y = (ent.pos[1] + 0.15).floor() as i32;
                        let is_solid_at = |tx: f64, tz: f64| -> bool {
                            for sx in [-boat_hw, boat_hw] {
                                for sz in [-boat_hw, boat_hw] {
                                    let st = self.world.get_block(
                                        (tx + sx).floor() as i32,
                                        boat_y,
                                        (tz + sz).floor() as i32,
                                    );
                                    let pr = self.registry.get(st);
                                    if pr.solid && !pr.is_water {
                                        return true;
                                    }
                                }
                            }
                            false
                        };
                        let mut nx = ent.pos[0] + self.riding_vehicle_vel.x;
                        if is_solid_at(nx, ent.pos[2]) {
                            nx = ent.pos[0];
                            self.riding_vehicle_vel.x = 0.0;
                        }
                        let ny = ent.pos[1];
                        let mut nz = ent.pos[2] + self.riding_vehicle_vel.z;
                        if is_solid_at(nx, nz) {
                            nz = ent.pos[2];
                            self.riding_vehicle_vel.z = 0.0;
                        }
                        self.entities.set_local_vehicle_pos(
                            vid,
                            [nx, ny, nz],
                            self.riding_vehicle_yaw,
                        );
                        self.player.prev_pos = self.player.pos;
                        self.player.pos = SimVec3::new(nx, ny + 0.15, nz);
                        self.player.vel = self.riding_vehicle_vel;
                        self.player.on_ground = true;

                        let left_paddle = input.forward > 0.1 || input.strafe > 0.1;
                        let right_paddle = input.forward > 0.1 || input.strafe < -0.1;
                        if let Some(net) = self.net.as_ref() {
                            net.send_move_vehicle(
                                nx,
                                ny,
                                nz,
                                self.riding_vehicle_yaw.to_degrees(),
                                0.0,
                            );
                            net.send_paddle_boat(left_paddle, right_paddle);
                        }
                    } else {
                        // Mount (Horse/Donkey/Mule/Camel/Minecart): lock seat offset + Spacebar jump charge bar
                        self.player.prev_pos = self.player.pos;
                        self.player.pos = SimVec3::new(ent.pos[0], ent.pos[1] + 1.05, ent.pos[2]);
                        self.player.vel = SimVec3::default();
                        self.player.on_ground = true;
                        if input.jump {
                            self.horse_jump_charging = true;
                            self.horse_jump_charge = (self.horse_jump_charge + 0.10).min(1.0);
                        } else if self.horse_jump_charging {
                            let power =
                                (self.horse_jump_charge.clamp(0.0, 1.0) * 100.0).round() as i32;
                            if let Some(net) = self.net.as_ref() {
                                net.send_player_command_jump(self.local_entity_id, 5, power);
                            }
                            self.horse_jump_charge = 0.0;
                            self.horse_jump_charging = false;
                        }
                    }
                }
                self.fall_peak_y = self.player.pos.y;
                self.was_on_ground = true;
                self.tick_accum -= TICK_DT_SECS;
                continue;
            }
            let cur_cx = (self.player.pos.x.floor() as i32).div_euclid(16);
            let cur_cz = (self.player.pos.z.floor() as i32).div_euclid(16);
            if !self.world.has_chunk_column(cur_cx, cur_cz) {
                self.player.prev_pos = self.player.pos;
                self.player.vel.y = 0.0;
                self.fall_peak_y = self.player.pos.y;
                self.tick_accum -= TICK_DT_SECS;
                continue;
            }
            if self.elytra_gliding {
                // N17 (v186): 1:1 Vanilla Elytra aerodynamics & firework rocket boost closed loop
                if self.player.on_ground || self.player.in_water || self.fly_mode {
                    self.elytra_gliding = false;
                    self.elytra_firework_boost_ticks = 0;
                    self.player.tick(&self.world, &self.registry, input);
                } else {
                    let fwd = self.camera.forward().normalize_or_zero();
                    let boost = if self.elytra_firework_boost_ticks > 0 {
                        self.elytra_firework_boost_ticks -= 1;
                        true
                    } else {
                        false
                    };
                    self.player.step_elytra(
                        &self.world,
                        &self.registry,
                        [fwd.x as f64, fwd.y as f64, fwd.z as f64],
                        boost,
                    );
                    if self.player.on_ground || self.player.in_water {
                        self.elytra_gliding = false;
                        self.elytra_firework_boost_ticks = 0;
                    }
                    self.fall_peak_y = self.player.pos.y;
                }
                self.was_on_ground = self.player.on_ground;
                self.tick_accum -= TICK_DT_SECS;
                continue;
            }
            self.player.tick(&self.world, &self.registry, input);
            if has_speed && (forward != 0.0 || strafe != 0.0) && self.net.is_none() {
                self.player.vel.x *= 1.07;
                self.player.vel.z *= 1.07;
            }
            let fx_p = self.player.pos.x.floor() as i32;
            let fy_p = self.player.pos.y.floor() as i32;
            let fz_p = self.player.pos.z.floor() as i32;
            let feet_blk = self.world.get_block(fx_p, fy_p, fz_p);
            let feet_in_water = feet_blk == WATER || self.player.in_water;
            let feet_name = self.registry.get(feet_blk).name.as_ref();
            if rc_sim::vanilla_physics::is_climbable_block(feet_name)
                || rc_sim::vanilla_physics::is_scaffolding_block(feet_name)
                || rc_sim::vanilla_physics::is_cobweb_block(feet_name)
                || rc_sim::vanilla_physics::is_sweet_berry_bush_block(feet_name)
                || rc_sim::vanilla_physics::is_powder_snow_block(feet_name)
                || self.player.in_lava
            {
                self.fall_peak_y = self.player.pos.y;
            }
            if self.player.swimming && !self.was_sprinting {
                if let Some(net) = self.net.as_ref() {
                    net.send_player_command(self.local_entity_id, 3);
                }
                self.was_sprinting = true;
            }
            if underwater || feet_in_water {
                self.fall_peak_y = self.player.pos.y;
                // N14 (v183): 1.13+ Update Aquatic 1-block prone sprint-swimming propulsion along camera look vector
                if self.player.swimming && underwater && forward > 0.0 {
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
                let fall_dist = self.fall_peak_y - self.player.pos.y;
                if fall_dist > 1.0 && !underwater && !feet_in_water {
                    let fx = self.player.pos.x.floor() as i32;
                    let fy = (self.player.pos.y - 0.2).floor() as i32;
                    let fz = self.player.pos.z.floor() as i32;
                    let land_blk = self.world.get_block(fx, fy, fz);
                    let land_name = self.registry.get(land_blk).name.as_ref();
                    let group = crate::vanilla_sounds::BlockSoundGroup::from_block_name(land_name);
                    self.audio.play_block_sound(
                        group,
                        crate::vanilla_sounds::BlockSoundKind::Fall,
                        [
                            self.player.pos.x as f32,
                            self.player.pos.y as f32,
                            self.player.pos.z as f32,
                        ],
                    );
                }
                if self.net.is_none() && fall_dist > 3.5 && !underwater && !feet_in_water {
                    let dmg = (fall_dist - 3.0) as f32;
                    if self.inventory.apply_damage_typed(dmg, true) {
                        self.damage_flash = 0.85;
                        self.audio.play(SoundEvent::Hurt);
                    }
                }
                self.fall_peak_y = self.player.pos.y;
            }
            self.was_on_ground = self.player.on_ground;
            self.tick_accum -= TICK_DT_SECS;
        }

        let horiz_speed = (self.player.vel.x * self.player.vel.x
            + self.player.vel.z * self.player.vel.z)
            .sqrt() as f32;
        if self.player.on_ground && horiz_speed > 0.02 {
            self.walk_bob += dt * (horiz_speed * 42.0).clamp(4.0, 14.0);
        }
        // N33 (v202): Vanilla `moveDist` stride footsteps (silent when sneaking, surface override for carpet/snow, wading in water)
        let speed_3d_bps = ((self.player.vel.x * self.player.vel.x
            + self.player.vel.y * self.player.vel.y
            + self.player.vel.z * self.player.vel.z)
            .sqrt() as f32)
            * 20.0;
        self.audio
            .update_elytra_wind(self.elytra_gliding, speed_3d_bps);

        if (self.player.on_ground || self.player.in_water) && horiz_speed > 0.015 && !self.fly_mode
        {
            // Vanilla accumulates moveDist += horizontalDistance * 0.6 per tick (20 ticks/sec)
            self.move_dist += horiz_speed * dt * 20.0 * 0.6;
            if self.move_dist >= self.next_step_dist {
                self.next_step_dist = self.move_dist + 1.0;
                if !self.player.sneaking {
                    let pos_f = [
                        self.player.pos.x as f32,
                        self.player.pos.y as f32,
                        self.player.pos.z as f32,
                    ];
                    if self.player.in_water {
                        if !self
                            .audio
                            .play_vanilla_event("minecraft:entity.player.swim", Some(pos_f))
                        {
                            self.audio.play_at(SoundEvent::Splash, pos_f);
                        }
                    } else {
                        let fx = self.player.pos.x.floor() as i32;
                        let fy_feet = self.player.pos.y.floor() as i32;
                        let fz = self.player.pos.z.floor() as i32;
                        let feet_blk = self.world.get_block(fx, fy_feet, fz);
                        let feet_name = self.registry.get(feet_blk).name.as_ref();
                        let group =
                            if crate::vanilla_sounds::BlockSoundGroup::is_surface_step_override(
                                feet_name,
                            ) {
                                crate::vanilla_sounds::BlockSoundGroup::from_block_name(feet_name)
                            } else {
                                let fy_under = (self.player.pos.y - 0.2).floor() as i32;
                                let under = self.world.get_block(fx, fy_under, fz);
                                let under_name = self.registry.get(under).name.as_ref();
                                crate::vanilla_sounds::BlockSoundGroup::from_block_name(under_name)
                            };
                        self.audio.play_block_sound(
                            group,
                            crate::vanilla_sounds::BlockSoundKind::Step,
                            pos_f,
                        );
                    }
                }
            }
        }

        if self.net.is_none() && self.player.pos.y < -16.0 {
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
            let allow_vertical_impulse = self.player.effects.jump_boost_amp.is_some()
                || self.player.effects.levitation_amp.is_some()
                || self.player.vel.y > 0.45
                || self.elytra_gliding;
            let clamped = rc_sim::reconciliation::clamp_step_for_server_with_impulse(
                delta,
                posture,
                self.player.on_ground,
                allow_vertical_impulse,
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
        let interp_y = self.player.prev_pos.y + (self.player.pos.y - self.player.prev_pos.y) * alpha;
        let is_swimming =
            self.player.swimming || (self.is_eye_underwater() && sprinting && forward > 0.0);
        let eye_y = if is_swimming {
            // 1.13 Update Aquatic: 1-block horizontal swimming eye height (0.40) with partial_tick lerp
            interp_y + rc_sim::PLAYER_SWIM_EYE_HEIGHT
        } else if self.settings.video.instant_sneak {
            interp_y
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
        self.camera.pos = Vec3::new(
            smooth_eye.x as f32,
            smooth_eye.y as f32,
            smooth_eye.z as f32,
        );

        // N34 (v203): Cave moodiness (`0%..100%`) & Nether biome ambient loops
        let biome_id = self.current_biome_id();
        self.ambient_audio.step(
            dt,
            &self.world,
            Vec3::new(
                self.player.pos.x as f32,
                self.player.pos.y as f32,
                self.player.pos.z as f32,
            ),
            self.dimension == Dimension::Overworld,
            self.dimension == Dimension::Nether,
            &biome_id,
            &mut self.audio,
        );

        // N38 (v207): Drain translated 3D sound subtitles into the directional overlay
        for (label, pos) in self.audio.drain_subtitles() {
            self.subtitles.push(label, pos);
        }

        // N32 (v201): Stream live positions for SoundEntity instances following moving entities
        self.audio
            .update_entity_sound_pos(self.local_entity_id, self.camera.pos.to_array());
        for ent in self.entities.iter() {
            self.audio.update_entity_sound_pos(
                ent.id,
                [ent.pos[0] as f32, ent.pos[1] as f32, ent.pos[2] as f32],
            );
        }
    }
}
