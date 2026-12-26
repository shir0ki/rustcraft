//! Vanilla 1:1 physics parity test suite for `rc-sim` (F43 / v123):
//! 1. Gravity recurrence (`0.08` / tick^2, `0.98` vertical drag, `-3.92` terminal velocity, Slow Falling)
//! 2. Jump peak height (`~1.2522` blocks for base `0.42` impulse + Jump Boost scaling)
//! 3. Sneak ledge guard (prevents falling off straight & diagonal edges vs un-sneaked fall)
//! 4. Ice & Blue Ice slipperiness (`0.6` vs `0.98` vs `0.989`) and post-release coasting distance
//! 5. `0.6`-block step height (climbs `0.5` bottom slab without jumping, blocked by `0.75`/`1.0`, respects attribute)

use rc_sim::vanilla_physics::block_slipperiness;
use rc_sim::{MoveInput, PLAYER_HALF_WIDTH, PlayerState, Vec3};
use rc_world::{BlockRegistry, BlockStateId, World};

fn build_physics_registry() -> BlockRegistry {
    const SAMPLE_BLOCKS_JSON: &str = r#"{
        "minecraft:air": {
            "states": [{ "id": 0, "default": true }]
        },
        "minecraft:stone": {
            "states": [{ "id": 1, "default": true }]
        },
        "minecraft:ice": {
            "states": [{ "id": 2, "default": true }]
        },
        "minecraft:blue_ice": {
            "states": [{ "id": 3, "default": true }]
        },
        "minecraft:oak_slab": {
            "states": [
                { "id": 4, "default": true, "properties": { "type": "bottom", "waterlogged": "false" } }
            ]
        },
        "minecraft:enchanting_table": {
            "states": [{ "id": 5, "default": true }]
        }
    }"#;
    BlockRegistry::from_vanilla_blocks_json(SAMPLE_BLOCKS_JSON, |_| Some(1))
        .expect("parse physics test blocks.json")
}

const STONE: BlockStateId = BlockStateId(1);
const ICE: BlockStateId = BlockStateId(2);
const BLUE_ICE: BlockStateId = BlockStateId(3);
const OAK_SLAB_BOTTOM: BlockStateId = BlockStateId(4);
const ENCHANTING_TABLE: BlockStateId = BlockStateId(5);

fn build_flat_strip(
    block: BlockStateId,
    x_range: std::ops::RangeInclusive<i32>,
    z_range: std::ops::RangeInclusive<i32>,
    y: i32,
) -> World {
    let mut world = World::new();
    for x in x_range {
        for z in z_range.clone() {
            world.set_block(x, y, z, block);
        }
    }
    world
}

// ---------------------------------------------------------------------------
// 1. Gravity Recurrence & Terminal Velocity
// ---------------------------------------------------------------------------

#[test]
fn gravity_freefall_matches_vanilla_recurrence() {
    let reg = build_physics_registry();
    let world = World::new(); // empty void

    let mut player = PlayerState::spawn_at(Vec3::new(0.5, 1000.0, 0.5));
    let idle = MoveInput::default();

    // Verify exact Vanilla vertical velocity recurrence over the first 20 ticks:
    // Each tick in air: vy <- (vy - 0.08) * 0.98 (after or before integration, terminal = -3.92).
    let mut expected_vy = 0.0f64;
    for tick in 1..=20 {
        player.tick(&world, &reg, idle);
        expected_vy = (expected_vy - 0.08) * 0.98;
        assert!(
            (player.vel.y - expected_vy).abs() < 1e-6,
            "tick {tick}: vel.y={} != expected {}",
            player.vel.y,
            expected_vy
        );
        assert!(!player.on_ground);
    }

    // Run to terminal velocity: -0.08 * 0.98 / (1.0 - 0.98) = -3.92 blocks/tick
    for _ in 0..300 {
        player.tick(&world, &reg, idle);
    }
    assert!(
        (player.vel.y - (-3.92)).abs() < 0.01,
        "terminal velocity should converge to -3.92, got {}",
        player.vel.y
    );

    // Slow Falling reduces falling gravity to 0.01 and caps downward speed
    let mut slow_player = PlayerState::spawn_at(Vec3::new(0.5, 500.0, 0.5));
    slow_player.effects.slow_falling = true;
    for _ in 0..40 {
        slow_player.tick(&world, &reg, idle);
    }
    assert!(
        slow_player.vel.y > -0.5 && slow_player.vel.y < 0.0,
        "slow falling should strongly cap downward speed, got {}",
        slow_player.vel.y
    );
}

// ---------------------------------------------------------------------------
// 2. Vanilla Jump Peak Height (~1.2522 blocks) & Jump Boost
// ---------------------------------------------------------------------------

#[test]
fn jump_peak_height_matches_vanilla_1_2522_blocks() {
    let reg = build_physics_registry();
    let world = build_flat_strip(STONE, -2..=2, -2..=2, 0);

    let mut player = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
    // Settle on ground
    for _ in 0..5 {
        player.tick(&world, &reg, MoveInput::default());
    }
    assert!(player.on_ground);
    assert!((player.pos.y - 1.0).abs() < 1e-6);

    // Jump on tick 0, then release jump
    let mut max_height = 0.0f64;
    for t in 0..20 {
        player.tick(
            &world,
            &reg,
            MoveInput {
                jump: t == 0,
                ..MoveInput::default()
            },
        );
        max_height = max_height.max(player.pos.y - 1.0);
    }
    // Exact Vanilla standing jump peak is ~1.2522 blocks (clears 1.0 block, cannot clear 1.5 blocks)
    assert!(
        (max_height - 1.2522).abs() < 0.02,
        "expected vanilla jump peak ~1.2522 blocks, got {max_height}"
    );
    assert!(
        player.on_ground,
        "player should have landed back on floor after 20 ticks"
    );

    // Jump Boost II (amp = 1 -> +0.2 impulse) should clear > 2.5 blocks
    player.effects.jump_boost_amp = Some(1);
    let mut max_boost_height = 0.0f64;
    for t in 0..30 {
        player.tick(
            &world,
            &reg,
            MoveInput {
                jump: t == 0,
                ..MoveInput::default()
            },
        );
        max_boost_height = max_boost_height.max(player.pos.y - 1.0);
    }
    assert!(
        max_boost_height > 2.45,
        "Jump Boost II should clear > 2.45 blocks, got {max_boost_height}"
    );
}

// ---------------------------------------------------------------------------
// 3. Sneak Ledge Guard (Straight & Diagonal)
// ---------------------------------------------------------------------------

#[test]
fn sneak_ledge_guard_prevents_falling_off_edges() {
    let reg = build_physics_registry();
    // Elevated 3x1 stone bridge at y = 10 (top surface at y = 11.0): x in 0..=2, z = 0
    let world = build_flat_strip(STONE, 0..=2, 0..=0, 10);

    // 3a. Sneaking straight forward (+X) toward cliff at x = 3.0
    let mut sneaked = PlayerState::spawn_at(Vec3::new(1.5, 11.0, 0.5));
    for _ in 0..4 {
        sneaked.tick(&world, &reg, MoveInput::default());
    }
    assert!(sneaked.on_ground);

    for _ in 0..80 {
        sneaked.tick(
            &world,
            &reg,
            MoveInput {
                forward: 1.0,
                yaw: 0.0, // +X
                sneak: true,
                ..MoveInput::default()
            },
        );
    }
    assert!(
        sneaked.on_ground,
        "sneaking player must remain on ground at cliff edge"
    );
    assert!(
        (sneaked.pos.y - 11.0).abs() < 1e-6,
        "sneaking player must not drop off ledge"
    );
    assert!(
        sneaked.pos.x > 2.5 && sneaked.pos.x <= 3.0 + PLAYER_HALF_WIDTH + 1e-3,
        "sneaking player should advance to cliff edge and stop safely, pos.x={}",
        sneaked.pos.x
    );

    // 3b. Sneaking diagonally (+X, +Z) toward corner (3.0, 1.0)
    for _ in 0..80 {
        sneaked.tick(
            &world,
            &reg,
            MoveInput {
                forward: 1.0,
                strafe: 1.0,
                yaw: 0.0,
                sneak: true,
                ..MoveInput::default()
            },
        );
    }
    assert!(
        sneaked.on_ground,
        "diagonal sneak must also prevent falling off corner"
    );
    assert!((sneaked.pos.y - 11.0).abs() < 1e-6);

    // 3c. Control: walking forward WITHOUT sneak falls off the ledge
    let mut unsneaked = PlayerState::spawn_at(Vec3::new(1.5, 11.0, 0.5));
    for _ in 0..4 {
        unsneaked.tick(&world, &reg, MoveInput::default());
    }
    for _ in 0..40 {
        unsneaked.tick(
            &world,
            &reg,
            MoveInput {
                forward: 1.0,
                yaw: 0.0,
                sneak: false,
                ..MoveInput::default()
            },
        );
    }
    assert!(
        unsneaked.pos.y < 10.0,
        "unsneaked player should fall off the ledge, pos.y={}",
        unsneaked.pos.y
    );
}

// ---------------------------------------------------------------------------
// 4. Ice & Blue Ice Slipperiness & Coasting Physics
// ---------------------------------------------------------------------------

#[test]
fn ice_and_blue_ice_slipperiness_and_coast_distance() {
    assert!((block_slipperiness("minecraft:stone") - 0.6).abs() < 1e-6);
    assert!((block_slipperiness("minecraft:ice") - 0.98).abs() < 1e-6);
    assert!((block_slipperiness("minecraft:blue_ice") - 0.989).abs() < 1e-6);

    let reg = build_physics_registry();

    let run_surface_trial = |surface: BlockStateId| -> (f64, f64, f64) {
        let world = build_flat_strip(surface, -2..=64, -2..=2, 0);
        let mut p = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
        for _ in 0..4 {
            p.tick(&world, &reg, MoveInput::default());
        }
        // Accelerate for 20 ticks
        for _ in 0..20 {
            p.tick(
                &world,
                &reg,
                MoveInput {
                    forward: 1.0,
                    sprint: true,
                    yaw: 0.0,
                    ..MoveInput::default()
                },
            );
        }
        let release_x = p.pos.x;
        let release_vx = p.vel.x;

        // Coast with zero input for 40 ticks; sample velocity at tick 10
        let mut vx_after_10 = 0.0;
        for t in 1..=40 {
            p.tick(&world, &reg, MoveInput::default());
            if t == 10 {
                vx_after_10 = p.vel.x;
            }
        }
        let coast_dist = p.pos.x - release_x;
        (coast_dist, release_vx, vx_after_10)
    };

    let (stone_coast, stone_v0, stone_v10) = run_surface_trial(STONE);
    let (ice_coast, ice_v0, ice_v10) = run_surface_trial(ICE);
    let (blue_coast, blue_v0, blue_v10) = run_surface_trial(BLUE_ICE);

    assert!(
        blue_coast > ice_coast && ice_coast > stone_coast * 4.0,
        "coasting distance must satisfy blue_ice ({blue_coast:.3}) > ice ({ice_coast:.3}) >> stone ({stone_coast:.3})"
    );
    assert!(
        stone_v10 < stone_v0 * 0.02,
        "stone should damp almost all momentum within 10 ticks: v10={stone_v10}, v0={stone_v0}"
    );
    assert!(
        ice_v10 > ice_v0 * 0.25 && blue_v10 > blue_v0 * 0.30,
        "ice/blue_ice should preserve substantial sliding velocity after 10 ticks: ice={ice_v10}/{ice_v0}, blue={blue_v10}/{blue_v0}"
    );
}

// ---------------------------------------------------------------------------
// 5. 0.6-Block Step Height (Slab Climb, 0.75/1.0 Blockage & Attribute Override)
// ---------------------------------------------------------------------------

#[test]
fn step_height_0_6_climbs_half_slab_and_blocks_taller_ledges() {
    let reg = build_physics_registry();

    // 5a. 0.5-block bottom oak slab (height 0.5 <= 0.6) -> auto step-up without jumping
    let mut w_slab = build_flat_strip(STONE, -1..=10, -2..=2, 0);
    for x in 2..=10 {
        w_slab.set_block(x, 1, 0, OAK_SLAB_BOTTOM);
    }

    let mut p_slab = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
    for _ in 0..4 {
        p_slab.tick(&w_slab, &reg, MoveInput::default());
    }
    for _ in 0..25 {
        p_slab.tick(
            &w_slab,
            &reg,
            MoveInput {
                forward: 1.0,
                yaw: 0.0,
                jump: false,
                ..MoveInput::default()
            },
        );
    }
    assert!(
        p_slab.on_ground,
        "player should remain grounded after stepping onto slab"
    );
    assert!(
        (p_slab.pos.y - 1.5).abs() < 1e-4 && p_slab.pos.x > 2.1,
        "0.6 step height must climb 0.5-block slab without jumping, pos={:?}",
        p_slab.pos
    );

    // 5b. 0.75-block enchanting table (height 0.75 > 0.6) -> blocked, horizontal_collision == true
    let mut w_table = build_flat_strip(STONE, -1..=6, -2..=2, 0);
    w_table.set_block(2, 1, 0, ENCHANTING_TABLE);

    let mut p_table = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
    for _ in 0..4 {
        p_table.tick(&w_table, &reg, MoveInput::default());
    }
    for _ in 0..25 {
        p_table.tick(
            &w_table,
            &reg,
            MoveInput {
                forward: 1.0,
                yaw: 0.0,
                jump: false,
                ..MoveInput::default()
            },
        );
    }
    assert!(
        (p_table.pos.y - 1.0).abs() < 1e-4,
        "0.75-block ledge must not be stepped over at 0.6 step_height"
    );
    assert!(
        p_table.horizontal_collision,
        "walking into 0.75-block ledge must flag horizontal_collision"
    );
    assert!(
        p_table.pos.x <= 2.0 - PLAYER_HALF_WIDTH + 1e-3,
        "player should stop against enchanting table front face, pos.x={}",
        p_table.pos.x
    );

    // 5c. Full 1.0-block stone step blocked at default 0.6, but climbed when step_height attribute = 1.0
    let mut w_full = build_flat_strip(STONE, -1..=10, -2..=2, 0);
    for x in 2..=10 {
        w_full.set_block(x, 1, 0, STONE);
    }

    let mut p_full = PlayerState::spawn_at(Vec3::new(0.5, 1.0, 0.5));
    for _ in 0..4 {
        p_full.tick(&w_full, &reg, MoveInput::default());
    }
    for _ in 0..20 {
        p_full.tick(
            &w_full,
            &reg,
            MoveInput {
                forward: 1.0,
                yaw: 0.0,
                jump: false,
                ..MoveInput::default()
            },
        );
    }
    assert!(
        (p_full.pos.y - 1.0).abs() < 1e-4,
        "full 1.0 block must block default 0.6 step_height"
    );
    assert!(p_full.horizontal_collision);

    // Raise authoritative step_height attribute to 1.0 (registry ID 27)
    p_full.attributes.apply_network_attribute(27, 1.0, &[]);
    for _ in 0..20 {
        p_full.tick(
            &w_full,
            &reg,
            MoveInput {
                forward: 1.0,
                yaw: 0.0,
                jump: false,
                ..MoveInput::default()
            },
        );
    }
    assert!(
        (p_full.pos.y - 2.0).abs() < 1e-4 && p_full.pos.x > 2.1,
        "step_height=1.0 attribute should allow stepping up a full block, pos={:?}",
        p_full.pos
    );
}

#[test]
fn p0_f5_01_powder_snow_without_leather_boots_does_not_explode_velocity() {
    const POWDER_JSON: &str = r#"{
        "minecraft:air": { "states": [{ "id": 0, "default": true }] },
        "minecraft:powder_snow": { "states": [{ "id": 1, "default": true }] }
    }"#;
    let reg = BlockRegistry::from_vanilla_blocks_json(POWDER_JSON, |_| Some(1))
        .expect("parse powder_snow blocks.json");
    let snow_id = BlockStateId(1);
    let mut world = World::new();
    for y in 0..8 {
        world.set_block(0, y, 0, snow_id);
    }
    let mut player = PlayerState::spawn_at(Vec3::new(0.5, 5.0, 0.5));
    player.vel.y = -0.2;
    let input = MoveInput {
        wearing_leather_boots: false,
        ..Default::default()
    };
    for _ in 0..20 {
        player.tick(&world, &reg, input);
        assert!(
            player.vel.y.abs() < 2.0,
            "powder snow velocity must remain bounded, got {}",
            player.vel.y
        );
    }
}

#[test]
fn p0_f5_02_clamp_step_with_impulse_preserves_bounce_and_knockback() {
    let bounce = Vec3::new(0.0, 1.8, 0.0);
    let clamped_normal =
        rc_sim::reconciliation::clamp_step_for_server(bounce, rc_sim::reconciliation::MovementPosture::Walk, false);
    assert!((clamped_normal.y - 0.62).abs() < 1e-6);

    let clamped_impulse = rc_sim::reconciliation::clamp_step_for_server_with_impulse(
        bounce,
        rc_sim::reconciliation::MovementPosture::Walk,
        false,
        true,
    );
    assert!((clamped_impulse.y - 1.8).abs() < 1e-6);
}

#[test]
fn p1_f5_02_remote_entity_track_snap_to_prevents_pullback() {
    let mut track = rc_sim::RemoteEntityTrack::new([0.0, 64.0, 0.0], 0.0, 0.0, 0.0);
    track.push_server_update([2.0, 64.0, 0.0], 0.0, 0.0, None);
    track.snap_to([5.0, 64.0, 1.0], 90.0);
    let tf = track.advance(0.016);
    assert!((tf.pos[0] - 5.0).abs() < 1e-6);
    assert!((tf.pos[2] - 1.0).abs() < 1e-6);
}

#[test]
fn p1_f6_04_high_speed_entity_tuning_does_not_snap_at_10_blocks() {
    let mut track = rc_sim::RemoteEntityTrack::with_tuning([0.0, 64.0, 0.0], 0.0, 0.0, 0.0, 0.08, 24.0);
    track.push_server_update([10.0, 64.0, 0.0], 0.0, 0.0, None);
    let tf = track.advance(0.04);
    assert!(!tf.snapped, "fast projectile moving 10 blocks should interpolate, not snap");
    assert!(tf.pos[0] > 1.0 && tf.pos[0] < 9.5, "expected smooth mid-flight pos, got {}", tf.pos[0]);
}
