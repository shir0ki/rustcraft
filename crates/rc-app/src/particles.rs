//! Lightweight 3D voxel particle system:
//! block-break bursts, water splashes, torch/furnace flame & smoke,
//! melee critical hit sparkles, mob death puffs, and enchanting table glyphs.

use glam::Vec3;
use rc_data::blocks::{
    BRICKS, CHEST, COAL_ORE, COBBLESTONE, CRAFTING_TABLE, DIAMOND_ORE, DIRT, FURNACE, GLASS,
    GLOWSTONE, GOLD_ORE, GRASS, IRON_ORE, OAK_LEAVES, OAK_LOG, OAK_PLANKS, OAK_SLAB, POPPY, SAND,
    STONE, TALL_GRASS, TORCH,
};
use rc_world::BlockStateId;

/// W46: Vanilla particle sprite binding (mapped via `assets/minecraft/particles/*.json`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ParticleSprite {
    /// Block-chip fragment sampled from `atlas_tex` using `Particle::tex_id` & `uv_rect`.
    BlockChip,
    /// Named Vanilla animated sprite sequence from `EntityTextureAtlas` (e.g. `"smoke"`, `"flame"`).
    Named(&'static str),
    /// Flat-color camera billboard fallback when no JAR sprite is loaded.
    Solid,
}

#[derive(Clone, Debug)]
pub struct Particle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub gravity: f32,
    pub color: [f32; 3],
    pub size: f32,
    pub life: f32,
    pub max_life: f32,
    /// Optional Vanilla 16x16 atlas tile ID for textured block-chip particles.
    pub tex_id: Option<u32>,
    /// Sub-tile UV rectangle `[u0, v0, u1, v1]` inside the 16x16 tile (4x4 pixel fragment).
    pub uv_rect: [f32; 4],
    /// W44: Optional pre-fall hang duration (seconds) for ceiling/dripstone condensation droplets.
    pub hang_time: f32,
    /// W44: When true, colliding with solid ground spawns a tiny water splash burst.
    pub splash_on_land: bool,
    /// W46: Animated Vanilla sprite sheet source for camera-billboarded rendering.
    pub sprite: ParticleSprite,
    /// W46: Billboard roll angle in radians.
    pub roll: f32,
    /// W46: Fullbright emissive flag (true for flame, lava, enchant, portal, crit stars).
    pub emissive: bool,
    /// W49: Optional firework spark metadata (color fade, drag, trail, twinkle).
    pub firework: Option<FireworkSpark>,
}

/// W49: Per-spark firework metadata for fade interpolation, flight trail, and late-stage twinkle.
/// R67: Compact GPU instancing payload for billboard particles (56 bytes/particle vs 312 bytes
/// for 6 expanded EntityVertex records -> ~82% PCIe upload bandwidth reduction).
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ParticleInstance {
    /// `[world_x, world_y, world_z, half_size]`
    pub pos_half: [f32; 4],
    /// `[r, g, b, roll_radians]`
    pub color_roll: [f32; 4],
    /// `[u0, v0, u1, v1]`
    pub uv_rect: [f32; 4],
    /// Packed entity `tex_mode` (base mode + emissive/soft/light bits).
    pub tex_mode: u32,
    /// Atlas tile ID for `BlockChip` particles (`0` otherwise).
    pub tex_id: u32,
}

impl Particle {
    /// Pack this particle into a compact GPU [`ParticleInstance`] for instanced quad rendering.
    pub fn build_instance(
        &self,
        particle_defs: &std::collections::HashMap<String, Vec<String>>,
        entity_atlas_rects: &std::collections::HashMap<String, crate::assets::EntityAtlasRect>,
        entity_atlas_size: (u32, u32),
        sky_light: u8,
        block_light: u8,
    ) -> ParticleInstance {
        let life_ratio = (self.life / self.max_life.max(0.01)).clamp(0.0, 1.0);
        let age01 = (1.0 - life_ratio).clamp(0.0, 0.9999);
        let half = (self.size * life_ratio.clamp(0.28, 1.0)) * 0.65;
        let soft_bit = if self.is_soft_particle() {
            0x80u32
        } else {
            0u32
        };
        let emissive_bit = (if self.emissive { 0x20u32 } else { 0u32 }) | soft_bit;

        let (base_mode, tex_id, uv_rect) = match self.sprite {
            ParticleSprite::Named(name) => {
                if let Some(frames) = particle_defs.get(name) {
                    if !frames.is_empty() {
                        let idx = ((age01 * frames.len() as f32) as usize).min(frames.len() - 1);
                        if let Some(rect) = entity_atlas_rects.get(&frames[idx]) {
                            let aw = entity_atlas_size.0.max(1) as f32;
                            let ah = entity_atlas_size.1.max(1) as f32;
                            (
                                3u32 | emissive_bit,
                                0u32,
                                [
                                    rect.px_x as f32 / aw,
                                    rect.px_y as f32 / ah,
                                    (rect.px_x + rect.px_w) as f32 / aw,
                                    (rect.px_y + rect.px_h) as f32 / ah,
                                ],
                            )
                        } else {
                            (emissive_bit, 0u32, [0.0, 0.0, 1.0, 1.0])
                        }
                    } else {
                        (emissive_bit, 0u32, [0.0, 0.0, 1.0, 1.0])
                    }
                } else {
                    (emissive_bit, 0u32, [0.0, 0.0, 1.0, 1.0])
                }
            }
            ParticleSprite::BlockChip => {
                if let Some(tid) = self.tex_id {
                    (1u32 | emissive_bit, tid, self.uv_rect)
                } else {
                    (emissive_bit, 0u32, [0.0, 0.0, 1.0, 1.0])
                }
            }
            ParticleSprite::Solid => (emissive_bit, 0u32, [0.0, 0.0, 1.0, 1.0]),
        };

        let light_bits = 0x40u32
            | (((sky_light.min(15) as u32) & 0xF) << 8)
            | (((block_light.min(15) as u32) & 0xF) << 12);
        ParticleInstance {
            pos_half: [self.pos.x, self.pos.y, self.pos.z, half],
            color_roll: [self.color[0], self.color[1], self.color[2], self.roll],
            uv_rect,
            tex_mode: (base_mode & 0xFF) | light_bits,
            tex_id,
        }
    }
}

#[derive(Copy, Clone, Debug)]
pub struct FireworkSpark {
    pub base_color: [f32; 3],
    pub fade_color: Option<[f32; 3]>,
    pub has_trail: bool,
    pub has_twinkle: bool,
    pub drag: f32,
    pub trail_accum: f32,
}

#[derive(Default)]
pub struct ParticleStore {
    particles: Vec<Particle>,
    rng: u64,
    /// W50: Active particle cap synced with `video_settings.particles` (`4096` / `1024` / `256`).
    pub max_particles: usize,
    /// W50: Reusable filtered slice buffer for `Minimal` (tier 2) single-batch submission.
    filtered_buf: Vec<Particle>,
    /// Reusable per-tick scratch buffers to eliminate temporary Vec allocations.
    land_splashes_buf: Vec<Vec3>,
    trail_spawns_buf: Vec<(Vec3, [f32; 3])>,
}

/// W47: Map Java `26.4.1 (Protocol 779)` `minecraft:particle_type` VarInt IDs to canonical particle names.
pub fn particle_name_from_protocol_id(id: i32) -> &'static str {
    match id {
        0 => "angry_villager",
        1 => "block",
        2 => "block_marker",
        3 => "bubble",
        4 => "cloud",
        5 => "crit",
        6 => "damage_indicator",
        8 => "dripping_lava",
        10 => "dripping_water",
        15 => "dust",
        20 => "enchanted_hit",
        21 => "entity_effect",
        22 => "explosion_emitter",
        23 => "explosion",
        24 => "gust",
        25 => "small_gust",
        26 => "gust_emitter_large",
        27 => "gust_emitter_small",
        28 => "sonic_boom",
        29 => "falling_dust",
        31 => "flame",
        36 => "happy_villager",
        37 => "heart",
        48 => "item",
        52 => "large_smoke",
        55 => "note",
        56 => "poof",
        57 => "portal",
        59 => "rain",
        60 => "smoke",
        62 => "enchant",
        64 => "splash",
        67 => "sweep_attack",
        74 => "bubble_pop",
        80 => "campfire_cosy_smoke",
        82 => "crimson_spore",
        83 => "warped_spore",
        86 => "ash",
        109 => "dust_pillar",
        110 => "block_crumble",
        _ => "smoke",
    }
}

impl ParticleStore {
    pub fn new() -> Self {
        Self {
            particles: Vec::with_capacity(256),
            rng: 0x9E37_79B9_7F4A_7C15,
            max_particles: 4096,
            filtered_buf: Vec::new(),
            land_splashes_buf: Vec::new(),
            trail_spawns_buf: Vec::new(),
        }
    }

    /// W50: Sync active particle budget with `video_settings.particles`:
    /// `0` (All) -> `4096`, `1` (Decreased) -> `1024`, `2` (Minimal) -> `256`.
    pub fn set_quality_tier(&mut self, tier: u8) {
        self.max_particles = match tier {
            0 => 4096,
            1 => 1024,
            _ => 256,
        };
        if tier >= 2 {
            self.particles.retain(Particle::is_critical_feedback);
        }
        self.trim();
    }

    fn next_f32(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.rng >> 40) as f32) / ((1u32 << 24) as f32)
    }

    /// 26.2 Particle Limit Random Sampling: randomly swap-remove particles when above cap
    /// instead of evicting oldest/newest in flight, keeping dense geysers & bursts uniform.
    fn trim(&mut self) {
        let cap = if self.max_particles == 0 {
            4096
        } else {
            self.max_particles
        };
        while self.particles.len() > cap {
            let idx =
                (self.next_f32() * self.particles.len() as f32) as usize % self.particles.len();
            self.particles.swap_remove(idx);
        }
    }

    /// 1.21.9 View-Frustum Particle Culling: skip rendering particles behind camera or beyond range.
    pub fn is_particle_in_view(pos: Vec3, cam_pos: Vec3, cam_forward: Vec3, max_dist: f32) -> bool {
        let delta = pos - cam_pos;
        let dist_sq = delta.length_squared();
        if dist_sq > max_dist * max_dist {
            return false;
        }
        if dist_sq < 0.25 {
            return true;
        }
        delta.normalize().dot(cam_forward) > -0.15
    }

    /// W47: Spawn any named Vanilla particle with accurate physics, sprite sequence, tint, and emissive flag.
    pub fn spawn_named_particle(
        &mut self,
        name: &str,
        base_pos: Vec3,
        offset: Vec3,
        speed: f32,
        color_override: Option<[f32; 3]>,
        scale_override: f32,
    ) {
        let jx = (self.next_f32() - 0.5) * 2.0 * offset.x.max(0.0);
        let jy = (self.next_f32() - 0.5) * 2.0 * offset.y.max(0.0);
        let jz = (self.next_f32() - 0.5) * 2.0 * offset.z.max(0.0);
        let pos = base_pos + Vec3::new(jx, jy, jz);
        let rx = self.next_f32() - 0.5;
        let ry = self.next_f32() - 0.5;
        let rz = self.next_f32() - 0.5;
        let spd = speed.max(0.0);
        let note_hue = self.next_f32();
        let roll = if matches!(name, "sweep_attack" | "explosion" | "sonic_boom") {
            0.0
        } else {
            (self.next_f32() - 0.5) * 0.6
        };

        let (sprite, color, vel, gravity, size, life, emissive) = match name {
            // Combat
            "crit" => (
                ParticleSprite::Named("crit"),
                [0.98, 0.85, 0.34],
                Vec3::new(rx * 2.8, 0.8 + ry * 2.0, rz * 2.8),
                3.5,
                0.14,
                0.45,
                true,
            ),
            "enchanted_hit" => (
                ParticleSprite::Named("enchanted_hit"),
                [0.36, 0.84, 0.98],
                Vec3::new(rx * 2.6, 0.8 + ry * 2.0, rz * 2.6),
                2.8,
                0.15,
                0.50,
                true,
            ),
            "sweep_attack" => (
                ParticleSprite::Named("sweep_attack"),
                [0.96, 0.98, 1.0],
                Vec3::ZERO,
                0.0,
                0.98,
                0.28,
                true,
            ),
            "damage_indicator" => (
                ParticleSprite::Named("damage_indicator"),
                [0.72, 0.08, 0.08],
                Vec3::new(rx * 0.6, 1.4, rz * 0.6),
                1.8,
                0.16,
                0.65,
                false,
            ),
            // Explosion & shockwave
            "explosion" | "explosion_emitter" => (
                ParticleSprite::Named("explosion"),
                [0.94, 0.94, 0.94],
                Vec3::new(rx * 2.2, 0.6 + ry * 1.4, rz * 2.2),
                -0.25,
                if name == "explosion_emitter" {
                    1.15
                } else {
                    0.68
                },
                0.65,
                true,
            ),
            "gust" | "small_gust" | "gust_emitter_large" | "gust_emitter_small" => (
                ParticleSprite::Named("gust"),
                [0.86, 0.94, 1.0],
                Vec3::new(rx * 1.8, 0.3 + ry * 0.8, rz * 1.8),
                0.0,
                if name == "small_gust" { 0.34 } else { 0.72 },
                0.48,
                false,
            ),
            "sonic_boom" => (
                ParticleSprite::Named("sonic_boom"),
                [0.14, 0.82, 0.92],
                Vec3::ZERO,
                0.0,
                1.45,
                0.62,
                true,
            ),
            // Status & interaction
            "entity_effect" => (
                ParticleSprite::Named("effect"),
                color_override.unwrap_or([0.55, 0.32, 0.88]),
                Vec3::new(rx * 0.6, 0.75 + ry * 0.4, rz * 0.6),
                -0.2,
                0.16,
                0.85,
                false,
            ),
            "heart" => (
                ParticleSprite::Named("heart"),
                [0.98, 0.22, 0.26],
                Vec3::new(rx * 0.3, 0.95, rz * 0.3),
                -0.1,
                0.20,
                0.85,
                false,
            ),
            "happy_villager" => (
                ParticleSprite::Named("happy_villager"),
                [0.24, 0.94, 0.32],
                Vec3::new(rx * 0.4, 0.85, rz * 0.4),
                -0.1,
                0.16,
                0.75,
                false,
            ),
            "angry_villager" => (
                ParticleSprite::Named("angry_villager"),
                [0.42, 0.42, 0.46],
                Vec3::new(rx * 0.3, 0.65, rz * 0.3),
                0.2,
                0.20,
                0.85,
                false,
            ),
            "note" => {
                // Classic Vanilla rainbow note palette
                let r = (0.5 + 0.5 * (note_hue * std::f32::consts::TAU).sin()).clamp(0.0, 1.0);
                let g = (0.5 + 0.5 * ((note_hue + 0.333) * std::f32::consts::TAU).sin())
                    .clamp(0.0, 1.0);
                let b = (0.5 + 0.5 * ((note_hue + 0.666) * std::f32::consts::TAU).sin())
                    .clamp(0.0, 1.0);
                (
                    ParticleSprite::Named("note"),
                    [r, g, b],
                    Vec3::new(0.0, 1.15, 0.0),
                    0.4,
                    0.22,
                    0.75,
                    true,
                )
            }
            "dust" => (
                ParticleSprite::Named("smoke"),
                color_override.unwrap_or([0.92, 0.14, 0.14]),
                Vec3::new(rx * 0.25, 0.25, rz * 0.25),
                -0.08,
                0.14 * scale_override.clamp(0.3, 3.0),
                0.75,
                false,
            ),
            "flame" => (
                ParticleSprite::Named("flame"),
                [1.0, 0.72, 0.26],
                Vec3::new(rx * spd, 0.5 + ry * spd, rz * spd),
                -0.3,
                0.14,
                0.55,
                true,
            ),
            "bubble_pop" => (
                ParticleSprite::Named("bubble_pop"),
                [0.62, 0.84, 1.0],
                Vec3::new(rx * 0.6, 0.5, rz * 0.6),
                0.0,
                0.16,
                0.35,
                false,
            ),
            _ => (
                ParticleSprite::Named("smoke"),
                color_override.unwrap_or([0.62, 0.62, 0.64]),
                Vec3::new(rx * (0.4 + spd), 0.45 + ry * (0.4 + spd), rz * (0.4 + spd)),
                -0.12,
                0.16,
                0.70,
                false,
            ),
        };

        self.particles.push(Particle {
            pos,
            vel,
            gravity,
            color: color_override.unwrap_or(color),
            size: size * scale_override.clamp(0.25, 3.0),
            life,
            max_life: life,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite,
            roll,
            emissive,
            firework: None,
        });
        self.trim();
    }

    pub fn spawn_block_break_textured(
        &mut self,
        block_pos: [i32; 3],
        block: BlockStateId,
        tex_id: Option<u32>,
        tint: [f32; 3],
    ) {
        let base_col = if tex_id.is_some() {
            tint
        } else {
            block_particle_color(block)
        };
        let center = Vec3::new(
            block_pos[0] as f32 + 0.5,
            block_pos[1] as f32 + 0.5,
            block_pos[2] as f32 + 0.5,
        );
        for _ in 0..24 {
            let jitter = Vec3::new(
                self.next_f32() - 0.5,
                self.next_f32() - 0.5,
                self.next_f32() - 0.5,
            );
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 3.8,
                1.4 + self.next_f32() * 3.0,
                (self.next_f32() - 0.5) * 3.8,
            );
            let shade = 0.85 + self.next_f32() * 0.25;
            let size = 0.055 + self.next_f32() * 0.055;
            let life = 0.45 + self.next_f32() * 0.35;
            let u0 = self.next_f32() * 0.75;
            let v0 = self.next_f32() * 0.75;
            self.particles.push(Particle {
                pos: center + jitter * 0.7,
                vel,
                gravity: 12.5,
                color: [
                    (base_col[0] * shade).min(1.0),
                    (base_col[1] * shade).min(1.0),
                    (base_col[2] * shade).min(1.0),
                ],
                size,
                life,
                max_life: 0.80,
                tex_id,
                uv_rect: [u0, v0, u0 + 0.25, v0 + 0.25],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::BlockChip,
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    pub fn spawn_mining_chip_textured(
        &mut self,
        block_pos: [i32; 3],
        block: BlockStateId,
        tex_id: Option<u32>,
        tint: [f32; 3],
    ) {
        let base_col = if tex_id.is_some() {
            tint
        } else {
            block_particle_color(block)
        };
        let center = Vec3::new(
            block_pos[0] as f32 + 0.5,
            block_pos[1] as f32 + 0.5,
            block_pos[2] as f32 + 0.5,
        );
        for _ in 0..3 {
            let jitter = Vec3::new(
                (self.next_f32() - 0.5) * 0.9,
                (self.next_f32() - 0.5) * 0.9,
                (self.next_f32() - 0.5) * 0.9,
            );
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 2.2,
                0.8 + self.next_f32() * 1.6,
                (self.next_f32() - 0.5) * 2.2,
            );
            let shade = 0.84 + self.next_f32() * 0.26;
            let size = 0.035 + self.next_f32() * 0.035;
            let life = 0.22 + self.next_f32() * 0.18;
            let u0 = self.next_f32() * 0.75;
            let v0 = self.next_f32() * 0.75;
            self.particles.push(Particle {
                pos: center + jitter * 0.55,
                vel,
                gravity: 13.0,
                color: [
                    (base_col[0] * shade).min(1.0),
                    (base_col[1] * shade).min(1.0),
                    (base_col[2] * shade).min(1.0),
                ],
                size,
                life,
                max_life: 0.40,
                tex_id,
                uv_rect: [u0, v0, u0 + 0.25, v0 + 0.25],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::BlockChip,
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    #[allow(dead_code)]
    /// W53: Spawn mini food crumb particles sampled from the held food item's real atlas tile
    /// every 4 ticks while eating in first-person.
    pub fn spawn_food_crumbs(
        &mut self,
        mouth_pos: Vec3,
        forward: Vec3,
        right: Vec3,
        tile_idx: u32,
        tint: [f32; 3],
    ) {
        let up = right.cross(forward).normalize_or_zero();
        for _ in 0..6 {
            let spread_x = (self.next_f32() - 0.5) * 0.14;
            let spread_y = (self.next_f32() - 0.5) * 0.08;
            let pos = mouth_pos + forward * 0.34 + right * spread_x + up * (-0.12 + spread_y);
            let vel = forward * (0.45 + self.next_f32() * 0.65)
                + right * ((self.next_f32() - 0.5) * 1.1)
                + up * (0.45 + self.next_f32() * 0.65);
            let u0 = self.next_f32() * 0.75;
            let v0 = self.next_f32() * 0.75;
            let shade = 0.85 + self.next_f32() * 0.25;
            let life = 0.22 + self.next_f32() * 0.18;
            let size = 0.024 + self.next_f32() * 0.016;
            let roll = self.next_f32() * std::f32::consts::TAU;
            self.particles.push(Particle {
                pos,
                vel,
                gravity: 12.5,
                color: [
                    (tint[0] * shade).min(1.0),
                    (tint[1] * shade).min(1.0),
                    (tint[2] * shade).min(1.0),
                ],
                size,
                life,
                max_life: 0.40,
                tex_id: Some(tile_idx),
                uv_rect: [u0, v0, u0 + 0.25, v0 + 0.25],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::BlockChip,
                roll,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    pub fn spawn_block_break(&mut self, block_pos: [i32; 3], block: BlockStateId) {
        let base_col = block_particle_color(block);
        let center = Vec3::new(
            block_pos[0] as f32 + 0.5,
            block_pos[1] as f32 + 0.5,
            block_pos[2] as f32 + 0.5,
        );
        for _ in 0..24 {
            let jitter = Vec3::new(
                self.next_f32() - 0.5,
                self.next_f32() - 0.5,
                self.next_f32() - 0.5,
            );
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 3.8,
                1.4 + self.next_f32() * 3.0,
                (self.next_f32() - 0.5) * 3.8,
            );
            let shade = 0.80 + self.next_f32() * 0.35;
            let size = 0.06 + self.next_f32() * 0.06;
            let life = 0.45 + self.next_f32() * 0.35;
            self.particles.push(Particle {
                pos: center + jitter * 0.7,
                vel,
                gravity: 12.5,
                color: [
                    (base_col[0] * shade).min(1.0),
                    (base_col[1] * shade).min(1.0),
                    (base_col[2] * shade).min(1.0),
                ],
                size,
                life,
                max_life: 0.80,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::BlockChip,
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    /// Continuous fine block-chip shower spawned on the mined face while holding left-click.
    #[allow(dead_code)]
    pub fn spawn_mining_chip(&mut self, block_pos: [i32; 3], block: BlockStateId) {
        let base_col = block_particle_color(block);
        let center = Vec3::new(
            block_pos[0] as f32 + 0.5,
            block_pos[1] as f32 + 0.5,
            block_pos[2] as f32 + 0.5,
        );
        for _ in 0..3 {
            let jitter = Vec3::new(
                (self.next_f32() - 0.5) * 0.9,
                (self.next_f32() - 0.5) * 0.9,
                (self.next_f32() - 0.5) * 0.9,
            );
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 2.2,
                0.8 + self.next_f32() * 1.6,
                (self.next_f32() - 0.5) * 2.2,
            );
            let shade = 0.78 + self.next_f32() * 0.34;
            let size = 0.035 + self.next_f32() * 0.035;
            let life = 0.22 + self.next_f32() * 0.18;
            self.particles.push(Particle {
                pos: center + jitter * 0.55,
                vel,
                gravity: 13.0,
                color: [
                    (base_col[0] * shade).min(1.0),
                    (base_col[1] * shade).min(1.0),
                    (base_col[2] * shade).min(1.0),
                ],
                size,
                life,
                max_life: 0.40,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::BlockChip,
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    /// W44: Vanilla ceiling / pointed-dripstone droplet: hangs & condenses for 1.0s before accelerating under gravity,
    /// splashing on impact with the ground below.
    pub fn spawn_ceiling_drip(&mut self, block_pos: Vec3, is_lava: bool) {
        let pos = Vec3::new(
            block_pos.x + 0.18 + self.next_f32() * 0.64,
            block_pos.y - 0.04,
            block_pos.z + 0.18 + self.next_f32() * 0.64,
        );
        let color = if is_lava {
            [0.98, 0.38, 0.06]
        } else {
            [0.18, 0.50, 0.96]
        };
        let gravity = if is_lava { 4.2 } else { 11.5 };
        self.particles.push(Particle {
            pos,
            vel: Vec3::ZERO,
            gravity,
            color,
            size: if is_lava { 0.065 } else { 0.052 },
            life: 2.8,
            max_life: 2.8,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 1.0,
            splash_on_land: !is_lava,
            sprite: if is_lava {
                ParticleSprite::Named("dripping_lava")
            } else {
                ParticleSprite::Named("dripping_water")
            },
            roll: 0.0,
            emissive: is_lava,
            firework: None,
        });
        self.trim();
    }

    /// W44: Tiny bouncing raindrop splash / ripple particles on exposed solid or water surfaces.
    pub fn spawn_rain_splash(&mut self, pos: Vec3) {
        for _ in 0..2 {
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 1.15,
                0.75 + self.next_f32() * 0.85,
                (self.next_f32() - 0.5) * 1.15,
            );
            let life = 0.16 + self.next_f32() * 0.14;
            let jx = (self.next_f32() - 0.5) * 0.18;
            let jz = (self.next_f32() - 0.5) * 0.18;
            let size = 0.026 + self.next_f32() * 0.016;
            self.particles.push(Particle {
                pos: pos + Vec3::new(jx, 0.03, jz),
                vel,
                gravity: 11.5,
                color: [0.58, 0.78, 0.98],
                size,
                life,
                max_life: 0.30,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("splash"),
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    /// W44: Rising smoke/steam puff when rain strikes exposed lava.
    pub fn spawn_lava_rain_sizzle(&mut self, pos: Vec3) {
        for _ in 0..2 {
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 0.35,
                0.70 + self.next_f32() * 0.55,
                (self.next_f32() - 0.5) * 0.35,
            );
            let shade = 0.62 + self.next_f32() * 0.24;
            let life = 0.55 + self.next_f32() * 0.35;
            let jx = (self.next_f32() - 0.5) * 0.3;
            let jz = (self.next_f32() - 0.5) * 0.3;
            let size = 0.08 + self.next_f32() * 0.05;
            self.particles.push(Particle {
                pos: pos + Vec3::new(jx, 0.06, jz),
                vel,
                gravity: -0.15,
                color: [shade, shade, shade],
                size,
                life,
                max_life: 0.90,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("smoke"),
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    /// 1.16 Nether Update: Crying Obsidian glowing purple tear droplet.
    pub fn spawn_obsidian_tear(&mut self, block_pos: Vec3) {
        let pos = Vec3::new(
            block_pos.x + 0.1 + self.next_f32() * 0.8,
            block_pos.y + 0.15 + self.next_f32() * 0.7,
            block_pos.z + 0.1 + self.next_f32() * 0.8,
        );
        self.particles.push(Particle {
            pos,
            vel: Vec3::new(0.0, -0.08, 0.0),
            gravity: 4.2,
            color: [0.58, 0.16, 0.98],
            size: 0.055,
            life: 1.6,
            max_life: 1.6,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("dripping_obsidian_tear"),
            roll: 0.0,
            emissive: true,
            firework: None,
        });
        self.trim();
    }

    /// 1.16 Nether Update: drifting biome ambient particles (0=Crimson spore, 1=Warped spore, 2=Basalt ash).
    pub fn spawn_nether_ambient(&mut self, block_pos: Vec3, kind: u8) {
        let pos = Vec3::new(
            block_pos.x + self.next_f32(),
            block_pos.y + 1.0 + self.next_f32() * 2.5,
            block_pos.z + self.next_f32(),
        );
        let (color, vel, gravity, size) = match kind {
            0 => (
                [0.88, 0.20, 0.24],
                Vec3::new(
                    (self.next_f32() - 0.5) * 0.4,
                    0.15,
                    (self.next_f32() - 0.5) * 0.4,
                ),
                -0.05,
                0.045,
            ),
            1 => (
                [0.14, 0.82, 0.78],
                Vec3::new(
                    (self.next_f32() - 0.5) * 0.4,
                    0.18,
                    (self.next_f32() - 0.5) * 0.4,
                ),
                -0.05,
                0.045,
            ),
            _ => (
                [0.68, 0.68, 0.72],
                Vec3::new(
                    -0.35 + (self.next_f32() - 0.5) * 0.3,
                    -0.25,
                    (self.next_f32() - 0.5) * 0.3,
                ),
                0.12,
                0.040,
            ),
        };
        self.particles.push(Particle {
            pos,
            vel,
            gravity,
            color,
            size,
            life: 2.2,
            max_life: 2.2,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Solid,
            roll: 0.0,
            emissive: false,
            firework: None,
        });
        self.trim();
    }

    /// 1.8 Vanilla Barrier block marker: red floating indicator rendered inside nearby barrier blocks when held.
    pub fn spawn_barrier_marker(&mut self, block_pos: Vec3) {
        let pos = Vec3::new(block_pos.x + 0.5, block_pos.y + 0.5, block_pos.z + 0.5);
        self.particles.push(Particle {
            pos,
            vel: Vec3::ZERO,
            gravity: 0.0,
            color: [0.96, 0.14, 0.14],
            size: 0.32,
            life: 0.45,
            max_life: 0.45,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Solid,
            roll: 0.0,
            emissive: false,
            firework: None,
        });
        self.trim();
    }

    pub fn spawn_water_splash(&mut self, pos: Vec3) {
        for _ in 0..10 {
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 2.4,
                1.8 + self.next_f32() * 2.2,
                (self.next_f32() - 0.5) * 2.4,
            );
            self.particles.push(Particle {
                pos: pos + Vec3::new(0.0, 0.2, 0.0),
                vel,
                gravity: 12.5,
                color: [0.45, 0.78, 0.98],
                size: 0.055,
                life: 0.55,
                max_life: 0.55,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("splash"),
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    /// Ambient rising smoke & warm flame ember for Torches and Lit Furnaces.
    /// W48: Exact wick-top `flame` / `soul_fire_flame` emissive sprite + thin rising `smoke` wisp.
    pub fn spawn_flame_smoke(&mut self, origin: Vec3, is_soul: bool) {
        let ox = (self.next_f32() - 0.5) * 0.08;
        let oz = (self.next_f32() - 0.5) * 0.08;
        if self.next_f32() < 0.52 {
            let vx = (self.next_f32() - 0.5) * 0.10;
            let vy = 0.32 + self.next_f32() * 0.22;
            let vz = (self.next_f32() - 0.5) * 0.10;
            let sz = 0.085 + self.next_f32() * 0.035;
            let life = 0.32 + self.next_f32() * 0.22;
            self.particles.push(Particle {
                pos: origin + Vec3::new(ox, 0.04, oz),
                vel: Vec3::new(vx, vy, vz),
                gravity: -0.22,
                color: if is_soul {
                    [0.22, 0.88, 0.96]
                } else {
                    [1.0, 0.78, 0.32]
                },
                size: sz,
                life,
                max_life: 0.54,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: if is_soul {
                    ParticleSprite::Named("soul_fire_flame")
                } else {
                    ParticleSprite::Named("flame")
                },
                roll: 0.0,
                emissive: true,
                firework: None,
            });
        }
        if self.next_f32() < 0.30 {
            let shade = 0.28 + self.next_f32() * 0.14;
            let vx = (self.next_f32() - 0.5) * 0.14;
            let vy = 0.48 + self.next_f32() * 0.26;
            let vz = (self.next_f32() - 0.5) * 0.14;
            let sz = 0.09 + self.next_f32() * 0.05;
            let life = 0.70 + self.next_f32() * 0.45;
            self.particles.push(Particle {
                pos: origin + Vec3::new(ox, 0.14, oz),
                vel: Vec3::new(vx, vy, vz),
                gravity: -0.10,
                color: [shade, shade, shade],
                size: sz,
                life,
                max_life: 1.15,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("smoke"),
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    /// W48: Swirling canopy leaf sprite (`cherry_leaves` / `pale_oak_leaves`) drifting gently with wind sway.
    pub fn spawn_leaf_sprite(
        &mut self,
        block_pos: Vec3,
        sprite_name: &'static str,
        color: [f32; 3],
    ) {
        let px = self.next_f32();
        let pz = self.next_f32();
        let vx = 0.18 + (self.next_f32() - 0.5) * 0.22;
        let vz = (self.next_f32() - 0.5) * 0.22;
        let life = 4.2 + self.next_f32() * 2.4;
        let roll = self.next_f32() * std::f32::consts::TAU;
        let size = 0.12 + self.next_f32() * 0.04;
        self.particles.push(Particle {
            pos: block_pos + Vec3::new(px, -0.05, pz),
            vel: Vec3::new(vx, -0.34, vz),
            gravity: 0.06,
            color,
            size,
            life,
            max_life: life,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named(sprite_name),
            roll,
            emissive: false,
            firework: None,
        });
        self.trim();
    }

    /// W48: Glowing ember spark popping from a furnace mouth.
    pub fn spawn_furnace_ember(&mut self, origin: Vec3) {
        let ox = (self.next_f32() - 0.5) * 0.55;
        let oz = (self.next_f32() - 0.5) * 0.55;
        let vx = (self.next_f32() - 0.5) * 0.45;
        let vz = (self.next_f32() - 0.5) * 0.45;
        let vy = 0.55 + self.next_f32() * 0.55;
        let life = 0.42 + self.next_f32() * 0.30;
        let size = 0.07 + self.next_f32() * 0.03;
        self.particles.push(Particle {
            pos: origin + Vec3::new(ox, 0.35, oz),
            vel: Vec3::new(vx, vy, vz),
            gravity: 1.6,
            color: [1.0, 0.58, 0.16],
            size,
            life,
            max_life: 0.72,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("flame"),
            roll: 0.0,
            emissive: true,
            firework: None,
        });
        self.trim();
    }

    /// W48: Nether portal purple suction particle pulled inward toward `target`.
    pub fn spawn_portal_suction(&mut self, target: Vec3) {
        let off = Vec3::new(
            (self.next_f32() - 0.5) * 1.8,
            (self.next_f32() - 0.5) * 1.6,
            (self.next_f32() - 0.5) * 1.8,
        );
        let life = 0.95 + self.next_f32() * 0.45;
        let size = 0.11 + self.next_f32() * 0.04;
        self.particles.push(Particle {
            pos: target + off,
            vel: -off / life,
            gravity: 0.0,
            color: [0.68, 0.24, 0.96],
            size,
            life,
            max_life: life,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("portal"),
            roll: 0.0,
            emissive: true,
            firework: None,
        });
        self.trim();
    }

    /// W48: Parabolic galactic-alphabet (`sga_a..z`) glyph arcing from `shelf_pos` into `table_top`.
    pub fn spawn_enchant_arc(&mut self, shelf_pos: Vec3, table_top: Vec3) {
        let life = 1.05 + self.next_f32() * 0.35;
        let to_table = table_top - shelf_pos;
        let vx = to_table.x / life;
        let vz = to_table.z / life;
        let gravity = 1.8;
        let vy = (to_table.y + 0.5 * gravity * life * life) / life;
        self.particles.push(Particle {
            pos: shelf_pos,
            vel: Vec3::new(vx, vy, vz),
            gravity,
            color: [0.80, 0.88, 1.0],
            size: 0.10,
            life,
            max_life: life,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("enchant"),
            roll: 0.0,
            emissive: true,
            firework: None,
        });
        self.trim();
    }

    pub fn spawn_enchant_glyph(&mut self, table_top: Vec3) {
        let ang = self.next_f32() * std::f32::consts::TAU;
        let radius = 1.2 + self.next_f32() * 0.9;
        let start = table_top
            + Vec3::new(
                ang.cos() * radius,
                0.35 + self.next_f32() * 0.65,
                ang.sin() * radius,
            );
        let dir = (table_top - start) * 0.85;
        self.particles.push(Particle {
            pos: start,
            vel: dir,
            gravity: 0.0,
            color: [0.38, 0.86, 0.98],
            size: 0.045,
            life: 0.95,
            max_life: 0.95,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("enchant"),
            roll: 0.0,
            emissive: true,
            firework: None,
        });
        self.trim();
    }

    /// W59: Totem of Undying dual-color (gold-yellow / emerald-green) gravity stardust burst.
    pub fn spawn_totem_of_undying(&mut self, origin: Vec3) {
        for i in 0..48 {
            let yaw = self.next_f32() * std::f32::consts::TAU;
            let pitch = (self.next_f32() - 0.15) * std::f32::consts::PI * 0.8;
            let speed = 1.6 + self.next_f32() * 3.8;
            let vel = Vec3::new(
                yaw.cos() * pitch.cos() * speed,
                1.4 + pitch.sin().max(0.0) * speed + self.next_f32() * 1.6,
                yaw.sin() * pitch.cos() * speed,
            );
            let is_green = (i % 3) != 0;
            let color = if is_green {
                [
                    0.20 + self.next_f32() * 0.18,
                    0.88 + self.next_f32() * 0.12,
                    0.24 + self.next_f32() * 0.18,
                ]
            } else {
                [
                    0.96 + self.next_f32() * 0.04,
                    0.84 + self.next_f32() * 0.14,
                    0.16 + self.next_f32() * 0.18,
                ]
            };
            let life = 1.2 + self.next_f32() * 1.4;
            let pos_off = Vec3::new(
                (self.next_f32() - 0.5) * 0.6,
                (self.next_f32() - 0.5) * 0.9,
                (self.next_f32() - 0.5) * 0.6,
            );
            let gravity = 1.25 + self.next_f32() * 0.85;
            let size = 0.065 + self.next_f32() * 0.055;
            let roll = self.next_f32() * std::f32::consts::TAU;
            self.particles.push(Particle {
                pos: origin + pos_off,
                vel,
                gravity,
                color,
                size,
                life,
                max_life: life,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("totem_of_undying"),
                roll,
                emissive: true,
                firework: None,
            });
        }
        self.trim();
    }

    /// Melee hit critical sparkles.
    pub fn spawn_crit_stars(&mut self, hit_pos: Vec3) {
        for _ in 0..10 {
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 3.2,
                0.8 + self.next_f32() * 2.2,
                (self.next_f32() - 0.5) * 3.2,
            );
            self.particles.push(Particle {
                pos: hit_pos,
                vel,
                gravity: 6.0,
                color: [0.98, 0.88, 0.45],
                size: 0.055,
                life: 0.42,
                max_life: 0.42,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("crit"),
                roll: 0.0,
                emissive: true,
                firework: None,
            });
        }
        self.trim();
    }

    /// Vanilla white smoke cloud when a defeated mob despawns.
    pub fn spawn_death_puff(&mut self, pos: Vec3) {
        for _ in 0..14 {
            let vel = Vec3::new(
                (self.next_f32() - 0.5) * 1.6,
                0.6 + self.next_f32() * 1.4,
                (self.next_f32() - 0.5) * 1.6,
            );
            let shade = 0.82 + self.next_f32() * 0.16;
            let jitter = Vec3::new(
                (self.next_f32() - 0.5) * 0.5,
                (self.next_f32() - 0.5) * 0.5,
                (self.next_f32() - 0.5) * 0.5,
            );
            self.particles.push(Particle {
                pos: pos + jitter,
                vel,
                gravity: -0.6,
                color: [shade, shade, shade],
                size: 0.11,
                life: 0.70,
                max_life: 0.70,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("poof"),
                roll: 0.0,
                emissive: false,
                firework: None,
            });
        }
        self.trim();
    }

    /// Gentle drifting autumn poplar / cherry blossom ambient leaf particle falling from tree canopies.
    pub fn spawn_ambient_leaf(&mut self, pos: Vec3, color: [f32; 3]) {
        let drift_x = (self.next_f32() - 0.5) * 0.45 + 0.14;
        let drift_z = (self.next_f32() - 0.5) * 0.45;
        let life = 2.8 + self.next_f32() * 1.8;
        let ox = self.next_f32() * 0.8 + 0.1;
        let oz = self.next_f32() * 0.8 + 0.1;
        let vy = -0.42 - self.next_f32() * 0.25;
        self.particles.push(Particle {
            pos: pos + Vec3::new(ox, -0.05, oz),
            vel: Vec3::new(drift_x, vy, drift_z),
            gravity: 0.18,
            color,
            size: 0.085,
            life,
            max_life: life,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Solid,
            roll: 0.0,
            emissive: false,
            firework: None,
        });
        self.trim();
    }

    /// Tall, slow-rising billowy campfire smoke plume (Vanilla campfire / soul_campfire).
    pub fn spawn_campfire_smoke(&mut self, origin: Vec3, is_soul: bool) {
        let ox = (self.next_f32() - 0.5) * 0.34;
        let oz = (self.next_f32() - 0.5) * 0.34;
        let vx = (self.next_f32() - 0.5) * 0.14;
        let vz = (self.next_f32() - 0.5) * 0.14;
        let vy = 0.72 + self.next_f32() * 0.36;
        let shade = 0.42 + self.next_f32() * 0.16;
        let color = if is_soul {
            [shade * 0.65, shade * 0.92, shade]
        } else {
            [shade, shade, shade]
        };
        let life = 3.2 + self.next_f32() * 1.4;
        self.particles.push(Particle {
            pos: origin + Vec3::new(ox, 0.0, oz),
            vel: Vec3::new(vx, vy, vz),
            gravity: -0.06,
            color,
            size: 0.22,
            life,
            max_life: life,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("campfire_cosy_smoke"),
            roll: 0.0,
            emissive: false,
            firework: None,
        });
        self.trim();
    }

    /// Soft translucent white steam wisp rising from 26.4.1 sulfur hot springs.
    /// 1.13 Update Aquatic: Rising Soul Sand or sinking Magma Block bubble column particles.
    pub fn spawn_bubble_column(&mut self, block_pos: Vec3, upward: bool) {
        let col = if upward {
            [0.76, 0.94, 1.0]
        } else {
            [0.36, 0.72, 0.88]
        };
        let vy = if upward {
            2.4 + self.next_f32() * 1.1
        } else {
            -(1.6 + self.next_f32() * 0.9)
        };
        let px = 0.15 + self.next_f32() * 0.7;
        let py = 0.25 + self.next_f32() * 0.6;
        let pz = 0.15 + self.next_f32() * 0.7;
        let vx = (self.next_f32() - 0.5) * 0.28;
        let vz = (self.next_f32() - 0.5) * 0.28;
        let size = 0.065 + self.next_f32() * 0.035;
        let life = 0.65 + self.next_f32() * 0.45;
        self.particles.push(Particle {
            pos: block_pos + Vec3::new(px, py, pz),
            vel: Vec3::new(vx, vy, vz),
            gravity: 0.0,
            color: col,
            size,
            life,
            max_life: 1.10,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: if upward {
                ParticleSprite::Named("bubble_column_up")
            } else {
                ParticleSprite::Named("bubble")
            },
            roll: 0.0,
            emissive: false,
            firework: None,
        });
        self.trim();
    }

    /// 1.15 Buzzy Bees: Golden slow-falling honey drip beneath beehives / bee nests.
    pub fn spawn_honey_drip(&mut self, block_pos: Vec3) {
        let px = 0.15 + self.next_f32() * 0.7;
        let pz = 0.15 + self.next_f32() * 0.7;
        let life = 0.95 + self.next_f32() * 0.4;
        self.particles.push(Particle {
            pos: block_pos + Vec3::new(px, -0.04, pz),
            vel: Vec3::new(0.0, -0.25, 0.0),
            gravity: 2.2,
            color: [0.98, 0.74, 0.12],
            size: 0.052,
            life,
            max_life: 1.35,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("dripping_honey"),
            roll: 0.0,
            emissive: false,
            firework: None,
        });
        self.trim();
    }

    pub fn spawn_steam_wisp(&mut self, origin: Vec3) {
        let ox = self.next_f32() * 0.8 + 0.1;
        let oz = self.next_f32() * 0.8 + 0.1;
        let vx = (self.next_f32() - 0.5) * 0.18;
        let vz = (self.next_f32() - 0.5) * 0.18;
        let vy = 0.48 + self.next_f32() * 0.28;
        let shade = 0.86 + self.next_f32() * 0.12;
        let life = 2.0 + self.next_f32() * 1.1;
        self.particles.push(Particle {
            pos: origin + Vec3::new(ox, 0.92, oz),
            vel: Vec3::new(vx, vy, vz),
            gravity: -0.04,
            color: [shade, shade, (shade * 0.96).min(1.0)],
            size: 0.16,
            life,
            max_life: life,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("cloud"),
            roll: 0.0,
            emissive: false,
            firework: None,
        });
        self.trim();
    }

    /// W49: Spawn a 3D firework rocket explosion across all 5 vanilla shapes
    /// (`SmallBall`, `LargeBall`, `Star`, `Creeper`, `Burst`) with primary->fade color lerp,
    /// flight trails, late-stage twinkle, and HDR emissive glow.
    pub fn spawn_firework_explosion(
        &mut self,
        origin: Vec3,
        shape: rc_proto::FireworkShape,
        colors: &[u32],
        fade_colors: &[u32],
        has_trail: bool,
        has_twinkle: bool,
        viewer_pos: Vec3,
    ) {
        use rc_proto::FireworkShape;
        let rgb_of = |hex: u32| -> [f32; 3] {
            [
                ((hex >> 16) & 0xFF) as f32 / 255.0,
                ((hex >> 8) & 0xFF) as f32 / 255.0,
                (hex & 0xFF) as f32 / 255.0,
            ]
        };
        let pick_color = |rng_val: f32, list: &[u32], fallback: [f32; 3]| -> [f32; 3] {
            if list.is_empty() {
                fallback
            } else {
                let idx = ((rng_val * list.len() as f32) as usize).min(list.len() - 1);
                rgb_of(list[idx])
            }
        };

        // Central bright burst flash
        self.particles.push(Particle {
            pos: origin,
            vel: Vec3::ZERO,
            gravity: 0.0,
            color: [1.0, 0.98, 0.92],
            size: 1.35,
            life: 0.22,
            max_life: 0.22,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            hang_time: 0.0,
            splash_on_land: false,
            sprite: ParticleSprite::Named("explosion"),
            roll: 0.0,
            emissive: true,
            firework: None,
        });

        // Basis facing the player for planar shapes (Star & Creeper)
        let to_viewer = (viewer_pos - origin).normalize_or_zero();
        let fwd = if to_viewer.length_squared() < 1e-4 {
            Vec3::Z
        } else {
            to_viewer
        };
        let up_ref = if fwd.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
        let right = up_ref.cross(fwd).normalize_or_zero();
        let up = fwd.cross(right).normalize_or_zero();

        let emit_spark = |this: &mut Self, dir: Vec3, speed: f32, size: f32, life_base: f32| {
            let r1 = this.next_f32();
            let r2 = this.next_f32();
            let r3 = this.next_f32();
            let base_color = pick_color(r1, colors, [1.0, 0.85, 0.35]);
            let fade_color = if fade_colors.is_empty() {
                None
            } else {
                Some(pick_color(r2, fade_colors, [1.0, 1.0, 1.0]))
            };
            let life = life_base + r3 * 0.35;
            this.particles.push(Particle {
                pos: origin,
                vel: dir * speed,
                gravity: 2.8,
                color: base_color,
                size,
                life,
                max_life: life,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("firework"),
                roll: 0.0,
                emissive: true,
                firework: Some(FireworkSpark {
                    base_color,
                    fade_color,
                    has_trail,
                    has_twinkle,
                    drag: 0.915,
                    trail_accum: 0.0,
                }),
            });
        };

        match shape {
            FireworkShape::SmallBall | FireworkShape::LargeBall => {
                let is_large = shape == FireworkShape::LargeBall;
                let count = if is_large { 96 } else { 56 };
                let spd_min = if is_large { 7.6 } else { 4.2 };
                let spd_span = if is_large { 1.8 } else { 1.2 };
                let size = if is_large { 0.25 } else { 0.19 };
                let life_base = if is_large { 1.45 } else { 1.05 };
                let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
                for i in 0..count {
                    let y = 1.0 - (i as f32 / (count - 1).max(1) as f32) * 2.0;
                    let radius = (1.0 - y * y).max(0.0).sqrt();
                    let theta = golden * i as f32;
                    let jitter = Vec3::new(
                        (self.next_f32() - 0.5) * 0.14,
                        (self.next_f32() - 0.5) * 0.14,
                        (self.next_f32() - 0.5) * 0.14,
                    );
                    let dir = (Vec3::new(theta.cos() * radius, y, theta.sin() * radius) + jitter)
                        .normalize_or_zero();
                    let spd = spd_min + self.next_f32() * spd_span;
                    emit_spark(self, dir, spd, size, life_base);
                }
            }
            FireworkShape::Star => {
                let points = 5.0_f32;
                let count = 80;
                for i in 0..count {
                    let t = i as f32 / count as f32;
                    let angle = t * std::f32::consts::TAU;
                    // 5-pointed star polar contour interpolating outer (1.0) <-> inner (0.40)
                    let sector = (angle * points / std::f32::consts::TAU).fract();
                    let tri = 1.0 - (sector * 2.0 - 1.0).abs();
                    let r = 0.40 + 0.60 * tri;
                    let z_off = (self.next_f32() - 0.5) * 0.18;
                    let dir = right * (angle.cos() * r) + up * (angle.sin() * r) + fwd * z_off;
                    let spd = 7.4 + (self.next_f32() - 0.5) * 0.9;
                    emit_spark(self, dir, spd, 0.22, 1.35);
                }
            }
            FireworkShape::Creeper => {
                // Iconic 8x8 pixel Creeper face dot-matrix facing the player
                const FACE: [&str; 8] = [
                    "........", ".XX..XX.", ".XX..XX.", "...XX...", "..XXXX..", "..XXXX..",
                    "..X..X..", "........",
                ];
                for (row_idx, row) in FACE.iter().enumerate() {
                    for (col_idx, ch) in row.bytes().enumerate() {
                        if ch != b'X' {
                            continue;
                        }
                        for _ in 0..2 {
                            let u = (col_idx as f32 - 3.5) / 3.5 + (self.next_f32() - 0.5) * 0.08;
                            let v = (3.5 - row_idx as f32) / 3.5 + (self.next_f32() - 0.5) * 0.08;
                            let z = (self.next_f32() - 0.5) * 0.10;
                            let dir = right * u + up * v + fwd * z;
                            let spd = 6.2 + (self.next_f32() - 0.5) * 0.4;
                            emit_spark(self, dir, spd, 0.24, 1.40);
                        }
                    }
                }
            }
            FireworkShape::Burst => {
                let count = 64;
                for _ in 0..count {
                    let yaw = self.next_f32() * std::f32::consts::TAU;
                    let elev = 0.25 + self.next_f32() * 0.75;
                    let horiz = (1.0 - elev * elev).max(0.0).sqrt();
                    let dir =
                        Vec3::new(yaw.cos() * horiz, elev, yaw.sin() * horiz).normalize_or_zero();
                    let spd = 4.8 + self.next_f32() * 3.8;
                    emit_spark(self, dir, spd, 0.21, 1.25);
                }
            }
        }
        self.trim();
    }

    /// Step all particles; ceiling drips condense during `hang_time`, then fall and splash on solid ground.
    pub fn step_with_ground<F>(&mut self, dt: f32, mut is_solid_at: F)
    where
        F: FnMut(i32, i32, i32) -> bool,
    {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let mut land_splashes = std::mem::take(&mut self.land_splashes_buf);
        land_splashes.clear();
        let mut trail_spawns = std::mem::take(&mut self.trail_spawns_buf);
        trail_spawns.clear();
        for p in &mut self.particles {
            p.life -= dt;
            if p.hang_time > 0.0 {
                p.hang_time = (p.hang_time - dt).max(0.0);
                continue;
            }
            if let Some(fw) = p.firework.as_mut() {
                let drag = fw.drag.powf(dt * 20.0);
                p.vel *= drag;
                let age = (p.max_life - p.life).max(0.0);
                let t = (age / p.max_life.max(0.01)).clamp(0.0, 1.0);
                let col = if let Some(fc) = fw.fade_color {
                    [
                        fw.base_color[0] + (fc[0] - fw.base_color[0]) * t,
                        fw.base_color[1] + (fc[1] - fw.base_color[1]) * t,
                        fw.base_color[2] + (fc[2] - fw.base_color[2]) * t,
                    ]
                } else {
                    fw.base_color
                };
                if fw.has_twinkle && t > 0.62 {
                    let flicker = (age * 38.0 + p.pos.x * 7.0 + p.pos.z * 5.0).sin() * 0.5 + 0.5;
                    let boost = if flicker > 0.65 { 1.45 } else { 0.25 };
                    p.color = [
                        (col[0] * boost).min(1.8),
                        (col[1] * boost).min(1.8),
                        (col[2] * boost).min(1.8),
                    ];
                } else {
                    p.color = col;
                }
                if fw.has_trail && t < 0.78 {
                    fw.trail_accum += dt;
                    if fw.trail_accum >= 0.055 {
                        fw.trail_accum = 0.0;
                        trail_spawns.push((p.pos, col));
                    }
                }
            }
            p.vel.y -= p.gravity * dt;
            match p.sprite {
                ParticleSprite::Named("cherry_leaves")
                | ParticleSprite::Named("pale_oak_leaves") => {
                    let age = p.max_life - p.life;
                    p.roll += dt * 1.4;
                    let sway_x = (age * 2.1 + p.pos.z * 0.7).sin() * 0.28;
                    let sway_z = (age * 1.7 + p.pos.x * 0.7).cos() * 0.22;
                    p.pos += Vec3::new(
                        (p.vel.x + sway_x) * dt,
                        p.vel.y * dt,
                        (p.vel.z + sway_z) * dt,
                    );
                }
                ParticleSprite::Named("bubble_column_up") => {
                    let age = p.max_life - p.life;
                    p.pos += Vec3::new(
                        (age * 7.5).cos() * 0.14 * dt,
                        p.vel.y * dt,
                        (age * 7.5).sin() * 0.14 * dt,
                    );
                }
                ParticleSprite::Named("campfire_cosy_smoke")
                | ParticleSprite::Named("campfire_signal_smoke") => {
                    p.roll += dt * 0.35;
                    p.size = (p.size + dt * 0.045).min(0.42);
                    p.pos += p.vel * dt;
                }
                _ => {
                    p.pos += p.vel * dt;
                }
            }
            if p.splash_on_land && p.vel.y < -0.2 {
                let bx = p.pos.x.floor() as i32;
                let by = p.pos.y.floor() as i32;
                let bz = p.pos.z.floor() as i32;
                if is_solid_at(bx, by, bz) {
                    p.life = 0.0;
                    land_splashes.push(Vec3::new(p.pos.x, (by + 1) as f32 + 0.02, p.pos.z));
                }
            }
        }
        self.particles.retain(|p| p.life > 0.0);
        for sp in land_splashes.drain(..) {
            self.spawn_rain_splash(sp);
        }
        for (pos, col) in trail_spawns.drain(..) {
            if self.particles.len() + 20 >= self.max_particles.max(256) {
                break;
            }
            self.particles.push(Particle {
                pos,
                vel: Vec3::new(0.0, 0.12, 0.0),
                gravity: 0.2,
                color: [
                    0.75 + col[0] * 0.25,
                    0.75 + col[1] * 0.25,
                    0.75 + col[2] * 0.25,
                ],
                size: 0.095,
                life: 0.28,
                max_life: 0.28,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                hang_time: 0.0,
                splash_on_land: false,
                sprite: ParticleSprite::Named("firework"),
                roll: 0.0,
                emissive: true,
                firework: None,
            });
        }
        self.land_splashes_buf = land_splashes;
        self.trail_spawns_buf = trail_spawns;
    }

    pub fn slice(&self) -> &[Particle] {
        &self.particles
    }

    /// W50: Return the single-batch slice matching `video_settings.particles` tier (`All`/`Decreased`/`Minimal`).
    pub fn slice_for_tier(&mut self, tier: u8) -> &[Particle] {
        match tier {
            0 => &self.particles,
            1 => {
                let n = self.particles.len().min(1024);
                &self.particles[..n]
            }
            _ => {
                self.filtered_buf.clear();
                for p in &self.particles {
                    if p.is_critical_feedback() {
                        self.filtered_buf.push(p.clone());
                        if self.filtered_buf.len() >= 256 {
                            break;
                        }
                    }
                }
                &self.filtered_buf
            }
        }
    }
}

impl Particle {
    /// W50: Large translucent smoke/explosion/gust puffs that benefit from soft ground-edge fading.
    pub fn is_soft_particle(&self) -> bool {
        matches!(
            self.sprite,
            ParticleSprite::Named(
                "campfire_cosy_smoke"
                    | "campfire_signal_smoke"
                    | "explosion"
                    | "explosion_emitter"
                    | "gust"
                    | "small_gust"
                    | "gust_emitter_large"
                    | "gust_emitter_small"
                    | "large_smoke"
                    | "cloud"
                    | "poof"
            )
        )
    }

    /// W50: Essential block-break & combat feedback retained under `Minimal` (tier 2) particles.
    pub fn is_critical_feedback(&self) -> bool {
        if self.firework.is_some() {
            return true;
        }
        matches!(
            self.sprite,
            ParticleSprite::BlockChip
                | ParticleSprite::Named(
                    "crit"
                        | "enchanted_hit"
                        | "sweep_attack"
                        | "damage_indicator"
                        | "explosion"
                        | "explosion_emitter"
                        | "sonic_boom"
                )
        )
    }
}

fn block_particle_color(block: BlockStateId) -> [f32; 3] {
    match block {
        STONE | COBBLESTONE | FURNACE => [0.52, 0.54, 0.56],
        DIRT => [0.49, 0.34, 0.22],
        GRASS | TALL_GRASS => [0.36, 0.68, 0.28],
        SAND => [0.85, 0.78, 0.52],
        OAK_LOG | OAK_PLANKS | OAK_SLAB | CRAFTING_TABLE | CHEST => [0.58, 0.44, 0.26],
        OAK_LEAVES => [0.28, 0.60, 0.24],
        GLASS => [0.82, 0.92, 0.98],
        COAL_ORE => [0.26, 0.28, 0.30],
        IRON_ORE => [0.68, 0.56, 0.48],
        GOLD_ORE => [0.90, 0.76, 0.28],
        DIAMOND_ORE => [0.35, 0.88, 0.90],
        BRICKS => [0.62, 0.36, 0.28],
        TORCH | GLOWSTONE => [0.98, 0.82, 0.38],
        POPPY => [0.86, 0.20, 0.20],
        _ => [0.65, 0.65, 0.65],
    }
}
