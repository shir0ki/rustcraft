//! Quadruped & passive/animal entity 3D mesh builders (Cow, Pig, Sheep, Chicken, Horse, Wolf, Ocelot, Rabbit, Fox, Panda, Bee, Dolphin, Happy Ghast).

use glam::Vec3;
use rc_mesh::entity_rig::{BoneId, EntityRig, EntityRigKind, RigPose};

use crate::types::EntityRenderInfo;
use crate::types::EntityVertex;

use super::{
    EntityArchetype, EntityAtlasLookup, MobBuildCtx, append_rig_quads, push_entity_box,
    push_uv_atlas_box, tint_hurt,
};

pub(super) fn append_quadruped(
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
        archetype,
        ..
    } = *ctx;
    // W28: Happy Ghast (1.21.6+): real UV 16x16x16 body + 9 swaying tentacles + riding harness overlay
    if archetype == EntityArchetype::HappyGhast {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let hover = (ent.walk_phase * 0.8).sin() * 0.16;
        let ghast_origin = origin + Vec3::new(0.0, hover, 0.0);
        let scale = if ent.is_baby { 1.15 } else { 3.6 };
        let rig = EntityRig::preset(EntityRigKind::Ghast);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: 0.0,
            right_leg_pitch: 0.0,
            left_arm_pitch: 0.0,
            right_arm_pitch: 0.0,
            crouch_blend: 0.0,
            swing_progress: 0.0,
            body_yaw_rad: 0.0,
            ear_flap_rad: ent.walk_phase * 1.4,
            baby: false,
            scale,
        };
        let quads = rig.evaluate_quads(&pose);
        let keys: &[&str] = if ent.is_baby {
            &[
                "entity/ghast/happy_ghast_baby",
                "entity/ghast/happy_ghast",
                "entity/ghast/ghast",
            ]
        } else {
            &["entity/ghast/happy_ghast", "entity/ghast/ghast"]
        };
        append_rig_quads(
            out,
            ghast_origin,
            rot_y,
            &quads,
            white_tint,
            entity_atlas,
            keys,
            12,
        );
        // Harness / pilot goggles overlay layer when harnessed (`mob_bool_flag` or chest armor slot)
        if !ent.is_baby && (ent.mob_bool_flag || ent.equipment[3] != 0) {
            let harness_keys = [
                "entity/equipment/happy_ghast_body/blue_harness",
                "entity/equipment/happy_ghast_body/red_harness",
                "entity/ghast/happy_ghast_harness",
            ];
            let harness_rig = rig.inflated_outer_layer(0.35);
            let h_quads: Vec<_> = harness_rig
                .evaluate_quads(&pose)
                .into_iter()
                .filter(|q| q.bone == BoneId::Body)
                .collect();
            if entity_atlas
                .and_then(|a| a.resolve_any(&harness_keys))
                .is_some()
            {
                append_rig_quads(
                    out,
                    ghast_origin,
                    rot_y,
                    &h_quads,
                    white_tint,
                    entity_atlas,
                    &harness_keys,
                    12,
                );
            } else {
                let harness = tint_hurt([0.52, 0.30, 0.16], hurt);
                let cy = scale * 1.0;
                push_entity_box(
                    out,
                    ghast_origin,
                    rot_y,
                    Vec3::new(0.0, cy + 0.38 * scale, 0.0),
                    Vec3::new(0.52 * scale, 0.14 * scale, 0.52 * scale),
                    0.0,
                    harness,
                );
            }
        }
        return true;
    }

    // W29: Bee (`bee.png` / `bee_angry.png` / `bee_nectar.png`, translucent high-frequency buzzing wings)
    if archetype == EntityArchetype::Bee {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let yellow_fb = tint_hurt([0.96, 0.78, 0.16], hurt);
        let angry = ent.variant_id > 0;
        let nectar = (ent.mob_data_byte & 0x08) != 0;
        let keys: &[&str] = if angry && nectar {
            &[
                "entity/bee/bee_angry_nectar",
                "entity/bee/bee_angry",
                "entity/bee/bee",
            ]
        } else if angry {
            &["entity/bee/bee_angry", "entity/bee/bee"]
        } else if nectar {
            &["entity/bee/bee_nectar", "entity/bee/bee"]
        } else {
            &["entity/bee/bee"]
        };
        let buzz = (ent.walk_phase * 22.0).sin() * 0.62;
        let hover = (ent.walk_phase * 3.0).sin() * 0.05;
        let s = if ent.is_baby { 0.55 } else { 1.0 };
        // Plump body (7x7x10)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.42 * s + hover, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.22, 0.22, 0.31) * s,
            white_tint,
            yellow_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (0, 0, 7, 7, 10),
        );
        // Dual antennae (1x2x3)
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(-0.08 * s, 0.52 * s + hover, 0.36 * s),
            glam::Mat3::IDENTITY,
            Vec3::new(0.025, 0.05, 0.08) * s,
            white_tint,
            yellow_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (2, 0, 1, 2, 3),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.08 * s, 0.52 * s + hover, 0.36 * s),
            glam::Mat3::IDENTITY,
            Vec3::new(0.025, 0.05, 0.08) * s,
            white_tint,
            yellow_fb,
            entity_atlas,
            keys,
            3,
            (64, 64),
            (2, 3, 1, 2, 3),
        );
        // Translucent high-frequency buzzing wings (`mode 3 | 0x80`)
        let lw_rot = glam::Mat3::from_rotation_z(-0.20 + buzz);
        let rw_rot = glam::Mat3::from_rotation_z(0.20 - buzz);
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(-0.24 * s, 0.65 * s + hover, 0.02 * s),
            rw_rot,
            Vec3::new(0.26, 0.012, 0.18) * s,
            white_tint,
            [0.92, 0.96, 1.0],
            entity_atlas,
            keys,
            3 | 0x80,
            (64, 64),
            (0, 18, 9, 0, 6),
        );
        push_uv_atlas_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.24 * s, 0.65 * s + hover, 0.02 * s),
            lw_rot,
            Vec3::new(0.26, 0.012, 0.18) * s,
            white_tint,
            [0.92, 0.96, 1.0],
            entity_atlas,
            keys,
            3 | 0x80,
            (64, 64),
            (9, 24, 9, 0, 6),
        );
        return true;
    }

    // 1.13 Dolphin: sleek blue-gray swimmer with snout, dorsal fin, side flippers & tail fluke
    if archetype == EntityArchetype::Dolphin {
        let top_c = tint_hurt([0.52, 0.64, 0.74], hurt);
        let belly = tint_hurt([0.82, 0.88, 0.92], hurt);
        let tail_wag = (ent.walk_phase * 3.0).sin() * 0.35;
        push_entity_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.36, 0.0),
            Vec3::new(0.24, 0.20, 0.52),
            0.0,
            top_c,
        );
        push_entity_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.24, 0.0),
            Vec3::new(0.20, 0.08, 0.46),
            0.0,
            belly,
        );
        push_entity_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.34, 0.66),
            Vec3::new(0.11, 0.09, 0.20),
            0.0,
            top_c,
        );
        push_entity_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.60, -0.05),
            Vec3::new(0.03, 0.14, 0.12),
            -0.3,
            top_c,
        );
        push_entity_box(
            out,
            origin,
            rot_y,
            Vec3::new(-0.34, 0.30, 0.10),
            Vec3::new(0.18, 0.03, 0.11),
            0.0,
            top_c,
        );
        push_entity_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.34, 0.30, 0.10),
            Vec3::new(0.18, 0.03, 0.11),
            0.0,
            top_c,
        );
        push_entity_box(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.36, -0.74),
            Vec3::new(0.32, 0.04, 0.18),
            tail_wag,
            top_c,
        );
        return true;
    }

    // W27: Horse / Donkey / Mule / Camel (64x64 Mojang UV rig, slender neck & 4-leg stride)
    if archetype == EntityArchetype::Horse {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        const HORSE_COATS: &[&str] = &[
            "entity/horse/horse_chestnut",
            "entity/horse/horse_brown",
            "entity/horse/horse_white",
            "entity/horse/horse_creamy",
            "entity/horse/horse_black",
            "entity/horse/horse_gray",
            "entity/horse/horse_darkbrown",
        ];
        let tex_key = match ent.entity_type {
            37 => "entity/horse/donkey",
            90 => "entity/horse/mule",
            19 => "entity/camel/camel",
            _ => HORSE_COATS[(ent.skin_seed as usize) % HORSE_COATS.len()],
        };
        let scale = match ent.entity_type {
            37 => 0.87,
            90 => 0.92,
            19 => 1.15,
            _ => 1.0,
        };
        let rig = EntityRig::preset(EntityRigKind::Horse);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing,
            right_leg_pitch: -swing,
            left_arm_pitch: -swing,
            right_arm_pitch: swing,
            crouch_blend: 0.0,
            swing_progress: 0.0,
            body_yaw_rad: 0.0,
            ear_flap_rad: 0.0,
            baby: ent.is_baby,
            scale,
        };
        let quads = rig.evaluate_quads(&pose);
        append_rig_quads(
            out,
            origin,
            rot_y,
            &quads,
            white_tint,
            entity_atlas,
            &[tex_key, "entity/horse/horse_chestnut"],
            11,
        );
        return true;
    }

    // W27: Wolf (upright ears, health-driven tail angle & tamed collar layer) & Cat/Ocelot variants
    if matches!(archetype, EntityArchetype::Wolf | EntityArchetype::Ocelot) {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        if archetype == EntityArchetype::Wolf {
            let tamed = (ent.mob_data_byte & 0x04) != 0;
            let angry = ent.variant_id > 0;
            // Tail pitch reflects health/hurt state (high ~1.25 rad when healthy, drooping ~0.45 rad when hurt)
            let tail_angle = if hurt > 0.05 {
                0.45
            } else if tamed {
                1.30
            } else {
                0.85
            };
            let rig = EntityRig::preset(EntityRigKind::Wolf);
            let pose = RigPose {
                head_yaw_rad: ent.head_yaw,
                head_pitch_rad: -ent.head_pitch,
                left_leg_pitch: swing,
                right_leg_pitch: -swing,
                left_arm_pitch: -swing,
                right_arm_pitch: swing,
                crouch_blend: 0.0,
                swing_progress: 0.0,
                body_yaw_rad: 0.0,
                ear_flap_rad: tail_angle,
                baby: ent.is_baby,
                scale: 1.0,
            };
            let tex_keys: [&str; 2] = if angry {
                ["entity/wolf/wolf_angry", "entity/wolf/wolf"]
            } else if tamed {
                ["entity/wolf/wolf_tame", "entity/wolf/wolf"]
            } else {
                ["entity/wolf/wolf", "entity/wolf/wolf_tame"]
            };
            let quads = rig.evaluate_quads(&pose);
            append_rig_quads(
                out,
                origin,
                rot_y,
                &quads,
                white_tint,
                entity_atlas,
                &tex_keys,
                12,
            );
            if tamed {
                let collar_rig = rig.inflated_outer_layer(0.15);
                let collar_quads = collar_rig.evaluate_quads(&pose);
                let collar_tint = tint_hurt([0.86, 0.20, 0.16], hurt);
                append_rig_quads(
                    out,
                    origin,
                    rot_y,
                    &collar_quads,
                    collar_tint,
                    entity_atlas,
                    &["entity/wolf/wolf_collar"],
                    12,
                );
            }
        } else {
            const CAT_VARIANTS: &[&str] = &[
                "entity/cat/tabby",
                "entity/cat/tuxedo",
                "entity/cat/red",
                "entity/cat/siamese",
                "entity/cat/british_shorthair",
                "entity/cat/calico",
                "entity/cat/persian",
                "entity/cat/ragdoll",
                "entity/cat/white",
                "entity/cat/jellie",
                "entity/cat/all_black",
            ];
            let tex_key = if ent.entity_type == 94 {
                "entity/cat/ocelot"
            } else {
                CAT_VARIANTS[(ent.skin_seed as usize) % CAT_VARIANTS.len()]
            };
            let rig = EntityRig::preset(EntityRigKind::Cat);
            let pose = RigPose {
                head_yaw_rad: ent.head_yaw,
                head_pitch_rad: -ent.head_pitch,
                left_leg_pitch: swing,
                right_leg_pitch: -swing,
                left_arm_pitch: -swing,
                right_arm_pitch: swing,
                crouch_blend: 0.0,
                swing_progress: 0.0,
                body_yaw_rad: 0.0,
                ear_flap_rad: 0.0,
                baby: ent.is_baby,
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
                &[tex_key, "entity/cat/ocelot"],
                12,
            );
        }
        return true;
    }

    // W27: Rabbit (angled leaping hind legs + long ears + 64x32 variants)
    if archetype == EntityArchetype::Rabbit {
        const RABBIT_SKINS: &[&str] = &[
            "entity/rabbit/brown",
            "entity/rabbit/white",
            "entity/rabbit/black",
            "entity/rabbit/gold",
            "entity/rabbit/salt",
            "entity/rabbit/white_splotched",
        ];
        let tex_key = RABBIT_SKINS[(ent.skin_seed as usize) % RABBIT_SKINS.len()];
        let hop = (ent.walk_phase * 2.2).sin().abs() * 0.75 * amp;
        let rig = EntityRig::preset(EntityRigKind::Rabbit);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: hop,
            right_leg_pitch: hop,
            left_arm_pitch: -hop * 0.65,
            right_arm_pitch: -hop * 0.65,
            crouch_blend: 0.0,
            swing_progress: 0.0,
            body_yaw_rad: 0.0,
            ear_flap_rad: 0.0,
            baby: ent.is_baby,
            scale: 1.0,
        };
        let quads = rig.evaluate_quads(&pose);
        append_rig_quads(
            out,
            origin,
            rot_y,
            &quads,
            tint_hurt([1.0, 1.0, 1.0], hurt),
            entity_atlas,
            &[tex_key, "entity/rabbit/brown"],
            12,
        );
        return true;
    }

    // W27: Fox (48x32 bushy tail + snow variant) & Panda (64x64)
    if matches!(archetype, EntityArchetype::Fox | EntityArchetype::Panda) {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing,
            right_leg_pitch: -swing,
            left_arm_pitch: -swing,
            right_arm_pitch: swing,
            crouch_blend: 0.0,
            swing_progress: 0.0,
            body_yaw_rad: 0.0,
            ear_flap_rad: 0.0,
            baby: ent.is_baby,
            scale: 1.0,
        };
        if archetype == EntityArchetype::Fox {
            let snow = ent.variant_id == 1;
            let keys: [&str; 2] = if snow {
                ["entity/fox/snow_fox", "entity/fox/fox"]
            } else {
                ["entity/fox/fox", "entity/fox/snow_fox"]
            };
            let rig = EntityRig::preset(EntityRigKind::Fox);
            let quads = rig.evaluate_quads(&pose);
            append_rig_quads(
                out,
                origin,
                rot_y,
                &quads,
                white_tint,
                entity_atlas,
                &keys,
                10,
            );
        } else {
            const PANDA_SKINS: &[&str] = &[
                "entity/panda/panda",
                "entity/panda/lazy_panda",
                "entity/panda/playful_panda",
                "entity/panda/brown_panda",
            ];
            let key = PANDA_SKINS[(ent.skin_seed as usize) % PANDA_SKINS.len()];
            let rig = EntityRig::preset(EntityRigKind::Panda);
            let quads = rig.evaluate_quads(&pose);
            append_rig_quads(
                out,
                origin,
                rot_y,
                &quads,
                white_tint,
                entity_atlas,
                &[key, "entity/panda/panda"],
                12,
            );
        }
        return true;
    }

    // W27: Chicken (64x32 UV rig: flat beak, red wattle, rapid wing flap while falling)
    if archetype == EntityArchetype::Chicken {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let falling = ent.vel_y < -0.5;
        let wing_flap = if falling {
            0.65 + (ent.walk_phase * 14.0).sin().abs() * 0.72
        } else {
            (ent.walk_phase * 2.2).sin().abs() * 0.25 * amp
        };
        let rig = EntityRig::preset(EntityRigKind::Chicken);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing,
            right_leg_pitch: -swing,
            left_arm_pitch: 0.0,
            right_arm_pitch: 0.0,
            crouch_blend: 0.0,
            swing_progress: 0.0,
            body_yaw_rad: 0.0,
            ear_flap_rad: wing_flap,
            baby: ent.is_baby,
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
            &["entity/chicken/temperate_chicken", "entity/chicken"],
            12,
        );
        return true;
    }

    let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);

    // W27: Cow/Mooshroom, Pig (+3D snout & saddle layer), and 16-color dual-layer Sheep (exact +90° 64x32 UV rigs)
    if matches!(
        archetype,
        EntityArchetype::Pig | EntityArchetype::Cow | EntityArchetype::Sheep
    ) {
        const SHEEP_WOOL_RGB: [[f32; 3]; 16] = [
            [0.98, 0.98, 0.98], // 0 White
            [0.98, 0.50, 0.11], // 1 Orange
            [0.78, 0.31, 0.74], // 2 Magenta
            [0.23, 0.70, 0.85], // 3 Light Blue
            [0.99, 0.85, 0.24], // 4 Yellow
            [0.50, 0.78, 0.12], // 5 Lime
            [0.95, 0.55, 0.67], // 6 Pink
            [0.28, 0.31, 0.32], // 7 Gray
            [0.62, 0.62, 0.59], // 8 Light Gray
            [0.09, 0.61, 0.61], // 9 Cyan
            [0.54, 0.20, 0.72], // 10 Purple
            [0.24, 0.27, 0.67], // 11 Blue
            [0.51, 0.33, 0.20], // 12 Brown
            [0.37, 0.49, 0.09], // 13 Green
            [0.69, 0.18, 0.15], // 14 Red
            [0.11, 0.11, 0.13], // 15 Black
        ];
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing,
            right_leg_pitch: -swing,
            left_arm_pitch: -swing,
            right_arm_pitch: swing,
            crouch_blend: 0.0,
            swing_progress: 0.0,
            body_yaw_rad: 0.0,
            ear_flap_rad: 0.0,
            baby: ent.is_baby,
            scale: 1.0,
        };
        match archetype {
            EntityArchetype::Cow => {
                let is_mooshroom = ent.entity_type == 89;
                let rig = EntityRig::preset(EntityRigKind::QuadrupedCow);
                let quads = rig.evaluate_quads(&pose);
                let keys: [&str; 2] = if is_mooshroom {
                    ["entity/cow/red_mooshroom", "entity/cow/cow"]
                } else {
                    ["entity/cow/temperate_cow", "entity/cow/cow"]
                };
                append_rig_quads(
                    out,
                    origin,
                    rot_y,
                    &quads,
                    white_tint,
                    entity_atlas,
                    &keys,
                    11,
                );
                if is_mooshroom {
                    // Crossed 3D red mushrooms sprouting from Mooshroom's back
                    let stem = tint_hurt([0.88, 0.84, 0.76], hurt);
                    let cap = tint_hurt([0.78, 0.14, 0.12], hurt);
                    for &(mx, mz) in &[(-0.14_f32, -0.20_f32), (0.16, 0.14)] {
                        push_entity_box(
                            out,
                            origin,
                            rot_y,
                            Vec3::new(mx, 1.38, mz),
                            Vec3::new(0.03, 0.10, 0.03),
                            0.0,
                            stem,
                        );
                        push_entity_box(
                            out,
                            origin,
                            rot_y,
                            Vec3::new(mx, 1.50, mz),
                            Vec3::new(0.11, 0.04, 0.11),
                            0.0,
                            cap,
                        );
                    }
                }
            }
            EntityArchetype::Pig => {
                let rig = EntityRig::preset(EntityRigKind::QuadrupedPig);
                let quads = rig.evaluate_quads(&pose);
                append_rig_quads(
                    out,
                    origin,
                    rot_y,
                    &quads,
                    white_tint,
                    entity_atlas,
                    &["entity/pig/temperate_pig", "entity/pig/pig"],
                    10,
                );
                let saddled = ent.mob_bool_flag || ent.equipment[3] != 0;
                if saddled {
                    let saddle_rig = rig.inflated_outer_layer(0.5);
                    let saddle_quads = saddle_rig.evaluate_quads(&pose);
                    append_rig_quads(
                        out,
                        origin,
                        rot_y,
                        &saddle_quads,
                        white_tint,
                        entity_atlas,
                        &[
                            "entity/pig/pig_saddle",
                            "entity/equipment/pig_saddle/saddle",
                        ],
                        10,
                    );
                }
            }
            _ => {
                // Sheep: bare inner layer (`entity/sheep/sheep`) + 16-color dyed inflated wool (`entity/sheep/sheep_fur`)
                // Vanilla Sheep metadata index 17 byte: bit 0x10 = sheared, bits 0x0F = wool dye index (0..=15).
                let sheared = (ent.mob_data_byte & 0x10) != 0;
                let dye_idx = (ent.mob_data_byte & 0x0F) as usize;
                let wool_rgb = tint_hurt(SHEEP_WOOL_RGB[dye_idx], hurt);
                let rig = EntityRig::preset(EntityRigKind::QuadrupedSheep);
                let base_quads = rig.evaluate_quads(&pose);
                append_rig_quads(
                    out,
                    origin,
                    rot_y,
                    &base_quads,
                    white_tint,
                    entity_atlas,
                    &["entity/sheep/sheep"],
                    12,
                );
                if !sheared {
                    let fur_rig = rig.inflated_outer_layer(0.6);
                    let fur_quads = fur_rig.evaluate_quads(&pose);
                    append_rig_quads(
                        out,
                        origin,
                        rot_y,
                        &fur_quads,
                        wool_rgb,
                        entity_atlas,
                        &["entity/sheep/sheep_fur", "entity/sheep/sheep_wool"],
                        12,
                    );
                }
            }
        }
        return true;
    }

    false
}
