//! Entity lifecycle, motion, metadata, attributes, passengers & status effect handlers.

use super::resolve_mob_effect_key;
use super::super::*;

impl App {
    pub(super) fn dispatch_entity_event(&mut self, wev: WorldEvent) -> Option<WorldEvent> {
        match wev {
            WorldEvent::EntitySpawn {
                id,
                uuid,
                entity_type,
                x,
                y,
                z,
            } => {
                let entity_type_name = self
                    .registry_store
                    .resolve_entity_type_name(entity_type)
                    .unwrap_or("");
                self.entities
                    .spawn_with_uuid(id, uuid, entity_type, entity_type_name, x, y, z);
                let is_lightning =
                    entity_type_name.strip_prefix("minecraft:").unwrap_or(entity_type_name)
                        == "lightning_bolt";
                if is_lightning {
                    // W44: Server-spawned `minecraft:lightning_bolt` triggers 3D forked bolt + sky flash
                    self.weather
                        .spawn_lightning_bolt(Vec3::new(x as f32, y as f32, z as f32));
                }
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
            WorldEvent::HurtAnimation { id, yaw } => {
                self.entities.trigger_hurt(id);
                if id == self.local_entity_id {
                    self.damage_flash = 1.0;
                    self.gamepad.trigger_rumble(
                        crate::gamepad::RumblePreset::Damage,
                        self.settings.controls.gamepad_rumble,
                    );
                    let tilt_scale = self.settings.video.damage_tilt as f32 / 100.0;
                    self.camera.trigger_directional_hurt(yaw, tilt_scale);
                    self.hand_swing = self.hand_swing.max(0.28 * tilt_scale);
                    self.audio.play(SoundEvent::Hurt);
                }
            }
            WorldEvent::EntityAnimation { id, animation } => {
                self.entities.trigger_animation(id, animation);
            }
            WorldEvent::EntityVelocity { id, vx, vy, vz } => {
                if id == self.local_entity_id {
                    // N17 (v186): Direct server knockback / motion assignment (vx/8000, vy/8000, vz/8000 already scaled)
                    self.player.vel = SimVec3::new(vx as f64, vy as f64, vz as f64);
                } else {
                    self.entities.set_velocity(id, vx, vy, vz);
                }
            }
            WorldEvent::EntityAttributes { entity_id, entries } => {
                if entity_id == self.local_entity_id {
                    // N16 (v185): Sync authoritative movement/jump/gravity/step/sneak/water attributes
                    for entry in &entries {
                        let mods: Vec<(f64, u8)> = entry
                            .modifiers
                            .iter()
                            .map(|m| (m.amount, m.operation))
                            .collect();
                        if let Some(name) = self
                            .registry_store
                            .resolve_attribute_name(entry.attribute_id)
                        {
                            self.player.attributes.apply_network_attribute_by_name(
                                name,
                                entry.base_value,
                                &mods,
                            );
                        }
                    }
                }
            }
            WorldEvent::UpdateMobEffect {
                entity_id,
                effect_id,
                amplifier,
                duration,
                flags,
            } => {
                if entity_id == self.local_entity_id {
                    let secs = (duration.max(20) as f32) / 20.0;
                    let is_ambient = (flags & 0x01) != 0;
                    let effect_key = resolve_mob_effect_key(
                        self.registry_store.resolve_mob_effect_name(effect_id),
                    );
                    match effect_key {
                        "speed" => {
                            self.speed_effect_amp = (amplifier + 1).max(1);
                            self.inventory.add_effect_ambient(
                                crate::inventory::StatusEffectKind::Speed,
                                secs,
                                is_ambient,
                            );
                        }
                        "slowness" => {
                            self.player.effects.slowness_amp = Some(amplifier.clamp(0, 255) as u8);
                        }
                        "haste" => {
                            self.haste_level = (amplifier + 1).clamp(1, 255) as u8;
                            self.inventory.add_effect_ambient(
                                crate::inventory::StatusEffectKind::Haste,
                                secs,
                                is_ambient,
                            );
                        }
                        "mining_fatigue" => {
                            self.mining_fatigue_level = (amplifier + 1).clamp(1, 255) as u8
                        }
                        "jump_boost" => {
                            self.player.effects.jump_boost_amp =
                                Some(amplifier.clamp(0, 255) as u8);
                            self.inventory.add_effect_ambient(
                                crate::inventory::StatusEffectKind::JumpBoost,
                                secs,
                                is_ambient,
                            );
                        }
                        "nausea" => self.nausea_timer = secs.max(2.0),
                        "regeneration" => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Regeneration,
                            secs,
                            is_ambient,
                        ),
                        "fire_resistance" => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::FireResistance,
                            secs,
                            is_ambient,
                        ),
                        "water_breathing" => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::WaterBreathing,
                            secs,
                            is_ambient,
                        ),
                        "blindness" => self.blindness_timer = secs.max(2.0),
                        "night_vision" => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::NightVision,
                            secs,
                            is_ambient,
                        ),
                        "hunger" => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Hunger,
                            secs,
                            is_ambient,
                        ),
                        "poison" => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Poison,
                            secs,
                            is_ambient,
                        ),
                        "wither" => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Wither,
                            secs,
                            is_ambient,
                        ),
                        "absorption" => self.inventory.add_effect_ambient(
                            crate::inventory::StatusEffectKind::Absorption,
                            secs,
                            is_ambient,
                        ),
                        "levitation" => {
                            self.player.effects.levitation_amp = Some(amplifier.clamp(0, 255) as u8)
                        }
                        "slow_falling" => self.player.effects.slow_falling = true,
                        "dolphins_grace" => self.player.effects.dolphins_grace = true,
                        "darkness" => self.darkness_timer = secs.max(2.0),
                        _ => {}
                    }
                }
            }
            WorldEvent::RemoveMobEffect {
                entity_id,
                effect_id,
            } => {
                if entity_id == self.local_entity_id {
                    let effect_key = resolve_mob_effect_key(
                        self.registry_store.resolve_mob_effect_name(effect_id),
                    );
                    match effect_key {
                        "speed" => {
                            self.speed_effect_amp = 0;
                            self.inventory
                                .remove_effect(crate::inventory::StatusEffectKind::Speed);
                        }
                        "slowness" => {
                            self.player.effects.slowness_amp = None;
                        }
                        "haste" => {
                            self.haste_level = 0;
                            self.inventory
                                .remove_effect(crate::inventory::StatusEffectKind::Haste);
                        }
                        "mining_fatigue" => self.mining_fatigue_level = 0,
                        "jump_boost" => {
                            self.player.effects.jump_boost_amp = None;
                            self.inventory
                                .remove_effect(crate::inventory::StatusEffectKind::JumpBoost);
                        }
                        "nausea" => self.nausea_timer = 0.0,
                        "regeneration" => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Regeneration),
                        "fire_resistance" => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::FireResistance),
                        "water_breathing" => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::WaterBreathing),
                        "blindness" => self.blindness_timer = 0.0,
                        "night_vision" => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::NightVision),
                        "hunger" => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Hunger),
                        "poison" => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Poison),
                        "wither" => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Wither),
                        "absorption" => self
                            .inventory
                            .remove_effect(crate::inventory::StatusEffectKind::Absorption),
                        "levitation" => self.player.effects.levitation_amp = None,
                        "slow_falling" => self.player.effects.slow_falling = false,
                        "dolphins_grace" => self.player.effects.dolphins_grace = false,
                        "darkness" => self.darkness_timer = 0.0,
                        _ => {}
                    }
                }
            }
            WorldEvent::SetPassengers {
                vehicle_id,
                passenger_ids,
            } => {
                self.entities.set_passengers(vehicle_id, &passenger_ids);
                if passenger_ids.contains(&self.local_entity_id) {
                    self.riding_vehicle_id = Some(vehicle_id);
                    self.riding_vehicle_vel = SimVec3::default();
                    self.riding_vehicle_yaw = self
                        .entities
                        .get(vehicle_id)
                        .map(|e| e.yaw)
                        .unwrap_or(self.camera.yaw);
                    self.horse_jump_charge = 0.0;
                    self.horse_jump_charging = false;
                    self.elytra_gliding = false;
                    self.elytra_firework_boost_ticks = 0;
                } else if self.riding_vehicle_id == Some(vehicle_id) {
                    self.riding_vehicle_id = None;
                    self.riding_vehicle_vel = SimVec3::default();
                    self.horse_jump_charge = 0.0;
                    self.horse_jump_charging = false;
                    self.last_vehicle_input_flags = 0;
                }
            }
            WorldEvent::BedrockEmote {
                entity_id,
                emote_id,
            } => {
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.bedrock_native.last_emote_label =
                        Some((format!("Emote #{entity_id}: {emote_id}"), 3.0));
                }
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = (entity_id, emote_id);
            }
            WorldEvent::EntityMetadataFlags { entity_id, flags } => {
                self.entities.set_metadata_flags(entity_id, flags);
            }
            WorldEvent::EntityItemData {
                entity_id,
                item_id,
                count,
                enchanted,
            } => {
                self.entities
                    .set_item_slot(entity_id, item_id, count, enchanted);
            }
            WorldEvent::EntityFrameRotation {
                entity_id,
                rotation,
            } => {
                self.entities.set_item_frame_rotation(entity_id, rotation);
            }
            WorldEvent::EntityPaintingVariant {
                entity_id,
                variant_id,
            } => {
                self.entities.set_painting_variant(entity_id, variant_id);
            }
            WorldEvent::EntityBabyFlag { entity_id, is_baby } => {
                self.entities.set_is_baby(entity_id, is_baby);
            }
            WorldEvent::EntityCreeperState { entity_id, state } => {
                self.entities.set_creeper_state(entity_id, state);
            }
            WorldEvent::EntitySkinLayers { entity_id, mask } => {
                self.entities.set_skin_layers_mask(entity_id, mask);
                self.entities.set_mob_data_byte(entity_id, mask);
            }
            WorldEvent::EntityDataBatch {
                entity_id,
                flags,
                item_slot,
                item_frame_rotation,
                painting_variant,
                is_baby,
                creeper_state,
                skin_layers_mask,
                mob_data_byte,
                mob_bool_flag,
                variant_id,
                health,
            } => {
                if let Some(f) = flags {
                    self.entities.set_metadata_flags(entity_id, f);
                }
                if let Some((item_id, count, enchanted)) = item_slot {
                    self.entities
                        .set_item_slot(entity_id, item_id, count, enchanted);
                }
                if let Some(rot) = item_frame_rotation {
                    self.entities.set_item_frame_rotation(entity_id, rot);
                }
                if let Some(vid) = painting_variant {
                    self.entities.set_painting_variant(entity_id, vid);
                }
                if let Some(baby) = is_baby {
                    self.entities.set_is_baby(entity_id, baby);
                }
                if let Some(state) = creeper_state {
                    self.entities.set_creeper_state(entity_id, state);
                }
                if let Some(mask) = skin_layers_mask {
                    self.entities.set_skin_layers_mask(entity_id, mask);
                }
                if let Some(b) = mob_data_byte {
                    self.entities.set_mob_data_byte(entity_id, b);
                }
                if let Some(flag) = mob_bool_flag {
                    self.entities.set_mob_bool_flag(entity_id, flag);
                }
                if let Some(vid) = variant_id {
                    self.entities.set_variant_id(entity_id, vid);
                }
                if let Some(hp) = health {
                    self.entities.set_entity_health(entity_id, hp);
                }
            }
            WorldEvent::EntityEquipment { entity_id, slots } => {
                // Convert Java protocol equipment slots (0=Main, 1=Off, 2=Feet, 3=Legs, 4=Chest, 5=Head)
                // and raw protocol item IDs into renderer slots (0=Main, 1=Off, 2=Head, 3=Chest, 4=Legs, 5=Feet)
                // and internal equip codes (1..=10).
                let mapped: Vec<(u8, i32)> = slots
                    .iter()
                    .map(|&(proto_slot, raw_item_id)| {
                        let render_slot = match proto_slot {
                            2 => 5,
                            3 => 4,
                            4 => 3,
                            5 => 2,
                            other => other,
                        };
                        let code: i32 = if raw_item_id == 0 {
                            0
                        } else {
                            let (cat_idx, resolved) =
                                self.inventory.resolve_protocol_item_id(raw_item_id);
                            let name = resolved.as_deref().unwrap_or_else(|| {
                                self.inventory
                                    .catalog
                                    .get(cat_idx)
                                    .map(|d| d.id)
                                    .unwrap_or("")
                            });
                            let short = name.strip_prefix("minecraft:").unwrap_or(name);
                            let is_armor_piece = short.ends_with("_helmet")
                                || short.ends_with("_chestplate")
                                || short.ends_with("_leggings")
                                || short.ends_with("_boots");
                            let is_tool_or_weapon = short.ends_with("_sword")
                                || short.ends_with("_axe")
                                || short.ends_with("_pickaxe")
                                || short.ends_with("_shovel")
                                || short.ends_with("_hoe")
                                || short == "bow"
                                || short == "crossbow"
                                || short == "trident"
                                || short == "mace";
                            if short == "elytra" {
                                7
                            } else if short == "shield" {
                                10
                            } else if short == "turtle_helmet" {
                                8
                            } else if is_armor_piece && short.starts_with("netherite_") {
                                5
                            } else if is_armor_piece && short.starts_with("diamond_") {
                                4
                            } else if is_armor_piece && short.starts_with("iron_") {
                                3
                            } else if is_armor_piece && short.starts_with("golden_") {
                                6
                            } else if is_armor_piece && short.starts_with("chainmail_") {
                                2
                            } else if is_armor_piece && short.starts_with("leather_") {
                                1
                            } else if is_armor_piece && short.starts_with("copper_") {
                                9
                            } else if is_tool_or_weapon {
                                1
                            } else {
                                0
                            }
                        };
                        (render_slot, code)
                    })
                    .collect();
                self.entities.set_equipment(entity_id, &mapped);
            }
            WorldEvent::EntityEvent { id, status } => match status {
                35 => {
                    if id == self.local_entity_id {
                        self.totem_anim.trigger();
                        self.particles.spawn_totem_of_undying(Vec3::new(
                            self.player.pos.x as f32,
                            self.player.pos.y as f32 + 0.9,
                            self.player.pos.z as f32,
                        ));
                        self.audio.play(SoundEvent::LevelUp);
                    } else if let Some(ent) = self.entities.iter().find(|e| e.id == id) {
                        self.particles.spawn_totem_of_undying(Vec3::new(
                            ent.pos[0] as f32,
                            ent.pos[1] as f32 + 0.9,
                            ent.pos[2] as f32,
                        ));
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
                    self.entities.trigger_death(id);
                    if let Some(ent) = self.entities.iter().find(|e| e.id == id) {
                        self.particles.spawn_death_puff(Vec3::new(
                            ent.pos[0] as f32,
                            ent.pos[1] as f32 + 0.8,
                            ent.pos[2] as f32,
                        ));
                    }
                }
                17 => {
                    // W49: Firework rocket explosion entity event
                    if let Some(ent) = self.entities.iter().find(|e| e.id == id) {
                        let origin =
                            Vec3::new(ent.pos[0] as f32, ent.pos[1] as f32, ent.pos[2] as f32);
                        let fw = rc_proto::FireworkExplosion::fallback_for_entity(id);
                        self.particles.spawn_firework_explosion(
                            origin,
                            fw.shape,
                            &fw.colors,
                            &fw.fade_colors,
                            fw.has_trail,
                            fw.has_twinkle,
                            self.camera.pos,
                        );
                        self.audio.play(SoundEvent::BreakStone);
                    }
                }
                _ => {}
            },
            other => return Some(other),
        }
        None
    }

}
