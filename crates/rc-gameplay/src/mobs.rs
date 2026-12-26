//! Vanilla mob AI, passive/hostile species, articulated skeletal animation state,
//! head look-at, death tilt-over animation, Creeper fuse swelling, melee combat & loot drops.

use glam::Vec3;
use rc_world::{BlockRegistry, World};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[allow(dead_code)]
pub enum MobKind {
    Pig,
    Cow,
    Sheep,
    Chicken,
    Villager,
    Zombie,
    Skeleton,
    Creeper,
    Spider,
    Enderman,
    Slime,
    Ghast,
    Blaze,
    IronGolem,
    Wolf,
}

impl MobKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pig => "PIG",
            Self::Cow => "COW",
            Self::Sheep => "SHEEP",
            Self::Chicken => "CHICKEN",
            Self::Villager => "VILLAGER",
            Self::Zombie => "ZOMBIE",
            Self::Skeleton => "SKELETON",
            Self::Creeper => "CREEPER",
            Self::Spider => "SPIDER",
            Self::Enderman => "ENDERMAN",
            Self::Slime => "SLIME",
            Self::Ghast => "GHAST",
            Self::Blaze => "BLAZE",
            Self::IronGolem => "IRON GOLEM",
            Self::Wolf => "WOLF",
        }
    }

    pub fn is_hostile(self) -> bool {
        matches!(
            self,
            Self::Zombie
                | Self::Skeleton
                | Self::Creeper
                | Self::Spider
                | Self::Slime
                | Self::Ghast
                | Self::Blaze
        )
    }

    pub fn is_undead(self) -> bool {
        matches!(self, Self::Zombie | Self::Skeleton)
    }

    pub fn is_neutral(self) -> bool {
        matches!(self, Self::Enderman | Self::IronGolem | Self::Wolf)
    }

    pub fn max_health(self) -> f32 {
        match self {
            Self::Chicken => 4.0,
            Self::Sheep | Self::Wolf => 8.0,
            Self::Pig | Self::Cow | Self::Ghast => 10.0,
            Self::Spider | Self::Slime => 16.0,
            Self::Zombie | Self::Skeleton | Self::Creeper | Self::Villager | Self::Blaze => 20.0,
            Self::Enderman => 40.0,
            Self::IronGolem => 100.0,
        }
    }

    /// Authentic Vanilla mob drop item IDs backed by `rc_data::items::build_vanilla_item_catalog()`.
    pub fn loot_drop_id(self) -> Option<&'static str> {
        match self {
            Self::Pig | Self::Chicken => Some("cooked_beef"),
            Self::Cow => Some("leather"),
            Self::Sheep => Some("wool"),
            Self::Zombie | Self::IronGolem => Some("iron_ingot"),
            Self::Skeleton => Some("arrow"),
            Self::Creeper => Some("coal"),
            Self::Spider => Some("string"),
            Self::Enderman => Some("ender_pearl"),
            Self::Ghast => Some("ghast_tear"),
            Self::Blaze => Some("blaze_rod"),
            Self::Villager | Self::Slime | Self::Wolf => None,
        }
    }

    /// Authentic Vanilla Java XP orb points dropped on mob death.
    pub fn xp_points(self) -> u32 {
        match self {
            Self::Pig | Self::Cow | Self::Sheep | Self::Chicken => 2,
            Self::Slime => 4,
            Self::Zombie
            | Self::Skeleton
            | Self::Creeper
            | Self::Spider
            | Self::Enderman
            | Self::Ghast => 5,
            Self::Blaze => 10,
            Self::Villager | Self::IronGolem | Self::Wolf => 0,
        }
    }

    pub fn loot_drop(self) -> (&'static str, u8, f32) {
        match self {
            Self::Pig | Self::Chicken => ("cooked_beef", 2, 0.25),
            Self::Cow => ("leather", 1, 0.25),
            Self::Sheep => ("wool", 1, 0.20),
            Self::Villager | Self::Wolf => ("", 0, 0.0),
            Self::Slime => ("", 0, 0.30),
            Self::Zombie => ("iron_ingot", 1, 0.45),
            Self::Skeleton => ("arrow", 2, 0.45),
            Self::Creeper => ("coal", 3, 0.55),
            Self::Spider => ("string", 1, 0.40),
            Self::Enderman => ("ender_pearl", 1, 0.60),
            Self::Ghast => ("ghast_tear", 1, 0.55),
            Self::Blaze => ("blaze_rod", 1, 0.65),
            Self::IronGolem => ("iron_ingot", 3, 0.0),
        }
    }

    /// Canonical `minecraft:entity_type` resource name for local sandbox mobs.
    pub fn entity_type_name(self) -> &'static str {
        match self {
            Self::Pig => "minecraft:pig",
            Self::Cow => "minecraft:cow",
            Self::Sheep => "minecraft:sheep",
            Self::Zombie => "minecraft:zombie",
            Self::Skeleton => "minecraft:skeleton",
            Self::Creeper => "minecraft:creeper",
            Self::Chicken => "minecraft:chicken",
            Self::Spider => "minecraft:spider",
            Self::Villager => "minecraft:villager",
            Self::Enderman => "minecraft:enderman",
            Self::Slime => "minecraft:slime",
            Self::Ghast => "minecraft:ghast",
            Self::Blaze => "minecraft:blaze",
            Self::IronGolem => "minecraft:iron_golem",
            Self::Wolf => "minecraft:wolf",
        }
    }
}

#[derive(Clone, Debug)]
pub struct MobEntity {
    #[allow(dead_code)]
    pub id: i32,
    pub kind: MobKind,
    pub pos: Vec3,
    pub prev_pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    /// Relative head yaw offset (turns smoothly toward player when nearby).
    pub head_yaw: f32,
    /// Head pitch angle (radians, positive = looking up).
    pub head_pitch: f32,
    /// Cumulative limb walk distance (`sin(walk_phase * 0.6662)` matches Vanilla gait).
    pub walk_phase: f32,
    /// Smoothed `[0..1]` limb swing amplitude so legs return cleanly to rest when idle.
    pub limb_swing_amount: f32,
    pub health: f32,
    pub hurt_flash: f32,
    /// `0.0` while alive; counts `0.0 -> 0.65` during Vanilla 90-degree sideways death tilt.
    pub death_timer: f32,
    /// Creeper fuse timer in seconds (`0.0 -> 1.5` before exploding).
    pub fuse_secs: f32,
    /// Creeper fuse swelling `[0..1]`.
    pub swell: f32,
    /// Accumulated sunlight/fire burn timer in seconds.
    pub fire_ticks: f32,
    /// Neutral mob provocation flag (Enderman / Iron Golem / Wolf).
    pub aggro: bool,
    pub attack_cooldown: f32,
    pub ai_timer: f32,
    pub move_dir: Vec3,
}

impl MobEntity {
    pub fn is_dying(&self) -> bool {
        self.health <= 0.0
    }

    /// Normalized `[0..1]` death tilt progress for 90-degree sideways fall animation.
    pub fn death_progress(&self) -> f32 {
        if self.health > 0.0 {
            0.0
        } else {
            (self.death_timer / 0.65).clamp(0.0, 1.0)
        }
    }
}

pub struct MeleeHitOutcome {
    pub mob_name: &'static str,
    pub mob_pos: Vec3,
    pub killed: bool,
    pub loot_item: Option<(&'static str, u8)>,
    pub xp: u32,
}

pub struct MobStore {
    pub mobs: Vec<MobEntity>,
    /// Positions where a mob just finished its death animation (to spawn Vanilla white puff).
    pub recent_death_puffs: Vec<Vec3>,
    /// Positions where a Creeper just detonated this step.
    pub recent_explosions: Vec<Vec3>,
    next_id: i32,
    rng: u64,
}

impl MobStore {
    pub fn new() -> Self {
        Self {
            mobs: Vec::new(),
            recent_death_puffs: Vec::new(),
            recent_explosions: Vec::new(),
            next_id: 100,
            rng: 0xA24B_AED4_963E_E407,
        }
    }

    fn next_f32(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.rng >> 40) as f32) / ((1u32 << 24) as f32)
    }

    pub fn spawn(&mut self, kind: MobKind, pos: Vec3) {
        let id = self.next_id;
        self.next_id += 1;
        let yaw = self.next_f32() * std::f32::consts::TAU;
        self.mobs.push(MobEntity {
            id,
            kind,
            pos,
            prev_pos: pos,
            vel: Vec3::ZERO,
            yaw,
            head_yaw: 0.0,
            head_pitch: 0.0,
            walk_phase: 0.0,
            limb_swing_amount: 0.0,
            health: kind.max_health(),
            hurt_flash: 0.0,
            death_timer: 0.0,
            fuse_secs: 0.0,
            swell: 0.0,
            fire_ticks: 0.0,
            aggro: false,
            attack_cooldown: 0.0,
            ai_timer: 1.5,
            move_dir: Vec3::ZERO,
        });
    }

    #[allow(dead_code)]
    pub fn spawn_starter_mobs(&mut self, world: &World, registry: &BlockRegistry) {
        self.mobs.clear();
        let spawns = [
            (MobKind::Pig, -7.5, 4.5),
            (MobKind::Cow, -11.5, -5.5),
            (MobKind::Sheep, 4.5, -9.5),
            (MobKind::Sheep, 15.5, 8.5),
            (MobKind::Chicken, -3.5, 9.5),
            (MobKind::Villager, 6.5, 5.5),
            (MobKind::Zombie, -22.5, 16.5),
            (MobKind::Skeleton, 24.5, -18.5),
            (MobKind::Creeper, 18.5, 22.5),
            (MobKind::Spider, -26.5, -14.5),
        ];
        for (kind, x, z) in spawns {
            let (x, z): (f32, f32) = (x, z);
            let y = ground_height(world, registry, x.floor() as i32, z.floor() as i32) as f32;
            self.spawn(kind, Vec3::new(x, y, z));
        }
    }

    /// Step mob wandering, hostile chasing, head look-at, death tilt & melee attacks.
    /// Returns damage dealt to the player this step.
    pub fn step(
        &mut self,
        dt: f32,
        player_pos: Vec3,
        is_night: bool,
        survival: bool,
        world: &World,
        registry: &BlockRegistry,
    ) -> f32 {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let mut player_damage = 0.0_f32;
        self.recent_death_puffs.clear();
        self.recent_explosions.clear();
        let count = self.mobs.len();
        for i in 0..count {
            let r1 = self.next_f32();
            let r2 = self.next_f32();
            let r3 = self.next_f32();
            let explosions = &mut self.recent_explosions;
            let mob = &mut self.mobs[i];
            mob.prev_pos = mob.pos;

            if mob.is_dying() {
                mob.death_timer += dt;
                mob.hurt_flash = 0.85;
                mob.limb_swing_amount = (mob.limb_swing_amount - dt * 4.0).max(0.0);
                continue;
            }

            mob.hurt_flash = (mob.hurt_flash - dt * 3.2).max(0.0);
            mob.attack_cooldown = (mob.attack_cooldown - dt).max(0.0);
            mob.ai_timer -= dt;

            if mob.kind.is_undead()
                && !is_night
                && !is_in_water(world, registry, mob.pos)
                && is_exposed_to_sky(world, registry, mob.pos)
            {
                mob.fire_ticks = (mob.fire_ticks + dt).min(8.0);
                mob.health -= 2.0 * dt;
                mob.hurt_flash = mob.hurt_flash.max(0.35);
                if mob.health <= 0.0 {
                    continue;
                }
            } else {
                mob.fire_ticks = (mob.fire_ticks - dt * 2.0).max(0.0);
            }

            if mob.kind == MobKind::Enderman && is_in_water(world, registry, mob.pos) {
                mob.health -= 1.0;
                mob.hurt_flash = 0.85;
                mob.pos = teleport_near(mob.pos, world, registry, r1, r2, r3);
                mob.vel = Vec3::ZERO;
                if mob.health <= 0.0 {
                    continue;
                }
            }

            let to_player = player_pos - mob.pos;
            let horiz_dist = Vec3::new(to_player.x, 0.0, to_player.z).length();

            if horiz_dist < 8.5 && horiz_dist > 0.1 {
                let target_yaw = to_player.x.atan2(to_player.z);
                let mut rel_yaw = (target_yaw - mob.yaw + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                rel_yaw = rel_yaw.clamp(-0.95, 0.95);
                let eye_h = match mob.kind {
                    MobKind::Enderman => 2.55,
                    MobKind::IronGolem => 2.25,
                    k if k.is_hostile() || k == MobKind::Villager => 1.55,
                    _ => 0.78,
                };
                let target_pitch = ((player_pos.y + 1.5 - (mob.pos.y + eye_h)) / horiz_dist)
                    .atan()
                    .clamp(-0.65, 0.65);
                let lerp = (dt * 7.0).min(1.0);
                mob.head_yaw += (rel_yaw - mob.head_yaw) * lerp;
                mob.head_pitch += (target_pitch - mob.head_pitch) * lerp;
            } else {
                let lerp = (dt * 4.0).min(1.0);
                mob.head_yaw *= 1.0 - lerp;
                mob.head_pitch *= 1.0 - lerp;
            }

            let aggro_range = if is_night { 20.0 } else { 12.0 };
            let chasing = survival
                && ((mob.kind.is_hostile() && horiz_dist < aggro_range)
                    || (mob.kind.is_neutral() && mob.aggro && horiz_dist < 24.0));

            if chasing {
                let dir = Vec3::new(to_player.x, 0.0, to_player.z).normalize_or_zero();
                mob.move_dir = dir;
                mob.yaw = dir.x.atan2(dir.z);
                if mob.kind == MobKind::Creeper {
                    if horiz_dist <= 3.0 {
                        mob.fuse_secs = (mob.fuse_secs + dt).min(1.5);
                        mob.swell = (mob.fuse_secs / 1.5).clamp(0.0, 1.0);
                        mob.move_dir = Vec3::ZERO;
                        if mob.fuse_secs >= 1.5 && mob.attack_cooldown <= 0.0 {
                            player_damage += 6.0;
                            mob.attack_cooldown = 2.0;
                            explosions.push(mob.pos);
                            mob.fuse_secs = 0.0;
                            mob.swell = 0.0;
                            mob.health = 0.0;
                        }
                    } else if horiz_dist > 6.0 {
                        mob.fuse_secs = 0.0;
                        mob.swell = 0.0;
                    } else {
                        mob.fuse_secs = (mob.fuse_secs - dt * 0.75).max(0.0);
                        mob.swell = (mob.fuse_secs / 1.5).clamp(0.0, 1.0);
                    }
                } else if horiz_dist < 1.65 && mob.attack_cooldown <= 0.0 {
                    player_damage += match mob.kind {
                        MobKind::IronGolem => 6.0,
                        MobKind::Enderman => 4.0,
                        MobKind::Zombie | MobKind::Wolf => 3.0,
                        MobKind::Spider => 2.5,
                        _ => 2.0,
                    };
                    mob.attack_cooldown = 1.25;
                }
            } else {
                if !survival || horiz_dist > 6.0 {
                    mob.fuse_secs = 0.0;
                    mob.swell = 0.0;
                } else {
                    mob.fuse_secs = (mob.fuse_secs - dt).max(0.0);
                    mob.swell = (mob.fuse_secs / 1.5).clamp(0.0, 1.0);
                }
                if mob.ai_timer <= 0.0 {
                    mob.ai_timer = 1.8 + r1 * 3.0;
                    if r2 < 0.35 {
                        mob.move_dir = Vec3::ZERO;
                    } else {
                        let ang = r2 * std::f32::consts::TAU;
                        mob.move_dir = Vec3::new(ang.sin(), 0.0, ang.cos());
                        mob.yaw = ang;
                    }
                }
            }

            let speed = match mob.kind {
                MobKind::Spider => 2.9,
                MobKind::Enderman => 3.4,
                MobKind::Wolf => 2.8,
                MobKind::Zombie | MobKind::Skeleton | MobKind::Creeper => 2.3,
                MobKind::IronGolem => 1.7,
                MobKind::Chicken => 1.6,
                _ => 1.4,
            };
            let desired_vel = mob.move_dir * speed;
            mob.vel.x += (desired_vel.x - mob.vel.x) * (dt * 6.0).min(1.0);
            mob.vel.z += (desired_vel.z - mob.vel.z) * (dt * 6.0).min(1.0);
            mob.vel.y -= 18.0 * dt;

            let next_x = mob.pos.x + mob.vel.x * dt;
            let next_z = mob.pos.z + mob.vel.z * dt;
            let gx = next_x.floor() as i32;
            let gz = next_z.floor() as i32;
            let gy = ground_height(world, registry, gx, gz) as f32;

            // Step up 1-block ledges smoothly; avoid walking into deep walls
            if gy <= mob.pos.y + 1.15 {
                mob.pos.x = next_x;
                mob.pos.z = next_z;
                mob.pos.y = (mob.pos.y + mob.vel.y * dt).max(gy);
                if mob.pos.y <= gy + 0.01 {
                    mob.vel.y = 0.0;
                }
            } else {
                mob.move_dir = -mob.move_dir;
                mob.vel.x = 0.0;
                mob.vel.z = 0.0;
            }

            let hspeed = (mob.vel.x * mob.vel.x + mob.vel.z * mob.vel.z).sqrt();
            let target_amp = (hspeed / speed.max(0.5)).clamp(0.0, 1.0);
            mob.limb_swing_amount += (target_amp - mob.limb_swing_amount) * (dt * 8.0).min(1.0);
            if hspeed > 0.08 {
                mob.walk_phase += dt * hspeed * 3.8;
            }
        }

        // Remove mobs that completed their death animation and record death puff positions
        let puffs = &mut self.recent_death_puffs;
        self.mobs.retain(|m| {
            if m.is_dying() && m.death_timer >= 0.65 {
                puffs.push(m.pos + Vec3::new(0.0, 0.7, 0.0));
                false
            } else {
                true
            }
        });

        player_damage
    }

    /// Ray-sphere melee hit test along the player's look vector.
    /// Vanilla passive mob feeding & breeding (e.g. Wheat -> Cow/Sheep/Pig).
    pub fn try_feed_mob(
        &mut self,
        origin: Vec3,
        forward: Vec3,
        max_dist: f32,
    ) -> Option<(Vec3, &'static str)> {
        let fwd = forward.normalize_or_zero();
        let mut best: Option<(usize, f32)> = None;
        for (idx, mob) in self.mobs.iter().enumerate() {
            if mob.is_dying() || mob.kind.is_hostile() {
                continue;
            }
            let to = (mob.pos + Vec3::Y * 0.7) - origin;
            let dist = to.length();
            if dist > max_dist || dist < 0.2 {
                continue;
            }
            let align = to.normalize_or_zero().dot(fwd);
            if align > 0.75 && best.map(|(_, d)| dist < d).unwrap_or(true) {
                best = Some((idx, dist));
            }
        }
        let (idx, _) = best?;
        let kind = self.mobs[idx].kind;
        let pos = self.mobs[idx].pos;
        self.mobs[idx].health = kind.max_health();
        if self.mobs.len() < 48 {
            self.spawn(kind, pos + Vec3::new(0.8, 0.1, 0.8));
        }
        Some((pos + Vec3::Y * 1.1, kind.name()))
    }

    pub fn try_melee_attack(
        &mut self,
        eye_pos: Vec3,
        look_dir: Vec3,
        damage: f32,
        reach: f32,
        world: &World,
        registry: &BlockRegistry,
    ) -> Option<MeleeHitOutcome> {
        let dir = look_dir.normalize_or_zero();
        let mut best: Option<(usize, f32)> = None;

        for (i, mob) in self.mobs.iter().enumerate() {
            if mob.is_dying() {
                continue;
            }
            let center_y = match mob.kind {
                MobKind::Chicken => 0.38,
                MobKind::Spider => 0.45,
                MobKind::Pig | MobKind::Cow | MobKind::Sheep => 0.55,
                _ => 0.95,
            };
            let center = mob.pos + Vec3::new(0.0, center_y, 0.0);
            let to_c = center - eye_pos;
            let proj = to_c.dot(dir);
            if proj < 0.2 || proj > reach {
                continue;
            }
            let closest = eye_pos + dir * proj;
            let radius = if mob.kind == MobKind::Chicken {
                0.55
            } else {
                0.76
            };
            if (closest - center).length() <= radius && best.is_none_or(|(_, d)| proj < d) {
                best = Some((i, proj));
            }
        }

        let (idx, _) = best?;
        let r1 = self.next_f32();
        let r2 = self.next_f32();
        let r3 = self.next_f32();
        let mob = &mut self.mobs[idx];
        mob.health -= damage;
        mob.hurt_flash = 1.0;
        let kb = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
        mob.vel += kb * 5.2 + Vec3::new(0.0, 4.2, 0.0);

        if mob.kind.is_neutral() && mob.health > 0.0 {
            mob.aggro = true;
        }
        if mob.kind == MobKind::Enderman && mob.health > 0.0 {
            mob.pos = teleport_near(mob.pos, world, registry, r1, r2, r3);
            mob.vel = Vec3::ZERO;
        }

        let mob_name = mob.kind.name();
        let mob_pos = mob.pos + Vec3::new(0.0, 0.85, 0.0);
        if mob.health <= 0.0 {
            let (_, qty, _) = mob.kind.loot_drop();
            let xp = mob.kind.xp_points();
            let loot_item = mob.kind.loot_drop_id().map(|id| (id, qty));
            Some(MeleeHitOutcome {
                mob_name,
                mob_pos,
                killed: true,
                loot_item,
                xp,
            })
        } else {
            Some(MeleeHitOutcome {
                mob_name,
                mob_pos,
                killed: false,
                loot_item: None,
                xp: 0,
            })
        }
    }

    /// Return living mob hit spheres `(mob_idx, center_pos, radius)` for projectile tests.
    pub fn hit_targets(&self) -> Vec<(usize, Vec3, f32)> {
        self.mobs
            .iter()
            .enumerate()
            .filter(|(_, m)| !m.is_dying())
            .map(|(i, mob)| {
                let center_y = match mob.kind {
                    MobKind::Chicken => 0.38,
                    MobKind::Spider => 0.45,
                    MobKind::Pig | MobKind::Cow | MobKind::Sheep => 0.55,
                    _ => 0.95,
                };
                let radius = if mob.kind == MobKind::Chicken {
                    0.55
                } else {
                    0.76
                };
                (i, mob.pos + Vec3::new(0.0, center_y, 0.0), radius)
            })
            .collect()
    }

    /// Apply arrow/projectile damage and knockback to a specific mob index.
    pub fn apply_projectile_hit(
        &mut self,
        mob_idx: usize,
        damage: f32,
        knockback_dir: Vec3,
        world: &World,
        registry: &BlockRegistry,
    ) -> Option<MeleeHitOutcome> {
        let r1 = self.next_f32();
        let r2 = self.next_f32();
        let r3 = self.next_f32();
        let mob = self.mobs.get_mut(mob_idx)?;
        if mob.is_dying() {
            return None;
        }
        mob.health -= damage;
        mob.hurt_flash = 1.0;
        let kb = Vec3::new(knockback_dir.x, 0.0, knockback_dir.z).normalize_or_zero();
        mob.vel += kb * 6.0 + Vec3::new(0.0, 4.0, 0.0);
        if mob.kind.is_neutral() && mob.health > 0.0 {
            mob.aggro = true;
        }
        if mob.kind == MobKind::Enderman && mob.health > 0.0 {
            mob.pos = teleport_near(mob.pos, world, registry, r1, r2, r3);
            mob.vel = Vec3::ZERO;
        }
        let mob_name = mob.kind.name();
        let mob_pos = mob.pos + Vec3::new(0.0, 0.85, 0.0);
        if mob.health <= 0.0 {
            let (_, qty, _) = mob.kind.loot_drop();
            let xp = mob.kind.xp_points();
            let loot_item = mob.kind.loot_drop_id().map(|id| (id, qty));
            Some(MeleeHitOutcome {
                mob_name,
                mob_pos,
                killed: true,
                loot_item,
                xp,
            })
        } else {
            Some(MeleeHitOutcome {
                mob_name,
                mob_pos,
                killed: false,
                loot_item: None,
                xp: 0,
            })
        }
    }
}

fn ground_height(world: &World, registry: &BlockRegistry, x: i32, z: i32) -> i32 {
    for y in (1..96).rev() {
        if registry.is_solid(world.get_block(x, y, z)) {
            return y + 1;
        }
    }
    67
}

fn is_exposed_to_sky(world: &World, registry: &BlockRegistry, pos: Vec3) -> bool {
    let x = pos.x.floor() as i32;
    let z = pos.z.floor() as i32;
    let start_y = (pos.y.floor() as i32 + 1).max(1);
    for y in start_y..256 {
        if registry.is_opaque(world.get_block(x, y, z)) {
            return false;
        }
    }
    true
}

fn is_in_water(world: &World, registry: &BlockRegistry, pos: Vec3) -> bool {
    let x = pos.x.floor() as i32;
    let y = pos.y.floor() as i32;
    let z = pos.z.floor() as i32;
    registry.get(world.get_block(x, y, z)).is_water
}

fn teleport_near(
    origin: Vec3,
    world: &World,
    registry: &BlockRegistry,
    r1: f32,
    r2: f32,
    r3: f32,
) -> Vec3 {
    for attempt in 0..8 {
        let a = (r1 + attempt as f32 * 0.137).fract();
        let d = (r2 + attempt as f32 * 0.293).fract();
        let ang = a * std::f32::consts::TAU;
        let dist = 4.0 + d * 8.0;
        let tx = (origin.x + ang.cos() * dist).floor() as i32;
        let tz = (origin.z + ang.sin() * dist).floor() as i32;
        let ty = ground_height(world, registry, tx, tz) as f32;
        let jitter = (r3 - 0.5) * 0.4;
        let candidate = Vec3::new(tx as f32 + 0.5 + jitter, ty, tz as f32 + 0.5 - jitter);
        if !is_in_water(world, registry, candidate) {
            return candidate;
        }
    }
    origin
}

impl Default for MobStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_loot_drop_ids_exist_in_vanilla_catalog() {
        let catalog = rc_data::items::build_vanilla_item_catalog();
        for kind in [
            MobKind::Pig,
            MobKind::Cow,
            MobKind::Sheep,
            MobKind::Chicken,
            MobKind::Villager,
            MobKind::Zombie,
            MobKind::Skeleton,
            MobKind::Creeper,
            MobKind::Spider,
            MobKind::Enderman,
            MobKind::Slime,
            MobKind::Ghast,
            MobKind::Blaze,
            MobKind::IronGolem,
            MobKind::Wolf,
        ] {
            if let Some(id) = kind.loot_drop_id() {
                assert!(
                    catalog.iter().any(|d| d.id == id),
                    "missing loot drop item: {id}"
                );
            }
        }
    }

    #[test]
    fn undead_sunlight_burn_and_creeper_fuse_behave_like_vanilla() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        for x in -4..=4 {
            for z in -4..=4 {
                world.set_block(x, 63, z, rc_world::blocks::STONE);
            }
        }
        let mut store = MobStore::new();
        store.spawn(MobKind::Zombie, Vec3::new(0.0, 64.0, 0.0));
        let hp_before = store.mobs[0].health;
        let _ = store.step(0.1, Vec3::new(30.0, 64.0, 0.0), false, true, &world, &reg);
        assert!(store.mobs[0].health < hp_before);
        assert!(store.mobs[0].fire_ticks > 0.0);

        let mut store2 = MobStore::new();
        store2.spawn(MobKind::Creeper, Vec3::new(0.0, 64.0, 0.0));
        let mut total_dmg = 0.0;
        for _ in 0..16 {
            total_dmg += store2.step(0.1, Vec3::new(1.5, 64.0, 0.0), true, true, &world, &reg);
        }
        assert!(total_dmg >= 6.0);
        assert!(!store2.recent_explosions.is_empty() || store2.mobs[0].health <= 0.0);
    }
}
