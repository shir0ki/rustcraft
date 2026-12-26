//! Projectile & floating combat entity 3D mesh builders (Arrows, Tridents, Fireballs, End Crystals, Experience Orbs).

use glam::Vec3;

use crate::types::EntityRenderInfo;
use crate::types::EntityVertex;

use super::{EntityAtlasLookup, push_entity_box, push_entity_box_ex};

pub(super) fn append_projectile_entity(
    out: &mut Vec<EntityVertex>,
    ent: &EntityRenderInfo,
    origin: Vec3,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let vel_dir = Vec3::new(
        ent.yaw.sin(),
        (ent.vel_y * 0.05).clamp(-1.0, 1.0),
        ent.yaw.cos(),
    );
    use crate::types::EntityKind;
    let kind = match ent.entity_kind {
        EntityKind::SpectralArrow => rc_gameplay::projectiles::ProjectileKind::SpectralArrow,
        EntityKind::Trident => rc_gameplay::projectiles::ProjectileKind::Trident,
        EntityKind::EnderPearl => rc_gameplay::projectiles::ProjectileKind::EnderPearl,
        EntityKind::EyeOfEnder => rc_gameplay::projectiles::ProjectileKind::EyeOfEnder,
        EntityKind::Snowball => rc_gameplay::projectiles::ProjectileKind::Snowball,
        EntityKind::Egg => rc_gameplay::projectiles::ProjectileKind::Egg,
        EntityKind::Potion => rc_gameplay::projectiles::ProjectileKind::Potion,
        EntityKind::Fireball => rc_gameplay::projectiles::ProjectileKind::Fireball,
        EntityKind::SmallFireball => rc_gameplay::projectiles::ProjectileKind::SmallFireball,
        EntityKind::WindCharge => rc_gameplay::projectiles::ProjectileKind::WindCharge,
        EntityKind::FishingBobber => rc_gameplay::projectiles::ProjectileKind::FishingBobber,
        _ => rc_gameplay::projectiles::ProjectileKind::Arrow,
    };
    append_arrow(
        out,
        rc_gameplay::projectiles::ArrowRender {
            pos: origin,
            dir: vel_dir,
            kind,
            age: ent.walk_phase,
        },
        entity_atlas,
    );
}

pub fn append_end_crystal(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    phase: f32,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    // Obsidian base slab (`2×0.5×2`)
    push_entity_box(
        out,
        origin,
        glam::Mat3::IDENTITY,
        Vec3::new(0.0, 0.125, 0.0),
        Vec3::new(0.50, 0.125, 0.50),
        0.0,
        [0.12, 0.09, 0.18],
    );

    let bob = (phase * 2.2).sin() * 0.14;
    let center = origin + Vec3::new(0.0, 1.05 + bob, 0.0);
    let crystal_rect = entity_atlas.and_then(|a| a.uv_rect("entity/end_crystal/end_crystal"));
    let (uvs, base_mode) = if let Some([u0, v0, u1, v1]) = crystal_rect {
        ([[u0, v0, u1, v1]; 6], 3u32)
    } else {
        ([[0.0, 0.0, 1.0, 1.0]; 6], 0u32)
    };

    // Inner glowing purple rune core (emissive)
    let rot_core = glam::Mat3::from_rotation_y(phase * 1.9)
        * glam::Mat3::from_rotation_x(phase * 1.3)
        * glam::Mat3::from_rotation_z(0.62);
    push_entity_box_ex(
        out,
        center,
        rot_core,
        Vec3::ZERO,
        glam::Mat3::IDENTITY,
        Vec3::splat(0.24),
        [0.92, 0.24, 0.96],
        uvs,
        base_mode | 0x20u32,
        0,
    );

    // 2 counter-rotating translucent glass cages (`0x80` translucent pass)
    let rot_mid = glam::Mat3::from_rotation_y(-phase * 1.35)
        * glam::Mat3::from_rotation_z(phase * 0.85)
        * glam::Mat3::from_rotation_x(0.78);
    push_entity_box_ex(
        out,
        center,
        rot_mid,
        Vec3::ZERO,
        glam::Mat3::IDENTITY,
        Vec3::splat(0.36),
        [0.88, 0.80, 0.98],
        uvs,
        0x80u32,
        0,
    );

    let rot_outer =
        glam::Mat3::from_rotation_y(phase * 0.95) * glam::Mat3::from_rotation_x(-phase * 1.15);
    push_entity_box_ex(
        out,
        center,
        rot_outer,
        Vec3::ZERO,
        glam::Mat3::IDENTITY,
        Vec3::splat(0.46),
        [0.72, 0.86, 1.00],
        uvs,
        0x80u32,
        0,
    );
}

/// W38: Size-tiered Experience Orb pulsing smoothly between lime-green `#99FF33` and bright gold `#FFE040`.
pub fn append_experience_orb(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    phase: f32,
    xp_value: u32,
) {
    let scale = match xp_value {
        0..=2 => 0.11,
        3..=6 => 0.14,
        7..=16 => 0.17,
        17..=36 => 0.21,
        _ => 0.26,
    };
    let pulse = (phase * 4.5).sin() * 0.5 + 0.5;
    let lime = [0.60_f32, 1.00, 0.20]; // #99FF33
    let gold = [1.00_f32, 0.88, 0.25]; // #FFE040
    let col = [
        lime[0] + (gold[0] - lime[0]) * pulse,
        lime[1] + (gold[1] - lime[1]) * pulse,
        lime[2] + (gold[2] - lime[2]) * pulse,
    ];
    let bob = (phase * 3.1).sin() * 0.08;
    let rot = glam::Mat3::from_rotation_y(phase * 2.4) * glam::Mat3::from_rotation_x(phase * 1.2);
    // Glowing translucent outer orb + bright inner core
    push_entity_box_ex(
        out,
        origin + Vec3::new(0.0, 0.20 + bob, 0.0),
        rot,
        Vec3::ZERO,
        glam::Mat3::IDENTITY,
        Vec3::splat(scale),
        col,
        [[0.0, 0.0, 1.0, 1.0]; 6],
        0x20u32 | 0x80u32,
        0,
    );
    push_entity_box_ex(
        out,
        origin + Vec3::new(0.0, 0.20 + bob, 0.0),
        rot,
        Vec3::ZERO,
        glam::Mat3::IDENTITY,
        Vec3::splat(scale * 0.58),
        [1.0, 1.0, 0.72],
        [[0.0, 0.0, 1.0, 1.0]; 6],
        0x20u32,
        0,
    );
}

/// W38: Full combat projectile renderer (arrows, spectral arrows, trident, pearls, fireballs,
/// snowballs, eggs, potions, wind charges, and fishing bobbers).
pub fn append_arrow(
    out: &mut Vec<EntityVertex>,
    arrow: rc_gameplay::projectiles::ArrowRender,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    use rc_gameplay::projectiles::ProjectileKind;
    let basis = rc_gameplay::projectiles::projectile_basis_from_dir(arrow.dir);
    let age = arrow.age;

    match arrow.kind {
        ProjectileKind::Arrow | ProjectileKind::SpectralArrow => {
            let is_spectral = arrow.kind == ProjectileKind::SpectralArrow;
            let key = if is_spectral {
                "entity/projectiles/arrow_spectral"
            } else {
                "entity/projectiles/arrow"
            };
            let emissive = if is_spectral { 0x20u32 } else { 0u32 };
            let rect = entity_atlas.and_then(|a| a.uv_rect(key));
            let shaft_col = if is_spectral {
                [1.0, 0.86, 0.26]
            } else {
                [0.56, 0.38, 0.18]
            };
            let tip_col = if is_spectral {
                [1.0, 0.94, 0.52]
            } else {
                [0.80, 0.82, 0.86]
            };
            let fletch_col = if is_spectral {
                [1.0, 0.88, 0.42]
            } else {
                [0.94, 0.94, 0.96]
            };
            let (uvs, mode) = if let Some([u0, v0, u1, v1]) = rect {
                ([[u0, v0, u1, v1]; 6], 3u32 | emissive)
            } else {
                ([[0.0, 0.0, 1.0, 1.0]; 6], emissive)
            };
            // Orthogonal crossed shaft blades + arrowhead + X fletching planes
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::new(0.055, 0.012, 0.36),
                if rect.is_some() { [1.0; 3] } else { shaft_col },
                uvs,
                mode,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::new(0.012, 0.055, 0.36),
                if rect.is_some() { [1.0; 3] } else { shaft_col },
                uvs,
                mode,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::new(0.0, 0.0, 0.38),
                glam::Mat3::IDENTITY,
                Vec3::new(0.045, 0.045, 0.065),
                tip_col,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                emissive,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::new(0.0, 0.0, -0.33),
                glam::Mat3::IDENTITY,
                Vec3::new(0.085, 0.012, 0.085),
                fletch_col,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                emissive,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::new(0.0, 0.0, -0.33),
                glam::Mat3::IDENTITY,
                Vec3::new(0.012, 0.085, 0.085),
                fletch_col,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                emissive,
                0,
            );
        }
        ProjectileKind::Trident => {
            let rect = entity_atlas.and_then(|a| a.uv_rect("entity/trident/trident"));
            let (uvs, mode, col) = if let Some([u0, v0, u1, v1]) = rect {
                ([[u0, v0, u1, v1]; 6], 3u32 | 0x10u32, [1.0; 3])
            } else {
                ([[0.0, 0.0, 1.0, 1.0]; 6], 0x10u32, [0.34, 0.68, 0.66])
            };
            // Long sleek pole
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::new(0.032, 0.032, 0.78),
                col,
                uvs,
                mode,
                0,
            );
            // Crossguard & 3-prong head
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::new(0.0, 0.0, 0.62),
                glam::Mat3::IDENTITY,
                Vec3::new(0.16, 0.032, 0.045),
                col,
                uvs,
                mode,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::new(0.0, 0.0, 0.86),
                glam::Mat3::IDENTITY,
                Vec3::new(0.025, 0.025, 0.16),
                [0.84, 0.94, 0.96],
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x10u32,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::new(-0.14, 0.0, 0.79),
                glam::Mat3::IDENTITY,
                Vec3::new(0.022, 0.022, 0.14),
                [0.84, 0.94, 0.96],
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x10u32,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::new(0.14, 0.0, 0.79),
                glam::Mat3::IDENTITY,
                Vec3::new(0.022, 0.022, 0.14),
                [0.84, 0.94, 0.96],
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x10u32,
                0,
            );
        }
        ProjectileKind::WindCharge => {
            let spin =
                glam::Mat3::from_rotation_y(age * 8.5) * glam::Mat3::from_rotation_x(age * 5.2);
            let rect = entity_atlas.and_then(|a| a.uv_rect("entity/projectiles/wind_charge"));
            let (uvs, mode) = if let Some([u0, v0, u1, v1]) = rect {
                ([[u0, v0, u1, v1]; 6], 3u32 | 0x20u32)
            } else {
                ([[0.0, 0.0, 1.0, 1.0]; 6], 0x20u32)
            };
            push_entity_box_ex(
                out,
                arrow.pos,
                spin,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(0.14),
                [0.84, 0.95, 1.0],
                uvs,
                mode,
                0,
            );
            let ring_spin =
                glam::Mat3::from_rotation_y(-age * 11.0) * glam::Mat3::from_rotation_z(0.5);
            push_entity_box_ex(
                out,
                arrow.pos,
                ring_spin,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::new(0.24, 0.07, 0.24),
                [0.76, 0.92, 1.0],
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x80u32 | 0x20u32,
                0,
            );
        }
        ProjectileKind::Fireball | ProjectileKind::SmallFireball => {
            let r = if arrow.kind == ProjectileKind::Fireball {
                0.34
            } else {
                0.16
            };
            let spin =
                glam::Mat3::from_rotation_y(age * 6.0) * glam::Mat3::from_rotation_x(age * 4.5);
            push_entity_box_ex(
                out,
                arrow.pos,
                spin,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(r * 0.72),
                [1.0, 0.92, 0.28],
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x20u32,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                spin,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(r),
                [1.0, 0.42, 0.08],
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x20u32 | 0x80u32,
                0,
            );
        }
        ProjectileKind::FishingBobber => {
            // Classic red-and-white float + top wire hook loop
            push_entity_box(
                out,
                arrow.pos,
                glam::Mat3::IDENTITY,
                Vec3::new(0.0, -0.04, 0.0),
                Vec3::splat(0.08),
                0.0,
                [0.96, 0.96, 0.98],
            );
            push_entity_box(
                out,
                arrow.pos,
                glam::Mat3::IDENTITY,
                Vec3::new(0.0, 0.04, 0.0),
                Vec3::new(0.082, 0.055, 0.082),
                0.0,
                [0.88, 0.14, 0.12],
            );
            push_entity_box(
                out,
                arrow.pos,
                glam::Mat3::IDENTITY,
                Vec3::new(0.0, 0.12, 0.0),
                Vec3::new(0.015, 0.04, 0.015),
                0.0,
                [0.18, 0.18, 0.20],
            );
        }
        ProjectileKind::EnderPearl | ProjectileKind::EyeOfEnder => {
            let is_eye = arrow.kind == ProjectileKind::EyeOfEnder;
            let spin = glam::Mat3::from_rotation_y(age * 4.2);
            let outer = if is_eye {
                [0.22, 0.62, 0.48]
            } else {
                [0.09, 0.34, 0.32]
            };
            let core = if is_eye {
                [0.96, 0.94, 0.38]
            } else {
                [0.36, 0.92, 0.80]
            };
            push_entity_box_ex(
                out,
                arrow.pos,
                spin,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(0.14),
                outer,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x20u32,
                0,
            );
            push_entity_box_ex(
                out,
                arrow.pos,
                spin,
                Vec3::new(0.0, 0.0, 0.145),
                glam::Mat3::IDENTITY,
                Vec3::splat(0.055),
                core,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x20u32,
                0,
            );
        }
        ProjectileKind::Snowball => {
            push_entity_box(
                out,
                arrow.pos,
                basis,
                Vec3::ZERO,
                Vec3::splat(0.12),
                0.0,
                [0.95, 0.97, 1.0],
            );
        }
        ProjectileKind::Egg => {
            push_entity_box(
                out,
                arrow.pos,
                basis,
                Vec3::ZERO,
                Vec3::new(0.10, 0.13, 0.10),
                0.0,
                [0.93, 0.87, 0.72],
            );
        }
        ProjectileKind::Potion => {
            push_entity_box_ex(
                out,
                arrow.pos,
                basis,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(0.12),
                [0.80, 0.28, 0.88],
                [[0.0, 0.0, 1.0, 1.0]; 6],
                0x80u32 | 0x20u32,
                0,
            );
            push_entity_box(
                out,
                arrow.pos,
                basis,
                Vec3::new(0.0, 0.14, 0.0),
                Vec3::new(0.045, 0.05, 0.045),
                0.0,
                [0.88, 0.90, 0.94],
            );
        }
    }
}
