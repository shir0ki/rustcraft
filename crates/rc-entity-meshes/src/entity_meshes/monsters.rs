//! Hostile & neutral monster / golem entity 3D mesh builders (Creeper, Spider, Enderman, Slime, Golems, Creaking, Breeze, Guardian, Shulker, Phantom, Ravager, Blaze, Ghast).

use glam::Vec3;
use rc_mesh::entity_rig::{BoneId, EntityRig, EntityRigKind, RigPose};

use crate::types::EntityRenderInfo;
use crate::types::EntityVertex;

use super::{
    EntityArchetype, EntityAtlasLookup, MobBuildCtx, append_rig_quads, append_rig_quads_mode,
    push_entity_box, push_entity_box_rot, push_uv_atlas_box, scale_rig_quads_aniso, tint_hurt,
};

pub(super) fn append_monster(
    out: &mut Vec<EntityVertex>,
    ent: &EntityRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    ctx: &MobBuildCtx,
) -> bool {
    let MobBuildCtx {
        origin,
        amp,
        swing,
        hurt,
        rot_y,
        head_rot,
        archetype,
        ..
    } = *ctx;
    let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
    // W28: Copper Golem (26.x / 1.21.9): 4 oxidation stages + spinning lightning-rod antenna + emissive eyes
    if archetype == EntityArchetype::CopperGolem {
        let ox_stage = ent.variant_id.clamp(0, 3) as usize;
        let ox_keys: [&str; 4] = [
            "entity/copper_golem/copper_golem",
            "entity/copper_golem/exposed_copper_golem",
            "entity/copper_golem/weathered_copper_golem",
            "entity/copper_golem/oxidized_copper_golem",
        ];
        let ox_tints: [[f32; 3]; 4] = [
            [1.0, 1.0, 1.0],
            [0.86, 0.76, 0.68],
            [0.54, 0.78, 0.66],
            [0.36, 0.78, 0.70],
        ];
        let has_exact_ox = entity_atlas
            .and_then(|a| a.resolve_any(&[ox_keys[ox_stage]]))
            .is_some();
        let tint = tint_hurt(
            if has_exact_ox {
                [1.0, 1.0, 1.0]
            } else {
                ox_tints[ox_stage]
            },
            hurt,
        );
        let rod_spin = if ox_stage == 3 {
            0.0
        } else {
            ent.walk_phase * (2.4 - ox_stage as f32 * 0.55)
        };
        let rig = EntityRig::preset(EntityRigKind::CopperGolem);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing * 0.9,
            right_leg_pitch: -swing * 0.9,
            left_arm_pitch: -swing,
            right_arm_pitch: swing,
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: rod_spin,
            baby: false,
            scale: 1.0,
        };
        let quads = rig.evaluate_quads(&pose);
        append_rig_quads(
            out,
            origin,
            rot_y,
            &quads,
            tint,
            entity_atlas,
            &[ox_keys[ox_stage], "entity/copper_golem/copper_golem"],
            18,
        );
        // Emissive eyes overlay if present in atlas
        let eye_keys = [
            "entity/copper_golem/copper_golem_eyes",
            "entity/copper_golem/exposed_copper_golem_eyes",
        ];
        if entity_atlas
            .and_then(|a| a.resolve_any(&eye_keys))
            .is_some()
        {
            let eye_quads = rig.inflated_outer_layer(0.06).evaluate_quads(&pose);
            append_rig_quads_mode(
                out,
                origin,
                rot_y,
                &eye_quads,
                [1.0, 1.0, 1.0],
                entity_atlas,
                &eye_keys,
                5,
                18,
            );
        }
        return true;
    }

    // W29: Creaking (1.21.4+): asymmetrical twisted Pale Oak bark body (`creaking.png`) + 3 bright orange emissive eyes (`creaking_eyes.png`)
    if archetype == EntityArchetype::Creaking {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let bark_fb = tint_hurt([0.34, 0.33, 0.34], hurt);
        let keys = ["entity/creaking/creaking"];
        let eye_keys = ["entity/creaking/creaking_eyes"];
        let tilt = glam::Mat3::from_rotation_z(0.08);
        let l_leg = glam::Mat3::from_rotation_x(swing * 0.75);
        let r_leg = glam::Mat3::from_rotation_x(-swing * 0.75);
        let l_arm = glam::Mat3::from_rotation_x(-swing * 0.65);
        let r_arm = glam::Mat3::from_rotation_x(swing * 0.65);
        // Tall spindly legs (3x14x3)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(-0.14, 0.52, 0.0),
            r_leg,
            Vec3::new(0.095, 0.52, 0.095),
            white_tint,
            bark_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (0, 40, 3, 14, 3),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.14, 0.52, 0.0),
            l_leg,
            Vec3::new(0.095, 0.52, 0.095),
            white_tint,
            bark_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (14, 40, 3, 14, 3),
        );
        // Twisted asymmetrical pale-oak torso (6x12x5)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 1.40, 0.0),
            tilt,
            Vec3::new(0.22, 0.38, 0.16),
            white_tint,
            bark_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (0, 16, 6, 12, 5),
        );
        // Asymmetrical raised left shoulder & long gnarled arms (3x22x3)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(-0.33, 1.48, 0.0),
            r_arm,
            Vec3::new(0.095, 0.62, 0.095),
            white_tint,
            bark_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (24, 16, 3, 22, 3),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.33, 1.32, 0.0),
            l_arm,
            Vec3::new(0.095, 0.58, 0.095),
            white_tint,
            bark_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (38, 16, 3, 22, 3),
        );
        // Elongated asymmetrical head (6x10x6) + bark crown branch
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(-0.04, 2.10, 0.02),
            head_rot,
            Vec3::new(0.19, 0.32, 0.19),
            white_tint,
            bark_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (0, 0, 6, 10, 6),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(-0.14, 2.48, 0.02),
            head_rot,
            Vec3::new(0.08, 0.14, 0.05),
            white_tint,
            bark_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (24, 0, 4, 6, 2),
        );
        // Glowing 3-dot bright orange eyes (`creaking_eyes.png`, fullbright mode 5)
        if entity_atlas
            .and_then(|a| a.resolve_any(&eye_keys))
            .is_some()
        {
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                Vec3::new(-0.04, 2.10, 0.02),
                head_rot,
                Vec3::new(0.198, 0.328, 0.198),
                [1.0, 1.0, 1.0],
                [1.0, 0.62, 0.10],
                entity_atlas,
                &eye_keys,
                5,
                (64, 64),
                (0, 0, 6, 10, 6),
            );
        } else {
            let eye_orange = [1.0, 0.62, 0.10];
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                Vec3::new(-0.08, 2.20, 0.215),
                head_rot,
                Vec3::new(0.055, 0.025, 0.01),
                eye_orange,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                Vec3::new(0.06, 2.12, 0.215),
                head_rot,
                Vec3::new(0.055, 0.025, 0.01),
                eye_orange,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                Vec3::new(-0.04, 2.02, 0.215),
                head_rot,
                Vec3::new(0.055, 0.025, 0.01),
                eye_orange,
            );
        }
        return true;
    }

    // W29: Breeze (1.21+): floating brow-head (`breeze.png`) + emissive `breeze_eyes.png` + 3 counter-rotating translucent `breeze_wind.png` vortex rings
    if archetype == EntityArchetype::Breeze {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let rod_fb = tint_hurt([0.66, 0.74, 0.92], hurt);
        let wind_fb = tint_hurt([0.82, 0.90, 0.98], hurt);
        let body_keys = ["entity/breeze/breeze"];
        let eye_keys = ["entity/breeze/breeze_eyes"];
        let wind_keys = ["entity/breeze/breeze_wind"];
        let hover = (ent.walk_phase * 2.2).sin() * 0.08;
        let spin_cw = glam::Mat3::from_rotation_y(ent.walk_phase * 5.2);
        let spin_ccw = glam::Mat3::from_rotation_y(-ent.walk_phase * 6.8);
        let spin_top = glam::Mat3::from_rotation_y(ent.walk_phase * 4.4);
        // Central wind rod (4x16x4)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.76 + hover, 0.0),
            spin_cw,
            Vec3::new(0.11, 0.44, 0.11),
            white_tint,
            rod_fb,
            entity_atlas,
            &body_keys,
            3,
            (32, 32),
            (0, 17, 4, 10, 4),
        );
        // Floating head (8x8x8) + expressive eyebrows
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 1.48 + hover, 0.0),
            head_rot,
            Vec3::new(0.25, 0.25, 0.25),
            white_tint,
            rod_fb,
            entity_atlas,
            &body_keys,
            3,
            (32, 32),
            (0, 0, 8, 8, 8),
        );
        // Emissive Breeze eyes (`breeze_eyes.png`, mode 5)
        if entity_atlas
            .and_then(|a| a.resolve_any(&eye_keys))
            .is_some()
        {
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                Vec3::new(0.0, 1.48 + hover, 0.0),
                head_rot,
                Vec3::new(0.258, 0.258, 0.258),
                [1.0, 1.0, 1.0],
                [0.95, 0.98, 1.0],
                entity_atlas,
                &eye_keys,
                5,
                (32, 32),
                (0, 0, 8, 8, 8),
            );
        }
        // 3 stacked counter-rotating translucent wind vortex rings (`breeze_wind.png`, mode `7 | 0x80`)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.28, 0.0),
            spin_cw,
            Vec3::new(0.22, 0.16, 0.22),
            white_tint,
            wind_fb,
            entity_atlas,
            &wind_keys,
            7 | 0x80,
            (128, 32),
            (0, 16, 8, 8, 8),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.68, 0.0),
            spin_ccw,
            Vec3::new(0.36, 0.20, 0.36),
            white_tint,
            wind_fb,
            entity_atlas,
            &wind_keys,
            7 | 0x80,
            (128, 32),
            (0, 8, 12, 10, 12),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 1.06, 0.0),
            spin_top,
            Vec3::new(0.48, 0.18, 0.48),
            white_tint,
            wind_fb,
            entity_atlas,
            &wind_keys,
            7 | 0x80,
            (128, 32),
            (0, 0, 18, 8, 18),
        );
        return true;
    }

    // W28: Iron Golem (73, 128x128 UV rig + 3-stage crackiness overlay layers)
    if archetype == EntityArchetype::IronGolem {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let rig = EntityRig::preset(EntityRigKind::IronGolem);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing * 0.65,
            right_leg_pitch: -swing * 0.65,
            left_arm_pitch: -swing * 0.85,
            right_arm_pitch: swing * 0.85,
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: 0.0,
            baby: false,
            scale: 1.0,
        };
        let quads = rig.evaluate_quads(&pose);
        append_rig_quads(
            out,
            origin,
            rot_y,
            &quads,
            white_tint,
            entity_atlas,
            &["entity/iron_golem/iron_golem"],
            18,
        );
        // 3-stage crackiness overlay (`iron_golem_crackiness_low` / `_medium` / `_high`)
        // Exact Vanilla `IronGolem.Crackiness` thresholds from health ratio (max HP = 100.0).
        let crack_stage: u8 = if let Some(hp) = ent.health {
            let ratio = hp / 100.0;
            if ratio < 0.25 {
                3
            } else if ratio < 0.50 {
                2
            } else if ratio < 0.75 {
                1
            } else {
                0
            }
        } else if hurt > 0.05 {
            1
        } else {
            0
        };
        if crack_stage > 0 {
            let crack_key = match crack_stage {
                1 => "entity/iron_golem/iron_golem_crackiness_low",
                2 => "entity/iron_golem/iron_golem_crackiness_medium",
                _ => "entity/iron_golem/iron_golem_crackiness_high",
            };
            if entity_atlas
                .and_then(|a| a.resolve_any(&[crack_key]))
                .is_some()
            {
                let crack_quads = rig.inflated_outer_layer(0.12).evaluate_quads(&pose);
                append_rig_quads(
                    out,
                    origin,
                    rot_y,
                    &crack_quads,
                    white_tint,
                    entity_atlas,
                    &[crack_key],
                    18,
                );
            }
        }
        return true;
    }

    // W29: Shulker (`shulker.png` 64x64): base shell + rotating peeking top lid + inner head
    if archetype == EntityArchetype::Shulker {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let shell_fb = tint_hurt([0.58, 0.38, 0.58], hurt);
        let keys = ["entity/shulker/shulker", "entity/shulker/shulker_purple"];
        let peek = ((ent.walk_phase * 0.9).sin() * 0.5 + 0.5) * 0.34;
        let lid_rot = glam::Mat3::from_rotation_y(peek * 2.2);
        // Base shell (16x8x16)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.25, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.50, 0.25, 0.50),
            white_tint,
            shell_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (0, 28, 16, 8, 16),
        );
        // Rotating & lifting top lid (16x12x16)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.64 + peek, 0.0),
            lid_rot,
            Vec3::new(0.50, 0.36, 0.50),
            white_tint,
            shell_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (0, 0, 16, 12, 16),
        );
        // Inner peeking head (6x6x6)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.48 + peek * 0.45, 0.0),
            head_rot,
            Vec3::new(0.19, 0.19, 0.19),
            white_tint,
            tint_hurt([0.92, 0.88, 0.78], hurt),
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (0, 52, 6, 6, 6),
        );
        return true;
    }

    // W29: Phantom (`phantom.png` + `phantom_eyes.png` glowing emerald eyes + 2-segment articulated flapping wings)
    if archetype == EntityArchetype::Phantom {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let body_fb = tint_hurt([0.24, 0.30, 0.52], hurt);
        let keys = ["entity/phantom"];
        let eye_keys = ["entity/phantom_eyes"];
        let flap1 = (ent.walk_phase * 4.5).sin() * 0.42;
        let flap2 = (ent.walk_phase * 4.5 - 0.55).sin() * 0.52;
        let tail_pitch = (ent.walk_phase * 4.5).cos() * 0.18;
        // Body (5x3x9) + Head (7x3x5)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.40, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.16, 0.095, 0.28),
            white_tint,
            body_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (0, 8, 5, 3, 9),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.38, 0.42),
            head_rot,
            Vec3::new(0.22, 0.095, 0.16),
            white_tint,
            body_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (0, 0, 7, 3, 5),
        );
        // Glowing emerald eyes (`phantom_eyes.png`, fullbright mode 5)
        if entity_atlas
            .and_then(|a| a.resolve_any(&eye_keys))
            .is_some()
        {
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                Vec3::new(0.0, 0.38, 0.42),
                head_rot,
                Vec3::new(0.228, 0.103, 0.168),
                [1.0, 1.0, 1.0],
                [0.22, 0.98, 0.42],
                entity_atlas,
                &eye_keys,
                5,
                (64, 64),
                (0, 0, 7, 3, 5),
            );
        }
        // 2-segment articulated left & right manta wings (inner 6x2x9 + outer tip 13x1x9)
        let rw1 = glam::Mat3::from_rotation_z(flap1);
        let lw1 = glam::Mat3::from_rotation_z(-flap1);
        let rw2 = glam::Mat3::from_rotation_z(flap1 + flap2 * 0.55);
        let lw2 = glam::Mat3::from_rotation_z(-(flap1 + flap2 * 0.55));
        let r_inner = Vec3::new(-0.16, 0.42, 0.02) + rw1 * Vec3::new(-0.19, 0.0, 0.0);
        let l_inner = Vec3::new(0.16, 0.42, 0.02) + lw1 * Vec3::new(0.19, 0.0, 0.0);
        let r_tip_joint = Vec3::new(-0.16, 0.42, 0.02) + rw1 * Vec3::new(-0.38, 0.0, 0.0);
        let l_tip_joint = Vec3::new(0.16, 0.42, 0.02) + lw1 * Vec3::new(0.38, 0.0, 0.0);
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            r_inner,
            rw1,
            Vec3::new(0.19, 0.055, 0.28),
            white_tint,
            body_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (23, 12, 6, 2, 9),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            l_inner,
            lw1,
            Vec3::new(0.19, 0.055, 0.28),
            white_tint,
            body_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (23, 12, 6, 2, 9),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            r_tip_joint + rw2 * Vec3::new(-0.38, 0.0, 0.0),
            rw2,
            Vec3::new(0.38, 0.03, 0.26),
            white_tint,
            body_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (16, 24, 13, 1, 9),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            l_tip_joint + lw2 * Vec3::new(0.38, 0.0, 0.0),
            lw2,
            Vec3::new(0.38, 0.03, 0.26),
            white_tint,
            body_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (16, 24, 13, 1, 9),
        );
        // 2-segment undulating tail
        let t1_rot = glam::Mat3::from_rotation_x(tail_pitch);
        let t2_rot = glam::Mat3::from_rotation_x(tail_pitch * 1.6);
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.39, -0.44),
            t1_rot,
            Vec3::new(0.095, 0.06, 0.18),
            white_tint,
            body_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (3, 20, 3, 2, 6),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.38, -0.76),
            t2_rot,
            Vec3::new(0.04, 0.04, 0.18),
            white_tint,
            body_fb,
            entity_atlas,
            &keys,
            3,
            (64, 64),
            (4, 29, 1, 1, 6),
        );
        return true;
    }

    // W26: Ravager (114) — 128x128 armored bull beast with sweeping twin horns & animated biting jaw
    if archetype == EntityArchetype::Ravager {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let rig = EntityRig::preset(EntityRigKind::Ravager);
        let jaw_open = ((ent.walk_phase * 1.8).sin() * 0.5 + 0.5) * 0.42;
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing * 0.65,
            right_leg_pitch: -swing * 0.65,
            left_arm_pitch: -swing * 0.65,
            right_arm_pitch: swing * 0.65,
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: jaw_open,
            baby: false,
            scale: 1.0,
        };
        let quads = rig.evaluate_quads(&pose);
        append_rig_quads(
            out,
            origin,
            rot_y,
            &quads,
            white_tint,
            entity_atlas,
            &["entity/illager/ravager"],
            18,
        );
        return true;
    }

    // W28: Enderman (64x32 UV, 30px ultra-slender limbs, provoked jaw-drop + jitter, held block, emissive purple eyes)
    if archetype == EntityArchetype::Enderman {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let angry = ent.mob_bool_flag || hurt > 0.05;
        let carrying = ent.equipment[0] != 0;
        let jitter = if angry {
            Vec3::new(
                (ent.walk_phase * 53.0).sin() * 0.028,
                0.0,
                (ent.walk_phase * 47.0).cos() * 0.028,
            )
        } else {
            Vec3::ZERO
        };
        let arm_carry_pitch = if carrying { -0.52 } else { 0.0 };
        let rig = EntityRig::preset(EntityRigKind::Enderman);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing * 0.55,
            right_leg_pitch: -swing * 0.55,
            left_arm_pitch: if carrying {
                arm_carry_pitch
            } else {
                -swing * 0.45
            },
            right_arm_pitch: if carrying {
                arm_carry_pitch
            } else {
                swing * 0.45
            },
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: if angry { 1.0 } else { 0.0 },
            baby: false,
            scale: 1.0,
        };
        let quads = rig.evaluate_quads(&pose);
        append_rig_quads(
            out,
            origin + jitter,
            rot_y,
            &quads,
            white_tint,
            entity_atlas,
            &["entity/enderman/enderman"],
            17,
        );
        // Fullbright glowing purple eyes (`entity/enderman/enderman_eyes.png`)
        let eye_rig = rig.inflated_outer_layer(0.08);
        let eye_quads: Vec<_> = eye_rig
            .evaluate_quads(&pose)
            .into_iter()
            .filter(|q| matches!(q.bone, BoneId::Head | BoneId::Hat))
            .collect();
        if entity_atlas
            .and_then(|a| a.resolve_any(&["entity/enderman/enderman_eyes"]))
            .is_some()
        {
            append_rig_quads_mode(
                out,
                origin + jitter,
                rot_y,
                &eye_quads,
                [1.0, 1.0, 1.0],
                entity_atlas,
                &["entity/enderman/enderman_eyes"],
                5,
                17,
            );
        }
        // Carried block between both hands when carrying
        if carrying {
            let grass_col = tint_hurt([0.36, 0.58, 0.24], hurt);
            push_entity_box(
                out,
                origin + jitter,
                rot_y,
                Vec3::new(0.0, 1.38, 0.56),
                Vec3::new(0.24, 0.24, 0.24),
                0.12,
                grass_col,
            );
        }
        return true;
    }

    // W28: Blaze (64x32 UV fullbright flaming head + 3 tiers x 4 = 12 orbiting rising/falling blaze rods)
    if archetype == EntityArchetype::Blaze {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let rig = EntityRig::preset(EntityRigKind::Blaze);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: 0.0,
            right_leg_pitch: 0.0,
            left_arm_pitch: 0.0,
            right_arm_pitch: 0.0,
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: ent.walk_phase * 2.2,
            baby: false,
            scale: 1.0,
        };
        let quads = rig.evaluate_quads(&pose);
        append_rig_quads_mode(
            out,
            origin,
            rot_y,
            &quads,
            white_tint,
            entity_atlas,
            &["entity/blaze"],
            5, // Fullbright burning emissive
            15,
        );
        return true;
    }

    // W28: Ghast (64x32 UV 4x4x4-block floating cube + shooting face swap + 9 swaying tentacles)
    if archetype == EntityArchetype::Ghast {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let shooting = ent.mob_bool_flag;
        let hover = (ent.walk_phase * 0.9).sin() * 0.20;
        let rig = EntityRig::preset(EntityRigKind::Ghast);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: 0.0,
            right_leg_pitch: 0.0,
            left_arm_pitch: 0.0,
            right_arm_pitch: 0.0,
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: ent.walk_phase * 2.0,
            baby: false,
            scale: 4.0,
        };
        let quads = rig.evaluate_quads(&pose);
        let keys: &[&str] = if shooting {
            &["entity/ghast/ghast_shooting", "entity/ghast/ghast"]
        } else {
            &["entity/ghast/ghast"]
        };
        append_rig_quads(
            out,
            origin + Vec3::new(0.0, hover, 0.0),
            rot_y,
            &quads,
            white_tint,
            entity_atlas,
            keys,
            12,
        );
        return true;
    }

    // 1.8 Guardian / Elder Guardian
    if archetype == EntityArchetype::Guardian {
        // W29: Guardian / Elder Guardian (`guardian.png` / `guardian_elder.png`, 12 retractable spines + 3-seg waving tail + tracking eyeball)
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let teal_fb = tint_hurt([0.36, 0.62, 0.56], hurt);
        let is_elder = ent.entity_type == 41;
        let s = if is_elder { 2.35_f32 } else { 1.0_f32 };
        let keys: &[&str] = if is_elder {
            &["entity/guardian_elder", "entity/guardian"]
        } else {
            &["entity/guardian"]
        };
        let cy = 0.50 * s;
        // Main cuboid head/body (12x12x16)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, cy, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.38, 0.38, 0.44) * s,
            white_tint,
            teal_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (0, 0, 12, 12, 16),
        );
        // Tracking eyeball shifting with head_yaw / head_pitch inside front socket
        let eye_dx = (ent.head_yaw.clamp(-0.6, 0.6) * 0.10) * s;
        let eye_dy = (ent.head_pitch.clamp(-0.6, 0.6) * 0.10) * s;
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(eye_dx, cy + eye_dy, 0.445 * s),
            glam::Mat3::IDENTITY,
            Vec3::new(0.12, 0.12, 0.02) * s,
            white_tint,
            [0.96, 0.96, 0.98],
            entity_atlas,
            keys,
            3,
            (64, 64),
            (8, 0, 4, 4, 1),
        );
        // 12 retractable radial spines along all 12 cube edges
        let ext = (0.36 + (ent.walk_phase * 2.2).sin().abs() * 0.14) * s;
        let spine_dirs: [(Vec3, glam::Mat3); 12] = [
            (
                Vec3::new(0.0, 1.0, 1.0),
                glam::Mat3::from_rotation_x(std::f32::consts::FRAC_PI_4),
            ),
            (
                Vec3::new(0.0, 1.0, -1.0),
                glam::Mat3::from_rotation_x(-std::f32::consts::FRAC_PI_4),
            ),
            (
                Vec3::new(0.0, -1.0, 1.0),
                glam::Mat3::from_rotation_x(3.0 * std::f32::consts::FRAC_PI_4),
            ),
            (
                Vec3::new(0.0, -1.0, -1.0),
                glam::Mat3::from_rotation_x(-3.0 * std::f32::consts::FRAC_PI_4),
            ),
            (
                Vec3::new(1.0, 1.0, 0.0),
                glam::Mat3::from_rotation_z(-std::f32::consts::FRAC_PI_4),
            ),
            (
                Vec3::new(-1.0, 1.0, 0.0),
                glam::Mat3::from_rotation_z(std::f32::consts::FRAC_PI_4),
            ),
            (
                Vec3::new(1.0, -1.0, 0.0),
                glam::Mat3::from_rotation_z(-3.0 * std::f32::consts::FRAC_PI_4),
            ),
            (
                Vec3::new(-1.0, -1.0, 0.0),
                glam::Mat3::from_rotation_z(3.0 * std::f32::consts::FRAC_PI_4),
            ),
            (
                Vec3::new(1.0, 0.0, 1.0),
                glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_4)
                    * glam::Mat3::from_rotation_z(-std::f32::consts::FRAC_PI_2),
            ),
            (
                Vec3::new(-1.0, 0.0, 1.0),
                glam::Mat3::from_rotation_y(-std::f32::consts::FRAC_PI_4)
                    * glam::Mat3::from_rotation_z(std::f32::consts::FRAC_PI_2),
            ),
            (
                Vec3::new(1.0, 0.0, -1.0),
                glam::Mat3::from_rotation_y(-std::f32::consts::FRAC_PI_4)
                    * glam::Mat3::from_rotation_z(-std::f32::consts::FRAC_PI_2),
            ),
            (
                Vec3::new(-1.0, 0.0, -1.0),
                glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_4)
                    * glam::Mat3::from_rotation_z(std::f32::consts::FRAC_PI_2),
            ),
        ];
        for (dir, srot) in spine_dirs {
            let p = Vec3::new(0.0, cy, 0.0) + dir.normalize() * ext;
            push_uv_atlas_box(
                out,
                origin,
                rot_y,
                p,
                srot,
                Vec3::new(0.045, 0.19, 0.045) * s,
                white_tint,
                tint_hurt([0.84, 0.50, 0.24], hurt),
                entity_atlas,
                keys,
                3,
                (64, 64),
                (0, 0, 2, 9, 2),
            );
        }
        // 3-segment waving tail + caudal fin
        let tw1 = (ent.walk_phase * 4.2).sin() * 0.26;
        let tw2 = (ent.walk_phase * 4.2 - 0.5).sin() * 0.34;
        let tw3 = (ent.walk_phase * 4.2 - 1.0).sin() * 0.42;
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(tw1 * 0.14 * s, cy, -0.58 * s),
            glam::Mat3::from_rotation_y(tw1),
            Vec3::new(0.12, 0.12, 0.22) * s,
            white_tint,
            teal_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (40, 0, 4, 4, 8),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(tw2 * 0.26 * s, cy, -0.90 * s),
            glam::Mat3::from_rotation_y(tw2),
            Vec3::new(0.09, 0.09, 0.19) * s,
            white_tint,
            teal_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (0, 54, 3, 3, 7),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(tw3 * 0.38 * s, cy, -1.20 * s),
            glam::Mat3::from_rotation_y(tw3),
            Vec3::new(0.04, 0.24, 0.24) * s,
            white_tint,
            teal_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (41, 32, 1, 9, 9),
        );
        return true;
    }

    // W28: Slime (opaque inner core + eyes/mouth + translucent outer gel), Magma Cube (8-slice jump spring + emissive magma core) & Sulfur Cube
    if matches!(
        archetype,
        EntityArchetype::SulfurCube | EntityArchetype::Slime
    ) {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let is_magma = ent.entity_type == 83;
        let is_sulfur = archetype == EntityArchetype::SulfurCube;
        let bounce = (ent.walk_phase * 2.4).sin().abs();
        let size_scale = 1.6_f32;
        if is_magma {
            let spring = (bounce * amp).max(if ent.vel_y.abs() > 0.05 { 0.65 } else { 0.0 });
            let rig = EntityRig::preset(EntityRigKind::MagmaCube);
            let pose = RigPose {
                head_yaw_rad: 0.0,
                head_pitch_rad: 0.0,
                left_leg_pitch: 0.0,
                right_leg_pitch: 0.0,
                left_arm_pitch: 0.0,
                right_arm_pitch: 0.0,
                crouch_blend: 0.0,
                swing_progress: ent.swing_progress,
                body_yaw_rad: 0.0,
                ear_flap_rad: spring,
                baby: false,
                scale: size_scale,
            };
            let quads = rig.evaluate_quads(&pose);
            let core_quads: Vec<_> = quads
                .iter()
                .copied()
                .filter(|q| q.bone == BoneId::Head)
                .collect();
            let slice_quads: Vec<_> = quads
                .iter()
                .copied()
                .filter(|q| q.bone != BoneId::Head)
                .collect();
            // Incandescent glowing inner magma core (fullbright mode 5) + 8 separating horizontal slices
            append_rig_quads_mode(
                out,
                origin,
                rot_y,
                &core_quads,
                white_tint,
                entity_atlas,
                &["entity/slime/magmacube"],
                5,
                15,
            );
            append_rig_quads(
                out,
                origin,
                rot_y,
                &slice_quads,
                white_tint,
                entity_atlas,
                &["entity/slime/magmacube"],
                15,
            );
        } else {
            let squash = 1.0 + bounce * 0.16 * amp;
            let rig = EntityRig::preset(EntityRigKind::Slime);
            let pose = RigPose {
                scale: size_scale,
                ..RigPose::default()
            };
            let mut quads = rig.evaluate_quads(&pose);
            scale_rig_quads_aniso(&mut quads, squash, 1.0 / squash, squash);
            let tint = if is_sulfur {
                tint_hurt([1.0, 0.92, 0.35], hurt)
            } else {
                white_tint
            };
            let inner_quads: Vec<_> = quads.iter().copied().filter(|q| !q.is_overlay).collect();
            let outer_quads: Vec<_> = quads.iter().copied().filter(|q| q.is_overlay).collect();
            // Render opaque inner core/eyes/mouth first, then translucent gel outer cube (`3 | 0x80`)
            append_rig_quads(
                out,
                origin,
                rot_y,
                &inner_quads,
                tint,
                entity_atlas,
                &["entity/slime/slime"],
                15,
            );
            append_rig_quads_mode(
                out,
                origin,
                rot_y,
                &outer_quads,
                tint,
                entity_atlas,
                &["entity/slime/slime"],
                3 | 0x80,
                15,
            );
        }
        return true;
    }

    // W28: Spider / Cave Spider (64x32 UV head/thorax/abdomen + 8 splayed 45° legs + fullbright red spider_eyes)
    if archetype == EntityArchetype::Spider {
        let is_cave = ent.entity_type == 22;
        let rig = EntityRig::preset(EntityRigKind::Spider);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing,
            right_leg_pitch: -swing,
            left_arm_pitch: 0.0,
            right_arm_pitch: 0.0,
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: 0.0,
            baby: false,
            scale: if is_cave { 0.70 } else { 1.0 },
        };
        let quads = rig.evaluate_quads(&pose);
        let keys: &[&str] = if is_cave {
            &["entity/spider/cave_spider", "entity/spider/spider"]
        } else {
            &["entity/spider/spider"]
        };
        append_rig_quads(
            out,
            origin,
            rot_y,
            &quads,
            white_tint,
            entity_atlas,
            keys,
            17,
        );
        // Fullbright glowing crimson eyes (`entity/spider_eyes.png`) shining in pitch-dark caves
        let eye_keys = ["entity/spider_eyes", "entity/spider/spider_eyes"];
        if entity_atlas
            .and_then(|a| a.resolve_any(&eye_keys))
            .is_some()
        {
            let eye_rig = rig.inflated_outer_layer(0.08);
            let eye_quads: Vec<_> = eye_rig
                .evaluate_quads(&pose)
                .into_iter()
                .filter(|q| q.bone == BoneId::Head)
                .collect();
            append_rig_quads_mode(
                out,
                origin,
                rot_y,
                &eye_quads,
                [1.0, 1.0, 1.0],
                entity_atlas,
                &eye_keys,
                5,
                17,
            );
        }
        return true;
    }

    // W28: Creeper (exact 64x32 UV + elastic fuse swell + rapid white flash + Charged Creeper scrolling electric aura)
    if archetype == EntityArchetype::Creeper {
        let s = ent.swell.clamp(0.0, 1.0);
        let swell_pulse = 1.0 + (s * 100.0).sin() * s * 0.01;
        let s2 = s * s;
        let swell_xz = (1.0 + s2 * 0.4) * swell_pulse;
        let swell_y = (1.0 + s2 * 0.1) / swell_pulse;
        let flash = if s > 0.05 && ((s * 18.0) as i32 % 2 == 0) {
            1.0_f32
        } else {
            0.0_f32
        };
        let c_tint = if flash > 0.5 {
            [1.9, 1.9, 1.9]
        } else {
            white_tint
        };
        let rig = EntityRig::preset(EntityRigKind::Creeper);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing,
            right_leg_pitch: -swing,
            left_arm_pitch: -swing,
            right_arm_pitch: swing,
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: 0.0,
            baby: false,
            scale: 1.0,
        };
        let mut quads = rig.evaluate_quads(&pose);
        if s > 0.001 {
            scale_rig_quads_aniso(&mut quads, swell_xz, swell_y, swell_xz);
        }
        let mode = if flash > 0.5 { 3 | 0x20 } else { 3 };
        append_rig_quads_mode(
            out,
            origin,
            rot_y,
            &quads,
            c_tint,
            entity_atlas,
            &["entity/creeper/creeper"],
            mode,
            15,
        );
        // Charged Creeper (`DATA_IS_POWERED` index 17 bool) outer rolling electric arc shell (`creeper_armor.png`)
        if ent.mob_bool_flag {
            let armor_keys = ["entity/creeper/creeper_armor"];
            let mut armor_quads = rig.inflated_outer_layer(2.0).evaluate_quads(&pose);
            if s > 0.001 {
                scale_rig_quads_aniso(&mut armor_quads, swell_xz, swell_y, swell_xz);
            }
            append_rig_quads_mode(
                out,
                origin,
                rot_y,
                &armor_quads,
                [1.0, 1.0, 1.0],
                entity_atlas,
                &armor_keys,
                7,
                15,
            );
        }
        return true;
    }

    false
}
