//! Vehicle riding & piloting 20Hz physics tick (boats/rafts + horse/mount jump charge).
//!
//! Separated from `simulation.rs` so new mount types or boat physics changes remain isolated
//! from core player movement.

use crate::*;

impl App {
    pub(super) fn step_vehicle_riding_tick(&mut self, vid: i32, input: &MoveInput) {
        if let Some(ent) = self.entities.get(vid).cloned() {
            let is_boat_entity = self
                .registry_store
                .resolve_entity_type_name(ent.entity_type)
                .is_some_and(|name| {
                    let short = name.strip_prefix("minecraft:").unwrap_or(name);
                    short == "boat"
                        || short == "chest_boat"
                        || short.ends_with("_boat")
                        || short.ends_with("_chest_boat")
                        || short.ends_with("_raft")
                        || short.ends_with("_chest_raft")
                });
            let is_boat_or_raft = is_boat_entity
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
                    let slip =
                        rc_sim::vanilla_physics::block_slipperiness(under_props.name.as_ref());
                    if slip > 0.9 { slip } else { 0.45 }
                };
                self.riding_vehicle_vel.x *= drag;
                self.riding_vehicle_vel.z *= drag;

                // Separate-axis shore collision sweep (boat half-width ~0.68) prevents clipping into banks.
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
                self.entities
                    .set_local_vehicle_pos(vid, [nx, ny, nz], self.riding_vehicle_yaw);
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
    }
}
