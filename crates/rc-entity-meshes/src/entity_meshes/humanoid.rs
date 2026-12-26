//! Humanoid entity 3D mesh builders (Player, Zombie, Skeleton, Villager, Witch, Pillager, Armor Stand, Armor & Cape, Third-Person Held Items).

use glam::Vec3;
use rc_mesh::entity_rig::{EntityRig, EntityRigKind, RigPose};

use rc_assets::EntityAtlasRect;
use crate::types::EntityVertex;
use crate::{EntityRenderInfo, HeldItemRenderInfo};

use super::first_person::push_vanilla_shield_3d;
use super::{
    EntityArchetype, EntityAtlasLookup, MobBuildCtx, append_rig_quads, atlas_box_face_uvs,
    push_entity_box, push_entity_box_ex, push_entity_box_rot, push_entity_box_uv64,
    push_entity_sprite_slice, resolve_default_player_skin, tint_hurt,
};

pub(super) fn append_humanoid(
    out: &mut Vec<EntityVertex>,
    ent: &EntityRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    ctx: &MobBuildCtx,
) {
    let MobBuildCtx {
        origin,
        amp,
        swing,
        hurt,
        is_sneaking,
        is_gliding,
        is_swimming_pose,
        rot_y,
        head_rot,
        archetype,
    } = *ctx;
    let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
    // W26: Villager (145, base + biome type + profession layers), Wandering Trader (147), & Witch (150, 64x128 hat + wart)
    if matches!(
        archetype,
        EntityArchetype::Villager | EntityArchetype::Witch
    ) {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        let pose = RigPose {
            head_yaw_rad: ent.head_yaw,
            head_pitch_rad: -ent.head_pitch,
            left_leg_pitch: swing * 0.75,
            right_leg_pitch: -swing * 0.75,
            left_arm_pitch: 0.0,
            right_arm_pitch: 0.0,
            crouch_blend: 0.0,
            swing_progress: ent.swing_progress,
            body_yaw_rad: 0.0,
            ear_flap_rad: 0.0,
            baby: ent.is_baby,
            scale: 1.0,
        };
        if archetype == EntityArchetype::Witch {
            let rig = EntityRig::preset(EntityRigKind::Witch);
            let quads = rig.evaluate_quads(&pose);
            append_rig_quads(
                out,
                origin,
                rot_y,
                &quads,
                white_tint,
                entity_atlas,
                &["entity/witch"],
                18,
            );
            return;
        }
        let rig = EntityRig::preset(EntityRigKind::Villager);
        let base_quads = rig.evaluate_quads(&pose);
        if ent.entity_type == 147 {
            // Wandering Trader
            append_rig_quads(
                out,
                origin,
                rot_y,
                &base_quads,
                white_tint,
                entity_atlas,
                &["entity/wandering_trader", "entity/villager/villager"],
                18,
            );
            return;
        }
        // 1. Villager base skin layer
        append_rig_quads(
            out,
            origin,
            rot_y,
            &base_quads,
            white_tint,
            entity_atlas,
            &["entity/villager/villager"],
            18,
        );
        // 2. Biome clothing layer (`entity/villager/type/*.png`)
        const VILLAGER_BIOMES: &[&str] = &[
            "entity/villager/type/plains",
            "entity/villager/type/desert",
            "entity/villager/type/jungle",
            "entity/villager/type/savanna",
            "entity/villager/type/snow",
            "entity/villager/type/swamp",
            "entity/villager/type/taiga",
        ];
        let biome_key = VILLAGER_BIOMES[(ent.skin_seed as usize) % VILLAGER_BIOMES.len()];
        if entity_atlas
            .and_then(|a| a.resolve_any(&[biome_key]))
            .is_some()
        {
            let biome_rig = rig.inflated_outer_layer(0.18);
            let biome_quads = biome_rig.evaluate_quads(&pose);
            append_rig_quads(
                out,
                origin,
                rot_y,
                &biome_quads,
                white_tint,
                entity_atlas,
                &[biome_key],
                18,
            );
        }
        // 3. Profession clothing layer (`entity/villager/profession/*.png`)
        const VILLAGER_PROFS: &[&str] = &[
            "entity/villager/profession/farmer",
            "entity/villager/profession/librarian",
            "entity/villager/profession/armorer",
            "entity/villager/profession/weaponsmith",
            "entity/villager/profession/cleric",
            "entity/villager/profession/butcher",
            "entity/villager/profession/fletcher",
            "entity/villager/profession/cartographer",
            "entity/villager/profession/shepherd",
            "entity/villager/profession/fisherman",
            "entity/villager/profession/leatherworker",
            "entity/villager/profession/mason",
            "entity/villager/profession/toolsmith",
            "entity/villager/profession/nitwit",
        ];
        let prof_key = VILLAGER_PROFS[((ent.skin_seed >> 4) as usize) % VILLAGER_PROFS.len()];
        if entity_atlas
            .and_then(|a| a.resolve_any(&[prof_key]))
            .is_some()
        {
            let prof_rig = rig.inflated_outer_layer(0.32);
            let prof_quads = prof_rig.evaluate_quads(&pose);
            append_rig_quads(
                out,
                origin,
                rot_y,
                &prof_quads,
                white_tint,
                entity_atlas,
                &[prof_key],
                18,
            );
        }
        return;
    }

    // W26: Illager family — Pillager (106, dual-arm crossbow), Vindicator (146, idle folded / attacking axe), Evoker (47, spellcasting trembling arms)
    if archetype == EntityArchetype::Pillager {
        let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
        match ent.entity_type {
            146 => {
                // Vindicator: idle folded arms OR attacking with raised 3D Iron Axe
                let attacking =
                    amp > 0.35 || ent.equipment[0] != 0 || (ent.metadata_flags & 0x01) != 0;
                let rig = EntityRig::preset(if attacking {
                    EntityRigKind::Illager
                } else {
                    EntityRigKind::Villager
                });
                let r_pitch = if attacking { -2.15 + swing * 0.45 } else { 0.0 };
                let pose = RigPose {
                    head_yaw_rad: ent.head_yaw,
                    head_pitch_rad: -ent.head_pitch,
                    left_leg_pitch: swing,
                    right_leg_pitch: -swing,
                    left_arm_pitch: -swing * 0.5,
                    right_arm_pitch: r_pitch,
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
                    &["entity/illager/vindicator"],
                    18,
                );
                if attacking {
                    append_humanoid_held_weapon(
                        out,
                        origin,
                        rot_y,
                        HumanoidWeapon::IronAxe,
                        false,
                        r_pitch,
                        1.0,
                        hurt,
                    );
                }
            }
            47 => {
                // Evoker: black-and-gold robe + raised trembling arms while casting
                let casting =
                    (ent.metadata_flags & 0x01) != 0 || (ent.walk_phase * 0.5).sin() > 0.35;
                let rig = EntityRig::preset(if casting {
                    EntityRigKind::Illager
                } else {
                    EntityRigKind::Villager
                });
                let tremble = (ent.walk_phase * 14.0).sin() * 0.14;
                let pose = RigPose {
                    head_yaw_rad: ent.head_yaw,
                    head_pitch_rad: -ent.head_pitch,
                    left_leg_pitch: swing * 0.7,
                    right_leg_pitch: -swing * 0.7,
                    left_arm_pitch: if casting { -2.45 + tremble } else { 0.0 },
                    right_arm_pitch: if casting { -2.45 - tremble } else { 0.0 },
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
                    &["entity/illager/evoker"],
                    18,
                );
            }
            _ => {
                // Pillager (106): two-handed aimed crossbow
                let rig = EntityRig::preset(EntityRigKind::Illager);
                let aim_pitch = -1.25;
                let pose = RigPose {
                    head_yaw_rad: ent.head_yaw,
                    head_pitch_rad: -ent.head_pitch,
                    left_leg_pitch: swing,
                    right_leg_pitch: -swing,
                    left_arm_pitch: aim_pitch + 0.10,
                    right_arm_pitch: aim_pitch,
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
                    &["entity/illager/pillager"],
                    18,
                );
                append_humanoid_held_weapon(
                    out,
                    origin,
                    rot_y,
                    HumanoidWeapon::Crossbow,
                    false,
                    aim_pitch,
                    1.0,
                    hurt,
                );
            }
        }
        return;
    }

    // 1.8 Armor Stand: 6-part Euler pose, small/no-base-plate/invisible flags & full 3D equipped armor
    if archetype == EntityArchetype::ArmorStand {
        let flags = ArmorStandFlags {
            small: ent.is_baby,
            show_arms: ent.equipment[0] != 0 || ent.equipment[1] != 0,
            no_base_plate: false,
            marker: false,
            invisible: (ent.metadata_flags & 0x20) != 0,
        };
        let pose = ArmorStandPose {
            head: [-ent.head_pitch.to_degrees(), ent.head_yaw.to_degrees(), 0.0],
            ..ArmorStandPose::default()
        };
        append_armor_stand(out, origin, rot_y, ent, entity_atlas, flags, &pose, hurt);
        return;
    }

    // 18 = Villager (64x64 UV unibrow/emerald eyes, iconic nose, belted brown robe)
    if ent.entity_type == 18 {
        let skin = tint_hurt([0.84, 0.64, 0.48], hurt);
        push_entity_box_uv64(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 1.62, 0.0),
            head_rot,
            Vec3::new(0.22, 0.28, 0.22),
            white_tint,
            18,
            (0, 0, 8, 8, 8),
        );
        push_entity_box_rot(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 1.50, 0.25),
            head_rot,
            Vec3::new(0.055, 0.10, 0.055),
            skin,
        );
        push_entity_box_uv64(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 0.96, 0.0),
            glam::Mat3::IDENTITY,
            Vec3::new(0.25, 0.40, 0.16),
            white_tint,
            18,
            (16, 16, 8, 12, 4),
        );
        push_entity_box_uv64(
            out,
            origin,
            rot_y,
            Vec3::new(0.0, 1.02, 0.20),
            glam::Mat3::IDENTITY,
            Vec3::new(0.26, 0.10, 0.09),
            white_tint,
            18,
            (40, 16, 4, 12, 4),
        );
        push_entity_box_uv64(
            out,
            origin,
            rot_y,
            Vec3::new(-0.12, 0.30, 0.0),
            glam::Mat3::from_rotation_x(-swing),
            Vec3::new(0.11, 0.30, 0.11),
            white_tint,
            18,
            (0, 16, 4, 12, 4),
        );
        push_entity_box_uv64(
            out,
            origin,
            rot_y,
            Vec3::new(0.12, 0.30, 0.0),
            glam::Mat3::from_rotation_x(swing),
            Vec3::new(0.11, 0.30, 0.11),
            white_tint,
            18,
            (0, 16, 4, 12, 4),
        );
        return;
    }

    // W23: Real skeletal `rc_mesh::entity_rig` + `EntityTextureAtlas` humanoids
    // Covers Players (9 modern default wide/slim skins + 6 dual-layer overlays),
    // Undead (Zombie, Husk, Drowned + seaweed outer, Zombified Piglin, Skeleton,
    // Wither Skeleton 1.2x, Stray + clothes outer, Bogged + moss outer),
    // and Nether Piglins (Piglin, Piglin Brute with flapping ears + 3D snout).
    let crouch = is_sneaking && !is_gliding && !is_swimming_pose;
    let crouch_blend = if crouch { 1.0 } else { 0.0 };
    let ear_flap_rad = (ent.walk_phase * 0.85).sin() * (0.14 + 0.28 * amp);

    let (rig_kind, base_keys, outer_keys, fallback_arch, scale, arm_raise_bias, weapon): (
        EntityRigKind,
        [&str; 2],
        Option<[&str; 2]>,
        u32,
        f32,
        f32,
        Option<HumanoidWeapon>,
    ) = match ent.entity_type {
        // Zombie family (64x64)
        156 => {
            let w = if ent.equipment[0] != 0 || (ent.skin_seed % 5 == 0) {
                Some(HumanoidWeapon::IronShovel)
            } else {
                None
            };
            (
                EntityRigKind::Zombie,
                ["entity/zombie/zombie", "entity/zombie/zombie"],
                None,
                13,
                1.0,
                0.0,
                w,
            )
        }
        69 => (
            EntityRigKind::Zombie,
            ["entity/zombie/husk", "entity/zombie/zombie"],
            None,
            13,
            1.0625,
            0.0,
            None,
        ),
        39 => (
            EntityRigKind::Zombie,
            ["entity/zombie/drowned", "entity/zombie/zombie"],
            Some([
                "entity/zombie/drowned_outer_layer",
                "entity/zombie/drowned_outer_layer",
            ]),
            13,
            1.0,
            0.0,
            Some(HumanoidWeapon::Trident),
        ),
        160 => (
            EntityRigKind::Piglin,
            ["entity/piglin/zombified_piglin", "entity/zombie/zombie"],
            None,
            13,
            1.0,
            -std::f32::consts::FRAC_PI_2 * 0.92,
            Some(HumanoidWeapon::GoldSword),
        ),
        // Skeleton family (64x32 thin 2x12x2 limbs + cutout ribs)
        120 => (
            EntityRigKind::Skeleton,
            ["entity/skeleton/skeleton", "entity/skeleton/skeleton"],
            None,
            14,
            1.0,
            -1.15,
            Some(HumanoidWeapon::Bow),
        ),
        152 => (
            EntityRigKind::Skeleton,
            [
                "entity/skeleton/wither_skeleton",
                "entity/skeleton/skeleton",
            ],
            None,
            14,
            1.2,
            -0.35,
            Some(HumanoidWeapon::StoneSword),
        ),
        133 => (
            EntityRigKind::Skeleton,
            ["entity/skeleton/stray", "entity/skeleton/skeleton"],
            Some([
                "entity/skeleton/stray_overlay",
                "entity/skeleton/stray_clothes",
            ]),
            14,
            1.0,
            -1.15,
            Some(HumanoidWeapon::Bow),
        ),
        16 => (
            EntityRigKind::Skeleton,
            ["entity/skeleton/bogged", "entity/skeleton/skeleton"],
            Some([
                "entity/skeleton/bogged_overlay",
                "entity/skeleton/bogged_outer",
            ]),
            14,
            1.0,
            -1.15,
            Some(HumanoidWeapon::Bow),
        ),
        // Nether Piglins (flapping fan ears + 3D snout)
        104 => {
            let w = if ent.skin_seed % 2 == 0 {
                HumanoidWeapon::GoldSword
            } else {
                HumanoidWeapon::Crossbow
            };
            (
                EntityRigKind::Piglin,
                ["entity/piglin/piglin", "entity/piglin/piglin"],
                None,
                13,
                1.0,
                if matches!(w, HumanoidWeapon::Crossbow) {
                    -1.05
                } else {
                    0.0
                },
                Some(w),
            )
        }
        105 => (
            EntityRigKind::Piglin,
            ["entity/piglin/piglin_brute", "entity/piglin/piglin"],
            None,
            13,
            1.0,
            -0.25,
            Some(HumanoidWeapon::GoldAxe),
        ),
        // Players (custom online Mojang skin if loaded in EntityTextureAtlas, else 9 modern default skins)
        _ => {
            let (skin_primary, skin_legacy, default_slim) =
                resolve_default_player_skin(ent.skin_seed);
            let is_slim = ent.custom_skin_slim.unwrap_or(default_slim);
            let kind = if is_slim {
                EntityRigKind::PlayerSlim
            } else {
                EntityRigKind::PlayerClassic
            };
            let held_w = match ent.equipment[0] {
                1 => Some(HumanoidWeapon::StoneSword),
                2 => Some(HumanoidWeapon::GoldSword),
                3 => Some(HumanoidWeapon::Bow),
                4 => Some(HumanoidWeapon::Crossbow),
                5 => Some(HumanoidWeapon::Trident),
                6 => Some(HumanoidWeapon::IronAxe),
                7 => Some(HumanoidWeapon::GoldAxe),
                8 => Some(HumanoidWeapon::IronShovel),
                _ => None,
            };
            (kind, [skin_primary, skin_legacy], None, 0, 1.0, 0.0, held_w)
        }
    };

    let pose = RigPose {
        head_yaw_rad: ent.head_yaw,
        head_pitch_rad: -ent.head_pitch,
        left_leg_pitch: swing,
        right_leg_pitch: -swing,
        left_arm_pitch: -swing + arm_raise_bias,
        right_arm_pitch: swing + arm_raise_bias,
        crouch_blend,
        swing_progress: ent.swing_progress,
        body_yaw_rad: 0.0,
        ear_flap_rad,
        baby: ent.is_baby,
        scale,
    };

    let custom_skin_key = if ent.entity_type == 161 && ent.uuid != [0u8; 16] {
        Some(rc_assets::dynamic_skin_atlas_key(ent.uuid))
    } else {
        None
    };
    let resolved_base_keys: Vec<&str> = if let Some(ref dyn_key) = custom_skin_key {
        vec![dyn_key.as_str(), base_keys[0], base_keys[1]]
    } else {
        vec![base_keys[0], base_keys[1]]
    };

    let base_rig = EntityRig::preset(rig_kind);
    let mut base_quads = base_rig.evaluate_quads(&pose);
    if ent.entity_type == 161 {
        let mask = ent.skin_layers_mask;
        base_quads.retain(|q| {
            if !q.is_overlay {
                return true;
            }
            match q.bone {
                rc_mesh::entity_rig::BoneId::Jacket => (mask & 0x02) != 0,
                rc_mesh::entity_rig::BoneId::LeftSleeve => (mask & 0x04) != 0,
                rc_mesh::entity_rig::BoneId::RightSleeve => (mask & 0x08) != 0,
                rc_mesh::entity_rig::BoneId::LeftPants => (mask & 0x10) != 0,
                rc_mesh::entity_rig::BoneId::RightPants => (mask & 0x20) != 0,
                rc_mesh::entity_rig::BoneId::Hat => (mask & 0x40) != 0,
                _ => true,
            }
        });
    }
    append_rig_quads(
        out,
        origin,
        rot_y,
        &base_quads,
        white_tint,
        entity_atlas,
        &resolved_base_keys,
        fallback_arch,
    );

    // W24: Dynamic 3D Player Cape (10x16x1 px) fluttering with run speed & fall velocity
    if ent.entity_type == 161 && (ent.skin_layers_mask & 0x01) != 0 && ent.equipment[3] != 7 && !is_gliding {
        let cape_key = if ent.uuid != [0u8; 16] {
            Some(rc_assets::dynamic_cape_atlas_key(ent.uuid))
        } else {
            None
        };
        let cape_rect = cape_key.as_deref().and_then(|k| {
            entity_atlas.and_then(|a| a.resolve_any(&[k]).map(|r| (r, a.width, a.height)))
        });
        if ent.has_cape || cape_rect.is_some() {
            append_player_cape(
                out,
                origin,
                rot_y,
                crouch,
                ent.speed_xz,
                ent.vel_y,
                ent.walk_phase,
                white_tint,
                cape_rect,
            );
        }
    }

    if let Some(o_keys) = outer_keys {
        let outer_rig = base_rig.inflated_outer_layer(0.25);
        let outer_quads = outer_rig.evaluate_quads(&pose);
        append_rig_quads(
            out,
            origin,
            rot_y,
            &outer_quads,
            white_tint,
            entity_atlas,
            &o_keys,
            fallback_arch,
        );
    }

    // 3D held weapons in right/left hand for armed humanoids (Skeleton bow, Drowned trident, Piglin gold sword/crossbow, etc.)
    if let Some(w) = weapon {
        let arm_pitch = swing
            + arm_raise_bias
            + if matches!(rig_kind, EntityRigKind::Zombie) {
                -std::f32::consts::FRAC_PI_2 * 0.92
            } else {
                0.0
            };
        let is_left_handed = ent.equipment[1] != 0 && ent.equipment[0] == 0;
        let hand_scale = scale * if ent.is_baby { 0.5 } else { 1.0 };
        append_humanoid_held_weapon(
            out,
            origin,
            rot_y,
            w,
            is_left_handed,
            arm_pitch,
            hand_scale,
            hurt,
        );
    }

    // W25: Real EntityTextureAtlas 3D Armor (Layer 1 inflate=1.0px, Layer 2 inflate=0.5px,
    // Leather dye + undyed overlay, Elytra wings, Shield, & enchanted purple glint)
    let arm_raise = arm_raise_bias
        + if matches!(rig_kind, EntityRigKind::Zombie) {
            -std::f32::consts::FRAC_PI_2 * 0.92
        } else {
            0.0
        };
    let gear_scale = scale * if ent.is_baby { 0.5 } else { 1.0 };
    append_equipped_armor_and_gear(
        out,
        origin,
        rot_y,
        head_rot,
        ent,
        entity_atlas,
        swing,
        arm_raise,
        crouch,
        is_gliding,
        gear_scale,
        hurt,
    );
}

enum HumanoidWeapon {
    Bow,
    Trident,
    GoldSword,
    StoneSword,
    GoldAxe,
    IronAxe,
    Crossbow,
    IronShovel,
}

/// W29: Emit an oriented box with exact Vanilla `(tex_w, tex_h)` box-net UV mapped into `EntityTextureAtlas`.
#[allow(clippy::too_many_arguments)]
fn append_humanoid_held_weapon(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    weapon: HumanoidWeapon,
    left_hand: bool,
    arm_pitch: f32,
    scale: f32,
    hurt: f32,
) {
    let side = if left_hand { 1.0_f32 } else { -1.0_f32 };
    let shoulder = Vec3::new(side * 0.34 * scale, 1.375 * scale, 0.0);
    let arm_rot = glam::Mat3::from_rotation_x(arm_pitch);
    let hand_pos = shoulder + arm_rot * Vec3::new(0.0, -0.58 * scale, 0.08 * scale);
    let weapon_rot = arm_rot * glam::Mat3::from_rotation_x(0.45);
    let s = scale;
    let wood = tint_hurt([0.46, 0.30, 0.16], hurt);
    let string_col = tint_hurt([0.86, 0.86, 0.84], hurt);
    let gold = tint_hurt([0.96, 0.80, 0.22], hurt);
    let stone = tint_hurt([0.52, 0.52, 0.54], hurt);
    let iron = tint_hurt([0.82, 0.84, 0.86], hurt);
    let prismarine = tint_hurt([0.24, 0.72, 0.66], hurt);

    match weapon {
        HumanoidWeapon::Bow => {
            // Curved wooden bow limbs + bowstring
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.16 * s),
                weapon_rot,
                Vec3::new(0.025 * s, 0.24 * s, 0.03 * s),
                wood,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.26 * s, 0.09 * s),
                weapon_rot,
                Vec3::new(0.022 * s, 0.09 * s, 0.05 * s),
                wood,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, -0.26 * s, 0.09 * s),
                weapon_rot,
                Vec3::new(0.022 * s, 0.09 * s, 0.05 * s),
                wood,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.02 * s),
                weapon_rot,
                Vec3::new(0.008 * s, 0.30 * s, 0.008 * s),
                string_col,
            );
        }
        HumanoidWeapon::Crossbow => {
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.14 * s),
                weapon_rot,
                Vec3::new(0.035 * s, 0.035 * s, 0.22 * s),
                wood,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.24 * s),
                weapon_rot,
                Vec3::new(0.24 * s, 0.025 * s, 0.03 * s),
                iron,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.16 * s),
                weapon_rot,
                Vec3::new(0.22 * s, 0.01 * s, 0.01 * s),
                string_col,
            );
        }
        HumanoidWeapon::Trident => {
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.12 * s),
                weapon_rot,
                Vec3::new(0.024 * s, 0.024 * s, 0.56 * s),
                prismarine,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.68 * s),
                weapon_rot,
                Vec3::new(0.11 * s, 0.026 * s, 0.03 * s),
                prismarine,
            );
            for dx in [-0.09_f32, 0.0, 0.09] {
                let len = if dx == 0.0 { 0.14 } else { 0.11 };
                push_entity_box_rot(
                    out,
                    origin,
                    rot_y,
                    hand_pos + weapon_rot * Vec3::new(dx * s, 0.0, (0.72 + len * 0.5) * s),
                    weapon_rot,
                    Vec3::new(0.018 * s, 0.018 * s, len * s),
                    prismarine,
                );
            }
        }
        HumanoidWeapon::GoldSword | HumanoidWeapon::StoneSword => {
            let blade = if matches!(weapon, HumanoidWeapon::GoldSword) {
                gold
            } else {
                stone
            };
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.02 * s),
                weapon_rot,
                Vec3::new(0.025 * s, 0.025 * s, 0.10 * s),
                wood,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.12 * s),
                weapon_rot,
                Vec3::new(0.028 * s, 0.10 * s, 0.028 * s),
                blade,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.36 * s),
                weapon_rot,
                Vec3::new(0.020 * s, 0.042 * s, 0.24 * s),
                blade,
            );
        }
        HumanoidWeapon::GoldAxe | HumanoidWeapon::IronAxe => {
            let head_col = if matches!(weapon, HumanoidWeapon::GoldAxe) {
                gold
            } else {
                iron
            };
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.18 * s),
                weapon_rot,
                Vec3::new(0.025 * s, 0.025 * s, 0.26 * s),
                wood,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.07 * s, 0.34 * s),
                weapon_rot,
                Vec3::new(0.026 * s, 0.11 * s, 0.10 * s),
                head_col,
            );
        }
        HumanoidWeapon::IronShovel => {
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.16 * s),
                weapon_rot,
                Vec3::new(0.022 * s, 0.022 * s, 0.24 * s),
                wood,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                hand_pos + weapon_rot * Vec3::new(0.0, 0.0, 0.42 * s),
                weapon_rot,
                Vec3::new(0.065 * s, 0.020 * s, 0.08 * s),
                iron,
            );
        }
    }
}

/// Compute normalized `EntityTextureAtlas` face UVs for a Mojang `64x32` (or `64x64`) box net.
fn push_armor_box(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    tint: [f32; 3],
    atlas_rect: Option<(EntityAtlasRect, u32, u32)>,
    uv_net: (f32, f32, f32, f32, f32),
    enchanted: bool,
) {
    let glint = if enchanted { 0x10u32 } else { 0u32 };
    if let Some((rect, aw, ah)) = atlas_rect {
        let face_uvs = atlas_box_face_uvs(
            rect, aw, ah, 64.0, 32.0, uv_net.0, uv_net.1, uv_net.2, uv_net.3, uv_net.4,
        );
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            center,
            local_rot,
            half,
            tint,
            face_uvs,
            3u32 | glint,
            0,
        );
    } else {
        push_entity_box_ex(
            out,
            origin,
            rot_y,
            center,
            local_rot,
            half,
            tint,
            [[0.0, 0.0, 1.0, 1.0]; 6],
            glint,
            0,
        );
    }
}

/// Render Layer 1 (`inflate = 1.0px`) & Layer 2 (`inflate = 0.5px`) textured armor, Leather
/// dye + undyed overlay, dynamic Elytra wings, and offhand 3D Shield for Players, Undead & Armor Stands.
/// Vanilla `ArmorStand` 6-part Euler angles in degrees (`[pitch_x, yaw_y, roll_z]`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ArmorStandPose {
    pub head: [f32; 3],
    pub body: [f32; 3],
    pub left_arm: [f32; 3],
    pub right_arm: [f32; 3],
    pub left_leg: [f32; 3],
    pub right_leg: [f32; 3],
}

impl Default for ArmorStandPose {
    fn default() -> Self {
        Self {
            head: [0.0, 0.0, 0.0],
            body: [0.0, 0.0, 0.0],
            left_arm: [-10.0, 0.0, -10.0],
            right_arm: [-15.0, 0.0, 10.0],
            left_leg: [-1.0, 0.0, -1.0],
            right_leg: [1.0, 0.0, 1.0],
        }
    }
}

/// Vanilla `ArmorStand` state flags (`small`, `show_arms`, `no_base_plate`, `marker`, `invisible`).
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ArmorStandFlags {
    pub small: bool,
    pub show_arms: bool,
    pub no_base_plate: bool,
    pub marker: bool,
    pub invisible: bool,
}

impl ArmorStandFlags {
    /// Decode from Vanilla `ArmorStand` client-flags byte (metadata idx 15) + base entity flags (idx 0).
    #[allow(dead_code)]
    #[inline]
    pub const fn from_bytes(armor_stand_bits: u8, entity_metadata_flags: u8) -> Self {
        Self {
            small: (armor_stand_bits & 0x01) != 0,
            show_arms: (armor_stand_bits & 0x04) != 0,
            no_base_plate: (armor_stand_bits & 0x08) != 0,
            marker: (armor_stand_bits & 0x10) != 0,
            invisible: (entity_metadata_flags & 0x20) != 0,
        }
    }
}

/// Convert Vanilla `ModelPart` Euler degrees `[x, y, z]` to `Mat3` (`Rz * Ry * Rx`).
#[inline]
pub fn armor_stand_euler_mat3(deg: [f32; 3]) -> glam::Mat3 {
    glam::Mat3::from_rotation_z(deg[2].to_radians())
        * glam::Mat3::from_rotation_y(deg[1].to_radians())
        * glam::Mat3::from_rotation_x(deg[0].to_radians())
}

/// Render a full Vanilla `ArmorStand` with 6-part Euler pose, `small` (`0.5x`), `no_base_plate`,
/// `show_arms`, `invisible` (hides wooden stand & base while keeping equipped armor/gear),
/// and full equipped armor/elytra/shield layers.
#[allow(clippy::too_many_arguments)]
pub fn append_armor_stand(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    ent: &EntityRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    flags: ArmorStandFlags,
    pose: &ArmorStandPose,
    hurt: f32,
) {
    let s = if flags.small { 0.5_f32 } else { 1.0_f32 };
    let head_rot = armor_stand_euler_mat3(pose.head);
    let body_rot = armor_stand_euler_mat3(pose.body);
    let l_arm_rot = armor_stand_euler_mat3(pose.left_arm);
    let r_arm_rot = armor_stand_euler_mat3(pose.right_arm);
    let l_leg_rot = armor_stand_euler_mat3(pose.left_leg);
    let r_leg_rot = armor_stand_euler_mat3(pose.right_leg);

    if !flags.invisible {
        let base_stone = [0.58, 0.59, 0.60];
        let wood = tint_hurt([0.66, 0.50, 0.28], hurt);

        if !flags.no_base_plate {
            push_entity_box(
                out,
                origin,
                rot_y,
                Vec3::new(0.0, 0.04 * s, 0.0),
                Vec3::new(0.36 * s, 0.04 * s, 0.36 * s),
                0.0,
                base_stone,
            );
        }

        // Legs (pivoted at hip y = 0.75 * s)
        let r_leg_c =
            Vec3::new(-0.11875 * s, 0.75 * s, 0.0) + r_leg_rot * Vec3::new(0.0, -0.35 * s, 0.0);
        let l_leg_c =
            Vec3::new(0.11875 * s, 0.75 * s, 0.0) + l_leg_rot * Vec3::new(0.0, -0.35 * s, 0.0);
        push_entity_box_rot(
            out,
            origin,
            rot_y,
            r_leg_c,
            r_leg_rot,
            Vec3::new(0.04 * s, 0.35 * s, 0.04 * s),
            wood,
        );
        push_entity_box_rot(
            out,
            origin,
            rot_y,
            l_leg_c,
            l_leg_rot,
            Vec3::new(0.04 * s, 0.35 * s, 0.04 * s),
            wood,
        );

        // Torso frame (shoulder crossbar, twin vertical struts, waist bar) pivoted at neck y = 1.50 * s
        let body_pivot = Vec3::new(0.0, 1.50 * s, 0.0);
        let shoulder_c = body_pivot + body_rot * Vec3::new(0.0, -0.12 * s, 0.0);
        let strut_l_c = body_pivot + body_rot * Vec3::new(0.10 * s, -0.40 * s, 0.0);
        let strut_r_c = body_pivot + body_rot * Vec3::new(-0.10 * s, -0.40 * s, 0.0);
        let waist_c = body_pivot + body_rot * Vec3::new(0.0, -0.70 * s, 0.0);
        push_entity_box_rot(
            out,
            origin,
            rot_y,
            shoulder_c,
            body_rot,
            Vec3::new(0.34 * s, 0.05 * s, 0.06 * s),
            wood,
        );
        push_entity_box_rot(
            out,
            origin,
            rot_y,
            strut_l_c,
            body_rot,
            Vec3::new(0.04 * s, 0.26 * s, 0.04 * s),
            wood,
        );
        push_entity_box_rot(
            out,
            origin,
            rot_y,
            strut_r_c,
            body_rot,
            Vec3::new(0.04 * s, 0.26 * s, 0.04 * s),
            wood,
        );
        push_entity_box_rot(
            out,
            origin,
            rot_y,
            waist_c,
            body_rot,
            Vec3::new(0.18 * s, 0.05 * s, 0.06 * s),
            wood,
        );

        // Optional arms (pivoted at shoulder y = 1.375 * s)
        if flags.show_arms {
            let r_arm_c = Vec3::new(-0.3125 * s, 1.375 * s, 0.0)
                + r_arm_rot * Vec3::new(-0.04 * s, -0.32 * s, 0.0);
            let l_arm_c = Vec3::new(0.3125 * s, 1.375 * s, 0.0)
                + l_arm_rot * Vec3::new(0.04 * s, -0.32 * s, 0.0);
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                r_arm_c,
                r_arm_rot,
                Vec3::new(0.04 * s, 0.36 * s, 0.04 * s),
                wood,
            );
            push_entity_box_rot(
                out,
                origin,
                rot_y,
                l_arm_c,
                l_arm_rot,
                Vec3::new(0.04 * s, 0.36 * s, 0.04 * s),
                wood,
            );
        }

        // Head peg (pivoted at neck y = 1.50 * s)
        let head_c = body_pivot + head_rot * Vec3::new(0.0, 0.16 * s, 0.0);
        push_entity_box_rot(
            out,
            origin,
            rot_y,
            head_c,
            head_rot,
            Vec3::new(0.05 * s, 0.22 * s, 0.05 * s),
            wood,
        );
    }

    // Equipped armor & offhand shield always render (even when `invisible == true`) using the 6-part pose & scale.
    append_equipped_armor_with_limb_rots(
        out,
        origin,
        rot_y,
        head_rot,
        body_rot,
        r_arm_rot,
        l_arm_rot,
        r_leg_rot,
        l_leg_rot,
        ent,
        entity_atlas,
        false,
        false,
        s,
        hurt,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_equipped_armor_and_gear(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    head_rot: glam::Mat3,
    ent: &EntityRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    swing: f32,
    arm_raise: f32,
    crouch: bool,
    is_gliding: bool,
    scale: f32,
    hurt: f32,
) {
    let sneak_lean = if crouch { 0.50_f32 } else { 0.0_f32 };
    let torso_rot = glam::Mat3::from_rotation_x(sneak_lean);
    let r_arm_rot =
        glam::Mat3::from_rotation_x(swing + arm_raise - 0.4 * if crouch { 1.0 } else { 0.0 });
    let l_arm_rot =
        glam::Mat3::from_rotation_x(-swing + arm_raise - 0.4 * if crouch { 1.0 } else { 0.0 });
    let r_leg_rot = glam::Mat3::from_rotation_x(-swing);
    let l_leg_rot = glam::Mat3::from_rotation_x(swing);
    append_equipped_armor_with_limb_rots(
        out,
        origin,
        rot_y,
        head_rot,
        torso_rot,
        r_arm_rot,
        l_arm_rot,
        r_leg_rot,
        l_leg_rot,
        ent,
        entity_atlas,
        crouch,
        is_gliding,
        scale,
        hurt,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_equipped_armor_with_limb_rots(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    head_rot: glam::Mat3,
    torso_rot: glam::Mat3,
    r_arm_rot: glam::Mat3,
    l_arm_rot: glam::Mat3,
    r_leg_rot: glam::Mat3,
    l_leg_rot: glam::Mat3,
    ent: &EntityRenderInfo,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
    crouch: bool,
    is_gliding: bool,
    scale: f32,
    hurt: f32,
) {
    use rc_assets::armor::{
        ARMOR_ENCHANT_FLAG, ArmorMaterial, ELYTRA_TEXTURE_KEYS, EQUIP_ELYTRA_CODE,
        EQUIP_SHIELD_CODE, SHIELD_TEXTURE_KEYS,
    };

    let s = scale;
    let inf1 = 0.0625 * s; // Layer 1: exact Vanilla 1.0 px inflation
    let inf2 = 0.03125 * s; // Layer 2: exact Vanilla 0.5 px inflation
    let sneak_y = if crouch { -0.125 * s } else { 0.0_f32 };
    let sneak_hip_z = if crouch { -0.25 * s } else { 0.0_f32 };

    let resolve_mat = |mat: ArmorMaterial,
                       is_leggings: bool,
                       overlay: bool|
     -> Option<(EntityAtlasRect, u32, u32)> {
        let keys = mat.texture_keys(is_leggings, overlay);
        entity_atlas.and_then(|a| a.resolve_any(keys).map(|r| (r, a.width, a.height)))
    };
    let leather_rgb = |slot: usize| -> [f32; 3] {
        ent.armor_dye_colors[slot]
            .map(|rgb| {
                [
                    ((rgb >> 16) & 0xFF) as f32 / 255.0,
                    ((rgb >> 8) & 0xFF) as f32 / 255.0,
                    (rgb & 0xFF) as f32 / 255.0,
                ]
            })
            .unwrap_or_else(ArmorMaterial::default_leather_dye_rgb)
    };

    // 1. Helmet (Layer 1, inflate = 1.0px, follows Head bone & crouch)
    if let Some((mat, ench)) = ArmorMaterial::from_equip_code(ent.equipment[2]) {
        let base_rect = resolve_mat(mat, false, false);
        let base_tint = if base_rect.is_some() {
            if mat == ArmorMaterial::Leather {
                tint_hurt(leather_rgb(0), hurt)
            } else {
                tint_hurt([1.0, 1.0, 1.0], hurt)
            }
        } else if mat == ArmorMaterial::Leather {
            tint_hurt(leather_rgb(0), hurt)
        } else {
            tint_hurt(mat.fallback_rgb(), hurt)
        };
        let head_center =
            Vec3::new(0.0, 1.50 * s + sneak_y, 0.0) + head_rot * Vec3::new(0.0, 0.25 * s, 0.0);
        let half = Vec3::splat(0.25 * s + inf1);
        push_armor_box(
            out,
            origin,
            rot_y,
            head_center,
            head_rot,
            half,
            base_tint,
            base_rect,
            (0.0, 0.0, 8.0, 8.0, 8.0),
            ench,
        );
        if mat == ArmorMaterial::Leather {
            if let Some(ov_rect) = resolve_mat(mat, false, true) {
                let ov_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    head_center,
                    head_rot,
                    half + Vec3::splat(0.004 * s),
                    ov_tint,
                    Some(ov_rect),
                    (0.0, 0.0, 8.0, 8.0, 8.0),
                    ench,
                );
            }
        }
    }

    // 2. Elytra Wings OR Chestplate (Layer 1, inflate = 1.0px, torso + right/left sleeves)
    let chest_code = ent.equipment[3];
    let chest_ench = (chest_code & ARMOR_ENCHANT_FLAG) != 0;
    if (chest_code & 0xFF) == EQUIP_ELYTRA_CODE || is_gliding {
        let elytra_rect = entity_atlas.and_then(|a| {
            a.resolve_any(ELYTRA_TEXTURE_KEYS)
                .map(|r| (r, a.width, a.height))
        });
        let tint = if elytra_rect.is_some() {
            tint_hurt([1.0, 1.0, 1.0], hurt)
        } else {
            tint_hurt([0.52, 0.54, 0.60], hurt)
        };
        let speed_factor = (ent.speed_xz / 8.0).clamp(0.0, 1.0);
        let (spread, pitch) = if is_gliding {
            (0.78 + speed_factor * 0.45, 0.16 + speed_factor * 0.12)
        } else if crouch {
            (0.52, 0.62)
        } else {
            (0.22 + ent.limb_swing_amount.clamp(0.0, 1.0) * 0.12, 0.26)
        };
        let left_rot = glam::Mat3::from_rotation_x(pitch) * glam::Mat3::from_rotation_z(-spread);
        let right_rot = glam::Mat3::from_rotation_x(pitch) * glam::Mat3::from_rotation_z(spread);
        let wing_half = Vec3::new(0.3125 * s, 0.625 * s, 0.0625 * s); // 10x20x2 px
        let l_pivot = Vec3::new(0.06 * s, 1.48 * s + sneak_y, -0.14 * s);
        let r_pivot = Vec3::new(-0.06 * s, 1.48 * s + sneak_y, -0.14 * s);
        let l_center = l_pivot + left_rot * Vec3::new(0.3125 * s, -0.625 * s, -0.0625 * s);
        let r_center = r_pivot + right_rot * Vec3::new(-0.3125 * s, -0.625 * s, -0.0625 * s);
        push_armor_box(
            out,
            origin,
            rot_y,
            l_center,
            left_rot,
            wing_half,
            tint,
            elytra_rect,
            (22.0, 0.0, 10.0, 20.0, 2.0),
            chest_ench,
        );
        push_armor_box(
            out,
            origin,
            rot_y,
            r_center,
            right_rot,
            wing_half,
            tint,
            elytra_rect,
            (22.0, 0.0, 10.0, 20.0, 2.0),
            chest_ench,
        );
    } else if let Some((mat, ench)) = ArmorMaterial::from_equip_code(chest_code) {
        let base_rect = resolve_mat(mat, false, false);
        let base_tint = if base_rect.is_some() {
            if mat == ArmorMaterial::Leather {
                tint_hurt(leather_rgb(1), hurt)
            } else {
                tint_hurt([1.0, 1.0, 1.0], hurt)
            }
        } else if mat == ArmorMaterial::Leather {
            tint_hurt(leather_rgb(1), hurt)
        } else {
            tint_hurt(mat.fallback_rgb(), hurt)
        };
        let body_center =
            Vec3::new(0.0, 1.50 * s + sneak_y, 0.0) + torso_rot * Vec3::new(0.0, -0.375 * s, 0.0);
        let body_half = Vec3::new(0.25 * s + inf1, 0.375 * s + inf1, 0.125 * s + inf1);
        let r_arm_center = Vec3::new(-0.3125 * s, 1.375 * s + sneak_y, 0.0)
            + r_arm_rot * Vec3::new(-0.0625 * s, -0.25 * s, 0.0);
        let l_arm_center = Vec3::new(0.3125 * s, 1.375 * s + sneak_y, 0.0)
            + l_arm_rot * Vec3::new(0.0625 * s, -0.25 * s, 0.0);
        let arm_half = Vec3::new(0.125 * s + inf1, 0.375 * s + inf1, 0.125 * s + inf1);

        push_armor_box(
            out,
            origin,
            rot_y,
            body_center,
            torso_rot,
            body_half,
            base_tint,
            base_rect,
            (16.0, 16.0, 8.0, 12.0, 4.0),
            ench,
        );
        push_armor_box(
            out,
            origin,
            rot_y,
            r_arm_center,
            r_arm_rot,
            arm_half,
            base_tint,
            base_rect,
            (40.0, 16.0, 4.0, 12.0, 4.0),
            ench,
        );
        push_armor_box(
            out,
            origin,
            rot_y,
            l_arm_center,
            l_arm_rot,
            arm_half,
            base_tint,
            base_rect,
            (40.0, 16.0, 4.0, 12.0, 4.0),
            ench,
        );
        if mat == ArmorMaterial::Leather {
            if let Some(ov_rect) = resolve_mat(mat, false, true) {
                let ov_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
                let eps = Vec3::splat(0.004 * s);
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    body_center,
                    torso_rot,
                    body_half + eps,
                    ov_tint,
                    Some(ov_rect),
                    (16.0, 16.0, 8.0, 12.0, 4.0),
                    ench,
                );
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    r_arm_center,
                    r_arm_rot,
                    arm_half + eps,
                    ov_tint,
                    Some(ov_rect),
                    (40.0, 16.0, 4.0, 12.0, 4.0),
                    ench,
                );
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    l_arm_center,
                    l_arm_rot,
                    arm_half + eps,
                    ov_tint,
                    Some(ov_rect),
                    (40.0, 16.0, 4.0, 12.0, 4.0),
                    ench,
                );
            }
        }
    }

    // 3. Leggings (Layer 2, inflate = 0.5px, waist belt + right/left legs)
    if let Some((mat, ench)) = ArmorMaterial::from_equip_code(ent.equipment[4]) {
        let base_rect = resolve_mat(mat, true, false);
        let base_tint = if base_rect.is_some() {
            if mat == ArmorMaterial::Leather {
                tint_hurt(leather_rgb(2), hurt)
            } else {
                tint_hurt([1.0, 1.0, 1.0], hurt)
            }
        } else if mat == ArmorMaterial::Leather {
            tint_hurt(leather_rgb(2), hurt)
        } else {
            tint_hurt(mat.fallback_rgb(), hurt)
        };
        let belt_center =
            Vec3::new(0.0, 1.50 * s + sneak_y, 0.0) + torso_rot * Vec3::new(0.0, -0.375 * s, 0.0);
        let belt_half = Vec3::new(0.25 * s + inf2, 0.375 * s + inf2, 0.125 * s + inf2);
        let r_leg_center = Vec3::new(-0.11875 * s, 0.75 * s, sneak_hip_z)
            + r_leg_rot * Vec3::new(0.0, -0.375 * s, 0.0);
        let l_leg_center = Vec3::new(0.11875 * s, 0.75 * s, sneak_hip_z)
            + l_leg_rot * Vec3::new(0.0, -0.375 * s, 0.0);
        let leg_half = Vec3::new(0.125 * s + inf2, 0.375 * s + inf2, 0.125 * s + inf2);

        push_armor_box(
            out,
            origin,
            rot_y,
            belt_center,
            torso_rot,
            belt_half,
            base_tint,
            base_rect,
            (16.0, 16.0, 8.0, 12.0, 4.0),
            ench,
        );
        push_armor_box(
            out,
            origin,
            rot_y,
            r_leg_center,
            r_leg_rot,
            leg_half,
            base_tint,
            base_rect,
            (0.0, 16.0, 4.0, 12.0, 4.0),
            ench,
        );
        push_armor_box(
            out,
            origin,
            rot_y,
            l_leg_center,
            l_leg_rot,
            leg_half,
            base_tint,
            base_rect,
            (0.0, 16.0, 4.0, 12.0, 4.0),
            ench,
        );
        if mat == ArmorMaterial::Leather {
            if let Some(ov_rect) = resolve_mat(mat, true, true) {
                let ov_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
                let eps = Vec3::splat(0.004 * s);
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    belt_center,
                    torso_rot,
                    belt_half + eps,
                    ov_tint,
                    Some(ov_rect),
                    (16.0, 16.0, 8.0, 12.0, 4.0),
                    ench,
                );
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    r_leg_center,
                    r_leg_rot,
                    leg_half + eps,
                    ov_tint,
                    Some(ov_rect),
                    (0.0, 16.0, 4.0, 12.0, 4.0),
                    ench,
                );
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    l_leg_center,
                    l_leg_rot,
                    leg_half + eps,
                    ov_tint,
                    Some(ov_rect),
                    (0.0, 16.0, 4.0, 12.0, 4.0),
                    ench,
                );
            }
        }
    }

    // 4. Boots (Layer 1, inflate = 1.0px, follows right/left legs)
    if let Some((mat, ench)) = ArmorMaterial::from_equip_code(ent.equipment[5]) {
        let base_rect = resolve_mat(mat, false, false);
        let base_tint = if base_rect.is_some() {
            if mat == ArmorMaterial::Leather {
                tint_hurt(leather_rgb(3), hurt)
            } else {
                tint_hurt([1.0, 1.0, 1.0], hurt)
            }
        } else if mat == ArmorMaterial::Leather {
            tint_hurt(leather_rgb(3), hurt)
        } else {
            tint_hurt(mat.fallback_rgb(), hurt)
        };
        let r_leg_center = Vec3::new(-0.11875 * s, 0.75 * s, sneak_hip_z)
            + r_leg_rot * Vec3::new(0.0, -0.375 * s, 0.0);
        let l_leg_center = Vec3::new(0.11875 * s, 0.75 * s, sneak_hip_z)
            + l_leg_rot * Vec3::new(0.0, -0.375 * s, 0.0);
        let boot_half = Vec3::new(0.125 * s + inf1, 0.375 * s + inf1, 0.125 * s + inf1);
        push_armor_box(
            out,
            origin,
            rot_y,
            r_leg_center,
            r_leg_rot,
            boot_half,
            base_tint,
            base_rect,
            (0.0, 16.0, 4.0, 12.0, 4.0),
            ench,
        );
        push_armor_box(
            out,
            origin,
            rot_y,
            l_leg_center,
            l_leg_rot,
            boot_half,
            base_tint,
            base_rect,
            (0.0, 16.0, 4.0, 12.0, 4.0),
            ench,
        );
        if mat == ArmorMaterial::Leather {
            if let Some(ov_rect) = resolve_mat(mat, false, true) {
                let ov_tint = tint_hurt([1.0, 1.0, 1.0], hurt);
                let eps = Vec3::splat(0.004 * s);
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    r_leg_center,
                    r_leg_rot,
                    boot_half + eps,
                    ov_tint,
                    Some(ov_rect),
                    (0.0, 16.0, 4.0, 12.0, 4.0),
                    ench,
                );
                push_armor_box(
                    out,
                    origin,
                    rot_y,
                    l_leg_center,
                    l_leg_rot,
                    boot_half + eps,
                    ov_tint,
                    Some(ov_rect),
                    (0.0, 16.0, 4.0, 12.0, 4.0),
                    ench,
                );
            }
        }
    }

    // 5. Offhand 3D Shield (12x22x1 px face plate + handle, attached to Left Arm)
    let offhand_code = ent.equipment[1];
    if (offhand_code & 0xFF) == EQUIP_SHIELD_CODE {
        let shield_ench = (offhand_code & ARMOR_ENCHANT_FLAG) != 0;
        let glint = if shield_ench { 0x10u32 } else { 0u32 };
        let shield_rect = entity_atlas.and_then(|a| {
            a.resolve_any(SHIELD_TEXTURE_KEYS)
                .map(|r| (r, a.width, a.height))
        });
        let l_shoulder = Vec3::new(0.36 * s, 1.375 * s + sneak_y, 0.0);
        let shield_rot = l_arm_rot * glam::Mat3::from_rotation_y(0.32);
        let plate_center = l_shoulder + shield_rot * Vec3::new(0.08 * s, -0.52 * s, 0.14 * s);
        let plate_half = Vec3::new(0.375 * s, 0.6875 * s, 0.03125 * s); // 12x22x1 px
        if let Some((rect, aw, ah)) = shield_rect {
            let face_uvs = atlas_box_face_uvs(rect, aw, ah, 64.0, 64.0, 0.0, 0.0, 12.0, 22.0, 1.0);
            push_entity_box_ex(
                out,
                origin,
                rot_y,
                plate_center,
                shield_rot,
                plate_half,
                tint_hurt([1.0, 1.0, 1.0], hurt),
                face_uvs,
                3u32 | glint,
                0,
            );
        } else {
            let wood = tint_hurt([0.56, 0.39, 0.22], hurt);
            let rim = tint_hurt([0.72, 0.74, 0.78], hurt);
            push_entity_box_ex(
                out,
                origin,
                rot_y,
                plate_center,
                shield_rot,
                plate_half,
                wood,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                glint,
                0,
            );
            push_entity_box_ex(
                out,
                origin,
                rot_y,
                plate_center + shield_rot * Vec3::new(0.0, 0.0, 0.015 * s),
                shield_rot,
                Vec3::new(0.39 * s, 0.10 * s, 0.035 * s),
                rim,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                glint,
                0,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn append_player_cape(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    crouch: bool,
    speed_xz: f32,
    vel_y: f32,
    walk_phase: f32,
    tint: [f32; 3],
    cape_atlas: Option<(EntityAtlasRect, u32, u32)>,
) {
    // Authentic Vanilla 10x16x1 pixel cape panel (0.625 x 1.0 x 0.0625 blocks)
    // anchored at upper back (y = 24px = 1.50, z = -2.2px = -0.1375), swinging backward with speed & fall.
    let run_lift = (speed_xz.clamp(0.0, 9.0) * 0.11).clamp(0.0, 0.95);
    let fall_lift = (-vel_y.min(0.0) * 0.06).clamp(0.0, 0.65);
    let flutter = (walk_phase * 1.15).sin() * (0.04 + 0.07 * (speed_xz / 5.6).clamp(0.0, 1.0));
    let crouch_tilt = if crouch { 0.38 } else { 0.0 };
    let swing_x = (0.10 + run_lift + fall_lift + crouch_tilt + flutter).clamp(0.06, 1.48);

    let pivot = Vec3::new(
        0.0,
        if crouch { 1.38 } else { 1.50 },
        if crouch { -0.06 } else { -0.145 },
    );
    let cape_rot = glam::Mat3::from_rotation_x(swing_x);
    let center = pivot + cape_rot * Vec3::new(0.0, -0.50, -0.03125);
    let half = Vec3::new(0.3125, 0.50, 0.03125); // 10x16x1 px

    if let Some((rect, aw, ah)) = cape_atlas {
        // Vanilla 64x32 cape UV net: (u=0, v=0, w=10, h=16, d=1)
        let f = |px: f32, py: f32, pw: f32, ph: f32| -> [f32; 4] {
            let p0 = rect.normalized_uv(aw, ah, px / 64.0, py / 32.0);
            let p1 = rect.normalized_uv(aw, ah, (px + pw) / 64.0, (py + ph) / 32.0);
            [p0[0], p0[1], p1[0], p1[1]]
        };
        let face_uvs = [
            f(11.0, 1.0, 1.0, 16.0),  // +X
            f(0.0, 1.0, 1.0, 16.0),   // -X
            f(1.0, 0.0, 10.0, 1.0),   // +Y
            f(11.0, 0.0, 10.0, 1.0),  // -Y
            f(12.0, 1.0, 10.0, 16.0), // +Z (inner)
            f(1.0, 1.0, 10.0, 16.0),  // -Z (outer cape emblem face)
        ];
        push_entity_box_ex(
            out, origin, rot_y, center, cape_rot, half, tint, face_uvs, 3, 0,
        );
    } else {
        let fallback_col = [tint[0] * 0.68, tint[1] * 0.14, tint[2] * 0.16];
        push_entity_box_rot(out, origin, rot_y, center, cape_rot, half, fallback_col);
    }
}

pub fn append_third_person_player_hands(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    yaw: f32,
    crouch: bool,
    held: HeldItemRenderInfo,
    block_quads: Option<&[rc_world::PrebakedModelQuad]>,
    entity_atlas: Option<&EntityAtlasLookup<'_>>,
) {
    let yaw_m = glam::Mat3::from_rotation_y(yaw);
    let crouch_y = if crouch { -0.14_f32 } else { 0.0_f32 };
    // Right hand is -X in local humanoid frame, left hand is +X
    let main_x: f32 = if held.main_hand_left { 0.36 } else { -0.36 };
    let off_x: f32 = -main_x;

    // 1. Main hand item
    if held.occupied {
        let mode = if held.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        if held.is_shield {
            let blk = held.shield_block_blend.clamp(0.0, 1.0);
            let pos = Vec3::new(
                main_x * (1.0 - blk * 0.55),
                0.86 + crouch_y + blk * 0.16,
                0.24 + blk * 0.16,
            );
            let rot = glam::Mat3::from_rotation_y(
                if held.main_hand_left { -0.45 } else { 0.45 } * (1.0 - blk),
            ) * glam::Mat3::from_rotation_x(-0.12 * blk);
            push_vanilla_shield_3d(out, origin, yaw_m, pos, rot, 0.52, entity_atlas);
        } else if let Some(quads) = block_quads.filter(|q| !q.is_empty()) {
            let scale = 0.28_f32;
            let blk_rot = glam::Mat3::from_rotation_y(0.65) * glam::Mat3::from_rotation_x(0.35);
            let anchor = origin + yaw_m * Vec3::new(main_x, 0.72 + crouch_y, 0.24);
            let full_rot = yaw_m * blk_rot;
            for q in quads {
                let wn = (full_rot * Vec3::from_array(q.normal))
                    .normalize_or_zero()
                    .to_array();
                let quad_tint = if q.tint_index.is_some() {
                    held.tint
                } else {
                    [1.0, 1.0, 1.0]
                };
                for &idx in &[0usize, 1, 2, 0, 2, 3] {
                    let lp = q.corners[idx];
                    let centered = Vec3::new(lp[0] - 0.5, lp[1] - 0.5, lp[2] - 0.5) * scale;
                    let wp = anchor + full_rot * centered;
                    out.push(EntityVertex {
                        pos: wp.to_array(),
                        normal: wn,
                        color: quad_tint,
                        uv: q.uvs[idx],
                        tex_mode: mode,
                        tex_id: q.tile_id as u32,
                    });
                }
            }
        } else if held.is_tool {
            let (hand_pos, tp_rot) = match held.ranged_state {
                crate::types::RangedWeaponState::Bow { charge, .. } if charge > 0.02 => (
                    Vec3::new(main_x * 0.72, 1.06 + crouch_y, 0.44),
                    glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2)
                        * glam::Mat3::from_rotation_z(-0.08),
                ),
                crate::types::RangedWeaponState::Crossbow { pulling, charged }
                    if pulling > 0.02 || charged != crate::types::CrossbowProjectile::None =>
                {
                    (
                        Vec3::new(main_x * 0.45, 1.02 + crouch_y, 0.46),
                        glam::Mat3::from_rotation_x(std::f32::consts::FRAC_PI_2),
                    )
                }
                crate::types::RangedWeaponState::Trident { charge, .. } if charge > 0.02 => (
                    Vec3::new(main_x, 1.38 + crouch_y, 0.14),
                    glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2)
                        * glam::Mat3::from_rotation_z(2.45),
                ),
                _ => (
                    Vec3::new(main_x, 0.78 + crouch_y, 0.30),
                    glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2)
                        * glam::Mat3::from_rotation_z(-0.42),
                ),
            };
            for dz in [-0.008_f32, -0.004, 0.0, 0.004, 0.008] {
                let off = tp_rot * Vec3::new(0.0, 0.0, dz);
                push_entity_sprite_slice(
                    out,
                    origin,
                    yaw_m,
                    hand_pos + off,
                    tp_rot,
                    0.24,
                    0.24,
                    held.tint,
                    mode,
                    held.tile_idx,
                );
            }
        } else {
            let blk_rot = glam::Mat3::from_rotation_y(0.65) * glam::Mat3::from_rotation_x(0.35);
            push_entity_box_ex(
                out,
                origin,
                yaw_m,
                Vec3::new(main_x, 0.72 + crouch_y, 0.24),
                blk_rot,
                Vec3::splat(0.145),
                held.tint,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                mode,
                held.tile_idx,
            );
        }
    }

    // 2. Offhand item (shield / torch / tool / block)
    if held.offhand.occupied {
        let oh = held.offhand;
        let mode = if oh.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        if oh.is_shield {
            let blk = held.shield_block_blend.clamp(0.0, 1.0);
            let pos = Vec3::new(
                off_x * (1.0 - blk * 0.55),
                0.86 + crouch_y + blk * 0.16,
                0.24 + blk * 0.16,
            );
            let rot = glam::Mat3::from_rotation_y(
                if held.main_hand_left { 0.45 } else { -0.45 } * (1.0 - blk),
            ) * glam::Mat3::from_rotation_x(-0.12 * blk);
            push_vanilla_shield_3d(out, origin, yaw_m, pos, rot, 0.52, entity_atlas);
        } else if oh.is_tool {
            let tp_rot = glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2)
                * glam::Mat3::from_rotation_z(-0.36);
            for dz in [-0.008_f32, -0.004, 0.0, 0.004, 0.008] {
                let off = tp_rot * Vec3::new(0.0, 0.0, dz);
                push_entity_sprite_slice(
                    out,
                    origin,
                    yaw_m,
                    Vec3::new(off_x, 0.78 + crouch_y, 0.28) + off,
                    tp_rot,
                    0.22,
                    0.22,
                    oh.tint,
                    mode,
                    oh.tile_idx,
                );
            }
        } else {
            let blk_rot = glam::Mat3::from_rotation_y(-0.65) * glam::Mat3::from_rotation_x(0.35);
            push_entity_box_ex(
                out,
                origin,
                yaw_m,
                Vec3::new(off_x, 0.72 + crouch_y, 0.24),
                blk_rot,
                Vec3::splat(0.135),
                oh.tint,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                mode,
                oh.tile_idx,
            );
        }
    }
}

#[cfg(test)]
mod armor_stand_tests {
    use super::*;

    fn sample_armor_stand_info(equipment: [i32; 6]) -> EntityRenderInfo {
        EntityRenderInfo {
            pos: [0.0, 0.0, 0.0],
            yaw: 0.0,
            head_yaw: 0.0,
            head_pitch: 0.0,
            walk_phase: 0.0,
            limb_swing_amount: 0.0,
            entity_type: 5,
            hurt_flash: 0.0,
            death_progress: 0.0,
            swell: 0.0,
            metadata_flags: 0,
            equipment,
            sky_light: 15,
            block_light: 0,
            ground_y: Some(0.0),
            shadow_radius: 0.5,
            skin_seed: 1,
            is_baby: false,
            uuid: [0; 16],
            custom_skin_slim: None,
            has_cape: false,
            speed_xz: 0.0,
            vel_y: 0.0,
            frame_rotation: 0,
            frame_item_tile: 0,
            frame_item_is_map: false,
            frame_item_is_block: false,
            frame_item_enchanted: false,
            frame_item_tint: [1.0, 1.0, 1.0],
            painting_variant: None,
            swing_progress: 0.0,
            skin_layers_mask: 0x7F,
            mob_data_byte: 0,
            mob_bool_flag: false,
            variant_id: 0,
            health: None,
            armor_dye_colors: [None; 4],
        }
    }

    #[test]
    fn armor_stand_supports_6_part_euler_small_no_base_invisible_and_armor() {
        let ent = sample_armor_stand_info([0, 0, 5, 5, 5, 5]); // Full diamond armor
        let default_pose = ArmorStandPose::default();
        let custom_pose = ArmorStandPose {
            head: [25.0, -30.0, 10.0],
            body: [10.0, 15.0, 0.0],
            left_arm: [-45.0, 0.0, -20.0],
            right_arm: [-60.0, 15.0, 20.0],
            left_leg: [15.0, 0.0, -5.0],
            right_leg: [-15.0, 0.0, 5.0],
        };

        // 1. Default vs no_base_plate reduces vertex count by 1 box (36 verts)
        let mut with_base = Vec::new();
        append_armor_stand(
            &mut with_base,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            &ent,
            None,
            ArmorStandFlags::default(),
            &default_pose,
            0.0,
        );
        let mut no_base = Vec::new();
        let nb_flags = ArmorStandFlags {
            no_base_plate: true,
            ..Default::default()
        };
        append_armor_stand(
            &mut no_base,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            &ent,
            None,
            nb_flags,
            &default_pose,
            0.0,
        );
        assert_eq!(with_base.len() - no_base.len(), 36);

        // 2. Small armor stand scales max Y to ~0.5x
        let mut small_v = Vec::new();
        let small_flags = ArmorStandFlags {
            small: true,
            ..Default::default()
        };
        append_armor_stand(
            &mut small_v,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            &ent,
            None,
            small_flags,
            &default_pose,
            0.0,
        );
        let max_y_full = with_base.iter().map(|v| v.pos[1]).fold(0.0f32, f32::max);
        let max_y_small = small_v.iter().map(|v| v.pos[1]).fold(0.0f32, f32::max);
        assert!((max_y_small / max_y_full - 0.5).abs() < 0.05);

        // 3. Invisible hides stand frame/base but still renders equipped armor layers
        let mut invis_v = Vec::new();
        let invis_flags = ArmorStandFlags {
            invisible: true,
            ..Default::default()
        };
        append_armor_stand(
            &mut invis_v,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            &ent,
            None,
            invis_flags,
            &custom_pose,
            0.0,
        );
        assert!(!invis_v.is_empty() && invis_v.len() < with_base.len());

        // 4. Custom 6-part Euler pose rotates equipped armor compared to default pose
        let mut invis_def = Vec::new();
        append_armor_stand(
            &mut invis_def,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            &ent,
            None,
            invis_flags,
            &default_pose,
            0.0,
        );
        assert_eq!(invis_v.len(), invis_def.len());
        let moved = invis_v
            .iter()
            .zip(invis_def.iter())
            .any(|(a, b)| (a.pos[0] - b.pos[0]).abs() > 0.01);
        assert!(
            moved,
            "6-part Euler pose should displace equipped armor vertices"
        );
    }
}
