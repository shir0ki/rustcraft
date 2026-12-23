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
    /// Optional Vanilla 16x16 atlas tile ID for textured block-chip particles.
    pub tex_id: Option<u32>,
    /// Sub-tile UV rectangle `[u0, v0, u1, v1]` inside the 16x16 tile (4x4 pixel fragment).
    pub uv_rect: [f32; 4],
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

    /// 26.2 Particle Limit Random Sampling: randomly swap-remove particles when above cap
    /// instead of evicting oldest/newest in flight, keeping dense geysers & bursts uniform.
    fn trim(&mut self) {
        while self.particles.len() > 640 {
            let idx = (self.next_f32() * self.particles.len() as f32) as usize % self.particles.len();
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

    pub fn spawn_block_break_textured(
        &mut self,
        block_pos: [i32; 3],
        block: BlockStateId,
        tex_id: Option<u32>,
        tint: [f32; 3],
    ) {
        let base_col = if tex_id.is_some() { tint } else { block_particle_color(block) };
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
        let base_col = if tex_id.is_some() { tint } else { block_particle_color(block) };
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
            });
        }
        self.trim();
    }

    #[allow(dead_code)]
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
            });
        }
        self.trim();
    }

    /// 1.0.0 Vanilla ceiling drip: blue water or glowing orange-red lava droplet dripping from a 1-block ceiling.
    pub fn spawn_ceiling_drip(&mut self, block_pos: Vec3, is_lava: bool) {
        let pos = Vec3::new(
            block_pos.x + 0.15 + self.next_f32() * 0.70,
            block_pos.y - 0.04,
            block_pos.z + 0.15 + self.next_f32() * 0.70,
        );
        let color = if is_lava { [0.98, 0.38, 0.06] } else { [0.18, 0.50, 0.96] };
        let gravity = if is_lava { 3.2 } else { 8.5 };
        self.particles.push(Particle {
            pos,
            vel: Vec3::new(0.0, -0.15, 0.0),
            gravity,
            color,
            size: if is_lava { 0.065 } else { 0.050 },
            life: 1.4,
            max_life: 1.4,
            tex_id: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        });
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
            0 => ([0.88, 0.20, 0.24], Vec3::new((self.next_f32() - 0.5) * 0.4, 0.15, (self.next_f32() - 0.5) * 0.4), -0.05, 0.045),
            1 => ([0.14, 0.82, 0.78], Vec3::new((self.next_f32() - 0.5) * 0.4, 0.18, (self.next_f32() - 0.5) * 0.4), -0.05, 0.045),
            _ => ([0.68, 0.68, 0.72], Vec3::new(-0.35 + (self.next_f32() - 0.5) * 0.3, -0.25, (self.next_f32() - 0.5) * 0.3), 0.12, 0.040),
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
            size: 0.030,
            life: 0.42,
            max_life: 0.42,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
        });
        // Delicate rising Vanilla gray smoke wisp
        if self.next_f32() < 0.48 {
            let g = 0.26 + self.next_f32() * 0.12;
            let s_vel = Vec3::new((self.next_f32() - 0.5) * 0.14, 0.58 + self.next_f32() * 0.26, (self.next_f32() - 0.5) * 0.14);
            self.particles.push(Particle {
                pos: origin + Vec3::new(jx, 0.16, jz),
                vel: s_vel,
                gravity: -0.32,
                color: [g, g, g],
                size: 0.032,
                life: 0.75,
                max_life: 0.75,
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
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
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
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
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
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
                tex_id: None,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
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
        });
        self.trim();
    }

    /// Soft translucent white steam wisp rising from 26.4.1 sulfur hot springs.
    /// 1.13 Update Aquatic: Rising Soul Sand or sinking Magma Block bubble column particles.
    pub fn spawn_bubble_column(&mut self, block_pos: Vec3, upward: bool) {
        let col = if upward { [0.76, 0.94, 1.0] } else { [0.36, 0.72, 0.88] };
        let vy = if upward { 2.4 + self.next_f32() * 1.1 } else { -(1.6 + self.next_f32() * 0.9) };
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
        });
        self.trim();
    }

    pub fn step(&mut self, dt: f32) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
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
