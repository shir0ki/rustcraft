//! Dynamic world ambient particle emitters extracted from `App::update`:
//! - Torches (flame sparks & wisps)
//! - Campfires / Soul Campfires (tall rising smoke plumes)
//! - 26.4.1 Sulfur Hot Springs (rising white steam wisps above water adjacent to sulfur/cinnabar)
//! - Overhead canopies (drifting autumn poplar, cherry blossom, and pale oak leaves)

use glam::Vec3;
use rc_world::{blocks::TORCH, BlockRegistry, BlockShape, BlockStateId, World};

use crate::particles::ParticleStore;

pub fn step_nearby_ambient_fx(
    world: &World,
    registry: &BlockRegistry,
    player_pos: Vec3,
    particles: &mut ParticleStore,
    holding_barrier: bool,
) {
    let px = player_pos.x.floor() as i32;
    let py = player_pos.y.floor() as i32;
    let pz = player_pos.z.floor() as i32;
    let tick_hash = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_millis() / 180) as i32)
        .unwrap_or(0);

    let mut torch_spawned = 0u8;
    let mut campfire_spawned = 0u8;
    let mut leaf_spawned = 0u8;
    let mut steam_spawned = 0u8;

    for dx in -6..=6 {
        for dy in -3..=6 {
            for dz in -6..=6 {
                let bx = px + dx;
                let by = py + dy;
                let bz = pz + dz;
                let blk = world.get_block(bx, by, bz);
                if blk == BlockStateId::AIR {
                    continue;
                }
                let props = registry.get(blk);
                let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);

                if (blk == TORCH || matches!(short, "torch" | "wall_torch" | "copper_torch" | "copper_wall_torch" | "soul_torch" | "soul_wall_torch"))
                    && torch_spawned < 3
                {
                    particles.spawn_flame_smoke(
                        Vec3::new(bx as f32 + 0.5, by as f32 + 0.72, bz as f32 + 0.5),
                        short.starts_with("soul_"),
                    );
                    torch_spawned += 1;
                } else if short == "firefly_bush" && leaf_spawned < 2 && ((bx * 19 + bz * 23 + tick_hash) & 0x1F) == 0 {
                    // 1.21.5 Spring to Life: glowing yellow-green drifting firefly wisps around Firefly Bush
                    particles.spawn_ambient_leaf(
                        Vec3::new(bx as f32 + 0.5, by as f32 + 0.85, bz as f32 + 0.5),
                        [0.92, 0.98, 0.34],
                    );
                    leaf_spawned += 1;
                } else if matches!(short, "campfire" | "soul_campfire") && campfire_spawned < 2 {
                    particles.spawn_campfire_smoke(
                        Vec3::new(bx as f32 + 0.5, by as f32 + 0.65, bz as f32 + 0.5),
                        short == "soul_campfire",
                    );
                    campfire_spawned += 1;
                } else if dy >= 1
                    && leaf_spawned < 2
                    && ((bx * 31 + by * 17 + bz * 13 + tick_hash) & 0x3F) == 0
                {
                    let leaf_color = match short {
                        "yellow_poplar_leaves" => Some([0.96, 0.78, 0.16]),
                        "orange_poplar_leaves" => Some([0.92, 0.48, 0.12]),
                        "red_poplar_leaves" => Some([0.82, 0.18, 0.12]),
                        "cherry_leaves" => Some([0.96, 0.72, 0.82]),
                        "pale_oak_leaves" => Some([0.62, 0.66, 0.64]),
                        "oak_leaves" | "dark_oak_leaves" | "jungle_leaves" | "mangrove_leaves" | "azalea_leaves" | "flowering_azalea_leaves" => Some([0.32, 0.56, 0.22]),
                        "birch_leaves" => Some([0.46, 0.66, 0.30]),
                        "spruce_leaves" => Some([0.24, 0.42, 0.26]),
                        "acacia_leaves" => Some([0.52, 0.60, 0.24]),
                        "crimson_wart_block" => Some([0.74, 0.14, 0.22]),
                        "warped_wart_block" => Some([0.12, 0.68, 0.64]),
                        s if s.ends_with("_leaves") => Some([0.34, 0.58, 0.24]),
                        _ => None,
                    };
                    if let Some(col) = leaf_color {
                        let below = world.get_block(bx, by - 1, bz);
                        if below == BlockStateId::AIR || registry.get(below).shape == BlockShape::Empty {
                            particles.spawn_ambient_leaf(Vec3::new(bx as f32, by as f32, bz as f32), col);
                            leaf_spawned += 1;
                        }
                    }
                } else if matches!(short, "beehive" | "bee_nest")
                    && leaf_spawned < 2
                    && ((bx * 29 + by * 13 + bz * 17 + tick_hash) & 0x3F) == 0
                {
                    // 1.15 Buzzy Bees: golden honey droplets dripping under beehives & bee nests
                    let below = world.get_block(bx, by - 1, bz);
                    if below == BlockStateId::AIR || registry.get(below).shape == BlockShape::Empty {
                        particles.spawn_honey_drip(Vec3::new(bx as f32, by as f32, bz as f32));
                        leaf_spawned += 1;
                    }
                } else if props.is_water
                    && steam_spawned < 2
                    && ((bx * 23 + by * 11 + bz * 29 + tick_hash) & 0x3F) == 0
                {
                    let below = world.get_block(bx, by - 1, bz);
                    let below_name = registry.get(below).name.as_ref();
                    if below_name.contains("soul_sand") {
                        // 1.13 Update Aquatic: upward Soul Sand bubble column
                        particles.spawn_bubble_column(Vec3::new(bx as f32, by as f32, bz as f32), true);
                        steam_spawned += 1;
                    } else if below_name.contains("magma") {
                        // 1.13 Update Aquatic: downward Magma Block bubble column
                        particles.spawn_bubble_column(Vec3::new(bx as f32, by as f32, bz as f32), false);
                        steam_spawned += 1;
                    } else if below_name.contains("sulfur") || below_name.contains("cinnabar") {
                        let above = world.get_block(bx, by + 1, bz);
                        if above == BlockStateId::AIR || registry.get(above).shape == BlockShape::Empty {
                            particles.spawn_steam_wisp(Vec3::new(bx as f32, by as f32, bz as f32));
                            steam_spawned += 1;
                        }
                    }
                } else if holding_barrier && short == "barrier" && ((bx * 19 + by * 7 + bz * 13 + tick_hash) & 0x07) == 0 {
                    // 1.8 Vanilla Barrier: reveal nearby barrier blocks with red marker particles when holding a Barrier
                    particles.spawn_barrier_marker(Vec3::new(bx as f32, by as f32, bz as f32));
                } else if matches!(short, "crying_obsidian" | "respawn_anchor")
                    && leaf_spawned < 2
                    && ((bx * 41 + by * 11 + bz * 19 + tick_hash) & 0x3F) == 0
                {
                    // 1.16 Nether Update: glowing purple obsidian tear particles
                    particles.spawn_obsidian_tear(Vec3::new(bx as f32, by as f32, bz as f32));
                    leaf_spawned += 1;
                } else if matches!(short, "crimson_nylium" | "warped_nylium" | "basalt")
                    && leaf_spawned < 2
                    && ((bx * 43 + by * 13 + bz * 29 + tick_hash) & 0x7F) == 0
                {
                    // 1.16 Nether Update: crimson/warped forest spores & basalt delta white ash
                    let kind = match short {
                        "crimson_nylium" => 0,
                        "warped_nylium" => 1,
                        _ => 2,
                    };
                    particles.spawn_nether_ambient(Vec3::new(bx as f32, by as f32, bz as f32), kind);
                    leaf_spawned += 1;
                } else if props.solid
                    && dy >= 1
                    && leaf_spawned < 2
                    && ((bx * 37 + by * 19 + bz * 23 + tick_hash) & 0x7F) == 0
                {
                    // 1.0.0 Vanilla 1-block ceiling water/lava drip particles
                    let below = world.get_block(bx, by - 1, bz);
                    if below == BlockStateId::AIR || registry.get(below).shape == BlockShape::Empty {
                        let above = world.get_block(bx, by + 1, bz);
                        let above_props = registry.get(above);
                        let above_short = above_props.name.strip_prefix("minecraft:").unwrap_or(&above_props.name);
                        if above_props.is_water || above_short == "lava" {
                            particles.spawn_ceiling_drip(Vec3::new(bx as f32, by as f32, bz as f32), above_short == "lava");
                            leaf_spawned += 1;
                        }
                    }
                }
            }
            if torch_spawned >= 3 && campfire_spawned >= 2 && leaf_spawned >= 2 && steam_spawned >= 2 {
                return;
            }
        }
    }
}
