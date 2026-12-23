//! Pure-CPU 3D entity, mob, block-entity, first-person arm, projectile, particle & rain geometry builders.
//! Extracted from `renderer.rs` to keep GPU pipeline management cleanly separated from voxel mesh emission.

use glam::Vec3;

use crate::camera::Camera;
use crate::renderer::EntityVertex;
use crate::{EntityRenderInfo, HeldItemRenderInfo};

/// Canonical entity archetype mapping both local sandbox IDs (`10..=17`) and
/// official Minecraft Java `26.4.1 (protocol 779)` `minecraft:entity_type` IDs.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum EntityArchetype {
    Player,
    Villager,
    Witch,
    IronGolem,
    CopperGolem,
    HappyGhast,
    Creaking,
    Breeze,
    Warden,
    SulfurCube,
    Slime,
    Chicken,
    Spider,
    Creeper,
    Pig,
    Cow,
    Sheep,
    Zombie,
    Skeleton,
    // 1.9 - 1.15 Iconic Mobs
    Bee,
    Shulker,
    Dolphin,
    Phantom,
    Pillager,
    Ravager,
    Fox,
    Panda,
    // 1.0 - 1.8 Classic Mobs, Bosses & Armor Stand
    ArmorStand,
    Enderman,
    Blaze,
    Ghast,
    EnderDragon,
    Wither,
    Horse,
    Wolf,
    Ocelot,
    Guardian,
    Rabbit,
    /// Non-mob server entities (dropped items, arrows, experience orbs, frames, etc.)
    NonMobItem,
}

impl EntityArchetype {
    /// Exact 1:1 mapping against official Minecraft Java `26.4.1 (protocol 779)` `registries.json`.
    pub fn from_type_id(id: i32) -> Self {
        match id {
            5 => Self::ArmorStand,
            11 => Self::Bee,
            14 => Self::Blaze,
            17 => Self::Breeze,
            26 | 101 | 10 => Self::Chicken,               // chicken, parrot, bat
            28 => Self::CopperGolem,
            30 | 89 => Self::Cow,                         // cow, mooshroom
            31 => Self::Creaking,
            32 => Self::Creeper,
            36 | 27 | 115 | 132 | 63 | 143 => Self::Dolphin, // dolphin, cod, salmon, squid, glow_squid, turtle
            42 => Self::Enderman,
            44 => Self::EnderDragon,
            55 => Self::Fox,
            59 => Self::Ghast,
            60 => Self::HappyGhast,
            65 | 41 => Self::Guardian,                    // guardian, elder_guardian
            68 | 37 | 90 | 19 | 81 => Self::Horse,        // horse, donkey, mule, camel, llama
            73 | 126 => Self::IronGolem,                  // iron_golem, snow_golem
            94 | 21 => Self::Ocelot,                      // ocelot, cat
            99 | 107 => Self::Panda,                      // panda, polar_bear
            102 | 2 | 144 => Self::Phantom,               // phantom, allay, vex
            103 | 66 | 134 | 155 => Self::Pig,            // pig, hoglin, strider, zoglin
            106 | 146 | 47 => Self::Pillager,             // pillager, vindicator, evoker
            113 | 4 | 56 | 7 => Self::Rabbit,             // rabbit, armadillo, frog, axolotl
            114 | 124 => Self::Ravager,                   // ravager, sniffer
            116 | 64 => Self::Sheep,                      // sheep, goat
            117 => Self::Shulker,
            120 | 16 | 133 | 152 => Self::Skeleton,       // skeleton, bogged, stray, wither_skeleton
            122 | 83 => Self::Slime,                      // slime, magma_cube
            129 | 22 | 119 | 43 => Self::Spider,          // spider, cave_spider, silverfish, endermite
            135 => Self::SulfurCube,
            145 | 147 => Self::Villager,                  // villager, wandering_trader
            148 => Self::Warden,
            150 => Self::Witch,
            151 => Self::Wither,
            154 => Self::Wolf,
            156 | 69 | 39 | 104 | 160 => Self::Zombie,    // zombie, husk, drowned, piglin, zombified_piglin
            161 => Self::Player,
            // Non-mob server entities (dropped item, arrows, orbs, minecarts, paintings, item frames, projectiles)
            6 | 48 | 62 | 74 | 76 | 88 | 96 => Self::NonMobItem,
            _ => Self::Player,
        }
    }
}

fn tint_hurt(c: [f32; 3], hurt: f32) -> [f32; 3] {
    let h = hurt.clamp(0.0, 1.0) * 0.65;
    [c[0] * (1.0 - h) + 0.95 * h, c[1] * (1.0 - h) + 0.12 * h, c[2] * (1.0 - h) + 0.12 * h]
}

pub(crate) fn append_voxel_humanoid(out: &mut Vec<EntityVertex>, ent: &EntityRenderInfo) {
    let origin = Vec3::from_array(ent.pos);
    let amp = ent.limb_swing_amount.clamp(0.0, 1.0);
    // Exact Vanilla Minecraft sinusoidal gait: `sin(walk_dist * 0.6662) * 1.4 * limb_swing_amount`
    let swing = (ent.walk_phase * 0.6662).sin() * 0.62 * amp;
    let hurt = ent.hurt_flash;
    let is_sneaking = (ent.metadata_flags & 0x02) != 0; // Vanilla Sneaking / crouching bit
    let is_glowing = (ent.metadata_flags & 0x40) != 0; // 1.9 Spectral Arrow / Glowing outline bit
    let is_gliding = (ent.metadata_flags & 0x80) != 0; // 1.9 Elytra Fall-Flying bit
    let is_swimming_pose = (ent.metadata_flags & 0x10) != 0; // 1.13 Swimming horizontal pose bit
    let death_tilt = glam::Mat3::from_rotation_z(ent.death_progress * std::f32::consts::FRAC_PI_2);
    let pose_pitch = if is_gliding || is_swimming_pose {
        glam::Mat3::from_rotation_x(1.32)
    } else {
        glam::Mat3::IDENTITY
    };
    let rot_y = glam::Mat3::from_rotation_y(ent.yaw) * pose_pitch * death_tilt;
    // 1.9 Glowing Entity Highlight: luminous white-gold spectral bounding rim
    if is_glowing {
        let glow = [1.0, 0.98, 0.72];
        push_entity_box(out, origin, glam::Mat3::from_rotation_y(ent.yaw), Vec3::new(0.0, 0.95, 0.0), Vec3::new(0.42, 0.025, 0.42), 0.0, glow);
        push_entity_box(out, origin, glam::Mat3::from_rotation_y(ent.yaw), Vec3::new(0.0, 1.95, 0.0), Vec3::new(0.36, 0.025, 0.36), 0.0, glow);
    }
    let head_rot = glam::Mat3::from_rotation_y(ent.head_yaw) * glam::Mat3::from_rotation_x(-ent.head_pitch);

    // Omit opaque gray box shadow slab beneath feet (keeps mobs & Steve standing cleanly on grass)

    let archetype = EntityArchetype::from_type_id(ent.entity_type);
    if archetype == EntityArchetype::NonMobItem {
        // Compact 3D floating cube for non-mob server entities (e.g. dropped items / orbs)
        let bob = (ent.walk_phase * 2.5).sin() * 0.08;
        push_entity_box(out, origin, glam::Mat3::from_rotation_y(ent.walk_phase), Vec3::new(0.0, 0.25 + bob, 0.0), Vec3::splat(0.14), 0.0, [0.92, 0.86, 0.42]);
        return;
    }

    // Villager (145) & Witch (150): tall head, protruding nose, crossed forearms, robe (+ 3-tier pointed hat for Witch)
    if matches!(archetype, EntityArchetype::Villager | EntityArchetype::Witch) {
        let is_witch = archetype == EntityArchetype::Witch;
        let skin = tint_hurt([0.74, 0.56, 0.44], hurt);
        let robe = tint_hurt(if is_witch { [0.24, 0.12, 0.36] } else { [0.44, 0.28, 0.18] }, hurt);
        let trim = tint_hurt(if is_witch { [0.16, 0.42, 0.22] } else { [0.32, 0.20, 0.12] }, hurt);
        let hat_dark = tint_hurt([0.09, 0.09, 0.11], hurt);
        // Legs & long robe torso
        push_entity_box(out, origin, rot_y, Vec3::new(-0.12, 0.36, 0.0), Vec3::new(0.11, 0.36, 0.11), swing * 0.7, trim);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.12, 0.36, 0.0), Vec3::new(0.11, 0.36, 0.11), -swing * 0.7, trim);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.92, 0.0), Vec3::new(0.24, 0.46, 0.16), 0.0, robe);
        // Folded villager/witch arms across chest
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.02, 0.18), Vec3::new(0.28, 0.11, 0.11), -0.45, robe);
        // Tall head (8x10x8 px) + iconic nose
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.66, 0.0), head_rot, Vec3::new(0.24, 0.30, 0.24), skin);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.54, 0.28), head_rot, Vec3::new(0.06, 0.11, 0.07), skin);
        if is_witch {
            // 3-tier pointed witch hat + purple band
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.98, 0.0), head_rot, Vec3::new(0.32, 0.04, 0.32), hat_dark);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.07, -0.02), head_rot, Vec3::new(0.22, 0.09, 0.22), trim);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.22, -0.05), head_rot, Vec3::new(0.14, 0.12, 0.14), hat_dark);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.36, -0.08), head_rot, Vec3::new(0.06, 0.09, 0.06), hat_dark);
        }
        return;
    }

    // Copper Golem (1.21.9 The Copper Age): stout copper body, big head, glowing eyes, lightning-rod antenna
    if archetype == EntityArchetype::CopperGolem {
        let oxidized = (ent.metadata_flags & 1) != 0;
        let body_col = tint_hurt(if oxidized { [0.28, 0.72, 0.62] } else { [0.78, 0.44, 0.28] }, hurt);
        let dark_col = tint_hurt(if oxidized { [0.18, 0.52, 0.45] } else { [0.58, 0.30, 0.18] }, hurt);
        let eye_glow = [1.0, 0.78, 0.24];
        push_entity_box(out, origin, rot_y, Vec3::new(-0.10, 0.15, 0.0), Vec3::new(0.08, 0.15, 0.08), swing * 0.9, dark_col);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.10, 0.15, 0.0), Vec3::new(0.08, 0.15, 0.08), -swing * 0.9, dark_col);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.42, 0.0), Vec3::new(0.20, 0.18, 0.14), 0.0, body_col);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.26, 0.40, 0.0), Vec3::new(0.07, 0.20, 0.07), -swing, body_col);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.26, 0.40, 0.0), Vec3::new(0.07, 0.20, 0.07), swing, body_col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.76, 0.0), head_rot, Vec3::new(0.24, 0.18, 0.22), body_col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.72, 0.24), head_rot, Vec3::new(0.045, 0.065, 0.045), dark_col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.10, 0.78, 0.225), head_rot, Vec3::new(0.045, 0.045, 0.01), eye_glow);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.10, 0.78, 0.225), head_rot, Vec3::new(0.045, 0.045, 0.01), eye_glow);
        // Signature copper lightning rod + cube antenna on head
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.02, 0.0), head_rot, Vec3::new(0.035, 0.10, 0.035), dark_col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.16, 0.0), head_rot, Vec3::new(0.095, 0.095, 0.095), body_col);
        return;
    }

    // Happy Ghast (1.21.6 Chase the Skies): giant smiling white cube + harness/goggles + 9 swaying tentacles
    if archetype == EntityArchetype::HappyGhast {
        let ghast_white = tint_hurt([0.94, 0.94, 0.96], hurt);
        let harness = tint_hurt([0.52, 0.30, 0.16], hurt);
        let goggle_glass = [0.76, 0.90, 0.98];
        let smile_dark = [0.32, 0.32, 0.36];
        let hover = (ent.walk_phase * 0.8).sin() * 0.18;
        let cy = 2.4 + hover;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, cy, 0.0), Vec3::new(1.85, 1.85, 1.85), 0.0, ghast_white);
        // Smiling mouth & happy closed eyes
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, cy - 0.55, 1.86), Vec3::new(0.45, 0.10, 0.02), 0.0, smile_dark);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.72, cy + 0.28, 1.86), Vec3::new(0.32, 0.09, 0.02), 0.0, smile_dark);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.72, cy + 0.28, 1.86), Vec3::new(0.32, 0.09, 0.02), 0.0, smile_dark);
        // Leather harness cap & pilot goggles
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, cy + 1.45, 0.0), Vec3::new(1.92, 0.48, 1.92), 0.0, harness);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.65, cy + 1.35, 1.93), Vec3::new(0.42, 0.30, 0.06), 0.0, goggle_glass);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.65, cy + 1.35, 1.93), Vec3::new(0.42, 0.30, 0.06), 0.0, goggle_glass);
        // 9 dangling animated tentacles underneath
        for tx in -1..=1 {
            for tz in -1..=1 {
                let phase = ent.walk_phase * 1.4 + (tx * 3 + tz * 5) as f32 * 0.6;
                push_entity_box(
                    out, origin, rot_y,
                    Vec3::new(tx as f32 * 0.95, cy - 2.35, tz as f32 * 0.95),
                    Vec3::new(0.18, 0.65, 0.18),
                    phase.sin() * 0.22,
                    ghast_white,
                );
            }
        }
        return;
    }

    // Creaking (1.21.4 The Garden Awakens): tall asymmetrical pale-oak bark body + 3 glowing orange eyes
    if archetype == EntityArchetype::Creaking {
        let bark = tint_hurt([0.34, 0.33, 0.34], hurt);
        let bark_dark = tint_hurt([0.22, 0.21, 0.23], hurt);
        let eye_orange = [1.0, 0.62, 0.10];
        push_entity_box(out, origin, rot_y, Vec3::new(-0.14, 0.56, 0.0), Vec3::new(0.09, 0.56, 0.09), swing * 0.8, bark_dark);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.14, 0.56, 0.0), Vec3::new(0.09, 0.56, 0.09), -swing * 0.8, bark_dark);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.42, 0.0), Vec3::new(0.26, 0.36, 0.14), 0.0, bark);
        // Asymmetrical raised left shoulder + long spindly limbs
        push_entity_box(out, origin, rot_y, Vec3::new(-0.34, 1.46, 0.0), Vec3::new(0.09, 0.58, 0.09), -swing * 0.7, bark);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.34, 1.28, 0.0), Vec3::new(0.09, 0.56, 0.09), swing * 0.7, bark);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.04, 2.08, 0.02), head_rot, Vec3::new(0.18, 0.32, 0.18), bark);
        // 3 iconic staggered glowing orange eyes
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.08, 2.18, 0.205), head_rot, Vec3::new(0.055, 0.025, 0.01), eye_orange);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.06, 2.10, 0.205), head_rot, Vec3::new(0.055, 0.025, 0.01), eye_orange);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.04, 2.00, 0.205), head_rot, Vec3::new(0.055, 0.025, 0.01), eye_orange);
        return;
    }

    // Breeze (1.21 Tricky Trials): floating wind-rod + glowing eyebrows + swirling wind vortex rings
    if archetype == EntityArchetype::Breeze {
        let rod = tint_hurt([0.66, 0.74, 0.92], hurt);
        let wind = tint_hurt([0.82, 0.90, 0.98], hurt);
        let brow = [0.28, 0.32, 0.52];
        let spin = glam::Mat3::from_rotation_y(ent.walk_phase * 2.4);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.80, 0.0), Vec3::new(0.10, 0.42, 0.10), 0.0, rod);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.32, 0.0), spin, Vec3::new(0.24, 0.14, 0.24), wind);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.76, 0.0), spin.transpose(), Vec3::new(0.36, 0.18, 0.36), wind);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.48, 0.0), head_rot, Vec3::new(0.24, 0.24, 0.24), rod);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.56, 0.25), head_rot, Vec3::new(0.22, 0.05, 0.02), brow);
        return;
    }

    // Warden (1.19 The Wild Update): towering sculk shoulders, glowing soul-ribcage core, dual head tendrils
    if archetype == EntityArchetype::Warden {
        let sculk = tint_hurt([0.07, 0.16, 0.20], hurt);
        let bone = tint_hurt([0.74, 0.72, 0.62], hurt);
        let soul_glow = [0.22, 0.86, 0.88];
        push_entity_box(out, origin, rot_y, Vec3::new(-0.26, 0.44, 0.0), Vec3::new(0.18, 0.44, 0.18), swing * 0.65, sculk);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.26, 0.44, 0.0), Vec3::new(0.18, 0.44, 0.18), -swing * 0.65, sculk);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.44, 0.0), Vec3::new(0.56, 0.56, 0.34), 0.0, sculk);
        // Glowing soul heart & bone ribcage
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.44, 0.35), Vec3::new(0.24, 0.26, 0.02), 0.0, soul_glow);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.74, 1.24, 0.0), Vec3::new(0.18, 0.72, 0.18), -swing * 0.8, sculk);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.74, 1.24, 0.0), Vec3::new(0.18, 0.72, 0.18), swing * 0.8, sculk);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.34, 0.0), head_rot, Vec3::new(0.38, 0.34, 0.24), bone);
        // Dual sculk sensory tendrils
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.52, 2.52, 0.0), head_rot, Vec3::new(0.14, 0.26, 0.04), soul_glow);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.52, 2.52, 0.0), head_rot, Vec3::new(0.14, 0.26, 0.04), soul_glow);
        return;
    }

    // Iron Golem (73): towering broad iron torso, narrow waist, long heavy arms, vine trim & nose
    if archetype == EntityArchetype::IronGolem {
        let iron = tint_hurt([0.82, 0.80, 0.78], hurt);
        let dark_iron = tint_hurt([0.62, 0.60, 0.58], hurt);
        let vine = tint_hurt([0.28, 0.56, 0.22], hurt);
        // Heavy legs
        push_entity_box(out, origin, rot_y, Vec3::new(-0.22, 0.50, 0.0), Vec3::new(0.18, 0.50, 0.18), swing * 0.6, dark_iron);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.22, 0.50, 0.0), Vec3::new(0.18, 0.50, 0.18), -swing * 0.6, dark_iron);
        // Narrow waist + broad chest + vine patch
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.15, 0.0), Vec3::new(0.28, 0.18, 0.20), 0.0, dark_iron);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.72, 0.0), Vec3::new(0.54, 0.40, 0.34), 0.0, iron);
        push_entity_box(out, origin, rot_y, Vec3::new(0.26, 1.76, 0.35), Vec3::new(0.18, 0.22, 0.02), 0.0, vine);
        // Long swinging iron arms
        push_entity_box(out, origin, rot_y, Vec3::new(-0.68, 1.32, 0.0), Vec3::new(0.14, 0.72, 0.18), -swing * 0.85, iron);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.68, 1.32, 0.0), Vec3::new(0.14, 0.72, 0.18), swing * 0.85, iron);
        // 1.15 Buzzy Bees: Iron Golem damage crack overlays on chest & arms
        let crack_stage = (ent.metadata_flags & 0x03).max(if hurt > 0.05 { 1 } else { 0 });
        if crack_stage > 0 {
            let crack = [0.24, 0.22, 0.20];
            push_entity_box(out, origin, rot_y, Vec3::new(-0.18, 1.78, 0.35), Vec3::new(0.14, 0.03, 0.015), 0.0, crack);
            if crack_stage >= 2 {
                push_entity_box(out, origin, rot_y, Vec3::new(0.06, 1.56, 0.35), Vec3::new(0.18, 0.03, 0.015), 0.0, crack);
                push_entity_box(out, origin, rot_y, Vec3::new(-0.68, 1.52, 0.19), Vec3::new(0.10, 0.03, 0.015), -swing * 0.85, crack);
            }
            if crack_stage >= 3 {
                push_entity_box(out, origin, rot_y, Vec3::new(-0.08, 1.92, 0.35), Vec3::new(0.24, 0.035, 0.015), 0.0, crack);
                push_entity_box(out, origin, rot_y, Vec3::new(0.68, 1.40, 0.19), Vec3::new(0.10, 0.03, 0.015), swing * 0.85, crack);
            }
        }
        // Head + nose
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.38, 0.06), head_rot, Vec3::new(0.25, 0.30, 0.25), iron);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.26, 0.34), head_rot, Vec3::new(0.06, 0.12, 0.07), dark_iron);
        return;
    }

    // 1.15 Bee: plump yellow/black striped body, rapid buzzing wings, antennae, angry red eyes
    if archetype == EntityArchetype::Bee {
        let angry = (ent.metadata_flags & 0x01) != 0;
        let yellow = tint_hurt([0.96, 0.78, 0.16], hurt);
        let stripe = tint_hurt([0.16, 0.12, 0.08], hurt);
        let wing = [0.92, 0.96, 1.0];
        let eye_col = if angry { [0.95, 0.12, 0.12] } else { [0.10, 0.10, 0.14] };
        let buzz = (ent.walk_phase * 14.0).sin() * 0.55;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.42, 0.0), Vec3::new(0.22, 0.20, 0.30), 0.0, yellow);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.42, -0.06), Vec3::new(0.23, 0.21, 0.07), 0.0, stripe);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.42, -0.22), Vec3::new(0.23, 0.21, 0.07), 0.0, stripe);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.14, 0.44, 0.31), Vec3::new(0.05, 0.06, 0.02), 0.0, eye_col);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.14, 0.44, 0.31), Vec3::new(0.05, 0.06, 0.02), 0.0, eye_col);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.18, 0.64, 0.04), Vec3::new(0.22, 0.015, 0.14), buzz, wing);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.18, 0.64, 0.04), Vec3::new(0.22, 0.015, 0.14), -buzz, wing);
        return;
    }

    // 1.9 Shulker: purple armored cube shell with animated peeking top lid & inner pale head
    if archetype == EntityArchetype::Shulker {
        let shell = tint_hurt([0.58, 0.38, 0.58], hurt);
        let shell_dark = tint_hurt([0.44, 0.26, 0.46], hurt);
        let head_c = tint_hurt([0.92, 0.88, 0.78], hurt);
        let peek = ((ent.walk_phase * 0.9).sin() * 0.5 + 0.5) * 0.32;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.26, 0.0), Vec3::new(0.48, 0.26, 0.48), 0.0, shell_dark);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.74 + peek, 0.0), Vec3::new(0.48, 0.26, 0.48), 0.0, shell);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.52 + peek * 0.45, 0.0), head_rot, Vec3::new(0.22, 0.22, 0.22), head_c);
        return;
    }

    // 1.13 Dolphin: sleek blue-gray swimmer with snout, dorsal fin, side flippers & tail fluke
    if archetype == EntityArchetype::Dolphin {
        let top_c = tint_hurt([0.52, 0.64, 0.74], hurt);
        let belly = tint_hurt([0.82, 0.88, 0.92], hurt);
        let tail_wag = (ent.walk_phase * 3.0).sin() * 0.35;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.36, 0.0), Vec3::new(0.24, 0.20, 0.52), 0.0, top_c);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.24, 0.0), Vec3::new(0.20, 0.08, 0.46), 0.0, belly);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.34, 0.66), Vec3::new(0.11, 0.09, 0.20), 0.0, top_c);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.60, -0.05), Vec3::new(0.03, 0.14, 0.12), -0.3, top_c);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.34, 0.30, 0.10), Vec3::new(0.18, 0.03, 0.11), 0.0, top_c);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.34, 0.30, 0.10), Vec3::new(0.18, 0.03, 0.11), 0.0, top_c);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.36, -0.74), Vec3::new(0.32, 0.04, 0.18), tail_wag, top_c);
        return;
    }

    // 1.13 Phantom: wide flapping dark-indigo manta wings & glowing emerald eyes
    if archetype == EntityArchetype::Phantom {
        let body = tint_hurt([0.24, 0.30, 0.52], hurt);
        let eye = [0.22, 0.98, 0.42];
        let flap = (ent.walk_phase * 4.5).sin() * 0.42;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.40, 0.0), Vec3::new(0.20, 0.10, 0.34), 0.0, body);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.12, 0.42, 0.35), Vec3::new(0.05, 0.04, 0.02), 0.0, eye);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.12, 0.42, 0.35), Vec3::new(0.05, 0.04, 0.02), 0.0, eye);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.56, 0.42, 0.04), Vec3::new(0.38, 0.03, 0.24), flap, body);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.56, 0.42, 0.04), Vec3::new(0.38, 0.03, 0.24), -flap, body);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.38, -0.52), Vec3::new(0.08, 0.04, 0.24), -flap * 0.5, body);
        return;
    }

    // 1.14 Pillager: gray illager with tall head, nose, charcoal coat & aimed crossbow
    if archetype == EntityArchetype::Pillager {
        let skin = tint_hurt([0.56, 0.59, 0.58], hurt);
        let coat = tint_hurt([0.28, 0.16, 0.16], hurt);
        let dark = tint_hurt([0.16, 0.17, 0.20], hurt);
        let wood = [0.54, 0.38, 0.20];
        push_entity_box(out, origin, rot_y, Vec3::new(-0.12, 0.36, 0.0), Vec3::new(0.11, 0.36, 0.11), -swing, dark);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.12, 0.36, 0.0), Vec3::new(0.11, 0.36, 0.11), swing, dark);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.96, 0.0), Vec3::new(0.24, 0.42, 0.15), 0.0, coat);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.34, 1.06, 0.22), Vec3::new(0.10, 0.10, 0.28), 0.0, coat);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.34, 1.06, 0.22), Vec3::new(0.10, 0.10, 0.28), 0.0, coat);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.06, 0.52), Vec3::new(0.32, 0.04, 0.06), 0.0, wood);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.66, 0.0), head_rot, Vec3::new(0.24, 0.30, 0.24), skin);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.54, 0.28), head_rot, Vec3::new(0.06, 0.11, 0.07), skin);
        return;
    }

    // 1.14 Ravager: massive dark-gray armored bull beast with sweeping horns & heavy jaw
    if archetype == EntityArchetype::Ravager {
        let hide = tint_hurt([0.36, 0.38, 0.40], hurt);
        let armor = tint_hurt([0.22, 0.22, 0.25], hurt);
        let horn = [0.84, 0.80, 0.72];
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.26, 0.0), Vec3::new(0.68, 0.52, 0.92), 0.0, hide);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.32, 0.10), Vec3::new(0.72, 0.44, 0.46), 0.0, armor);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.24, 1.12), head_rot, Vec3::new(0.46, 0.44, 0.42), hide);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.56, 1.56, 1.18), head_rot, Vec3::new(0.09, 0.30, 0.09), horn);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.56, 1.56, 1.18), head_rot, Vec3::new(0.09, 0.30, 0.09), horn);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.46, 0.44,  0.56), Vec3::new(0.22, 0.44, 0.22), swing * 0.7, hide);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.46, 0.44,  0.56), Vec3::new(0.22, 0.44, 0.22), -swing * 0.7, hide);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.46, 0.44, -0.56), Vec3::new(0.22, 0.44, 0.22), -swing * 0.7, hide);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.46, 0.44, -0.56), Vec3::new(0.22, 0.44, 0.22), swing * 0.7, hide);
        return;
    }

    // 1.8 Armor Stand: smooth stone slab base + oak wooden frame + full 3D equipped armor layers
    if archetype == EntityArchetype::ArmorStand {
        let base_stone = [0.58, 0.59, 0.60];
        let wood = tint_hurt([0.66, 0.50, 0.28], hurt);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.04, 0.0), Vec3::new(0.36, 0.04, 0.36), 0.0, base_stone);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.10, 0.42, 0.0), Vec3::new(0.04, 0.38, 0.04), 0.0, wood);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.10, 0.42, 0.0), Vec3::new(0.04, 0.38, 0.04), 0.0, wood);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.80, 0.0), Vec3::new(0.18, 0.05, 0.06), 0.0, wood);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.10, 1.10, 0.0), Vec3::new(0.04, 0.26, 0.04), 0.0, wood);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.10, 1.10, 0.0), Vec3::new(0.04, 0.26, 0.04), 0.0, wood);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.38, 0.0), Vec3::new(0.34, 0.05, 0.06), 0.0, wood);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.66, 0.0), head_rot, Vec3::new(0.05, 0.22, 0.05), wood);
        let armor_c = |t: i32| match t {
            1 => Some([0.62, 0.40, 0.24]),
            2 => Some([0.82, 0.83, 0.85]),
            3 => Some([0.96, 0.80, 0.22]),
            4 => Some([0.28, 0.86, 0.84]),
            5 => Some([0.78, 0.44, 0.28]),
            6 => Some([0.26, 0.24, 0.27]),
            _ => None,
        };
        if let Some(col) = armor_c(ent.equipment[2]) {
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.76, 0.0), head_rot, Vec3::new(0.26, 0.26, 0.26), col);
        }
        if let Some(col) = armor_c(ent.equipment[3]) {
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.12, 0.0), Vec3::new(0.27, 0.36, 0.15), 0.0, col);
        }
        if let Some(col) = armor_c(ent.equipment[4]) {
            push_entity_box(out, origin, rot_y, Vec3::new(-0.11, 0.50, 0.0), Vec3::new(0.11, 0.24, 0.12), 0.0, col);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.11, 0.50, 0.0), Vec3::new(0.11, 0.24, 0.12), 0.0, col);
        }
        if let Some(col) = armor_c(ent.equipment[5]) {
            push_entity_box(out, origin, rot_y, Vec3::new(-0.11, 0.16, 0.0), Vec3::new(0.12, 0.12, 0.13), 0.0, col);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.11, 0.16, 0.0), Vec3::new(0.12, 0.12, 0.13), 0.0, col);
        }
        return;
    }

    // Beta 1.8 / 1.0 Enderman: towering slender black silhouette, glowing violet eyes, long limbs
    if archetype == EntityArchetype::Enderman {
        let black = tint_hurt([0.07, 0.07, 0.09], hurt);
        let eye = [0.88, 0.24, 0.96];
        push_entity_box(out, origin, rot_y, Vec3::new(-0.12, 0.78, 0.0), Vec3::new(0.06, 0.78, 0.06), -swing * 0.7, black);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.12, 0.78, 0.0), Vec3::new(0.06, 0.78, 0.06), swing * 0.7, black);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.92, 0.0), Vec3::new(0.24, 0.36, 0.12), 0.0, black);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.32, 1.56, 0.0), Vec3::new(0.06, 0.76, 0.06), swing * 0.5, black);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.32, 1.56, 0.0), Vec3::new(0.06, 0.76, 0.06), -swing * 0.5, black);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.54, 0.0), head_rot, Vec3::new(0.25, 0.25, 0.25), black);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.13, 2.54, 0.255), head_rot, Vec3::new(0.07, 0.035, 0.01), eye);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.13, 2.54, 0.255), head_rot, Vec3::new(0.07, 0.035, 0.01), eye);
        return;
    }

    // 1.0 Blaze: golden flaming head + 8 orbiting spinning blaze rods
    if archetype == EntityArchetype::Blaze {
        let gold = tint_hurt([0.96, 0.76, 0.18], hurt);
        let rod = tint_hurt([0.98, 0.56, 0.10], hurt);
        let spin = ent.walk_phase * 2.2;
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.52, 0.0), head_rot, Vec3::new(0.25, 0.25, 0.25), gold);
        for i in 0..8 {
            let a = spin + i as f32 * std::f32::consts::FRAC_PI_4;
            let r = if i < 4 { 0.46 } else { 0.32 };
            let y = if i < 4 { 1.15 } else { 0.62 };
            push_entity_box(out, origin, rot_y, Vec3::new(a.cos() * r, y, a.sin() * r), Vec3::new(0.045, 0.24, 0.045), 0.0, rod);
        }
        return;
    }

    // 1.0 Ghast: huge floating white cube with 9 swaying tentacles
    if archetype == EntityArchetype::Ghast {
        let white = tint_hurt([0.92, 0.92, 0.94], hurt);
        let face = [0.22, 0.22, 0.25];
        let sway = (ent.walk_phase * 2.0).sin() * 0.24;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 2.40, 0.0), Vec3::new(1.25, 1.25, 1.25), 0.0, white);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.46, 2.56, 1.26), Vec3::new(0.22, 0.14, 0.02), 0.0, face);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.46, 2.56, 1.26), Vec3::new(0.22, 0.14, 0.02), 0.0, face);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 2.04, 1.26), Vec3::new(0.28, 0.24, 0.02), 0.0, face);
        for gx in [-0.75_f32, 0.0, 0.75] {
            for gz in [-0.75_f32, 0.0, 0.75] {
                let s = if (gx + gz) > 0.0 { sway } else { -sway };
                push_entity_box(out, origin, rot_y, Vec3::new(gx, 0.72, gz), Vec3::new(0.11, 0.56, 0.11), s, white);
            }
        }
        return;
    }

    // 1.0 Ender Dragon: obsidian winged boss with long neck, snout, purple eyes & segmented tail
    if archetype == EntityArchetype::EnderDragon {
        let scale = tint_hurt([0.11, 0.11, 0.13], hurt);
        let ridge = tint_hurt([0.36, 0.36, 0.40], hurt);
        let eye = [0.92, 0.20, 0.96];
        let flap = (ent.walk_phase * 2.4).sin() * 0.48;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.40, 0.0), Vec3::new(0.68, 0.54, 1.35), 0.0, scale);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.98, 0.0), Vec3::new(0.12, 0.16, 1.10), 0.0, ridge);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.62, 1.85), head_rot, Vec3::new(0.42, 0.36, 0.55), scale);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.26, 1.72, 2.42), head_rot, Vec3::new(0.08, 0.05, 0.02), eye);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.26, 1.72, 2.42), head_rot, Vec3::new(0.08, 0.05, 0.02), eye);
        push_entity_box(out, origin, rot_y, Vec3::new(-2.10, 1.56, 0.10), Vec3::new(1.55, 0.06, 0.92), flap, scale);
        push_entity_box(out, origin, rot_y, Vec3::new( 2.10, 1.56, 0.10), Vec3::new(1.55, 0.06, 0.92), -flap, scale);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.36, -2.05), Vec3::new(0.24, 0.22, 0.95), -flap * 0.25, scale);
        return;
    }

    // 1.4 Wither: three-headed skeletal dark boss with ribcage spine
    if archetype == EntityArchetype::Wither {
        let bone = tint_hurt([0.14, 0.14, 0.16], hurt);
        let glow = [0.76, 0.88, 1.0];
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.42, 0.0), Vec3::new(0.18, 0.68, 0.14), 0.0, bone);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 2.12, 0.0), Vec3::new(0.76, 0.12, 0.14), 0.0, bone);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.62, 0.0), Vec3::new(0.42, 0.08, 0.16), 0.0, bone);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.32, 0.0), Vec3::new(0.36, 0.08, 0.16), 0.0, bone);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.50, 0.0), head_rot, Vec3::new(0.28, 0.28, 0.28), bone);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.68, 2.38, 0.0), head_rot, Vec3::new(0.22, 0.22, 0.22), bone);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.68, 2.38, 0.0), head_rot, Vec3::new(0.22, 0.22, 0.22), bone);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 2.52, 0.29), head_rot, Vec3::new(0.18, 0.05, 0.01), glow);
        return;
    }

    // 1.6 Horse: tall steed with long neck, mane, muzzle & 4 striding legs
    if archetype == EntityArchetype::Horse {
        let coat = tint_hurt([0.56, 0.34, 0.18], hurt);
        let mane = tint_hurt([0.18, 0.12, 0.08], hurt);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.96, 0.0), Vec3::new(0.32, 0.30, 0.68), 0.0, coat);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.48, 0.56), Vec3::new(0.14, 0.42, 0.18), 0.35, coat);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 1.54, 0.44), Vec3::new(0.06, 0.38, 0.08), 0.35, mane);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.82, 0.82), head_rot, Vec3::new(0.16, 0.16, 0.32), coat);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.22, 0.36,  0.46), Vec3::new(0.09, 0.36, 0.09), swing, coat);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.22, 0.36,  0.46), Vec3::new(0.09, 0.36, 0.09), -swing, coat);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.22, 0.36, -0.46), Vec3::new(0.09, 0.36, 0.09), -swing, coat);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.22, 0.36, -0.46), Vec3::new(0.09, 0.36, 0.09), swing, coat);
        return;
    }

    // 1.2 Wolf & Ocelot: loyal collared Wolf & sleek spotted Ocelot/Cat
    if matches!(archetype, EntityArchetype::Wolf | EntityArchetype::Ocelot) {
        if archetype == EntityArchetype::Wolf {
            let fur = tint_hurt([0.80, 0.79, 0.77], hurt);
            let collar = [0.84, 0.18, 0.16];
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.48, 0.0), Vec3::new(0.18, 0.16, 0.34), 0.0, fur);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.50, 0.26), Vec3::new(0.20, 0.18, 0.06), 0.0, collar);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.54, 0.44), head_rot, Vec3::new(0.17, 0.16, 0.16), fur);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.46, -0.46), Vec3::new(0.06, 0.06, 0.22), 0.25, fur);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.11, 0.18,  0.22), Vec3::new(0.055, 0.18, 0.055), swing, fur);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.11, 0.18,  0.22), Vec3::new(0.055, 0.18, 0.055), -swing, fur);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.11, 0.18, -0.22), Vec3::new(0.055, 0.18, 0.055), -swing, fur);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.11, 0.18, -0.22), Vec3::new(0.055, 0.18, 0.055), swing, fur);
        } else {
            let fur = tint_hurt([0.92, 0.76, 0.34], hurt);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.34, 0.0), Vec3::new(0.13, 0.13, 0.32), 0.0, fur);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.40, 0.38), head_rot, Vec3::new(0.13, 0.11, 0.12), fur);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.42, -0.44), Vec3::new(0.035, 0.035, 0.24), 0.35, fur);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.08, 0.13,  0.20), Vec3::new(0.04, 0.13, 0.04), swing, fur);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.08, 0.13,  0.20), Vec3::new(0.04, 0.13, 0.04), -swing, fur);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.08, 0.13, -0.20), Vec3::new(0.04, 0.13, 0.04), -swing, fur);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.08, 0.13, -0.20), Vec3::new(0.04, 0.13, 0.04), swing, fur);
        }
        return;
    }

    // 1.8 Guardian & Rabbit: spiked cyclops prismarine Guardian & long-eared Rabbit
    if matches!(archetype, EntityArchetype::Guardian | EntityArchetype::Rabbit) {
        if archetype == EntityArchetype::Guardian {
            let teal = tint_hurt([0.36, 0.62, 0.56], hurt);
            let spike = tint_hurt([0.84, 0.50, 0.24], hurt);
            let eye = [0.96, 0.96, 0.98];
            let pupil = [0.76, 0.16, 0.22];
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.50, 0.0), Vec3::new(0.38, 0.38, 0.38), 0.0, teal);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.50, 0.39), Vec3::new(0.14, 0.14, 0.02), 0.0, eye);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.50, 0.41), Vec3::new(0.06, 0.06, 0.015), 0.0, pupil);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.96, 0.0), Vec3::new(0.06, 0.16, 0.06), 0.0, spike);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.46, 0.50, 0.0), Vec3::new(0.16, 0.06, 0.06), 0.0, spike);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.46, 0.50, 0.0), Vec3::new(0.16, 0.06, 0.06), 0.0, spike);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.50, -0.58), Vec3::new(0.14, 0.14, 0.24), (ent.walk_phase * 4.0).sin() * 0.3, teal);
        } else {
            let fur = tint_hurt([0.66, 0.54, 0.42], hurt);
            let ear = tint_hurt([0.56, 0.44, 0.34], hurt);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.22, 0.0), Vec3::new(0.14, 0.13, 0.20), 0.0, fur);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.34, 0.20), head_rot, Vec3::new(0.12, 0.11, 0.12), fur);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.07, 0.54, 0.18), head_rot, Vec3::new(0.035, 0.14, 0.025), ear);
            push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.07, 0.54, 0.18), head_rot, Vec3::new(0.035, 0.14, 0.025), ear);
        }
        return;
    }

    // 1.14 Fox & Panda: bushy-tailed orange/snow Fox & black-and-white chunky Panda
    if matches!(archetype, EntityArchetype::Fox | EntityArchetype::Panda) {
        if archetype == EntityArchetype::Fox {
            let snow = (ent.metadata_flags & 0x04) != 0;
            let fur = tint_hurt(if snow { [0.92, 0.94, 0.96] } else { [0.88, 0.44, 0.14] }, hurt);
            let white = tint_hurt([0.96, 0.96, 0.96], hurt);
            let dark = [0.16, 0.14, 0.14];
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.34, 0.0), Vec3::new(0.18, 0.15, 0.34), 0.0, fur);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.40, 0.42), head_rot, Vec3::new(0.19, 0.15, 0.16), fur);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.34, 0.60), head_rot, Vec3::new(0.08, 0.06, 0.08), white);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.32, -0.48), Vec3::new(0.12, 0.11, 0.24), 0.0, fur);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.32, -0.68), Vec3::new(0.11, 0.10, 0.08), 0.0, white);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.11, 0.12,  0.22), Vec3::new(0.05, 0.12, 0.05), swing, dark);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.11, 0.12,  0.22), Vec3::new(0.05, 0.12, 0.05), -swing, dark);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.11, 0.12, -0.22), Vec3::new(0.05, 0.12, 0.05), -swing, dark);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.11, 0.12, -0.22), Vec3::new(0.05, 0.12, 0.05), swing, dark);
        } else {
            let white = tint_hurt([0.94, 0.94, 0.93], hurt);
            let black = tint_hurt([0.12, 0.12, 0.14], hurt);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.62, 0.0), Vec3::new(0.38, 0.34, 0.56), 0.0, white);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.64, 0.26), Vec3::new(0.40, 0.35, 0.16), 0.0, black);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.72, 0.68), head_rot, Vec3::new(0.30, 0.26, 0.24), white);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.26, 0.98, 0.68), head_rot, Vec3::new(0.09, 0.09, 0.06), black);
            push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.26, 0.98, 0.68), head_rot, Vec3::new(0.09, 0.09, 0.06), black);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.24, 0.22,  0.34), Vec3::new(0.14, 0.22, 0.14), swing, black);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.24, 0.22,  0.34), Vec3::new(0.14, 0.22, 0.14), -swing, black);
            push_entity_box(out, origin, rot_y, Vec3::new(-0.24, 0.22, -0.34), Vec3::new(0.14, 0.22, 0.14), -swing, black);
            push_entity_box(out, origin, rot_y, Vec3::new( 0.24, 0.22, -0.34), Vec3::new(0.14, 0.22, 0.14), swing, black);
        }
        return;
    }

    // Sulfur Cube (135, 26.4.1 Sulfur Biome) & Slime (122): bouncing cube with inner core & eyes
    if matches!(archetype, EntityArchetype::SulfurCube | EntityArchetype::Slime) {
        let is_sulfur = archetype == EntityArchetype::SulfurCube;
        let squash = 1.0 + (ent.walk_phase * 2.2).sin().abs() * 0.14 * amp;
        let outer = tint_hurt(if is_sulfur { [0.94, 0.84, 0.24] } else { [0.46, 0.78, 0.36] }, hurt);
        let core = tint_hurt(if is_sulfur { [0.76, 0.42, 0.12] } else { [0.24, 0.52, 0.18] }, hurt);
        let eye = [0.10, 0.10, 0.12];
        let half = Vec3::new(0.38 * squash, 0.38 / squash, 0.38 * squash);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, half.y, 0.0), half, 0.0, outer);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, half.y, 0.0), half * 0.62, 0.0, core);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.14, half.y + 0.08, half.z + 0.01), Vec3::new(0.06, 0.06, 0.02), 0.0, eye);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.14, half.y + 0.08, half.z + 0.01), Vec3::new(0.06, 0.06, 0.02), 0.0, eye);
        return;
    }

    // Chicken (16 / 26): white plumage, flapping wings, red wattle, orange beak & feet
    if archetype == EntityArchetype::Chicken {
        let white = tint_hurt([0.95, 0.95, 0.93], hurt);
        let beak = tint_hurt([0.92, 0.62, 0.16], hurt);
        let wattle = tint_hurt([0.82, 0.16, 0.16], hurt);
        let wing_flap = (ent.walk_phase * 1.8).sin().abs() * 0.45 * amp;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.34, 0.0), Vec3::new(0.16, 0.14, 0.20), 0.0, white);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.54, 0.18), head_rot, Vec3::new(0.10, 0.12, 0.10), white);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.52, 0.30), head_rot, Vec3::new(0.05, 0.035, 0.06), beak);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.46, 0.27), head_rot, Vec3::new(0.035, 0.045, 0.03), wattle);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.19, 0.36, 0.0), Vec3::new(0.03, 0.10, 0.14), wing_flap, white);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.19, 0.36, 0.0), Vec3::new(0.03, 0.10, 0.14), -wing_flap, white);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.07, 0.10, 0.0), Vec3::new(0.03, 0.10, 0.03), swing, beak);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.07, 0.10, 0.0), Vec3::new(0.03, 0.10, 0.03), -swing, beak);
        return;
    }

    let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);

    // 17 = Spider (64x64 UV carapace + emissive crimson eyes + 8 articulated legs)
    if archetype == EntityArchetype::Spider {
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.34, -0.32), glam::Mat3::IDENTITY, Vec3::new(0.28, 0.22, 0.34), white_tint, 17, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.32,  0.08), glam::Mat3::IDENTITY, Vec3::new(0.18, 0.16, 0.16), white_tint, 17, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.34,  0.36), head_rot, Vec3::new(0.18, 0.15, 0.16), white_tint, 17, (0, 0, 8, 8, 8));
        for (idx, z_off) in [-0.18_f32, -0.02, 0.14, 0.28].iter().enumerate() {
            let s = if idx % 2 == 0 { swing } else { -swing };
            push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.42, 0.22, *z_off), glam::Mat3::from_rotation_x(s), Vec3::new(0.26, 0.045, 0.045), white_tint, 17, (0, 16, 4, 12, 4));
            push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.42, 0.22, *z_off), glam::Mat3::from_rotation_x(-s), Vec3::new(0.26, 0.045, 0.045), white_tint, 17, (0, 16, 4, 12, 4));
        }
        return;
    }

    // 15 = Creeper (64x64 UV mottled leaf-green skin + crisp pixel face + fuse swell flash)
    if archetype == EntityArchetype::Creeper {
        let swell_scale = 1.0 + ent.swell * 0.18;
        let flash = if ent.swell > 0.05 && ((ent.swell * 14.0) as i32 % 2 == 0) { 0.85_f32 } else { 0.0_f32 };
        let c_tint = [
            white_tint[0] + (1.0 - white_tint[0]) * flash,
            white_tint[1] + (1.0 - white_tint[1]) * flash,
            white_tint[2] + (1.0 - white_tint[2]) * flash,
        ];
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.74, 0.0), glam::Mat3::IDENTITY, Vec3::new(0.18, 0.36, 0.12) * swell_scale, c_tint, 15, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.34, 0.0), head_rot, Vec3::new(0.23, 0.23, 0.23) * swell_scale, c_tint, 15, (0, 0, 8, 8, 8));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.11, 0.20,  0.14), glam::Mat3::from_rotation_x(swing), Vec3::new(0.09, 0.20, 0.09), c_tint, 15, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.11, 0.20,  0.14), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.09, 0.20, 0.09), c_tint, 15, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.11, 0.20, -0.14), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.09, 0.20, 0.09), c_tint, 15, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.11, 0.20, -0.14), glam::Mat3::from_rotation_x(swing), Vec3::new(0.09, 0.20, 0.09), c_tint, 15, (0, 16, 4, 12, 4));
        return;
    }

    // Quadruped passive mobs: 10=Pig, 11=Cow, 12=Sheep (64x64 UV textured face & hide + 1.21.5 Warm/Cold variants)
    if matches!(archetype, EntityArchetype::Pig | EntityArchetype::Cow | EntityArchetype::Sheep) {
        let arch = match archetype { EntityArchetype::Pig => 10u32, EntityArchetype::Cow => 11u32, _ => 12u32 };
        let variant = (ent.metadata_flags >> 2) & 0x3;
        let white_tint = match variant {
            1 => tint_hurt([1.0, 0.82, 0.64], hurt), // 1.21.5 Warm biome variant (ochre/rufous)
            2 => tint_hurt([0.84, 0.90, 0.98], hurt), // 1.21.5 Cold biome variant (frost/shaggy)
            _ => white_tint,
        };
        let body_half = if archetype == EntityArchetype::Sheep {
            Vec3::new(0.32, 0.28, 0.48)
        } else {
            Vec3::new(0.28, 0.24, 0.44)
        };
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.60, 0.0), glam::Mat3::IDENTITY, body_half, white_tint, arch, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.78, 0.52), head_rot, Vec3::new(0.20, 0.20, 0.20), white_tint, arch, (0, 0, 8, 8, 8));
        if archetype == EntityArchetype::Pig {
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.73, 0.74), head_rot, Vec3::new(0.10, 0.07, 0.05), tint_hurt([0.88, 0.48, 0.52], hurt));
        } else if archetype == EntityArchetype::Cow {
            let horn = tint_hurt([0.82, 0.80, 0.78], hurt);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.18, 0.98, 0.52), head_rot, Vec3::new(0.03, 0.08, 0.03), horn);
            push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.18, 0.98, 0.52), head_rot, Vec3::new(0.03, 0.08, 0.03), horn);
        }
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.16, 0.20,  0.28), glam::Mat3::from_rotation_x(swing), Vec3::new(0.08, 0.20, 0.08), white_tint, arch, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.16, 0.20,  0.28), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.08, 0.20, 0.08), white_tint, arch, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.16, 0.20, -0.28), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.08, 0.20, 0.08), white_tint, arch, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.16, 0.20, -0.28), glam::Mat3::from_rotation_x(swing), Vec3::new(0.08, 0.20, 0.08), white_tint, arch, (0, 16, 4, 12, 4));
        return;
    }

    // 18 = Villager (64x64 UV unibrow/emerald eyes, iconic nose, belted brown robe)
    if ent.entity_type == 18 {
        let skin = tint_hurt([0.84, 0.64, 0.48], hurt);
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.62, 0.0), head_rot, Vec3::new(0.22, 0.28, 0.22), white_tint, 18, (0, 0, 8, 8, 8));
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.50, 0.25), head_rot, Vec3::new(0.055, 0.10, 0.055), skin);
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.96, 0.0), glam::Mat3::IDENTITY, Vec3::new(0.25, 0.40, 0.16), white_tint, 18, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.02, 0.20), glam::Mat3::IDENTITY, Vec3::new(0.26, 0.10, 0.09), white_tint, 18, (40, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.12, 0.30, 0.0), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.11, 0.30, 0.11), white_tint, 18, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.12, 0.30, 0.0), glam::Mat3::from_rotation_x(swing), Vec3::new(0.11, 0.30, 0.11), white_tint, 18, (0, 16, 4, 12, 4));
        return;
    }

    // Humanoids: Zombie, Skeleton, Player/NPC (exact Mojang 64x64 skin UV sheet)
    let (arch, arm_raise, slim_limbs) = match archetype {
        EntityArchetype::Zombie => (13u32, -1.35, false),
        EntityArchetype::Skeleton => (14u32, -1.10, true),
        _ => (0u32, 0.0, false),
    };
    // Exact 1:1 Mojang pixel proportions (1 px = 0.0625 blocks -> 32 px total height = 2.00 units; Head = 8/32 = 25%)
    let arm_w = if slim_limbs { 0.09375 } else { 0.125 };
    let arm_x = 0.25 + arm_w;
    let leg_w = if archetype == EntityArchetype::Skeleton { 0.0625 } else { 0.125 };

    let crouch = is_sneaking && !is_gliding && !is_swimming_pose;
    let sneak_lean = if crouch { 0.45_f32 } else { 0.0_f32 };
    let sneak_y = if crouch { -0.12_f32 } else { 0.0_f32 };
    let sneak_z = if crouch { 0.08_f32 } else { 0.0_f32 };
    let torso_rot = glam::Mat3::from_rotation_x(sneak_lean);

    let r_arm_rot = glam::Mat3::from_rotation_x(swing + arm_raise + sneak_lean * 0.5);
    let l_arm_rot = glam::Mat3::from_rotation_x(-swing + arm_raise + sneak_lean * 0.5);
    let r_leg_rot = glam::Mat3::from_rotation_x(-swing);
    let l_leg_rot = glam::Mat3::from_rotation_x(swing);

    // Exact Vanilla joint pivots: shoulders at y=1.375 (-0.25 to box center), hips at y=0.75 (-0.375 to box center)
    let r_arm_center = Vec3::new(-arm_x, 1.375 + sneak_y, sneak_z * 0.5) + r_arm_rot * Vec3::new(0.0, -0.25, 0.0);
    let l_arm_center = Vec3::new( arm_x, 1.375 + sneak_y, sneak_z * 0.5) + l_arm_rot * Vec3::new(0.0, -0.25, 0.0);
    let r_leg_center = Vec3::new(-0.125, 0.75, 0.0) + r_leg_rot * Vec3::new(0.0, -0.375, 0.0);
    let l_leg_center = Vec3::new( 0.125, 0.75, 0.0) + l_leg_rot * Vec3::new(0.0, -0.375, 0.0);

    // Exact Mojang 64x64 UV boxes: Head(0,0,8,8,8), Body(16,16,8,12,4), RArm(40,16,4,12,4), LArm(32,48,4,12,4), RLeg(0,16,4,12,4), LLeg(16,48,4,12,4)
    push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.75 + sneak_y, sneak_z), head_rot, Vec3::new(0.25, 0.25, 0.25), white_tint, arch, (0, 0, 8, 8, 8));
    push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.125 + sneak_y, sneak_z * 0.5), torso_rot, Vec3::new(0.25, 0.375, 0.125), white_tint, arch, (16, 16, 8, 12, 4));
    push_entity_box_uv64(out, origin, rot_y, r_arm_center, r_arm_rot, Vec3::new(arm_w, 0.375, 0.125), white_tint, arch, (40, 16, 4, 12, 4));
    push_entity_box_uv64(out, origin, rot_y, l_arm_center, l_arm_rot, Vec3::new(arm_w, 0.375, 0.125), white_tint, arch, (32, 48, 4, 12, 4));
    push_entity_box_uv64(out, origin, rot_y, r_leg_center, r_leg_rot, Vec3::new(leg_w, 0.375, 0.125), white_tint, arch, (0, 16, 4, 12, 4));
    push_entity_box_uv64(out, origin, rot_y, l_leg_center, l_leg_rot, Vec3::new(leg_w, 0.375, 0.125), white_tint, arch, (16, 48, 4, 12, 4));

    // Complete Vanilla 64x64 Second Layer (Hat, Jacket, Right/Left Sleeves, Right/Left Pants)
    if !matches!(archetype, EntityArchetype::Zombie | EntityArchetype::Skeleton) {
        let hat_uvs = moj_box_uvs_64(32, 0, 8, 8, 8);
        push_entity_box_ex(out, origin, rot_y, Vec3::new(0.0, 1.75 + sneak_y, sneak_z), head_rot, Vec3::new(0.265, 0.265, 0.265), white_tint, hat_uvs, 4, arch);
        let jacket_uvs = moj_box_uvs_64(16, 32, 8, 12, 4);
        push_entity_box_ex(out, origin, rot_y, Vec3::new(0.0, 1.125 + sneak_y, sneak_z * 0.5), torso_rot, Vec3::new(0.265, 0.390, 0.140), white_tint, jacket_uvs, 4, arch);
        let r_sleeve_uvs = moj_box_uvs_64(40, 32, 4, 12, 4);
        push_entity_box_ex(out, origin, rot_y, r_arm_center, r_arm_rot, Vec3::new(arm_w + 0.015, 0.390, 0.140), white_tint, r_sleeve_uvs, 4, arch);
        let l_sleeve_uvs = moj_box_uvs_64(48, 48, 4, 12, 4);
        push_entity_box_ex(out, origin, rot_y, l_arm_center, l_arm_rot, Vec3::new(arm_w + 0.015, 0.390, 0.140), white_tint, l_sleeve_uvs, 4, arch);
        let r_pants_uvs = moj_box_uvs_64(0, 32, 4, 12, 4);
        push_entity_box_ex(out, origin, rot_y, r_leg_center, r_leg_rot, Vec3::new(leg_w + 0.015, 0.390, 0.140), white_tint, r_pants_uvs, 4, arch);
        let l_pants_uvs = moj_box_uvs_64(0, 48, 4, 12, 4);
        push_entity_box_ex(out, origin, rot_y, l_leg_center, l_leg_rot, Vec3::new(leg_w + 0.015, 0.390, 0.140), white_tint, l_pants_uvs, 4, arch);
    }

    // Real 3D Equipped Armor Layers (Helmet, Chestplate+Pauldrons, Leggings, Boots) on Paperdoll & Players
    let armor_color = |tier: i32| -> Option<[f32; 3]> {
        match tier {
            1 => Some(tint_hurt([0.62, 0.40, 0.24], hurt)), // Leather
            2 => Some(tint_hurt([0.82, 0.83, 0.85], hurt)), // Iron
            3 => Some(tint_hurt([0.96, 0.80, 0.22], hurt)), // Gold
            4 => Some(tint_hurt([0.28, 0.86, 0.84], hurt)), // Diamond
            5 => Some(tint_hurt([0.78, 0.44, 0.28], hurt)), // Copper (1.21.9)
            6 => Some(tint_hurt([0.26, 0.24, 0.27], hurt)), // Netherite
            _ => None,
        }
    };
    if let Some(col) = armor_color(ent.equipment[2]) {
        // Helmet cap + side plates (leaving face visible)
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.94 + sneak_y, sneak_z), head_rot, Vec3::new(0.285, 0.09, 0.285), col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.75 + sneak_y, sneak_z - 0.24), head_rot, Vec3::new(0.285, 0.27, 0.05), col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.26, 1.75 + sneak_y, sneak_z), head_rot, Vec3::new(0.04, 0.27, 0.285), col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.26, 1.75 + sneak_y, sneak_z), head_rot, Vec3::new(0.04, 0.27, 0.285), col);
    }
    if ent.equipment[3] == 7 || is_gliding {
        // 1.9 Combat Update: Authentic 3D Elytra Dual Wings on Player Back & Paperdoll
        let wing_col = tint_hurt([0.52, 0.54, 0.60], hurt);
        let trim_col = tint_hurt([0.34, 0.36, 0.42], hurt);
        let spread = if is_gliding { 0.85 } else { 0.18 + amp * 0.14 };
        let pitch = if is_gliding { 0.18 } else { 0.26 };
        let left_rot = glam::Mat3::from_rotation_x(pitch) * glam::Mat3::from_rotation_z(-spread);
        let right_rot = glam::Mat3::from_rotation_x(pitch) * glam::Mat3::from_rotation_z(spread);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.18 - spread * 0.22, 1.05 + sneak_y, -0.20 + sneak_z * 0.5), left_rot, Vec3::new(0.16, 0.42, 0.032), wing_col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.18 + spread * 0.22, 1.05 + sneak_y, -0.20 + sneak_z * 0.5), right_rot, Vec3::new(0.16, 0.42, 0.032), wing_col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.18 - spread * 0.22, 0.66 + sneak_y, -0.22 + sneak_z * 0.5), left_rot, Vec3::new(0.14, 0.06, 0.036), trim_col);
        push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.18 + spread * 0.22, 0.66 + sneak_y, -0.22 + sneak_z * 0.5), right_rot, Vec3::new(0.14, 0.06, 0.036), trim_col);
    } else if let Some(col) = armor_color(ent.equipment[3]) {
        // Chestplate + shoulder pauldrons
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.125 + sneak_y, sneak_z * 0.5), torso_rot, Vec3::new(0.282, 0.395, 0.158), col);
        push_entity_box(out, origin, rot_y, Vec3::new(-arm_x, 1.32 + sneak_y, sneak_z * 0.5), Vec3::new(arm_w + 0.025, 0.19, 0.155), swing + arm_raise + sneak_lean * 0.5, col);
        push_entity_box(out, origin, rot_y, Vec3::new( arm_x, 1.32 + sneak_y, sneak_z * 0.5), Vec3::new(arm_w + 0.025, 0.19, 0.155), -swing + arm_raise + sneak_lean * 0.5, col);
    }
    if let Some(col) = armor_color(ent.equipment[4]) {
        // Leggings
        push_entity_box(out, origin, rot_y, Vec3::new(-0.125, 0.50, 0.0), Vec3::new(leg_w + 0.02, 0.24, 0.145), -swing, col);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.125, 0.50, 0.0), Vec3::new(leg_w + 0.02, 0.24, 0.145), swing, col);
    }
    if let Some(col) = armor_color(ent.equipment[5]) {
        // Boots
        push_entity_box(out, origin, rot_y, Vec3::new(-0.125, 0.14, 0.0), Vec3::new(leg_w + 0.026, 0.145, 0.155), -swing, col);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.125, 0.14, 0.0), Vec3::new(leg_w + 0.026, 0.145, 0.155), swing, col);
    }
}

pub(crate) fn append_block_entity(out: &mut Vec<EntityVertex>, be: crate::block_entities::BlockEntityRenderInfo) {
    match be {
        crate::block_entities::BlockEntityRenderInfo::Banner { pos, yaw, color, sway_angle } => {
            let base = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            let rot = glam::Mat3::from_rotation_y(yaw);
            let wood = [0.54, 0.38, 0.22];
            push_entity_box(out, base, rot, Vec3::new(0.0, 0.90, 0.0), Vec3::new(0.05, 0.90, 0.05), 0.0, wood);
            push_entity_box(out, base, rot, Vec3::new(0.0, 1.76, 0.0), Vec3::new(0.46, 0.05, 0.05), 0.0, wood);
            push_entity_box(out, base, rot, Vec3::new(0.0, 1.06, 0.07), Vec3::new(0.42, 0.68, 0.025), sway_angle, color);
        }
        crate::block_entities::BlockEntityRenderInfo::ChestLid { pos, yaw, lid_angle_rad, is_copper } => {
            use rc_mesh::block_entity_mesh::{BlockEntityPart, BlockFacing, ChestKind, build_chest_mesh};
            let facing = {
                let norm = yaw.rem_euclid(std::f32::consts::TAU);
                if norm < std::f32::consts::FRAC_PI_4 || norm >= 7.0 * std::f32::consts::FRAC_PI_4 {
                    BlockFacing::South
                } else if norm < 3.0 * std::f32::consts::FRAC_PI_4 {
                    BlockFacing::East
                } else if norm < 5.0 * std::f32::consts::FRAC_PI_4 {
                    BlockFacing::North
                } else {
                    BlockFacing::West
                }
            };
            let open_progress = (lid_angle_rad / std::f32::consts::FRAC_PI_2).clamp(0.0, 1.0);
            let kind = if is_copper { ChestKind::Copper } else { ChestKind::Single };
            let quads = build_chest_mesh(kind, facing, open_progress);
            let ox = pos[0] as f32;
            let oy = pos[1] as f32;
            let oz = pos[2] as f32;
            for q in quads {
                let color = match (is_copper, q.part) {
                    (true, BlockEntityPart::ChestBase) => [0.76, 0.42, 0.28],
                    (true, BlockEntityPart::ChestLid) => [0.82, 0.48, 0.32],
                    (true, BlockEntityPart::ChestLatch) => [0.46, 0.72, 0.62],
                    (false, BlockEntityPart::ChestBase) => [0.60, 0.40, 0.18],
                    (false, BlockEntityPart::ChestLid) => [0.66, 0.46, 0.22],
                    _ => [0.88, 0.74, 0.24],
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let p = q.positions[idx];
                    out.push(EntityVertex {
                        pos: [ox + p[0], oy + p[1], oz + p[2]],
                        normal: q.normal,
                        color,
                        uv: q.uvs[idx],
                        tex_mode: 0,
                        tex_id: 0,
                    });
                }
            }
        }
        crate::block_entities::BlockEntityRenderInfo::EnchantingBook { pos, book_yaw, book_open, bob_y } => {
            use rc_mesh::block_entity_mesh::{BlockEntityPart, build_enchanting_book_mesh};
            // Obsidian pedestal base + red velvet cloth
            let origin = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            push_entity_box(out, origin, glam::Mat3::IDENTITY, Vec3::new(0.0, 0.36, 0.0), Vec3::new(0.48, 0.36, 0.48), 0.0, [0.10, 0.07, 0.16]);
            push_entity_box(out, origin, glam::Mat3::IDENTITY, Vec3::new(0.0, 0.74, 0.0), Vec3::new(0.42, 0.03, 0.42), 0.0, [0.68, 0.14, 0.18]);
            // Floating rotating open spellbook built from exact Vanilla 1/16 geometry
            let ox = pos[0] as f32;
            let oy = pos[1] as f32;
            let oz = pos[2] as f32;
            for q in build_enchanting_book_mesh(0.35 + bob_y, book_yaw, book_open) {
                let color = match q.part {
                    BlockEntityPart::BookCoverLeft | BlockEntityPart::BookCoverRight => [0.62, 0.14, 0.14],
                    BlockEntityPart::BookSpine => [0.88, 0.74, 0.24],
                    _ => [0.95, 0.91, 0.78],
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let p = q.positions[idx];
                    out.push(EntityVertex {
                        pos: [ox + p[0], oy + p[1], oz + p[2]],
                        normal: q.normal,
                        color,
                        uv: q.uvs[idx],
                        tex_mode: 0,
                        tex_id: 0,
                    });
                }
            }
        }
        crate::block_entities::BlockEntityRenderInfo::SignPost { pos, yaw } => {
            use rc_mesh::block_entity_mesh::{BlockEntityPart, SignKind, build_sign_mesh};
            let ox = pos[0] as f32;
            let oy = pos[1] as f32;
            let oz = pos[2] as f32;
            for q in build_sign_mesh(SignKind::Standing, yaw) {
                let color = match q.part {
                    BlockEntityPart::SignPost => [0.46, 0.32, 0.16],
                    _ => [0.66, 0.50, 0.28],
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let p = q.positions[idx];
                    out.push(EntityVertex {
                        pos: [ox + p[0], oy + p[1], oz + p[2]],
                        normal: q.normal,
                        color,
                        uv: q.uvs[idx],
                        tex_mode: 0,
                        tex_id: 0,
                    });
                }
            }
        }
    }
}

pub(crate) fn append_dropped_item(out: &mut Vec<EntityVertex>, item: crate::drops::DroppedItemRender) {
    let rot_y = glam::Mat3::from_rotation_y(item.yaw);
    push_entity_box(
        out,
        item.pos,
        rot_y,
        Vec3::ZERO,
        Vec3::splat(0.14),
        0.0,
        item.color,
    );
}

pub(crate) fn append_arrow(out: &mut Vec<EntityVertex>, arrow: crate::projectiles::ArrowRender) {
    let dir = arrow.dir.normalize_or_zero();
    let forward = if dir.length_squared() < 0.001 { Vec3::NEG_Z } else { dir };
    let up_ref = if forward.y.abs() > 0.95 { Vec3::X } else { Vec3::Y };
    let right = up_ref.cross(forward).normalize_or_zero();
    let up = forward.cross(right).normalize_or_zero();
    let basis = glam::Mat3::from_cols(right, up, forward);
    // Wooden shaft
    push_entity_box(out, arrow.pos, basis, Vec3::ZERO, Vec3::new(0.025, 0.025, 0.34), 0.0, [0.56, 0.38, 0.18]);
    // Iron arrowhead tip
    push_entity_box(out, arrow.pos, basis, Vec3::new(0.0, 0.0, 0.36), Vec3::new(0.045, 0.045, 0.07), 0.0, [0.80, 0.82, 0.86]);
    // White feather fletching tail
    push_entity_box(out, arrow.pos, basis, Vec3::new(0.0, 0.0, -0.32), Vec3::new(0.07, 0.015, 0.09), 0.0, [0.94, 0.94, 0.96]);
    push_entity_box(out, arrow.pos, basis, Vec3::new(0.0, 0.0, -0.32), Vec3::new(0.015, 0.07, 0.09), 0.0, [0.94, 0.94, 0.96]);
}

/// Exact Mojang 64x64 skin/mob UV box unwrapper.
/// Returns `[u0, v0, u1, v1]` in normalized `0.0..1.0` UV space for each of the 6 faces:
/// `[0]=+X(Left), [1]=-X(Right), [2]=+Y(Top), [3]=-Y(Bottom), [4]=+Z(Front), [5]=-Z(Back)`.
fn moj_box_uvs_64(u: u32, v: u32, w: u32, h: u32, d: u32) -> [[f32; 4]; 6] {
    let f = |px: u32, py: u32, pw: u32, ph: u32| -> [f32; 4] {
        [px as f32 / 64.0, py as f32 / 64.0, (px + pw) as f32 / 64.0, (py + ph) as f32 / 64.0]
    };
    [
        f(u + d + w, v + d, d, h),     // +X
        f(u, v + d, d, h),             // -X
        f(u + d, v, w, d),             // +Y
        f(u + d + w, v, w, d),         // -Y
        f(u + d, v + d, w, h),         // +Z (Front face)
        f(u + d + w + d, v + d, w, h), // -Z (Back face)
    ]
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_entity_box_ex(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
    face_uvs: [[f32; 4]; 6],
    tex_mode: u32,
    tex_id: u32,
) {
    let xform = |p: Vec3| origin + rot_y * (center + local_rot * p);
    let nform = |n: Vec3| (rot_y * (local_rot * n)).normalize().to_array();
    let (hx, hy, hz) = (half.x, half.y, half.z);
    let faces: [([Vec3; 4], Vec3); 6] = [
        ([Vec3::new( hx, -hy,  hz), Vec3::new( hx, -hy, -hz), Vec3::new( hx,  hy, -hz), Vec3::new( hx,  hy,  hz)], Vec3::X),
        ([Vec3::new(-hx, -hy, -hz), Vec3::new(-hx, -hy,  hz), Vec3::new(-hx,  hy,  hz), Vec3::new(-hx,  hy, -hz)], Vec3::NEG_X),
        ([Vec3::new(-hx,  hy,  hz), Vec3::new( hx,  hy,  hz), Vec3::new( hx,  hy, -hz), Vec3::new(-hx,  hy, -hz)], Vec3::Y),
        ([Vec3::new(-hx, -hy, -hz), Vec3::new( hx, -hy, -hz), Vec3::new( hx, -hy,  hz), Vec3::new(-hx, -hy,  hz)], Vec3::NEG_Y),
        ([Vec3::new(-hx, -hy,  hz), Vec3::new( hx, -hy,  hz), Vec3::new( hx,  hy,  hz), Vec3::new(-hx,  hy,  hz)], Vec3::Z),
        ([Vec3::new( hx, -hy, -hz), Vec3::new(-hx, -hy, -hz), Vec3::new(-hx,  hy, -hz), Vec3::new( hx,  hy, -hz)], Vec3::NEG_Z),
    ];
    for (fi, (pts, n)) in faces.iter().enumerate() {
        let wn = nform(*n);
        let wp = [xform(pts[0]).to_array(), xform(pts[1]).to_array(), xform(pts[2]).to_array(), xform(pts[3]).to_array()];
        let [u0, v0, u1, v1] = face_uvs[fi];
        // pts[0]=bottom-left, pts[1]=bottom-right, pts[2]=top-right, pts[3]=top-left
        let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
        for idx in [0, 1, 2, 0, 2, 3] {
            out.push(EntityVertex {
                pos: wp[idx],
                normal: wn,
                color,
                uv: uvs[idx],
                tex_mode,
                tex_id,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_entity_sprite_slice(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    hx: f32,
    hy: f32,
    color: [f32; 3],
    tex_mode: u32,
    tex_id: u32,
) {
    let xform = |p: Vec3| origin + rot_y * (center + local_rot * p);
    let nform = |n: Vec3| (rot_y * (local_rot * n)).normalize().to_array();
    // Emit only +Z and -Z faces so alpha-cutout 2D tools/torches never draw stray +-X/+-Y bounding-box slivers.
    let faces: [([Vec3; 4], Vec3); 2] = [
        ([Vec3::new(-hx, -hy, 0.0), Vec3::new( hx, -hy, 0.0), Vec3::new( hx,  hy, 0.0), Vec3::new(-hx,  hy, 0.0)], Vec3::Z),
        ([Vec3::new( hx, -hy, 0.0), Vec3::new(-hx, -hy, 0.0), Vec3::new(-hx,  hy, 0.0), Vec3::new( hx,  hy, 0.0)], Vec3::NEG_Z),
    ];
    let uvs = [[0.0_f32, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    for (pts, n) in &faces {
        let wn = nform(*n);
        let wp = [
            xform(pts[0]).to_array(),
            xform(pts[1]).to_array(),
            xform(pts[2]).to_array(),
            xform(pts[3]).to_array(),
        ];
        for idx in [0, 1, 2, 0, 2, 3] {
            out.push(EntityVertex {
                pos: wp[idx],
                normal: wn,
                color,
                uv: uvs[idx],
                tex_mode,
                tex_id,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_entity_box_uv64(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
    arch_id: u32,
    box_uv: (u32, u32, u32, u32, u32),
) {
    let uvs = moj_box_uvs_64(box_uv.0, box_uv.1, box_uv.2, box_uv.3, box_uv.4);
    push_entity_box_ex(out, origin, rot_y, center, local_rot, half, color, uvs, 2, arch_id);
}

fn push_entity_box_rot(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
) {
    push_entity_box_ex(out, origin, rot_y, center, local_rot, half, color, [[0.0, 0.0, 1.0, 1.0]; 6], 0, 0);
}

pub(crate) fn push_entity_box(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    half: Vec3,
    pitch_x: f32,
    color: [f32; 3],
) {
    let local_rot = glam::Mat3::from_rotation_x(pitch_x);
    push_entity_box_ex(out, origin, rot_y, center, local_rot, half, color, [[0.0, 0.0, 1.0, 1.0]; 6], 0, 0);
}

pub(crate) fn append_particle_cube(out: &mut Vec<EntityVertex>, pt: &crate::particles::Particle) {
    let s = pt.size * (pt.life / pt.max_life.max(0.01)).clamp(0.25, 1.0);
    if let Some(tid) = pt.tex_id {
        push_entity_box_ex(
            out,
            pt.pos,
            glam::Mat3::IDENTITY,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            Vec3::splat(s),
            pt.color,
            [pt.uv_rect; 6],
            1,
            tid,
        );
    } else {
        push_entity_box(
            out,
            pt.pos,
            glam::Mat3::IDENTITY,
            Vec3::ZERO,
            Vec3::splat(s),
            0.0,
            pt.color,
        );
    }
}

pub(crate) fn append_first_person_hand(
    out: &mut Vec<EntityVertex>,
    camera: &Camera,
    held: HeldItemRenderInfo,
    extruded_quads: Option<&[rc_mesh::item_model::ItemMeshQuad]>,
) {
    let fwd = camera.forward().normalize();
    let right = camera.right().normalize();
    let up = right.cross(fwd).normalize();
    let basis = glam::Mat3::from_cols(right, up, -fwd);

    // Authentic Vanilla Minecraft swing curve: sin(sqrt(swing) * PI) + equip raise/lower drop
    let swing_arc = (held.swing_progress.clamp(0.0, 1.0).sqrt() * std::f32::consts::PI).sin();
    let equip_drop = (1.0 - held.equip_progress.clamp(0.0, 1.0)) * 0.28;
    let bob_x = (held.bob_phase * 0.5).cos() * 0.016;
    let bob_y = (held.bob_phase).sin().abs() * 0.018;

    let side: f32 = if held.main_hand_left { -1.0 } else { 1.0 };
    let offset_cam = Vec3::new(
        side * (0.27 + bob_x - swing_arc * 0.11),
        -0.23 - bob_y - equip_drop - swing_arc * 0.06,
        -0.44 + swing_arc * 0.09,
    );
    let world_origin = camera.pos + basis * offset_cam;
    let hand_rot = basis
        * glam::Mat3::from_rotation_y(side * (-0.35 - swing_arc * 0.45))
        * glam::Mat3::from_rotation_x(-0.22 - swing_arc * 0.65);

    if !held.occupied {
        // Authentic Vanilla Minecraft Java `ItemInHandRenderer.renderPlayerArm` right forearm angle:
        // Sleek diagonal forearm entering from lower-right corner pointing gently forward-inward
        // (+Y cyan sleeve tucked back-right, -Y bare fist angled gracefully forward-left).
        push_entity_box_uv64(
            out,
            world_origin,
            hand_rot,
            Vec3::new(0.060, -0.032, 0.015),
            glam::Mat3::from_rotation_y(0.42)
                * glam::Mat3::from_rotation_x(-1.10)
                * glam::Mat3::from_rotation_z(0.30 + std::f32::consts::PI),
            Vec3::new(0.048, 0.145, 0.048),
            [1.0, 1.0, 1.0],
            0,
            (40, 16, 4, 12, 4),
        );
    } else if held.is_tool {
        // Authentic Vanilla 3D extruded 16x16 tool/item: uses greedy-merged voxel extrusion
        // from `rc_mesh::item_model::extrude_item_texture_rgba` when available.
        let tool_rot = glam::Mat3::from_rotation_y(0.56)
            * glam::Mat3::from_rotation_z(0.14)
            * glam::Mat3::from_rotation_x(-0.10);
        let mode = if held.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        if let Some(quads) = extruded_quads {
            let full_rot = hand_rot * tool_rot;
            let anchor = world_origin + hand_rot * Vec3::new(-0.020, 0.062, -0.010);
            let scale = 0.25_f32;
            for q in quads {
                let wn = (full_rot * Vec3::from_array(q.normal)).normalize_or_zero().to_array();
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let lp = q.positions[idx];
                    let centered = Vec3::new(lp[0] - 0.5, lp[1] - 0.5, lp[2] - 0.5) * scale;
                    let wp = anchor + full_rot * centered;
                    out.push(EntityVertex {
                        pos: wp.to_array(),
                        normal: wn,
                        color: held.tint,
                        uv: q.uvs[idx],
                        tex_mode: mode,
                        tex_id: held.tile_idx,
                    });
                }
            }
        } else {
            for dz in [-0.0042_f32, -0.0030, -0.0018, -0.0006, 0.0006, 0.0018, 0.0030, 0.0042] {
                let slice_off = tool_rot * Vec3::new(0.0, 0.0, dz);
                push_entity_sprite_slice(
                    out,
                    world_origin,
                    hand_rot,
                    Vec3::new(-0.020, 0.062, -0.010) + slice_off,
                    tool_rot,
                    0.125,
                    0.125,
                    held.tint,
                    mode,
                    held.tile_idx,
                );
            }
        }
    } else {
        // Authentic 6-face Vanilla atlas-textured 3D held miniature block (~45 deg Y-angle, prominently above hotbar)
        let mode = if held.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        let blk_rot = glam::Mat3::from_rotation_y(0.76) * glam::Mat3::from_rotation_x(0.16);
        push_entity_box_ex(
            out,
            world_origin,
            hand_rot,
            Vec3::new(-0.015, 0.075, 0.02),
            blk_rot,
            Vec3::splat(0.102),
            held.tint,
            [[0.0, 0.0, 1.0, 1.0]; 6],
            mode,
            held.tile_idx,
        );
    }

    // Authentic Vanilla Java first-person bottom-left off-hand item (torch / shield / block)
    if held.offhand.occupied {
        let oh = held.offhand;
        let oh_offset = Vec3::new(-side * (0.27 + bob_x), -0.24 - bob_y, -0.44);
        let oh_origin = camera.pos + basis * oh_offset;
        let oh_rot = basis
            * glam::Mat3::from_rotation_y(side * 0.32)
            * glam::Mat3::from_rotation_x(-0.18);
        let mode = if oh.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        if oh.is_shield {
            // Vanilla oak plank shield body + iron rim bands
            push_entity_box(
                out,
                oh_origin,
                oh_rot,
                Vec3::new(-0.02, -0.02, 0.02),
                Vec3::new(0.11, 0.19, 0.016),
                0.0,
                [0.64, 0.49, 0.29],
            );
            push_entity_box(
                out,
                oh_origin,
                oh_rot,
                Vec3::new(-0.02, 0.17, 0.02),
                Vec3::new(0.125, 0.022, 0.020),
                0.0,
                [0.70, 0.72, 0.75],
            );
            push_entity_box(
                out,
                oh_origin,
                oh_rot,
                Vec3::new(-0.02, -0.21, 0.02),
                Vec3::new(0.125, 0.022, 0.020),
                0.0,
                [0.70, 0.72, 0.75],
            );
        } else if oh.is_tool {
            let tool_rot = glam::Mat3::from_rotation_y(-0.56)
                * glam::Mat3::from_rotation_z(-0.14)
                * glam::Mat3::from_rotation_x(-0.10);
            for dz in [-0.0042_f32, -0.0030, -0.0018, -0.0006, 0.0006, 0.0018, 0.0030, 0.0042] {
                let slice_off = tool_rot * Vec3::new(0.0, 0.0, dz);
                push_entity_sprite_slice(
                    out,
                    oh_origin,
                    oh_rot,
                    Vec3::new(0.025, 0.035, -0.015) + slice_off,
                    tool_rot,
                    0.118,
                    0.118,
                    oh.tint,
                    mode,
                    oh.tile_idx,
                );
            }
        } else {
            push_entity_box_ex(
                out,
                oh_origin,
                oh_rot,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(0.082),
                oh.tint,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                mode,
                oh.tile_idx,
            );
        }
    }
}

pub(crate) fn append_rain_streak(out: &mut Vec<EntityVertex>, pos: Vec3) {
    push_entity_box(
        out,
        pos,
        glam::Mat3::IDENTITY,
        Vec3::ZERO,
        Vec3::new(0.009, 0.52, 0.009),
        0.0,
        [0.44, 0.60, 0.84],
    );
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_entities::BlockEntityRenderInfo;

    #[test]
    fn official_26_4_1_entity_ids_map_to_dedicated_archetypes() {
        assert_eq!(EntityArchetype::from_type_id(145), EntityArchetype::Villager);
        assert_eq!(EntityArchetype::from_type_id(150), EntityArchetype::Witch);
        assert_eq!(EntityArchetype::from_type_id(73), EntityArchetype::IronGolem);
        assert_eq!(EntityArchetype::from_type_id(135), EntityArchetype::SulfurCube);
        assert_eq!(EntityArchetype::from_type_id(122), EntityArchetype::Slime);
        assert_eq!(EntityArchetype::from_type_id(161), EntityArchetype::Player);
    }

    #[test]
    fn new_26_4_1_models_and_block_entities_emit_geometry() {
        for &tid in &[19, 34, 58, 73, 74, 122, 135, 145, 148, 150, 161] {
            let mut verts = Vec::new();
            let ent = EntityRenderInfo {
                pos: [0.0, 64.0, 0.0],
                yaw: 0.5,
                head_yaw: 0.5,
                head_pitch: 0.0,
                walk_phase: 1.0,
                limb_swing_amount: 0.5,
                entity_type: tid,
                hurt_flash: 0.0,
                death_progress: 0.0,
                swell: 0.0,
                metadata_flags: 0,
                equipment: [0; 6],
            };
            append_voxel_humanoid(&mut verts, &ent);
            assert!(verts.len() >= 36, "entity type {tid} emitted too few vertices: {}", verts.len());
        }

        let mut be_verts = Vec::new();
        append_block_entity(
            &mut be_verts,
            BlockEntityRenderInfo::ChestLid {
                pos: [1, 64, 2],
                yaw: 0.0,
                lid_angle_rad: 0.4,
                is_copper: true,
            },
        );
        let copper_count = be_verts.len();
        assert!(copper_count >= 72);

        append_block_entity(
            &mut be_verts,
            BlockEntityRenderInfo::Banner {
                pos: [3, 64, 4],
                yaw: 0.0,
                color: [0.8, 0.2, 0.2],
                sway_angle: 0.05,
            },
        );
        assert!(be_verts.len() > copper_count);
    }

    #[test]
    fn all_26_4_1_mobs_and_variants_mesh_cleanly() {
        // Every official 26.4.1 entity_type ID across 1.0 -> 26.4.1
        let test_ids: &[(&str, i32, u8, [i32; 6])] = &[
            ("player_default", 161, 0, [0, 0, 0, 0, 0, 0]),
            ("player_diamond_armor", 161, 0, [0, 0, 4, 4, 4, 4]),
            ("player_elytra_gliding", 161, 0x80, [0, 0, 0, 7, 0, 0]),
            ("player_swimming_glowing", 161, 0x50, [0, 0, 0, 0, 0, 0]),
            ("villager", 145, 0, [0; 6]),
            ("witch", 150, 0, [0; 6]),
            ("iron_golem_cracked", 73, 0x03, [0; 6]),
            ("copper_golem_oxidized", 28, 0x01, [0; 6]),
            ("happy_ghast", 60, 0, [0; 6]),
            ("creaking", 31, 0, [0; 6]),
            ("breeze", 17, 0, [0; 6]),
            ("warden", 148, 0, [0; 6]),
            ("sulfur_cube", 135, 0, [0; 6]),
            ("slime", 122, 0, [0; 6]),
            ("chicken", 26, 0, [0; 6]),
            ("spider", 129, 0, [0; 6]),
            ("creeper", 32, 0, [0; 6]),
            ("pig_warm", 103, 0x04, [0; 6]),
            ("cow_cold", 30, 0x08, [0; 6]),
            ("sheep", 116, 0, [0; 6]),
            ("zombie", 156, 0, [0; 6]),
            ("skeleton", 120, 0, [0; 6]),
            ("bee_angry", 11, 0x01, [0; 6]),
            ("shulker", 117, 0, [0; 6]),
            ("dolphin", 36, 0, [0; 6]),
            ("phantom", 102, 0, [0; 6]),
            ("pillager", 106, 0, [0; 6]),
            ("ravager", 114, 0, [0; 6]),
            ("fox_snow", 55, 0x04, [0; 6]),
            ("panda", 99, 0, [0; 6]),
            ("armor_stand_full", 5, 0, [0, 0, 3, 4, 2, 1]),
            ("enderman", 42, 0, [0; 6]),
            ("blaze", 14, 0, [0; 6]),
            ("ghast", 59, 0, [0; 6]),
            ("ender_dragon", 44, 0, [0; 6]),
            ("wither", 151, 0, [0; 6]),
            ("horse", 68, 0, [0; 6]),
            ("wolf", 154, 0, [0; 6]),
            ("ocelot", 94, 0, [0; 6]),
            ("guardian", 65, 0, [0; 6]),
            ("rabbit", 113, 0, [0; 6]),
            ("dropped_item", 74, 0, [0; 6]),
        ];
        for &(name, tid, flags, equip) in test_ids {
            let mut verts = Vec::new();
            let ent = EntityRenderInfo {
                pos: [0.0, 64.0, 0.0],
                yaw: 0.4,
                head_yaw: 0.2,
                head_pitch: -0.1,
                walk_phase: 1.5,
                limb_swing_amount: 0.6,
                entity_type: tid,
                hurt_flash: 0.0,
                death_progress: 0.0,
                swell: if tid == 32 { 0.5 } else { 0.0 },
                metadata_flags: flags,
                equipment: equip,
            };
            append_voxel_humanoid(&mut verts, &ent);
            assert!(!verts.is_empty(), "Entity {name} (id={tid}) emitted 0 vertices!");
            assert_eq!(verts.len() % 3, 0, "Entity {name} vertex count not multiple of 3");
            for v in &verts {
                assert!(v.pos.iter().all(|c| c.is_finite()), "NaN/Inf pos in {name}");
                assert!(v.normal.iter().all(|c| c.is_finite()), "NaN/Inf normal in {name}");
                assert!(v.color.iter().all(|c| c.is_finite()), "NaN/Inf color in {name}");
            }
        }
    }
}
