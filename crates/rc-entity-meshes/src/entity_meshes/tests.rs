use super::*;
use crate::block_entities::BlockEntityRenderInfo;

#[test]
fn canonical_entity_kinds_map_to_dedicated_archetypes() {
    assert_eq!(
        EntityArchetype::from_kind(EntityKind::Villager),
        EntityArchetype::Villager
    );
    assert_eq!(
        EntityArchetype::from_kind(EntityKind::Witch),
        EntityArchetype::Witch
    );
    assert_eq!(
        EntityArchetype::from_kind(EntityKind::IronGolem),
        EntityArchetype::IronGolem
    );
    assert_eq!(
        EntityArchetype::from_kind(EntityKind::SulfurCube),
        EntityArchetype::SulfurCube
    );
    assert_eq!(
        EntityArchetype::from_kind(EntityKind::Slime),
        EntityArchetype::Slime
    );
    assert_eq!(
        EntityArchetype::from_kind(EntityKind::Player),
        EntityArchetype::Player
    );
}

#[test]
fn painting_catalog_index_by_name_resolves_canonical_assets() {
    assert_eq!(painting_catalog_index_by_name("minecraft:kebab"), Some(0));
    assert_eq!(painting_catalog_index_by_name("painting/kebab"), Some(0));
    assert!(painting_catalog_index_by_name("minecraft:burning_skull").is_some());
    assert!(painting_catalog_index_by_name("dennis").is_some());
    assert_eq!(
        painting_catalog_index_by_name("minecraft:nonexistent_art"),
        None
    );
}

#[test]
fn canonical_entity_type_names_resolve_directly_to_kinds_and_archetypes() {
    assert_eq!(
        EntityArchetype::from_type_name("minecraft:wandering_trader"),
        EntityArchetype::Villager
    );
    assert_eq!(
        EntityKind::from_name("minecraft:wandering_trader"),
        EntityKind::WanderingTrader
    );
    assert_eq!(
        EntityArchetype::from_type_name("minecraft:oak_chest_boat"),
        EntityArchetype::Boat
    );
    assert_eq!(
        EntityArchetype::from_type_name("minecraft:bamboo_raft"),
        EntityArchetype::Boat
    );
    assert_eq!(
        EntityArchetype::from_type_name("minecraft:elder_guardian"),
        EntityArchetype::Guardian
    );
    assert_eq!(EntityKind::from_name("player"), EntityKind::Player);
    assert_eq!(EntityKind::from_name("minecraft:marker"), EntityKind::Unknown);
    assert_eq!(
        EntityArchetype::from_type_name("minecraft:area_effect_cloud"),
        EntityArchetype::Unknown
    );
}

#[test]
fn new_26_4_1_models_and_block_entities_emit_geometry() {
    for (idx, &kind) in [
        EntityKind::Camel,
        EntityKind::DarkOakBoat,
        EntityKind::Ghast,
        EntityKind::IronGolem,
        EntityKind::Item,
        EntityKind::Slime,
        EntityKind::SulfurCube,
        EntityKind::Villager,
        EntityKind::Warden,
        EntityKind::Witch,
        EntityKind::Player,
    ]
    .iter()
    .enumerate()
    {
        let mut verts = Vec::new();
        let ent = EntityRenderInfo {
            pos: [0.0, 64.0, 0.0],
            yaw: 0.5,
            head_yaw: 0.5,
            head_pitch: 0.0,
            walk_phase: 1.0,
            limb_swing_amount: 0.5,
            entity_kind: kind,
            hurt_flash: 0.0,
            death_progress: 0.0,
            swell: 0.0,
            metadata_flags: 0,
            equipment: [0; 6],
            sky_light: 15,
            block_light: 0,
            ground_y: Some(64.0),
            shadow_radius: 0.5,
            skin_seed: idx as u64,
            is_baby: false,
            uuid: [0u8; 16],
            custom_skin_slim: None,
            has_cape: false,
            speed_xz: 0.0,
            vel_y: 0.0,
            frame_rotation: 0,
            frame_item_tile: 0,
            frame_item_is_map: false,
            frame_item_is_block: false,
            frame_item_enchanted: false,
            frame_item_tint: [1.0; 3],
            painting_variant: None,
            swing_progress: 0.0,
            skin_layers_mask: 0x7F,
            mob_data_byte: 0,
            mob_bool_flag: false,
            variant_id: 0,
            health: None,
            armor_dye_colors: [None; 4],
        };
        append_voxel_humanoid(&mut verts, &ent, None);
        assert!(
            verts.len() >= 36,
            "entity kind {kind:?} emitted too few vertices: {}",
            verts.len()
        );
    }

    let mut be_verts = Vec::new();
    append_block_entity(
        &mut be_verts,
        &BlockEntityRenderInfo::ChestLid {
            pos: [1, 64, 2],
            yaw: 0.0,
            lid_angle_rad: 0.4,
            variant: crate::block_entities::ChestVariant::Copper,
            join: crate::block_entities::ChestJoin::Single,
            is_copper: true,
        },
        None,
    );
    let copper_count = be_verts.len();
    assert!(copper_count >= 72);

    append_block_entity(
        &mut be_verts,
        &BlockEntityRenderInfo::Banner {
            pos: [3, 64, 4],
            yaw: 0.0,
            color: [0.8, 0.2, 0.2],
            is_wall: false,
            sway_angle: 0.05,
            patterns: vec![rc_proto::BannerPatternLayer {
                pattern: "minecraft:stripe_center".to_owned(),
                color: "white".to_owned(),
            }],
            composite_atlas_key: None,
        },
        None,
    );
    assert!(be_verts.len() > copper_count);
}

#[test]
fn all_26_4_1_mobs_and_variants_mesh_cleanly() {
    let test_cases: &[(&str, EntityKind, u8, [i32; 6])] = &[
        ("player_default", EntityKind::Player, 0, [0, 0, 0, 0, 0, 0]),
        ("player_diamond_armor", EntityKind::Player, 0, [0, 0, 4, 4, 4, 4]),
        ("player_elytra_gliding", EntityKind::Player, 0x80, [0, 0, 0, 7, 0, 0]),
        ("player_swimming_glowing", EntityKind::Player, 0x50, [0, 0, 0, 0, 0, 0]),
        ("villager", EntityKind::Villager, 0, [0; 6]),
        ("witch", EntityKind::Witch, 0, [0; 6]),
        ("iron_golem_cracked", EntityKind::IronGolem, 0x03, [0; 6]),
        ("copper_golem_oxidized", EntityKind::CopperGolem, 0x01, [0; 6]),
        ("happy_ghast", EntityKind::HappyGhast, 0, [0; 6]),
        ("creaking", EntityKind::Creaking, 0, [0; 6]),
        ("breeze", EntityKind::Breeze, 0, [0; 6]),
        ("warden", EntityKind::Warden, 0, [0; 6]),
        ("sulfur_cube", EntityKind::SulfurCube, 0, [0; 6]),
        ("slime", EntityKind::Slime, 0, [0; 6]),
        ("chicken", EntityKind::Chicken, 0, [0; 6]),
        ("spider", EntityKind::Spider, 0, [0; 6]),
        ("creeper", EntityKind::Creeper, 0, [0; 6]),
        ("pig_warm", EntityKind::Pig, 0x04, [0; 6]),
        ("cow_cold", EntityKind::Cow, 0x08, [0; 6]),
        ("sheep", EntityKind::Sheep, 0, [0; 6]),
        ("zombie", EntityKind::Zombie, 0, [0; 6]),
        ("skeleton", EntityKind::Skeleton, 0, [0; 6]),
        ("bee_angry", EntityKind::Bee, 0x01, [0; 6]),
        ("shulker", EntityKind::Shulker, 0, [0; 6]),
        ("dolphin", EntityKind::Dolphin, 0, [0; 6]),
        ("phantom", EntityKind::Phantom, 0, [0; 6]),
        ("pillager", EntityKind::Pillager, 0, [0; 6]),
        ("ravager", EntityKind::Ravager, 0, [0; 6]),
        ("fox_snow", EntityKind::Fox, 0x04, [0; 6]),
        ("panda", EntityKind::Panda, 0, [0; 6]),
        ("armor_stand_full", EntityKind::ArmorStand, 0, [0, 0, 3, 4, 2, 1]),
        ("enderman", EntityKind::Enderman, 0, [0; 6]),
        ("blaze", EntityKind::Blaze, 0, [0; 6]),
        ("ghast", EntityKind::Ghast, 0, [0; 6]),
        ("ender_dragon", EntityKind::EnderDragon, 0, [0; 6]),
        ("wither", EntityKind::Wither, 0, [0; 6]),
        ("horse", EntityKind::Horse, 0, [0; 6]),
        ("wolf", EntityKind::Wolf, 0, [0; 6]),
        ("ocelot", EntityKind::Ocelot, 0, [0; 6]),
        ("guardian", EntityKind::Guardian, 0, [0; 6]),
        ("rabbit", EntityKind::Rabbit, 0, [0; 6]),
        ("dropped_item", EntityKind::Item, 0, [0; 6]),
    ];
    for (idx, &(name, kind, flags, equip)) in test_cases.iter().enumerate() {
        let mut verts = Vec::new();
        let ent = EntityRenderInfo {
            pos: [0.0, 64.0, 0.0],
            yaw: 0.4,
            head_yaw: 0.2,
            head_pitch: -0.1,
            walk_phase: 1.5,
            limb_swing_amount: 0.6,
            entity_kind: kind,
            hurt_flash: 0.0,
            death_progress: 0.0,
            swell: if kind == EntityKind::Creeper { 0.5 } else { 0.0 },
            metadata_flags: flags,
            equipment: equip,
            sky_light: 15,
            block_light: 0,
            ground_y: Some(64.0),
            shadow_radius: 0.5,
            skin_seed: idx as u64,
            is_baby: false,
            uuid: [0u8; 16],
            custom_skin_slim: None,
            has_cape: false,
            speed_xz: 0.0,
            vel_y: 0.0,
            frame_rotation: 0,
            frame_item_tile: 0,
            frame_item_is_map: false,
            frame_item_is_block: false,
            frame_item_enchanted: false,
            frame_item_tint: [1.0; 3],
            painting_variant: None,
            swing_progress: 0.0,
            skin_layers_mask: 0x7F,
            mob_data_byte: 0,
            mob_bool_flag: false,
            variant_id: 0,
            health: None,
            armor_dye_colors: [None; 4],
        };
        append_voxel_humanoid(&mut verts, &ent, None);
        assert!(
            !verts.is_empty(),
            "Entity {name} ({kind:?}) emitted 0 vertices!"
        );
        assert_eq!(
            verts.len() % 3,
            0,
            "Entity {name} vertex count not multiple of 3"
        );
        for v in &verts {
            assert!(v.pos.iter().all(|c| c.is_finite()), "NaN/Inf pos in {name}");
            assert!(
                v.normal.iter().all(|c| c.is_finite()),
                "NaN/Inf normal in {name}"
            );
            assert!(
                v.color.iter().all(|c| c.is_finite()),
                "NaN/Inf color in {name}"
            );
        }
    }
}

#[test]
fn w23_humanoid_rig_skins_outer_layers_weapons_and_baby() {
    // 1. All 9 modern official default skins resolve deterministically
    let mut seen = std::collections::HashSet::new();
    for seed in 0..9u64 {
        let (primary, _slim) = resolve_default_player_skin(seed);
        seen.insert(primary);
    }
    assert_eq!(seen.len(), 9);
    assert_eq!(resolve_default_player_skin(0).0, "entity/player/wide/steve");
    assert_eq!(resolve_default_player_skin(1).0, "entity/player/slim/alex");
    assert!(resolve_default_player_skin(1).1);

    // 2. Atlas-mapped humanoids emit tex_mode == 3 when EntityTextureAtlas has the key
    let mut rects = HashMap::new();
    for key in [
        "entity/player/wide/steve",
        "entity/zombie/drowned",
        "entity/zombie/drowned_outer_layer",
        "entity/skeleton/wither_skeleton",
        "entity/skeleton/stray",
        "entity/skeleton/stray_overlay",
        "entity/skeleton/bogged",
        "entity/skeleton/bogged_overlay",
        "entity/piglin/piglin",
        "entity/piglin/piglin_brute",
        "entity/piglin/zombified_piglin",
    ] {
        rects.insert(
            key.to_string(),
            EntityAtlasRect {
                px_x: 0,
                px_y: 0,
                px_w: 64,
                px_h: 64,
            },
        );
    }
    let lookup = EntityAtlasLookup {
        rects: &rects,
        width: 2048,
        height: 2048,
    };

    let make_ent = |kind: EntityKind, baby: bool| EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.0,
        head_pitch: 0.0,
        walk_phase: 1.0,
        limb_swing_amount: 0.5,
        entity_kind: kind,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: 0,
        equipment: [0; 6],
        sky_light: 15,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 0,
        is_baby: baby,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 0.0,
        vel_y: 0.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
        swing_progress: 0.0,
        skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
    };

    // Player uses atlas tex_mode == 3 and preserves 12 parts (6 base + 6 overlay = 432 verts)
    let mut player_v = Vec::new();
    append_voxel_humanoid(&mut player_v, &make_ent(EntityKind::Player, false), Some(&lookup));
    assert_eq!(player_v.len(), 12 * 36);
    assert!(player_v.iter().all(|v| v.tex_mode == 3));

    // Drowned has base + outer seaweed layer + 3D trident
    let mut drowned_v = Vec::new();
    append_voxel_humanoid(&mut drowned_v, &make_ent(EntityKind::Drowned, false), Some(&lookup));
    assert!(drowned_v.len() > 12 * 36);

    // Wither skeleton is 1.2x taller than normal skeleton
    let mut skel_v = Vec::new();
    let mut wither_v = Vec::new();
    append_voxel_humanoid(&mut skel_v, &make_ent(EntityKind::Skeleton, false), Some(&lookup));
    append_voxel_humanoid(&mut wither_v, &make_ent(EntityKind::WitherSkeleton, false), Some(&lookup));
    let max_y = |vs: &[EntityVertex]| {
        vs.iter()
            .map(|v| v.pos[1])
            .fold(f32::NEG_INFINITY, f32::max)
    };
    assert!(max_y(&wither_v) > max_y(&skel_v) + 0.30);

    // Baby zombie is shorter than adult zombie
    let mut adult_z = Vec::new();
    let mut baby_z = Vec::new();
    append_voxel_humanoid(&mut adult_z, &make_ent(EntityKind::Zombie, false), Some(&lookup));
    append_voxel_humanoid(&mut baby_z, &make_ent(EntityKind::Zombie, true), Some(&lookup));
    assert!(max_y(&baby_z) < max_y(&adult_z) - 0.50);

    // Piglin & Piglin Brute emit ear + snout geometry
    let mut piglin_v = Vec::new();
    append_voxel_humanoid(&mut piglin_v, &make_ent(EntityKind::Piglin, false), Some(&lookup));
    assert!(piglin_v.len() >= 15 * 36);
}

#[test]
fn w24_custom_mojang_skin_and_dynamic_cape_mesh() {
    let uuid = [0xABu8; 16];
    let mut rects = HashMap::new();
    rects.insert(
        rc_assets::dynamic_skin_atlas_key(uuid),
        EntityAtlasRect {
            px_x: 128,
            px_y: 128,
            px_w: 64,
            px_h: 64,
        },
    );
    rects.insert(
        rc_assets::dynamic_cape_atlas_key(uuid),
        EntityAtlasRect {
            px_x: 256,
            px_y: 128,
            px_w: 64,
            px_h: 32,
        },
    );
    let lookup = EntityAtlasLookup {
        rects: &rects,
        width: 2048,
        height: 2048,
    };
    let ent = EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.0,
        head_pitch: 0.0,
        walk_phase: 2.0,
        limb_swing_amount: 0.8,
        entity_kind: EntityKind::Player,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: 0,
        equipment: [0; 6],
        sky_light: 15,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 0,
        is_baby: false,
        uuid,
        custom_skin_slim: Some(true),
        has_cape: true,
        speed_xz: 5.6,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
            swing_progress: 0.0,
            skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
        vel_y: -3.0,
    };
    let mut verts = Vec::new();
    append_voxel_humanoid(&mut verts, &ent, Some(&lookup));
    // 12 player parts + 1 cape box = 13 * 36 = 468 vertices, all atlas-mapped (tex_mode == 3)
    assert_eq!(verts.len(), 13 * 36);
    assert!(verts.iter().all(|v| v.tex_mode == 3));
}

#[test]
fn w25_textured_armor_layers_leather_overlay_elytra_shield_and_glint() {
    use rc_assets::armor::{ARMOR_ENCHANT_FLAG, EQUIP_ELYTRA_CODE, EQUIP_SHIELD_CODE};

    let mut rects = HashMap::new();
    for key in [
        "entity/player/wide/steve",
        "entity/equipment/humanoid/leather",
        "entity/equipment/humanoid/leather_overlay",
        "entity/equipment/humanoid_leggings/leather",
        "entity/equipment/humanoid_leggings/leather_overlay",
        "entity/equipment/humanoid/diamond",
        "entity/equipment/humanoid_leggings/diamond",
        "entity/equipment/humanoid/netherite",
        "entity/equipment/humanoid/copper",
        "entity/equipment/humanoid/turtle_scute",
        "entity/equipment/wings/elytra",
        "entity/shield/shield_base_nopattern",
    ] {
        rects.insert(
            key.to_string(),
            EntityAtlasRect {
                px_x: 0,
                px_y: 0,
                px_w: 64,
                px_h: 32,
            },
        );
    }
    let lookup = EntityAtlasLookup {
        rects: &rects,
        width: 2048,
        height: 2048,
    };

    // 1. Enchanted full Leather armor + Shield on Player -> emits base + undyed overlay + glint bit 0x10
    let mut leather_ent = EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.0,
        head_pitch: 0.0,
        walk_phase: 1.0,
        limb_swing_amount: 0.4,
        entity_kind: EntityKind::Player,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: 0,
        equipment: [
            0,
            EQUIP_SHIELD_CODE | ARMOR_ENCHANT_FLAG,
            1 | ARMOR_ENCHANT_FLAG,
            1 | ARMOR_ENCHANT_FLAG,
            1 | ARMOR_ENCHANT_FLAG,
            1 | ARMOR_ENCHANT_FLAG,
        ],
        sky_light: 15,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 0,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 4.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
            swing_progress: 0.0,
            skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
        vel_y: 0.0,
    };
    let mut verts = Vec::new();
    append_voxel_humanoid(&mut verts, &leather_ent, Some(&lookup));
    let glint_count = verts.iter().filter(|v| (v.tex_mode & 0x10) != 0).count();
    assert!(
        glint_count > 10 * 36,
        "expected enchanted armor + leather overlay + shield glint vertices, got {glint_count}"
    );
    assert!(verts.iter().all(|v| (v.tex_mode & 0x0F) == 3));

    // 2. Elytra spreads wider when gliding than standing
    leather_ent.equipment = [0, 0, 0, EQUIP_ELYTRA_CODE, 0, 0];
    let mut stand_v = Vec::new();
    append_voxel_humanoid(&mut stand_v, &leather_ent, Some(&lookup));
    leather_ent.metadata_flags = 0x80; // is_gliding
    leather_ent.speed_xz = 12.0;
    let mut glide_v = Vec::new();
    append_voxel_humanoid(&mut glide_v, &leather_ent, Some(&lookup));
    let max_abs_x = |vs: &[EntityVertex]| vs.iter().map(|v| v.pos[0].abs()).fold(0.0f32, f32::max);
    assert!(max_abs_x(&glide_v) > max_abs_x(&stand_v) + 0.15);

    // 3. Armor stand renders real textured armor layers (tex_mode == 3)
    let mut stand_ent = leather_ent;
    stand_ent.entity_kind = EntityKind::ArmorStand;
    stand_ent.metadata_flags = 0;
    stand_ent.equipment = [0, 0, 9, 4, 4, 6]; // Turtle helmet, Diamond chest/legs, Netherite boots
    let mut as_verts = Vec::new();
    append_voxel_humanoid(&mut as_verts, &stand_ent, Some(&lookup));
    assert!(as_verts.iter().any(|v| (v.tex_mode & 0x0F) == 3));
}

#[test]
fn w26_villager_layers_witch_illagers_and_ravager_meshes() {
    let mut rects = HashMap::new();
    for key in [
        "entity/villager/villager",
        "entity/villager/type/plains",
        "entity/villager/profession/farmer",
        "entity/wandering_trader/wandering_trader",
        "entity/witch/witch",
        "entity/illager/pillager",
        "entity/illager/vindicator",
        "entity/illager/evoker",
        "entity/illager/ravager",
    ] {
        rects.insert(
            key.to_string(),
            EntityAtlasRect {
                px_x: 0,
                px_y: 0,
                px_w: 64,
                px_h: 64,
            },
        );
    }
    let lookup = EntityAtlasLookup {
        rects: &rects,
        width: 2048,
        height: 2048,
    };
    let make = |kind: EntityKind, flags: u8, amp: f32| EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.1,
        head_pitch: 0.0,
        walk_phase: 1.5,
        limb_swing_amount: amp,
        entity_kind: kind,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: flags,
        equipment: [0; 6],
        sky_light: 15,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 0,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 0.0,
        vel_y: 0.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
        swing_progress: 0.0,
        skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
    };

    // Villager emits base + biome + profession layers (3 layers all tex_mode == 3)
    let mut vil = Vec::new();
    append_voxel_humanoid(&mut vil, &make(EntityKind::Villager, 0, 0.3), Some(&lookup));
    assert!(vil.len() >= 24 * 36);
    assert!(vil.iter().all(|v| v.tex_mode == 3));

    // Witch emits 4-tier hat + wart + crossed arms
    let mut witch = Vec::new();
    append_voxel_humanoid(&mut witch, &make(EntityKind::Witch, 0, 0.2), Some(&lookup));
    assert!(witch.len() >= 14 * 36);
    assert!(witch.iter().all(|v| v.tex_mode == 3));

    // Pillager, Vindicator (attacking axe), Evoker (casting), Ravager
    for (kind, flags, amp) in [
        (EntityKind::Pillager, 0, 0.4),
        (EntityKind::Vindicator, 0x01, 0.6),
        (EntityKind::Evoker, 0x01, 0.2),
        (EntityKind::Ravager, 0, 0.5),
    ] {
        let mut v = Vec::new();
        append_voxel_humanoid(&mut v, &make(kind, flags, amp), Some(&lookup));
        assert!(v.len() >= 8 * 36, "illager/ravager {kind:?} too few verts");
        assert!(v.iter().any(|vt| vt.tex_mode == 3));
    }
}

#[test]
fn w27_farm_and_wild_animals_uv_rigs_sheep_dye_mooshroom_and_saddle() {
    let mut rects = HashMap::new();
    for key in [
        "entity/cow/cow_temperate",
        "entity/cow/mooshroom_red",
        "entity/pig/pig_temperate",
        "entity/equipment/pig_saddle/saddle",
        "entity/sheep/sheep",
        "entity/sheep/sheep_wool",
        "entity/chicken/chicken_temperate",
        "entity/wolf/wolf",
        "entity/wolf/wolf_tame",
        "entity/wolf/wolf_collar",
        "entity/cat/cat_tabby",
        "entity/fox/fox",
        "entity/panda/panda",
        "entity/rabbit/rabbit_brown",
        "entity/horse/horse_chestnut",
    ] {
        rects.insert(
            key.to_string(),
            EntityAtlasRect {
                px_x: 0,
                px_y: 0,
                px_w: 64,
                px_h: 32,
            },
        );
    }
    let lookup = EntityAtlasLookup {
        rects: &rects,
        width: 2048,
        height: 2048,
    };
    let make = |kind: EntityKind, flags: u8, vel_y: f32| EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.1,
        head_pitch: 0.0,
        walk_phase: 1.8,
        limb_swing_amount: 0.5,
        entity_kind: kind,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: flags,
        equipment: [0; 6],
        sky_light: 15,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 0,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 2.0,
        vel_y,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
        swing_progress: 0.0,
        skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
    };

    // 1. Sheep: dyed wool emits inner + outer fur; sheared (mob_data_byte 0x10) hides fur layer
    let mut wool_sheep = Vec::new();
    let mut sheared_sheep = Vec::new();
    let mut red_sheep_ent = make(EntityKind::Sheep, 0, 0.0);
    red_sheep_ent.mob_data_byte = 0x0E; // Red wool
    let mut sheared_sheep_ent = make(EntityKind::Sheep, 0, 0.0);
    sheared_sheep_ent.mob_data_byte = 0x1E; // Sheared
    append_voxel_humanoid(&mut wool_sheep, &red_sheep_ent, Some(&lookup));
    append_voxel_humanoid(&mut sheared_sheep, &sheared_sheep_ent, Some(&lookup));
    assert!(wool_sheep.len() > sheared_sheep.len() && sheared_sheep.len() >= 6 * 36);
    assert!(wool_sheep.iter().all(|v| v.tex_mode == 3));

    // 2. Saddled pig emits extra saddle layer vs unsaddled pig
    let mut pig_plain = Vec::new();
    let mut pig_saddle = Vec::new();
    let mut saddled_pig_ent = make(EntityKind::Pig, 0, 0.0);
    saddled_pig_ent.mob_bool_flag = true;
    append_voxel_humanoid(&mut pig_plain, &make(EntityKind::Pig, 0, 0.0), Some(&lookup));
    append_voxel_humanoid(&mut pig_saddle, &saddled_pig_ent, Some(&lookup));
    assert!(pig_saddle.len() > pig_plain.len());

    // 3. Mooshroom emits back mushrooms in addition to cow rig
    let mut cow_v = Vec::new();
    let mut moosh_v = Vec::new();
    append_voxel_humanoid(&mut cow_v, &make(EntityKind::Cow, 0, 0.0), Some(&lookup));
    append_voxel_humanoid(&mut moosh_v, &make(EntityKind::Mooshroom, 0, 0.0), Some(&lookup));
    assert!(moosh_v.len() > cow_v.len());

    // 4. Chicken, Tamed Wolf, Cat, Fox, Panda, Rabbit, Horse all emit atlas-mapped tex_mode == 3
    for &(kind, flags, vy) in &[
        (EntityKind::Chicken, 0u8, -4.0f32),
        (EntityKind::Wolf, 0x04, 0.0),
        (EntityKind::Cat, 0, 0.0),
        (EntityKind::Fox, 0, 0.0),
        (EntityKind::Panda, 0, 0.0),
        (EntityKind::Rabbit, 0, 0.0),
        (EntityKind::Horse, 0, 0.0),
    ] {
        let mut v = Vec::new();
        append_voxel_humanoid(&mut v, &make(kind, flags, vy), Some(&lookup));
        assert!(v.len() >= 6 * 36, "animal {kind:?} too few vertices");
        assert!(
            v.iter().all(|vt| vt.tex_mode == 3),
            "animal {kind:?} expected tex_mode 3"
        );
    }
}

#[test]
fn w28_iconic_mobs_emissive_eyes_charged_creeper_slime_and_golems() {
    let mut rects = std::collections::HashMap::new();
    for (i, k) in [
        "entity/creeper/creeper",
        "entity/creeper/creeper_armor",
        "entity/spider/spider",
        "entity/spider/spider_eyes",
        "entity/enderman/enderman",
        "entity/enderman/enderman_eyes",
        "entity/slime/slime",
        "entity/slime/magmacube",
        "entity/iron_golem/iron_golem",
        "entity/iron_golem/iron_golem_crackiness_high",
        "entity/copper_golem/copper_golem_oxidized",
        "entity/copper_golem/copper_golem_eyes_oxidized",
        "entity/ghast/ghast",
        "entity/ghast/happy_ghast",
        "entity/equipment/happy_ghast_body/blue_harness",
        "entity/blaze/blaze",
    ]
    .iter()
    .enumerate()
    {
        rects.insert(
            (*k).to_string(),
            rc_assets::EntityAtlasRect {
                px_x: (i as u32 % 8) * 128,
                px_y: (i as u32 / 8) * 128,
                px_w: 64,
                px_h: 64,
            },
        );
    }
    let lookup = EntityAtlasLookup {
        rects: &rects,
        width: 2048,
        height: 2048,
    };
    let make = |kind: EntityKind, flags: u8, swell: f32| EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.0,
        head_pitch: 0.0,
        walk_phase: 1.5,
        limb_swing_amount: 0.8,
        entity_kind: kind,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell,
        metadata_flags: flags,
        equipment: [0; 6],
        sky_light: 0,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 0,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 2.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
        swing_progress: 0.0,
        skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
        vel_y: 0.0,
    };

    // 1. Charged Creeper emits base (mode 3) + scrolling electric aura (mode 7)
    let mut creeper_v = Vec::new();
    let mut charged_creeper = make(EntityKind::Creeper, 0, 0.4);
    charged_creeper.mob_bool_flag = true;
    append_voxel_humanoid(&mut creeper_v, &charged_creeper, Some(&lookup));
    assert!(creeper_v.iter().any(|v| (v.tex_mode & 0x0F) == 3));
    assert!(creeper_v.iter().any(|v| (v.tex_mode & 0x0F) == 7));

    // 2. Spider & Enderman emit emissive eyes (mode 5) alongside base carapace/body (mode 3)
    for kind in [EntityKind::Spider, EntityKind::Enderman] {
        let mut v = Vec::new();
        append_voxel_humanoid(&mut v, &make(kind, 0x04, 0.0), Some(&lookup));
        assert!(v.iter().any(|vt| (vt.tex_mode & 0x0F) == 3));
        assert!(v.iter().any(|vt| (vt.tex_mode & 0x0F) == 5));
    }

    // 3. Slime emits opaque core (mode 3) + translucent outer gel (mode 3 | 0x80)
    let mut slime_v = Vec::new();
    append_voxel_humanoid(&mut slime_v, &make(EntityKind::Slime, 0, 0.0), Some(&lookup));
    assert!(slime_v.iter().any(|v| v.tex_mode == 3));
    assert!(slime_v.iter().any(|v| v.tex_mode == (3 | 0x80)));

    // 4. Magma Cube emits emissive inner core (mode 5) + 8 slices (mode 3)
    let mut magma_v = Vec::new();
    append_voxel_humanoid(&mut magma_v, &make(EntityKind::MagmaCube, 0, 0.0), Some(&lookup));
    assert!(magma_v.iter().any(|v| v.tex_mode == 5));
    assert!(magma_v.iter().any(|v| v.tex_mode == 3));

    // 5. Iron Golem (crack stage 3 from HP < 25%), Copper Golem (oxidized + eyes), Ghast, Happy Ghast (+harness), Blaze (fullbright mode 5)
    let mut ig_v = Vec::new();
    let mut ig_ent = make(EntityKind::IronGolem, 0, 0.0);
    ig_ent.health = Some(20.0);
    append_voxel_humanoid(&mut ig_v, &ig_ent, Some(&lookup));
    assert!(ig_v.len() >= 16 * 36);
    let mut cg_v = Vec::new();
    let mut cg_ent = make(EntityKind::CopperGolem, 0, 0.0);
    cg_ent.variant_id = 3;
    append_voxel_humanoid(&mut cg_v, &cg_ent, Some(&lookup));
    assert!(cg_v.iter().any(|v| v.tex_mode == 5));
    let mut ghast_v = Vec::new();
    append_voxel_humanoid(&mut ghast_v, &make(EntityKind::Ghast, 0, 0.0), Some(&lookup));
    assert_eq!(ghast_v.len(), 10 * 36); // 1 body + 9 tentacles
    let mut hg_v = Vec::new();
    let mut hg_ent = make(EntityKind::HappyGhast, 0, 0.0);
    hg_ent.mob_bool_flag = true;
    append_voxel_humanoid(&mut hg_v, &hg_ent, Some(&lookup));
    assert!(hg_v.len() > ghast_v.len());
    let mut blaze_v = Vec::new();
    append_voxel_humanoid(&mut blaze_v, &make(EntityKind::Blaze, 0, 0.0), Some(&lookup));
    assert_eq!(blaze_v.len(), 13 * 36); // 1 head + 12 rods
    assert!(blaze_v.iter().all(|v| v.tex_mode == 5));
}

#[test]
fn w29_modern_mobs_and_bosses_emissive_and_articulated_rigs() {
    let mut rects = std::collections::HashMap::new();
    for (i, k) in [
        "entity/warden/warden",
        "entity/warden/warden_bioluminescent_layer",
        "entity/warden/warden_pulsating_spots_1",
        "entity/warden/warden_pulsating_spots_2",
        "entity/warden/warden_heart",
        "entity/breeze/breeze",
        "entity/breeze/breeze_eyes",
        "entity/breeze/breeze_wind",
        "entity/creaking/creaking",
        "entity/creaking/creaking_eyes",
        "entity/shulker/shulker",
        "entity/guardian/guardian",
        "entity/phantom/phantom",
        "entity/phantom/phantom_eyes",
        "entity/bee/bee",
        "entity/enderdragon/dragon",
        "entity/enderdragon/dragon_eyes",
        "entity/wither/wither",
    ]
    .iter()
    .enumerate()
    {
        rects.insert(
            (*k).to_string(),
            rc_assets::EntityAtlasRect {
                px_x: (i as u32 % 8) * 128,
                px_y: (i as u32 / 8) * 128,
                px_w: 64,
                px_h: 64,
            },
        );
    }
    let lookup = EntityAtlasLookup {
        rects: &rects,
        width: 2048,
        height: 2048,
    };
    let make = |kind: EntityKind| EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.2,
        head_pitch: 0.1,
        walk_phase: 2.0,
        limb_swing_amount: 0.8,
        entity_kind: kind,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: 0,
        equipment: [0; 6],
        sky_light: 0,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 0,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 2.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
        swing_progress: 0.0,
        skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
        vel_y: 0.0,
    };

    // 1. Warden: base (mode 3) + bioluminescent (mode 5) + pulsating spots/heart (mode 5 | 0x80)
    let mut warden_v = Vec::new();
    append_voxel_humanoid(&mut warden_v, &make(EntityKind::Warden), Some(&lookup));
    assert!(warden_v.iter().any(|v| v.tex_mode == 3));
    assert!(warden_v.iter().any(|v| v.tex_mode == 5));
    assert!(warden_v.iter().any(|v| v.tex_mode == (5 | 0x80)));

    // 2. Breeze: body (mode 3) + emissive eyes (mode 5) + counter-rotating wind rings (mode 7 | 0x80)
    let mut breeze_v = Vec::new();
    append_voxel_humanoid(&mut breeze_v, &make(EntityKind::Breeze), Some(&lookup));
    assert!(breeze_v.iter().any(|v| v.tex_mode == 3));
    assert!(breeze_v.iter().any(|v| v.tex_mode == 5));
    assert!(breeze_v.iter().any(|v| v.tex_mode == (7 | 0x80)));

    // 3. Creaking, Phantom, Ender Dragon: base (mode 3) + emissive eyes (mode 5)
    for kind in [EntityKind::Creaking, EntityKind::Phantom, EntityKind::EnderDragon] {
        let mut v = Vec::new();
        append_voxel_humanoid(&mut v, &make(kind), Some(&lookup));
        assert!(
            v.iter().any(|vt| vt.tex_mode == 3),
            "{kind:?} missing base"
        );
        assert!(
            v.iter().any(|vt| vt.tex_mode == 5),
            "{kind:?} missing emissive eyes"
        );
    }

    // 4. Bee: opaque body (mode 3) + translucent rapid-buzzing wings (mode 3 | 0x80)
    let mut bee_v = Vec::new();
    append_voxel_humanoid(&mut bee_v, &make(EntityKind::Bee), Some(&lookup));
    assert!(bee_v.iter().any(|v| v.tex_mode == 3));
    assert!(bee_v.iter().any(|v| v.tex_mode == (3 | 0x80)));

    // 5. Shulker, Guardian (12 spines + 3-seg tail + body + eye = 17 boxes), Wither (3 heads + spine + ribs)
    let mut shulker_v = Vec::new();
    append_voxel_humanoid(&mut shulker_v, &make(EntityKind::Shulker), Some(&lookup));
    assert_eq!(shulker_v.len(), 3 * 36);
    let mut guard_v = Vec::new();
    append_voxel_humanoid(&mut guard_v, &make(EntityKind::Guardian), Some(&lookup));
    assert_eq!(guard_v.len(), 17 * 36);
    let mut wither_v = Vec::new();
    append_voxel_humanoid(&mut wither_v, &make(EntityKind::Wither), Some(&lookup));
    assert_eq!(wither_v.len(), 9 * 36);
}

#[test]
fn w30_translucent_partition_and_frustum_sphere_culling() {
    let mut rects = std::collections::HashMap::new();
    for (i, k) in [
        "entity/slime/slime",
        "entity/creeper/creeper",
        "entity/creeper/creeper_armor",
        "entity/breeze/breeze",
        "entity/breeze/breeze_wind",
    ]
    .iter()
    .enumerate()
    {
        rects.insert(
            (*k).to_string(),
            rc_assets::EntityAtlasRect {
                px_x: (i as u32) * 128,
                px_y: 0,
                px_w: 64,
                px_h: 64,
            },
        );
    }
    let lookup = EntityAtlasLookup {
        rects: &rects,
        width: 2048,
        height: 2048,
    };
    let slime_info = EntityRenderInfo {
        pos: [0.0, 64.0, -10.0],
        yaw: 0.0,
        head_yaw: 0.0,
        head_pitch: 0.0,
        walk_phase: 1.0,
        limb_swing_amount: 0.5,
        entity_kind: EntityKind::Slime,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: 0,
        equipment: [0; 6],
        sky_light: 15,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 0,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 0.0,
        vel_y: 0.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
            swing_progress: 0.0,
            skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
    };
    let mut raw = Vec::new();
    append_voxel_humanoid(&mut raw, &slime_info, Some(&lookup));
    let mut opaque = Vec::new();
    let mut trans = Vec::new();
    partition_entity_vertices(&raw, &mut opaque, &mut trans);
    assert!(!opaque.is_empty(), "Slime inner core/eyes must stay opaque");
    assert!(
        !trans.is_empty(),
        "Slime outer gel must route to translucent pass"
    );
    assert_eq!(opaque.len() + trans.len(), raw.len());

    // Giant Ender Dragon & Ghast bounding sphere headroom + frustum culling
    let (_, dragon_r) = entity_cull_bounding_sphere(EntityKind::EnderDragon, [0.0, 70.0, 0.0]);
    let (_, ghast_r) = entity_cull_bounding_sphere(EntityKind::Ghast, [0.0, 70.0, 0.0]);
    let (_, zombie_r) = entity_cull_bounding_sphere(EntityKind::Zombie, [0.0, 70.0, 0.0]);
    assert!(dragon_r >= 10.0 && ghast_r >= 5.0 && zombie_r >= 2.0);

    let view = glam::Mat4::look_at_rh(glam::Vec3::ZERO, glam::Vec3::NEG_Z, glam::Vec3::Y);
    let proj = glam::Mat4::perspective_rh(70.0_f32.to_radians(), 16.0 / 9.0, 0.1, 200.0);
    let frustum = rc_mesh::frustum::FrustumPlanes::from_view_proj((proj * view).to_cols_array_2d());
    assert!(frustum.intersects_sphere([0.0, 0.0, -20.0], 2.2));
    assert!(!frustum.intersects_sphere([0.0, 0.0, 25.0], 2.2)); // behind camera
    // Dragon slightly behind near plane is still kept thanks to large 11.5m radius
    assert!(frustum.intersects_sphere([0.0, 0.0, 5.0], dragon_r));
}

#[test]
fn glowing_outline_hull_inverts_winding_and_uses_team_color() {
    let mut body = Vec::new();
    push_entity_box(
        &mut body,
        Vec3::new(0.0, 64.0, 0.0),
        glam::Mat3::IDENTITY,
        Vec3::ZERO,
        Vec3::splat(0.5),
        0.0,
        [1.0, 1.0, 1.0],
    );
    // Append a translucent contact-shadow triangle that must be excluded from the outline hull.
    body.push(EntityVertex {
        pos: [0.0, 63.0, 0.0],
        normal: [0.0, 1.0, 0.0],
        color: [0.5, 0.5, 0.5],
        uv: [0.0, 0.0],
        tex_mode: 6,
        tex_id: 0,
    });
    body.push(EntityVertex {
        pos: [1.0, 63.0, 0.0],
        normal: [0.0, 1.0, 0.0],
        color: [0.5, 0.5, 0.5],
        uv: [1.0, 0.0],
        tex_mode: 6,
        tex_id: 0,
    });
    body.push(EntityVertex {
        pos: [0.0, 63.0, 1.0],
        normal: [0.0, 1.0, 0.0],
        color: [0.5, 0.5, 0.5],
        uv: [0.0, 1.0],
        tex_mode: 6,
        tex_id: 0,
    });
    let team_red = [1.0, 85.0 / 255.0, 85.0 / 255.0];
    let mut hull = Vec::new();
    append_glowing_outline_hull(&body, &mut hull, team_red);
    assert_eq!(
        hull.len(),
        36,
        "only the 12 opaque box triangles should emit hull vertices"
    );
    for v in &hull {
        assert_eq!(v.tex_mode & 0x0F, ENTITY_TEX_MODE_GLOW_OUTLINE);
        assert_eq!(v.color, team_red);
        let n = Vec3::from_array(v.normal);
        assert!(
            (n.length() - 1.0).abs() < 1e-3,
            "averaged corner normal must be unit length"
        );
    }
    // First triangle winding must be flipped relative to body[0..3].
    assert_eq!(hull[0].pos, body[0].pos);
    assert_eq!(hull[1].pos, body[2].pos);
    assert_eq!(hull[2].pos, body[1].pos);
}

#[test]
fn burning_entity_emits_3d_emissive_fire_quads() {
    let mut ent = EntityRenderInfo {
        pos: [2.0, 64.0, 2.0],
        yaw: 0.0,
        head_yaw: 0.0,
        head_pitch: 0.0,
        walk_phase: 0.0,
        limb_swing_amount: 0.0,
        entity_kind: EntityKind::Zombie,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: 0x00,
        equipment: [0; 6],
        sky_light: 15,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 1,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 0.0,
        vel_y: 0.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
        swing_progress: 0.0,
        skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
    };
    let mut verts = Vec::new();
    append_burning_entity_fire_overlay(&mut verts, &ent, Vec3::new(2.0, 65.5, 6.0), [42, 43], 0.5);
    assert!(verts.is_empty(), "non-burning entity must emit zero fire quads");

    ent.metadata_flags = 0x01;
    append_burning_entity_fire_overlay(&mut verts, &ent, Vec3::new(2.0, 65.5, 6.0), [42, 43], 0.5);
    assert!(!verts.is_empty(), "burning entity must emit 3D fire quads");
    assert!(
        verts.iter().all(|v| (v.tex_mode & 0x20) != 0 && (v.tex_id == 42 || v.tex_id == 43)),
        "burning fire quads must be emissive and use fire_0/fire_1 atlas tiles"
    );
}

#[test]
fn remote_entity_arm_swing_modulates_humanoid_arm_vertices() {
    let make = |swing: f32| EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.0,
        head_pitch: 0.0,
        walk_phase: 0.0,
        limb_swing_amount: 0.0,
        entity_kind: EntityKind::Player,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: 0,
        equipment: [0; 6],
        sky_light: 15,
        block_light: 0,
        ground_y: Some(64.0),
        shadow_radius: 0.5,
        skin_seed: 42,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: false,
        speed_xz: 0.0,
        vel_y: 0.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
        swing_progress: swing,
        skin_layers_mask: 0x7F,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
    };
    let mut idle_v = Vec::new();
    let mut swing_v = Vec::new();
    append_voxel_humanoid(&mut idle_v, &make(0.0), None);
    append_voxel_humanoid(&mut swing_v, &make(0.5), None);
    assert_eq!(idle_v.len(), swing_v.len());
    let moved = idle_v
        .iter()
        .zip(swing_v.iter())
        .filter(|(a, b)| {
            (a.pos[0] - b.pos[0]).abs()
                + (a.pos[1] - b.pos[1]).abs()
                + (a.pos[2] - b.pos[2]).abs()
                > 0.02
        })
        .count();
    assert!(moved > 0, "swing_progress=0.5 must move humanoid arm vertices");
}

#[test]
fn v12_player_skin_layers_mask_gates_overlays_and_cape() {
    let make_player = |mask: u8| EntityRenderInfo {
        pos: [0.0, 64.0, 0.0],
        yaw: 0.0,
        head_yaw: 0.0,
        head_pitch: 0.0,
        walk_phase: 0.0,
        limb_swing_amount: 0.0,
        entity_kind: EntityKind::Player,
        hurt_flash: 0.0,
        death_progress: 0.0,
        swell: 0.0,
        metadata_flags: 0,
        equipment: [0; 6],
        sky_light: 15,
        block_light: 0,
        ground_y: None,
        shadow_radius: 0.5,
        skin_seed: 1,
        is_baby: false,
        uuid: [0u8; 16],
        custom_skin_slim: None,
        has_cape: true,
        speed_xz: 0.0,
        vel_y: 0.0,
        frame_rotation: 0,
        frame_item_tile: 0,
        frame_item_is_map: false,
        frame_item_is_block: false,
        frame_item_enchanted: false,
        frame_item_tint: [1.0; 3],
        painting_variant: None,
        swing_progress: 0.0,
        skin_layers_mask: mask,
        mob_data_byte: 0,
        mob_bool_flag: false,
        variant_id: 0,
        health: None,
        armor_dye_colors: [None; 4],
    };
    let mut full = Vec::new();
    append_voxel_humanoid(&mut full, &make_player(0x7F), None);
    let mut bare = Vec::new();
    append_voxel_humanoid(&mut bare, &make_player(0x00), None);
    assert!(
        full.len() > bare.len(),
        "disabling all skin layers + cape must omit overlay & cape vertices ({} vs {})",
        full.len(),
        bare.len()
    );
}
