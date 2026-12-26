//! Progressive Survival mining state machine (`App::step_survival_mining`).
//!
//! Separated from `simulation.rs` so dig-speed formulas, tool tier rules, and
//! `StartDestroyBlock` / `AbortDestroyBlock` protocol synchronization evolve cleanly.

use crate::*;

impl App {
    pub(super) fn step_survival_mining(&mut self, dt: f32) {
        if !(self.screen == ScreenState::InGame
            && self.mining_held
            && self.cursor_grabbed
            && self.inventory.mode == GameMode::Survival)
        {
            return;
        }
        let Some(hit) = self.current_target() else {
            self.reset_mining();
            return;
        };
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
        if prog <= 0.0 {
            self.reset_mining();
            return;
        }
        let dur = if prog >= 1.0 {
            0.0
        } else {
            (1.0 / (prog * 20.0)).max(0.05)
        };
        let face = crate::normal_to_mc_face(hit.normal);
        if self.mining_target != Some(hit.block) {
            if let Some([px, py, pz]) = self.mining_target.take() {
                if let Some(net) = self.net.as_mut() {
                    let _ = net.send_dig_action(1, px, py, pz, self.mining_face);
                }
            }
            self.mining_target = Some(hit.block);
            self.mining_face = face;
            self.mining_elapsed = 0.0;
            // Send StartDestroyBlock (0) immediately so server counts ticks in sync
            if let Some(net) = self.net.as_mut() {
                let seq = net.send_dig_action(0, bx, by, bz, face);
                if dur <= 0.0 {
                    self.block_predictions.record_with_seq(seq, [bx, by, bz], blk);
                }
            }
        }
        self.mining_duration = dur;
        let prev_elapsed = self.mining_elapsed;
        self.mining_elapsed += dt;
        if (prev_elapsed / 0.08).floor() < (self.mining_elapsed / 0.08).floor() {
            let (tid, tint) = self.particle_tile_and_tint(blk, hit.block);
            self.particles
                .spawn_mining_chip_textured(hit.block, blk, tid, tint);
        }
        // Vanilla mining hit sound every 4 ticks (0.20s)
        if (prev_elapsed / 0.20).floor() < (self.mining_elapsed / 0.20).floor() {
            let blk_name = self.registry.get(blk).name.as_ref();
            let group = crate::vanilla_sounds::BlockSoundGroup::from_block_name(blk_name);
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
            self.complete_break_block_after_start(hit, dur <= 0.0);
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
    }
}
