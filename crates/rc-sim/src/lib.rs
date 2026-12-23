//! 1:1 Vanilla 20 Hz fixed-timestep player physics kernel + DDA voxel raycasting.
//!
//! Includes:
//! - Exact Vanilla gravity (`0.08`), drag (`0.98 / 0.546 / 0.91`), and jump impulse (`0.42`)
//! - Vanilla Shift-Sneak edge-clamping (prevents walking off block ledges!) & smooth crouch eye-height (`1.62 -> 1.27`)
//! - Vanilla water buoyancy, reduced underwater drag, and Spacebar upward swimming + shoreline pop-out
//! - 0.6-block automatic slab step-up

pub mod entity_interp;
pub mod reconciliation;
pub use entity_interp::{
    EntityAnimPose, EntityAnimState, EntityPoseFlags, InterpolatedTransform, RemoteEntityTrack,
    lerp_angle_deg, shortest_angle_delta, wrap_degrees,
};
pub mod vanilla_mechanics;
pub mod vanilla_physics;

use rc_world::{BlockRegistry, BlockShape, World};

pub const TICK_RATE_HZ: f64 = 20.0;
pub const TICK_DT_SECS: f64 = 1.0 / TICK_RATE_HZ;

/// Vanilla-like player gravity per tick (blocks/tick^2).
const GRAVITY_PER_TICK: f64 = 0.08;
const WATER_GRAVITY_PER_TICK: f64 = 0.02;
const DRAG_VERTICAL: f64 = 0.98;
const DRAG_GROUND: f64 = 0.546;
const DRAG_AIR: f64 = 0.91;
const DRAG_WATER: f64 = 0.80;
const JUMP_IMPULSE: f64 = 0.42;
const STEP_HEIGHT: f64 = 0.6;

/// Vanilla player bounding box dimensions (width 0.6, height 1.8, eye 1.62 / sneak 1.27).
pub const PLAYER_HALF_WIDTH: f64 = 0.3;
pub const PLAYER_HEIGHT: f64 = 1.8;
pub const PLAYER_EYE_HEIGHT: f64 = 1.62;
pub const PLAYER_SNEAK_EYE_HEIGHT: f64 = 1.27;

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn lerp(self, other: Self, alpha: f64) -> Self {
        Self {
            x: self.x + (other.x - self.x) * alpha,
            y: self.y + (other.y - self.y) * alpha,
            z: self.z + (other.z - self.z) * alpha,
        }
    }
}

#[derive(Copy, Clone, Debug, Default)]
pub struct MoveInput {
    /// Local forward/backward axis (-1..=1), rotated by `yaw`.
    pub forward: f64,
    /// Local strafe left/right axis (-1..=1), rotated by `yaw`.
    pub strafe: f64,
    pub yaw: f64,
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
}

#[derive(Clone, Debug)]
pub struct PlayerState {
    pub prev_pos: Vec3,
    pub pos: Vec3,
    pub vel: Vec3,
    pub on_ground: bool,
    pub in_water: bool,
    pub sneaking: bool,
    pub prev_eye_height: f64,
    pub eye_height: f64,
}

impl PlayerState {
    pub fn spawn_at(pos: Vec3) -> Self {
        Self {
            prev_pos: pos,
            pos,
            vel: Vec3::default(),
            on_ground: false,
            in_water: false,
            sneaking: false,
            prev_eye_height: PLAYER_EYE_HEIGHT,
            eye_height: PLAYER_EYE_HEIGHT,
        }
    }

    /// Interpolated feet position for smooth rendering between 20 Hz ticks.
    #[inline]
    pub fn render_pos(&self, alpha: f64) -> Vec3 {
        self.prev_pos.lerp(self.pos, alpha.clamp(0.0, 1.0))
    }

    /// Interpolated camera eye position (including smooth crouch transition).
    #[inline]
    pub fn render_eye_pos(&self, alpha: f64) -> Vec3 {
        let a = alpha.clamp(0.0, 1.0);
        let feet = self.render_pos(a);
        let eye_h = self.prev_eye_height + (self.eye_height - self.prev_eye_height) * a;
        Vec3::new(feet.x, feet.y + eye_h, feet.z)
    }

    /// Returns true if placing a solid block at `(bx, by, bz)` would overlap the player's AABB.
    pub fn overlaps_block(&self, bx: i32, by: i32, bz: i32) -> bool {
        let min_x = self.pos.x - PLAYER_HALF_WIDTH;
        let max_x = self.pos.x + PLAYER_HALF_WIDTH;
        let min_y = self.pos.y;
        let max_y = self.pos.y + vanilla_physics::posture_hitbox_height(self.sneaking, self.in_water, false);
        let min_z = self.pos.z - PLAYER_HALF_WIDTH;
        let max_z = self.pos.z + PLAYER_HALF_WIDTH;

        let fx = bx as f64;
        let fy = by as f64;
        let fz = bz as f64;

        max_x > fx && min_x < fx + 1.0
            && max_y > fy && min_y < fy + 1.0
            && max_z > fz && min_z < fz + 1.0
    }

    /// Advance one fixed 50 ms tick matching vanilla gravity, sneaking ledge-clamp,
    /// water buoyancy/swimming, and slab step-up invariants.
    pub fn tick(&mut self, world: &World, registry: &BlockRegistry, input: MoveInput) {
        self.prev_pos = self.pos;
        self.prev_eye_height = self.eye_height;

        self.in_water = overlaps_water(world, registry, self.pos.x, self.pos.y, self.pos.z);
        self.sneaking = input.sneak;

        // Smooth Vanilla crouch eye-height interpolation
        let target_eye = if self.sneaking {
            PLAYER_SNEAK_EYE_HEIGHT
        } else {
            PLAYER_EYE_HEIGHT
        };
        self.eye_height += (target_eye - self.eye_height) * 0.45;

        // Forward vector in XZ plane matches camera (`cos(yaw), sin(yaw)`).
        let (sin_y, cos_y) = input.yaw.sin_cos();
        let fwd_x = cos_y;
        let fwd_z = sin_y;
        let right_x = -sin_y;
        let right_z = cos_y;

        let mut wish_x = fwd_x * input.forward + right_x * input.strafe;
        let mut wish_z = fwd_z * input.forward + right_z * input.strafe;
        let wish_len = (wish_x * wish_x + wish_z * wish_z).sqrt();
        if wish_len > 1.0 {
            wish_x /= wish_len;
            wish_z /= wish_len;
        }

        let base_accel = if self.in_water {
            0.035
        } else if self.on_ground {
            0.1
        } else {
            0.02
        };
        let accel = if self.sneaking {
            base_accel * 0.30
        } else if input.sprint && !self.in_water {
            base_accel * 1.3
        } else {
            base_accel
        };
        self.vel.x += wish_x * accel;
        self.vel.z += wish_z * accel;

        let feet_blk_name = registry
            .get(world.get_block(self.pos.x.floor() as i32, self.pos.y.floor() as i32, self.pos.z.floor() as i32))
            .name
            .as_ref();
        let on_climbable = feet_blk_name.contains("ladder") || feet_blk_name.contains("vine");
        let under_blk_name = registry
            .get(world.get_block(self.pos.x.floor() as i32, (self.pos.y - 0.05).floor() as i32, self.pos.z.floor() as i32))
            .name
            .as_ref();
        let on_honey = under_blk_name.contains("honey_block");
        let on_soul_sand = under_blk_name.contains("soul_sand");

        if on_climbable {
            // Vanilla ladder / vine climbing: climb up at 0.2 blocks/tick, clamp descent, hold on sneak
            if input.jump || input.forward > 0.1 {
                self.vel.y = 0.20;
            } else if self.sneaking {
                self.vel.y = 0.0;
            } else {
                self.vel.y = self.vel.y.max(-0.15);
            }
        } else if self.in_water {
            if input.jump {
                self.vel.y = (self.vel.y + 0.065).min(0.26);
            } else if input.sneak {
                self.vel.y = (self.vel.y - 0.05).max(-0.22);
            }
        } else if input.jump && self.on_ground {
            self.vel.y = if on_honey { JUMP_IMPULSE * 0.5 } else { JUMP_IMPULSE };
            if input.sprint && !self.sneaking {
                // Vanilla sprint-jump adds +0.2 blocks/tick along facing direction.
                self.vel.x += fwd_x * 0.2;
                self.vel.z += fwd_z * 0.2;
            }
            self.on_ground = false;
        }

        let desired_h = vanilla_physics::posture_hitbox_height(self.sneaking, self.in_water, false);
        let posture_h = if desired_h > 1.5 && collides(world, registry, self.pos.x, self.pos.y, self.pos.z, desired_h) {
            1.5
        } else {
            desired_h
        };

        // Sweep Y axis first against solid blocks.
        let next_y = self.pos.y + self.vel.y;
        if collides(world, registry, self.pos.x, next_y, self.pos.z, posture_h) {
            let impact_vy = self.vel.y;
            let mut bounced = false;
            if impact_vy < 0.0 {
                // Snap feet cleanly onto the top face of the supporting block (handles half-slabs too).
                self.pos.y = supporting_top_y(world, registry, self.pos.x, next_y, self.pos.z);
                let landed_name = registry
                    .get(world.get_block(self.pos.x.floor() as i32, (self.pos.y - 0.05).floor() as i32, self.pos.z.floor() as i32))
                    .name
                    .as_ref();
                if landed_name.contains("slime_block") && !self.sneaking && impact_vy < -0.15 {
                    // Vanilla Slime Block elastic rebound when not sneaking
                    self.vel.y = -impact_vy * 0.85;
                    self.on_ground = false;
                    bounced = true;
                } else {
                    self.on_ground = true;
                }
            }
            if !bounced {
                self.vel.y = 0.0;
            }
        } else {
            self.pos.y = next_y;
            self.on_ground = false;
        }

        // Sweep X axis with Vanilla sneak ledge-protection & 0.6-block auto slab/stair step-up.
        let next_x = self.pos.x + self.vel.x;
        let blocked_x_by_ledge = self.sneaking
            && self.on_ground
            && !has_ground_support(world, registry, next_x, self.pos.y, self.pos.z, posture_h);
        if blocked_x_by_ledge {
            self.vel.x = 0.0;
        } else if collides(world, registry, next_x, self.pos.y, self.pos.z, posture_h) {
            // Try 0.6-block slab/stair step-up when grounded
            if self.on_ground
                && !collides(world, registry, next_x, self.pos.y + STEP_HEIGHT, self.pos.z, posture_h)
            {
                let step_y = supporting_top_y(
                    world,
                    registry,
                    next_x,
                    self.pos.y + STEP_HEIGHT - 0.05,
                    self.pos.z,
                );
                if step_y <= self.pos.y + STEP_HEIGHT + 1e-4 {
                    self.pos.x = next_x;
                    self.pos.y = step_y;
                } else {
                    self.vel.x = 0.0;
                }
            } else {
                // In water near a shoreline ledge, give a gentle pop-up boost
                if self.in_water && input.jump && !collides(world, registry, next_x, self.pos.y + 0.6, self.pos.z, posture_h) {
                    self.vel.y = self.vel.y.max(0.30);
                }
                self.vel.x = 0.0;
            }
        } else {
            self.pos.x = next_x;
        }

        // Sweep Z axis with Vanilla sneak ledge-protection & 0.6-block auto slab/stair step-up.
        let next_z = self.pos.z + self.vel.z;
        let blocked_z_by_ledge = self.sneaking
            && self.on_ground
            && !has_ground_support(world, registry, self.pos.x, self.pos.y, next_z, posture_h);
        if blocked_z_by_ledge {
            self.vel.z = 0.0;
        } else if collides(world, registry, self.pos.x, self.pos.y, next_z, posture_h) {
            if self.on_ground
                && !collides(world, registry, self.pos.x, self.pos.y + STEP_HEIGHT, next_z, posture_h)
            {
                let step_y = supporting_top_y(
                    world,
                    registry,
                    self.pos.x,
                    self.pos.y + STEP_HEIGHT - 0.05,
                    next_z,
                );
                if step_y <= self.pos.y + STEP_HEIGHT + 1e-4 {
                    self.pos.z = next_z;
                    self.pos.y = step_y;
                } else {
                    self.vel.z = 0.0;
                }
            } else {
                if self.in_water && input.jump && !collides(world, registry, self.pos.x, self.pos.y + 0.6, next_z, posture_h) {
                    self.vel.y = self.vel.y.max(0.30);
                }
                self.vel.z = 0.0;
            }
        } else {
            self.pos.z = next_z;
        }

        // Apply vanilla gravity & drag order.
        if self.in_water {
            self.vel.y = (self.vel.y - WATER_GRAVITY_PER_TICK) * DRAG_WATER;
            self.vel.x *= DRAG_WATER;
            self.vel.z *= DRAG_WATER;
        } else {
            if !on_climbable {
                self.vel.y = (self.vel.y - GRAVITY_PER_TICK) * DRAG_VERTICAL;
            }
            let horiz_drag = if self.on_ground {
                let ground_name = registry
                    .get(world.get_block(self.pos.x.floor() as i32, (self.pos.y - 0.05).floor() as i32, self.pos.z.floor() as i32))
                    .name
                    .as_ref();
                if ground_name.contains("blue_ice") {
                    0.989 * DRAG_AIR
                } else if ground_name.contains("ice") {
                    0.98 * DRAG_AIR
                } else {
                    DRAG_GROUND
                }
            } else {
                DRAG_AIR
            };
            let slow_mult = if self.on_ground && (on_soul_sand || on_honey) { 0.40 } else { 1.0 };
            self.vel.x *= horiz_drag * slow_mult;
            self.vel.z *= horiz_drag * slow_mult;
        }
    }
}

/// Hit result from a fast 3D DDA voxel raycast.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RaycastHit {
    pub block: [i32; 3],
    /// Adjacent air voxel where a new block should be placed.
    pub place_pos: [i32; 3],
    pub normal: [i32; 3],
}

/// Amanatides & Woo 3D DDA voxel raycast against solid blocks in `world`.
pub fn raycast_block(
    world: &World,
    registry: &BlockRegistry,
    origin: Vec3,
    dir: Vec3,
    max_distance: f64,
) -> Option<RaycastHit> {
    let len = (dir.x * dir.x + dir.y * dir.y + dir.z * dir.z).sqrt();
    if len < 1e-9 {
        return None;
    }
    let dx = dir.x / len;
    let dy = dir.y / len;
    let dz = dir.z / len;

    let mut x = origin.x.floor() as i32;
    let mut y = origin.y.floor() as i32;
    let mut z = origin.z.floor() as i32;

    let step_x = if dx > 0.0 { 1 } else if dx < 0.0 { -1 } else { 0 };
    let step_y = if dy > 0.0 { 1 } else if dy < 0.0 { -1 } else { 0 };
    let step_z = if dz > 0.0 { 1 } else if dz < 0.0 { -1 } else { 0 };

    let t_delta_x = if dx != 0.0 { (1.0 / dx).abs() } else { f64::INFINITY };
    let t_delta_y = if dy != 0.0 { (1.0 / dy).abs() } else { f64::INFINITY };
    let t_delta_z = if dz != 0.0 { (1.0 / dz).abs() } else { f64::INFINITY };

    let mut t_max_x = if dx > 0.0 {
        (x as f64 + 1.0 - origin.x) / dx
    } else if dx < 0.0 {
        (origin.x - x as f64) / -dx
    } else {
        f64::INFINITY
    };
    let mut t_max_y = if dy > 0.0 {
        (y as f64 + 1.0 - origin.y) / dy
    } else if dy < 0.0 {
        (origin.y - y as f64) / -dy
    } else {
        f64::INFINITY
    };
    let mut t_max_z = if dz > 0.0 {
        (z as f64 + 1.0 - origin.z) / dz
    } else if dz < 0.0 {
        (origin.z - z as f64) / -dz
    } else {
        f64::INFINITY
    };

    let mut normal = [0i32; 3];
    let mut dist = 0.0;

    while dist <= max_distance {
        if registry.is_solid(world.get_block(x, y, z)) {
            return Some(RaycastHit {
                block: [x, y, z],
                place_pos: [x + normal[0], y + normal[1], z + normal[2]],
                normal,
            });
        }

        if t_max_x < t_max_y {
            if t_max_x < t_max_z {
                x += step_x;
                dist = t_max_x;
                t_max_x += t_delta_x;
                normal = [-step_x, 0, 0];
            } else {
                z += step_z;
                dist = t_max_z;
                t_max_z += t_delta_z;
                normal = [0, 0, -step_z];
            }
        } else if t_max_y < t_max_z {
            y += step_y;
            dist = t_max_y;
            t_max_y += t_delta_y;
            normal = [0, -step_y, 0];
        } else {
            z += step_z;
            dist = t_max_z;
            t_max_z += t_delta_z;
            normal = [0, 0, -step_z];
        }
    }

    None
}

fn block_top_y(registry: &BlockRegistry, id: rc_world::BlockStateId, by: i32) -> f64 {
    match registry.get(id).shape {
        BlockShape::SlabBottom | BlockShape::Stair => by as f64 + 0.5,
        BlockShape::Bed => by as f64 + 0.5625,
        _ => by as f64 + 1.0,
    }
}

fn supporting_top_y(world: &World, registry: &BlockRegistry, x: f64, y: f64, z: f64) -> f64 {
    let min_x = (x - PLAYER_HALF_WIDTH).floor() as i32;
    let max_x = (x + PLAYER_HALF_WIDTH).floor() as i32;
    let by = y.floor() as i32;
    let min_z = (z - PLAYER_HALF_WIDTH).floor() as i32;
    let max_z = (z + PLAYER_HALF_WIDTH).floor() as i32;

    let mut top = by as f64 + 1.0;
    let mut found = false;
    for bz in min_z..=max_z {
        for bx in min_x..=max_x {
            let blk = world.get_block(bx, by, bz);
            if registry.is_solid(blk) {
                let candidate = block_top_y(registry, blk, by);
                if !found || candidate > top {
                    top = candidate;
                    found = true;
                }
            }
        }
    }
    top
}

fn has_ground_support(world: &World, registry: &BlockRegistry, x: f64, y: f64, z: f64, height: f64) -> bool {
    collides(world, registry, x, y - 0.15, z, height)
}

fn overlaps_water(world: &World, registry: &BlockRegistry, x: f64, y: f64, z: f64) -> bool {
    let min_x = (x - PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let max_x = (x + PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let min_y = (y + 0.1).floor() as i32;
    let max_y = (y + 1.2).floor() as i32;
    let min_z = (z - PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let max_z = (z + PLAYER_HALF_WIDTH * 0.8).floor() as i32;

    for by in min_y..=max_y {
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                if registry.get(world.get_block(bx, by, bz)).is_water {
                    return true;
                }
            }
        }
    }
    false
}

fn collides(world: &World, registry: &BlockRegistry, x: f64, y: f64, z: f64, height: f64) -> bool {
    let min_x = (x - PLAYER_HALF_WIDTH).floor() as i32;
    let max_x = (x + PLAYER_HALF_WIDTH).floor() as i32;
    let min_y = y.floor() as i32;
    let max_y = (y + height - 1e-4).floor() as i32;
    let min_z = (z - PLAYER_HALF_WIDTH).floor() as i32;
    let max_z = (z + PLAYER_HALF_WIDTH).floor() as i32;

    for by in min_y..=max_y {
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                let blk = world.get_block(bx, by, bz);
                if registry.is_solid(blk) {
                    let bottom = by as f64;
                    let top = block_top_y(registry, blk, by);
                    if y + height > bottom + 1e-5 && y < top - 1e-5 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_lands_and_rests_on_solid_floor() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        for z in -2..=2 {
            for x in -2..=2 {
                world.set_block(x, 0, z, rc_world::blocks::STONE);
            }
        }

        let mut player = PlayerState::spawn_at(Vec3::new(0.5, 4.0, 0.5));
        for _ in 0..40 {
            player.tick(&world, &reg, MoveInput::default());
        }
        assert!(player.on_ground);
        assert!((player.pos.y - 1.0).abs() < 1e-6);
    }

    #[test]
    fn player_moves_along_camera_yaw() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        for z in -10..=10 {
            for x in -10..=10 {
                world.set_block(x, 0, z, rc_world::blocks::STONE);
            }
        }
        let mut player = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
        player.on_ground = true;
        // yaw = 0 faces +X.
        let input = MoveInput {
            forward: 1.0,
            yaw: 0.0,
            ..Default::default()
        };
        for _ in 0..10 {
            player.tick(&world, &reg, input);
        }
        assert!(player.pos.x > 1.0);
        assert!((player.pos.z - 0.5).abs() < 1e-6);
    }

    #[test]
    fn sneaking_prevents_walking_off_ledge_and_lowers_eye_height() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        // Single 1x1 pillar at (0, 0, 0)
        world.set_block(0, 0, 0, rc_world::blocks::STONE);

        let mut player = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
        player.on_ground = true;
        let sneak_fwd = MoveInput {
            forward: 1.0,
            yaw: 0.0,
            sneak: true,
            ..Default::default()
        };
        for _ in 0..30 {
            player.tick(&world, &reg, sneak_fwd);
        }
        // Must remain supported on the block instead of falling off
        assert!(player.on_ground, "sneaking player should stay on ledge");
        assert!((player.pos.y - 1.0).abs() < 1e-4);
        assert!(player.eye_height < 1.32, "eye height should lower while sneaking");
    }

    #[test]
    fn water_buoyancy_allows_swimming_upward() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        for y in 0..=8 {
            for z in -1..=1 {
                for x in -1..=1 {
                    world.set_block(x, y, z, rc_world::blocks::WATER); // bootstrap WATER = 7
                }
            }
        }
        let mut player = PlayerState::spawn_at(Vec3::new(0.5, 3.0, 0.5));
        let swim_up = MoveInput {
            jump: true,
            ..Default::default()
        };
        for _ in 0..15 {
            player.tick(&world, &reg, swim_up);
        }
        assert!(player.in_water);
        assert!(player.pos.y > 3.5, "holding jump in water should swim upward");
    }

    #[test]
    fn raycast_finds_block_and_placement_normal() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        world.set_block(4, 2, 0, rc_world::blocks::STONE);

        let hit = raycast_block(
            &world,
            &reg,
            Vec3::new(0.5, 2.5, 0.5),
            Vec3::new(1.0, 0.0, 0.0),
            6.0,
        )
        .expect("should hit block");
        assert_eq!(hit.block, [4, 2, 0]);
        assert_eq!(hit.place_pos, [3, 2, 0]);
        assert_eq!(hit.normal, [-1, 0, 0]);
    }
}
