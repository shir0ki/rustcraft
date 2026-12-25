//! Extended 1:1 Vanilla player physics helpers for real-server anti-cheat parity:
//! - N13 (v182): Climbing (ladders/vines/scaffolding), cobweb, sweet berry bush, honey wall-slide, powder snow
//! - N14 (v183): Fluid flow gradient vector field (water & Overworld/Nether lava), bubble columns, 1-block prone swimming/crawling
//! - N15 (v184): Ice / Blue Ice slipperiness friction & acceleration scaling (`0.21600002 / s^3`), slime & bed bounce
//! - Elytra glide aerodynamics & firework rocket boost

use rc_world::{Aabb, BlockProps, BlockRegistry, World};

/// Canonical Vanilla surface & medium physics constants.
pub const DEFAULT_SLIPPERINESS: f64 = 0.6;
pub const ICE_SLIPPERINESS: f64 = 0.98;
pub const BLUE_ICE_SLIPPERINESS: f64 = 0.989;
pub const SLIME_SLIPPERINESS: f64 = 0.8;

pub const SOUL_SAND_SPEED_FACTOR: f64 = 0.4;
pub const HONEY_BLOCK_SPEED_FACTOR: f64 = 0.4;
pub const HONEY_BLOCK_JUMP_FACTOR: f64 = 0.5;
pub const HONEY_WALL_SLIDE_MAX_FALL_VY: f64 = -0.05;

pub const COBWEB_HORIZONTAL_MULT: f64 = 0.25;
pub const COBWEB_VERTICAL_MULT: f64 = 0.05;

pub const WATER_FLOW_PUSH_SCALE: f64 = 0.014;
pub const LAVA_FLOW_PUSH_OVERWORLD: f64 = 0.0023333333333333335;
pub const LAVA_FLOW_PUSH_NETHER: f64 = 0.007;

/// Vanilla surface slipperiness & special medium classification.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SurfaceKind {
    Normal,
    Ice,
    BlueIce,
    SlimeBlock,
    SoulSand,
    HoneyBlock,
    Cobweb,
    SweetBerryBush,
    PowderSnow,
    LadderOrVine,
    Scaffolding,
    BubbleUp,
    BubbleDown,
}

impl SurfaceKind {
    /// Vanilla `Block::getFriction()` (`0.6` default, `0.98` ice, `0.989` blue ice, `0.8` slime).
    /// Note: Soul Sand, Honey Block, and Cobweb keep `0.6` friction and slow movement via speedFactor / stuck multiplier.
    pub fn slipperiness(self) -> f64 {
        match self {
            Self::Ice => ICE_SLIPPERINESS,
            Self::BlueIce => BLUE_ICE_SLIPPERINESS,
            Self::SlimeBlock => SLIME_SLIPPERINESS,
            _ => DEFAULT_SLIPPERINESS,
        }
    }

    /// Vanilla `Block::getSpeedFactor()` / horizontal damping multiplier.
    pub fn horizontal_speed_mult(self) -> f64 {
        match self {
            Self::SoulSand => SOUL_SAND_SPEED_FACTOR,
            Self::HoneyBlock => HONEY_BLOCK_SPEED_FACTOR,
            Self::Cobweb => COBWEB_HORIZONTAL_MULT,
            Self::SweetBerryBush => 0.8,
            _ => 1.0,
        }
    }

    /// Vanilla `Block::getJumpFactor()` (`0.5` on honey block, `1.0` otherwise).
    pub fn jump_factor(self) -> f64 {
        match self {
            Self::HoneyBlock => HONEY_BLOCK_JUMP_FACTOR,
            _ => 1.0,
        }
    }
}

/// N14 (v183): Bubble column vertical jet classification.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BubbleColumnKind {
    None,
    /// Soul Sand upward column (`+0.7` underwater, `+1.8` at water surface).
    Upward {
        at_surface: bool,
    },
    /// Magma Block downward column (`-0.03` per tick down to `-0.9`).
    Downward,
}

/// N13 (v182): Returns true for vanilla climbable blocks (ladder, vine, cave/weeping/twisting vines).
#[inline]
pub fn is_climbable_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    matches!(
        short,
        "ladder"
            | "vine"
            | "cave_vines"
            | "cave_vines_plant"
            | "weeping_vines"
            | "weeping_vines_plant"
            | "twisting_vines"
            | "twisting_vines_plant"
    ) || short.contains("ladder")
        || short.contains("vine")
}

/// N13 (v182): Returns true for scaffolding blocks.
#[inline]
pub fn is_scaffolding_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    short == "scaffolding"
}

/// N13 (v182): Returns true for cobweb blocks.
#[inline]
pub fn is_cobweb_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    short == "cobweb"
}

/// N13 (v182): Returns true for sweet berry bush blocks.
#[inline]
pub fn is_sweet_berry_bush_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    short == "sweet_berry_bush"
}

/// N13 (v182): Returns true for powder snow blocks.
#[inline]
pub fn is_powder_snow_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    short == "powder_snow"
}

/// N13 (v182): Returns true for honey blocks.
#[inline]
pub fn is_honey_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    short == "honey_block"
}

/// N14 (v183): Returns true for lava blocks.
#[inline]
pub fn is_lava_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    short == "lava" || short == "flowing_lava"
}

/// Returns true for soul sand blocks.
#[inline]
pub fn is_soul_sand_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    short == "soul_sand"
}

/// Returns true for slime blocks.
#[inline]
pub fn is_slime_block(name: &str) -> bool {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    short == "slime_block"
}

/// N15 (v184): Exact Mojang block slipperiness (`0.6` default, `0.98` ice/packed_ice, `0.989` blue_ice, `0.8` slime_block).
#[inline]
pub fn block_slipperiness(name: &str) -> f64 {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    if short == "blue_ice" {
        BLUE_ICE_SLIPPERINESS
    } else if short == "ice" || short == "packed_ice" || short == "frosted_ice" {
        ICE_SLIPPERINESS
    } else if short == "slime_block" {
        SLIME_SLIPPERINESS
    } else {
        DEFAULT_SLIPPERINESS
    }
}

/// Vanilla `Block::getSpeedFactor()` for ground movement (`0.4` soul sand / honey block, `1.0` default).
#[inline]
pub fn block_speed_factor(name: &str) -> f64 {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    if short == "soul_sand" {
        SOUL_SAND_SPEED_FACTOR
    } else if short == "honey_block" {
        HONEY_BLOCK_SPEED_FACTOR
    } else {
        1.0
    }
}

/// Vanilla `Block::getJumpFactor()` (`0.5` honey block, `1.0` default).
#[inline]
pub fn block_jump_factor(name: &str) -> f64 {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    if short == "honey_block" {
        HONEY_BLOCK_JUMP_FACTOR
    } else {
        1.0
    }
}

/// Vanilla `SlimeBlock::stepOn` horizontal damping when walking slowly (`|vy| < 0.1` and not sneaking):
/// `factor = 0.4 + |vy| * 0.2`.
#[inline]
pub fn slime_walk_damping(vel_y: f64, sneaking: bool) -> f64 {
    let abs_y = vel_y.abs();
    if !sneaking && abs_y < 0.1 {
        0.4 + abs_y * 0.2
    } else {
        1.0
    }
}

/// Vanilla `HoneyBlock::doSlideMovement` downward speed clamp (`-0.05` blocks/tick).
#[inline]
pub fn apply_honey_wall_slide_tick(vel: &mut [f64; 3]) {
    if vel[1] < HONEY_WALL_SLIDE_MAX_FALL_VY {
        vel[1] = HONEY_WALL_SLIDE_MAX_FALL_VY;
    }
}

/// Exact Vanilla per-tick fluid flow push scale (`0.014` water, `0.007` Nether lava, `0.002333...` Overworld lava).
#[inline]
pub const fn fluid_push_scale(is_lava: bool, is_nether: bool) -> f64 {
    if !is_lava {
        WATER_FLOW_PUSH_SCALE
    } else if is_nether {
        LAVA_FLOW_PUSH_NETHER
    } else {
        LAVA_FLOW_PUSH_OVERWORLD
    }
}

/// N15 (v184): Exact Mojang ground horizontal drag `friction = slipperiness * 0.91`.
#[inline]
pub fn ground_horizontal_friction(slipperiness: f64) -> f64 {
    slipperiness * 0.91
}

/// N15 (v184): Exact Mojang ground acceleration scaling `0.21600002 / slipperiness^3`.
#[inline]
pub fn ground_accel_scale(slipperiness: f64) -> f64 {
    0.21600002 / (slipperiness * slipperiness * slipperiness)
}

/// N15 (v184): Exact Mojang landing bounce vertical velocity for Slime Block (`-vy`) and Bed (`-vy * 0.66`).
/// Returns `None` when sneaking, moving upward, or landing on a non-bouncy block.
#[inline]
pub fn landing_bounce_vy(block_name: &str, impact_vy: f64, sneaking: bool) -> Option<f64> {
    if sneaking || impact_vy >= 0.0 {
        return None;
    }
    let short = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
    if short == "slime_block" {
        Some(-impact_vy)
    } else if short.ends_with("_bed") || short == "bed" {
        Some(-impact_vy * 0.66)
    } else {
        None
    }
}

/// Vanilla player horizontal hitbox width (blocks).
pub const PLAYER_WIDTH: f64 = 0.6;
/// Vanilla player horizontal half-width (blocks).
pub const PLAYER_HALF_WIDTH: f64 = PLAYER_WIDTH * 0.5;
/// Vanilla player auto step-up height (blocks).
pub const PLAYER_STEP_HEIGHT: f64 = 0.6;
/// Vanilla `Player::maybeBackOffFromEdge` incremental step size while sneaking (blocks).
pub const SNEAK_EDGE_BACKOFF_STEP: f64 = 0.05;

/// Vanilla player collision box & eye heights per posture (blocks).
pub const STANDING_HEIGHT: f64 = 1.8;
pub const STANDING_EYE_HEIGHT: f64 = 1.62;
pub const SNEAKING_HEIGHT: f64 = 1.5;
pub const SNEAKING_EYE_HEIGHT: f64 = 1.27;
pub const SWIMMING_HEIGHT: f64 = 0.6;
pub const SWIMMING_EYE_HEIGHT: f64 = 0.4;
pub const ELYTRA_HEIGHT: f64 = 0.6;
pub const ELYTRA_EYE_HEIGHT: f64 = 0.4;

/// Canonical Vanilla player posture classification.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PlayerPosture {
    Standing,
    Sneaking,
    SwimmingOrCrawling,
    ElytraFlying,
}

impl PlayerPosture {
    /// Resolve active posture from state flags with Vanilla precedence:
    /// `SwimmingOrCrawling` / `ElytraFlying` > `Sneaking` > `Standing`.
    #[inline]
    pub const fn from_flags(
        sneaking: bool,
        swimming_or_crawling: bool,
        elytra_flying: bool,
    ) -> Self {
        if elytra_flying {
            Self::ElytraFlying
        } else if swimming_or_crawling {
            Self::SwimmingOrCrawling
        } else if sneaking {
            Self::Sneaking
        } else {
            Self::Standing
        }
    }
}

/// Vanilla collision box, eye height, and step height for a player posture.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PostureDimensions {
    pub width: f64,
    pub height: f64,
    pub eye_height: f64,
    pub step_height: f64,
}

/// Return exact Vanilla dimensions for the given posture.
#[inline]
pub const fn posture_dimensions(posture: PlayerPosture) -> PostureDimensions {
    let (height, eye_height) = match posture {
        PlayerPosture::Standing => (STANDING_HEIGHT, STANDING_EYE_HEIGHT),
        PlayerPosture::Sneaking => (SNEAKING_HEIGHT, SNEAKING_EYE_HEIGHT),
        PlayerPosture::SwimmingOrCrawling => (SWIMMING_HEIGHT, SWIMMING_EYE_HEIGHT),
        PlayerPosture::ElytraFlying => (ELYTRA_HEIGHT, ELYTRA_EYE_HEIGHT),
    };
    PostureDimensions {
        width: PLAYER_WIDTH,
        height,
        eye_height,
        step_height: PLAYER_STEP_HEIGHT,
    }
}

/// Build the world-space player collision AABB anchored at `feet_pos = [x, y, z]`.
#[inline]
pub fn posture_hitbox_aabb(feet_pos: [f64; 3], posture: PlayerPosture) -> Aabb {
    let dims = posture_dimensions(posture);
    let half_w = dims.width * 0.5;
    Aabb::new(
        [feet_pos[0] - half_w, feet_pos[1], feet_pos[2] - half_w],
        [
            feet_pos[0] + half_w,
            feet_pos[1] + dims.height,
            feet_pos[2] + half_w,
        ],
    )
}

/// Vanilla player collision hitbox height based on posture (standing 1.8, sneaking 1.5, swimming/crawling/elytra 0.6).
#[inline]
pub fn posture_hitbox_height(
    sneaking: bool,
    swimming_or_crawling: bool,
    elytra_flying: bool,
) -> f64 {
    posture_dimensions(PlayerPosture::from_flags(
        sneaking,
        swimming_or_crawling,
        elytra_flying,
    ))
    .height
}

/// Vanilla player eye height based on posture (standing 1.62, sneaking 1.27, swimming/crawling/elytra 0.4).
#[inline]
pub fn posture_eye_height(sneaking: bool, swimming_or_crawling: bool, elytra_flying: bool) -> f64 {
    posture_dimensions(PlayerPosture::from_flags(
        sneaking,
        swimming_or_crawling,
        elytra_flying,
    ))
    .eye_height
}

/// Exact Vanilla `0.05`-step sneak ledge backoff clamp.
/// Repeatedly shrinks `(dx, dz)` by `SNEAK_EDGE_BACKOFF_STEP` (0.05) until `has_support(dx, dz)` holds.
pub fn sneak_edge_backoff(
    mut dx: f64,
    mut dz: f64,
    mut has_support: impl FnMut(f64, f64) -> bool,
) -> (f64, f64) {
    let step = SNEAK_EDGE_BACKOFF_STEP;
    while dx.abs() > 1e-7 && !has_support(dx, 0.0) {
        dx = if dx.abs() <= step {
            0.0
        } else if dx > 0.0 {
            dx - step
        } else {
            dx + step
        };
    }
    while dz.abs() > 1e-7 && !has_support(0.0, dz) {
        dz = if dz.abs() <= step {
            0.0
        } else if dz > 0.0 {
            dz - step
        } else {
            dz + step
        };
    }
    while (dx.abs() > 1e-7 || dz.abs() > 1e-7) && !has_support(dx, dz) {
        dx = if dx.abs() <= step {
            0.0
        } else if dx > 0.0 {
            dx - step
        } else {
            dx + step
        };
        dz = if dz.abs() <= step {
            0.0
        } else if dz > 0.0 {
            dz - step
        } else {
            dz + step
        };
    }
    (dx, dz)
}

/// N13 (v182): Check if a falling player is horizontally adjacent to a honey block side face (wall-sliding).
pub fn is_sliding_on_honey_wall(world: &World, registry: &BlockRegistry, aabb: Aabb) -> bool {
    let probe = Aabb::new(
        [aabb.min[0] - 0.08, aabb.min[1] + 0.05, aabb.min[2] - 0.08],
        [aabb.max[0] + 0.08, aabb.max[1] - 0.05, aabb.max[2] + 0.08],
    );
    let min_x = probe.min[0].floor() as i32;
    let max_x = probe.max[0].floor() as i32;
    let min_y = probe.min[1].floor() as i32;
    let max_y = probe.max[1].floor() as i32;
    let min_z = probe.min[2].floor() as i32;
    let max_z = probe.max[2].floor() as i32;

    for by in min_y..=max_y {
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                let name = registry.get(world.get_block(bx, by, bz)).name.as_ref();
                if is_honey_block(name) {
                    // Must be beside the honey block (not standing on top of it)
                    let hx0 = bx as f64;
                    let hx1 = hx0 + 1.0;
                    let hz0 = bz as f64;
                    let hz1 = hz0 + 1.0;
                    let beside_x = (aabb.max[0] <= hx0 + 0.08 && aabb.max[0] >= hx0 - 0.08)
                        || (aabb.min[0] >= hx1 - 0.08 && aabb.min[0] <= hx1 + 0.08);
                    let beside_z = (aabb.max[2] <= hz0 + 0.08 && aabb.max[2] >= hz0 - 0.08)
                        || (aabb.min[2] >= hz1 - 0.08 && aabb.min[2] <= hz1 + 0.08);
                    if beside_x || beside_z {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// N14 (v183): Parse fluid surface height in `(0.0, 8.0/9.0]` from Mojang `level=0..15` blockstate property.
#[inline]
fn fluid_height(props: &BlockProps, want_lava: bool) -> Option<f64> {
    let matches = if want_lava {
        is_lava_block(props.name.as_ref())
    } else {
        props.is_water
    };
    if !matches {
        return None;
    }
    let level: u8 = props
        .state_prop("level")
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(0);
    if level >= 8 {
        // Falling fluid column: full 8/9 height
        Some(8.0 / 9.0)
    } else {
        Some((8 - level.min(7)) as f64 / 9.0)
    }
}

/// N14 (v183): Compute per-tick fluid flow push vector `[fx, fy, fz]` from water or lava height gradients.
/// Applies exact Mojang per-tick push scale:
/// - Water: `0.014`
/// - Overworld Lava: `0.0023333333333333335` (`0.00233`)
/// - Nether Lava: `0.007`
pub fn compute_fluid_flow_vec(
    world: &World,
    registry: &BlockRegistry,
    aabb: Aabb,
    is_lava: bool,
    is_nether: bool,
) -> [f64; 3] {
    let min_x = (aabb.min[0] + 0.001).floor() as i32;
    let max_x = (aabb.max[0] - 0.001).floor() as i32;
    let min_y = (aabb.min[1] + 0.001).floor() as i32;
    let max_y = (aabb.max[1] - 0.001).floor() as i32;
    let min_z = (aabb.min[2] + 0.001).floor() as i32;
    let max_z = (aabb.max[2] - 0.001).floor() as i32;

    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    let mut sum_z = 0.0f64;
    let mut count = 0u32;

    for by in min_y..=max_y {
        for bz in min_z..=max_z {
            for bx in min_x..=max_x {
                let center_props = registry.get(world.get_block(bx, by, bz));
                let Some(center_h) = fluid_height(center_props, is_lava) else {
                    continue;
                };
                let mut fx = 0.0f64;
                let mut fz = 0.0f64;
                for &(dx, dz) in &[(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                    let nb_props = registry.get(world.get_block(bx + dx, by, bz + dz));
                    let diff = if let Some(nb_h) = fluid_height(nb_props, is_lava) {
                        center_h - nb_h
                    } else if !nb_props.solid {
                        // Flowing into open air: check drop-off below neighbor
                        let below_nb = registry.get(world.get_block(bx + dx, by - 1, bz + dz));
                        if let Some(below_h) = fluid_height(below_nb, is_lava) {
                            center_h - (below_h - 8.0 / 9.0)
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    };
                    if diff != 0.0 {
                        fx += dx as f64 * diff;
                        fz += dz as f64 * diff;
                    }
                }
                let mut fy = 0.0f64;
                let center_level = center_props
                    .state_prop("level")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(0);
                if center_level >= 8 {
                    // Falling fluid applies downward component
                    fy -= 6.0;
                }
                let len = (fx * fx + fy * fy + fz * fz).sqrt();
                if len > 1e-7 {
                    sum_x += fx / len;
                    sum_y += fy / len;
                    sum_z += fz / len;
                    count += 1;
                }
            }
        }
    }

    if count == 0 {
        return [0.0, 0.0, 0.0];
    }
    let inv = 1.0 / count as f64;
    let vx = sum_x * inv;
    let vy = sum_y * inv;
    let vz = sum_z * inv;
    let scale = fluid_push_scale(is_lava, is_nether);
    [vx * scale, vy * scale, vz * scale]
}

/// N14 (v183): Detect whether the player is inside a Soul Sand upward or Magma Block downward bubble column.
pub fn detect_bubble_column(
    world: &World,
    registry: &BlockRegistry,
    x: f64,
    y: f64,
    z: f64,
) -> BubbleColumnKind {
    let bx = x.floor() as i32;
    let by = y.floor() as i32;
    let bz = z.floor() as i32;

    let feet_props = registry.get(world.get_block(bx, by, bz));
    let feet_short = feet_props
        .name
        .strip_prefix("minecraft:")
        .unwrap_or(&feet_props.name);
    let above_props = registry.get(world.get_block(bx, by + 1, bz));
    let above_short = above_props
        .name
        .strip_prefix("minecraft:")
        .unwrap_or(&above_props.name);
    let at_surface = !above_props.is_water && above_short != "bubble_column";

    // Explicit 26.4.1 `minecraft:bubble_column` blockstate (`drag=false` -> upward, `drag=true` -> downward)
    if feet_short == "bubble_column" {
        let drag = feet_props.state_prop("drag").unwrap_or("false") == "true";
        return if drag {
            BubbleColumnKind::Downward
        } else {
            BubbleColumnKind::Upward { at_surface }
        };
    }

    // Fallback for water column directly above soul_sand or magma_block (bootstrap & local test worlds)
    if feet_props.is_water {
        let mut scan_y = by - 1;
        for _ in 0..32 {
            let p = registry.get(world.get_block(bx, scan_y, bz));
            let s = p.name.strip_prefix("minecraft:").unwrap_or(&p.name);
            if s == "soul_sand" {
                return BubbleColumnKind::Upward { at_surface };
            } else if s == "magma_block" || s.contains("magma") {
                return BubbleColumnKind::Downward;
            } else if !p.is_water && s != "bubble_column" {
                break;
            }
            scan_y -= 1;
        }
    }

    BubbleColumnKind::None
}

/// N14 (v183): Apply 1 tick of bubble column vertical jet acceleration.
#[inline]
pub fn apply_bubble_column_tick(vel: &mut [f64; 3], col: BubbleColumnKind) {
    match col {
        BubbleColumnKind::Upward { at_surface: true } => {
            vel[1] = (vel[1] + 0.1).min(1.8);
        }
        BubbleColumnKind::Upward { at_surface: false } => {
            vel[1] = (vel[1] + 0.06).min(0.7);
        }
        BubbleColumnKind::Downward => {
            vel[1] = (vel[1] - 0.03).max(-0.9);
        }
        BubbleColumnKind::None => {}
    }
}

/// Apply 1 tick (50 ms) of Vanilla Elytra gliding aerodynamics to velocity `[vx, vy, vz]`.
/// `look_dir` must be a unit vector `[lx, ly, lz]` matching the player's camera forward vector.
pub fn step_elytra_tick(vel: &mut [f64; 3], look_dir: [f64; 3], firework_boost: bool) {
    let gravity = 0.08_f64;
    let look_horiz = (look_dir[0] * look_dir[0] + look_dir[2] * look_dir[2]).sqrt();
    let vel_horiz = (vel[0] * vel[0] + vel[2] * vel[2]).sqrt();
    let cos_pitch_sq = (look_horiz * look_horiz).clamp(0.0, 1.0);

    // Pitch-dependent lift & gravity reduction (exact Vanilla LivingEntity.travel formula)
    vel[1] += gravity * (-1.0 + cos_pitch_sq * 0.75);

    if vel[1] < 0.0 && look_horiz > 0.001 {
        let lift = vel[1] * -0.1 * cos_pitch_sq;
        vel[1] += lift;
        vel[0] += look_dir[0] * lift / look_horiz;
        vel[2] += look_dir[2] * lift / look_horiz;
    }

    if look_dir[1] > 0.0 && look_horiz > 0.001 {
        // Pitching up converts horizontal speed into vertical climb
        let climb = vel_horiz * look_dir[1] * 0.04;
        vel[1] += climb * 3.2;
        vel[0] -= look_dir[0] * climb / look_horiz;
        vel[2] -= look_dir[2] * climb / look_horiz;
    }

    if look_horiz > 0.001 {
        vel[0] += (look_dir[0] / look_horiz * vel_horiz - vel[0]) * 0.1;
        vel[2] += (look_dir[2] / look_horiz * vel_horiz - vel[2]) * 0.1;
    }

    if firework_boost {
        vel[0] += look_dir[0] * 0.1 + (look_dir[0] * 1.5 - vel[0]) * 0.5;
        vel[1] += look_dir[1] * 0.1 + (look_dir[1] * 1.5 - vel[1]) * 0.5;
        vel[2] += look_dir[2] * 0.1 + (look_dir[2] * 1.5 - vel[2]) * 0.5;
    }

    // Vanilla Elytra air drag
    vel[0] *= 0.99;
    vel[1] *= 0.98;
    vel[2] *= 0.99;
}

/// Apply 1 tick of ladder/vine/scaffolding climbing, cobweb/berry damping, or bubble-column vertical acceleration.
pub fn step_special_vertical(
    vel: &mut [f64; 3],
    surface: SurfaceKind,
    jump_or_wall: bool,
    sneaking: bool,
) {
    match surface {
        SurfaceKind::LadderOrVine => {
            vel[0] = vel[0].clamp(-0.15, 0.15);
            vel[2] = vel[2].clamp(-0.15, 0.15);
            if jump_or_wall {
                vel[1] = 0.2;
            } else if sneaking {
                vel[1] = 0.0;
            } else {
                vel[1] = vel[1].max(-0.15);
            }
        }
        SurfaceKind::Scaffolding => {
            vel[0] = vel[0].clamp(-0.15, 0.15);
            vel[2] = vel[2].clamp(-0.15, 0.15);
            if jump_or_wall {
                vel[1] = 0.2;
            } else if sneaking {
                vel[1] = -0.2;
            } else {
                vel[1] = vel[1].max(-0.15);
            }
        }
        SurfaceKind::BubbleUp => {
            vel[1] = (vel[1] + 0.06).min(0.7);
        }
        SurfaceKind::BubbleDown => {
            vel[1] = (vel[1] - 0.03).max(-0.9);
        }
        SurfaceKind::Cobweb => {
            vel[0] *= COBWEB_HORIZONTAL_MULT;
            vel[1] *= COBWEB_VERTICAL_MULT;
            vel[2] *= COBWEB_HORIZONTAL_MULT;
        }
        SurfaceKind::HoneyBlock => {
            apply_honey_wall_slide_tick(vel);
        }
        SurfaceKind::SweetBerryBush => {
            vel[0] *= 0.8;
            vel[1] *= 0.75;
            vel[2] *= 0.8;
        }
        SurfaceKind::PowderSnow => {
            vel[0] *= 0.9;
            vel[1] *= 1.5;
            vel[2] *= 0.9;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elytra_firework_boost_accelerates_along_look_vector() {
        let mut vel = [0.1, -0.05, 0.0];
        step_elytra_tick(&mut vel, [1.0, 0.0, 0.0], true);
        assert!(
            vel[0] > 0.7,
            "expected firework acceleration, got {}",
            vel[0]
        );
    }

    #[test]
    fn posture_heights_match_vanilla() {
        assert_eq!(posture_hitbox_height(false, false, false), 1.8);
        assert_eq!(posture_hitbox_height(true, false, false), 1.5);
        assert_eq!(posture_hitbox_height(false, true, false), 0.6);
        assert_eq!(posture_hitbox_height(false, false, true), 0.6);
        assert_eq!(posture_hitbox_height(true, false, true), 0.6);

        assert_eq!(posture_eye_height(false, false, false), 1.62);
        assert_eq!(posture_eye_height(true, false, false), 1.27);
        assert_eq!(posture_eye_height(false, true, false), 0.4);
        assert_eq!(posture_eye_height(false, false, true), 0.4);

        let stand = posture_dimensions(PlayerPosture::Standing);
        assert_eq!(stand.width, 0.6);
        assert_eq!(stand.step_height, 0.6);

        let aabb = posture_hitbox_aabb([1.0, 64.0, -2.0], PlayerPosture::Sneaking);
        assert!((aabb.min[0] - 0.7).abs() < 1e-9);
        assert!((aabb.max[0] - 1.3).abs() < 1e-9);
        assert!((aabb.min[1] - 64.0).abs() < 1e-9);
        assert!((aabb.max[1] - 65.5).abs() < 1e-9);
        assert!((aabb.min[2] - (-2.3)).abs() < 1e-9);
        assert!((aabb.max[2] - (-1.7)).abs() < 1e-9);
    }

    #[test]
    fn sneak_edge_backoff_clamps_in_0_05_steps() {
        // Support exists only when |dx| <= 0.12 and |dz| <= 0.08
        let (sx, sz) =
            sneak_edge_backoff(0.22, -0.17, |dx, dz| dx.abs() <= 0.12 && dz.abs() <= 0.08);
        assert!((sx - 0.12).abs() < 1e-9, "got sx={sx}");
        assert!((sz - (-0.07)).abs() < 1e-9, "got sz={sz}");

        // Diagonal-only ledge: individual axes supported, combined denied
        let (dx, dz) = sneak_edge_backoff(0.11, 0.11, |x, z| (x * x + z * z) <= 0.013);
        assert!((dx - 0.06).abs() < 1e-9, "got dx={dx}");
        assert!((dz - 0.06).abs() < 1e-9, "got dz={dz}");
    }

    #[test]
    fn slipperiness_and_bounce_match_vanilla_formulas() {
        assert!((block_slipperiness("minecraft:stone") - 0.6).abs() < 1e-9);
        assert!((block_slipperiness("minecraft:ice") - 0.98).abs() < 1e-9);
        assert!((block_slipperiness("minecraft:packed_ice") - 0.98).abs() < 1e-9);
        assert!((block_slipperiness("minecraft:blue_ice") - 0.989).abs() < 1e-9);
        assert!((ground_horizontal_friction(0.6) - 0.546).abs() < 1e-9);
        assert!((ground_accel_scale(0.6) - 1.0).abs() < 1e-6);
        assert!(ground_accel_scale(0.989) < 0.23);

        assert_eq!(
            landing_bounce_vy("minecraft:slime_block", -0.8, false),
            Some(0.8)
        );
        assert_eq!(landing_bounce_vy("minecraft:slime_block", -0.8, true), None);
        assert!((landing_bounce_vy("minecraft:red_bed", -1.0, false).unwrap() - 0.66).abs() < 1e-9);
        assert_eq!(landing_bounce_vy("minecraft:bedrock", -1.0, false), None);

        assert!((block_slipperiness("minecraft:slime_block") - 0.8).abs() < 1e-9);
        assert!((SurfaceKind::SoulSand.slipperiness() - 0.6).abs() < 1e-9);
        assert!((SurfaceKind::HoneyBlock.slipperiness() - 0.6).abs() < 1e-9);
        assert!((block_speed_factor("minecraft:soul_sand") - 0.4).abs() < 1e-9);
        assert!((block_speed_factor("minecraft:honey_block") - 0.4).abs() < 1e-9);
        assert!((block_jump_factor("minecraft:honey_block") - 0.5).abs() < 1e-9);
        assert!((slime_walk_damping(0.0, false) - 0.4).abs() < 1e-9);
        assert!((slime_walk_damping(0.0, true) - 1.0).abs() < 1e-9);
        assert!((fluid_push_scale(false, false) - 0.014).abs() < 1e-12);
        assert!((fluid_push_scale(true, false) - 0.0023333333333333335).abs() < 1e-12);
        assert!((fluid_push_scale(true, true) - 0.007).abs() < 1e-12);

        let mut web_vel = [0.4, -0.4, 0.4];
        step_special_vertical(&mut web_vel, SurfaceKind::Cobweb, false, false);
        assert!((web_vel[0] - 0.1).abs() < 1e-9 && (web_vel[1] - (-0.02)).abs() < 1e-9);

        let mut honey_vel = [0.0, -0.5, 0.0];
        step_special_vertical(&mut honey_vel, SurfaceKind::HoneyBlock, false, false);
        assert!((honey_vel[1] - (-0.05)).abs() < 1e-9);
    }
}
