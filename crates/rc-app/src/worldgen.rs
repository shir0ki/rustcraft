//! Procedural world generator: rolling hills, beaches, water, caves, multi-block ore veins,
//! biome-specific Oak & Taiga Pine trees, Desert oasis wells, meadow foliage/flowers,
//! and a torch-lit starter cottage with crafting table, furnace, chest, and glowstone near spawn.

use rc_data::biomes::{BiomeKind, sample_biome};
pub use rc_data::blocks::{
    BEDROCK, BRICKS, CHEST, COAL_ORE, COBBLESTONE, CRAFTING_TABLE, DIAMOND_ORE, DIRT,
    ENCHANTING_TABLE, END_STONE, FURNACE, GLASS, GLOWSTONE, GOLD_ORE, GRASS, IRON_ORE,
    NETHER_PORTAL, NETHERRACK, OAK_LEAVES, OAK_LOG, OAK_PLANKS, OAK_SLAB, OBSIDIAN, POPPY, SAND,
    SOUL_SAND, STONE, TALL_GRASS, TORCH, WATER,
};
use rc_world::{BlockStateId, World};

pub const CHUNK_RADIUS: i32 = 5; // 11x11 chunks = 176x176 blocks
pub const OVERWORLD_Y_SHIFT: i32 = 53; // Align sea_level to Vanilla Overworld Y=62
pub const MAX_SECTION_Y: i32 = 5; // 96 blocks vertical span (y = 0..95)

/// Deterministic integer hash returning `0..=255`.
#[inline]
fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut n = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add((z as u32).wrapping_mul(2_147_483_647))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    (n ^ (n >> 16)) & 0xFF
}

#[inline]
fn surface_height(x: i32, z: i32) -> i32 {
    let fx = x as f32;
    let fz = z as f32;
    let h =
        ((fx * 0.065).sin() * (fz * 0.06).cos()) * 8.0 + (fx * 0.16 + fz * 0.12).sin() * 2.8 + 12.0;
    // Keep spawn meadow gently flattened around (0, 0).
    let d = ((fx * fx + fz * fz).sqrt() / 14.0).clamp(0.0, 1.0);
    let blended = 13.0 * (1.0 - d) + h * d + OVERWORLD_Y_SHIFT as f32;
    blended.round().clamp(56.0, 87.0) as i32
}

pub fn generate_world() -> World {
    let mut world = World::new();
    let sea_level = 9 + OVERWORLD_Y_SHIFT;
    let min = -CHUNK_RADIUS * 16;
    let max = (CHUNK_RADIUS + 1) * 16;

    for z in min..max {
        for x in min..max {
            let top_y = surface_height(x, z);
            let biome_kind = sample_biome(x, z, top_y, sea_level);
            let biome = biome_kind.def();
            world.set_block(x, 0, z, BEDROCK);

            for y in 1..=top_y {
                let far_from_spawn = x * x + z * z > 12 * 12;
                if far_from_spawn && y >= 2 && y < top_y - 3 {
                    let c = ((x as f32 * 0.14).sin()
                        + (y as f32 * 0.22).cos()
                        + (z as f32 * 0.14).sin())
                    .abs();
                    if c < 0.34 {
                        continue;
                    }
                }

                let block = if y == top_y {
                    if top_y <= sea_level + 1 {
                        SAND
                    } else {
                        biome.surface_block
                    }
                } else if y >= top_y - 2 {
                    if top_y <= sea_level + 1 {
                        SAND
                    } else {
                        biome.subsurface_block
                    }
                } else {
                    STONE
                };
                world.set_block(x, y, z, block);
            }

            if top_y < sea_level {
                for y in (top_y + 1)..=sea_level {
                    world.set_block(x, y, z, WATER);
                }
            }

            let near_spawn = x.abs() < 11 && z.abs() < 11;
            if !near_spawn
                && top_y > sea_level + 2
                && biome.tree_stride > 0
                && x.rem_euclid(biome.tree_stride) == 3
                && z.rem_euclid(biome.tree_stride) == 3
            {
                if biome_kind == BiomeKind::Taiga {
                    place_pine_tree(&mut world, x, top_y, z);
                } else {
                    place_oak_tree(&mut world, x, top_y, z);
                }
            } else if !near_spawn
                && biome_kind == BiomeKind::Desert
                && top_y > sea_level + 2
                && x.rem_euclid(29) == 7
                && z.rem_euclid(29) == 7
            {
                place_desert_well(&mut world, x, top_y, z);
            } else if top_y > sea_level + 1
                && biome.grass_threshold > 0
                && (x.abs() > 3 || z.abs() > 3)
            {
                let f = hash3(x, top_y, z, 31);
                if f < biome.grass_threshold {
                    world.set_block(x, top_y + 1, z, TALL_GRASS);
                } else if biome.flower_chance && f == 24 {
                    world.set_block(x, top_y + 1, z, POPPY);
                }
            }
        }
    }

    // Carve natural 3-5 block Vanilla ore veins inside stone strata
    place_ore_veins(&mut world, min, max);

    let cottage_y = 13 + OVERWORLD_Y_SHIFT;
    build_starter_cottage(&mut world, 6, cottage_y, 2);
    // Warm path torches from spawn toward cottage entrance
    world.set_block(4, cottage_y + 1, 2, TORCH);
    world.set_block(9, cottage_y + 1, 1, TORCH);
    // Lit Obsidian Nether Portal near starter cottage (walk inside to enter The Nether!)
    let px0 = 14;
    let pz = 10;
    let py0 = surface_height(px0 + 1, pz);
    for dx in 0..4 {
        world.set_block(px0 + dx, py0, pz, OBSIDIAN);
        world.set_block(px0 + dx, py0 + 4, pz, OBSIDIAN);
    }
    for dy in 1..4 {
        world.set_block(px0, py0 + dy, pz, OBSIDIAN);
        world.set_block(px0 + 3, py0 + dy, pz, OBSIDIAN);
        world.set_block(px0 + 1, py0 + dy, pz, NETHER_PORTAL);
        world.set_block(px0 + 2, py0 + dy, pz, NETHER_PORTAL);
    }
    // Enchanting Table right outside the cottage
    world.set_block(9, 14 + OVERWORLD_Y_SHIFT, 5, ENCHANTING_TABLE);

    world
}

/// Procedural Nether Dimension generator: Netherrack caverns, hanging Glowstone clusters,
/// Soul Sand valleys, Bedrock roof/floor, and a lit Obsidian return portal at spawn.
pub fn generate_nether_world() -> World {
    let mut world = World::new();
    let min = -3 * 16;
    let max = 4 * 16;

    for z in min..max {
        for x in min..max {
            let fx = x as f32;
            let fz = z as f32;
            let floor_h = (11.0 + (fx * 0.08).sin() * 2.5 + (fz * 0.07).cos() * 2.5)
                .round()
                .clamp(6.0, 17.0) as i32;
            let ceil_h = (33.0 + (fx * 0.06).cos() * 3.0 + (fz * 0.09).sin() * 2.5)
                .round()
                .clamp(28.0, 39.0) as i32;

            world.set_block(x, 0, z, BEDROCK);
            world.set_block(x, 42, z, BEDROCK);

            for y in 1..=floor_h {
                let blk = if y == floor_h && hash3(x, y, z, 77) < 42 {
                    SOUL_SAND
                } else {
                    NETHERRACK
                };
                world.set_block(x, y, z, blk);
            }
            for y in ceil_h..42 {
                world.set_block(x, y, z, NETHERRACK);
            }
            // Hanging Glowstone clusters from the Nether ceiling
            if hash3(x, ceil_h, z, 199) < 8 {
                for dy in 0..3 {
                    world.set_block(x, ceil_h - 1 - dy, z, GLOWSTONE);
                }
            }
        }
    }

    // Flat obsidian arrival pad & return Nether Portal at (0, 13, 0)
    for dx in -3..=3 {
        for dz in -3..=3 {
            world.set_block(dx, 13, dz, OBSIDIAN);
            for dy in 1..=6 {
                world.set_block(dx, 13 + dy, dz, BlockStateId::AIR);
            }
        }
    }
    for dx in 0..4 {
        world.set_block(dx - 1, 13, -3, OBSIDIAN);
        world.set_block(dx - 1, 17, -3, OBSIDIAN);
    }
    for dy in 1..4 {
        world.set_block(-1, 13 + dy, -3, OBSIDIAN);
        world.set_block(2, 13 + dy, -3, OBSIDIAN);
        world.set_block(0, 13 + dy, -3, NETHER_PORTAL);
        world.set_block(1, 13 + dy, -3, NETHER_PORTAL);
    }
    world
}

/// Procedural End Dimension generator: floating End island ringed by towering Obsidian pillars
/// topped with glowing End Crystals, a central Bedrock exit fountain, and an Obsidian arrival pad.
pub fn generate_end_world() -> World {
    let mut world = World::new();
    let radius = 30i32;

    for z in -radius..=radius {
        for x in -radius..=radius {
            let d2 = (x * x + z * z) as f32;
            let dist = d2.sqrt();
            if dist > radius as f32 {
                continue;
            }
            let edge = 1.0 - (dist / radius as f32);
            let hill = ((x as f32 * 0.12).sin() * (z as f32 * 0.12).cos() * 2.2) * edge;
            let top_y = (32.0 + edge * 3.0 + hill).round() as i32;
            let bot_y = (30.0 - edge * 10.0).round() as i32;
            for y in bot_y..=top_y {
                let blk = END_STONE;
                world.set_block(x, y, z, blk);
            }
        }
    }

    // Central Bedrock exit fountain at (0, 35, 10)
    for dx in -2..=2 {
        for dz in -2..=2 {
            if dx * dx + dz * dz <= 5 {
                world.set_block(dx, 35, 10 + dz, BEDROCK);
            }
        }
    }
    for dy in 1..=4 {
        world.set_block(0, 35 + dy, 10, BEDROCK);
    }
    world.set_block(0, 40, 10, TORCH);

    // 8 towering Obsidian pillars with glowing End Crystal beacons around the island
    for i in 0..8 {
        let ang = (i as f32) * std::f32::consts::TAU / 8.0;
        let px = (ang.cos() * 19.0).round() as i32;
        let pz = (ang.sin() * 19.0).round() as i32;
        let pillar_h = 14 + (i % 4) * 3;
        for dy in 0..pillar_h {
            for ox in -1..=1 {
                for oz in -1..=1 {
                    world.set_block(px + ox, 32 + dy, pz + oz, OBSIDIAN);
                }
            }
        }
        world.set_block(px, 32 + pillar_h, pz, BEDROCK);
        world.set_block(px, 33 + pillar_h, pz, GLOWSTONE);
    }

    // Elevated Obsidian arrival platform at (0, 36, 0) overlooking the End island & Obsidian pillars
    for dx in -2..=2 {
        for dz in -2..=2 {
            world.set_block(dx, 36, dz, OBSIDIAN);
            for dy in 1..=6 {
                world.set_block(dx, 36 + dy, dz, BlockStateId::AIR);
            }
        }
    }
    world
}

/// Normalized triangular distribution weight (`0.0..=1.0`) peaking at `peak_y`.
/// Approximates Minecraft 1.18+ ore placement triangles inside this generator's `1..=87` Y span.
#[inline]
fn triangular_ore_weight(y: i32, min_y: i32, peak_y: i32, max_y: i32) -> f32 {
    if y < min_y || y > max_y {
        return 0.0;
    }
    if y == peak_y {
        return 1.0;
    }
    if y < peak_y {
        let span = (peak_y - min_y).max(1) as f32;
        ((y - min_y) as f32 / span).clamp(0.0, 1.0)
    } else {
        let span = (max_y - peak_y).max(1) as f32;
        ((max_y - y) as f32 / span).clamp(0.0, 1.0)
    }
}

fn place_ore_veins(world: &mut World, min: i32, max: i32) {
    const VEIN_OFFSETS: [[i32; 3]; 5] = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 1, 0]];
    for z in (min + 2..max - 2).step_by(4) {
        for x in (min + 2..max - 2).step_by(4) {
            for y in (1..84).step_by(3) {
                let r = hash3(x, y, z, 77);
                let diamond_w = triangular_ore_weight(y, 1, 1, 18);
                let gold_w = triangular_ore_weight(y, 1, 14, 34);
                let iron_w = triangular_ore_weight(y, 8, 28, 60)
                    .max(triangular_ore_weight(y, 50, 68, 84) * 0.75);
                let coal_w = triangular_ore_weight(y, 24, 52, 84);

                let diamond_thr = (diamond_w * 8.0).round() as u32;
                let gold_thr = diamond_thr + (gold_w * 12.0).round() as u32;
                let iron_thr = gold_thr + (iron_w * 20.0).round() as u32;
                let coal_thr = iron_thr + (coal_w * 26.0).round() as u32;

                let ore = if r < diamond_thr {
                    DIAMOND_ORE
                } else if r < gold_thr {
                    GOLD_ORE
                } else if r < iron_thr {
                    IRON_ORE
                } else if r < coal_thr {
                    COAL_ORE
                } else {
                    continue;
                };
                let vein_len = 3 + (r as usize % 3);
                for off in &VEIN_OFFSETS[..vein_len] {
                    let (bx, by, bz) = (x + off[0], y + off[1], z + off[2]);
                    if by >= 1 && world.get_block(bx, by, bz) == STONE {
                        world.set_block(bx, by, bz, ore);
                    }
                }
            }
        }
    }
}

fn place_oak_tree(world: &mut World, x: i32, ground_y: i32, z: i32) {
    let trunk_h = 4 + (hash3(x, ground_y, z, 19) % 2) as i32;
    for dy in 1..=trunk_h {
        world.set_block(x, ground_y + dy, z, OAK_LOG);
    }
    for ly in (ground_y + trunk_h - 1)..=(ground_y + trunk_h + 1) {
        let radius: i32 = if ly == ground_y + trunk_h + 1 { 1 } else { 2 };
        for lz in -radius..=radius {
            for lx in -radius..=radius {
                if lx.abs() + lz.abs() <= radius + 1 {
                    let bx = x + lx;
                    let bz = z + lz;
                    if world.get_block(bx, ly, bz) == BlockStateId::AIR {
                        world.set_block(bx, ly, bz, OAK_LEAVES);
                    }
                }
            }
        }
    }
}

/// Tall conical Taiga Pine/Spruce tree.
fn place_pine_tree(world: &mut World, x: i32, ground_y: i32, z: i32) {
    let trunk_h = 6 + (hash3(x, ground_y, z, 53) % 3) as i32;
    for dy in 1..=trunk_h {
        world.set_block(x, ground_y + dy, z, OAK_LOG);
    }
    for tier in 0..=4 {
        let ly = ground_y + trunk_h - 2 + tier;
        let radius: i32 = match tier {
            0 | 2 => 2,
            1 | 3 => 1,
            _ => 0,
        };
        for lz in -radius..=radius {
            for lx in -radius..=radius {
                if lx.abs() + lz.abs() <= radius + 1 {
                    let bx = x + lx;
                    let bz = z + lz;
                    if world.get_block(bx, ly, bz) == BlockStateId::AIR {
                        world.set_block(bx, ly, bz, OAK_LEAVES);
                    }
                }
            }
        }
    }
}

/// Classic Vanilla Desert Well landmark with central water basin & stone pillars.
fn place_desert_well(world: &mut World, x: i32, ground_y: i32, z: i32) {
    for dz in -2..=2 {
        for dx in -2..=2 {
            world.set_block(x + dx, ground_y, z + dz, COBBLESTONE);
        }
    }
    world.set_block(x, ground_y, z, WATER);
    for (px, pz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        for dy in 1..=3 {
            world.set_block(x + px, ground_y + dy, z + pz, COBBLESTONE);
        }
    }
    for dz in -1..=1 {
        for dx in -1..=1 {
            world.set_block(x + dx, ground_y + 4, z + dz, OAK_SLAB);
        }
    }
}

/// Build a cozy torch-lit starter cottage with cobblestone foundation, glass windows,
/// brick chimney, crafting table, furnace, chest, glowstone chandelier, and oak slabs.
fn build_starter_cottage(world: &mut World, ox: i32, oy: i32, oz: i32) {
    let w = 7;
    let d = 7;
    let h = 4;

    // Clear interior & build cobblestone floor.
    for z in 0..d {
        for x in 0..w {
            world.set_block(ox + x, oy, oz + z, COBBLESTONE);
            for y in 1..=h + 2 {
                world.set_block(ox + x, oy + y, oz + z, BlockStateId::AIR);
            }
        }
    }

    // Walls with log corners and glass windows.
    for y in 1..=h {
        for z in 0..d {
            for x in 0..w {
                let on_edge = x == 0 || x == w - 1 || z == 0 || z == d - 1;
                if !on_edge {
                    continue;
                }
                let is_corner = (x == 0 || x == w - 1) && (z == 0 || z == d - 1);
                let is_door = z == 0 && x == w / 2 && (y == 1 || y == 2);
                let is_window = y == 2
                    && !is_corner
                    && ((x == 0 || x == w - 1) && (z == 2 || z == 4)
                        || (z == d - 1 && (x == 2 || x == 4)));

                if is_door {
                    continue;
                }
                let blk = if is_corner {
                    OAK_LOG
                } else if is_window {
                    GLASS
                } else {
                    OAK_PLANKS
                };
                world.set_block(ox + x, oy + y, oz + z, blk);
            }
        }
    }

    // Pitched oak plank roof.
    for layer in 0..=2 {
        for z in -1..=d {
            for x in layer..=(w - 1 - layer) {
                world.set_block(ox + x, oy + h + 1 + layer, oz + z, OAK_PLANKS);
            }
        }
    }

    // Brick chimney on the back corner.
    for y in 1..=(h + 4) {
        world.set_block(ox + w - 2, oy + y, oz + d - 2, BRICKS);
    }

    // Porch oak slab step
    world.set_block(ox + w / 2, oy + 1, oz - 1, OAK_SLAB);

    // Functional interior: Crafting Table, Furnace, Chest, Torches & Glowstone ceiling lamp
    world.set_block(ox + 1, oy + 1, oz + d - 2, CRAFTING_TABLE);
    world.set_block(ox + 2, oy + 1, oz + d - 2, FURNACE);
    world.set_block(ox + 3, oy + 1, oz + d - 2, CHEST);
    world.set_block(ox + 1, oy + 2, oz + 1, TORCH);
    world.set_block(ox + w - 2, oy + 2, oz + 1, TORCH);
    world.set_block(ox + w / 2, oy + h, oz + d / 2, GLOWSTONE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_world_is_deterministic_and_preserves_bedrock_floor() {
        let a = generate_world();
        let b = generate_world();
        let min = -CHUNK_RADIUS * 16;
        let max = (CHUNK_RADIUS + 1) * 16;

        for z in (min..max).step_by(8) {
            for x in (min..max).step_by(8) {
                assert_eq!(
                    a.get_block(x, 0, z),
                    BEDROCK,
                    "hole in bedrock at ({x}, 0, {z})"
                );
                assert_eq!(b.get_block(x, 0, z), BEDROCK);
                for y in (1..80).step_by(7) {
                    assert_eq!(a.get_block(x, y, z), b.get_block(x, y, z));
                }
            }
        }
        assert!(triangular_ore_weight(1, 1, 1, 18) > triangular_ore_weight(17, 1, 1, 18));
        assert_eq!(triangular_ore_weight(40, 1, 1, 18), 0.0);
        assert!(triangular_ore_weight(52, 24, 52, 84) > triangular_ore_weight(28, 24, 52, 84));
    }
}
