//! Vanilla block IDs (bootstrap subset), mining hardness, preferred tools,
//! light emission levels, and survival block drops.

use rc_world::BlockStateId;

pub use rc_world::blocks::*;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ToolKind {
    Hand,
    Pickaxe,
    Axe,
    Shovel,
    Sword,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum ToolTier {
    None = 0,
    Wood = 1,
    Stone = 2,
    Iron = 3,
    Diamond = 4,
}

impl ToolTier {
    pub fn speed_multiplier(self) -> f32 {
        match self {
            Self::None => 1.0,
            Self::Wood => 2.0,
            Self::Stone => 4.0,
            Self::Iron => 6.0,
            Self::Diamond => 8.0,
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub struct BlockMiningProps {
    /// Vanilla hardness (< 0.0 means unbreakable like Bedrock).
    pub hardness: f32,
    pub preferred_tool: ToolKind,
    pub min_tier: ToolTier,
    /// Item ID dropped when mined with a valid tool (None = drops nothing).
    pub drop_item_id: Option<&'static str>,
}

/// 1:1 vanilla hardness, tool affinity, and survival loot drop table.
pub fn mining_props(block: BlockStateId) -> BlockMiningProps {
    match block {
        BEDROCK => BlockMiningProps {
            hardness: -1.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Diamond,
            drop_item_id: None,
        },
        STONE => BlockMiningProps {
            hardness: 1.5,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Wood,
            drop_item_id: Some("cobblestone"),
        },
        COBBLESTONE => BlockMiningProps {
            hardness: 2.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Wood,
            drop_item_id: Some("cobblestone"),
        },
        BRICKS => BlockMiningProps {
            hardness: 2.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Wood,
            drop_item_id: Some("bricks"),
        },
        FURNACE => BlockMiningProps {
            hardness: 3.5,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Wood,
            drop_item_id: Some("furnace"),
        },
        COAL_ORE => BlockMiningProps {
            hardness: 3.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Wood,
            drop_item_id: Some("coal"),
        },
        IRON_ORE => BlockMiningProps {
            hardness: 3.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Stone,
            drop_item_id: Some("raw_iron"),
        },
        GOLD_ORE => BlockMiningProps {
            hardness: 3.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Iron,
            drop_item_id: Some("raw_gold"),
        },
        DIAMOND_ORE => BlockMiningProps {
            hardness: 3.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Iron,
            drop_item_id: Some("diamond"),
        },
        DIRT => BlockMiningProps {
            hardness: 0.5,
            preferred_tool: ToolKind::Shovel,
            min_tier: ToolTier::None,
            drop_item_id: Some("dirt"),
        },
        GRASS => BlockMiningProps {
            hardness: 0.6,
            preferred_tool: ToolKind::Shovel,
            min_tier: ToolTier::None,
            drop_item_id: Some("dirt"),
        },
        SAND => BlockMiningProps {
            hardness: 0.5,
            preferred_tool: ToolKind::Shovel,
            min_tier: ToolTier::None,
            drop_item_id: Some("sand"),
        },
        OAK_LOG => BlockMiningProps {
            hardness: 2.0,
            preferred_tool: ToolKind::Axe,
            min_tier: ToolTier::None,
            drop_item_id: Some("oak_log"),
        },
        OAK_PLANKS => BlockMiningProps {
            hardness: 2.0,
            preferred_tool: ToolKind::Axe,
            min_tier: ToolTier::None,
            drop_item_id: Some("oak_planks"),
        },
        OAK_SLAB => BlockMiningProps {
            hardness: 2.0,
            preferred_tool: ToolKind::Axe,
            min_tier: ToolTier::None,
            drop_item_id: Some("oak_slab"),
        },
        CRAFTING_TABLE => BlockMiningProps {
            hardness: 2.5,
            preferred_tool: ToolKind::Axe,
            min_tier: ToolTier::None,
            drop_item_id: Some("crafting_table"),
        },
        CHEST => BlockMiningProps {
            hardness: 2.5,
            preferred_tool: ToolKind::Axe,
            min_tier: ToolTier::None,
            drop_item_id: Some("chest"),
        },
        OAK_LEAVES => BlockMiningProps {
            hardness: 0.2,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: None,
        },
        GLASS => BlockMiningProps {
            hardness: 0.3,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: None,
        },
        GLOWSTONE => BlockMiningProps {
            hardness: 0.3,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("glowstone"),
        },
        TORCH => BlockMiningProps {
            hardness: 0.0,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("torch"),
        },
        TALL_GRASS => BlockMiningProps {
            hardness: 0.0,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: None,
        },
        POPPY => BlockMiningProps {
            hardness: 0.0,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("poppy"),
        },
        REDSTONE_TORCH => BlockMiningProps {
            hardness: 0.0,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("redstone_torch"),
        },
        REDSTONE_WIRE => BlockMiningProps {
            hardness: 0.0,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("redstone"),
        },
        REDSTONE_LAMP_OFF | REDSTONE_LAMP_ON => BlockMiningProps {
            hardness: 0.3,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("redstone_lamp"),
        },
        LEVER_OFF | LEVER_ON => BlockMiningProps {
            hardness: 0.5,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("lever"),
        },
        RED_BED => BlockMiningProps {
            hardness: 0.2,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("red_bed"),
        },
        OAK_DOOR_CLOSED | OAK_DOOR_OPEN => BlockMiningProps {
            hardness: 3.0,
            preferred_tool: ToolKind::Axe,
            min_tier: ToolTier::None,
            drop_item_id: Some("oak_door"),
        },
        OBSIDIAN => BlockMiningProps {
            hardness: 50.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Diamond,
            drop_item_id: Some("obsidian"),
        },
        NETHER_PORTAL => BlockMiningProps {
            hardness: -1.0,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::Diamond,
            drop_item_id: None,
        },
        NETHERRACK => BlockMiningProps {
            hardness: 0.4,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Wood,
            drop_item_id: Some("netherrack"),
        },
        SOUL_SAND => BlockMiningProps {
            hardness: 0.5,
            preferred_tool: ToolKind::Shovel,
            min_tier: ToolTier::None,
            drop_item_id: Some("soul_sand"),
        },
        ENCHANTING_TABLE => BlockMiningProps {
            hardness: 5.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Wood,
            drop_item_id: Some("enchanting_table"),
        },
        REDSTONE_REPEATER_OFF | REDSTONE_REPEATER_ON => BlockMiningProps {
            hardness: 0.0,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("redstone_repeater"),
        },
        PISTON_OFF | PISTON_EXTENDED => BlockMiningProps {
            hardness: 1.5,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::None,
            drop_item_id: Some("piston"),
        },
        END_STONE => BlockMiningProps {
            hardness: 3.0,
            preferred_tool: ToolKind::Pickaxe,
            min_tier: ToolTier::Wood,
            drop_item_id: Some("end_stone"),
        },
        _ => BlockMiningProps {
            hardness: 1.0,
            preferred_tool: ToolKind::Hand,
            min_tier: ToolTier::None,
            drop_item_id: Some("stone"),
        },
    }
}

/// Compute exact 1:1 Minecraft break duration in seconds.
/// Returns `None` if the block is unbreakable (e.g. Bedrock).
pub fn break_duration_secs(
    block: BlockStateId,
    held_tool: ToolKind,
    held_tier: ToolTier,
    has_haste: bool,
    underwater: bool,
) -> Option<f32> {
    let props = mining_props(block);
    if props.hardness < 0.0 {
        return None;
    }
    if props.hardness <= 0.001 {
        return Some(0.0);
    }
    let can_harvest = props.min_tier == ToolTier::None
        || (held_tool == props.preferred_tool && held_tier >= props.min_tier);
    let mut speed = if held_tool == props.preferred_tool && held_tool != ToolKind::Hand {
        held_tier.speed_multiplier()
    } else {
        1.0
    };
    if has_haste {
        speed *= 1.4;
    }
    if underwater {
        speed *= 0.25;
    }
    let mult = if can_harvest { 1.5 } else { 5.0 };
    Some((props.hardness * mult / speed).max(0.05))
}

/// Returns whether the held tool is allowed to harvest drops from `block`.
pub fn can_harvest_drop(block: BlockStateId, held_tool: ToolKind, held_tier: ToolTier) -> bool {
    let props = mining_props(block);
    props.min_tier == ToolTier::None
        || (held_tool == props.preferred_tool && held_tier >= props.min_tier)
}

#[cfg(test)]
mod integrity_tests {
    use super::*;
    use crate::items::{ItemAction, build_vanilla_item_catalog};
    use rc_world::BlockRegistry;

    #[test]
    fn items_blocks_and_drops_stay_strictly_synchronized() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let catalog = build_vanilla_item_catalog();

        // 1. Every PlaceBlock item points to a valid non-air canonical block in BlockRegistry
        for item in &catalog {
            if let ItemAction::PlaceBlock(block_id) = item.action {
                assert!(
                    (block_id.0 as usize) < reg.len() && block_id != AIR,
                    "Item '{}' places invalid block {:?}",
                    item.id,
                    block_id
                );
                assert_eq!(
                    reg.canonical_state(block_id),
                    block_id,
                    "Item '{}' places non-canonical state {:?}",
                    item.id,
                    block_id
                );
            }
        }

        // 2. Every mining_props drop_item_id exists in the item catalog
        for id in 1u32..(reg.len() as u32) {
            let props = mining_props(BlockStateId(id));
            if let Some(drop_id) = props.drop_item_id {
                assert!(
                    catalog.iter().any(|it| it.id == drop_id),
                    "Block {:?} ({}) drops unknown item '{}'",
                    BlockStateId(id),
                    reg.get(BlockStateId(id)).name,
                    drop_id
                );
            }
        }
    }
}
