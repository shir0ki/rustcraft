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

#[derive(Clone, Debug)]
pub struct Particle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub gravity: f32,
    pub color: [f32; 3],
    pub size: f32,
    pub life: f32,
    pub max_life: f32,
}

#[derive(Default)]
pub struct ParticleStore {
    particles: Vec<Particle>,
    rng: u64,
}

impl ParticleStore {
    pub fn new() -> Self {
        Self {
            particles: Vec::with_capacity(256),
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next_f32(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.rng >> 40) as f32) / ((1u32 << 24) as f32)
    }

    fn trim(&mut self) {
        if self.particles.len() > 640 {
            let drain = self.particles.len() - 640;
            self.particles.drain(0..drain);
        }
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
            });
        }
        self.trim();
    }

    /// Continuous fine block-chip shower spawned on the mined face while holding left-click.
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
            });
        }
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
            });
        }
        self.trim();
    }

    /// Ambient rising smoke & warm flame ember for Torches and Lit Furnaces.
    pub fn spawn_flame_smoke(&mut self, origin: Vec3, is_furnace: bool) {
        let spread = if is_furnace { 0.24 } else { 0.06 };
        let jx = (self.next_f32() - 0.5) * spread;
        let jz = (self.next_f32() - 0.5) * spread;
        // Warm flame core
        let f_vel = Vec3::new((self.next_f32() - 0.5) * 0.12, 0.35 + self.next_f32() * 0.25, (self.next_f32() - 0.5) * 0.12);
        let f_g = 0.68 + self.next_f32() * 0.25;
        self.particles.push(Particle {
            pos: origin + Vec3::new(jx, 0.0, jz),
            vel: f_vel,
            gravity: -0.2,
            color: [1.0, f_g, 0.16],
            size: 0.042,
            life: 0.45,
            max_life: 0.45,
        });
        // Rising gray smoke wisp
        if self.next_f32() < 0.65 {
            let g = 0.24 + self.next_f32() * 0.14;
            let s_vel = Vec3::new((self.next_f32() - 0.5) * 0.18, 0.65 + self.next_f32() * 0.30, (self.next_f32() - 0.5) * 0.18);
            self.particles.push(Particle {
                pos: origin + Vec3::new(jx, 0.08, jz),
                vel: s_vel,
                gravity: -0.4,
                color: [g, g, g],
                size: 0.058,
                life: 0.85,
                max_life: 0.85,
            });
        }
        self.trim();
    }

    /// Mystical floating cyan/indigo glyphs drifting inward toward an Enchanting Table.
    pub fn spawn_enchant_glyph(&mut self, table_top: Vec3) {
        let ang = self.next_f32() * std::f32::consts::TAU;
        let radius = 1.2 + self.next_f32() * 0.9;
        let start = table_top + Vec3::new(ang.cos() * radius, 0.35 + self.next_f32() * 0.65, ang.sin() * radius);
        let dir = (table_top - start) * 0.85;
        self.particles.push(Particle {
            pos: start,
            vel: dir,
            gravity: 0.0,
            color: [0.38, 0.86, 0.98],
            size: 0.045,
            life: 0.95,
            max_life: 0.95,
        });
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
            let jitter = Vec3::new((self.next_f32() - 0.5) * 0.5, (self.next_f32() - 0.5) * 0.5, (self.next_f32() - 0.5) * 0.5);
            self.particles.push(Particle {
                pos: pos + jitter,
                vel,
                gravity: -0.6,
                color: [shade, shade, shade],
                size: 0.11,
                life: 0.70,
                max_life: 0.70,
            });
        }
        self.trim();
    }

    pub fn step(&mut self, dt: f32) {
        for p in &mut self.particles {
            p.life -= dt;
            p.vel.y -= p.gravity * dt;
            p.pos += p.vel * dt;
        }
        self.particles.retain(|p| p.life > 0.0);
    }

    pub fn slice(&self) -> &[Particle] {
        &self.particles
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
