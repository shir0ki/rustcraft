//! Version-maintainable Minecraft Java Edition static game data.
//!
//! Keeping version-specific block hardness, loot drops, item catalogs,
//! 2x2 / 3x3 crafting recipes, and furnace smelting tables in this dedicated
//! crate isolates Minecraft version updates from the core engine crates.

pub mod biomes;
pub mod blocks;
pub mod items;
pub mod recipes;
pub mod smithing;

/// Target vanilla Java Edition data version & default protocol version.
pub const VANILLA_VERSION: &str = "26.4.1";
pub const DEFAULT_PROTOCOL_VERSION: i32 = 779;
