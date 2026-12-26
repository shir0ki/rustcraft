//! Smooth 60+ FPS client-side entity table synced from the vanilla backend
//! (plus animated local demo NPCs for offline preview).
//!
//! Vanilla servers tick entities at 20 Hz (50 ms). Rather than snapping `pos`
//! directly on each packet, `EntityStore` interpolates `(prev_pos -> target_pos)`
//! across a 50–100 ms smoothing window, tracks hurt flash & arm swing timers,
//! and provides ray-AABB hit testing for C2S `Interact` (attack/interact).

use rc_sim::entity_interp::{EntityAnimPose, EntityAnimState, EntityPoseFlags, RemoteEntityTrack};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Entity {
    pub id: i32,
    pub uuid: [u8; 16],
    pub entity_type: i32,
    /// Canonical `minecraft:entity_type` resource name resolved from `RegistryData` / `registries.json`.
    pub entity_type_name: String,
    /// Current smoothly interpolated render position.
    pub pos: [f64; 3],
    /// Interpolation start position.
    pub prev_pos: [f64; 3],
    /// Authoritative latest server target position.
    pub target_pos: [f64; 3],
    /// Interpolation progress `0.0..=1.0` toward `target_pos`.
    pub interp_t: f32,
    /// Latest server-reported velocity (blocks/tick).
    pub vel: [f32; 3],
    pub yaw: f32,
    pub target_yaw: f32,
    /// Relative head yaw in radians (interpolated from `RemoteEntityTrack`).
    pub head_yaw: f32,
    /// Head pitch in radians (interpolated from `RemoteEntityTrack`).
    pub head_pitch: f32,
    pub walk_phase: f32,
    /// Remaining arm-swing animation timer (`0.0..=1.0`).
    pub swing_timer: f32,
    /// Remaining red hurt-flash timer (seconds).
    pub hurt_flash: f32,
    pub metadata_flags: u8,
    pub equipment: [i32; 6],
    /// Decoded `minecraft:item` / `item_frame` slot `(item_id, count, enchanted)` from `SetEntityData`.
    pub item_slot: Option<(i32, i32, bool)>,
    /// Item frame 8-way rotation (`0..=7`, angle = `rotation * 45°`).
    pub item_frame_rotation: u8,
    /// Painting variant registry id (if received via `SetEntityData`).
    pub painting_variant: Option<i32>,
    /// Smoothly interpolated vertical slope pitch (radians) for rail minecarts.
    pub slope_pitch: f32,
    /// Target slope pitch derived from horizontal vs vertical velocity/delta.
    pub target_slope_pitch: f32,
    /// Experience orb value driving Vanilla size-tier scaling.
    pub xp_value: u32,
    /// 3-tick Vanilla smooth interpolation track for remote 20Hz server updates.
    pub track: RemoteEntityTrack,
    /// Framerate-independent articulated limb & posture state machine.
    pub anim_state: EntityAnimState,
    /// Latest computed skeletal animation pose.
    pub anim_pose: EntityAnimPose,
    /// Baby mob flag (`SetEntityData` idx 16 bool on AgeableMob/Zombie).
    pub is_baby: bool,
    /// Death fall animation timer (`Some(0.0..=1.0)` over 1.0s triggered by `EntityEvent status=3`).
    pub death_timer: Option<f32>,
    /// Creeper fuse state (`-1` idle, `1` igniting) and normalized swell (`0.0..=1.0`).
    pub creeper_state: i32,
    pub creeper_swell: f32,
    /// Player skin layer bitmask from `SetEntityData` index 17 (`0x7F` = all layers visible).
    pub skin_layers_mask: u8,
    /// Mob-specific byte bitfield at metadata index 17 (Sheep wool+sheared `0x10`, TamableAnimal `0x04`, Bee nectar `0x08`).
    pub mob_data_byte: u8,
    /// Mob-specific boolean state at metadata index 17 (Creeper powered, Ghast shooting, Enderman screaming, Pig saddled).
    pub mob_bool_flag: bool,
    /// Mob variant / oxidation / invuln VarInt decoded from `SetEntityData`.
    pub variant_id: i32,
    /// Latest synced entity health (if reported by `SetEntityData` index 9).
    pub health: Option<f32>,
}

impl Entity {
    #[inline]
    pub fn death_progress(&self) -> f32 {
        self.death_timer.unwrap_or(0.0).clamp(0.0, 1.0)
    }
}

#[derive(Default, Debug)]
pub struct EntityStore {
    entities: HashMap<i32, Entity>,
    vehicle_passengers: HashMap<i32, Vec<i32>>,
}

impl EntityStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entities.clear();
        self.vehicle_passengers.clear();
    }

    #[inline]
    pub fn get(&self, id: i32) -> Option<&Entity> {
        self.entities.get(&id)
    }

    /// N18 (v187): Update locally piloted vehicle position & yaw immediately for zero-latency riding.
    pub fn set_local_vehicle_pos(&mut self, id: i32, pos: [f64; 3], yaw: f32) {
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.prev_pos = ent.pos;
            ent.pos = pos;
            ent.target_pos = pos;
            ent.interp_t = 1.0;
            ent.yaw = yaw;
            ent.target_yaw = yaw;
            ent.track.snap_to(pos, yaw.to_degrees());
        }
    }

    #[cfg(test)]
    pub fn spawn(&mut self, id: i32, entity_type_name: &str, x: f64, y: f64, z: f64) {
        self.spawn_with_uuid(id, [0u8; 16], 0, entity_type_name, x, y, z);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_with_uuid(
        &mut self,
        id: i32,
        uuid: [u8; 16],
        entity_type: i32,
        entity_type_name: &str,
        x: f64,
        y: f64,
        z: f64,
    ) {
        let fast_entity = is_fast_entity_name(entity_type_name);
        self.entities.insert(
            id,
            Entity {
                id,
                uuid,
                entity_type,
                entity_type_name: entity_type_name.to_owned(),
                pos: [x, y, z],
                prev_pos: [x, y, z],
                target_pos: [x, y, z],
                interp_t: 1.0,
                vel: [0.0; 3],
                yaw: 0.0,
                target_yaw: 0.0,
                head_yaw: 0.0,
                head_pitch: 0.0,
                walk_phase: 0.0,
                swing_timer: 0.0,
                hurt_flash: 0.0,
                metadata_flags: 0,
                equipment: [0; 6],
                item_slot: None,
                item_frame_rotation: 0,
                painting_variant: None,
                slope_pitch: 0.0,
                target_slope_pitch: 0.0,
                xp_value: 5,
                track: if fast_entity {
                    RemoteEntityTrack::with_tuning([x, y, z], 0.0, 0.0, 0.0, 0.08, 24.0)
                } else {
                    RemoteEntityTrack::new([x, y, z], 0.0, 0.0, 0.0)
                },
                anim_state: EntityAnimState::default(),
                anim_pose: EntityAnimPose::default(),
                is_baby: false,
                death_timer: None,
                creeper_state: -1,
                creeper_swell: 0.0,
                skin_layers_mask: 0x7F,
                mob_data_byte: 0,
                mob_bool_flag: false,
                variant_id: 0,
                health: None,
            },
        );
    }


    pub fn move_to(&mut self, id: i32, x: f64, y: f64, z: f64) {
        if let Some(ent) = self.entities.get_mut(&id) {
            let dx = x - ent.target_pos[0];
            let dy = y - ent.target_pos[1];
            let dz = z - ent.target_pos[2];
            let horiz = (dx * dx + dz * dz).sqrt();
            if horiz > 0.002 {
                ent.target_yaw = (dx as f32).atan2(dz as f32);
                ent.target_slope_pitch = (dy as f32).atan2(horiz as f32).clamp(-0.85, 0.85);
            }
            ent.prev_pos = ent.pos;
            ent.target_pos = [x, y, z];
            ent.interp_t = 0.0;
            let yaw_deg = ent.target_yaw.to_degrees();
            let keep_pitch = ent.track.target_pitch;
            let keep_head = ent.track.target_head_yaw;
            ent.track
                .push_server_update([x, y, z], yaw_deg, keep_pitch, Some(keep_head));
        }
    }

    pub fn move_delta(&mut self, id: i32, dx: f64, dy: f64, dz: f64) {
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.prev_pos = ent.pos;
            ent.target_pos[0] += dx;
            ent.target_pos[1] += dy;
            ent.target_pos[2] += dz;
            ent.interp_t = 0.0;
            let horiz = (dx * dx + dz * dz).sqrt();
            if horiz > 0.002 {
                ent.target_yaw = (dx as f32).atan2(dz as f32);
                ent.target_slope_pitch = (dy as f32).atan2(horiz as f32).clamp(-0.85, 0.85);
            }
            let yaw_deg = ent.target_yaw.to_degrees();
            let keep_pitch = ent.track.target_pitch;
            let keep_head = ent.track.target_head_yaw;
            ent.track
                .push_server_update(ent.target_pos, yaw_deg, keep_pitch, Some(keep_head));
        }
    }

    pub fn set_velocity(&mut self, id: i32, vx: f32, vy: f32, vz: f32) {
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.vel = [vx, vy, vz];
        }
    }

    pub fn trigger_animation(&mut self, id: i32, animation: u8) {
        if let Some(ent) = self.entities.get_mut(&id) {
            match animation {
                0 | 3 => {
                    ent.swing_timer = 1.0; // Main / offhand swing
                    ent.anim_state.trigger_swing();
                }
                1 => {
                    ent.hurt_flash = 0.45; // Legacy hurt flash
                    ent.anim_state.trigger_hurt();
                }
                _ => {}
            }
        }
    }

    pub fn set_metadata_flags(&mut self, id: i32, flags: u8) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.metadata_flags = flags;
        }
    }

    pub fn set_mob_data_byte(&mut self, id: i32, val: u8) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.mob_data_byte = val;
        }
    }

    pub fn set_mob_bool_flag(&mut self, id: i32, val: bool) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.mob_bool_flag = val;
        }
    }

    pub fn set_variant_id(&mut self, id: i32, val: i32) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.variant_id = val;
        }
    }

    pub fn set_entity_health(&mut self, id: i32, health: f32) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.health = Some(health);
        }
    }

    pub fn set_item_slot(&mut self, id: i32, item_id: i32, count: i32, enchanted: bool) {
        if let Some(e) = self.entities.get_mut(&id) {
            if count > 0 {
                e.item_slot = Some((item_id, count, enchanted));
            } else {
                e.item_slot = None;
            }
        }
    }

    pub fn set_item_frame_rotation(&mut self, id: i32, rotation: u8) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.item_frame_rotation = rotation & 7;
        }
    }

    pub fn set_painting_variant(&mut self, id: i32, variant_id: i32) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.painting_variant = Some(variant_id);
        }
    }

    #[allow(dead_code)]
    pub fn set_xp_value(&mut self, id: i32, value: u32) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.xp_value = value;
        }
    }

    pub fn set_equipment(&mut self, id: i32, slots: &[(u8, i32)]) {
        if let Some(e) = self.entities.get_mut(&id) {
            for &(slot, item_id) in slots {
                if (slot as usize) < 6 {
                    e.equipment[slot as usize] = item_id;
                }
            }
        }
    }

    pub fn trigger_hurt(&mut self, id: i32) {
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.hurt_flash = 0.45;
            ent.anim_state.trigger_hurt();
        }
    }

    pub fn trigger_death(&mut self, id: i32) {
        if let Some(ent) = self.entities.get_mut(&id) {
            if ent.death_timer.is_none() {
                ent.death_timer = Some(0.0);
            }
        }
    }

    pub fn set_is_baby(&mut self, id: i32, is_baby: bool) {
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.is_baby = is_baby;
        }
    }

    pub fn set_creeper_state(&mut self, id: i32, state: i32) {
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.creeper_state = state;
        }
    }

    pub fn set_skin_layers_mask(&mut self, id: i32, mask: u8) {
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.skin_layers_mask = mask & 0x7F;
        }
    }

    #[allow(dead_code)]
    pub fn set_head_rotation(&mut self, id: i32, head_yaw_deg: f32, pitch_deg: f32) {
        if let Some(ent) = self.entities.get_mut(&id) {
            ent.track.push_head_yaw(head_yaw_deg);
            if pitch_deg.is_finite() {
                ent.track.target_pitch = pitch_deg.clamp(-90.0, 90.0);
            }
        }
    }

    pub fn set_passengers(&mut self, vehicle_id: i32, passenger_ids: &[i32]) {
        if passenger_ids.is_empty() {
            self.vehicle_passengers.remove(&vehicle_id);
        } else {
            self.vehicle_passengers
                .insert(vehicle_id, passenger_ids.to_vec());
        }
    }

    /// Advance 60+ FPS interpolation, demo orbits, and animation timers.
    pub fn step_demo(&mut self, dt: f32) {
        for ent in self.entities.values_mut() {
            let prev = ent.pos;
            let tr = ent.track.advance(dt);
            ent.pos = tr.pos;
            ent.yaw = tr.yaw.to_radians();
            ent.head_yaw = rc_sim::entity_interp::shortest_angle_delta(tr.yaw, tr.head_yaw)
                .to_radians();
            ent.head_pitch = tr.pitch.to_radians();

            let step_dx = ent.pos[0] - prev[0];
            let step_dz = ent.pos[2] - prev[2];
            let horiz_speed_bps = if dt > 1e-5 {
                ((step_dx * step_dx + step_dz * step_dz).sqrt() as f32) / dt
            } else {
                0.0
            };
            let flags = EntityPoseFlags {
                crouching: (ent.metadata_flags & 0x02) != 0,
                sprinting: (ent.metadata_flags & 0x08) != 0,
                swimming: (ent.metadata_flags & 0x10) != 0,
                elytra_flying: (ent.metadata_flags & 0x80) != 0,
                on_ground: true,
            };
            ent.anim_pose = ent.anim_state.step(dt, horiz_speed_bps, flags);
            ent.walk_phase = ent.anim_pose.limb_swing;
            ent.swing_timer = ent.anim_pose.swing_progress;
            ent.hurt_flash = ent.anim_pose.hurt_flash * 0.45;
            let pitch_alpha = (dt * 12.0).clamp(0.0, 1.0);
            ent.slope_pitch += (ent.target_slope_pitch - ent.slope_pitch) * pitch_alpha;
            if let Some(t) = ent.death_timer.as_mut() {
                *t = (*t + dt).min(1.0);
            }
            if ent.creeper_state > 0 {
                ent.creeper_swell = (ent.creeper_swell + dt / 1.5).min(1.0);
            } else if ent.creeper_swell > 0.0 {
                ent.creeper_swell = (ent.creeper_swell - dt / 1.5).max(0.0);
            }
        }
        // Sync remote passenger positions to their vehicle
        if !self.vehicle_passengers.is_empty() {
            let pairs: Vec<(i32, [f64; 3], f32, Vec<i32>)> = self
                .vehicle_passengers
                .iter()
                .filter_map(|(&vid, pids)| {
                    self.entities
                        .get(&vid)
                        .map(|v| (vid, v.pos, v.yaw, pids.clone()))
                })
                .collect();
            for (_vid, vpos, vyaw, pids) in pairs {
                for (slot_idx, pid) in pids.into_iter().enumerate() {
                    if let Some(p) = self.entities.get_mut(&pid) {
                        let seat_offset = if slot_idx == 0 { 0.0 } else { -0.45 };
                        p.pos = [
                            vpos[0] - (vyaw.sin() as f64) * seat_offset,
                            vpos[1] + 0.62,
                            vpos[2] - (vyaw.cos() as f64) * seat_offset,
                        ];
                        p.target_pos = p.pos;
                        p.track.snap_to(p.pos, p.yaw.to_degrees());
                    }
                }
            }
        }
    }

    /// Raycast against remote entities (for C2S `Interact` attack/interact).
    /// Returns `(entity_id, distance)` of the closest hit within `max_dist`.
    pub fn raycast_entity(
        &self,
        origin: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
        ignore_id: Option<i32>,
    ) -> Option<(i32, f32)> {
        let mut best: Option<(i32, f32)> = None;
        for ent in self.entities.values() {
            if Some(ent.id) == ignore_id {
                continue;
            }
            let st = entity_visual_style(&ent.entity_type_name);
            let half_w = (st.width * 0.5).max(0.3);
            let ex = ent.pos[0] as f32;
            let ey = ent.pos[1] as f32;
            let ez = ent.pos[2] as f32;
            let min = [ex - half_w, ey, ez - half_w];
            let max = [ex + half_w, ey + st.height, ez + half_w];
            if let Some(t) = ray_aabb(origin, dir, min, max, max_dist) {
                if best.is_none_or(|(_, bt)| t < bt) {
                    best = Some((ent.id, t));
                }
            }
        }
        best
    }

    pub fn remove_many(&mut self, ids: &[i32]) {
        for id in ids {
            self.entities.remove(id);
            self.vehicle_passengers.remove(id);
        }
        if !ids.is_empty() && !self.vehicle_passengers.is_empty() {
            for pids in self.vehicle_passengers.values_mut() {
                pids.retain(|pid| !ids.contains(pid));
            }
            self.vehicle_passengers.retain(|_, pids| !pids.is_empty());
        }
    }

    pub fn count(&self) -> usize {
        self.entities.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values()
    }
}

fn ray_aabb(
    origin: [f32; 3],
    dir: [f32; 3],
    min: [f32; 3],
    max: [f32; 3],
    max_dist: f32,
) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = max_dist;
    for i in 0..3 {
        if dir[i].abs() < 1e-6 {
            if origin[i] < min[i] || origin[i] > max[i] {
                return None;
            }
        } else {
            let inv = 1.0 / dir[i];
            let mut t1 = (min[i] - origin[i]) * inv;
            let mut t2 = (max[i] - origin[i]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

/// Distinct Vanilla bounding dimensions and palette per remote entity type ID.
#[derive(Copy, Clone, Debug)]
pub struct EntityVisualStyle {
    pub width: f32,
    pub height: f32,
    #[allow(dead_code)]
    pub body_rgb: [f32; 3],
}

/// Returns `true` for high-speed projectiles & vehicles that use a tighter interpolation window.
#[inline]
fn is_fast_entity_name(name: &str) -> bool {
    let s = name.strip_prefix("minecraft:").unwrap_or(name);
    matches!(
        s,
        "arrow"
            | "spectral_arrow"
            | "trident"
            | "egg"
            | "snowball"
            | "ender_pearl"
            | "eye_of_ender"
            | "experience_bottle"
            | "potion"
            | "splash_potion"
            | "lingering_potion"
            | "firework_rocket"
            | "small_fireball"
            | "fireball"
            | "dragon_fireball"
            | "wither_skull"
            | "shulker_bullet"
            | "llama_spit"
            | "wind_charge"
            | "breeze_wind_charge"
            | "fishing_bobber"
            | "minecart"
    ) || s.ends_with("_minecart")
        || s.ends_with("_boat")
        || s.ends_with("_raft")
}

/// Resolve entity visual bounding dimensions directly from a canonical `minecraft:entity_type`
/// resource name (with or without `minecraft:` prefix).
pub fn entity_visual_style(name: &str) -> EntityVisualStyle {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    match short {
        "armadillo" => EntityVisualStyle {
            width: 0.7,
            height: 0.65,
            body_rgb: [0.68, 0.52, 0.46],
        },
        "bogged" => EntityVisualStyle {
            width: 0.6,
            height: 1.99,
            body_rgb: [0.46, 0.56, 0.42],
        },
        "breeze" => EntityVisualStyle {
            width: 0.6,
            height: 1.77,
            body_rgb: [0.68, 0.72, 0.92],
        },
        "copper_golem" => EntityVisualStyle {
            width: 0.49,
            height: 0.98,
            body_rgb: [0.76, 0.44, 0.30],
        },
        "creaking" => EntityVisualStyle {
            width: 0.9,
            height: 2.7,
            body_rgb: [0.36, 0.34, 0.32],
        },
        "creeper" => EntityVisualStyle {
            width: 0.6,
            height: 1.7,
            body_rgb: [0.24, 0.72, 0.24],
        },
        "ghast" | "happy_ghast" => EntityVisualStyle {
            width: 4.0,
            height: 4.0,
            body_rgb: [0.94, 0.94, 0.96],
        },
        "zombie" => EntityVisualStyle {
            width: 0.6,
            height: 1.95,
            body_rgb: [0.34, 0.56, 0.36],
        },
        "skeleton" => EntityVisualStyle {
            width: 0.6,
            height: 1.99,
            body_rgb: [0.84, 0.84, 0.82],
        },
        "villager" | "wandering_trader" => EntityVisualStyle {
            width: 0.6,
            height: 1.95,
            body_rgb: [0.44, 0.28, 0.18],
        },
        "warden" => EntityVisualStyle {
            width: 0.9,
            height: 2.9,
            body_rgb: [0.06, 0.22, 0.28],
        },
        "witch" => EntityVisualStyle {
            width: 0.6,
            height: 1.95,
            body_rgb: [0.24, 0.12, 0.36],
        },
        "iron_golem" => EntityVisualStyle {
            width: 1.4,
            height: 2.7,
            body_rgb: [0.82, 0.80, 0.78],
        },
        "slime" => EntityVisualStyle {
            width: 0.8,
            height: 0.8,
            body_rgb: [0.46, 0.78, 0.36],
        },
        "chicken" => EntityVisualStyle {
            width: 0.4,
            height: 0.7,
            body_rgb: [0.95, 0.95, 0.93],
        },
        "cow" | "mooshroom" => EntityVisualStyle {
            width: 0.9,
            height: 1.4,
            body_rgb: [0.42, 0.32, 0.24],
        },
        "pig" => EntityVisualStyle {
            width: 0.9,
            height: 0.9,
            body_rgb: [0.94, 0.66, 0.68],
        },
        "rabbit" => EntityVisualStyle {
            width: 0.4,
            height: 0.5,
            body_rgb: [0.68, 0.54, 0.40],
        },
        "sheep" => EntityVisualStyle {
            width: 0.9,
            height: 1.3,
            body_rgb: [0.93, 0.93, 0.90],
        },
        "spider" => EntityVisualStyle {
            width: 1.4,
            height: 0.9,
            body_rgb: [0.22, 0.18, 0.20],
        },
        _ => EntityVisualStyle {
            width: 0.6,
            height: 1.8,
            body_rgb: [0.30, 0.62, 0.86],
        },
    }
}



/// Sample real `(sky_light 0..15, block_light 0..15)` from `World` at an entity's center & eye cell.
/// Forces `block_light = 15` when on fire (`metadata_flags & 0x01`) and folds in player handheld dynamic torch light.
pub fn sample_entity_light(
    world: &rc_world::World,
    pos: [f32; 3],
    eye_offset_y: f32,
    metadata_flags: u8,
    player_pos: [f32; 3],
    hand_light_level: u8,
) -> (u8, u8) {
    let bx = pos[0].floor() as i32;
    let by_center = (pos[1] + eye_offset_y * 0.5).floor() as i32;
    let by_eye = (pos[1] + eye_offset_y).floor() as i32;
    let bz = pos[2].floor() as i32;
    let (s0, b0) = world.get_light(bx, by_center, bz);
    let (s1, b1) = world.get_light(bx, by_eye, bz);
    let sky = s0.max(s1).min(15);
    let mut blk = b0.max(b1).min(15);
    if (metadata_flags & 0x01) != 0 {
        blk = 15;
    }
    if hand_light_level > 0 {
        let dx = pos[0] - player_pos[0];
        let dy = (pos[1] + eye_offset_y * 0.5) - (player_pos[1] + 1.1);
        let dz = pos[2] - player_pos[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let max_r = hand_light_level as f32;
        if dist < max_r {
            let dyn_blk = (max_r - dist).floor().clamp(0.0, 15.0) as u8;
            blk = blk.max(dyn_blk);
        }
    }
    (sky, blk)
}

/// Find the Y height of the nearest solid block top surface directly beneath an entity's feet
/// (within `max_drop` blocks) for Vanilla circular contact shadow decal placement.
pub fn find_entity_ground_y(
    world: &rc_world::World,
    registry: &rc_world::BlockRegistry,
    pos: [f32; 3],
    max_drop: i32,
) -> Option<f32> {
    let bx = pos[0].floor() as i32;
    let bz = pos[2].floor() as i32;
    let start_y = (pos[1] - 0.02).floor() as i32;
    for dy in 0..=max_drop.max(1) {
        let by = start_y - dy;
        let state = world.get_block(bx, by, bz);
        let props = registry.get(state);
        if props.solid && props.shape != rc_world::BlockShape::Empty {
            let top = if props.shape == rc_world::BlockShape::SlabBottom {
                by as f32 + 0.5
            } else {
                by as f32 + 1.0
            };
            if top <= pos[1] + 0.08 {
                return Some(top);
            }
        }
    }
    None
}

/// Vanilla contact shadow disc radius (in blocks) resolved directly from a canonical
/// `minecraft:entity_type` resource name (with or without `minecraft:` prefix).
#[inline]
pub fn entity_shadow_radius(name: &str) -> f32 {
    let s = name.strip_prefix("minecraft:").unwrap_or(name);
    match s {
        "chicken" | "rabbit" | "cat" | "ocelot" | "fox" | "wolf" | "parrot" | "bat" | "bee" => 0.30,
        "end_crystal" => 0.85,
        "experience_orb" | "item" => 0.18,
        "arrow" | "spectral_arrow" | "trident" | "egg" | "snowball" | "ender_pearl"
        | "experience_bottle" | "potion" | "splash_potion" | "lingering_potion"
        | "firework_rocket" | "small_fireball" | "fireball" | "dragon_fireball"
        | "wither_skull" | "shulker_bullet" | "llama_spit" | "wind_charge"
        | "breeze_wind_charge" | "fishing_bobber" => 0.15,
        "armadillo" | "copper_golem" | "silverfish" | "endermite" => 0.35,
        "bogged" | "breeze" | "creeper" | "skeleton" | "wither_skeleton" | "stray" | "villager"
        | "wandering_trader" | "witch" | "zombie" | "husk" | "drowned" | "zombie_villager"
        | "piglin" | "piglin_brute" | "zombified_piglin" | "pillager" | "vindicator" | "evoker"
        | "player" => 0.50,
        "creaking" | "warden" | "iron_golem" | "ravager" => 0.70,
        "ghast" | "happy_ghast" => 1.50,
        "ender_dragon" => 2.50,
        "spider" | "cave_spider" | "cow" | "mooshroom" | "pig" | "sheep" | "horse" | "donkey"
        | "mule" | "camel" | "llama" | "trader_llama" | "polar_bear" | "panda" => 0.65,
        _ if s == "minecart" || s.ends_with("_minecart") => 0.70,
        _ if s.ends_with("_boat") || s.ends_with("_raft") => 0.90,
        _ => 0.48,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_shadow_radius_resolves_by_canonical_name() {
        assert!((entity_shadow_radius("minecraft:warden") - 0.70).abs() < 1e-6);
        assert!((entity_shadow_radius("minecraft:wandering_trader") - 0.50).abs() < 1e-6);
        assert!((entity_shadow_radius("minecraft:ghast") - 1.50).abs() < 1e-6);
        assert!((entity_shadow_radius("minecraft:bamboo_raft") - 0.90).abs() < 1e-6);
        assert!((entity_shadow_radius("minecraft:chest_minecart") - 0.70).abs() < 1e-6);
    }

    #[test]
    fn entity_interpolation_smoothly_reaches_target() {
        let mut store = EntityStore::new();
        store.spawn(7, "minecraft:pig", 0.0, 64.0, 0.0);
        store.move_delta(7, 1.0, 0.0, 0.0);
        store.step_demo(rc_sim::entity_interp::DEFAULT_INTERP_SECS * 0.5); // half of 3-tick (150ms) window
        let e = store.iter().next().unwrap();
        assert!(e.pos[0] > 0.45 && e.pos[0] < 0.55);
        store.step_demo(rc_sim::entity_interp::DEFAULT_INTERP_SECS);
        let e2 = store.iter().next().unwrap();
        assert!((e2.pos[0] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn entity_raycast_hits_remote_player() {
        let mut store = EntityStore::new();
        store.spawn(99, "minecraft:player", 0.0, 64.0, 3.0);
        let hit = store.raycast_entity([0.0, 65.0, 0.0], [0.0, 0.0, 1.0], 5.0, None);
        assert!(hit.is_some());
        assert_eq!(hit.unwrap().0, 99);
    }
}

#[cfg(test)]
mod w22_entity_light_tests {
    use super::*;

    #[test]
    fn sample_entity_light_dark_cave_on_fire_and_hand_torch() {
        let mut world = rc_world::World::new();
        let sp = rc_world::SectionPos::new(0, 1, 0);
        world.apply_sky_light_section(sp, &[0u8; 2048]);
        world.apply_block_light_section(sp, &[0u8; 2048]);
        // Dark cave entity with no torch nearby
        assert_eq!(
            sample_entity_light(&world, [4.5, 30.0, 4.5], 1.6, 0, [50.0, 30.0, 50.0], 0),
            (0, 0)
        );
        // On-fire entity forces block_light = 15
        assert_eq!(
            sample_entity_light(&world, [4.5, 30.0, 4.5], 1.6, 0x01, [50.0, 30.0, 50.0], 0),
            (0, 15)
        );
        // Player holding torch (level 14) 2 blocks away illuminates the cave entity
        let (sky, blk) =
            sample_entity_light(&world, [4.5, 30.0, 4.5], 1.6, 0, [6.5, 30.0, 4.5], 14);
        assert_eq!(sky, 0);
        assert!(blk >= 11, "expected handheld torch light >= 11, got {blk}");
    }
}

#[cfg(test)]
mod v12_entity_state_tests {
    use super::EntityStore;

    #[test]
    fn remote_entity_tracks_death_baby_creeper_swell_head_and_passengers() {
        let mut store = EntityStore::new();
        store.spawn(1, "minecraft:creeper", 0.0, 64.0, 0.0);
        store.spawn(2, "minecraft:player", 10.0, 64.0, 10.0);
        store.set_is_baby(1, true);
        store.set_creeper_state(1, 1);
        store.trigger_death(1);
        store.set_head_rotation(1, 45.0, -20.0);
        store.set_passengers(1, &[2]);

        for _ in 0..10 {
            store.step_demo(0.05);
        }

        let e1 = store.get(1).expect("vehicle/creeper exists");
        assert!(e1.is_baby);
        assert!(e1.death_progress() > 0.4 && e1.death_progress() <= 1.0);
        assert!(e1.creeper_swell > 0.25);
        assert!(e1.head_yaw.abs() > 0.2, "head_yaw should interpolate toward 45 deg");
        assert!(e1.head_pitch < -0.1, "head_pitch should interpolate toward -20 deg");

        let e2 = store.get(2).expect("passenger exists");
        assert!((e2.pos[0] - e1.pos[0]).abs() < 1e-4);
        assert!((e2.pos[1] - (e1.pos[1] + 0.62)).abs() < 1e-4);
    }
}

#[cfg(test)]
mod p1_f6_entity_tests {
    use super::*;

    #[test]
    fn move_delta_preserves_pitch_and_head_yaw_and_remove_many_cleans_passengers() {
        let mut store = EntityStore::new();
        store.spawn(1, "minecraft:pig", 0.0, 64.0, 0.0);
        store.spawn(2, "minecraft:oak_boat", 0.0, 64.0, 0.0);
        if let Some(e) = store.entities.get_mut(&1) {
            e.track.push_server_update([0.0, 64.0, 0.0], 0.0, 30.0, Some(90.0));
        }
        store.move_delta(1, 1.0, 0.0, 0.0);
        let e = store.get(1).unwrap();
        assert!((e.track.target_pitch - 30.0).abs() < 1e-4);
        assert!((e.track.target_head_yaw - 90.0).abs() < 1e-4);

        store.set_passengers(2, &[1]);
        store.remove_many(&[1]);
        assert!(store.vehicle_passengers.is_empty());
    }
}
