//! Block breaking, dig-packet completion, and primary melee attack routing.
//!
//! Split out of `interaction/mod.rs` so mining/combat protocol changes across Minecraft
//! versions remain isolated from right-click block placement and container interaction.

use crate::*;

impl App {
    pub(crate) fn complete_break_block(&mut self, hit: RaycastHit) {
        self.complete_break_block_inner(hit, false, false);
    }

    pub(crate) fn complete_break_block_after_start(&mut self, hit: RaycastHit, instant_break: bool) {
        self.complete_break_block_inner(hit, true, instant_break);
    }

    fn complete_break_block_inner(
        &mut self,
        hit: RaycastHit,
        start_already_sent: bool,
        instant_break: bool,
    ) {
        self.gamepad.trigger_rumble(
            crate::gamepad::RumblePreset::BlockBreak,
            self.settings.controls.gamepad_rumble,
        );
        let [bx, by, bz] = hit.block;
        let old = self.world.get_block(bx, by, bz);
        let old_props = self.registry.get(old);
        let unbreakable = rc_world::block_dig_spec(&old_props.name).hardness < 0.0;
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
            let face = normal_to_mc_face(hit.normal);
            if start_already_sent {
                if !instant_break {
                    let seq = net.send_dig_action(2, bx, by, bz, face);
                    self.block_predictions.record_with_seq(seq, [bx, by, bz], old);
                }
            } else {
                let seq = net.send_dig(bx, by, bz, face);
                self.block_predictions.record_with_seq(seq, [bx, by, bz], old);
            }
        }
    }

    pub(crate) fn try_primary_attack_or_mine(&mut self) {
        self.sync_held_slot_to_server();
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
                // Never send an attack packet for non-attackable entities (Vanilla server kicks on invalid attack).
                // Resolved strictly via dynamic `minecraft:entity_type` registry lookup.
                let attackable = self.entities.get(eid).is_none_or(|ent| {
                    if let Some(raw_name) = self
                        .registry_store
                        .resolve_entity_type_name(ent.entity_type)
                    {
                        let short = raw_name.strip_prefix("minecraft:").unwrap_or(raw_name);
                        !matches!(
                            short,
                            "area_effect_cloud"
                                | "arrow"
                                | "block_display"
                                | "breeze_wind_charge"
                                | "dragon_fireball"
                                | "egg"
                                | "ender_pearl"
                                | "evoker_fangs"
                                | "experience_bottle"
                                | "experience_orb"
                                | "eye_of_ender"
                                | "falling_block"
                                | "firework_rocket"
                                | "fishing_bobber"
                                | "interaction"
                                | "item"
                                | "item_display"
                                | "lightning_bolt"
                                | "llama_spit"
                                | "marker"
                                | "ominous_item_spawner"
                                | "potion"
                                | "small_fireball"
                                | "snowball"
                                | "spectral_arrow"
                                | "text_display"
                                | "tnt"
                                | "trident"
                                | "wind_charge"
                                | "wither_skull"
                        )
                    } else {
                        false
                    }
                });
                if attackable && dist < block_dist {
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
}
