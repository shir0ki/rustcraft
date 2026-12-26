//! Vanilla Bow & Arrow Projectiles with Gravity Arc, Block Sticking, and Mob Hits.

use glam::Vec3;
use rc_world::{BlockRegistry, World};

#[derive(Clone, Debug)]
pub struct ArrowEntity {
    pub pos: Vec3,
    pub vel: Vec3,
    pub dir: Vec3,
    pub stuck: bool,
    pub age: f32,
    pub damage: f32,
    pub is_ender_pearl: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProjectileKind {
    Arrow,
    SpectralArrow,
    Trident,
    EnderPearl,
    EyeOfEnder,
    Snowball,
    Egg,
    Potion,
    Fireball,
    SmallFireball,
    WindCharge,
    FishingBobber,
}

#[derive(Copy, Clone, Debug)]
pub struct ArrowRender {
    pub pos: Vec3,
    pub dir: Vec3,
    pub kind: ProjectileKind,
    pub age: f32,
}

/// Compute an orthonormal flight basis aligned with `dir` (`+Z` forward along velocity).
pub fn projectile_basis_from_dir(dir: Vec3) -> glam::Mat3 {
    let norm = dir.normalize_or_zero();
    let forward = if norm.length_squared() < 0.001 {
        Vec3::NEG_Z
    } else {
        norm
    };
    let up_ref = if forward.y.abs() > 0.95 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let right = up_ref.cross(forward).normalize_or_zero();
    let up = forward.cross(right).normalize_or_zero();
    glam::Mat3::from_cols(right, up, forward)
}

#[derive(Clone, Debug)]
pub struct ArrowMobHit {
    pub mob_idx: usize,
    pub hit_pos: Vec3,
    pub knockback_dir: Vec3,
    pub damage: f32,
}

pub struct ProjectileStore {
    arrows: Vec<ArrowEntity>,
}

impl ProjectileStore {
    pub fn new() -> Self {
        Self { arrows: Vec::new() }
    }

    /// Fire a vanilla arrow along `dir` at `speed` blocks/sec (full draw ~36.0).
    #[allow(dead_code)]
    pub fn spawn_arrow(&mut self, origin: Vec3, dir: Vec3, speed: f32) {
        self.spawn_arrow_with_damage(origin, dir, speed, 6.0);
    }

    /// Fire a vanilla arrow with explicit draw-scaled speed & damage.
    pub fn spawn_arrow_with_damage(&mut self, origin: Vec3, dir: Vec3, speed: f32, damage: f32) {
        let norm = dir.normalize_or_zero();
        let d = if norm.length_squared() < 0.001 {
            Vec3::NEG_Z
        } else {
            norm
        };
        let safe_speed = if speed.is_finite() {
            speed.clamp(12.0, 48.0)
        } else {
            12.0
        };
        self.arrows.push(ArrowEntity {
            pos: origin + d * 0.55,
            vel: d * safe_speed,
            dir: d,
            stuck: false,
            age: 0.0,
            damage,
            is_ender_pearl: false,
        });
        if self.arrows.len() > 64 {
            self.arrows.remove(0);
        }
    }

    /// Throw a vanilla Ender Pearl projectile.
    pub fn spawn_ender_pearl(&mut self, origin: Vec3, dir: Vec3) {
        let norm = dir.normalize_or_zero();
        let d = if norm.length_squared() < 0.001 {
            Vec3::NEG_Z
        } else {
            norm
        };
        self.arrows.push(ArrowEntity {
            pos: origin + d * 0.55,
            vel: d * 24.0 + Vec3::Y * 3.0,
            dir: d,
            stuck: false,
            age: 0.0,
            damage: 0.0,
            is_ender_pearl: true,
        });
        if self.arrows.len() > 64 {
            self.arrows.remove(0);
        }
    }

    pub fn len(&self) -> usize {
        self.arrows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.arrows.is_empty()
    }

    /// Step all active arrows: gravity arc, solid block sticking, and mob hit checks.
    /// `mob_centers` is a slice of `(mob_idx, center_pos, radius)` tuples.
    #[allow(dead_code)]
    pub fn step(
        &mut self,
        dt: f32,
        world: &World,
        reg: &BlockRegistry,
        mob_centers: &[(usize, Vec3, f32)],
    ) -> Vec<ArrowMobHit> {
        self.step_with_pearls(dt, world, reg, mob_centers).0
    }

    pub fn step_with_pearls(
        &mut self,
        dt: f32,
        world: &World,
        reg: &BlockRegistry,
        mob_centers: &[(usize, Vec3, f32)],
    ) -> (Vec<ArrowMobHit>, Vec<Vec3>) {
        if !dt.is_finite() || dt <= 0.0 {
            return (Vec::new(), Vec::new());
        }
        let dt = dt.clamp(0.0, 0.25);

        let mut hits = Vec::new();
        let mut pearl_landings = Vec::new();
        let mut i = 0;

        while i < self.arrows.len() {
            let arrow = &mut self.arrows[i];
            arrow.age += dt;
            if arrow.age > 15.0 {
                self.arrows.swap_remove(i);
                continue;
            }

            if arrow.stuck {
                i += 1;
                continue;
            }

            // Vanilla arrow gravity (-16.0 m/s^2) and gentle air drag
            arrow.vel.y -= 16.0 * dt;
            arrow.vel *= (1.0 - 0.12 * dt).max(0.0);
            if arrow.vel.length_squared() > 0.01 {
                arrow.dir = arrow.vel.normalize();
            }

            let start = arrow.pos;
            let disp = arrow.vel * dt;
            let dist = disp.length();
            let steps = (dist / 0.5).ceil().max(1.0) as usize;
            let mut removed = false;

            for s in 1..=steps {
                let t = (s as f32) / (steps as f32);
                let sample = start + disp * t;

                // Check mob collisions along sub-step
                let mut hit_mob = None;
                for &(mob_idx, center, radius) in mob_centers {
                    if sample.distance(center) <= radius + 0.35 {
                        hit_mob = Some(mob_idx);
                        break;
                    }
                }
                if let Some(mob_idx) = hit_mob {
                    let kb = Vec3::new(arrow.dir.x, 0.35, arrow.dir.z).normalize_or_zero();
                    hits.push(ArrowMobHit {
                        mob_idx,
                        hit_pos: sample,
                        knockback_dir: kb,
                        damage: arrow.damage,
                    });
                    self.arrows.swap_remove(i);
                    removed = true;
                    break;
                }

                // Check solid block collision
                let bx = sample.x.floor() as i32;
                let by = sample.y.floor() as i32;
                let bz = sample.z.floor() as i32;
                if reg.get(world.get_block(bx, by, bz)).solid {
                    if arrow.is_ender_pearl {
                        pearl_landings.push(sample - arrow.dir * 0.25);
                        self.arrows.swap_remove(i);
                        removed = true;
                        break;
                    }
                    arrow.pos = sample - arrow.dir * 0.12;
                    arrow.vel = Vec3::ZERO;
                    arrow.stuck = true;
                    break;
                } else {
                    arrow.pos = sample;
                }
            }
            if removed {
                continue;
            }

            i += 1;
        }

        (hits, pearl_landings)
    }

    pub fn render_snapshots(&self) -> Vec<ArrowRender> {
        self.arrows
            .iter()
            .map(|a| ArrowRender {
                pos: a.pos,
                dir: a.dir,
                kind: if a.is_ender_pearl {
                    ProjectileKind::EnderPearl
                } else {
                    ProjectileKind::Arrow
                },
                age: a.age,
            })
            .collect()
    }
}

impl Default for ProjectileStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_arcs_under_gravity_and_sticks_in_solid_ground() {
        let mut world = World::new();
        for x in -5..=40 {
            for z in -5..=5 {
                world.set_block(x, 63, z, rc_world::blocks::STONE);
            }
        }
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut store = ProjectileStore::new();
        store.spawn_arrow(Vec3::new(0.0, 66.0, 0.0), Vec3::new(1.0, 0.1, 0.0), 28.0);

        for _ in 0..80 {
            store.step(0.05, &world, &reg, &[]);
        }
        assert_eq!(store.len(), 1);
        assert!(store.arrows[0].stuck);
    }

    #[test]
    fn arrow_hits_mob_and_despawns() {
        let world = World::new();
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut store = ProjectileStore::new();
        store.spawn_arrow(Vec3::new(0.0, 65.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 30.0);

        let mobs = vec![(0usize, Vec3::new(4.0, 65.0, 0.0), 0.75)];
        let mut total_hits = 0;
        for _ in 0..20 {
            total_hits += store.step(0.03, &world, &reg, &mobs).len();
        }
        assert_eq!(total_hits, 1);
        assert_eq!(store.len(), 0);
    }
}
