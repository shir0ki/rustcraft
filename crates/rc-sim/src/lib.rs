//! 1:1 Vanilla 20 Hz fixed-timestep player physics kernel + DDA voxel raycasting.
//!
//! Includes:
//! - Exact Vanilla gravity (`0.08`), drag (`0.98 / slipperiness*0.91 / 0.91`), and jump impulse (`0.42`)
//! - N11/N12: Exact `VoxelShape` multi-AABB sweep, 0.6-block step-up, sneak ledge guard, and `MoveFlags`
//! - N13: Climbing (ladders/vines/scaffolding), cobweb, sweet berry bush, honey wall-slide, and powder snow
//! - N14: Fluid flow vector push (water & Overworld/Nether lava), bubble columns, 1-block prone swimming & crawling
//! - N15: Ice/blue-ice slipperiness acceleration formula (`0.21600002 / s^3`) and slime/bed elastic bounce

pub mod entity_interp;
pub mod reconciliation;
pub use entity_interp::{
    EntityAnimPose, EntityAnimState, EntityPoseFlags, InterpolatedTransform, RemoteEntityTrack,
    lerp_angle_deg, shortest_angle_delta, wrap_degrees,
};
pub mod vanilla_mechanics;
pub mod vanilla_physics;

use rc_world::{Aabb, BlockRegistry, SmallBoxes, World, query_block_collision_boxes};

pub const TICK_RATE_HZ: f64 = 20.0;
pub const TICK_DT_SECS: f64 = 1.0 / TICK_RATE_HZ;

/// Vanilla-like player gravity per tick (blocks/tick^2).
const GRAVITY_PER_TICK: f64 = 0.08;
const WATER_GRAVITY_PER_TICK: f64 = 0.02;
const LAVA_GRAVITY_PER_TICK: f64 = 0.02;
const DRAG_VERTICAL: f64 = 0.98;
const DRAG_AIR: f64 = 0.91;
const DRAG_WATER: f64 = 0.80;
const DRAG_WATER_SWIM: f64 = 0.90;
const DRAG_LAVA: f64 = 0.50;
const JUMP_IMPULSE: f64 = 0.42;
const STEP_HEIGHT: f64 = 0.6;

/// Vanilla player bounding box dimensions (width 0.6, height 1.8, eye 1.62 / sneak 1.27 / swim-crawl 0.4).
pub const PLAYER_HALF_WIDTH: f64 = 0.3;
pub const PLAYER_HEIGHT: f64 = 1.8;
pub const PLAYER_EYE_HEIGHT: f64 = 1.62;
pub const PLAYER_SNEAK_EYE_HEIGHT: f64 = 1.27;
pub const PLAYER_SWIM_EYE_HEIGHT: f64 = 0.4;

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

/// N16 (v185): Single Mojang authoritative attribute instance (`Base -> Add(0) -> MultBase(1) -> MultTotal(2)`).
#[derive(Clone, Debug, PartialEq)]
pub struct AttributeInstance {
    pub base: f64,
    pub modifiers: Vec<(f64, u8)>,
}

impl AttributeInstance {
    #[inline]
    pub fn new(base: f64) -> Self {
        Self {
            base,
            modifiers: Vec::new(),
        }
    }

    /// Compute effective value: `Base -> AddValue (0) -> AddMultipliedBase (1) -> AddMultipliedTotal (2)`.
    pub fn compute(&self) -> f64 {
        let mut v = self.base;
        for &(amt, op) in &self.modifiers {
            if op == 0 {
                v += amt;
            }
        }
        let after_add = v;
        let mut mult_base_sum = 0.0;
        for &(amt, op) in &self.modifiers {
            if op == 1 {
                mult_base_sum += amt;
            }
        }
        v += after_add * mult_base_sum;
        for &(amt, op) in &self.modifiers {
            if op == 2 {
                v *= 1.0 + amt;
            }
        }
        if v.is_finite() { v } else { self.base }
    }
}

/// N16 (v185): Authoritative local player physics attributes synced from `UpdateAttributes`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAttributes {
    pub movement_speed: AttributeInstance,
    pub jump_strength: AttributeInstance,
    pub gravity: AttributeInstance,
    pub step_height: AttributeInstance,
    pub sneaking_speed: AttributeInstance,
    pub water_movement_efficiency: AttributeInstance,
}

impl Default for PlayerAttributes {
    fn default() -> Self {
        Self {
            movement_speed: AttributeInstance::new(0.1),
            jump_strength: AttributeInstance::new(JUMP_IMPULSE),
            gravity: AttributeInstance::new(GRAVITY_PER_TICK),
            step_height: AttributeInstance::new(STEP_HEIGHT),
            sneaking_speed: AttributeInstance::new(0.3),
            water_movement_efficiency: AttributeInstance::new(0.0),
        }
    }
}

impl PlayerAttributes {
    #[inline]
    pub fn movement_speed(&self) -> f64 {
        self.movement_speed.compute().clamp(0.0, 4.0)
    }

    #[inline]
    pub fn jump_strength(&self) -> f64 {
        self.jump_strength.compute().clamp(0.0, 4.0)
    }

    #[inline]
    pub fn gravity(&self) -> f64 {
        self.gravity.compute().clamp(-1.0, 1.0)
    }

    #[inline]
    pub fn step_height(&self) -> f64 {
        self.step_height.compute().clamp(0.0, 10.0)
    }

    #[inline]
    pub fn sneaking_speed(&self) -> f64 {
        self.sneaking_speed.compute().clamp(0.0, 1.0)
    }

    #[inline]
    pub fn water_movement_efficiency(&self) -> f64 {
        self.water_movement_efficiency.compute().clamp(0.0, 1.0)
    }

    /// Apply a decoded `UpdateAttributes` entry by canonical `ResourceLocation` name
    /// (preferred over static numeric IDs when `RegistryStore` has synced `minecraft:attribute`).
    pub fn apply_network_attribute_by_name(
        &mut self,
        attribute_name: &str,
        base: f64,
        modifiers: &[(f64, u8)],
    ) -> bool {
        let short = attribute_name
            .strip_prefix("minecraft:")
            .unwrap_or(attribute_name);
        let target = match short {
            "gravity" | "generic.gravity" => &mut self.gravity,
            "jump_strength" | "generic.jump_strength" => &mut self.jump_strength,
            "movement_speed" | "generic.movement_speed" => &mut self.movement_speed,
            "sneaking_speed" | "player.sneaking_speed" => &mut self.sneaking_speed,
            "step_height" | "generic.step_height" => &mut self.step_height,
            "water_movement_efficiency" | "generic.water_movement_efficiency" => {
                &mut self.water_movement_efficiency
            }
            _ => return false,
        };
        target.base = base;
        target.modifiers.clear();
        target.modifiers.extend_from_slice(modifiers);
        true
    }

    /// Apply a decoded `UpdateAttributes` entry by Mojang `minecraft:attribute` registry ID.
    pub fn apply_network_attribute(
        &mut self,
        attribute_id: i32,
        base: f64,
        modifiers: &[(f64, u8)],
    ) {
        let target = match attribute_id {
            14 => &mut self.gravity,                   // minecraft:gravity (26.4.1)
            15 => &mut self.jump_strength,             // minecraft:jump_strength (26.4.1)
            22 => &mut self.movement_speed,            // minecraft:movement_speed (26.4.1)
            26 => &mut self.sneaking_speed,            // minecraft:sneaking_speed (26.4.1)
            27 => &mut self.step_height,               // minecraft:step_height (26.4.1)
            30 => &mut self.water_movement_efficiency, // minecraft:water_movement_efficiency (26.4.1)
            _ => return,
        };
        target.base = base;
        target.modifiers.clear();
        target.modifiers.extend_from_slice(modifiers);
    }
}

/// N16 (v185): Active server-synced potion effects that directly govern player physics.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerPhysicsEffects {
    /// Jump Boost amplifier (`0` = Jump Boost I -> `+0.1`, `1` = II -> `+0.2`, ...).
    pub jump_boost_amp: Option<u8>,
    /// Slow Falling: lowers falling gravity to `0.01` and caps terminal downward speed.
    pub slow_falling: bool,
    /// Levitation amplifier (`(0.05 * (amp + 1) - vel.y) * 0.2` per tick).
    pub levitation_amp: Option<u8>,
    /// P1-F5-05: Slowness amplifier (`0` = Slowness I -> `-15%` movement speed per level).
    pub slowness_amp: Option<u8>,
    /// P1-F5-05: Dolphin's Grace raises underwater horizontal drag to `0.96` (Vanilla).
    pub dolphins_grace: bool,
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
    /// N13 (v182): Wearing leather boots enables walking on top of powder snow when not sneaking.
    pub wearing_leather_boots: bool,
    /// N14 (v183): Nether dimension increases lava flow push (`0.007` vs Overworld `0.00233`).
    pub is_nether: bool,
}

#[derive(Clone, Debug)]
pub struct PlayerState {
    pub prev_pos: Vec3,
    pub pos: Vec3,
    pub vel: Vec3,
    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub in_water: bool,
    pub in_lava: bool,
    pub sneaking: bool,
    /// N14 (v183): Active 1-block prone swimming posture (`0.6 × 0.6` hitbox, eye `0.4`).
    pub swimming: bool,
    /// N14 (v183): Active 1-block crawling posture out of water when headroom < 1.8 (`0.6 × 0.6` hitbox, eye `0.4`).
    pub crawling: bool,
    pub prev_eye_height: f64,
    pub eye_height: f64,
    /// N16 (v185): Server-authoritative player movement attributes.
    pub attributes: PlayerAttributes,
    /// N16 (v185): Active potion physics effects (Jump Boost, Slow Falling, Levitation).
    pub effects: PlayerPhysicsEffects,
}

impl PlayerState {
    pub fn spawn_at(pos: Vec3) -> Self {
        Self {
            prev_pos: pos,
            pos,
            vel: Vec3::default(),
            on_ground: false,
            horizontal_collision: false,
            in_water: false,
            in_lava: false,
            sneaking: false,
            swimming: false,
            crawling: false,
            prev_eye_height: PLAYER_EYE_HEIGHT,
            eye_height: PLAYER_EYE_HEIGHT,
            attributes: PlayerAttributes::default(),
            effects: PlayerPhysicsEffects::default(),
        }
    }

    /// N12 (v181): Encoded `MoveFlags` byte (`bit 0 = on_ground`, `bit 1 = horizontal_collision`).
    #[inline]
    pub fn move_flags(&self) -> u8 {
        reconciliation::encode_move_flags(self.on_ground, self.horizontal_collision)
    }

    /// Returns true if the player is currently in 1-block prone swimming or crawling posture.
    #[inline]
    pub fn is_prone(&self) -> bool {
        self.swimming || self.crawling
    }

    /// Interpolated feet position for smooth rendering between 20 Hz ticks.
    #[inline]
    pub fn render_pos(&self, alpha: f64) -> Vec3 {
        self.prev_pos.lerp(self.pos, alpha.clamp(0.0, 1.0))
    }

    /// Interpolated camera eye position (including smooth crouch & prone swim/crawl transitions).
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
        let max_y = self.pos.y
            + vanilla_physics::posture_hitbox_height(self.sneaking, self.is_prone(), false);
        let min_z = self.pos.z - PLAYER_HALF_WIDTH;
        let max_z = self.pos.z + PLAYER_HALF_WIDTH;

        let fx = bx as f64;
        let fy = by as f64;
        let fz = bz as f64;

        max_x > fx
            && min_x < fx + 1.0
            && max_y > fy
            && min_y < fy + 1.0
            && max_z > fz
            && min_z < fz + 1.0
    }

    /// Advance one fixed 50 ms tick matching vanilla gravity, sneaking ledge-clamp,
    /// climbing/special terrain (N13), fluid flow/bubbles/1-block swim-crawl (N14),
    /// and ice slipperiness/slime-bed bounce (N15).
    pub fn tick(&mut self, world: &World, registry: &BlockRegistry, input: MoveInput) {
        self.prev_pos = self.pos;
        self.prev_eye_height = self.eye_height;

        let was_on_ground = self.on_ground;
        let was_prone = self.is_prone();
        let prev_horiz_collision = self.horizontal_collision;
        let probe_h = vanilla_physics::posture_hitbox_height(self.sneaking, was_prone, false);

        self.in_water =
            overlaps_water(world, registry, self.pos.x, self.pos.y, self.pos.z, probe_h);
        self.in_lava = overlaps_lava(world, registry, self.pos.x, self.pos.y, self.pos.z, probe_h);
        self.sneaking = input.sneak;

        let powder_snow_solid = input.wearing_leather_boots && !self.sneaking;

        // N14 (v183) + P1-F5-05: 1-block prone swimming requires upper-body water immersion
        // (or already swimming in water) so shallow ankle-deep water does not shrink hitbox prematurely.
        let submerged_for_swim = self.swimming
            || overlaps_water(world, registry, self.pos.x, self.pos.y + 0.5, self.pos.z, 0.6);
        if self.in_water && submerged_for_swim && input.sprint && input.forward > 0.0 {
            self.swimming = true;
            self.crawling = false;
        } else {
            self.swimming = false;
            let standing_blocked = collides(
                world,
                registry,
                self.pos.x,
                self.pos.y,
                self.pos.z,
                PLAYER_HEIGHT,
                powder_snow_solid,
            );
            let sneak_blocked = collides(
                world,
                registry,
                self.pos.x,
                self.pos.y,
                self.pos.z,
                1.5,
                powder_snow_solid,
            );
            if was_prone && standing_blocked {
                // Stay crawling in a 1x1 tunnel out of water as long as 1.8-block standing headroom is blocked
                self.crawling = true;
            } else if sneak_blocked {
                // Forced crawl whenever even 1.5-block sneaking headroom is obstructed
                self.crawling = true;
            } else {
                self.crawling = false;
            }
        }

        let desired_h =
            vanilla_physics::posture_hitbox_height(self.sneaking, self.is_prone(), false);
        let posture_h = if desired_h > 1.5
            && collides(
                world,
                registry,
                self.pos.x,
                self.pos.y,
                self.pos.z,
                desired_h,
                powder_snow_solid,
            ) {
            if collides(
                world,
                registry,
                self.pos.x,
                self.pos.y,
                self.pos.z,
                1.5,
                powder_snow_solid,
            ) {
                self.crawling = true;
                0.6
            } else {
                1.5
            }
        } else {
            desired_h
        };

        // Smooth Vanilla eye-height interpolation (1.62 standing / 1.27 sneak / 0.40 swim & crawl)
        let target_eye = if self.is_prone() {
            PLAYER_SWIM_EYE_HEIGHT
        } else if self.sneaking {
            PLAYER_SNEAK_EYE_HEIGHT
        } else {
            PLAYER_EYE_HEIGHT
        };
        self.eye_height += (target_eye - self.eye_height) * 0.45;

        let start_aabb = player_aabb(self.pos.x, self.pos.y, self.pos.z, posture_h);

        // N13 (v182): Sample overlapping special terrain inside the player's AABB
        let special = scan_special_blocks(world, registry, start_aabb);
        let under_blk_name = registry
            .get(world.get_block(
                self.pos.x.floor() as i32,
                (self.pos.y - 0.05).floor() as i32,
                self.pos.z.floor() as i32,
            ))
            .name
            .as_ref();
        let on_honey = vanilla_physics::is_honey_block(under_blk_name);
        let on_soul_sand = under_blk_name
            .strip_prefix("minecraft:")
            .unwrap_or(under_blk_name)
            == "soul_sand";
        let ground_slipperiness = vanilla_physics::block_slipperiness(under_blk_name);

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

        // N15 (v184) + N16 (v185): Authoritative `movement_speed` scaled by `0.21600002 / slipperiness^3`,
        // `sneaking_speed`, `water_movement_efficiency`, and sprint (+30%).
        let slowness_mult = self
            .effects
            .slowness_amp
            .map_or(1.0, |amp| (1.0 - 0.15 * (amp as f64 + 1.0)).max(0.05));
        let move_speed = self.attributes.movement_speed() * slowness_mult;
        let sneak_mult = self.attributes.sneaking_speed();
        let water_eff = self.attributes.water_movement_efficiency();
        let step_h = self.attributes.step_height();
        let base_accel = if self.in_water {
            let base_w = 0.02;
            base_w + (move_speed - base_w).max(0.0) * water_eff
        } else if self.in_lava {
            0.02
        } else if self.on_ground {
            move_speed * vanilla_physics::ground_accel_scale(ground_slipperiness)
        } else {
            0.02
        };
        let accel = if self.sneaking && !self.swimming {
            base_accel * sneak_mult
        } else if input.sprint && !self.in_water && !self.in_lava {
            base_accel * 1.3
        } else {
            base_accel
        };
        self.vel.x += wish_x * accel;
        self.vel.z += wish_z * accel;

        // N14 (v183): Flowing water & lava gradient push (`0.014` water / `0.00233` overworld lava / `0.007` nether lava)
        if self.in_water {
            let flow = vanilla_physics::compute_fluid_flow_vec(
                world,
                registry,
                start_aabb,
                false,
                input.is_nether,
            );
            self.vel.x += flow[0];
            self.vel.y += flow[1];
            self.vel.z += flow[2];
        }
        if self.in_lava {
            let flow = vanilla_physics::compute_fluid_flow_vec(
                world,
                registry,
                start_aabb,
                true,
                input.is_nether,
            );
            self.vel.x += flow[0];
            self.vel.y += flow[1];
            self.vel.z += flow[2];
        }

        // N14 (v183): Bubble column vertical jet (Soul Sand +0.7/+1.8, Magma Block -0.03 down to -0.9)
        let bubble_col = if self.in_water {
            vanilla_physics::detect_bubble_column(
                world, registry, self.pos.x, self.pos.y, self.pos.z,
            )
        } else {
            vanilla_physics::BubbleColumnKind::None
        };
        if bubble_col != vanilla_physics::BubbleColumnKind::None {
            let mut v = [self.vel.x, self.vel.y, self.vel.z];
            vanilla_physics::apply_bubble_column_tick(&mut v, bubble_col);
            self.vel = Vec3::new(v[0], v[1], v[2]);
        }

        // N13 (v182): Climbing (ladders/vines/scaffolding), fluids, and ground jump
        if special.in_scaffolding {
            let mut v = [self.vel.x, self.vel.y, self.vel.z];
            vanilla_physics::step_special_vertical(
                &mut v,
                vanilla_physics::SurfaceKind::Scaffolding,
                input.jump,
                self.sneaking,
            );
            self.vel = Vec3::new(v[0], v[1], v[2]);
        } else if special.in_climbable {
            let mut v = [self.vel.x, self.vel.y, self.vel.z];
            // Climb +0.2 on horizontal wall collision or jump; hover 0.0 on Shift when off-ground; clamp >= -0.15
            let climb_up = input.jump || prev_horiz_collision;
            let hover = self.sneaking && !self.on_ground;
            vanilla_physics::step_special_vertical(
                &mut v,
                vanilla_physics::SurfaceKind::LadderOrVine,
                climb_up,
                hover,
            );
            self.vel = Vec3::new(v[0], v[1], v[2]);
        } else if self.in_water {
            if input.jump {
                self.vel.y = (self.vel.y + 0.065).min(0.26);
            } else if input.sneak {
                self.vel.y = (self.vel.y - 0.05).max(-0.22);
            }
        } else if self.in_lava {
            if input.jump {
                self.vel.y = (self.vel.y + 0.04).min(0.18);
            }
        } else if special.in_powder_snow && !input.wearing_leather_boots {
            // Unbooted player inside powder snow can struggle upward with Space
            if input.jump {
                self.vel.y = (self.vel.y + 0.08).min(0.18);
            }
        }
        let mut jumped_this_tick = false;
        if !special.in_scaffolding
            && !special.in_climbable
            && !self.in_water
            && !self.in_lava
            && !(special.in_powder_snow && !input.wearing_leather_boots)
            && input.jump
            && self.on_ground
        {
            let jump_boost = self
                .effects
                .jump_boost_amp
                .map_or(0.0, |amp| 0.1 * (amp as f64 + 1.0));
            let jump_vel = self.attributes.jump_strength() + jump_boost;
            self.vel.y = if on_honey { jump_vel * 0.5 } else { jump_vel };
            if input.sprint && input.forward > 0.1 && !self.sneaking {
                // Vanilla sprint-jump adds +0.2 blocks/tick along facing direction.
                self.vel.x += fwd_x * 0.2;
                self.vel.z += fwd_z * 0.2;
            }
            self.on_ground = false;
            jumped_this_tick = true;
        }

        // N13 (v182): Honey block wall-sliding caps downward speed at -0.05
        if !self.on_ground
            && self.vel.y < -0.05
            && !special.in_climbable
            && !special.in_scaffolding
            && vanilla_physics::is_sliding_on_honey_wall(world, registry, start_aabb)
        {
            self.vel.y = -0.05;
        }

        // N13 (v182): Stuck-in-block damping multipliers before collision sweep.
        // Vanilla `Entity::move` applies `stuckSpeedMultiplier` to this tick's displacement
        // and zeroes residual velocity afterwards (preventing powder snow's `1.5` Y factor
        // from compounding exponentially across ticks).
        let mut req_dx = self.vel.x;
        let mut req_dy = self.vel.y;
        let mut req_dz = self.vel.z;
        let stuck_zero_after_move =
            special.in_cobweb || (special.in_powder_snow && !input.wearing_leather_boots);
        if special.in_cobweb {
            self.vel.x *= 0.25;
            self.vel.y *= 0.05;
            self.vel.z *= 0.25;
            req_dx = self.vel.x;
            req_dy = self.vel.y;
            req_dz = self.vel.z;
        } else if special.in_sweet_berry_bush {
            self.vel.x *= 0.8;
            self.vel.y *= 0.75;
            self.vel.z *= 0.8;
            req_dx = self.vel.x;
            req_dy = self.vel.y;
            req_dz = self.vel.z;
        } else if special.in_powder_snow && !input.wearing_leather_boots {
            req_dx = self.vel.x * 0.9;
            req_dy = self.vel.y * 1.5;
            req_dz = self.vel.z * 0.9;
        }

        // N12 (v181): Mojang `Player::maybeBackOffFromEdge` + `Entity::collide` axis-ordered VoxelShape sweep
        // with 0.6-block auto step-up and exact `on_ground` / `horizontal_collision` flags.

        if self.sneaking && self.on_ground && req_dy <= 0.0 {
            let (safe_dx, safe_dz) = maybe_back_off_from_edge(
                world,
                registry,
                start_aabb,
                req_dx,
                req_dz,
                step_h,
                powder_snow_solid,
            );
            if (safe_dx - req_dx).abs() > 1e-7 {
                self.vel.x = 0.0;
            }
            if (safe_dz - req_dz).abs() > 1e-7 {
                self.vel.z = 0.0;
            }
            req_dx = safe_dx;
            req_dz = safe_dz;
        }

        let (actual_dx, actual_dy, actual_dz) = collide_with_step_up(
            world,
            registry,
            start_aabb,
            req_dx,
            req_dy,
            req_dz,
            self.on_ground,
            step_h,
            powder_snow_solid,
        );

        self.pos.x += actual_dx;
        self.pos.y += actual_dy;
        self.pos.z += actual_dz;

        let hit_x = (actual_dx - req_dx).abs() > 1e-7;
        let hit_y = (actual_dy - req_dy).abs() > 1e-7;
        let hit_z = (actual_dz - req_dz).abs() > 1e-7;
        self.horizontal_collision = hit_x || hit_z;

        if hit_x {
            self.vel.x = 0.0;
        }
        if hit_z {
            self.vel.z = 0.0;
        }
        // Climb up immediately on the tick a horizontal wall collision occurs inside a ladder/vine
        if self.horizontal_collision && special.in_climbable {
            self.vel.y = 0.2;
        }
        if self.horizontal_collision
            && self.in_water
            && input.jump
            && !collides(
                world,
                registry,
                self.pos.x + req_dx,
                self.pos.y + 0.6,
                self.pos.z + req_dz,
                posture_h,
                powder_snow_solid,
            )
        {
            self.vel.y = self.vel.y.max(0.30);
        }

        if hit_y {
            let impact_vy = req_dy;
            let mut bounced = false;
            if impact_vy < 0.0 {
                let landed_name = registry
                    .get(world.get_block(
                        self.pos.x.floor() as i32,
                        (self.pos.y - 0.05).floor() as i32,
                        self.pos.z.floor() as i32,
                    ))
                    .name
                    .as_ref();
                // N15 (v184): Slime Block (-vy) and Bed (-vy * 0.66) landing bounce when falling and not sneaking
                if !was_on_ground {
                    if let Some(bounce_vy) =
                        vanilla_physics::landing_bounce_vy(landed_name, impact_vy, self.sneaking)
                    {
                        self.vel.y = bounce_vy;
                        self.on_ground = false;
                        bounced = true;
                    }
                }
                if !bounced {
                    self.on_ground = true;
                }
            } else {
                self.on_ground = false;
            }
            if !bounced {
                self.vel.y = 0.0;
            }
        } else {
            self.on_ground = false;
        }

        // N13 (v182): Cobweb & powder snow (without leather boots) zero residual momentum after moving
        if stuck_zero_after_move {
            self.vel = Vec3::default();
            return;
        }

        // Apply vanilla gravity & drag order (N16: Levitation, Slow Falling, authoritative gravity & water_movement_efficiency).
        if self.in_water {
            let base_water_drag = if self.effects.dolphins_grace {
                0.96
            } else if self.swimming {
                DRAG_WATER_SWIM
            } else {
                DRAG_WATER
            };
            let water_drag = base_water_drag + (0.546 - base_water_drag) * (water_eff * 0.5);
            if let Some(lev_amp) = self.effects.levitation_amp {
                self.vel.y += (0.05 * (lev_amp as f64 + 1.0) - self.vel.y) * 0.2;
            } else if bubble_col == vanilla_physics::BubbleColumnKind::None {
                let wg = if self.effects.slow_falling && self.vel.y <= 0.0 {
                    0.01
                } else {
                    WATER_GRAVITY_PER_TICK
                };
                self.vel.y = (self.vel.y - wg) * DRAG_WATER;
            }
            self.vel.x *= water_drag;
            self.vel.z *= water_drag;
        } else if self.in_lava {
            if let Some(lev_amp) = self.effects.levitation_amp {
                self.vel.y += (0.05 * (lev_amp as f64 + 1.0) - self.vel.y) * 0.2;
            } else {
                self.vel.y = (self.vel.y - LAVA_GRAVITY_PER_TICK) * DRAG_LAVA;
            }
            self.vel.x *= DRAG_LAVA;
            self.vel.z *= DRAG_LAVA;
        } else {
            if let Some(lev_amp) = self.effects.levitation_amp {
                self.vel.y += (0.05 * (lev_amp as f64 + 1.0) - self.vel.y) * 0.2;
            } else if !special.in_climbable && !special.in_scaffolding {
                let eff_grav = if self.effects.slow_falling && self.vel.y <= 0.0 {
                    0.01
                } else {
                    self.attributes.gravity()
                };
                self.vel.y = (self.vel.y - eff_grav) * DRAG_VERTICAL;
                if self.effects.slow_falling && self.vel.y < -0.078 {
                    self.vel.y = -0.078;
                }
            }
            // N15 (v184): Exact Vanilla `LivingEntity::travel` friction uses pre-move ground state
            // (`was_on_ground`), so the jump tick applies ground friction (0.546) rather than air drag (0.91).
            let horiz_drag = if self.on_ground || jumped_this_tick {
                let ground_name = registry
                    .get(world.get_block(
                        self.pos.x.floor() as i32,
                        (self.pos.y - 0.05).floor() as i32,
                        self.pos.z.floor() as i32,
                    ))
                    .name
                    .as_ref();
                vanilla_physics::ground_horizontal_friction(vanilla_physics::block_slipperiness(
                    ground_name,
                ))
            } else {
                DRAG_AIR
            };
            let slow_mult = if self.on_ground && (on_soul_sand || on_honey) {
                0.40
            } else {
                1.0
            };
            self.vel.x *= horiz_drag * slow_mult;
            self.vel.z *= horiz_drag * slow_mult;
        }
    }

    /// N17 (v186): Advance 1 fixed tick of Vanilla Elytra gliding (`step_elytra_tick` + `0.6`-tall AABB sweep).
    pub fn step_elytra(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        look_dir: [f64; 3],
        firework_boost: bool,
    ) {
        self.prev_pos = self.pos;
        self.prev_eye_height = self.eye_height;
        self.eye_height += (PLAYER_SWIM_EYE_HEIGHT - self.eye_height) * 0.45;
        self.in_water = overlaps_water(world, registry, self.pos.x, self.pos.y, self.pos.z, 0.6);
        self.in_lava = overlaps_lava(world, registry, self.pos.x, self.pos.y, self.pos.z, 0.6);

        let mut v = [self.vel.x, self.vel.y, self.vel.z];
        vanilla_physics::step_elytra_tick(&mut v, look_dir, firework_boost);
        self.vel = Vec3::new(v[0], v[1], v[2]);

        let aabb = player_aabb(self.pos.x, self.pos.y, self.pos.z, 0.6);
        let (dx, dy, dz) = collide_boxes_axis_ordered(
            world, registry, aabb, self.vel.x, self.vel.y, self.vel.z, false,
        );
        self.pos.x += dx;
        self.pos.y += dy;
        self.pos.z += dz;

        let hit_x = (dx - self.vel.x).abs() > 1e-7;
        let hit_y = (dy - self.vel.y).abs() > 1e-7;
        let hit_z = (dz - self.vel.z).abs() > 1e-7;
        self.horizontal_collision = hit_x || hit_z;
        if hit_x {
            self.vel.x = 0.0;
        }
        if hit_z {
            self.vel.z = 0.0;
        }
        if hit_y {
            self.on_ground = self.vel.y < 0.0;
            self.vel.y = 0.0;
        } else {
            self.on_ground = false;
        }
    }
}

#[derive(Copy, Clone, Debug, Default)]
struct SpecialBlockOverlap {
    in_climbable: bool,
    in_scaffolding: bool,
    in_cobweb: bool,
    in_sweet_berry_bush: bool,
    in_powder_snow: bool,
}

fn scan_special_blocks(world: &World, registry: &BlockRegistry, aabb: Aabb) -> SpecialBlockOverlap {
    let mut out = SpecialBlockOverlap::default();
    let min_x = (aabb.min[0] + 0.001).floor() as i32;
    let max_x = (aabb.max[0] - 0.001).floor() as i32;
    let min_y = (aabb.min[1] + 0.001).floor() as i32;
    let max_y = (aabb.max[1] - 0.001).floor() as i32;
    let min_z = (aabb.min[2] + 0.001).floor() as i32;
    let max_z = (aabb.max[2] - 0.001).floor() as i32;

    for by in min_y..=max_y {
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                let name = registry.get(world.get_block(bx, by, bz)).name.as_ref();
                if vanilla_physics::is_scaffolding_block(name) {
                    out.in_scaffolding = true;
                } else if vanilla_physics::is_climbable_block(name) {
                    out.in_climbable = true;
                } else if vanilla_physics::is_cobweb_block(name) {
                    out.in_cobweb = true;
                } else if vanilla_physics::is_sweet_berry_bush_block(name) {
                    out.in_sweet_berry_bush = true;
                } else if vanilla_physics::is_powder_snow_block(name) {
                    out.in_powder_snow = true;
                }
            }
        }
    }
    out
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

    let step_x = if dx > 0.0 {
        1
    } else if dx < 0.0 {
        -1
    } else {
        0
    };
    let step_y = if dy > 0.0 {
        1
    } else if dy < 0.0 {
        -1
    } else {
        0
    };
    let step_z = if dz > 0.0 {
        1
    } else if dz < 0.0 {
        -1
    } else {
        0
    };

    let t_delta_x = if dx != 0.0 {
        (1.0 / dx).abs()
    } else {
        f64::INFINITY
    };
    let t_delta_y = if dy != 0.0 {
        (1.0 / dy).abs()
    } else {
        f64::INFINITY
    };
    let t_delta_z = if dz != 0.0 {
        (1.0 / dz).abs()
    } else {
        f64::INFINITY
    };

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
        let blk = world.get_block(x, y, z);
        let is_selectable = if blk == rc_world::BlockStateId::AIR {
            false
        } else {
            let props = registry.get(blk);
            if props.solid {
                true
            } else if props.is_water || props.fluid_level.is_some() {
                false
            } else {
                !matches!(
                    props.name.as_ref(),
                    "air" | "cave_air" | "void_air" | "water" | "lava" | "bubble_column"
                )
            }
        };
        if is_selectable {
            let props = registry.get(blk);
            if props.shape == rc_world::BlockShape::FullCube {
                return Some(RaycastHit {
                    block: [x, y, z],
                    place_pos: [x + normal[0], y + normal[1], z + normal[2]],
                    normal,
                });
            }
            // Sub-block VoxelShape ray-AABB intersection for slabs, stairs, fences, chests, flora, torches
            let mut boxes = rc_world::SmallBoxes::new();
            rc_world::query_block_collision_boxes(world, registry, x, y, z, &mut boxes);
            if boxes.is_empty() {
                let fallback_box = match props.shape {
                    rc_world::BlockShape::Torch => rc_world::Aabb::from_block_local(
                        x,
                        y,
                        z,
                        [0.375, 0.0, 0.375],
                        [0.625, 0.625, 0.625],
                    ),
                    rc_world::BlockShape::RedstoneWire => {
                        rc_world::Aabb::from_block_local(x, y, z, [0.0, 0.0, 0.0], [1.0, 0.0625, 1.0])
                    }
                    _ => rc_world::Aabb::from_block_local(
                        x,
                        y,
                        z,
                        [0.125, 0.0, 0.125],
                        [0.875, 0.8125, 0.875],
                    ),
                };
                boxes.push(fallback_box);
            }
            let mut best_t = f64::INFINITY;
            let mut best_normal = normal;
            for b in boxes.as_slice() {
                let min_x = b.min[0];
                let max_x = b.max[0];
                let min_y = b.min[1];
                let max_y = b.max[1];
                let min_z = b.min[2];
                let max_z = b.max[2];
                let (tx0, tx1, nx) = if dx.abs() < 1e-12 {
                    if origin.x < min_x || origin.x > max_x {
                        continue;
                    }
                    (f64::NEG_INFINITY, f64::INFINITY, 0)
                } else {
                    let t1 = (min_x - origin.x) / dx;
                    let t2 = (max_x - origin.x) / dx;
                    if t1 <= t2 { (t1, t2, -1) } else { (t2, t1, 1) }
                };
                let (ty0, ty1, ny) = if dy.abs() < 1e-12 {
                    if origin.y < min_y || origin.y > max_y {
                        continue;
                    }
                    (f64::NEG_INFINITY, f64::INFINITY, 0)
                } else {
                    let t1 = (min_y - origin.y) / dy;
                    let t2 = (max_y - origin.y) / dy;
                    if t1 <= t2 { (t1, t2, -1) } else { (t2, t1, 1) }
                };
                let (tz0, tz1, nz) = if dz.abs() < 1e-12 {
                    if origin.z < min_z || origin.z > max_z {
                        continue;
                    }
                    (f64::NEG_INFINITY, f64::INFINITY, 0)
                } else {
                    let t1 = (min_z - origin.z) / dz;
                    let t2 = (max_z - origin.z) / dz;
                    if t1 <= t2 { (t1, t2, -1) } else { (t2, t1, 1) }
                };
                let t_enter = tx0.max(ty0).max(tz0);
                let t_exit = tx1.min(ty1).min(tz1);
                if t_exit >= t_enter.max(0.0) && t_enter <= max_distance && t_enter < best_t {
                    best_t = t_enter.max(0.0);
                    best_normal = if tx0 >= ty0 && tx0 >= tz0 && nx != 0 {
                        [nx, 0, 0]
                    } else if ty0 >= tz0 && ny != 0 {
                        [0, ny, 0]
                    } else if nz != 0 {
                        [0, 0, nz]
                    } else {
                        normal
                    };
                }
            }
            if best_t.is_finite() {
                return Some(RaycastHit {
                    block: [x, y, z],
                    place_pos: [x + best_normal[0], y + best_normal[1], z + best_normal[2]],
                    normal: best_normal,
                });
            }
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

#[inline]
fn player_aabb(x: f64, y: f64, z: f64, height: f64) -> Aabb {
    Aabb::new(
        [x - PLAYER_HALF_WIDTH, y, z - PLAYER_HALF_WIDTH],
        [x + PLAYER_HALF_WIDTH, y + height, z + PLAYER_HALF_WIDTH],
    )
}

#[inline]
fn for_each_collision_box<F: FnMut(Aabb)>(
    world: &World,
    registry: &BlockRegistry,
    sweep: Aabb,
    powder_snow_top_y: Option<f64>,
    mut f: F,
) {
    let min_x = (sweep.min[0] - 1e-7).floor() as i32;
    let max_x = (sweep.max[0] + 1e-7).floor() as i32;
    // Include `by - 1` so 1.5-block tall fences, closed fence gates, and stone walls are always covered.
    let min_y = (sweep.min[1] - 1.0).floor() as i32;
    let max_y = (sweep.max[1] + 1e-7).floor() as i32;
    let min_z = (sweep.min[2] - 1e-7).floor() as i32;
    let max_z = (sweep.max[2] + 1e-7).floor() as i32;
    let mut boxes = SmallBoxes::new();
    for by in min_y..=max_y {
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                query_block_collision_boxes(world, registry, bx, by, bz, &mut boxes);
                if boxes.is_empty() {
                    // N13 (v182): Wearing leather boots (and not sneaking) turns powder snow top into a solid surface
                    if let Some(feet_y) = powder_snow_top_y {
                        if feet_y >= by as f64 + 1.0 - 1e-4 {
                            let name = registry.get(world.get_block(bx, by, bz)).name.as_ref();
                            if vanilla_physics::is_powder_snow_block(name) {
                                f(Aabb::new(
                                    [bx as f64, by as f64, bz as f64],
                                    [bx as f64 + 1.0, by as f64 + 1.0, bz as f64 + 1.0],
                                ));
                                continue;
                            }
                        }
                    }
                }
                for &b in boxes.as_slice() {
                    f(b);
                }
            }
        }
    }
}

fn collide_axis_y(
    world: &World,
    registry: &BlockRegistry,
    aabb: Aabb,
    mut dy: f64,
    powder_snow_solid: bool,
) -> f64 {
    if dy.abs() < 1e-9 {
        return 0.0;
    }
    let sweep = Aabb::new(
        [aabb.min[0], aabb.min[1].min(aabb.min[1] + dy), aabb.min[2]],
        [aabb.max[0], aabb.max[1].max(aabb.max[1] + dy), aabb.max[2]],
    );
    let ps_y = if powder_snow_solid {
        Some(aabb.min[1])
    } else {
        None
    };
    for_each_collision_box(world, registry, sweep, ps_y, |b| {
        if aabb.max[0] <= b.min[0] + 1e-7 || aabb.min[0] >= b.max[0] - 1e-7 {
            return;
        }
        if aabb.max[2] <= b.min[2] + 1e-7 || aabb.min[2] >= b.max[2] - 1e-7 {
            return;
        }
        if dy > 0.0 && aabb.max[1] <= b.min[1] + 1e-7 {
            let clip = b.min[1] - aabb.max[1];
            if clip < dy {
                dy = clip.max(0.0);
            }
        } else if dy < 0.0 && aabb.min[1] >= b.max[1] - 1e-7 {
            let clip = b.max[1] - aabb.min[1];
            if clip > dy {
                dy = clip.min(0.0);
            }
        }
    });
    dy
}

fn collide_axis_x(
    world: &World,
    registry: &BlockRegistry,
    aabb: Aabb,
    mut dx: f64,
    powder_snow_solid: bool,
) -> f64 {
    if dx.abs() < 1e-9 {
        return 0.0;
    }
    let sweep = Aabb::new(
        [aabb.min[0].min(aabb.min[0] + dx), aabb.min[1], aabb.min[2]],
        [aabb.max[0].max(aabb.max[0] + dx), aabb.max[1], aabb.max[2]],
    );
    let ps_y = if powder_snow_solid {
        Some(aabb.min[1])
    } else {
        None
    };
    for_each_collision_box(world, registry, sweep, ps_y, |b| {
        if aabb.max[1] <= b.min[1] + 1e-7 || aabb.min[1] >= b.max[1] - 1e-7 {
            return;
        }
        if aabb.max[2] <= b.min[2] + 1e-7 || aabb.min[2] >= b.max[2] - 1e-7 {
            return;
        }
        if dx > 0.0 && aabb.max[0] <= b.min[0] + 1e-7 {
            let clip = b.min[0] - aabb.max[0];
            if clip < dx {
                dx = clip.max(0.0);
            }
        } else if dx < 0.0 && aabb.min[0] >= b.max[0] - 1e-7 {
            let clip = b.max[0] - aabb.min[0];
            if clip > dx {
                dx = clip.min(0.0);
            }
        }
    });
    dx
}

fn collide_axis_z(
    world: &World,
    registry: &BlockRegistry,
    aabb: Aabb,
    mut dz: f64,
    powder_snow_solid: bool,
) -> f64 {
    if dz.abs() < 1e-9 {
        return 0.0;
    }
    let sweep = Aabb::new(
        [aabb.min[0], aabb.min[1], aabb.min[2].min(aabb.min[2] + dz)],
        [aabb.max[0], aabb.max[1], aabb.max[2].max(aabb.max[2] + dz)],
    );
    let ps_y = if powder_snow_solid {
        Some(aabb.min[1])
    } else {
        None
    };
    for_each_collision_box(world, registry, sweep, ps_y, |b| {
        if aabb.max[1] <= b.min[1] + 1e-7 || aabb.min[1] >= b.max[1] - 1e-7 {
            return;
        }
        if aabb.max[0] <= b.min[0] + 1e-7 || aabb.min[0] >= b.max[0] - 1e-7 {
            return;
        }
        if dz > 0.0 && aabb.max[2] <= b.min[2] + 1e-7 {
            let clip = b.min[2] - aabb.max[2];
            if clip < dz {
                dz = clip.max(0.0);
            }
        } else if dz < 0.0 && aabb.min[2] >= b.max[2] - 1e-7 {
            let clip = b.max[2] - aabb.min[2];
            if clip > dz {
                dz = clip.min(0.0);
            }
        }
    });
    dz
}

/// Mojang `Entity::collideBoundingBox`: Y first, then larger horizontal axis (`|dx| >= |dz|` -> X then Z, else Z then X).
fn collide_boxes_axis_ordered(
    world: &World,
    registry: &BlockRegistry,
    aabb: Aabb,
    dx: f64,
    dy: f64,
    dz: f64,
    powder_snow_solid: bool,
) -> (f64, f64, f64) {
    let my = collide_axis_y(world, registry, aabb, dy, powder_snow_solid);
    let aabb = aabb.offset(0.0, my, 0.0);
    if dx.abs() >= dz.abs() {
        let mx = collide_axis_x(world, registry, aabb, dx, powder_snow_solid);
        let aabb = aabb.offset(mx, 0.0, 0.0);
        let mz = collide_axis_z(world, registry, aabb, dz, powder_snow_solid);
        (mx, my, mz)
    } else {
        let mz = collide_axis_z(world, registry, aabb, dz, powder_snow_solid);
        let aabb = aabb.offset(0.0, 0.0, mz);
        let mx = collide_axis_x(world, registry, aabb, dx, powder_snow_solid);
        (mx, my, mz)
    }
}

/// Mojang `Entity::collide`: axis-ordered sweep + 0.6-block automatic step-up choosing the farther horizontal progress.
#[allow(clippy::too_many_arguments)]
fn collide_with_step_up(
    world: &World,
    registry: &BlockRegistry,
    aabb: Aabb,
    dx: f64,
    dy: f64,
    dz: f64,
    was_on_ground: bool,
    step_height: f64,
    powder_snow_solid: bool,
) -> (f64, f64, f64) {
    let (mx, my, mz) =
        collide_boxes_axis_ordered(world, registry, aabb, dx, dy, dz, powder_snow_solid);
    let hit_y = (my - dy).abs() > 1e-7;
    let hit_h = (mx - dx).abs() > 1e-7 || (mz - dz).abs() > 1e-7;
    let grounded = was_on_ground || (hit_y && dy < 0.0);

    if grounded && hit_h && step_height > 0.0 {
        let up = collide_axis_y(world, registry, aabb, step_height, powder_snow_solid);
        if up > 1e-6 {
            let lifted = aabb.offset(0.0, up, 0.0);
            let (sx, _, sz) =
                collide_boxes_axis_ordered(world, registry, lifted, dx, 0.0, dz, powder_snow_solid);
            let down = collide_axis_y(
                world,
                registry,
                lifted.offset(sx, 0.0, sz),
                -up,
                powder_snow_solid,
            );
            let sy = up + down;
            if sx * sx + sz * sz > mx * mx + mz * mz + 1e-9 {
                return (sx, sy, sz);
            }
        }
    }
    (mx, my, mz)
}

#[inline]
fn has_voxel_support(
    world: &World,
    registry: &BlockRegistry,
    aabb: Aabb,
    step_height: f64,
    powder_snow_solid: bool,
) -> bool {
    let probe = collide_axis_y(world, registry, aabb, -step_height, powder_snow_solid);
    probe.abs() < step_height - 1e-6
}

/// Mojang `Player::maybeBackOffFromEdge` backed by real `VoxelShape` sub-AABBs
/// (holds player securely on full blocks, top slabs, stair edges, chests, and anvils).
fn maybe_back_off_from_edge(
    world: &World,
    registry: &BlockRegistry,
    aabb: Aabb,
    mut dx: f64,
    mut dz: f64,
    step_height: f64,
    powder_snow_solid: bool,
) -> (f64, f64) {
    const STEP: f64 = 0.05;
    while dx.abs() > 1e-7
        && !has_voxel_support(
            world,
            registry,
            aabb.offset(dx, 0.0, 0.0),
            step_height,
            powder_snow_solid,
        )
    {
        if dx.abs() <= STEP {
            dx = 0.0;
        } else if dx > 0.0 {
            dx -= STEP;
        } else {
            dx += STEP;
        }
    }
    while dz.abs() > 1e-7
        && !has_voxel_support(
            world,
            registry,
            aabb.offset(0.0, 0.0, dz),
            step_height,
            powder_snow_solid,
        )
    {
        if dz.abs() <= STEP {
            dz = 0.0;
        } else if dz > 0.0 {
            dz -= STEP;
        } else {
            dz += STEP;
        }
    }
    while (dx.abs() > 1e-7 || dz.abs() > 1e-7)
        && !has_voxel_support(
            world,
            registry,
            aabb.offset(dx, 0.0, dz),
            step_height,
            powder_snow_solid,
        )
    {
        if dx.abs() <= STEP {
            dx = 0.0;
        } else if dx > 0.0 {
            dx -= STEP;
        } else {
            dx += STEP;
        }
        if dz.abs() <= STEP {
            dz = 0.0;
        } else if dz > 0.0 {
            dz -= STEP;
        } else {
            dz += STEP;
        }
    }
    (dx, dz)
}

fn overlaps_water(
    world: &World,
    registry: &BlockRegistry,
    x: f64,
    y: f64,
    z: f64,
    height: f64,
) -> bool {
    let min_x = (x - PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let max_x = (x + PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let min_y = (y + 0.05).floor() as i32;
    let max_y = (y + (height * 0.7).max(0.4)).floor() as i32;
    let min_z = (z - PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let max_z = (z + PLAYER_HALF_WIDTH * 0.8).floor() as i32;

    for by in min_y..=max_y {
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                let props = registry.get(world.get_block(bx, by, bz));
                if props.is_water
                    || props.name.strip_prefix("minecraft:").unwrap_or(&props.name)
                        == "bubble_column"
                {
                    return true;
                }
            }
        }
    }
    false
}

fn overlaps_lava(
    world: &World,
    registry: &BlockRegistry,
    x: f64,
    y: f64,
    z: f64,
    height: f64,
) -> bool {
    let min_x = (x - PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let max_x = (x + PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let min_y = (y + 0.05).floor() as i32;
    let max_y = (y + (height * 0.7).max(0.4)).floor() as i32;
    let min_z = (z - PLAYER_HALF_WIDTH * 0.8).floor() as i32;
    let max_z = (z + PLAYER_HALF_WIDTH * 0.8).floor() as i32;

    for by in min_y..=max_y {
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                if vanilla_physics::is_lava_block(
                    registry.get(world.get_block(bx, by, bz)).name.as_ref(),
                ) {
                    return true;
                }
            }
        }
    }
    false
}

fn collides(
    world: &World,
    registry: &BlockRegistry,
    x: f64,
    y: f64,
    z: f64,
    height: f64,
    powder_snow_solid: bool,
) -> bool {
    let aabb = player_aabb(x, y, z, height);
    let ps_y = if powder_snow_solid {
        Some(aabb.min[1])
    } else {
        None
    };
    let mut hit = false;
    for_each_collision_box(world, registry, aabb, ps_y, |b| {
        if !hit && aabb.intersects(&b) {
            hit = true;
        }
    });
    hit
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
        assert!(
            player.eye_height < 1.32,
            "eye height should lower while sneaking"
        );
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
        assert!(
            player.pos.y > 3.5,
            "holding jump in water should swim upward"
        );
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

    #[test]
    fn voxel_shape_passthrough_and_step_up_and_horizontal_collision() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        for z in -2..=2 {
            for x in -2..=6 {
                world.set_block(x, 0, z, rc_world::blocks::STONE);
            }
        }
        // Pass-through tall grass & torch on the floor should never block player
        world.set_block(1, 1, 0, rc_world::blocks::TALL_GRASS);
        world.set_block(2, 1, 0, rc_world::blocks::TORCH);
        // Bottom oak slab at (3, 1, 0): 0.5-block auto step-up without jumping
        world.set_block(3, 1, 0, rc_world::blocks::OAK_SLAB);
        // Solid stone wall at x = 5 blocking +X movement
        world.set_block(5, 1, 0, rc_world::blocks::STONE);
        world.set_block(5, 2, 0, rc_world::blocks::STONE);

        let mut player = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
        player.on_ground = true;
        let walk = MoveInput {
            forward: 1.0,
            yaw: 0.0,
            ..Default::default()
        };
        for _ in 0..40 {
            player.tick(&world, &reg, walk);
        }
        // Stepped up onto the slab (y = 1.5) and stopped at x = 5 - 0.3 = 4.7 with horizontal_collision
        assert!(
            player.pos.x > 3.5 && player.pos.x <= 4.71,
            "pos.x = {}",
            player.pos.x
        );
        assert!(player.on_ground);
        assert!(
            player.horizontal_collision,
            "wall collision must set horizontal_collision"
        );
        assert_eq!(
            player.move_flags(),
            reconciliation::MOVE_FLAG_ON_GROUND | reconciliation::MOVE_FLAG_HORIZONTAL_COLLISION
        );
    }

    #[test]
    fn sneaking_holds_on_chest_and_slab_edges() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        // Isolated chest (14/16 tall, inset 1/16) at (0, 0, 0)
        world.set_block(0, 0, 0, rc_world::blocks::CHEST);

        let mut player = PlayerState::spawn_at(Vec3::new(0.5, 0.875, 0.5));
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
        assert!(
            player.on_ground,
            "sneaking player must remain supported on chest edge"
        );
        assert!(
            (player.pos.y - 0.875).abs() < 1e-4,
            "pos.y = {}",
            player.pos.y
        );
    }

    /// N20 (v189 ★ Phase N2 Milestone): Exact Vanilla flat-jump apex (`1.2522` blocks, err `< 1e-4`) & `12`-tick airtime.
    #[test]
    fn benchmark_flat_jump_apex_and_airtime() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        for z in -2..=2 {
            for x in -2..=2 {
                world.set_block(x, 0, z, rc_world::blocks::STONE);
            }
        }
        let mut player = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
        player.on_ground = true;

        let mut max_y = player.pos.y;
        let mut air_ticks = 0u32;
        for tick in 0..30 {
            let inp = MoveInput {
                jump: tick == 0,
                ..Default::default()
            };
            player.tick(&world, &reg, inp);
            if player.pos.y > max_y {
                max_y = player.pos.y;
            }
            if !player.on_ground {
                air_ticks += 1;
            } else if tick > 0 {
                // Landing tick finishes the jump cycle
                air_ticks += 1;
                break;
            }
        }
        let apex = max_y - 1.0;
        assert!(
            (apex - 1.2522).abs() < 1e-4,
            "expected flat jump apex ~1.2522, got {apex}"
        );
        assert_eq!(
            air_ticks, 12,
            "expected 12 ticks of flat jump airtime, got {air_ticks}"
        );
    }

    /// N20 (v189 ★ Phase N2 Milestone): 1.5-block tall oak fence blocks normal jump-over.
    #[test]
    fn benchmark_fence_blocks_normal_jump() {
        let json = r#"{
            "minecraft:air": { "states": [ { "id": 0, "default": true } ] },
            "minecraft:stone": { "states": [ { "id": 1, "default": true } ] },
            "minecraft:oak_fence": { "states": [ { "id": 2, "default": true, "properties": { "north": "false", "south": "false", "east": "false", "west": "false" } } ] }
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json(json, |_| Some(0)).unwrap();
        let mut world = World::new();
        for z in -2..=2 {
            for x in -2..=4 {
                world.set_block(x, 0, z, rc_world::BlockStateId(1));
            }
        }
        // Full row of fences along x = 2
        for z in -2..=2 {
            world.set_block(2, 1, z, rc_world::BlockStateId(2));
        }
        let mut player = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
        player.on_ground = true;
        let jump_fwd = MoveInput {
            forward: 1.0,
            yaw: 0.0,
            jump: true,
            ..Default::default()
        };
        for _ in 0..25 {
            player.tick(&world, &reg, jump_fwd);
        }
        // Fence post at x=2 spans [2.375, 2.625]; player (half-width 0.3) stops flush at 2.075.
        assert!(
            player.pos.x <= 2.076,
            "normal jump must not clear 1.5-block fence, pos.x = {}",
            player.pos.x
        );
    }

    /// N20 (v189 ★ Phase N2 Milestone): Soul sand slowdown, blue ice glide, ladder Shift-hover, and slime bounce.
    #[test]
    fn benchmark_soul_sand_blue_ice_ladder_hover_slime_bounce() {
        let json = r#"{
            "minecraft:air": { "states": [ { "id": 0, "default": true } ] },
            "minecraft:stone": { "states": [ { "id": 1, "default": true } ] },
            "minecraft:soul_sand": { "states": [ { "id": 2, "default": true } ] },
            "minecraft:blue_ice": { "states": [ { "id": 3, "default": true } ] },
            "minecraft:ladder": { "states": [ { "id": 4, "default": true, "properties": { "facing": "east" } } ] },
            "minecraft:slime_block": { "states": [ { "id": 5, "default": true } ] }
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json(json, |_| Some(0)).unwrap();

        // 1. Soul sand vs Stone speed
        let mut w_stone = World::new();
        let mut w_soul = World::new();
        for z in -1..=1 {
            for x in -1..=10 {
                w_stone.set_block(x, 0, z, rc_world::BlockStateId(1));
                w_soul.set_block(x, 0, z, rc_world::BlockStateId(2));
            }
        }
        let mut p_stone = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
        p_stone.on_ground = true;
        let mut p_soul = PlayerState::spawn_at(Vec3::new(0.5, 0.875, 0.5));
        p_soul.on_ground = true;
        let fwd = MoveInput {
            forward: 1.0,
            yaw: 0.0,
            ..Default::default()
        };
        for _ in 0..20 {
            p_stone.tick(&w_stone, &reg, fwd);
            p_soul.tick(&w_soul, &reg, fwd);
        }
        let dx_stone = p_stone.pos.x - 0.5;
        let dx_soul = p_soul.pos.x - 0.5;
        assert!(
            dx_soul < dx_stone * 0.65,
            "soul sand should strongly slow movement (dx_soul={dx_soul:.4}, dx_stone={dx_stone:.4})"
        );

        // 2. Blue ice preserves momentum when coasting
        let mut w_ice = World::new();
        for z in -1..=1 {
            for x in -1..=20 {
                w_ice.set_block(x, 0, z, rc_world::BlockStateId(3));
            }
        }
        let mut p_ice = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
        p_ice.on_ground = true;
        for _ in 0..15 {
            p_ice.tick(&w_ice, &reg, fwd);
        }
        let coast_start_x = p_ice.pos.x;
        for _ in 0..15 {
            p_ice.tick(&w_ice, &reg, MoveInput::default());
        }
        assert!(
            p_ice.pos.x - coast_start_x > 0.5,
            "blue ice must glide after releasing input, delta = {}",
            p_ice.pos.x - coast_start_x
        );

        // 3. Ladder Shift-hover holds vertical velocity at 0.0
        let mut w_lad = World::new();
        w_lad.set_block(0, 5, 0, rc_world::BlockStateId(4));
        w_lad.set_block(0, 6, 0, rc_world::BlockStateId(4));
        let mut p_lad = PlayerState::spawn_at(Vec3::new(0.5, 5.2, 0.5));
        p_lad.vel.y = -0.3;
        let hover = MoveInput {
            sneak: true,
            ..Default::default()
        };
        for _ in 0..5 {
            p_lad.tick(&w_lad, &reg, hover);
        }
        assert!(
            (p_lad.vel.y).abs() < 1e-9,
            "expected ladder Shift-hover vel.y == 0.0, got {}",
            p_lad.vel.y
        );
        assert!(
            (p_lad.pos.y - 5.2).abs() < 1e-6,
            "ladder Shift-hover should hold altitude"
        );

        // 4. Slime block elastic bounce reverses downward velocity
        let mut w_slime = World::new();
        for z in -1..=1 {
            for x in -1..=1 {
                w_slime.set_block(x, 0, z, rc_world::BlockStateId(5));
            }
        }
        let mut p_slime = PlayerState::spawn_at(Vec3::new(0.5, 5.0, 0.5));
        let mut bounced_up = false;
        for _ in 0..30 {
            p_slime.tick(&w_slime, &reg, MoveInput::default());
            if p_slime.vel.y > 0.3 {
                bounced_up = true;
                break;
            }
        }
        assert!(
            bounced_up,
            "falling onto slime block without sneaking must bounce upward"
        );
    }
}
