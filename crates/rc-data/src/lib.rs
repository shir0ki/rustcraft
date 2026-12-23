//! Version-maintainable Minecraft Java Edition static game data.
//!
//! Keeping version-specific block hardness, loot drops, item catalogs,
//! 2x2 / 3x3 crafting recipes, furnace smelting tables, default
//! dynamic-registry fallbacks, `sounds.json` routing, and biome colormaps
//! in this dedicated crate isolates Minecraft version updates from the core engine crates.

pub mod biomes;
pub mod blocks;
pub mod colormap;
pub mod items;
pub mod pbr;
pub mod recipes;
pub mod registries;
pub mod resource_pack;
pub mod shader_pack_meta;
pub mod smithing;
pub mod sounds;

/// Target vanilla Java Edition data version & default protocol version.
pub const VANILLA_VERSION: &str = "26.4.1";
pub const DEFAULT_PROTOCOL_VERSION: i32 = 779;
