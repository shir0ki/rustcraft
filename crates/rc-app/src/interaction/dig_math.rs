//! Mining progress math, prediction tracking, and workstation screen mapping.

use super::*;

/// N19 (v188): Player mining state passed to `calc_dig_progress_per_tick`.
/// `tool_tier`: `0=Hand, 1=Wood, 2=Stone, 3=Iron, 4=Diamond, 5=Netherite, 6=Gold`.
#[derive(Copy, Clone, Debug)]
pub struct DigContext {
    pub tool_kind: rc_world::DigToolKind,
    pub tool_tier: u8,
    pub efficiency_level: u8,
    pub haste_level: u8,
    pub mining_fatigue_level: u8,
    pub in_water: bool,
    pub has_aqua_affinity: bool,
    pub on_ground: bool,
}

impl Default for DigContext {
    fn default() -> Self {
        Self {
            tool_kind: rc_world::DigToolKind::Hand,
            tool_tier: 0,
            efficiency_level: 0,
            haste_level: 0,
            mining_fatigue_level: 0,
            in_water: false,
            has_aqua_affinity: false,
            on_ground: true,
        }
    }
}

/// N19 (v188): Exact Mojang `BlockBehaviour::getDestroyProgress` per-tick mining progress formula.
pub fn calc_dig_progress_per_tick(spec: rc_world::BlockDigSpec, ctx: DigContext) -> f32 {
    if spec.hardness < 0.0 {
        return 0.0;
    }
    if spec.hardness == 0.0 {
        return 1.0;
    }
    let effective_tier = if ctx.tool_tier == 6 { 1 } else { ctx.tool_tier }; // Gold harvests at Wood tier
    let matches_tool =
        ctx.tool_kind != rc_world::DigToolKind::Hand && ctx.tool_kind == spec.preferred_tool;
    let can_harvest =
        !spec.requires_correct_tool_for_drops || (matches_tool && effective_tier >= spec.min_tier);
    let divisor = if can_harvest { 30.0 } else { 100.0 };

    let mut speed = if matches_tool {
        match ctx.tool_tier {
            1 => 2.0,  // Wood
            2 => 4.0,  // Stone
            3 => 6.0,  // Iron
            4 => 8.0,  // Diamond
            5 => 9.0,  // Netherite
            6 => 12.0, // Gold
            _ => 1.0,
        }
    } else {
        1.0
    };
    if ctx.efficiency_level > 0 && speed > 1.0 {
        let lvl = ctx.efficiency_level as f32;
        speed += lvl * lvl + 1.0;
    }
    if ctx.haste_level > 0 {
        speed *= 1.0 + 0.2 * ctx.haste_level as f32;
    }
    if ctx.mining_fatigue_level > 0 {
        speed *= 0.3_f32.powi(ctx.mining_fatigue_level.min(4) as i32);
    }
    if ctx.in_water && !ctx.has_aqua_affinity {
        speed *= 0.2;
    }
    if !ctx.on_ground {
        speed *= 0.2;
    }
    speed / spec.hardness / divisor
}

/// N19 (v188): Tracks client-predicted block edits keyed by `SequenceCounter` for `BlockChangedAck` reconciliation.
#[derive(Default, Debug)]
pub struct BlockPredictionTracker {
    pending: std::collections::VecDeque<(i32, [i32; 3], BlockStateId)>,
}

impl BlockPredictionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a client-predicted block mutation keyed by the exact wire sequence ID sent to the server.
    pub fn record_with_seq(&mut self, seq: i32, pos: [i32; 3], prev_state: BlockStateId) {
        self.pending.push_back((seq, pos, prev_state));
        while self.pending.len() > 256 {
            self.pending.pop_front();
        }
    }

    pub fn confirm_server_block(&mut self, pos: [i32; 3]) {
        self.pending.retain(|&(_, p, _)| p != pos);
    }

    pub fn ack_up_to(&mut self, sequence: i32) -> Vec<([i32; 3], BlockStateId)> {
        let mut unconfirmed = Vec::new();
        while let Some(&(s, _, _)) = self.pending.front() {
            if sequence.wrapping_sub(s) >= 0 {
                if let Some((_, pos, prev_state)) = self.pending.pop_front() {
                    unconfirmed.push((pos, prev_state));
                }
            } else {
                break;
            }
        }
        unconfirmed
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

/// Map a canonical Minecraft block identifier (with or without `minecraft:` prefix)
/// to its Vanilla workstation `ScreenState`, if any.
pub fn workstation_screen_for_block_name(name: &str) -> Option<ScreenState> {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    match bare {
        "crafting_table" => Some(ScreenState::CraftingTable),
        "furnace" | "blast_furnace" | "smoker" => Some(ScreenState::Furnace),
        "chest" | "trapped_chest" | "ender_chest" | "barrel" => Some(ScreenState::Chest),
        b if b.ends_with("copper_chest") => Some(ScreenState::Chest),
        "anvil" | "chipped_anvil" | "damaged_anvil" => Some(ScreenState::Anvil),
        "enchanting_table" => Some(ScreenState::EnchantingTable),
        "stonecutter" => Some(ScreenState::Stonecutter),
        "loom" => Some(ScreenState::Loom),
        "grindstone" => Some(ScreenState::Grindstone),
        "cartography_table" => Some(ScreenState::CartographyTable),
        "beacon" => Some(ScreenState::Beacon),
        "crafter" => Some(ScreenState::Crafter),
        "smithing_table" => Some(ScreenState::SmithingTable),
        "brewing_stand" => Some(ScreenState::BrewingStand),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_prediction_tracker_rolls_back_unconfirmed_and_keeps_confirmed() {
        let mut tracker = BlockPredictionTracker::new();
        let (s1, s2, s3) = (1, 2, 3);
        tracker.record_with_seq(s1, [10, 64, 10], BlockStateId(1)); // confirmed by server
        tracker.record_with_seq(s2, [11, 64, 10], BlockStateId(2)); // rejected/unconfirmed -> rollback
        tracker.record_with_seq(s3, [12, 64, 10], BlockStateId(3)); // future sequence -> keep pending

        tracker.confirm_server_block([10, 64, 10]);
        let rolled_back = tracker.ack_up_to(s2);
        assert!(s1 < s2);
        assert_eq!(rolled_back, vec![([11, 64, 10], BlockStateId(2))]);
        // Subsequent ack up to s2 yields nothing; s3 remains pending until acked
        assert!(tracker.ack_up_to(s2).is_empty());
        assert_eq!(tracker.ack_up_to(s2 + 1), vec![([12, 64, 10], BlockStateId(3))]);
    }

    #[test]
    fn ack_up_to_handles_i32_wraparound() {
        let mut q = BlockPredictionTracker::default();
        q.pending.push_back((i32::MAX - 1, [0, 64, 0], BlockStateId(1)));
        q.pending.push_back((i32::MAX, [1, 64, 0], BlockStateId(1)));
        q.pending.push_back((i32::MIN + 5, [2, 64, 0], BlockStateId(1)));
        let _ = q.ack_up_to(i32::MIN); // wrapped past MAX, should ack MAX-1 and MAX, keep MIN+5
        assert_eq!(q.pending.len(), 1);
        assert_eq!(q.pending.front().unwrap().0, i32::MIN + 5);
    }

    #[test]
    fn block_prediction_tracker_record_with_seq_aligns_wire_ack() {
        let mut tracker = BlockPredictionTracker::new();
        tracker.record_with_seq(10, [1, 64, 1], BlockStateId(5));
        tracker.record_with_seq(12, [2, 64, 1], BlockStateId(6));
        tracker.confirm_server_block([1, 64, 1]);
        let rolled = tracker.ack_up_to(11);
        assert!(rolled.is_empty());
        let rolled2 = tracker.ack_up_to(12);
        assert_eq!(rolled2, vec![([2, 64, 1], BlockStateId(6))]);
    }
}
