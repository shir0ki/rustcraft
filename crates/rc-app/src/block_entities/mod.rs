//! Vanilla Block Entities subsystem:
//! - Animated Chests (smooth 0° -> 90° cubic ease-out lid hinge when opened/closed)
//! - Enchanting Tables (floating, bobbing, player-tracking open spellbook)
//! - Standing Signs (3D wooden post + plaque + 4-line text lines)
//! - Lit Furnaces & Torches (ambient flame, smoke & enchanting glyph emitters)

mod parsers;
mod store;
#[cfg(test)]
mod tests;

pub use parsers::{ChestJoin, ChestVariant, DyeColor, FurnaceVariant, HeadKind, sign_ink_rgb};
pub use store::{
    BannerCompositeSpec, BlockEntityRenderInfo, BlockEntityStore, CommandBlockData,
    StructureBlockData,
};
