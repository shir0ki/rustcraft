//! 1:1 Vanilla Redstone Signal Propagation (`0..=15` BFS solver).
//!
//! Computes exact Manhattan-attenuated signal strength across Redstone Dust,
//! Redstone Torches, toggleable Levers, Redstone Lamps (off <-> lit emission 15),
//! and Oak Doors (closed <-> open).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::{BlockStateId, World};

/// Bootstrap block IDs for Redstone components (synchronized with `rc_data::blocks`).
pub const REDSTONE_TORCH: BlockStateId = BlockStateId(25);
pub const REDSTONE_WIRE: BlockStateId = BlockStateId(26);
pub const REDSTONE_LAMP_OFF: BlockStateId = BlockStateId(27);
pub const REDSTONE_LAMP_ON: BlockStateId = BlockStateId(28);
pub const LEVER_OFF: BlockStateId = BlockStateId(29);
pub const LEVER_ON: BlockStateId = BlockStateId(30);
pub const RED_BED: BlockStateId = BlockStateId(31);
pub const OAK_DOOR_CLOSED: BlockStateId = BlockStateId(32);
pub const OAK_DOOR_OPEN: BlockStateId = BlockStateId(33);
pub const REDSTONE_REPEATER_OFF: BlockStateId = BlockStateId(39);
pub const REDSTONE_REPEATER_ON: BlockStateId = BlockStateId(40);
pub const PISTON_OFF: BlockStateId = BlockStateId(41);
pub const PISTON_EXTENDED: BlockStateId = BlockStateId(42);

const NEIGHBORS_6: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

/// Tracks live redstone signal levels (`0..=15`) and updates lamps/doors
/// whenever a redstone component is placed, broken, or toggled.
#[derive(Default, Debug)]
pub struct RedstoneNetwork {
    /// Block coordinate -> current signal strength (`1..=15`).
    power: HashMap<[i32; 3], u8>,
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
        NEIGHBORS_6.iter().any(|[dx, dy, dz]| {
            self.power_at([pos[0] + dx, pos[1] + dy, pos[2] + dz]) > 0
        })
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
    pub fn propagate_around(&mut self, world: &mut World, origin: [i32; 3], radius: i32) -> Vec<[i32; 3]> {
        let r = radius.clamp(4, 24);
        let min_x = origin[0] - r;
        let max_x = origin[0] + r;
        let min_y = origin[1] - r;
        let max_y = origin[1] + r;
        let min_z = origin[2] - r;
        let max_z = origin[2] + r;

        // 1. Clear cached power inside the recomputation window and collect sources/receivers.
        self.power.retain(|p, _| {
            p[0] < min_x || p[0] > max_x || p[1] < min_y || p[1] > max_y || p[2] < min_z || p[2] > max_z
        });

        let mut queue: VecDeque<([i32; 3], u8)> = VecDeque::new();
        let mut receivers: HashSet<[i32; 3]> = HashSet::new();

        for x in min_x..=max_x {
            for y in min_y..=max_y {
                for z in min_z..=max_z {
                    let b = world.get_block(x, y, z);
                    match b {
                        REDSTONE_TORCH | LEVER_ON => {
                            self.power.insert([x, y, z], 15);
                            queue.push_back(([x, y, z], 15));
                        }
                        REDSTONE_LAMP_OFF
                        | REDSTONE_LAMP_ON
                        | OAK_DOOR_CLOSED
                        | OAK_DOOR_OPEN
                        | REDSTONE_REPEATER_OFF
                        | REDSTONE_REPEATER_ON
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
                if np[0] < min_x || np[0] > max_x || np[1] < min_y || np[1] > max_y || np[2] < min_z || np[2] > max_z {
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
                    // Vanilla Repeater regenerates any incoming signal back to 15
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
                    if np[0] < min_x || np[0] > max_x || np[1] < min_y || np[1] > max_y || np[2] < min_z || np[2] > max_z {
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
                (REDSTONE_REPEATER_OFF, true) => Some(REDSTONE_REPEATER_ON),
                (REDSTONE_REPEATER_ON, false) => Some(REDSTONE_REPEATER_OFF),
                (PISTON_OFF, true) => {
                    let Some(above_y) = pos[1].checked_add(1) else {
                        continue;
                    };
                    let Some(above2_y) = pos[1].checked_add(2) else {
                        continue;
                    };
                    if above_y >= -64 && above_y <= 319 && above2_y <= 319 {
                        let above = world.get_block(pos[0], above_y, pos[2]);
                        let above2 = world.get_block(pos[0], above2_y, pos[2]);
                        if above == BlockStateId::AIR {
                            Some(PISTON_EXTENDED)
                        } else if !matches!(above.0, 11 | 34 | 35 | 38)
                            && above != PISTON_EXTENDED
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
        for x in 1..=10 { world.set_block(x, 64, 0, REDSTONE_WIRE); }
        world.set_block(11, 64, 0, REDSTONE_REPEATER_OFF);
        world.set_block(12, 64, 0, REDSTONE_WIRE);
        world.set_block(13, 64, 0, PISTON_OFF);
        world.set_block(13, 65, 0, BlockStateId(1)); // Stone above piston
        let mut net = RedstoneNetwork::new();
        net.propagate_around(&mut world, [7, 64, 0], 16);
        assert_eq!(net.power_at([11, 64, 0]), 15);
        assert_eq!(net.power_at([12, 64, 0]), 14);
        assert_eq!(world.get_block(11, 64, 0), REDSTONE_REPEATER_ON);
        assert_eq!(world.get_block(13, 64, 0), PISTON_EXTENDED);
        assert_eq!(world.get_block(13, 66, 0), BlockStateId(1));
    }
}
