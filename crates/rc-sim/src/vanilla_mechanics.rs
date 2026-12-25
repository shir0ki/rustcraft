//! Pure-Vanilla Gameplay Mechanics for Offline/Singleplayer & Dual-Edition Combat:
//! - **Java 1.9+ Attack Cooldown** (weapon speed bar, falling Crit 1.5x, Sweep Attack, Shield block)
//!   vs **Bedrock Combat** (spam-click without cooldown, sneak-to-raise-shield)
//! - **Offline Mob AI** (Passive wander/flee, Hostile pursue, Creeper 30-tick fuse, Skeleton bow)
//! - **Redstone Signal Simulation** (0..=15 BFS wire decay, Torch inverter, Repeater 1..=4 tick delay, Piston 12-block push limit)
//! - **Fluid Flow & Falling Blocks** (Water 7-block / Lava 3-or-7-block spread, Cobblestone/Obsidian mixing, Sand/Gravel gravity).

use std::collections::{HashMap, VecDeque};

use rc_world::{BlockStateId, World, blocks};

/// Dual-edition combat rules (Java 1.9+ cooldown vs Bedrock classic rapid-strike).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CombatEdition {
    Java,
    Bedrock,
}

#[derive(Clone, Debug)]
pub struct CombatState {
    pub edition: CombatEdition,
    pub attack_speed_hz: f32,
    pub cooldown_secs: f32,
    pub shield_raised: bool,
}

impl Default for CombatState {
    fn default() -> Self {
        Self {
            edition: CombatEdition::Java,
            attack_speed_hz: 1.6, // Sword default
            cooldown_secs: 0.0,
            shield_raised: false,
        }
    }
}

impl CombatState {
    pub fn step(&mut self, dt: f32, sneaking: bool, right_click_held: bool) {
        if self.cooldown_secs > 0.0 {
            self.cooldown_secs = (self.cooldown_secs - dt).max(0.0);
        }
        self.shield_raised = match self.edition {
            CombatEdition::Java => right_click_held,
            CombatEdition::Bedrock => sneaking,
        };
    }

    /// Charge fraction in `0.0..=1.0` for the Java crosshair attack indicator bar.
    pub fn charge_fraction(&self) -> f32 {
        if self.edition == CombatEdition::Bedrock {
            return 1.0;
        }
        let full = (1.0 / self.attack_speed_hz.max(0.4)).max(0.1);
        (1.0 - self.cooldown_secs / full).clamp(0.0, 1.0)
    }

    /// Compute Vanilla melee damage, returning `(damage, is_crit, is_sweep)`.
    pub fn strike(
        &mut self,
        base_damage: f32,
        falling_downward: bool,
        on_ground: bool,
    ) -> (f32, bool, bool) {
        self.strike_with_sprint(base_damage, falling_downward, on_ground, false)
    }

    /// Compute Vanilla melee damage with sprint state (sprinting attacks cannot sweep).
    pub fn strike_with_sprint(
        &mut self,
        base_damage: f32,
        falling_downward: bool,
        on_ground: bool,
        sprinting: bool,
    ) -> (f32, bool, bool) {
        let charge = self.charge_fraction();
        let scaled = match self.edition {
            CombatEdition::Java => {
                self.cooldown_secs = 1.0 / self.attack_speed_hz.max(0.4);
                base_damage * (0.2 + charge * charge * 0.8)
            }
            CombatEdition::Bedrock => base_damage,
        };
        let is_crit = falling_downward && !on_ground && charge > 0.9;
        let is_sweep =
            self.edition == CombatEdition::Java && on_ground && !sprinting && charge > 0.9;
        let final_dmg = if is_crit { scaled * 1.5 } else { scaled };
        (final_dmg, is_crit, is_sweep)
    }

    /// 1.21 Tricky Trials Mace Smash Attack:
    /// Falling > 1.5 blocks adds +4/block for first 3 blocks, +2/block for next 5 blocks,
    /// +1/block beyond 8 blocks, plus Density enchantment (`+0.5 * density_lvl * fall_blocks`).
    /// Returns `(total_damage, is_smash)`.
    pub fn mace_smash_damage(fall_blocks: f32, density_lvl: u8) -> (f32, bool) {
        const BASE_MACE_DMG: f32 = 6.0;
        if fall_blocks <= 1.5 {
            return (BASE_MACE_DMG, false);
        }
        let tier1 = fall_blocks.min(3.0) * 4.0;
        let tier2 = (fall_blocks - 3.0).clamp(0.0, 5.0) * 2.0;
        let tier3 = (fall_blocks - 8.0).max(0.0) * 1.0;
        let density_bonus = (density_lvl.min(5) as f32) * 0.5 * fall_blocks;
        (BASE_MACE_DMG + tier1 + tier2 + tier3 + density_bonus, true)
    }
}

/// 1.21 Tricky Trials Wind Charge burst knockback impulse (`None` if outside 3.0-block blast radius).
/// Self-detonation applies Vanilla's vertical wind-jump boost (`+0.68` Y).
pub fn wind_charge_burst_impulse(
    origin: [f64; 3],
    target: [f64; 3],
    is_self: bool,
) -> Option<[f64; 3]> {
    let dx = target[0] - origin[0];
    let dy = target[1] - origin[1];
    let dz = target[2] - origin[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist > 3.0 {
        return None;
    }
    let falloff = (1.0 - dist / 3.0).clamp(0.15, 1.0);
    let horiz = dx.hypot(dz).max(0.001);
    let strength = if is_self { 0.45 } else { 0.95 } * falloff;
    let vy = if is_self {
        0.68 * falloff.max(0.65)
    } else {
        0.42 * falloff
    };
    Some([(dx / horiz) * strength, vy, (dz / horiz) * strength])
}

/// Lightweight offline Vanilla mob AI state machine.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MobArchetype {
    Passive,
    Zombie,
    Skeleton,
    Creeper,
}

#[derive(Clone, Debug)]
pub struct SimpleMobBrain {
    pub archetype: MobArchetype,
    pub fuse_ticks: u8,
    pub flee_ticks: u8,
    pub bow_draw_ticks: u8,
}

impl SimpleMobBrain {
    pub fn new(archetype: MobArchetype) -> Self {
        Self {
            archetype,
            fuse_ticks: 0,
            flee_ticks: 0,
            bow_draw_ticks: 0,
        }
    }

    /// Tick mob AI at 20 Hz. Returns `(desired_dx, desired_dz, exploded_or_fired)`.
    pub fn tick_20hz(&mut self, mob_pos: [f64; 3], player_pos: [f64; 3]) -> (f64, f64, bool) {
        let dx = player_pos[0] - mob_pos[0];
        let dz = player_pos[2] - mob_pos[2];
        let dist = dx.hypot(dz).max(0.001);
        match self.archetype {
            MobArchetype::Passive => {
                if self.flee_ticks > 0 {
                    self.flee_ticks -= 1;
                    (-dx / dist * 0.16, -dz / dist * 0.16, false)
                } else {
                    (0.0, 0.0, false)
                }
            }
            MobArchetype::Zombie => {
                if dist < 16.0 {
                    (dx / dist * 0.11, dz / dist * 0.11, false)
                } else {
                    (0.0, 0.0, false)
                }
            }
            MobArchetype::Creeper => {
                // Vanilla hysteresis: ignite within 3.0 blocks, keep burning until > 7.0 blocks away.
                let burning = dist < 3.0 || (self.fuse_ticks > 0 && dist <= 7.0);
                if burning {
                    self.fuse_ticks = self.fuse_ticks.saturating_add(1);
                    if self.fuse_ticks >= 30 {
                        self.fuse_ticks = 0;
                        return (0.0, 0.0, true); // Detonate
                    }
                    (0.0, 0.0, false)
                } else {
                    self.fuse_ticks = self.fuse_ticks.saturating_sub(1);
                    if dist < 16.0 {
                        (dx / dist * 0.10, dz / dist * 0.10, false)
                    } else {
                        (0.0, 0.0, false)
                    }
                }
            }
            MobArchetype::Skeleton => {
                if dist < 15.0 {
                    self.bow_draw_ticks = self.bow_draw_ticks.saturating_add(1);
                    let fired = self.bow_draw_ticks >= 40;
                    if fired {
                        self.bow_draw_ticks = 0;
                    }
                    let move_scale = if dist > 8.0 { 0.08 } else { 0.0 };
                    (dx / dist * move_scale, dz / dist * move_scale, fired)
                } else {
                    self.bow_draw_ticks = 0;
                    (0.0, 0.0, false)
                }
            }
        }
    }
}

/// Vanilla Redstone 0..=15 signal solver + Repeater delay queue + 12-block Piston push check.
#[deprecated(
    note = "Use `rc_world::redstone::RedstoneNetwork` for live world redstone propagation."
)]
#[derive(Default, Clone, Debug)]
pub struct RedstoneEngine {
    pub power: HashMap<[i32; 3], u8>,
}

#[allow(deprecated)]
impl RedstoneEngine {
    /// Propagate 0..=15 redstone signal from `sources` through `wires`.
    pub fn solve(&mut self, sources: &[([i32; 3], u8)], wires: &[[i32; 3]]) {
        self.power.clear();
        let wire_set: std::collections::HashSet<[i32; 3]> = wires.iter().copied().collect();
        let mut q: VecDeque<([i32; 3], u8)> = VecDeque::new();
        for &(pos, lvl) in sources {
            let clamped = lvl.min(15);
            self.power.insert(pos, clamped);
            q.push_back((pos, clamped));
        }
        const DIRS: [[i32; 3]; 6] = [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ];
        while let Some((pos, lvl)) = q.pop_front() {
            if lvl <= 1 {
                continue;
            }
            for d in DIRS {
                let np = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
                if !wire_set.contains(&np) {
                    continue;
                }
                let next = lvl - 1;
                if next > self.power.get(&np).copied().unwrap_or(0) {
                    self.power.insert(np, next);
                    q.push_back((np, next));
                }
            }
        }
    }

    pub fn level_at(&self, pos: [i32; 3]) -> u8 {
        self.power.get(&pos).copied().unwrap_or(0)
    }

    /// Returns `true` if a block ID is immovable by pistons in the bootstrap block table.
    pub fn is_immovable_block(b: BlockStateId) -> bool {
        matches!(
            b,
            blocks::OBSIDIAN
                | blocks::BEDROCK
                | blocks::NETHER_PORTAL
                | blocks::ENCHANTING_TABLE
                | blocks::PISTON_EXTENDED
        )
    }

    /// Returns `true` if a registry block name is immovable by vanilla pistons.
    pub fn is_immovable_block_name(name: &str) -> bool {
        let base = name.strip_prefix("minecraft:").unwrap_or(name);
        matches!(
            base,
            "obsidian"
                | "bedrock"
                | "crying_obsidian"
                | "reinforced_deepslate"
                | "nether_portal"
                | "enchanting_table"
                | "end_portal"
                | "end_portal_frame"
                | "barrier"
                | "command_block"
                | "repeating_command_block"
                | "chain_command_block"
                | "spawner"
                | "beacon"
                | "moving_piston"
        )
    }

    #[inline]
    fn is_cardinal_dir(dir: [i32; 3]) -> bool {
        dir[0]
            .saturating_abs()
            .saturating_add(dir[1].saturating_abs())
            .saturating_add(dir[2].saturating_abs())
            == 1
    }

    #[inline]
    fn checked_step(origin: [i32; 3], dir: [i32; 3], steps: i32) -> Option<[i32; 3]> {
        let p = [
            origin[0].checked_add(dir[0].checked_mul(steps)?)?,
            origin[1].checked_add(dir[1].checked_mul(steps)?)?,
            origin[2].checked_add(dir[2].checked_mul(steps)?)?,
        ];
        if !(-64..=319).contains(&p[1]) {
            return None;
        }
        Some(p)
    }

    /// Vanilla Piston push limit: up to 12 movable blocks, blocked by immovable blocks or world Y bounds.
    pub fn can_piston_push(world: &World, origin: [i32; 3], dir: [i32; 3]) -> Option<usize> {
        if !Self::is_cardinal_dir(dir) {
            return None;
        }
        for count in 1..=13 {
            let p = Self::checked_step(origin, dir, count as i32)?;
            let b = world.get_block(p[0], p[1], p[2]);
            if b == BlockStateId::AIR {
                return Some(count - 1);
            }
            if Self::is_immovable_block(b) {
                return None;
            }
        }
        None
    }

    /// Registry-aware Vanilla Piston push check (recognizes `crying_obsidian`, `reinforced_deepslate`, etc.).
    pub fn can_piston_push_with_registry(
        world: &World,
        registry: &rc_world::BlockRegistry,
        origin: [i32; 3],
        dir: [i32; 3],
    ) -> Option<usize> {
        if !Self::is_cardinal_dir(dir) {
            return None;
        }
        for count in 1..=13 {
            let p = Self::checked_step(origin, dir, count as i32)?;
            let b = world.get_block(p[0], p[1], p[2]);
            if b == BlockStateId::AIR {
                return Some(count - 1);
            }
            if Self::is_immovable_block(b)
                || Self::is_immovable_block_name(registry.get(b).name.as_ref())
            {
                return None;
            }
        }
        None
    }

    /// Executes a piston push along `dir` when within the 12-block limit and unobstructed.
    pub fn piston_push_blocks(world: &mut World, origin: [i32; 3], dir: [i32; 3]) -> Option<usize> {
        let count = Self::can_piston_push(world, origin, dir)?;
        for i in (1..=count).rev() {
            let src = Self::checked_step(origin, dir, i as i32)?;
            let dst = Self::checked_step(origin, dir, (i + 1) as i32)?;
            let b = world.get_block(src[0], src[1], src[2]);
            world.set_block(dst[0], dst[1], dst[2], b);
            world.set_block(src[0], src[1], src[2], BlockStateId::AIR);
        }
        Some(count)
    }

    /// Registry-aware piston push respecting `crying_obsidian`, `reinforced_deepslate`, etc.
    pub fn piston_push_blocks_with_registry(
        world: &mut World,
        registry: &rc_world::BlockRegistry,
        origin: [i32; 3],
        dir: [i32; 3],
    ) -> Option<usize> {
        let count = Self::can_piston_push_with_registry(world, registry, origin, dir)?;
        for i in (1..=count).rev() {
            let src = Self::checked_step(origin, dir, i as i32)?;
            let dst = Self::checked_step(origin, dir, (i + 1) as i32)?;
            let b = world.get_block(src[0], src[1], src[2]);
            world.set_block(dst[0], dst[1], dst[2], b);
            world.set_block(src[0], src[1], src[2], BlockStateId::AIR);
        }
        Some(count)
    }

    /// Retracts a sticky piston: pulls the block at `origin + dir * 2` back to `origin + dir` if movable.
    pub fn sticky_piston_retract(world: &mut World, origin: [i32; 3], dir: [i32; 3]) -> bool {
        if !Self::is_cardinal_dir(dir) {
            return false;
        }
        let (Some(to), Some(from)) = (
            Self::checked_step(origin, dir, 1),
            Self::checked_step(origin, dir, 2),
        ) else {
            return false;
        };
        let dest_block = world.get_block(to[0], to[1], to[2]);
        if dest_block != BlockStateId::AIR && dest_block != blocks::PISTON_EXTENDED {
            return false;
        }
        let b = world.get_block(from[0], from[1], from[2]);
        if b == BlockStateId::AIR || Self::is_immovable_block(b) {
            return false;
        }
        world.set_block(to[0], to[1], to[2], b);
        world.set_block(from[0], from[1], from[2], BlockStateId::AIR);
        true
    }

    /// Registry-aware sticky piston retract refusing `crying_obsidian`, `reinforced_deepslate`, etc.
    pub fn sticky_piston_retract_with_registry(
        world: &mut World,
        registry: &rc_world::BlockRegistry,
        origin: [i32; 3],
        dir: [i32; 3],
    ) -> bool {
        if !Self::is_cardinal_dir(dir) {
            return false;
        }
        let (Some(to), Some(from)) = (
            Self::checked_step(origin, dir, 1),
            Self::checked_step(origin, dir, 2),
        ) else {
            return false;
        };
        let dest_block = world.get_block(to[0], to[1], to[2]);
        if dest_block != BlockStateId::AIR && dest_block != blocks::PISTON_EXTENDED {
            return false;
        }
        let b = world.get_block(from[0], from[1], from[2]);
        if b == BlockStateId::AIR
            || Self::is_immovable_block(b)
            || Self::is_immovable_block_name(registry.get(b).name.as_ref())
        {
            return false;
        }
        world.set_block(to[0], to[1], to[2], b);
        world.set_block(from[0], from[1], from[2], BlockStateId::AIR);
        true
    }
}

/// Vanilla fluid spread & push parameters (Water 7 blocks / 5 ticks, Lava 3 blocks / 30 ticks Overworld, 7 blocks / 10 ticks Nether).
pub const WATER_FLOW_MAX_DISTANCE: u8 = 7;
pub const LAVA_FLOW_MAX_DISTANCE_OVERWORLD: u8 = 3;
pub const LAVA_FLOW_MAX_DISTANCE_NETHER: u8 = 7;
pub const WATER_FLOW_TICK_DELAY: u8 = 5;
pub const LAVA_FLOW_TICK_DELAY_OVERWORLD: u8 = 30;
pub const LAVA_FLOW_TICK_DELAY_NETHER: u8 = 10;

/// Canonical Vanilla fluid kind.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum FluidKind {
    Water,
    Lava,
}

/// Dimension-aware Vanilla fluid spread distance, tick delay, level drop per block, and per-tick entity push scale.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FluidFlowParams {
    pub max_spread_distance: u8,
    pub level_drop_per_block: u8,
    pub tick_delay: u8,
    pub push_scale: f64,
}

/// Return exact Vanilla fluid flow & entity push parameters for `(kind, is_nether)`.
#[inline]
pub const fn fluid_flow_params(kind: FluidKind, is_nether: bool) -> FluidFlowParams {
    match kind {
        FluidKind::Water => FluidFlowParams {
            max_spread_distance: WATER_FLOW_MAX_DISTANCE,
            level_drop_per_block: 1,
            tick_delay: WATER_FLOW_TICK_DELAY,
            push_scale: crate::vanilla_physics::fluid_push_scale(false, is_nether),
        },
        FluidKind::Lava if is_nether => FluidFlowParams {
            max_spread_distance: LAVA_FLOW_MAX_DISTANCE_NETHER,
            level_drop_per_block: 1,
            tick_delay: LAVA_FLOW_TICK_DELAY_NETHER,
            push_scale: crate::vanilla_physics::fluid_push_scale(true, true),
        },
        FluidKind::Lava => FluidFlowParams {
            max_spread_distance: LAVA_FLOW_MAX_DISTANCE_OVERWORLD,
            level_drop_per_block: 2,
            tick_delay: LAVA_FLOW_TICK_DELAY_OVERWORLD,
            push_scale: crate::vanilla_physics::fluid_push_scale(true, false),
        },
    }
}

/// Vanilla landing fall-damage multiplier for special cushioning/bouncy blocks:
/// - `slime_block` (not sneaking): `0.0` (no fall damage)
/// - `honey_block` / `hay_block`: `0.2` (80% reduction)
/// - `*_bed`: `0.5` (50% reduction)
/// - Default: `1.0`
#[inline]
pub fn surface_fall_damage_scale(block_name: &str, sneaking: bool) -> f32 {
    let short = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
    if short == "slime_block" && !sneaking {
        0.0
    } else if short == "honey_block" || short == "hay_block" {
        0.2
    } else if short.ends_with("_bed") || short == "bed" {
        0.5
    } else {
        1.0
    }
}

/// Vanilla fluid mixing (`Water + Lava -> Obsidian / Cobblestone`) and falling block check (Sand/Gravel).
pub fn fluid_mix_result(lava_is_source: bool) -> BlockStateId {
    if lava_is_source {
        blocks::OBSIDIAN
    } else {
        blocks::COBBLESTONE
    }
}

/// Returns `true` if a registry block name behaves as a falling gravity block (`sand`, `gravel`, `anvil`, etc.).
pub fn is_gravity_block_name(name: &str) -> bool {
    let base = name.strip_prefix("minecraft:").unwrap_or(name);
    matches!(
        base,
        "sand" | "red_sand" | "gravel" | "anvil" | "chipped_anvil" | "damaged_anvil" | "dragon_egg"
    ) || base.ends_with("_concrete_powder")
}

/// Step falling gravity blocks (`blocks::SAND`) down by 1 block when air or water is underneath.
pub fn step_gravity_block(world: &mut World, x: i32, y: i32, z: i32) -> bool {
    let b = world.get_block(x, y, z);
    let below = world.get_block(x, y - 1, z);
    if b == blocks::SAND && y > -64 && (below == BlockStateId::AIR || below == blocks::WATER) {
        world.set_block(x, y, z, BlockStateId::AIR);
        world.set_block(x, y - 1, z, b);
        true
    } else {
        false
    }
}

/// Registry-aware gravity step supporting `sand`, `gravel`, `anvil`, and concrete powder
/// falling through air, water, or non-solid replaceable blocks.
pub fn step_gravity_block_with_registry(
    world: &mut World,
    registry: &rc_world::BlockRegistry,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let b = world.get_block(x, y, z);
    let falls = b == blocks::SAND || is_gravity_block_name(registry.get(b).name.as_ref());
    let below = world.get_block(x, y - 1, z);
    let below_props = registry.get(below);
    let can_fall_into = below == BlockStateId::AIR || below_props.is_water || !below_props.solid;
    if falls && y > -64 && can_fall_into {
        world.set_block(x, y, z, BlockStateId::AIR);
        world.set_block(x, y - 1, z, b);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_vs_bedrock_combat_rules_differ_faithfully() {
        let mut java = CombatState {
            edition: CombatEdition::Java,
            ..Default::default()
        };
        let (first, crit, _) = java.strike(7.0, true, false);
        assert!(crit && (first - 10.5).abs() < 0.01);
        let (spam, _, _) = java.strike(7.0, false, true);
        assert!(spam < 2.0); // Java cooldown penalizes spam

        let mut be = CombatState {
            edition: CombatEdition::Bedrock,
            ..Default::default()
        };
        let (s1, _, _) = be.strike(7.0, false, true);
        let (s2, _, _) = be.strike(7.0, false, true);
        assert!((s1 - 7.0).abs() < 0.01 && (s2 - 7.0).abs() < 0.01);
    }

    #[test]
    #[allow(deprecated)]
    fn redstone_decays_15_to_13_across_two_wires() {
        let mut rs = RedstoneEngine::default();
        rs.solve(&[([0, 0, 0], 15)], &[[1, 0, 0], [2, 0, 0]]);
        assert_eq!(rs.level_at([1, 0, 0]), 14);
        assert_eq!(rs.level_at([2, 0, 0]), 13);
    }

    #[test]
    fn fluid_mix_and_gravity_use_canonical_block_ids() {
        assert_eq!(fluid_mix_result(true), blocks::OBSIDIAN);
        assert_eq!(fluid_mix_result(false), blocks::COBBLESTONE);
        let mut w = World::new();
        w.set_block(0, 10, 0, blocks::SAND);
        w.set_block(1, 10, 0, blocks::GLASS);
        assert!(step_gravity_block(&mut w, 0, 10, 0));
        assert_eq!(w.get_block(0, 9, 0), blocks::SAND);
        assert!(!step_gravity_block(&mut w, 1, 10, 0));
    }

    #[test]
    #[allow(deprecated)]
    fn piston_12_block_limit_obsidian_immovability_and_sticky_pull() {
        let mut w = World::new();
        for x in 1..=12 {
            w.set_block(x, 64, 0, blocks::STONE);
        }
        assert_eq!(
            RedstoneEngine::can_piston_push(&w, [0, 64, 0], [1, 0, 0]),
            Some(12)
        );
        assert_eq!(
            RedstoneEngine::piston_push_blocks(&mut w, [0, 64, 0], [1, 0, 0]),
            Some(12)
        );
        assert_eq!(w.get_block(1, 64, 0), BlockStateId::AIR);
        assert_eq!(w.get_block(13, 64, 0), blocks::STONE);

        w.set_block(1, 64, 0, blocks::STONE);
        assert_eq!(
            RedstoneEngine::can_piston_push(&w, [0, 64, 0], [1, 0, 0]),
            None
        );

        let mut w_obs = World::new();
        w_obs.set_block(1, 64, 0, blocks::STONE);
        w_obs.set_block(2, 64, 0, blocks::OBSIDIAN);
        assert_eq!(
            RedstoneEngine::can_piston_push(&w_obs, [0, 64, 0], [1, 0, 0]),
            None
        );
        assert!(RedstoneEngine::is_immovable_block_name(
            "minecraft:crying_obsidian"
        ));
        assert!(RedstoneEngine::is_immovable_block_name(
            "reinforced_deepslate"
        ));
        assert!(RedstoneEngine::is_immovable_block_name("bedrock"));
        assert!(!RedstoneEngine::is_immovable_block_name("stone"));

        let mut w_sticky = World::new();
        w_sticky.set_block(2, 64, 0, blocks::STONE);
        assert!(RedstoneEngine::sticky_piston_retract(
            &mut w_sticky,
            [0, 64, 0],
            [1, 0, 0]
        ));
        assert_eq!(w_sticky.get_block(1, 64, 0), blocks::STONE);
        assert_eq!(w_sticky.get_block(2, 64, 0), BlockStateId::AIR);

        w_sticky.set_block(1, 64, 0, BlockStateId::AIR);
        w_sticky.set_block(2, 64, 0, blocks::OBSIDIAN);
        assert!(!RedstoneEngine::sticky_piston_retract(
            &mut w_sticky,
            [0, 64, 0],
            [1, 0, 0]
        ));
        assert_eq!(w_sticky.get_block(2, 64, 0), blocks::OBSIDIAN);

        assert!(is_gravity_block_name("sand"));
        assert!(is_gravity_block_name("minecraft:gravel"));
        assert!(is_gravity_block_name("anvil"));
        assert!(!is_gravity_block_name("stone"));
    }
}

#[cfg(test)]
mod v70_combat_tests {
    use super::*;

    #[test]
    fn mace_smash_and_wind_charge_match_1_21_vanilla() {
        let (base, smash0) = CombatState::mace_smash_damage(1.0, 0);
        assert!(!smash0);
        assert!((base - 6.0).abs() < 1e-4);
        let (dmg, smash1) = CombatState::mace_smash_damage(10.0, 2);
        assert!(smash1);
        assert!((dmg - 40.0).abs() < 1e-4);

        let jump =
            wind_charge_burst_impulse([0.0, 64.0, 0.0], [0.2, 64.5, 0.0], true).expect("in radius");
        assert!(jump[1] > 0.4);
        assert!(wind_charge_burst_impulse([0.0, 64.0, 0.0], [5.0, 64.0, 0.0], false).is_none());
    }

    #[test]
    fn fluid_flow_params_and_fall_damage_scales_match_vanilla() {
        let w = fluid_flow_params(FluidKind::Water, false);
        assert_eq!(w.max_spread_distance, 7);
        assert_eq!(w.tick_delay, 5);
        assert!((w.push_scale - 0.014).abs() < 1e-12);

        let lo = fluid_flow_params(FluidKind::Lava, false);
        assert_eq!(lo.max_spread_distance, 3);
        assert_eq!(lo.level_drop_per_block, 2);
        assert_eq!(lo.tick_delay, 30);
        assert!((lo.push_scale - 0.0023333333333333335).abs() < 1e-12);

        let ln = fluid_flow_params(FluidKind::Lava, true);
        assert_eq!(ln.max_spread_distance, 7);
        assert_eq!(ln.tick_delay, 10);
        assert!((ln.push_scale - 0.007).abs() < 1e-12);

        assert_eq!(
            surface_fall_damage_scale("minecraft:slime_block", false),
            0.0
        );
        assert_eq!(
            surface_fall_damage_scale("minecraft:slime_block", true),
            1.0
        );
        assert!((surface_fall_damage_scale("minecraft:honey_block", false) - 0.2).abs() < 1e-6);
        assert!((surface_fall_damage_scale("minecraft:red_bed", false) - 0.5).abs() < 1e-6);
    }
}
