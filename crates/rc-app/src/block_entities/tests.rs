use super::parsers::{beacon_effect_radius, beacon_pyramid_level};
use super::store::{BeaconState, CampfireState, HopperState};
use super::*;
use glam::Vec3;

#[test]
fn chest_lid_smoothly_opens_and_closes() {
    let mut store = BlockEntityStore::new();
    let mut particles = crate::particles::ParticleStore::new();
    let pos = [2, 14, 3];
    store.register_chest(pos, 0.0);

    for _ in 0..10 {
        store.step(0.05, Vec3::ZERO, Some(pos), &mut particles);
    }
    let open_p = store.chests[&pos].open_progress;
    assert!(open_p > 0.9, "chest lid should open smoothly, got {open_p}");

    for _ in 0..15 {
        store.step(0.05, Vec3::ZERO, None, &mut particles);
    }
    assert!(store.chests[&pos].open_progress < 0.05);
}

#[test]
fn furnace_variants_match_vanilla_smelt_durations() {
    assert_eq!(FurnaceVariant::Furnace.smelt_duration_secs(), 10.0);
    assert_eq!(FurnaceVariant::BlastFurnace.smelt_duration_secs(), 5.0);
    assert_eq!(FurnaceVariant::Smoker.smelt_duration_secs(), 5.0);
}

#[test]
fn hopper_respects_eight_tick_cooldown() {
    let mut hopper = HopperState::new();
    assert!(hopper.step(0.05));
    for _ in 0..7 {
        assert!(!hopper.step(0.05));
    }
    assert!(hopper.step(0.05));
}

#[test]
fn beacon_levels_and_radii_match_vanilla() {
    assert_eq!(beacon_pyramid_level(0), 0);
    assert_eq!(beacon_pyramid_level(8), 0);
    assert_eq!(beacon_pyramid_level(9), 1);
    assert_eq!(beacon_pyramid_level(34), 2);
    assert_eq!(beacon_pyramid_level(83), 3);
    assert_eq!(beacon_pyramid_level(164), 4);
    assert_eq!(beacon_pyramid_level(250), 4);
    assert_eq!(beacon_effect_radius(0), 0.0);
    assert_eq!(beacon_effect_radius(1), 20.0);
    assert_eq!(beacon_effect_radius(2), 30.0);
    assert_eq!(beacon_effect_radius(3), 40.0);
    assert_eq!(beacon_effect_radius(4), 50.0);
}

#[test]
fn campfire_holds_four_items_and_cooks_in_30_seconds() {
    let mut cf = CampfireState::new();
    assert!(cf.add_item("raw_beef", "cooked_beef"));
    assert!(cf.add_item("raw_porkchop", "cooked_porkchop"));
    assert!(cf.add_item("raw_chicken", "cooked_chicken"));
    assert!(cf.add_item("raw_cod", "cooked_cod"));
    assert!(!cf.add_item("potato", "baked_potato"));
    assert!(cf.step(29.0).is_empty());
    let done = cf.step(1.0);
    assert_eq!(
        done,
        vec![
            "cooked_beef",
            "cooked_porkchop",
            "cooked_chicken",
            "cooked_cod"
        ]
    );
    assert!(cf.slots.iter().all(|s| s.is_none()));
}

#[test]
fn block_entity_store_wires_campfire_beacon_hopper_and_spills_on_break() {
    let mut store = BlockEntityStore::new();
    let mut particles = crate::particles::ParticleStore::new();
    store.register_campfire([2, 64, 2]);
    assert!(store.campfire_add_item([2, 64, 2], "raw_beef", "cooked_beef"));
    assert!(store.campfire_add_item([2, 64, 2], "potato", "baked_potato"));
    store.register_hopper([3, 64, 2]);
    assert_eq!(store.register_beacon([0, 64, 0], 164), 4);
    assert_eq!(
        store.player_in_beacon_range(Vec3::new(40.0, 64.0, 0.0)),
        Some(4)
    );
    assert_eq!(
        store.player_in_beacon_range(Vec3::new(60.0, 64.0, 0.0)),
        None
    );

    store.step(15.0, Vec3::ZERO, None, &mut particles);
    assert!(store.completed_campfire_drops.is_empty());
    assert_eq!(store.hopper_transfer_ready, vec![[3, 64, 2]]);
    let spilled = store.remove_at([2, 64, 2]);
    assert_eq!(spilled, vec!["raw_beef", "potato"]);
}

#[test]
fn broken_chest_does_not_respawn_phantom_lid_on_step() {
    let mut store = BlockEntityStore::new();
    let mut particles = crate::particles::ParticleStore::new();
    let pos = [4, 64, 4];
    store.register_chest_ex(pos, 0.0, true);
    store.remove_at(pos);
    store.step(0.5, Vec3::ZERO, Some(pos), &mut particles);
    assert!(!store.chests.contains_key(&pos));
}

#[test]
fn beacon_vertical_range_and_primary_effect_switching_match_vanilla() {
    let mut store = BlockEntityStore::new();
    let pos = [0, 64, 0];
    assert_eq!(store.register_beacon(pos, 164), 4);
    assert!(store.set_beacon_primary_effect(pos, rc_data::items::StatusEffectKind::Haste));
    // Extends upward to world height limit (y=319)
    let high = store.player_beacon_effects(Vec3::new(10.0, 319.0, 0.0));
    assert_eq!(high, vec![(4, rc_data::items::StatusEffectKind::Haste)]);
    // Too far below beacon (y < 64 - 50 = 14) is out of range
    assert!(
        store
            .player_beacon_effects(Vec3::new(0.0, 5.0, 0.0))
            .is_empty()
    );
    // Blast Furnace vs Smoker recipe filtering
    assert!(FurnaceVariant::BlastFurnace.accepts_input("raw_iron"));
    assert!(!FurnaceVariant::BlastFurnace.accepts_input("raw_beef"));
    assert!(FurnaceVariant::Smoker.accepts_input("raw_beef"));
    assert!(!FurnaceVariant::Smoker.accepts_input("raw_iron"));
}

#[test]
fn w31_double_chest_block_event_open_count_and_cubic_ease_out() {
    let mut store = BlockEntityStore::new();
    let mut particles = crate::particles::ParticleStore::new();
    let left_pos = [1, 64, 0];
    let right_pos = [0, 64, 0];
    store.register_chest_typed(
        left_pos,
        rc_mesh::BlockFacing::South,
        ChestVariant::Normal,
        ChestJoin::Left,
    );
    store.register_chest_typed(
        right_pos,
        rc_mesh::BlockFacing::South,
        ChestVariant::Normal,
        ChestJoin::Right,
    );

    // Server BlockEvent action_id=1 on left half propagates open_count=1 to right partner
    store.set_chest_open_count(left_pos, 1);
    assert_eq!(store.chests[&left_pos].open_count, 1);
    assert_eq!(store.chests[&right_pos].open_count, 1);

    // Mid-animation cubic ease-out: eased(t) = 1 - (1 - t)^3 > t for 0 < t < 1
    store.step(0.18, Vec3::ZERO, None, &mut particles);
    let infos = store.render_infos();
    assert_eq!(infos.len(), 2);
    for info in infos {
        if let BlockEntityRenderInfo::ChestLid {
            lid_angle_rad,
            join,
            variant,
            ..
        } = info
        {
            assert_eq!(variant, ChestVariant::Normal);
            assert!(matches!(join, ChestJoin::Left | ChestJoin::Right));
            let linear_angle = store.chests[&left_pos].open_progress * std::f32::consts::FRAC_PI_2;
            assert!(
                lid_angle_rad > linear_angle,
                "cubic ease-out should lead linear progress"
            );
            assert!(lid_angle_rad <= std::f32::consts::FRAC_PI_2);
        }
    }

    // Closing via server open_count=0 smoothly returns both halves to 0°
    store.set_chest_open_count(left_pos, 0);
    for _ in 0..30 {
        store.step(0.05, Vec3::ZERO, None, &mut particles);
    }
    assert!(store.chests[&left_pos].open_progress < 0.01);
    assert!(store.chests[&right_pos].open_progress < 0.01);
}

#[test]
fn w32_bed_shulker_and_enchanting_book_3_block_proximity_and_flip() {
    let mut store = BlockEntityStore::new();
    let mut particles = crate::particles::ParticleStore::new();
    let bed_pos = [2, 64, 2];
    let shulker_pos = [4, 64, 2];
    let tbl_pos = [10, 64, 10];
    store.register_bed(
        bed_pos,
        rc_mesh::BlockFacing::North,
        rc_mesh::BedPart::Head,
        DyeColor::Cyan,
    );
    store.register_shulker_box(
        shulker_pos,
        rc_mesh::BlockFace6::East,
        Some(DyeColor::Purple),
    );
    store.register_enchanting_table(tbl_pos);

    // Open shulker box via BlockEvent viewer count
    store.set_container_open_count(shulker_pos, 1);
    // Player at 5.0 blocks (> 3.0): book stays closed
    store.step(0.5, Vec3::new(15.5, 64.0, 10.5), None, &mut particles);
    assert!(store.enchanting_tables[&tbl_pos].book_open < 0.01);
    assert!(store.shulker_boxes[&shulker_pos].open_progress > 0.9);

    // Player steps within 3.0 blocks: book opens smoothly and eventually triggers a page flip
    for _ in 0..45 {
        store.step(0.1, Vec3::new(12.0, 64.0, 10.5), None, &mut particles);
    }
    assert!(store.enchanting_tables[&tbl_pos].book_open > 0.95);
    assert_eq!(store.render_infos().len(), 3);
}

#[test]
fn chunk_unload_and_distance_culling() {
    let mut store = BlockEntityStore::new();
    store.register_chest([5, 64, 5], 0.0); // chunk (0, 0)
    store.register_chest([20, 64, 5], 0.0); // chunk (1, 0)
    store.set_sign_nbt_text([4, 64, 4], &rc_proto::SignNbtData::default()); // chunk (0, 0)
    store.beacons.insert(
        [0, 64, 0],
        BeaconState {
            level: 1,
            primary_effect: rc_data::items::StatusEffectKind::Speed,
            sky_clear: true,
            beam_color: [1.0, 1.0, 1.0],
        },
    ); // distance test

    let counts = store.chunk_entity_counts();
    assert_eq!(counts.get(&(0, 0)).copied().unwrap_or(0), 3);
    assert_eq!(counts.get(&(1, 0)).copied().unwrap_or(0), 1);

    // Unload chunk (0, 0): removes chest, sign, beacon in (0, 0); keeps chest in (1, 0)
    let removed = store.unload_chunk(0, 0);
    assert!(removed >= 3);
    assert!(!store.chests.contains_key(&[5, 64, 5]));
    assert!(store.chests.contains_key(&[20, 64, 5]));

    // Distance culling thresholds: sign <= 32, chest <= 64, beacon <= 256
    store.set_sign_nbt_text([40, 64, 0], &rc_proto::SignNbtData::default()); // dist 40 > 32
    store.register_chest([50, 64, 0], 0.0); // dist 50 <= 64
    store.register_chest([90, 64, 0], 0.0); // dist 90 > 64
    store.beacons.insert(
        [150, 64, 0],
        BeaconState {
            level: 1,
            primary_effect: rc_data::items::StatusEffectKind::Speed,
            sky_clear: true,
            beam_color: [0.3, 0.9, 1.0],
        },
    ); // dist 150 <= 256
    let culled = store.render_infos_culled([0.0, 64.0, 0.0], None);
    assert!(culled.iter().any(|b| matches!(
        b,
        BlockEntityRenderInfo::Beacon {
            pos: [150, 64, 0],
            ..
        }
    )));
    assert!(culled.iter().any(|b| matches!(
        b,
        BlockEntityRenderInfo::ChestLid {
            pos: [50, 64, 0],
            ..
        }
    )));
    assert!(!culled.iter().any(|b| matches!(
        b,
        BlockEntityRenderInfo::ChestLid {
            pos: [90, 64, 0],
            ..
        }
    )));
    assert!(!culled.iter().any(|b| matches!(
        b,
        BlockEntityRenderInfo::SignPost {
            pos: [40, 64, 0],
            ..
        }
    )));
}

#[test]
fn banner_patterns_queue_shared_banner_and_shield_composite_spec() {
    let mut store = BlockEntityStore::new();
    let red = [0.86, 0.22, 0.20];
    store.register_banner([10, 64, 20], 0.0, red);
    let patterns = vec![
        rc_proto::BannerPatternLayer {
            pattern: "minecraft:straight_cross".to_owned(),
            color: "white".to_owned(),
        },
        rc_proto::BannerPatternLayer {
            pattern: "border".to_owned(),
            color: "black".to_owned(),
        },
    ];
    store.set_banner_patterns([10, 64, 20], patterns.clone());
    let shield_key = store.register_shield_pattern_composite(red, &patterns);
    let drained = store.drain_pending_banner_composites();
    // One entry for initial blank banner + one deduplicated entry shared by patterned banner & shield
    assert_eq!(drained.len(), 2);
    assert_eq!(drained[1].shield_atlas_key, shield_key);
    assert_eq!(
        store
            .banners
            .get(&[10, 64, 20])
            .and_then(|b| b.composite_key.as_deref()),
        Some(drained[1].banner_atlas_key.as_str())
    );
    // Second drain is empty (deduplicated)
    assert!(store.drain_pending_banner_composites().is_empty());
}

#[test]
fn f34_unload_chunk_and_clear_reclaim_all_block_entity_caches() {
    let mut store = BlockEntityStore::new();
    store.register_respawn_anchor([3, 64, 3]); // chunk (0, 0)
    store.register_lightning_rod([4, 64, 4]); // chunk (0, 0)
    store.register_torch([5, 64, 5]); // chunk (0, 0)
    store.register_lit_furnace([6, 64, 6]); // chunk (0, 0)
    store.register_torch([20, 64, 5]); // chunk (1, 0)
    store.active_beacon_pos = Some([2, 64, 2]);
    store.active_furnace_pos = Some([6, 64, 6]);
    store
        .completed_campfire_drops
        .push(([3, 64, 3], "cooked_beef"));
    store.hopper_transfer_ready.push([3, 64, 3]);

    let removed = store.unload_chunk(0, 0);
    assert_eq!(removed, 4);
    assert!(store.respawn_anchors.is_empty());
    assert!(store.lightning_rods.is_empty());
    assert_eq!(store.torches, vec![[20, 64, 5]]);
    assert!(store.lit_furnaces.is_empty());
    assert!(store.completed_campfire_drops.is_empty());
    assert!(store.hopper_transfer_ready.is_empty());
    assert_eq!(store.active_beacon_pos, None);
    assert_eq!(store.active_furnace_pos, None);

    store.register_banner([21, 64, 5], 0.0, [1.0, 1.0, 1.0]);
    store.clear();
    assert!(store.torches.is_empty());
    assert!(store.banners.is_empty());
    assert!(store.drain_pending_banner_composites().is_empty());
}

#[test]
fn command_and_structure_block_nbt_store_backfill_and_unload() {
    let mut store = BlockEntityStore::new();
    let cmd_nbt = rc_proto::CommandBlockNbtData {
        command: "say hello 26.4.1".to_owned(),
        auto: true,
        track_output: false,
        last_output: Some("ok".to_owned()),
        ..Default::default()
    };
    store.set_command_block_nbt([3, 64, 5], &cmd_nbt, 1, true);

    let sb_nbt = rc_proto::StructureBlockNbtData {
        name: "minecraft:village_house".to_owned(),
        pos_x: 1,
        pos_y: 2,
        pos_z: -3,
        size_x: 12,
        size_y: 8,
        size_z: 10,
        rotation: "CLOCKWISE_90".to_owned(),
        mirror: "LEFT_RIGHT".to_owned(),
        mode: "LOAD".to_owned(),
        integrity: 0.75,
        seed: 42_000_007,
        metadata: "meta".to_owned(),
        ignore_entities: false,
        show_air: true,
        show_bounding_box: true,
        strict: true,
        powered: false,
    };
    store.set_structure_block_nbt([4, 64, 6], &sb_nbt);

    let mut modals = crate::ui::vanilla_modals::VanillaModalState::default();
    modals.open_command_block([3, 64, 5], 2, store.command_blocks.get(&[3, 64, 5]));
    assert_eq!(modals.cmd_block_command, "say hello 26.4.1");
    assert_eq!(modals.cmd_block_mode, 1);
    assert!(modals.cmd_block_conditional);
    assert!(modals.cmd_block_always_active);
    assert!(!modals.cmd_block_track_output);
    assert_eq!(modals.cmd_block_last_output.as_deref(), Some("ok"));

    // Opening an unknown command block must not leak previous block's values
    modals.open_command_block([9, 64, 9], 2, None);
    assert!(modals.cmd_block_command.is_empty());
    assert!(!modals.cmd_block_conditional);

    // Structure block backfill preserves seed and strict
    modals.open_structure_block([4, 64, 6], store.structure_blocks.get(&[4, 64, 6]));
    let pkt = modals.build_structure_block_update(1);
    assert_eq!(pkt.name, "minecraft:village_house");
    assert_eq!(pkt.mode, 1);
    assert_eq!(pkt.rotation, 1);
    assert_eq!(pkt.mirror, 1);
    assert_eq!(pkt.offset, [1, 2, -3]);
    assert_eq!(pkt.size, [12, 8, 10]);
    assert_eq!(pkt.seed, 42_000_007);
    assert!(pkt.strict);
    assert!(pkt.show_air);
    assert!(!pkt.ignore_entities);

    // Chunk unload cleans up command_blocks and structure_blocks
    let removed = store.unload_chunk(0, 0);
    assert_eq!(removed, 2);
    assert!(store.command_blocks.is_empty());
    assert!(store.structure_blocks.is_empty());
}

#[test]
fn remove_at_clears_command_and_structure_block_nbt() {
    let mut store = BlockEntityStore::new();
    let pos = [10, 64, -5];
    store.set_command_block_nbt(
        pos,
        &rc_proto::CommandBlockNbtData {
            command: "/say hi".to_owned(),
            auto: true,
            track_output: true,
            last_output: None,
            ..Default::default()
        },
        0,
        false,
    );
    store.set_structure_block_nbt(
        pos,
        &rc_proto::StructureBlockNbtData {
            name: "minecraft:test".to_owned(),
            mode: "SAVE".to_owned(),
            ..Default::default()
        },
    );
    assert!(store.command_blocks.contains_key(&pos));
    assert!(store.structure_blocks.contains_key(&pos));
    store.remove_at(pos);
    assert!(!store.command_blocks.contains_key(&pos));
    assert!(!store.structure_blocks.contains_key(&pos));
}
