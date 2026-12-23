//! Smooth 60+ FPS client-side entity table synced from the vanilla backend
//! (plus animated local demo NPCs for offline preview).
//!
//! Vanilla servers tick entities at 20 Hz (50 ms). Rather than snapping `pos`
//! directly on each packet, `EntityStore` interpolates `(prev_pos -> target_pos)`
//! across a 50–100 ms smoothing window, tracks hurt flash & arm swing timers,
//! and provides ray-AABB hit testing for C2S `Interact` (attack/interact).

use std::collections::HashMap;
use rc_sim::entity_interp::{EntityAnimPose, EntityAnimState, EntityPoseFlags, RemoteEntityTrack};

#[derive(Clone, Debug)]
pub struct Entity {
    pub id: i32,
    pub entity_type: i32,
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
    pub walk_phase: f32,
    /// Remaining arm-swing animation timer (`0.0..=1.0`).
    pub swing_timer: f32,
    /// Remaining red hurt-flash timer (seconds).
    pub hurt_flash: f32,
    pub demo_orbit: Option<DemoOrbit>,
    pub metadata_flags: u8,
    pub equipment: [i32; 6],
    /// 3-tick Vanilla smooth interpolation track for remote 20Hz server updates.
    pub track: RemoteEntityTrack,
    /// Framerate-independent articulated limb & posture state machine.
    pub anim_state: EntityAnimState,
    /// Latest computed skeletal animation pose.
    pub anim_pose: EntityAnimPose,
}

#[derive(Clone, Debug)]
pub struct DemoOrbit {
    pub center: [f64; 3],
    pub radius: f64,
    pub speed: f32,
    pub angle: f32,
}

#[derive(Default, Debug)]
pub struct EntityStore {
    entities: HashMap<i32, Entity>,
}

impl EntityStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entities.clear();
    }

    pub fn spawn(&mut self, id: i32, entity_type: i32, x: f64, y: f64, z: f64) {
        self.entities.insert(
            id,
            Entity {
                id,
                entity_type,
                pos: [x, y, z],
                prev_pos: [x, y, z],
                target_pos: [x, y, z],
                interp_t: 1.0,
                vel: [0.0; 3],
                yaw: 0.0,
                target_yaw: 0.0,
                walk_phase: 0.0,
                swing_timer: 0.0,
                hurt_flash: 0.0,
                demo_orbit: None,
                metadata_flags: 0,
                equipment: [0; 6],
                track: RemoteEntityTrack::new([x, y, z], 0.0, 0.0, 0.0),
                anim_state: EntityAnimState::default(),
                anim_pose: EntityAnimPose::default(),
            },
        );
    }

    /// Spawn a friendly wandering voxel NPC in the local offline preview world.
    #[allow(dead_code)]
    pub fn spawn_demo_npc(
        &mut self,
        id: i32,
        entity_type: i32,
        center: [f64; 3],
        radius: f64,
        speed: f32,
        phase: f32,
    ) {
        let p = [center[0] + radius, center[1], center[2]];
        self.entities.insert(
            id,
            Entity {
                id,
                entity_type,
                pos: p,
                prev_pos: p,
                target_pos: p,
                interp_t: 1.0,
                vel: [0.0; 3],
                yaw: 0.0,
                target_yaw: 0.0,
                walk_phase: phase,
                swing_timer: 0.0,
                hurt_flash: 0.0,
                metadata_flags: 0,
                equipment: [0; 6],
                demo_orbit: Some(DemoOrbit {
                    center,
                    radius,
                    speed,
                    angle: phase,
                }),
                track: RemoteEntityTrack::new(p, 0.0, 0.0, 0.0),
                anim_state: EntityAnimState::default(),
                anim_pose: EntityAnimPose::default(),
            },
        );
    }

    pub fn move_to(&mut self, id: i32, x: f64, y: f64, z: f64) {
        if let Some(ent) = self.entities.get_mut(&id) {
            let dx = x - ent.target_pos[0];
            let dz = z - ent.target_pos[2];
            let horiz = (dx * dx + dz * dz).sqrt();
            if horiz > 0.002 {
                ent.target_yaw = (dx as f32).atan2(dz as f32);
            }
            ent.prev_pos = ent.pos;
            ent.target_pos = [x, y, z];
            ent.interp_t = 0.0;
            let yaw_deg = ent.target_yaw.to_degrees();
            ent.track.push_server_update([x, y, z], yaw_deg, 0.0, Some(yaw_deg));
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
            }
            let yaw_deg = ent.target_yaw.to_degrees();
            ent.track.push_server_update(ent.target_pos, yaw_deg, 0.0, Some(yaw_deg));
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

    /// Advance 60+ FPS interpolation, demo orbits, and animation timers.
    pub fn step_demo(&mut self, dt: f32) {
        for ent in self.entities.values_mut() {
            let prev = ent.pos;
            if let Some(orb) = ent.demo_orbit.as_mut() {
                orb.angle += orb.speed * dt;
                let nx = orb.center[0] + orb.radius * (orb.angle as f64).cos();
                let nz = orb.center[2] + orb.radius * (orb.angle as f64).sin();
                let dx = nx - ent.pos[0];
                let dz = nz - ent.pos[2];
                ent.yaw = (dx as f32).atan2(dz as f32);
                ent.target_yaw = ent.yaw;
                ent.pos[0] = nx;
                ent.pos[2] = nz;
                ent.target_pos = ent.pos;
            } else {
                let tr = ent.track.advance(dt);
                ent.pos = tr.pos;
                ent.yaw = tr.yaw.to_radians();
            }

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
            let st = entity_visual_style(ent.entity_type);
            let half_w = (st.width * 0.5).max(0.3);
            let ex = ent.pos[0] as f32;
            let ey = ent.pos[1] as f32;
            let ez = ent.pos[2] as f32;
            let min = [ex - half_w, ey, ez - half_w];
            let max = [ex + half_w, ey + st.height, ez + half_w];
            if let Some(t) = ray_aabb(origin, dir, min, max, max_dist) {
                if best.map_or(true, |(_, bt)| t < bt) {
                    best = Some((ent.id, t));
                }
            }
        }
        best
    }

    pub fn remove_many(&mut self, ids: &[i32]) {
        for id in ids {
            self.entities.remove(id);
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

pub fn entity_visual_style(kind: i32) -> EntityVisualStyle {
    match kind {
        // Creeper (local 15 / Java 26.4.1 = 32)
        15 | 19 | 32 => EntityVisualStyle { width: 0.6, height: 1.7, body_rgb: [0.24, 0.72, 0.24] },
        // Zombie (local 13 / Java 26.4.1 = 156)
        13 | 118 | 156 => EntityVisualStyle { width: 0.6, height: 1.95, body_rgb: [0.34, 0.56, 0.36] },
        // Skeleton (local 14 / Java 26.4.1 = 120)
        14 | 97 | 120 => EntityVisualStyle { width: 0.6, height: 1.99, body_rgb: [0.84, 0.84, 0.82] },
        // Villager (145) / Witch (150)
        145 => EntityVisualStyle { width: 0.6, height: 1.95, body_rgb: [0.44, 0.28, 0.18] },
        150 => EntityVisualStyle { width: 0.6, height: 1.95, body_rgb: [0.24, 0.12, 0.36] },
        // Iron Golem (73)
        73 => EntityVisualStyle { width: 1.4, height: 2.7, body_rgb: [0.82, 0.80, 0.78] },
        // Sulfur Cube (135) & Slime (122)
        135 => EntityVisualStyle { width: 0.8, height: 0.8, body_rgb: [0.94, 0.84, 0.24] },
        122 => EntityVisualStyle { width: 0.8, height: 0.8, body_rgb: [0.46, 0.78, 0.36] },
        // Chicken (16 / 26), Cow (11 / 30), Pig (10 / 103), Sheep (12 / 116), Spider (17 / 129)
        16 | 26 => EntityVisualStyle { width: 0.4, height: 0.7, body_rgb: [0.95, 0.95, 0.93] },
        11 | 18 | 30 => EntityVisualStyle { width: 0.9, height: 1.4, body_rgb: [0.42, 0.32, 0.24] },
        10 | 77 | 103 => EntityVisualStyle { width: 0.9, height: 0.9, body_rgb: [0.94, 0.66, 0.68] },
        12 | 91 | 116 => EntityVisualStyle { width: 0.9, height: 1.3, body_rgb: [0.93, 0.93, 0.90] },
        17 | 129 => EntityVisualStyle { width: 1.4, height: 0.9, body_rgb: [0.22, 0.18, 0.20] },
        // Player (161) / Humanoid default
        _ => EntityVisualStyle { width: 0.6, height: 1.8, body_rgb: [0.30, 0.62, 0.86] },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_interpolation_smoothly_reaches_target() {
        let mut store = EntityStore::new();
        store.spawn(7, 1, 0.0, 64.0, 0.0);
        store.move_delta(7, 1.0, 0.0, 0.0);
        store.step_demo(0.0375); // half of 75ms window
        let e = store.iter().next().unwrap();
        assert!(e.pos[0] > 0.45 && e.pos[0] < 0.55);
        store.step_demo(0.05);
        let e2 = store.iter().next().unwrap();
        assert!((e2.pos[0] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn entity_raycast_hits_remote_player() {
        let mut store = EntityStore::new();
        store.spawn(99, 161, 0.0, 64.0, 3.0);
        let hit = store.raycast_entity([0.0, 65.0, 0.0], [0.0, 0.0, 1.0], 5.0, None);
        assert!(hit.is_some());
        assert_eq!(hit.unwrap().0, 99);
    }
}
