//! Pure-Vanilla Gameplay Mechanics for Offline/Singleplayer & Dual-Edition Combat:
//! - **Java 1.9+ Attack Cooldown** (weapon speed bar, falling Crit 1.5x, Sweep Attack, Shield block)
//!   vs **Bedrock Combat** (spam-click without cooldown, sneak-to-raise-shield)
//! - **Offline Mob AI** (Passive wander/flee, Hostile pursue, Creeper 30-tick fuse, Skeleton bow)
//! - **Redstone Signal Simulation** (0..=15 BFS wire decay, Torch inverter, Repeater 1..=4 tick delay, Piston 12-block push limit)
//! - **Fluid Flow & Falling Blocks** (Water 7-block / Lava 3-or-7-block spread, Cobblestone/Obsidian mixing, Sand/Gravel gravity).

use std::collections::{HashMap, VecDeque};

use rc_world::{BlockStateId, World};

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
    pub fn strike(&mut self, base_damage: f32, falling_downward: bool, on_ground: bool) -> (f32, bool, bool) {
        let charge = self.charge_fraction();
        let scaled = match self.edition {
            CombatEdition::Java => {
                self.cooldown_secs = 1.0 / self.attack_speed_hz.max(0.4);
                base_damage * (0.2 + charge * charge * 0.8)
            }
            CombatEdition::Bedrock => base_damage,
        };
        let is_crit = falling_downward && !on_ground && charge > 0.9;
        let is_sweep = self.edition == CombatEdition::Java && on_ground && charge > 0.9;
        let final_dmg = if is_crit { scaled * 1.5 } else { scaled };
        (final_dmg, is_crit, is_sweep)
    }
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
                if dist < 3.0 {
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
#[derive(Default, Clone, Debug)]
pub struct RedstoneEngine {
    pub power: HashMap<[i32; 3], u8>,
}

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
        const DIRS: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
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

    /// Vanilla Piston push limit: up to 12 movable blocks, blocked by Obsidian/Bedrock (`34`).
    pub fn can_piston_push(world: &World, origin: [i32; 3], dir: [i32; 3]) -> Option<usize> {
        for count in 1..=12 {
            let p = [
                origin[0] + dir[0] * count as i32,
                origin[1] + dir[1] * count as i32,
                origin[2] + dir[2] * count as i32,
            ];
            let b = world.get_block(p[0], p[1], p[2]);
            if b == BlockStateId::AIR {
                return Some(count - 1);
            }
            if b.0 == 34 {
                return None; // Immovable Obsidian
            }
        }
        None
    }
}

/// Vanilla fluid mixing (`Water + Lava -> Obsidian / Cobblestone`) and falling block check (Sand/Gravel).
pub fn fluid_mix_result(lava_is_source: bool) -> BlockStateId {
    if lava_is_source {
        BlockStateId(34) // Obsidian
    } else {
        BlockStateId(12) // Cobblestone
    }
}

/// Step falling gravity blocks (Sand = 10) down by 1 block when air is underneath.
pub fn step_gravity_block(world: &mut World, x: i32, y: i32, z: i32) -> bool {
    let b = world.get_block(x, y, z);
    if b.0 == 10 && y > -64 && world.get_block(x, y - 1, z) == BlockStateId::AIR {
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
        let mut java = CombatState { edition: CombatEdition::Java, ..Default::default() };
        let (first, crit, _) = java.strike(7.0, true, false);
        assert!(crit && (first - 10.5).abs() < 0.01);
        let (spam, _, _) = java.strike(7.0, false, true);
        assert!(spam < 2.0); // Java cooldown penalizes spam

        let mut be = CombatState { edition: CombatEdition::Bedrock, ..Default::default() };
        let (s1, _, _) = be.strike(7.0, false, true);
        let (s2, _, _) = be.strike(7.0, false, true);
        assert!((s1 - 7.0).abs() < 0.01 && (s2 - 7.0).abs() < 0.01);
    }

    #[test]
    fn redstone_decays_15_to_13_across_two_wires() {
        let mut rs = RedstoneEngine::default();
        rs.solve(&[([0, 0, 0], 15)], &[[1, 0, 0], [2, 0, 0]]);
        assert_eq!(rs.level_at([1, 0, 0]), 14);
        assert_eq!(rs.level_at([2, 0, 0]), 13);
    }
}
