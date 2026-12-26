//! Dynamic world ambient particle emitters extracted from `App::update`:
//! - Torches (flame sparks & wisps)
//! - Campfires / Soul Campfires (tall rising smoke plumes)
//! - 26.4.1 Sulfur Hot Springs (rising white steam wisps above water adjacent to sulfur/cinnabar)
//! - Overhead canopies (drifting autumn poplar, cherry blossom, and pale oak leaves)

use glam::Vec3;
use rc_world::{BlockRegistry, BlockShape, BlockStateId, World, blocks::TORCH};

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

                if (blk == TORCH
                    || matches!(
                        short,
                        "torch"
                            | "wall_torch"
                            | "copper_torch"
                            | "copper_wall_torch"
                            | "soul_torch"
                            | "soul_wall_torch"
                    ))
                    && torch_spawned < 3
                {
                    particles.spawn_flame_smoke(
                        Vec3::new(bx as f32 + 0.5, by as f32 + 0.72, bz as f32 + 0.5),
                        short.starts_with("soul_"),
                    );
                    torch_spawned += 1;
                } else if short == "firefly_bush"
                    && leaf_spawned < 2
                    && ((bx * 19 + bz * 23 + tick_hash) & 0x1F) == 0
                {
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
                        "oak_leaves"
                        | "dark_oak_leaves"
                        | "jungle_leaves"
                        | "mangrove_leaves"
                        | "azalea_leaves"
                        | "flowering_azalea_leaves" => Some([0.32, 0.56, 0.22]),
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
                        if below == BlockStateId::AIR
                            || registry.get(below).shape == BlockShape::Empty
                        {
                            let origin = Vec3::new(bx as f32, by as f32, bz as f32);
                            if short == "cherry_leaves" {
                                particles.spawn_leaf_sprite(origin, "cherry_leaves", col);
                            } else if short == "pale_oak_leaves" {
                                particles.spawn_leaf_sprite(origin, "pale_oak_leaves", col);
                            } else {
                                particles.spawn_ambient_leaf(origin, col);
                            }
                            leaf_spawned += 1;
                        }
                    }
                } else if matches!(short, "beehive" | "bee_nest")
                    && leaf_spawned < 2
                    && ((bx * 29 + by * 13 + bz * 17 + tick_hash) & 0x3F) == 0
                {
                    // 1.15 Buzzy Bees: golden honey droplets dripping under beehives & bee nests
                    let below = world.get_block(bx, by - 1, bz);
                    if below == BlockStateId::AIR || registry.get(below).shape == BlockShape::Empty
                    {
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
                        particles
                            .spawn_bubble_column(Vec3::new(bx as f32, by as f32, bz as f32), true);
                        steam_spawned += 1;
                    } else if below_name.contains("magma") {
                        // 1.13 Update Aquatic: downward Magma Block bubble column
                        particles
                            .spawn_bubble_column(Vec3::new(bx as f32, by as f32, bz as f32), false);
                        steam_spawned += 1;
                    } else if below_name.contains("sulfur") || below_name.contains("cinnabar") {
                        let above = world.get_block(bx, by + 1, bz);
                        if above == BlockStateId::AIR
                            || registry.get(above).shape == BlockShape::Empty
                        {
                            particles.spawn_steam_wisp(Vec3::new(bx as f32, by as f32, bz as f32));
                            steam_spawned += 1;
                        }
                    }
                } else if holding_barrier
                    && short == "barrier"
                    && steam_spawned < 8
                    && ((bx * 19 + by * 7 + bz * 13 + tick_hash) & 0x07) == 0
                {
                    // 1.8 Vanilla Barrier: reveal nearby barrier blocks with red marker particles (capped per tick)
                    particles.spawn_barrier_marker(Vec3::new(bx as f32, by as f32, bz as f32));
                    steam_spawned += 1;
                } else if matches!(short, "crying_obsidian" | "respawn_anchor")
                    && leaf_spawned < 2
                    && ((bx * 41 + by * 11 + bz * 19 + tick_hash) & 0x3F) == 0
                {
                    // 1.16 Nether Update: glowing purple obsidian tear particles
                    particles.spawn_obsidian_tear(Vec3::new(bx as f32, by as f32, bz as f32));
                    leaf_spawned += 1;
                } else if short == "enchanting_table"
                    && leaf_spawned < 2
                    && ((bx * 17 + by * 29 + bz * 13 + tick_hash) & 0x0F) == 0
                {
                    // W48: Bookshelves around enchanting table arc galactic alphabet glyphs (`sga_a..z`)
                    let table_top = Vec3::new(bx as f32 + 0.5, by as f32 + 0.92, bz as f32 + 0.5);
                    for sdx in -2i32..=2 {
                        for sdz in -2i32..=2 {
                            if sdx.abs() != 2 && sdz.abs() != 2 {
                                continue;
                            }
                            for sdy in 0i32..=1 {
                                let sb = world.get_block(bx + sdx, by + sdy, bz + sdz);
                                let sn = registry
                                    .get(sb)
                                    .name
                                    .strip_prefix("minecraft:")
                                    .unwrap_or("");
                                if leaf_spawned < 2
                                    && sn == "bookshelf"
                                    && (((sdx * 7 + sdz * 13 + sdy * 3 + tick_hash) & 0x07) == 0)
                                {
                                    let sp = Vec3::new(
                                        (bx + sdx) as f32 + 0.5,
                                        (by + sdy) as f32 + 0.5,
                                        (bz + sdz) as f32 + 0.5,
                                    );
                                    particles.spawn_enchant_arc(sp, table_top);
                                    leaf_spawned += 1;
                                }
                            }
                        }
                    }
                } else if short == "nether_portal"
                    && leaf_spawned < 2
                    && ((bx * 23 + by * 11 + bz * 37 + tick_hash) & 0x0F) == 0
                {
                    // W48: Nether portal purple suction swirl
                    particles.spawn_portal_suction(Vec3::new(
                        bx as f32 + 0.5,
                        by as f32 + 0.5,
                        bz as f32 + 0.5,
                    ));
                    leaf_spawned += 1;
                } else if matches!(short, "furnace" | "blast_furnace" | "smoker")
                    && torch_spawned < 3
                    && ((bx * 13 + by * 7 + bz * 19 + tick_hash) & 0x1F) == 0
                {
                    // W48: Glowing embers popping from furnace mouth
                    particles.spawn_furnace_ember(Vec3::new(
                        bx as f32 + 0.5,
                        by as f32,
                        bz as f32 + 0.5,
                    ));
                    torch_spawned += 1;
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
                    particles
                        .spawn_nether_ambient(Vec3::new(bx as f32, by as f32, bz as f32), kind);
                    leaf_spawned += 1;
                } else if short == "pointed_dripstone"
                    && dy >= 0
                    && leaf_spawned < 2
                    && ((bx * 29 + by * 17 + bz * 31 + tick_hash) & 0x3F) == 0
                {
                    // W44: Pointed dripstone tip condensation drip (water or lava if lava above)
                    let below = world.get_block(bx, by - 1, bz);
                    if below == BlockStateId::AIR || registry.get(below).shape == BlockShape::Empty
                    {
                        let mut is_lava = false;
                        for up in 1..=6 {
                            let ab = world.get_block(bx, by + up, bz);
                            let an = registry
                                .get(ab)
                                .name
                                .strip_prefix("minecraft:")
                                .unwrap_or("");
                            if an == "lava" {
                                is_lava = true;
                                break;
                            }
                            if registry.get(ab).is_water {
                                break;
                            }
                        }
                        particles.spawn_ceiling_drip(
                            Vec3::new(bx as f32, by as f32, bz as f32),
                            is_lava,
                        );
                        leaf_spawned += 1;
                    }
                } else if props.solid
                    && dy >= 1
                    && leaf_spawned < 2
                    && ((bx * 37 + by * 19 + bz * 23 + tick_hash) & 0x7F) == 0
                {
                    // 1.0.0 Vanilla 1-block ceiling water/lava drip particles
                    let below = world.get_block(bx, by - 1, bz);
                    if below == BlockStateId::AIR || registry.get(below).shape == BlockShape::Empty
                    {
                        let above = world.get_block(bx, by + 1, bz);
                        let above_props = registry.get(above);
                        let above_short = above_props
                            .name
                            .strip_prefix("minecraft:")
                            .unwrap_or(&above_props.name);
                        if above_props.is_water || above_short == "lava" {
                            particles.spawn_ceiling_drip(
                                Vec3::new(bx as f32, by as f32, bz as f32),
                                above_short == "lava",
                            );
                            leaf_spawned += 1;
                        }
                    }
                }
            }
            if torch_spawned >= 3
                && campfire_spawned >= 2
                && leaf_spawned >= 2
                && steam_spawned >= 2
            {
                return;
            }
        }
    }
}

/// N34 (v203): Cave Moodiness (`0%..=100%`, shown in `F3` as `Mood: XX%`) and Nether biome
/// ambient loop / addition sound director.
pub struct AmbientAudioDirector {
    /// Vanilla cave moodiness `0.0..=1.0` (`0%..=100%`).
    pub moodiness: f32,
    sample_accum: f32,
    nether_add_accum: f32,
    rng: u64,
}

impl Default for AmbientAudioDirector {
    fn default() -> Self {
        Self {
            moodiness: 0.0,
            sample_accum: 0.0,
            nether_add_accum: 0.0,
            rng: 0xA5A5_1337_C0DE_5EED,
        }
    }
}

impl AmbientAudioDirector {
    #[inline]
    pub fn mood_percent(&self) -> u8 {
        (self.moodiness.clamp(0.0, 1.0) * 100.0).round() as u8
    }

    fn next_rng(&mut self) -> u64 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng
    }

    /// Step cave moodiness and Nether biome ambient soundscapes.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        dt: f32,
        world: &World,
        player_pos: Vec3,
        is_overworld: bool,
        is_nether: bool,
        biome_id: &str,
        audio: &mut rc_audio::SoundEngine,
    ) {
        let short_biome = biome_id.strip_prefix("minecraft:").unwrap_or(biome_id);

        // Nether biome continuous ambient loop + occasional eerie additions
        if is_nether {
            let (loop_ev, add_ev) = match short_biome {
                "crimson_forest" => (
                    "minecraft:ambient.crimson_forest.loop",
                    "minecraft:ambient.crimson_forest.additions",
                ),
                "warped_forest" => (
                    "minecraft:ambient.warped_forest.loop",
                    "minecraft:ambient.warped_forest.additions",
                ),
                "soul_sand_valley" => (
                    "minecraft:ambient.soul_sand_valley.loop",
                    "minecraft:ambient.soul_sand_valley.additions",
                ),
                "basalt_deltas" => (
                    "minecraft:ambient.basalt_deltas.loop",
                    "minecraft:ambient.basalt_deltas.additions",
                ),
                _ => (
                    "minecraft:ambient.nether_wastes.loop",
                    "minecraft:ambient.nether_wastes.additions",
                ),
            };
            audio.set_biome_ambient_loop(Some(loop_ev));

            self.nether_add_accum += dt;
            if self.nether_add_accum >= 0.5 {
                self.nether_add_accum = 0.0;
                // Vanilla ~1.1% per tick chance for biome addition sounds
                if (self.next_rng() & 0x3F) == 0 {
                    let ox = (((self.next_rng() >> 8) & 0x0F) as f32) - 7.5;
                    let oy = (((self.next_rng() >> 12) & 0x07) as f32) - 3.5;
                    let oz = (((self.next_rng() >> 16) & 0x0F) as f32) - 7.5;
                    audio.play_ambient_3d(
                        add_ev,
                        [player_pos.x + ox, player_pos.y + oy, player_pos.z + oz],
                        0.65,
                        1.0,
                    );
                }
            }
        } else {
            audio.set_biome_ambient_loop(None);
        }

        // Cave Moodiness (Overworld & Nether dark spots, matching Vanilla `BiomeAmbientSoundsHandler`)
        if !is_overworld && !is_nether {
            self.moodiness = (self.moodiness - dt * 0.05).max(0.0);
            return;
        }
        self.sample_accum += dt;
        if self.sample_accum < 0.05 {
            return;
        }
        self.sample_accum = 0.0;

        let ox = (((self.next_rng() >> 8) % 17) as i32) - 8;
        let oy = (((self.next_rng() >> 16) % 17) as i32) - 8;
        let oz = (((self.next_rng() >> 24) % 17) as i32) - 8;
        let sx = player_pos.x.floor() as i32 + ox;
        let sy = player_pos.y.floor() as i32 + oy;
        let sz = player_pos.z.floor() as i32 + oz;
        let (sky_l, blk_l) = world.get_light(sx, sy, sz);
        let total_light = sky_l.max(blk_l);

        if sky_l == 0 && blk_l == 0 {
            // Pure darkness builds cave moodiness toward 100%
            self.moodiness = (self.moodiness + 0.0025).min(1.0);
        } else if total_light > 0 {
            // Light dissipates moodiness proportional to sky/block brightness
            let decay = (total_light as f32) * 0.0006;
            self.moodiness = (self.moodiness - decay).max(0.0);
        }

        if self.moodiness >= 1.0 {
            let cave_ev = if is_nether {
                match short_biome {
                    "crimson_forest" => "minecraft:ambient.crimson_forest.mood",
                    "warped_forest" => "minecraft:ambient.warped_forest.mood",
                    "soul_sand_valley" => "minecraft:ambient.soul_sand_valley.mood",
                    "basalt_deltas" => "minecraft:ambient.basalt_deltas.mood",
                    _ => "minecraft:ambient.nether_wastes.mood",
                }
            } else {
                "minecraft:ambient.cave"
            };
            let pitch = 0.8 + (((self.next_rng() >> 12) & 0xFF) as f32 / 255.0) * 0.2;
            audio.play_ambient_3d(
                cave_ev,
                [sx as f32 + 0.5, sy as f32 + 0.5, sz as f32 + 0.5],
                0.7,
                pitch,
            );
            self.moodiness = 0.0;
        }
    }
}
