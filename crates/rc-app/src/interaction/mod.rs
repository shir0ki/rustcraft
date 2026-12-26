//! Player world interaction: raycasting, mining, block placement, redstone, respawn & dimension travel.

use super::*;

mod dig_math;
mod outlines;

pub use dig_math::{
    BlockPredictionTracker, DigContext, calc_dig_progress_per_tick,
    workstation_screen_for_block_name,
};
pub use outlines::block_outline_boxes;

impl App {
    pub(crate) fn respawn(&mut self) {
        self.player = PlayerState::spawn_at(find_spawn(&self.world, &self.registry));
        self.camera.pos = Vec3::new(
            self.player.pos.x as f32,
            (self.player.pos.y + 1.62) as f32,
            self.player.pos.z as f32,
        );
    }

    pub(crate) fn current_target(&self) -> Option<RaycastHit> {
        let fwd = self.camera.forward();
        raycast_block(
            &self.world,
            &self.registry,
            SimVec3::new(
                self.camera.pos.x as f64,
                self.camera.pos.y as f64,
                self.camera.pos.z as f64,
            ),
            SimVec3::new(fwd.x as f64, fwd.y as f64, fwd.z as f64),
            REACH_DISTANCE,
        )
    }

    pub(crate) fn remesh_around(&mut self, wx: i32, wy: i32, wz: i32) {
        // Fast local incremental 16-level sky & torch/glowstone light BFS (3x3 chunk neighborhood)
        let has_sky = self.dimension == Dimension::Overworld;
        self.world
            .update_light_around_with_sky(&self.registry, wx, wy, wz, has_sky);

        let sx = wx.div_euclid(16);
        let sy = wy.div_euclid(16);
        let sz = wz.div_euclid(16);
        let lx = wx.rem_euclid(16);
        let ly = wy.rem_euclid(16);
        let lz = wz.rem_euclid(16);
        let dxs: &[i32] = if lx == 0 {
            &[-1, 0]
        } else if lx == 15 {
            &[0, 1]
        } else {
            &[0]
        };
        let dys: &[i32] = if ly == 0 {
            &[-1, 0]
        } else if ly == 15 {
            &[0, 1]
        } else {
            &[0]
        };
        let dzs: &[i32] = if lz == 0 {
            &[-1, 0]
        } else if lz == 15 {
            &[0, 1]
        } else {
            &[0]
        };
        let mut dirty = Vec::with_capacity(14);
        // Always include face neighbors for smooth light propagation + full edge/corner neighbors on section borders
        for (dx, dy, dz) in [
            (0, 0, 0),
            (-1, 0, 0),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ] {
            dirty.push(SectionPos::new(sx + dx, sy + dy, sz + dz));
        }
        for &dx in dxs {
            for &dy in dys {
                for &dz in dzs {
                    dirty.push(SectionPos::new(sx + dx, sy + dy, sz + dz));
                }
            }
        }
        dirty.sort_unstable_by_key(|p| (p.x, p.y, p.z));
        dirty.dedup();
        dirty.retain(|p| self.world.section(*p).is_some());

        let built: Vec<(SectionPos, SectionMesh)> = {
            use rayon::prelude::*;
            let world = &self.world;
            let registry = &self.registry;
            dirty
                .par_iter()
                .map(|&dsp| (dsp, mesh_section(world, registry, dsp)))
                .collect()
        };
        for (dsp, mesh) in built {
            let tints = self.resolve_section_biome_tints(dsp);
            if let Some(renderer) = self.renderer.as_mut() {
                renderer.upsert_section_mesh(dsp, &mesh, tints);
            }
            if mesh.is_empty() {
                self.mesh_cache.remove(&dsp);
            } else {
                self.mesh_cache.insert(dsp, mesh);
            }
        }
    }

    pub(crate) fn switch_dimension(&mut self, target: Dimension) {
        if self.dimension == target {
            return;
        }
        let prev_dim = self.dimension;
        if self.screen != ScreenState::InGame && self.screen != ScreenState::MainMenu {
            self.screen = ScreenState::InGame;
        }
        self.chests.active_pos = None;
        if let Some(fpos) = self.block_entities.active_furnace_pos.take() {
            let cur = std::mem::take(&mut self.inventory.furnace);
            self.block_entities.furnaces.insert(fpos, cur);
        }
        self.block_entities.active_beacon_pos = None;
        let (next_world, next_block_entities, next_chests) =
            if let Some(saved) = self.dim_worlds.remove(&target) {
                saved
            } else {
                #[cfg(feature = "offline-sandbox")]
                let mut w = match target {
                    Dimension::Overworld => generate_world(),
                    Dimension::Nether => generate_nether_world(),
                    Dimension::TheEnd => generate_end_world(),
                };
                #[cfg(not(feature = "offline-sandbox"))]
                let mut w = World::new();
                w.recompute_light_with_sky(&self.registry, target == Dimension::Overworld);
                (w, BlockEntityStore::new(), ChestStore::new())
            };
        let prev_world = std::mem::replace(&mut self.world, next_world);
        let prev_be = std::mem::replace(&mut self.block_entities, next_block_entities);
        let prev_chests = std::mem::replace(&mut self.chests, next_chests);
        self.dim_worlds
            .insert(prev_dim, (prev_world, prev_be, prev_chests));
        let portal_target = rc_world::dimension::nether_portal_target_clamped(
            [self.player.pos.x, self.player.pos.y, self.player.pos.z],
            prev_dim,
            target,
        );
        self.dimension = target;
        let spawn = match target {
            Dimension::Overworld => {
                let mut sp = find_spawn(&self.world, &self.registry);
                // Keep within loaded local world horizontal bounds while honoring clamped 8:1 target
                let tx = portal_target[0].clamp(-48.0, 48.0);
                let tz = portal_target[2].clamp(-48.0, 48.0);
                if self.world.get_block(
                    tx.floor() as i32,
                    sp.y.floor() as i32 - 1,
                    tz.floor() as i32,
                ) != BlockStateId::AIR
                {
                    sp.x = tx;
                    sp.z = tz;
                }
                sp
            }
            Dimension::Nether => SimVec3::new(
                portal_target[0].clamp(-24.0, 24.0),
                14.5,
                portal_target[2].clamp(-24.0, 24.0),
            ),
            Dimension::TheEnd => SimVec3::new(0.5, 37.5, 0.5),
        };
        self.player.pos = spawn;
        self.player.prev_pos = spawn;
        self.player.vel = SimVec3::default();
        self.camera.pos = Vec3::new(spawn.x as f32, (spawn.y + 1.62) as f32, spawn.z as f32);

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

    #[cfg(feature = "offline-sandbox")]
    pub(crate) fn propagate_redstone(&mut self, origin: [i32; 3]) {
        let changed = self.redstone.propagate_around(&mut self.world, origin, 18);
        for [cx, cy, cz] in changed {
            self.remesh_around(cx, cy, cz);
        }
    }

    #[cfg(not(feature = "offline-sandbox"))]
    pub(crate) fn propagate_redstone(&mut self, _origin: [i32; 3]) {}

    pub(crate) fn complete_break_block(&mut self, hit: RaycastHit) {
        self.gamepad.trigger_rumble(
            crate::gamepad::RumblePreset::BlockBreak,
            self.settings.controls.gamepad_rumble,
        );
        let [bx, by, bz] = hit.block;
        let old = self.world.get_block(bx, by, bz);
        let old_props = self.registry.get(old);
        let unbreakable = rc_world::block_dig_spec(&old_props.name).hardness < 0.0
            || mining_props(old).hardness < 0.0;
        if self.inventory.mode == GameMode::Survival && unbreakable {
            return;
        }
        let replacement = if old_props.is_waterlogged && !old_props.is_water {
            self.registry.water_state_id()
        } else {
            BlockStateId::AIR
        };
        let partner_y = match old_props.state_prop("half") {
            Some("lower") => Some(by + 1),
            Some("upper") => Some(by - 1),
            _ => None,
        };
        self.world.set_block(bx, by, bz, replacement);
        if let Some(py) = partner_y {
            let p_state = self.world.get_block(bx, py, bz);
            let p_props = self.registry.get(p_state);
            if p_props.name == old_props.name {
                let p_repl = if p_props.is_waterlogged && !p_props.is_water {
                    self.registry.water_state_id()
                } else {
                    BlockStateId::AIR
                };
                self.world.set_block(bx, py, bz, p_repl);
            }
        }
        if self.chests.active_pos == Some([bx, by, bz]) {
            self.chests.active_pos = None;
            if self.screen == ScreenState::Chest {
                self.screen = ScreenState::InGame;
            }
        }
        let chest_spilled = self.chests.remove_at([bx, by, bz]);
        if self.net.is_none() {
            for stack in chest_spilled {
                if let Some(def) = self.inventory.catalog.get(stack.catalog_idx) {
                    self.drops.spawn(
                        Vec3::new(bx as f32 + 0.5, by as f32 + 0.55, bz as f32 + 0.5),
                        def.id,
                        stack.count,
                        def.hand_color,
                    );
                }
            }
        }
        let broken_furnace = if self.block_entities.active_furnace_pos == Some([bx, by, bz]) {
            self.block_entities.active_furnace_pos = None;
            self.block_entities.furnaces.remove(&[bx, by, bz]);
            if self.screen == ScreenState::Furnace {
                self.screen = ScreenState::InGame;
            }
            Some(std::mem::take(&mut self.inventory.furnace))
        } else {
            self.block_entities.remove_furnace_at([bx, by, bz])
        };
        if self.net.is_none() {
            if let Some(fs) = broken_furnace {
                for stack in [fs.input, fs.fuel, fs.output].into_iter().flatten() {
                    if let Some(def) = self.inventory.catalog.get(stack.catalog_idx) {
                        self.drops.spawn(
                            Vec3::new(bx as f32 + 0.5, by as f32 + 0.55, bz as f32 + 0.5),
                            def.id,
                            stack.count,
                            def.hand_color,
                        );
                    }
                }
            }
        }
        let spilled = self.block_entities.remove_at([bx, by, bz]);
        if self.net.is_none() {
            for item_id in spilled {
                let col = self
                    .inventory
                    .find_catalog_idx(item_id)
                    .map(|idx| self.inventory.catalog[idx].hand_color)
                    .unwrap_or([0.75, 0.45, 0.35]);
                self.drops.spawn(
                    Vec3::new(bx as f32 + 0.5, by as f32 + 0.55, bz as f32 + 0.5),
                    item_id,
                    1,
                    col,
                );
            }
        }
        self.remesh_around(bx, by, bz);
        let (tid, tint) = self.particle_tile_and_tint(old, hit.block);
        self.particles
            .spawn_block_break_textured(hit.block, old, tid, tint);
        let old_name = self.registry.get(old).name.to_ascii_lowercase();
        let ore_xp = if old_name.contains("diamond_ore") || old_name.contains("emerald_ore") {
            5
        } else if old_name.contains("redstone_ore")
            || old_name.contains("lapis_ore")
            || old_name.contains("quartz_ore")
        {
            3
        } else if old_name.contains("coal_ore")
            || old_name.contains("nether_gold_ore")
            || old_name.contains("sculk")
        {
            1
        } else {
            0
        };
        if self.net.is_none() && ore_xp > 0 {
            self.inventory.add_xp_points(ore_xp);
        }

        #[cfg(feature = "offline-sandbox")]
        if RedstoneNetwork::is_redstone_block(old) {
            self.propagate_redstone([bx, by, bz]);
        }
        if self.net.is_none() && self.inventory.mode == GameMode::Survival {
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

        let old_name = self.registry.get(old).name.as_ref();
        let group = crate::vanilla_sounds::BlockSoundGroup::from_block_name(old_name);
        self.audio.play_block_sound(
            group,
            crate::vanilla_sounds::BlockSoundKind::Break,
            [
                hit.block[0] as f32 + 0.5,
                hit.block[1] as f32 + 0.5,
                hit.block[2] as f32 + 0.5,
            ],
        );
        if let Some(net) = self.net.as_mut() {
            let seq = net.send_dig(bx, by, bz, normal_to_mc_face(hit.normal));
            self.block_predictions.record_with_seq(seq, [bx, by, bz], old);
        }
    }

    pub(crate) fn try_primary_attack_or_mine(&mut self) {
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
                    ((cx - origin[0]).powi(2) + (cy - origin[1]).powi(2) + (cz - origin[2]).powi(2))
                        .sqrt()
                })
                .unwrap_or(f32::INFINITY);
            let fwd = self.camera.forward();
            let dir = [fwd.x, fwd.y, fwd.z];
            if let Some((eid, dist)) =
                self.entities
                    .raycast_entity(origin, dir, 4.2, Some(self.local_entity_id))
            {
                if dist < block_dist {
                    self.combat.attack_speed_hz = self.inventory.held_attack_speed_hz();
                    self.combat.cooldown_secs =
                        (1.0 / self.combat.attack_speed_hz.max(0.4)).max(0.1);
                    net.send_interact_entity(eid, true, self.was_sneaking);
                    self.entities.trigger_hurt(eid);
                    self.audio.play(SoundEvent::Hurt);
                    return;
                }
            }
        }
        let (_, tool_tier) = self.inventory.held_tool();
        let base_dmg = self.inventory.armor_loadout.melee_bonus()
            + match tool_tier {
                rc_data::blocks::ToolTier::Diamond => 7.0,
                rc_data::blocks::ToolTier::Iron => 6.0,
                rc_data::blocks::ToolTier::Stone => 5.0,
                rc_data::blocks::ToolTier::Wood => 4.0,
                rc_data::blocks::ToolTier::None => 2.0,
            };
        let (dmg, is_crit, _) = self.combat.strike_with_sprint(
            base_dmg,
            self.player.vel.y < -0.05,
            self.player.on_ground,
            self.was_sprinting,
        );
        #[cfg(not(feature = "offline-sandbox"))]
        let _ = (dmg, is_crit);
        #[cfg(feature = "offline-sandbox")]
        if self.net.is_none() {
        if let Some(outcome) = self.mobs.try_melee_attack(
            self.camera.pos,
            self.camera.forward(),
            dmg,
            4.2,
            &self.world,
            &self.registry,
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
                self.inventory.add_xp_points(outcome.xp);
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
        }
        if self.inventory.mode == GameMode::Creative {
            if let Some(hit) = self.current_target() {
                self.complete_break_block(hit);
            }
        } else {
            self.mining_held = true;
        }
    }

    pub(crate) fn try_interact_or_place(&mut self) {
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
            if let Some((eid, dist)) =
                self.entities
                    .raycast_entity(origin, dir, 4.2, Some(self.local_entity_id))
            {
                if dist < block_dist {
                    net.send_interact_entity(eid, false, self.was_sneaking);
                    return;
                }
            }
        }

        // First: interactive functional blocks (Crafting Table / Furnace / Chest / Lever / Door / Enchanting / Bed) unless sneaking
        if !self.is_sneaking() {
            if let Some(hit) = block_hit {
                let [bx, by, bz] = hit.block;
                let target_blk = self.world.get_block(bx, by, bz);
                let target_props = self.registry.get(target_blk);
                let workstation_screen = if target_blk == CRAFTING_TABLE {
                    Some(ScreenState::CraftingTable)
                } else if target_blk == FURNACE {
                    Some(ScreenState::Furnace)
                } else if target_blk == CHEST {
                    Some(ScreenState::Chest)
                } else if target_blk == ENCHANTING_TABLE {
                    Some(ScreenState::EnchantingTable)
                } else {
                    workstation_screen_for_block_name(&target_props.name)
                };
                let target_name_low = target_props.name.to_ascii_lowercase();
                let bare_target = target_name_low
                    .strip_prefix("minecraft:")
                    .unwrap_or(&target_name_low);
                if matches!(
                    bare_target,
                    "command_block" | "chain_command_block" | "repeating_command_block"
                ) {
                    let mode = match bare_target {
                        "chain_command_block" => 0,
                        "repeating_command_block" => 1,
                        _ => 2,
                    };
                    let mut existing = self
                        .block_entities
                        .command_blocks
                        .get(&[bx, by, bz])
                        .cloned();
                    if let Some(ref mut data) = existing {
                        data.mode = mode;
                        if let Some(props_str) = target_props.state_properties.as_deref() {
                            if props_str.contains("conditional=true") {
                                data.conditional = true;
                            } else if props_str.contains("conditional=false") {
                                data.conditional = false;
                            }
                        }
                    }
                    self.vanilla_modals
                        .open_command_block([bx, by, bz], mode, existing.as_ref());
                    self.set_cursor_grab(false);
                    self.audio.play(SoundEvent::UiClick);
                    return;
                }
                if bare_target == "structure_block" {
                    let existing = self
                        .block_entities
                        .structure_blocks
                        .get(&[bx, by, bz])
                        .cloned();
                    self.vanilla_modals
                        .open_structure_block([bx, by, bz], existing.as_ref());
                    self.set_cursor_grab(false);
                    self.audio.play(SoundEvent::UiClick);
                    return;
                }
                let is_respawn_anchor = target_name_low.contains("respawn_anchor");
                let is_campfire = target_name_low.contains("campfire");
                let is_interactive_vanilla = bare_target.ends_with("_door")
                    || bare_target.ends_with("_trapdoor")
                    || bare_target.ends_with("_fence_gate")
                    || bare_target.ends_with("_button")
                    || bare_target.ends_with("_sign")
                    || bare_target.ends_with("_candle")
                    || matches!(
                        bare_target,
                        "lever"
                            | "note_block"
                            | "jukebox"
                            | "repeater"
                            | "comparator"
                            | "daylight_detector"
                            | "bell"
                            | "lectern"
                            | "cake"
                            | "chiseled_bookshelf"
                            | "decorated_pot"
                            | "flower_pot"
                            | "dragon_egg"
                            | "beacon"
                    );
                let is_functional = workstation_screen.is_some()
                    || is_interactive_vanilla
                    || target_blk == LEVER_OFF
                    || target_blk == LEVER_ON
                    || target_blk == OAK_DOOR_CLOSED
                    || target_blk == OAK_DOOR_OPEN
                    || target_blk == RED_BED
                    || target_props.shape == rc_world::BlockShape::Bed
                    || is_respawn_anchor
                    || is_campfire;

                // Pure-frontend rule: when connected to a real Vanilla server, send UseItemOn C2S
                // and let authoritative S2C OpenScreen / BlockUpdate / TimeUpdate packets drive state.
                if is_functional && self.net.is_some() {
                    if let Some(net) = self.net.as_mut() {
                        let _ = net.send_place(bx, by, bz, normal_to_mc_face(hit.normal) as i32);
                    }
                    self.audio.play(SoundEvent::UiClick);
                    return;
                }

                if target_blk == RED_BED || target_props.shape == rc_world::BlockShape::Bed {
                    match rc_world::dimension::use_bed_in_dimension(self.dimension) {
                        rc_world::dimension::BedUseOutcome::Explode { power } => {
                            self.world.set_block(bx, by, bz, BlockStateId::AIR);
                            self.remesh_around(bx, by, bz);
                            self.particles.spawn_death_puff(Vec3::new(
                                bx as f32 + 0.5,
                                by as f32 + 0.5,
                                bz as f32 + 0.5,
                            ));
                            self.audio.play(SoundEvent::Hurt);
                            if self.inventory.apply_damage(power * 3.0) {
                                self.damage_flash = 0.9;
                            }
                            self.set_toast("INTENTIONAL GAME DESIGN! (BED EXPLODED)");
                            self.push_chat(
                                "You were killed by [Intentional Game Design]".to_owned(),
                            );
                        }
                        rc_world::dimension::BedUseOutcome::SetSpawn => {
                            self.spawn_point = [bx as f64 + 0.5, by as f64 + 1.0, bz as f64 + 0.5];
                            if self.sun_angle.sin() < 0.08 {
                                self.sun_angle = 0.28;
                                self.day_count = self.day_count.wrapping_add(1);
                                self.weather.kind = WeatherKind::Clear;
                                self.inventory.villager_trader.restock();
                                self.inventory.villager_trader.reset_daily_restocks();
                                self.audio.play(SoundEvent::UiClick);
                                self.set_toast(format!(
                                    "GOOD MORNING! DAY {} (SPAWN SET)",
                                    self.day_count + 1
                                ));
                                self.push_chat(format!(
                                    "Slept through the night -> Day {} (Moon Phase {}/8)",
                                    self.day_count + 1,
                                    (self.day_count % 8) + 1
                                ));
                            } else {
                                self.sleeping = !self.sleeping;
                                self.audio.play(SoundEvent::UiClick);
                                self.set_toast("RESPAWN POINT SET (SLEEP AT NIGHT)");
                                if self.sleeping {
                                    self.push_chat("Respawn point set".to_owned());
                                }
                            }
                        }
                    }
                    return;
                }
                if is_respawn_anchor {
                    let holding_glowstone = self
                        .inventory
                        .selected_item()
                        .map(|d| d.id == "glowstone")
                        .unwrap_or(false);
                    let anchor = self
                        .block_entities
                        .respawn_anchors
                        .entry([bx, by, bz])
                        .or_insert_with(|| rc_world::dimension::RespawnAnchorState::new(0));
                    if holding_glowstone {
                        if anchor.charge() {
                            let c = anchor.charges;
                            if self.inventory.mode != GameMode::Creative {
                                self.inventory.consume_one();
                            }
                            self.remesh_around(bx, by, bz);
                            self.particles.spawn_crit_stars(Vec3::new(
                                bx as f32 + 0.5,
                                by as f32 + 1.05,
                                bz as f32 + 0.5,
                            ));
                            self.audio.play(SoundEvent::UiClick);
                            self.set_toast(format!("RESPAWN ANCHOR CHARGED ({c}/4)"));
                        } else {
                            self.set_toast("RESPAWN ANCHOR ALREADY FULL (4/4)");
                        }
                    } else {
                        let outcome = rc_world::dimension::use_respawn_anchor_in_dimension(
                            self.dimension,
                            anchor,
                        );
                        let charges_now = anchor.charges;
                        match outcome {
                            rc_world::dimension::AnchorUseOutcome::SetSpawn => {
                                self.spawn_point =
                                    [bx as f64 + 0.5, by as f64 + 1.0, bz as f64 + 0.5];
                                self.audio.play(SoundEvent::UiClick);
                                self.set_toast(format!("RESPAWN ANCHOR SET ({charges_now}/4)"));
                                self.push_chat("Respawn point set at Respawn Anchor".to_owned());
                            }
                            rc_world::dimension::AnchorUseOutcome::Explode { power } => {
                                self.world.set_block(bx, by, bz, BlockStateId::AIR);
                                self.block_entities.remove_at([bx, by, bz]);
                                self.remesh_around(bx, by, bz);
                                self.particles.spawn_death_puff(Vec3::new(
                                    bx as f32 + 0.5,
                                    by as f32 + 0.5,
                                    bz as f32 + 0.5,
                                ));
                                self.audio.play(SoundEvent::Hurt);
                                if self.inventory.apply_damage(power * 3.0) {
                                    self.damage_flash = 0.9;
                                }
                                self.set_toast("INTENTIONAL GAME DESIGN! (ANCHOR EXPLODED)");
                            }
                            rc_world::dimension::AnchorUseOutcome::NotCharged => {
                                self.set_toast("RESPAWN ANCHOR UNCHARGED (USE GLOWSTONE)");
                            }
                        }
                    }
                    return;
                }
                if is_campfire {
                    if let Some((item_id, item_name)) =
                        self.inventory.selected_item().map(|d| (d.id, d.name))
                    {
                        let cooked = match item_id {
                            "raw_beef" | "beef" => Some("cooked_beef"),
                            "raw_porkchop" | "porkchop" => Some("cooked_porkchop"),
                            "raw_chicken" | "chicken" => Some("cooked_chicken"),
                            "raw_mutton" | "mutton" => Some("cooked_mutton"),
                            "raw_cod" | "cod" => Some("cooked_cod"),
                            "raw_salmon" | "salmon" => Some("cooked_salmon"),
                            "potato" => Some("baked_potato"),
                            _ => None,
                        };
                        if let Some(cooked_id) = cooked {
                            if self.block_entities.campfire_add_item(
                                [bx, by, bz],
                                item_id,
                                cooked_id,
                            ) {
                                if self.inventory.mode != GameMode::Creative {
                                    self.inventory.consume_one();
                                }
                                self.audio.play(SoundEvent::PlaceBlock);
                                self.set_toast(format!(
                                    "COOKING {} ON CAMPFIRE (30s)",
                                    item_name.to_ascii_uppercase()
                                ));
                            } else {
                                self.set_toast("CAMPFIRE FULL (MAX 4 ITEMS)");
                            }
                            return;
                        }
                    }
                }
                if let Some(ws_screen) = workstation_screen {
                    if ws_screen == ScreenState::Chest {
                        self.chests.open(hit.block);
                        let st = self
                            .world
                            .get_block(hit.block[0], hit.block[1], hit.block[2]);
                        let props = self.registry.get(st);
                        if crate::block_entities::ChestVariant::from_block_name(&props.name)
                            .is_some()
                        {
                            self.block_entities.sync_chest_from_props(hit.block, props);
                        } else {
                            self.block_entities.register_chest_ex(
                                hit.block,
                                0.0,
                                target_name_low.contains("copper_chest"),
                            );
                        }
                        self.audio.play_at(
                            SoundEvent::ChestOpen,
                            [
                                hit.block[0] as f32 + 0.5,
                                hit.block[1] as f32 + 0.5,
                                hit.block[2] as f32 + 0.5,
                            ],
                        );
                    } else {
                        if ws_screen == ScreenState::Furnace {
                            let variant = if target_name_low.contains("blast_furnace") {
                                crate::block_entities::FurnaceVariant::BlastFurnace
                            } else if target_name_low.contains("smoker") {
                                crate::block_entities::FurnaceVariant::Smoker
                            } else {
                                crate::block_entities::FurnaceVariant::Furnace
                            };
                            if let Some(prev_pos) = self.block_entities.active_furnace_pos {
                                if prev_pos != hit.block {
                                    self.block_entities.furnaces.insert(
                                        prev_pos,
                                        std::mem::take(&mut self.inventory.furnace),
                                    );
                                    let mut next_state = self
                                        .block_entities
                                        .furnaces
                                        .remove(&hit.block)
                                        .unwrap_or_default();
                                    next_state.variant = variant;
                                    self.inventory.furnace = next_state;
                                } else {
                                    self.inventory.furnace.variant = variant;
                                }
                            } else {
                                let mut next_state = self
                                    .block_entities
                                    .furnaces
                                    .remove(&hit.block)
                                    .unwrap_or_default();
                                next_state.variant = variant;
                                self.inventory.furnace = next_state;
                            }
                            self.block_entities.active_furnace_pos = Some(hit.block);
                        } else if ws_screen == ScreenState::Beacon {
                            self.block_entities.active_beacon_pos = Some(hit.block);
                        } else if ws_screen == ScreenState::EnchantingTable {
                            let mut shelves = 0u8;
                            for dy in 0i32..=1 {
                                for dz in -2i32..=2 {
                                    for dx in -2i32..=2 {
                                        if dx.abs().max(dz.abs()) == 2 {
                                            let mid = self.world.get_block(
                                                bx + dx / 2,
                                                by + dy,
                                                bz + dz / 2,
                                            );
                                            if mid == BlockStateId::AIR {
                                                let b =
                                                    self.world.get_block(bx + dx, by + dy, bz + dz);
                                                if self
                                                    .registry
                                                    .get(b)
                                                    .name
                                                    .to_ascii_lowercase()
                                                    .contains("bookshelf")
                                                {
                                                    shelves = shelves.saturating_add(1).min(15);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            self.inventory.enchanting_bookshelves = shelves;
                        }
                        self.audio.play(SoundEvent::UiClick);
                    }
                    self.set_screen(ws_screen);
                    return;
                }
                if let Some(lines) = self.block_entities.sign_text_at(hit.block).cloned() {
                    let msg = lines
                        .iter()
                        .filter(|l| !l.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" | ");
                    self.set_toast(format!("SIGN: {msg}"));
                    self.push_chat(format!("[SIGN] {msg}"));
                    return;
                }
                if target_blk == LEVER_OFF || target_blk == LEVER_ON {
                    let toggled = if target_blk == LEVER_OFF {
                        LEVER_ON
                    } else {
                        LEVER_OFF
                    };
                    self.world.set_block(bx, by, bz, toggled);
                    self.propagate_redstone([bx, by, bz]);
                    self.remesh_around(bx, by, bz);
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast(if toggled == LEVER_ON {
                        "LEVER: ON (POWER 15)"
                    } else {
                        "LEVER: OFF"
                    });
                    return;
                }
                if target_blk == OAK_DOOR_CLOSED || target_blk == OAK_DOOR_OPEN {
                    let toggled = if target_blk == OAK_DOOR_CLOSED {
                        OAK_DOOR_OPEN
                    } else {
                        OAK_DOOR_CLOSED
                    };
                    self.world.set_block(bx, by, bz, toggled);
                    self.remesh_around(bx, by, bz);
                    self.audio.play(SoundEvent::BreakWood);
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
                let targeted_block_item = matches!(
                    def.id,
                    "flint_and_steel" | "bucket" | "water_bucket" | "bone_meal"
                );
                if targeted_block_item {
                    if let Some(hit) = self.current_target() {
                        let [bx, by, bz] = hit.block;
                        if let Some(net) = self.net.as_mut() {
                            let _ = net.send_place(bx, by, bz, normal_to_mc_face(hit.normal) as i32);
                        }
                    } else if let Some(net) = self.net.as_ref() {
                        let _ = net.send_use_item(0, yaw, pitch);
                    }
                } else if let Some(net) = self.net.as_ref() {
                    net.send_use_item(0, yaw, pitch);
                }
                return;
            }
            match def.action {
                ItemAction::Food { .. } => {
                    let food_tile = self.inventory.hotbar[self.inventory.selected_slot]
                        .as_ref()
                        .map(|s| self.inventory.tile_for_catalog(s.catalog_idx))
                        .unwrap_or(0);
                    self.particles.spawn_food_crumbs(
                        self.camera.pos,
                        self.camera.forward().normalize_or_zero(),
                        self.camera.right().normalize_or_zero(),
                        food_tile,
                        def.tint,
                    );
                    if let Some(msg) = self.inventory.try_consume_selected() {
                        self.audio.play(SoundEvent::Eat);
                        self.set_toast(msg);
                    }
                }
                ItemAction::Potion(_, _) => {
                    if let Some(msg) = self.inventory.try_consume_selected() {
                        self.audio.play(SoundEvent::Drink);
                        self.push_chat(msg.clone());
                        self.set_toast(msg);
                    }
                }
                ItemAction::Tool { .. } => {
                    if def.id == "fishing_rod" {
                        if self.fishing_cast_active {
                            self.fishing_cast_active = false;
                            self.fishing_bobber_pos = None;
                            self.audio.play(SoundEvent::Splash);
                        } else {
                            let bobber = self.camera.pos
                                + self.camera.forward().normalize_or_zero() * 9.0
                                + Vec3::new(0.0, -1.6, 0.0);
                            self.fishing_cast_active = true;
                            self.fishing_bobber_pos = Some(bobber);
                            self.audio.play(SoundEvent::Splash);
                        }
                    } else if def.id == "crossbow" {
                        match self.crossbow_charged {
                            crate::renderer::CrossbowProjectile::Arrow
                            | crate::renderer::CrossbowProjectile::Firework => {
                                let is_fw = self.crossbow_charged
                                    == crate::renderer::CrossbowProjectile::Firework;
                                let speed = if is_fw { 34.0 } else { 42.0 };
                                let dmg = if is_fw { 11.0 } else { 9.0 };
                                self.projectiles.spawn_arrow_with_damage(
                                    self.camera.pos,
                                    self.camera.forward(),
                                    speed,
                                    dmg,
                                );
                                self.crossbow_charged = crate::renderer::CrossbowProjectile::None;
                                self.audio.play(SoundEvent::BreakWood);
                            }
                            crate::renderer::CrossbowProjectile::None => {
                                self.crossbow_charge_secs =
                                    (self.crossbow_charge_secs + 0.36).min(1.0);
                                if self.crossbow_charge_secs >= 1.0 {
                                    self.crossbow_charged =
                                        if self.inventory.count_item("firework_rocket") > 0 {
                                            crate::renderer::CrossbowProjectile::Firework
                                        } else {
                                            crate::renderer::CrossbowProjectile::Arrow
                                        };
                                    self.crossbow_charge_secs = 0.0;
                                    self.audio.play(SoundEvent::BreakWood);
                                }
                            }
                        }
                    } else if def.id == "trident" {
                        if self.player.in_water
                            || self.weather.rain_strength > 0.05
                            || self.trident_charge_secs >= 0.85
                        {
                            self.trident_riptide_timer = 0.65;
                            self.trident_charge_secs = 0.0;
                            self.audio.play(SoundEvent::Splash);
                        } else {
                            self.projectiles.spawn_arrow_with_damage(
                                self.camera.pos,
                                self.camera.forward(),
                                32.0,
                                8.0,
                            );
                            self.audio.play(SoundEvent::BreakWood);
                        }
                    } else if def.id == "bow" {
                        let has_arrow = self.inventory.mode == GameMode::Creative
                            || self.inventory.count_item("arrow") > 0;
                        if !has_arrow {
                            self.set_toast("NO ARROWS IN INVENTORY!");
                            return;
                        }
                        if self.inventory.mode != GameMode::Creative {
                            self.inventory.consume_item("arrow", 1);
                        }
                        let charge = self.bow_charge_secs.clamp(0.25, 1.0);
                        let speed = 14.0 + charge * 30.0;
                        let dmg =
                            3.0 + charge * 7.0 + self.inventory.armor_loadout.power as f32 * 1.5;
                        self.projectiles.spawn_arrow_with_damage(
                            self.camera.pos,
                            self.camera.forward(),
                            speed,
                            dmg,
                        );
                        self.audio.play(SoundEvent::BreakWood);
                    } else if def.id == "flint_and_steel" {
                        if let Some(hit) = self.current_target() {
                            let [bx, by, bz] = hit.block;
                            let [px, py, pz] = hit.place_pos;
                            if self.world.get_block(bx, by, bz) == rc_data::blocks::OBSIDIAN {
                                // O(width + height) outward ray scan per axis (max 2 frame validations)
                                let mut lit = false;
                                for axis_x in [true, false] {
                                    let is_interior = |w: &World, x: i32, y: i32, z: i32| {
                                        let blk = w.get_block(x, y, z);
                                        blk == BlockStateId::AIR || blk == NETHER_PORTAL
                                    };
                                    if !is_interior(&self.world, px, py, pz) {
                                        continue;
                                    }
                                    let (mut min_u, mut max_u) = (0i32, 0i32);
                                    while min_u > -21 {
                                        let (nx, nz) = if axis_x {
                                            (px + min_u - 1, pz)
                                        } else {
                                            (px, pz + min_u - 1)
                                        };
                                        if is_interior(&self.world, nx, py, nz) {
                                            min_u -= 1;
                                        } else {
                                            break;
                                        }
                                    }
                                    while max_u < 21 {
                                        let (nx, nz) = if axis_x {
                                            (px + max_u + 1, pz)
                                        } else {
                                            (px, pz + max_u + 1)
                                        };
                                        if is_interior(&self.world, nx, py, nz) {
                                            max_u += 1;
                                        } else {
                                            break;
                                        }
                                    }
                                    let (mut min_v, mut max_v) = (0i32, 0i32);
                                    while min_v > -21
                                        && is_interior(&self.world, px, py + min_v - 1, pz)
                                    {
                                        min_v -= 1;
                                    }
                                    while max_v < 21
                                        && is_interior(&self.world, px, py + max_v + 1, pz)
                                    {
                                        max_v += 1;
                                    }
                                    let width = (max_u - min_u + 1) + 2;
                                    let height = (max_v - min_v + 1) + 2;
                                    let origin = if axis_x {
                                        [px + min_u - 1, py + min_v - 1, pz]
                                    } else {
                                        [px, py + min_v - 1, pz + min_u - 1]
                                    };
                                    if rc_world::dimension::is_valid_nether_portal_frame(
                                        &self.world,
                                        origin,
                                        axis_x,
                                        width,
                                        height,
                                    ) {
                                        for fv in 1..(height - 1) {
                                            for fu in 1..(width - 1) {
                                                let (wx, wy, wz) = if axis_x {
                                                    (origin[0] + fu, origin[1] + fv, origin[2])
                                                } else {
                                                    (origin[0], origin[1] + fv, origin[2] + fu)
                                                };
                                                self.world.set_block(wx, wy, wz, NETHER_PORTAL);
                                                self.remesh_around(wx, wy, wz);
                                            }
                                        }
                                        lit = true;
                                        break;
                                    }
                                }
                                if lit {
                                    self.audio.play_at(
                                        SoundEvent::PlaceBlock,
                                        [px as f32 + 0.5, py as f32 + 0.5, pz as f32 + 0.5],
                                    );
                                    self.particles.spawn_crit_stars(Vec3::new(
                                        px as f32 + 0.5,
                                        py as f32 + 0.5,
                                        pz as f32 + 0.5,
                                    ));
                                    let _ = self.inventory.damage_selected_tool(0.05);
                                    self.set_toast("NETHER PORTAL IGNITED!");
                                } else {
                                    self.set_toast("BUILD A 4x5+ OBSIDIAN FRAME TO IGNITE PORTAL");
                                }
                            }
                        }
                    }
                }
                ItemAction::Material => {
                    if def.id == "brush" {
                        self.item_use_secs = 0.05;
                        self.audio.play(SoundEvent::StepSand);
                        return;
                    } else if def.id == "goat_horn" {
                        self.item_use_secs = 0.05;
                        self.audio.play(SoundEvent::LevelUp);
                        return;
                    }
                    if def.id == "bucket" {
                        if let Some(hit) = self.current_target() {
                            let [px, py, pz] = hit.place_pos;
                            let [bx, by, bz] = hit.block;
                            let target_pos = if self.world.get_block(px, py, pz)
                                == rc_data::blocks::WATER
                            {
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
                                return;
                            }
                        }
                    } else if def.id == "water_bucket" {
                        if let Some(hit) = self.current_target() {
                            let [px, py, pz] = hit.place_pos;
                            self.world.set_block(px, py, pz, rc_data::blocks::WATER);
                            self.remesh_around(px, py, pz);
                            self.inventory.replace_selected_item("bucket");
                            self.audio.play_at(
                                SoundEvent::PlaceBlock,
                                [px as f32 + 0.5, py as f32 + 0.5, pz as f32 + 0.5],
                            );
                            return;
                        }
                    } else if def.id == "bone_meal" {
                        if let Some(hit) = self.current_target() {
                            let [bx, by, bz] = hit.block;
                            let blk = self.world.get_block(bx, by, bz);
                            if (blk == GRASS || blk == DIRT)
                                && self.world.get_block(bx, by + 1, bz) == rc_data::blocks::AIR
                            {
                                let flora = if (bx + bz) & 1 == 0 {
                                    TALL_GRASS
                                } else {
                                    POPPY
                                };
                                self.world.set_block(bx, by + 1, bz, flora);
                                self.remesh_around(bx, by + 1, bz);
                                self.inventory.consume_one();
                                self.particles.spawn_crit_stars(Vec3::new(
                                    bx as f32 + 0.5,
                                    by as f32 + 1.2,
                                    bz as f32 + 0.5,
                                ));
                                self.audio.play_at(
                                    SoundEvent::PlaceBlock,
                                    [bx as f32 + 0.5, by as f32 + 1.5, bz as f32 + 0.5],
                                );
                                return;
                            }
                        }
                    } else if def.id == "ender_pearl" {
                        self.projectiles
                            .spawn_ender_pearl(self.camera.pos, self.camera.forward());
                        self.inventory.consume_one();
                        self.audio.play(SoundEvent::BreakWood);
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
                        #[cfg(feature = "offline-sandbox")]
                        if let Some((mpos, _mname)) =
                            self.mobs
                                .try_feed_mob(self.camera.pos, self.camera.forward(), 4.5)
                        {
                            self.inventory.consume_one();
                            self.particles.spawn_crit_stars(mpos);
                            self.audio.play(SoundEvent::Eat);
                            return;
                        }
                    }
                    let armor_slot = crate::armor::ArmorLoadout::parse_item_id(def.id);
                    if let Some((slot, tier)) = armor_slot {
                        self.inventory.armor_loadout.equip(slot, tier);
                        self.inventory.sync_armor_points();
                        self.inventory.consume_one();
                        self.audio.play(SoundEvent::PlaceBlock);
                        self.set_toast(format!(
                            "EQUIPPED {} ARMOR (DEF {})",
                            tier.label(),
                            self.inventory.armor
                        ));
                    }
                }
                ItemAction::PlaceBlock(block) => {
                    if let Some(hit) = self.current_target() {
                        let [px, py, pz] = hit.place_pos;
                        if !(-64..=319).contains(&py)
                            || (!self.fly_mode && self.player.overlaps_block(px, py, pz))
                        {
                            return;
                        }
                        self.world.set_block(px, py, pz, block);
                        if block == CHEST {
                            self.block_entities.register_chest([px, py, pz], 0.0);
                        } else if block == TORCH {
                            self.block_entities.register_torch([px, py, pz]);
                        } else if block == FURNACE {
                            self.block_entities.register_lit_furnace([px, py, pz]);
                            self.block_entities.register_furnace_state(
                                [px, py, pz],
                                crate::block_entities::FurnaceVariant::Furnace,
                            );
                        } else if block == ENCHANTING_TABLE {
                            self.block_entities.register_enchanting_table([px, py, pz]);
                        } else {
                            let placed_name = self.registry.get(block).name.to_ascii_lowercase();
                            if placed_name.contains("copper_chest") {
                                self.block_entities
                                    .register_chest_ex([px, py, pz], 0.0, true);
                            } else if placed_name.contains("blast_furnace") {
                                self.block_entities.register_lit_furnace([px, py, pz]);
                                self.block_entities.register_furnace_state(
                                    [px, py, pz],
                                    crate::block_entities::FurnaceVariant::BlastFurnace,
                                );
                            } else if placed_name.contains("smoker") {
                                self.block_entities.register_lit_furnace([px, py, pz]);
                                self.block_entities.register_furnace_state(
                                    [px, py, pz],
                                    crate::block_entities::FurnaceVariant::Smoker,
                                );
                            } else if placed_name.contains("campfire") {
                                self.block_entities.register_campfire([px, py, pz]);
                            } else if placed_name.contains("hopper") {
                                self.block_entities.register_hopper([px, py, pz]);
                            } else if placed_name.contains("lightning_rod") {
                                self.block_entities.register_lightning_rod([px, py, pz]);
                            } else if placed_name.contains("respawn_anchor") {
                                self.block_entities.register_respawn_anchor([px, py, pz]);
                            } else if placed_name.contains("beacon") {
                                let mut mineral_blocks = 0u32;
                                for layer in 1..=4i32 {
                                    let mut full_layer = true;
                                    let mut layer_count = 0u32;
                                    for dz in -layer..=layer {
                                        for dx in -layer..=layer {
                                            let b =
                                                self.world.get_block(px + dx, py - layer, pz + dz);
                                            let n = self.registry.get(b).name.to_ascii_lowercase();
                                            let is_mineral = n.contains("iron_block")
                                                || n.contains("gold_block")
                                                || n.contains("diamond_block")
                                                || n.contains("emerald_block")
                                                || n.contains("netherite_block");
                                            if is_mineral {
                                                layer_count += 1;
                                            } else {
                                                full_layer = false;
                                            }
                                        }
                                    }
                                    if full_layer {
                                        mineral_blocks += layer_count;
                                    } else {
                                        break;
                                    }
                                }
                                let lvl = self
                                    .block_entities
                                    .register_beacon([px, py, pz], mineral_blocks);
                                if lvl > 0 {
                                    self.set_toast(format!("BEACON ACTIVATED (LEVEL {lvl})"));
                                }
                            }
                        }
                        #[cfg(feature = "offline-sandbox")]
                        if RedstoneNetwork::is_redstone_block(block) {
                            self.propagate_redstone([px, py, pz]);
                        }
                        self.remesh_around(px, py, pz);
                        self.inventory.consume_one();
                        let placed_name = self.registry.get(block).name.as_ref();
                        let group =
                            crate::vanilla_sounds::BlockSoundGroup::from_block_name(placed_name);
                        self.audio.play_block_sound(
                            group,
                            crate::vanilla_sounds::BlockSoundKind::Place,
                            [px as f32 + 0.5, py as f32 + 0.5, pz as f32 + 0.5],
                        );
                        if let Some(net) = self.net.as_mut() {
                            let [bx, by, bz] = hit.block;
                            let seq = net.send_place(bx, by, bz, normal_to_mc_face(hit.normal) as i32);
                            self.block_predictions
                                .record_with_seq(seq, [px, py, pz], BlockStateId::AIR);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod v68_tests {
    use super::*;

    #[test]
    fn workstation_block_names_map_to_expected_screens() {
        assert_eq!(
            workstation_screen_for_block_name("minecraft:anvil"),
            Some(ScreenState::Anvil)
        );
        assert_eq!(
            workstation_screen_for_block_name("chipped_anvil"),
            Some(ScreenState::Anvil)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:enchanting_table"),
            Some(ScreenState::EnchantingTable)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:stonecutter"),
            Some(ScreenState::Stonecutter)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:loom"),
            Some(ScreenState::Loom)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:grindstone"),
            Some(ScreenState::Grindstone)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:cartography_table"),
            Some(ScreenState::CartographyTable)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:beacon"),
            Some(ScreenState::Beacon)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:crafter"),
            Some(ScreenState::Crafter)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:smithing_table"),
            Some(ScreenState::SmithingTable)
        );
        assert_eq!(
            workstation_screen_for_block_name("minecraft:brewing_stand"),
            Some(ScreenState::BrewingStand)
        );
        assert_eq!(workstation_screen_for_block_name("minecraft:stone"), None);
    }
}

#[cfg(test)]
mod w10_outline_tests {
    use super::*;

    fn make_test_registry() -> (BlockRegistry, Vec<(&'static str, BlockStateId)>) {
        let json = r#"{
            "minecraft:air": { "states": [ { "id": 0, "default": true } ] },
            "minecraft:oak_stairs": { "states": [
                { "id": 1, "properties": { "facing": "north", "half": "bottom", "shape": "straight" } },
                { "id": 2, "properties": { "facing": "north", "half": "bottom", "shape": "inner_left" } }
            ] },
            "minecraft:oak_slab": { "states": [ { "id": 3, "properties": { "type": "bottom" } } ] },
            "minecraft:oak_fence": { "states": [ { "id": 4, "properties": { "north": "true", "south": "false", "east": "true", "west": "false" } } ] },
            "minecraft:wall_torch": { "states": [ { "id": 5, "properties": { "facing": "east" } } ] },
            "minecraft:anvil": { "states": [ { "id": 6, "properties": { "facing": "north" } } ] },
            "minecraft:hopper": { "states": [ { "id": 7, "properties": { "facing": "down" } } ] },
            "minecraft:lectern": { "states": [ { "id": 8, "properties": { "facing": "north" } } ] },
            "minecraft:poppy": { "states": [ { "id": 9 } ] },
            "minecraft:farmland": { "states": [ { "id": 10, "properties": { "moisture": "7" } } ] },
            "minecraft:snow": { "states": [ { "id": 11, "properties": { "layers": "3" } } ] }
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json(json, |_| Some(1))
            .expect("valid test blocks json");
        let ids = vec![
            ("oak_stairs_straight", BlockStateId(1)),
            ("oak_stairs_inner", BlockStateId(2)),
            ("oak_slab", BlockStateId(3)),
            ("oak_fence", BlockStateId(4)),
            ("wall_torch", BlockStateId(5)),
            ("anvil", BlockStateId(6)),
            ("hopper", BlockStateId(7)),
            ("lectern", BlockStateId(8)),
            ("poppy", BlockStateId(9)),
            ("farmland", BlockStateId(10)),
            ("snow", BlockStateId(11)),
        ];
        (reg, ids)
    }

    #[test]
    fn w10_voxel_shape_multi_box_outlines_match_vanilla_geometry() {
        let (reg, ids) = make_test_registry();
        let mut world = World::new();
        for (i, &(_, id)) in ids.iter().enumerate() {
            world.set_block(i as i32 * 2, 10, 0, id);
        }

        // Straight stairs: 2 boxes (base slab + upper step)
        let stair_straight = block_outline_boxes(&world, &reg, [0, 10, 0]);
        assert_eq!(stair_straight.len(), 2);
        assert!((stair_straight[0][4] - 0.5).abs() < 1e-5);
        assert!((stair_straight[1][1] - 0.5).abs() < 1e-5);

        // Inner-corner stairs: 3 boxes (base slab + 2 L-shaped upper quadrants)
        let stair_inner = block_outline_boxes(&world, &reg, [2, 10, 0]);
        assert_eq!(stair_inner.len(), 3);

        // Bottom slab: single half-height box
        let slab = block_outline_boxes(&world, &reg, [4, 10, 0]);
        assert_eq!(slab.len(), 1);
        assert!((slab[0][4] - 0.5).abs() < 1e-5);

        // Connected fence (north + east): post + 2 rails = 3 boxes
        let fence = block_outline_boxes(&world, &reg, [6, 10, 0]);
        assert_eq!(fence.len(), 3);

        // Wall torch: wall-attached compact box (x1 <= 5/16)
        let wtorch = block_outline_boxes(&world, &reg, [8, 10, 0]);
        assert_eq!(wtorch.len(), 1);
        assert!(wtorch[0][3] <= 5.1 / 16.0);

        // Anvil, Hopper, Lectern: 3-part multi-box outlines
        assert_eq!(block_outline_boxes(&world, &reg, [10, 10, 0]).len(), 3);
        assert_eq!(block_outline_boxes(&world, &reg, [12, 10, 0]).len(), 3);
        assert_eq!(block_outline_boxes(&world, &reg, [14, 10, 0]).len(), 3);

        // Poppy: shrunk flower bounding box (width = 6/16)
        let poppy = block_outline_boxes(&world, &reg, [16, 10, 0]);
        assert_eq!(poppy.len(), 1);
        assert!(((poppy[0][3] - poppy[0][0]) - 6.0 / 16.0).abs() < 1e-4);

        // Farmland: 15/16 height
        let farmland = block_outline_boxes(&world, &reg, [18, 10, 0]);
        assert_eq!(farmland.len(), 1);
        assert!((farmland[0][4] - 15.0 / 16.0).abs() < 1e-5);

        // Snow layers=3: 6/16 height
        let snow = block_outline_boxes(&world, &reg, [20, 10, 0]);
        assert_eq!(snow.len(), 1);
        assert!((snow[0][4] - 6.0 / 16.0).abs() < 1e-5);
    }

    /// N20 (v189 ★ Phase N2 Milestone): Vanilla `BlockBehaviour::getDestroyProgress` benchmark suite.
    #[test]
    fn benchmark_netherite_eff5_haste2_instamines_stone() {
        let stone = rc_world::block_dig_spec("minecraft:stone");
        let bedrock = rc_world::block_dig_spec("minecraft:bedrock");
        let torch = rc_world::block_dig_spec("minecraft:torch");

        assert_eq!(
            calc_dig_progress_per_tick(bedrock, DigContext::default()),
            0.0
        );
        assert_eq!(
            calc_dig_progress_per_tick(torch, DigContext::default()),
            1.0
        );

        let instamine_prog = calc_dig_progress_per_tick(
            stone,
            DigContext {
                tool_kind: rc_world::DigToolKind::Pickaxe,
                tool_tier: 5,
                efficiency_level: 5,
                haste_level: 2,
                ..Default::default()
            },
        );
        assert!(
            instamine_prog >= 1.0,
            "Efficiency V Netherite Pickaxe + Haste II must instamine stone, got {instamine_prog}"
        );

        let hand_prog = calc_dig_progress_per_tick(stone, DigContext::default());
        assert!((hand_prog - (1.0 / 150.0)).abs() < 1e-6);

        let air_prog = calc_dig_progress_per_tick(
            stone,
            DigContext {
                on_ground: false,
                ..Default::default()
            },
        );
        assert!((air_prog - hand_prog * 0.2).abs() < 1e-6);

        let water_prog = calc_dig_progress_per_tick(
            stone,
            DigContext {
                in_water: true,
                has_aqua_affinity: false,
                ..Default::default()
            },
        );
        assert!((water_prog - hand_prog * 0.2).abs() < 1e-6);

        let fat_prog = calc_dig_progress_per_tick(
            stone,
            DigContext {
                mining_fatigue_level: 2,
                ..Default::default()
            },
        );
        assert!((fat_prog - hand_prog * 0.09).abs() < 1e-6);
    }
}
