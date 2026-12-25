//! Boss entity 3D mesh builders (Warden, Ender Dragon, Wither).

use glam::Vec3;

use crate::EntityRenderInfo;
use crate::renderer::EntityVertex;

use super::{EntityArchetype, EntityAtlasLookup, MobBuildCtx, push_uv_atlas_box, tint_hurt};

pub(super) fn append_boss(
    out: &mut Vec<EntityVertex>,
    ent: &EntityRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    ctx: &MobBuildCtx,
) -> bool {
    let MobBuildCtx {
        origin,
        swing,
        hurt,
        rot_y,
        head_rot,
        archetype,
        ..
    } = *ctx;
    // W29: Warden (1.19+): `warden.png` + `warden_bioluminescent_layer` + `warden_pulsating_spots_1/2` + cosine-pulsed `warden_heart.png`
    if archetype == EntityArchetype::Warden {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let sculk_fb = tint_hurt([0.07, 0.16, 0.20], hurt);
        let base_keys = ["entity/warden/warden"];
        let bio_keys = ["entity/warden/warden_bioluminescent_layer"];
        let spot1_keys = ["entity/warden/warden_pulsating_spots_1"];
        let spot2_keys = ["entity/warden/warden_pulsating_spots_2"];
        let heart_keys = ["entity/warden/warden_heart"];
        let l_leg = glam::Mat3::from_rotation_x(swing * 0.65);
        let r_leg = glam::Mat3::from_rotation_x(-swing * 0.65);
        let l_arm = glam::Mat3::from_rotation_x(-swing * 0.8);
        let r_arm = glam::Mat3::from_rotation_x(swing * 0.8);
        let tendril_wiggle = (ent.walk_phase * 3.0).sin() * 0.18;
        let t_rot_l = head_rot * glam::Mat3::from_rotation_z(tendril_wiggle);
        let t_rot_r = head_rot * glam::Mat3::from_rotation_z(-tendril_wiggle);

        let emit_warden_layer =
            |out: &mut Vec<EntityVertex>, keys: &[&str], mode: u32, col: [f32; 3], inf: f32| {
                // Legs (6x13x6)
                push_uv_atlas_box(
                    out,
                    origin,
                    rot_y,
                    Vec3::new(-0.26, 0.42, 0.0),
                    r_leg,
                    Vec3::new(0.18 + inf, 0.42 + inf, 0.18 + inf),
                    col,
                    sculk_fb,
                    entity_atlas,
                    keys,
                    mode,
                    (128, 128),
                    (76, 48, 6, 13, 6),
                );
                push_uv_atlas_box(
                    out,
                    origin,
                    rot_y,
                    Vec3::new(0.26, 0.42, 0.0),
                    l_leg,
                    Vec3::new(0.18 + inf, 0.42 + inf, 0.18 + inf),
                    col,
                    sculk_fb,
                    entity_atlas,
                    keys,
                    mode,
                    (128, 128),
                    (76, 76, 6, 13, 6),
                );
                // Broad Ribcage Torso (18x21x11)
                push_uv_atlas_box(
                    out,
                    origin,
                    rot_y,
                    Vec3::new(0.0, 1.44, 0.0),
                    glam::Mat3::IDENTITY,
                    Vec3::new(0.56 + inf, 0.62 + inf, 0.34 + inf),
                    col,
                    sculk_fb,
                    entity_atlas,
                    keys,
                    mode,
                    (128, 128),
                    (0, 0, 18, 21, 11),
                );
                // Heavy Arms (8x28x8)
                push_uv_atlas_box(
                    out,
                    origin,
                    rot_y,
                    Vec3::new(-0.76, 1.24, 0.0),
                    r_arm,
                    Vec3::new(0.22 + inf, 0.82 + inf, 0.22 + inf),
                    col,
                    sculk_fb,
                    entity_atlas,
                    keys,
                    mode,
                    (128, 128),
                    (44, 50, 8, 28, 8),
                );
                push_uv_atlas_box(
                    out,
                    origin,
                    rot_y,
                    Vec3::new(0.76, 1.24, 0.0),
                    l_arm,
                    Vec3::new(0.22 + inf, 0.82 + inf, 0.22 + inf),
                    col,
                    sculk_fb,
                    entity_atlas,
                    keys,
                    mode,
                    (128, 128),
                    (0, 58, 8, 28, 8),
                );
                // Wide Head (16x16x10)
                push_uv_atlas_box(
                    out,
                    origin,
                    rot_y,
                    Vec3::new(0.0, 2.38, 0.0),
                    head_rot,
                    Vec3::new(0.46 + inf, 0.44 + inf, 0.30 + inf),
                    col,
                    sculk_fb,
                    entity_atlas,
                    keys,
                    mode,
                    (128, 128),
                    (0, 32, 16, 16, 10),
                );
                // Dual Sculpted Sensory Tendrils (16x16x1)
                push_uv_atlas_box(
                    out,
                    origin,
                    rot_y,
                    Vec3::new(-0.62, 2.66, 0.0),
                    t_rot_r,
                    Vec3::new(0.22 + inf, 0.34 + inf, 0.025 + inf),
                    col,
                    sculk_fb,
                    entity_atlas,
                    keys,
                    mode,
                    (128, 128),
                    (58, 0, 16, 16, 0),
                );
                push_uv_atlas_box(
                    out,
                    origin,
                    rot_y,
                    Vec3::new(0.62, 2.66, 0.0),
                    t_rot_l,
                    Vec3::new(0.22 + inf, 0.34 + inf, 0.025 + inf),
                    col,
                    sculk_fb,
                    entity_atlas,
                    keys,
                    mode,
                    (128, 128),
                    (58, 32, 16, 16, 0),
                );
            };

        // Base Warden texture
        emit_warden_layer(out, &base_keys, 3, white_tint, 0.0);
        // Steady bioluminescent sculk markings (mode 5)
        if entity_atlas
            .and_then(|a| a.resolve_any(&bio_keys))
            .is_some()
        {
            emit_warden_layer(out, &bio_keys, 5, [0.92, 1.0, 1.0], 0.008);
        }
        // Alternating pulsating sculk spots (mode 5 | 0x80 GPU cosine heartbeat)
        let spot_pulse1 = 0.45 + 0.55 * (ent.walk_phase * 2.5).cos().abs();
        let spot_pulse2 = 0.45
            + 0.55
                * (ent.walk_phase * 2.5 + std::f32::consts::FRAC_PI_2)
                    .cos()
                    .abs();
        if entity_atlas
            .and_then(|a| a.resolve_any(&spot1_keys))
            .is_some()
        {
            emit_warden_layer(out, &spot1_keys, 5 | 0x80, [spot_pulse1; 3], 0.012);
        }
        if entity_atlas
            .and_then(|a| a.resolve_any(&spot2_keys))
            .is_some()
        {
            emit_warden_layer(out, &spot2_keys, 5 | 0x80, [spot_pulse2; 3], 0.014);
        }
        // Cosine-pulsed glowing soul heart core inside ribcage (`warden_heart.png`, mode 5 | 0x80)
        if entity_atlas
            .and_then(|a| a.resolve_any(&heart_keys))
            .is_some()
        {
            let hb = 0.55 + 0.45 * (ent.walk_phase * 4.0).cos().abs();
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                Vec3::new(0.0, 1.44, 0.0),
                glam::Mat3::IDENTITY,
                Vec3::new(0.578, 0.638, 0.358),
                [hb, hb, hb],
                [0.22, 0.92, 0.96],
                entity_atlas,
                &heart_keys,
                5 | 0x80,
                (128, 128),
                (0, 0, 18, 21, 11),
            );
        }
        return true;
    }

    // W29: Ender Dragon (`dragon.png` + `dragon_eyes.png`, 5-seg curved neck, hinged jaw, 2-seg articulated wings + membranes, 12-seg undulating tail)
    if archetype == EntityArchetype::EnderDragon {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let scale_fb = tint_hurt([0.11, 0.11, 0.13], hurt);
        let keys = ["entity/enderdragon/dragon"];
        let eye_keys = ["entity/enderdragon/dragon_eyes"];
        let flap1 = (ent.walk_phase * 2.4).sin() * 0.45;
        let flap2 = (ent.walk_phase * 2.4 - 0.65).sin() * 0.55;
        let jaw_open = 0.18 + (ent.walk_phase * 1.6).sin().abs() * 0.34;
        // Main Body (24x24x64 scaled to blocks) + 3 dorsal scales
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 1.45, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.75, 0.72, 1.95),
            white_tint,
            scale_fb,
            entity_atlas,
            &keys,
            3,
            (256, 256),
            (0, 0, 24, 24, 64),
        );
        for z_off in [-1.1_f32, 0.0, 1.1] {
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                Vec3::new(0.0, 2.32, z_off),
                glam::Mat3::IDENTITY,
                Vec3::new(0.09, 0.20, 0.32),
                white_tint,
                scale_fb,
                entity_atlas,
                &keys,
                3,
                (256, 256),
                (220, 53, 2, 6, 12),
            );
        }
        // 5-segment curved articulated neck
        let mut neck_pos = Vec3::new(0.0, 1.55, 1.95);
        for seg in 0..5 {
            let t = seg as f32;
            let wave_y = (ent.walk_phase * 2.0 + t * 0.45).sin() * 0.08;
            let wave_x = ent.head_yaw * (t + 1.0) * 0.08;
            neck_pos += Vec3::new(wave_x * 0.28, 0.06 + wave_y, 0.56);
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                neck_pos,
                glam::Mat3::IDENTITY,
                Vec3::new(0.30, 0.30, 0.32),
                white_tint,
                scale_fb,
                entity_atlas,
                &keys,
                3,
                (256, 256),
                (192, 104, 10, 10, 10),
            );
        }
        // Head (16x16x16) + Snout (12x5x16) + Hinged opening/closing lower Jaw (12x4x16)
        let head_center = neck_pos + Vec3::new(0.0, 0.08, 0.52);
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            head_center,
            head_rot,
            Vec3::new(0.48, 0.48, 0.48),
            white_tint,
            scale_fb,
            entity_atlas,
            &keys,
            3,
            (256, 256),
            (112, 30, 16, 16, 16),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            head_center + head_rot * Vec3::new(0.0, 0.04, 0.86),
            head_rot,
            Vec3::new(0.36, 0.16, 0.46),
            white_tint,
            scale_fb,
            entity_atlas,
            &keys,
            3,
            (256, 256),
            (176, 44, 12, 5, 16),
        );
        let jaw_rot = head_rot * glam::Mat3::from_rotation_x(jaw_open);
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            head_center + head_rot * Vec3::new(0.0, -0.22, 0.80),
            jaw_rot,
            Vec3::new(0.35, 0.12, 0.44),
            white_tint,
            scale_fb,
            entity_atlas,
            &keys,
            3,
            (256, 256),
            (176, 65, 12, 4, 16),
        );
        // Emissive purple dragon eyes (`dragon_eyes.png`, fullbright mode 5)
        if entity_atlas
            .and_then(|a| a.resolve_any(&eye_keys))
            .is_some()
        {
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                head_center,
                head_rot,
                Vec3::new(0.495, 0.495, 0.495),
                [1.0, 1.0, 1.0],
                [0.92, 0.20, 0.96],
                entity_atlas,
                &eye_keys,
                5,
                (256, 256),
                (112, 30, 16, 16, 16),
            );
        }
        // Wide 2-segment articulated flapping wings + cutout wing membranes
        for side in [-1.0_f32, 1.0] {
            let r1 = glam::Mat3::from_rotation_z(-side * flap1);
            let r2 = glam::Mat3::from_rotation_z(-side * (flap1 + flap2 * 0.65));
            let shoulder = Vec3::new(side * 0.72, 1.85, 0.35);
            let elbow = shoulder + r1 * Vec3::new(side * 2.10, 0.0, 0.0);
            // Inner wing bone + membrane
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                shoulder + r1 * Vec3::new(side * 1.05, 0.0, 0.10),
                r1,
                Vec3::new(1.05, 0.14, 0.14),
                white_tint,
                scale_fb,
                entity_atlas,
                &keys,
                3,
                (256, 256),
                (112, 88, 56, 8, 8),
            );
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                shoulder + r1 * Vec3::new(side * 1.05, -0.02, -0.82),
                r1,
                Vec3::new(1.05, 0.025, 0.92),
                white_tint,
                scale_fb,
                entity_atlas,
                &keys,
                3,
                (256, 256),
                (0, 88, 56, 0, 56),
            );
            // Outer wing tip bone + membrane
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                elbow + r2 * Vec3::new(side * 1.15, 0.0, 0.08),
                r2,
                Vec3::new(1.15, 0.09, 0.09),
                white_tint,
                scale_fb,
                entity_atlas,
                &keys,
                3,
                (256, 256),
                (112, 136, 56, 4, 4),
            );
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                elbow + r2 * Vec3::new(side * 1.15, -0.02, -0.78),
                r2,
                Vec3::new(1.15, 0.02, 0.85),
                white_tint,
                scale_fb,
                entity_atlas,
                &keys,
                3,
                (256, 256),
                (0, 144, 56, 0, 56),
            );
        }
        // 12-segment undulating tapering tail
        let mut tail_pos = Vec3::new(0.0, 1.42, -1.95);
        for seg in 0..12 {
            let t = seg as f32;
            let taper = 1.0 - t * 0.045;
            let wave_y = (ent.walk_phase * 2.2 - t * 0.42).sin() * 0.10;
            let wave_x = (ent.walk_phase * 1.5 - t * 0.35).cos() * 0.07;
            tail_pos += Vec3::new(wave_x, wave_y, -0.46 * taper);
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                tail_pos,
                glam::Mat3::IDENTITY,
                Vec3::new(0.28, 0.28, 0.26) * taper,
                white_tint,
                scale_fb,
                entity_atlas,
                &keys,
                3,
                (256, 256),
                (192, 104, 10, 10, 10),
            );
        }
        return true;
    }

    // W29: Wither (`wither.png` / `wither_invulnerable.png`, 3 independently oriented skull heads + curved ribcage spine)
    if archetype == EntityArchetype::Wither {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let bone_fb = tint_hurt([0.14, 0.14, 0.16], hurt);
        let invuln = (ent.metadata_flags & 0x02) != 0;
        let keys: &[&str] = if invuln {
            &["entity/wither/wither_invulnerable", "entity/wither/wither"]
        } else {
            &["entity/wither/wither"]
        };
        let hover = (ent.walk_phase * 1.8).sin() * 0.10;
        let spine_pitch = glam::Mat3::from_rotation_x(0.22 + (ent.walk_phase * 1.8).cos() * 0.08);
        let tail_pitch = glam::Mat3::from_rotation_x(0.55 + (ent.walk_phase * 1.8).cos() * 0.12);
        // Upper shoulder crossbar (20x3x3)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 2.08 + hover, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.64, 0.10, 0.10),
            white_tint,
            bone_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (0, 16, 20, 3, 3),
        );
        // Curved thoracic spine (3x10x3) + 3 pairs of curved ribs (11x2x2)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 1.56 + hover, -0.08),
            spine_pitch,
            Vec3::new(0.11, 0.42, 0.11),
            white_tint,
            bone_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (0, 22, 3, 10, 3),
        );
        for (ri, ry) in [1.82_f32, 1.56, 1.30].iter().enumerate() {
            let rz = -0.03 - ri as f32 * 0.06;
            let half_w = 0.38 - ri as f32 * 0.04;
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                Vec3::new(0.0, *ry + hover, rz),
                spine_pitch,
                Vec3::new(half_w, 0.065, 0.09),
                white_tint,
                bone_fb,
                entity_atlas,
                keys,
                3,
                (64, 64),
                (24, 22, 11, 2, 2),
            );
        }
        // Curved lower tail spine (3x6x3)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.96 + hover, -0.32),
            tail_pitch,
            Vec3::new(0.10, 0.24, 0.10),
            white_tint,
            bone_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (12, 22, 3, 6, 3),
        );
        // 3 independently oriented skull heads (center 8x8x8 + left/right scanning 6x6x6)
        let left_head_rot = glam::Mat3::from_rotation_y(
            ent.head_yaw * 0.5 + 0.35 + (ent.walk_phase * 1.1).sin() * 0.28,
        ) * glam::Mat3::from_rotation_x(-ent.head_pitch * 0.5);
        let right_head_rot = glam::Mat3::from_rotation_y(
            ent.head_yaw * 0.5 - 0.35 - (ent.walk_phase * 1.3).cos() * 0.28,
        ) * glam::Mat3::from_rotation_x(-ent.head_pitch * 0.5);
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 2.48 + hover, 0.0),
            head_rot,
            Vec3::new(0.26, 0.26, 0.26),
            white_tint,
            bone_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (0, 0, 8, 8, 8),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(-0.62, 2.34 + hover, 0.0),
            right_head_rot,
            Vec3::new(0.20, 0.20, 0.20),
            white_tint,
            bone_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (32, 0, 6, 6, 6),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.62, 2.34 + hover, 0.0),
            left_head_rot,
            Vec3::new(0.20, 0.20, 0.20),
            white_tint,
            bone_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (32, 0, 6, 6, 6),
        );
        return true;
    }

    false
}
