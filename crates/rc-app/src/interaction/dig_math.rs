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
    seq: rc_proto::SequenceCounter,
    pending: std::collections::VecDeque<(i32, [i32; 3], BlockStateId)>,
}

impl BlockPredictionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, pos: [i32; 3], prev_state: BlockStateId) -> i32 {
        let s = self.seq.next();
        self.pending.push_back((s, pos, prev_state));
        while self.pending.len() > 256 {
            self.pending.pop_front();
        }
        s
    }

    pub fn confirm_server_block(&mut self, pos: [i32; 3]) {
        self.pending.retain(|&(_, p, _)| p != pos);
    }

    pub fn ack_up_to(&mut self, sequence: i32) {
        while let Some(&(s, _, _)) = self.pending.front() {
            if s <= sequence {
                self.pending.pop_front();
            } else {
                break;
            }
        }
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
