//! 1:1 Vanilla Redstone Signal Propagation (`0..=15` BFS solver).
//!
//! Computes exact Manhattan-attenuated signal strength across Redstone Dust,
//! Redstone Torches, toggleable Levers, Redstone Lamps (off <-> lit emission 15),
//! and Oak Doors (closed <-> open).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::{BlockStateId, World};

/// Bootstrap block IDs for Redstone components (synchronized with `rc_data::blocks`).
pub use crate::blocks::{
    BEDROCK, ENCHANTING_TABLE, LEVER_OFF, LEVER_ON, NETHER_PORTAL, OAK_DOOR_CLOSED, OAK_DOOR_OPEN,
    OBSIDIAN, PISTON_EXTENDED, PISTON_OFF, RED_BED, REDSTONE_LAMP_OFF, REDSTONE_LAMP_ON,
    REDSTONE_REPEATER_OFF, REDSTONE_REPEATER_ON, REDSTONE_TORCH, REDSTONE_WIRE,
};

const NEIGHBORS_6: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

/// Comparator operating mode (`A >= B ? A : 0` vs `(A - B).max(0)`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ComparatorMode {
    Compare,
    Subtract,
}

/// Per-block state for a Redstone Repeater (`1..=4` redstone-tick delay + side-locking).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RepeaterState {
    /// Configured delay in redstone ticks (`1..=4`).
    pub delay_ticks: u8,
    /// Horizontal facing unit vector pointing from input (back) toward output (front).
    pub facing: [i32; 3],
    /// Remaining redstone ticks before toggling `output_on`.
    pub pending_ticks: u8,
    /// Queued target output state for Vanilla pulse-lengthening.
    pub pending_target: Option<bool>,
    /// Current emitted state (`true` => 15, `false` => 0).
    pub output_on: bool,
    /// Side-locked when powered laterally by another repeater/comparator.
    pub locked: bool,
}

impl RepeaterState {
    pub fn new(delay_ticks: u8, facing: [i32; 3]) -> Self {
        Self {
            delay_ticks: delay_ticks.clamp(1, 4),
            facing,
            pending_ticks: 0,
            pending_target: None,
            output_on: false,
            locked: false,
        }
    }
}

/// Per-block state for a Redstone Comparator.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ComparatorState {
    pub mode: ComparatorMode,
    pub back_input: u8,
    pub side_input: u8,
    pub output: u8,
}

/// Per-block state for an Observer (emits a 1-redstone-tick pulse on neighbor change).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ObserverState {
    pub last_observed: BlockStateId,
    pub pulse_active: bool,
    pub cooldown_ticks: u8,
}

impl ObserverState {
    pub fn new(initial_block: BlockStateId) -> Self {
        Self {
            last_observed: initial_block,
            pulse_active: false,
            cooldown_ticks: 0,
        }
    }
}

/// Vanilla Redstone Torch inversion (`15` when unpowered, `0` when inverted).
pub fn redstone_torch_output(input_powered: bool) -> u8 {
    if input_powered { 0 } else { 15 }
}

/// Returns `true` when either lateral input (from a repeater/comparator) locks a repeater.
pub fn repeater_is_locked(side_left: u8, side_right: u8) -> bool {
    side_left > 0 || side_right > 0
}

/// Steps a Redstone Repeater by one redstone tick (`1..=4` delay, pulse-lengthening, holds output when `side_locked`).
pub fn step_repeater(state: &mut RepeaterState, back_power: u8, side_locked: bool) -> u8 {
    state.locked = side_locked;
    if state.locked {
        return if state.output_on { 15 } else { 0 };
    }
    let delay = state.delay_ticks.clamp(1, 4);
    let want_on = back_power > 0;
    if state.pending_target.is_none() && want_on != state.output_on {
        state.pending_target = Some(want_on);
        state.pending_ticks = delay;
    } else if state.pending_target == Some(false) && want_on {
        state.pending_target = None;
        state.pending_ticks = 0;
    }
    if let Some(target) = state.pending_target {
        state.pending_ticks = state.pending_ticks.saturating_sub(1);
        if state.pending_ticks == 0 {
            state.output_on = target;
            state.pending_target = None;
        }
    }
    if state.output_on { 15 } else { 0 }
}

/// Computes Vanilla Redstone Comparator output (`0..=15`) from rear (`A`) and max side (`B`) inputs.
pub fn comparator_output(
    mode: ComparatorMode,
    rear_signal: u8,
    side_left: u8,
    side_right: u8,
) -> u8 {
    let a = rear_signal.min(15);
    let b = side_left.max(side_right).min(15);
    match mode {
        ComparatorMode::Compare => {
            if a >= b {
                a
            } else {
                0
            }
        }
        ComparatorMode::Subtract => a.saturating_sub(b),
    }
}

/// Steps an Observer by one redstone tick; emits `15` for 1 redstone tick on neighbor state change.
/// Defers updates during cooldown so consecutive-tick changes fire on the next available tick.
pub fn step_observer(state: &mut ObserverState, current_neighbor: BlockStateId) -> u8 {
    if state.cooldown_ticks > 0 {
        state.pulse_active = false;
        state.cooldown_ticks = state.cooldown_ticks.saturating_sub(1);
        return 0;
    }
    let changed = current_neighbor != state.last_observed;
    state.last_observed = current_neighbor;
    if changed {
        state.pulse_active = true;
        state.cooldown_ticks = 1;
        return 15;
    }
    state.pulse_active = false;
    0
}

/// Tracks live redstone signal levels (`0..=15`) and updates lamps/doors
/// whenever a redstone component is placed, broken, or toggled.
#[derive(Default, Debug)]
pub struct RedstoneNetwork {
    /// Block coordinate -> current signal strength (`1..=15`).
    power: HashMap<[i32; 3], u8>,
    /// Optional per-repeater state for delay and side-locking.
    repeaters: HashMap<[i32; 3], RepeaterState>,
    /// Optional per-comparator state for compare/subtract modes.
    comparators: HashMap<[i32; 3], ComparatorState>,
    /// Optional per-observer state for 1-tick pulse emission.
    observers: HashMap<[i32; 3], ObserverState>,
}

impl RedstoneNetwork {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current redstone signal strength (`0..=15`) at `pos`.
    pub fn power_at(&self, pos: [i32; 3]) -> u8 {
        self.power.get(&pos).copied().unwrap_or(0)
    }

    /// Returns `true` if `pos` is powered directly or adjacent to a powered block.
    pub fn is_powered(&self, pos: [i32; 3]) -> bool {
        if self.power_at(pos) > 0 {
            return true;
        }
        NEIGHBORS_6
            .iter()
            .any(|[dx, dy, dz]| self.power_at([pos[0] + dx, pos[1] + dy, pos[2] + dz]) > 0)
    }

    /// Returns `true` if the block participates in redstone circuits.
    pub fn is_redstone_block(block: BlockStateId) -> bool {
        matches!(
            block,
            REDSTONE_TORCH
                | REDSTONE_WIRE
                | REDSTONE_LAMP_OFF
                | REDSTONE_LAMP_ON
                | LEVER_OFF
                | LEVER_ON
                | OAK_DOOR_CLOSED
                | OAK_DOOR_OPEN
                | REDSTONE_REPEATER_OFF
                | REDSTONE_REPEATER_ON
                | PISTON_OFF
                | PISTON_EXTENDED
        )
    }

    /// Re-solve redstone propagation within a `radius`-block cubic region around `origin`.
    /// Mutates Redstone Lamps (`OFF <-> ON`) and Oak Doors (`CLOSED <-> OPEN`) in `world`,
    /// returning the list of world coordinates whose block state changed so the caller
    /// can mark their chunk sections dirty and relight them.
    pub fn propagate_around(
        &mut self,
        world: &mut World,
        origin: [i32; 3],
        radius: i32,
    ) -> Vec<[i32; 3]> {
        let r = radius.clamp(4, 24);
        let min_x = origin[0] - r;
        let max_x = origin[0] + r;
        let min_y = origin[1] - r;
        let max_y = origin[1] + r;
        let min_z = origin[2] - r;
        let max_z = origin[2] + r;

        // 1. Clear cached power inside the recomputation window and collect sources/receivers.
        self.power.retain(|p, _| {
            p[0] < min_x
                || p[0] > max_x
                || p[1] < min_y
                || p[1] > max_y
                || p[2] < min_z
                || p[2] > max_z
        });

        let mut queue: VecDeque<([i32; 3], u8)> = VecDeque::new();
        let mut receivers: HashSet<[i32; 3]> = HashSet::new();

        for x in min_x..=max_x {
            for y in min_y..=max_y {
                for z in min_z..=max_z {
                    let b = world.get_block(x, y, z);
                    match b {
                        REDSTONE_TORCH => {
                            let below = [x, y - 1, z];
                            let support_powered = world.get_block(below[0], below[1], below[2])
                                == LEVER_ON
                                || NEIGHBORS_6.iter().any(|[dx, dy, dz]| {
                                    let np = [below[0] + dx, below[1] + dy, below[2] + dz];
                                    np != [x, y, z]
                                        && world.get_block(np[0], np[1], np[2]) == LEVER_ON
                                });
                            let level = redstone_torch_output(support_powered);
                            if level > 0 {
                                self.power.insert([x, y, z], level);
                                queue.push_back(([x, y, z], level));
                            }
                        }
                        LEVER_ON => {
                            self.power.insert([x, y, z], 15);
                            queue.push_back(([x, y, z], 15));
                        }
                        REDSTONE_REPEATER_ON => {
                            if self
                                .repeaters
                                .get(&[x, y, z])
                                .is_some_and(|r| r.locked && r.output_on)
                            {
                                self.power.insert([x, y, z], 15);
                                queue.push_back(([x, y, z], 15));
                            } else {
                                receivers.insert([x, y, z]);
                            }
                        }
                        REDSTONE_LAMP_OFF
                        | REDSTONE_LAMP_ON
                        | OAK_DOOR_CLOSED
                        | OAK_DOOR_OPEN
                        | REDSTONE_REPEATER_OFF
                        | PISTON_OFF
                        | PISTON_EXTENDED => {
                            receivers.insert([x, y, z]);
                        }
                        _ => {}
                    }
                }
            }
        }

        // 2. Vanilla BFS attenuation: each Redstone Dust step drops signal by 1 (15 -> 1).
        while let Some((pos, level)) = queue.pop_front() {
            if level <= 1 {
                continue;
            }
            let next_level = level - 1;
            for [dx, dy, dz] in NEIGHBORS_6 {
                let np = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                if np[0] < min_x
                    || np[0] > max_x
                    || np[1] < min_y
                    || np[1] > max_y
                    || np[2] < min_z
                    || np[2] > max_z
                {
                    continue;
                }
                let nb = world.get_block(np[0], np[1], np[2]);
                if nb == REDSTONE_WIRE {
                    let cur = self.power.get(&np).copied().unwrap_or(0);
                    if next_level > cur {
                        self.power.insert(np, next_level);
                        queue.push_back((np, next_level));
                    }
                } else if nb == REDSTONE_REPEATER_OFF || nb == REDSTONE_REPEATER_ON {
                    if self.repeaters.get(&np).is_some_and(|r| r.locked) {
                        continue;
                    }
                    let cur = self.power.get(&np).copied().unwrap_or(0);
                    if 15 > cur {
                        self.power.insert(np, 15);
                        queue.push_back((np, 15));
                    }
                }
            }
            // Vanilla step-up / step-down wire connectivity on horizontal neighbors
            for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                for dy in [-1, 1] {
                    let np = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                    if np[0] < min_x
                        || np[0] > max_x
                        || np[1] < min_y
                        || np[1] > max_y
                        || np[2] < min_z
                        || np[2] > max_z
                    {
                        continue;
                    }
                    if world.get_block(np[0], np[1], np[2]) == REDSTONE_WIRE {
                        let cur = self.power.get(&np).copied().unwrap_or(0);
                        if next_level > cur {
                            self.power.insert(np, next_level);
                            queue.push_back((np, next_level));
                        }
                    }
                }
            }
        }

        // 3. Apply receiver state transitions (Lamps & Doors).
        let mut changed = Vec::new();
        for pos in receivers {
            let powered = self.is_powered(pos);
            let cur = world.get_block(pos[0], pos[1], pos[2]);
            let next = match (cur, powered) {
                (REDSTONE_LAMP_OFF, true) => Some(REDSTONE_LAMP_ON),
                (REDSTONE_LAMP_ON, false) => Some(REDSTONE_LAMP_OFF),
                (OAK_DOOR_CLOSED, true) => Some(OAK_DOOR_OPEN),
                (OAK_DOOR_OPEN, false) => Some(OAK_DOOR_CLOSED),
                (REDSTONE_REPEATER_OFF, true)
                    if !self.repeaters.get(&pos).is_some_and(|r| r.locked) =>
                {
                    Some(REDSTONE_REPEATER_ON)
                }
                (REDSTONE_REPEATER_ON, false)
                    if !self.repeaters.get(&pos).is_some_and(|r| r.locked) =>
                {
                    Some(REDSTONE_REPEATER_OFF)
                }
                (PISTON_OFF, true) => {
                    let Some(above_y) = pos[1].checked_add(1) else {
                        continue;
                    };
                    let Some(above2_y) = pos[1].checked_add(2) else {
                        continue;
                    };
                    if (-64..=319).contains(&above_y) && above2_y <= 319 {
                        let above = world.get_block(pos[0], above_y, pos[2]);
                        let above2 = world.get_block(pos[0], above2_y, pos[2]);
                        if above == BlockStateId::AIR {
                            Some(PISTON_EXTENDED)
                        } else if !matches!(
                            above,
                            BEDROCK | OBSIDIAN | NETHER_PORTAL | ENCHANTING_TABLE
                        ) && above != PISTON_EXTENDED
                            && above2 == BlockStateId::AIR
                        {
                            world.set_block(pos[0], above2_y, pos[2], above);
                            world.set_block(pos[0], above_y, pos[2], BlockStateId::AIR);
                            changed.push([pos[0], above_y, pos[2]]);
                            changed.push([pos[0], above2_y, pos[2]]);
                            Some(PISTON_EXTENDED)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
                (PISTON_EXTENDED, false) => Some(PISTON_OFF),
                _ => None,
            };
            if let Some(nb) = next {
                world.set_block(pos[0], pos[1], pos[2], nb);
                changed.push(pos);
            }
        }

        changed
    }

    pub fn set_repeater_state(&mut self, pos: [i32; 3], state: RepeaterState) {
        self.repeaters.insert(pos, state);
    }

    pub fn repeater_state(&self, pos: [i32; 3]) -> Option<&RepeaterState> {
        self.repeaters.get(&pos)
    }

    pub fn set_comparator_state(&mut self, pos: [i32; 3], state: ComparatorState) {
        self.comparators.insert(pos, state);
    }

    pub fn comparator_state(&self, pos: [i32; 3]) -> Option<&ComparatorState> {
        self.comparators.get(&pos)
    }

    pub fn set_observer_state(&mut self, pos: [i32; 3], state: ObserverState) {
        self.observers.insert(pos, state);
    }

    pub fn observer_state(&self, pos: [i32; 3]) -> Option<&ObserverState> {
        self.observers.get(&pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redstone_torch_attenuates_15_blocks_and_powers_lamp() {
        let mut world = World::new();
        world.set_block(0, 64, 0, REDSTONE_TORCH);
        for x in 1..=14 {
            world.set_block(x, 64, 0, REDSTONE_WIRE);
        }
        world.set_block(15, 64, 0, REDSTONE_LAMP_OFF);
        world.set_block(16, 64, 0, REDSTONE_LAMP_OFF);

        let mut net = RedstoneNetwork::new();
        let changed = net.propagate_around(&mut world, [8, 64, 0], 18);

        assert_eq!(net.power_at([0, 64, 0]), 15);
        assert_eq!(net.power_at([1, 64, 0]), 14);
        assert_eq!(net.power_at([14, 64, 0]), 1);
        assert_eq!(world.get_block(15, 64, 0), REDSTONE_LAMP_ON);
        assert_eq!(world.get_block(16, 64, 0), REDSTONE_LAMP_OFF);
        assert!(changed.contains(&[15, 64, 0]));
    }

    #[test]
    fn lever_toggle_turns_lamp_off_and_closes_door() {
        let mut world = World::new();
        world.set_block(2, 64, 2, LEVER_ON);
        world.set_block(3, 64, 2, REDSTONE_WIRE);
        world.set_block(4, 64, 2, REDSTONE_LAMP_OFF);
        world.set_block(3, 64, 3, OAK_DOOR_CLOSED);

        let mut net = RedstoneNetwork::new();
        net.propagate_around(&mut world, [3, 64, 2], 8);
        assert_eq!(world.get_block(4, 64, 2), REDSTONE_LAMP_ON);
        assert_eq!(world.get_block(3, 64, 3), OAK_DOOR_OPEN);

        world.set_block(2, 64, 2, LEVER_OFF);
        net.propagate_around(&mut world, [3, 64, 2], 8);
        assert_eq!(world.get_block(4, 64, 2), REDSTONE_LAMP_OFF);
        assert_eq!(world.get_block(3, 64, 3), OAK_DOOR_CLOSED);
    }

    #[test]
    fn repeater_boosts_signal_to_15_and_piston_pushes_block_upward() {
        let mut world = World::new();
        world.set_block(0, 64, 0, REDSTONE_TORCH);
        for x in 1..=10 {
            world.set_block(x, 64, 0, REDSTONE_WIRE);
        }
        world.set_block(11, 64, 0, REDSTONE_REPEATER_OFF);
        world.set_block(12, 64, 0, REDSTONE_WIRE);
        world.set_block(13, 64, 0, PISTON_OFF);
        world.set_block(13, 65, 0, crate::blocks::STONE); // Stone above piston
        let mut net = RedstoneNetwork::new();
        net.propagate_around(&mut world, [7, 64, 0], 16);
        assert_eq!(net.power_at([11, 64, 0]), 15);
        assert_eq!(net.power_at([12, 64, 0]), 14);
        assert_eq!(world.get_block(11, 64, 0), REDSTONE_REPEATER_ON);
        assert_eq!(world.get_block(13, 64, 0), PISTON_EXTENDED);
        assert_eq!(world.get_block(13, 66, 0), crate::blocks::STONE);
    }

    #[test]
    fn redstone_torch_inverts_when_supported_block_powered() {
        let mut world = World::new();
        world.set_block(4, 63, 4, LEVER_ON);
        world.set_block(4, 64, 4, REDSTONE_TORCH);
        world.set_block(5, 64, 4, REDSTONE_LAMP_OFF);

        let mut net = RedstoneNetwork::new();
        net.propagate_around(&mut world, [4, 64, 4], 6);
        assert_eq!(net.power_at([4, 64, 4]), 0);
        assert_eq!(redstone_torch_output(true), 0);
        assert_eq!(redstone_torch_output(false), 15);
    }

    #[test]
    fn repeater_delay_and_side_locking_hold_output() {
        let mut rep = RepeaterState::new(3, [1, 0, 0]);
        assert_eq!(step_repeater(&mut rep, 15, false), 0);
        assert_eq!(step_repeater(&mut rep, 15, false), 0);
        assert_eq!(step_repeater(&mut rep, 15, false), 15);
        assert!(rep.output_on);

        assert_eq!(step_repeater(&mut rep, 0, repeater_is_locked(12, 0)), 15);
        assert!(rep.locked);
        assert_eq!(step_repeater(&mut rep, 0, true), 15);

        assert_eq!(step_repeater(&mut rep, 0, false), 15);
        assert_eq!(step_repeater(&mut rep, 0, false), 15);
        assert_eq!(step_repeater(&mut rep, 0, false), 0);
        assert!(!rep.output_on);
    }

    #[test]
    fn comparator_compare_and_subtract_modes() {
        assert_eq!(comparator_output(ComparatorMode::Compare, 10, 8, 5), 10);
        assert_eq!(comparator_output(ComparatorMode::Compare, 10, 10, 0), 10);
        assert_eq!(comparator_output(ComparatorMode::Compare, 6, 9, 3), 0);

        assert_eq!(comparator_output(ComparatorMode::Subtract, 12, 5, 7), 5);
        assert_eq!(comparator_output(ComparatorMode::Subtract, 4, 9, 0), 0);
    }

    #[test]
    fn observer_emits_single_tick_pulse_on_neighbor_change() {
        let mut obs = ObserverState::new(BlockStateId::AIR);
        assert_eq!(step_observer(&mut obs, BlockStateId::AIR), 0);
        assert_eq!(step_observer(&mut obs, crate::blocks::STONE), 15);
        assert!(obs.pulse_active);
        assert_eq!(step_observer(&mut obs, crate::blocks::STONE), 0);
        assert!(!obs.pulse_active);
        assert_eq!(step_observer(&mut obs, crate::blocks::DIRT), 15);
    }
}
