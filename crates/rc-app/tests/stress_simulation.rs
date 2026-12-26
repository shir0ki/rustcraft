//! Comprehensive simulation, fuzz, and multi-client stress test suite for RustCraft 26.4.1 (Protocol 779).
//!
//! Offline deterministic tests (run by `cargo test`):
//! 1. `stress_mesh_324_sections_and_async_pool_storm` — 9x9x4 dense mixed-block meshing + concurrent
//!    `PriorityMeshPool` urgent preemption & cancellation storm.
//! 2. `stress_protocol_779_high_rate_and_adversarial_fuzz` — 10,000 Protocol 779 valid Play packets
//!    (including 26.4.1 byte-array `0x32` LightData & `0x68` `LpVec3` velocity) + 4,000 adversarial
//!    corrupted/truncated fuzz payloads across `0x00..=0x90` with zero panics.
//! 3. `stress_physics_10000_ticks_world_collision_and_water` — 10,000-tick (8.3 min) continuous
//!    20 Hz `PlayerState` movement/jump/sprint/sneak/water/wall-collision simulation.
//!
//! Live official 26.4.1 server stress test (run explicitly with `--ignored --nocapture` when a real
//! Minecraft Java 26.4.1 server is listening on `127.0.0.1:25565`):
//! 4. `stress_live_official_26_4_1_multi_bot` — 8 concurrent RustCraft Protocol 779 clients joining
//!    an official 26.4.1 server, streaming chunks/light/entities, and sustaining 20 Hz movement +
//!    jump + swing + chat under load.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rc_mesh::async_pool::PriorityMeshPool;
use rc_mesh::mesh_section;
use rc_net::net_bridge::{NetBridge, NetEvent};
use rc_proto::conn::{VanillaClientConn, pack_block_pos};
use rc_proto::{ServerEdition, WorldEvent, write_varint};
use rc_sim::{MoveInput, PlayerState, Vec3};
use rc_world::{BlockRegistry, SectionPos, World, blocks};

fn build_mixed_stress_world(radius_chunks: i32) -> (World, BlockRegistry) {
    let reg = BlockRegistry::bootstrap_vanilla_subset();
    let mut world = World::new();
    for cx in -radius_chunks..=radius_chunks {
        for cz in -radius_chunks..=radius_chunks {
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    let wx = cx * 16 + lx;
                    let wz = cz * 16 + lz;
                    // Undulating terrain height between y=20 and y=34
                    let h = 24 + ((wx.wrapping_mul(3) + wz.wrapping_mul(5)).rem_euclid(11));
                    for y in 0..=h {
                        let b = if y == h {
                            if (wx + wz).rem_euclid(7) == 0 {
                                blocks::WATER
                            } else {
                                blocks::GRASS
                            }
                        } else if y >= h - 3 {
                            blocks::DIRT
                        } else {
                            blocks::STONE
                        };
                        world.set_block(wx, y, wz, b);
                    }
                    // Periodic oak trees & glass/torch accents to exercise cutout + translucent + emissive paths
                    if lx == 8 && lz == 8 && (cx + cz).rem_euclid(2) == 0 {
                        for ty in 1..=4 {
                            world.set_block(wx, h + ty, wz, blocks::OAK_LOG);
                        }
                        for dx in -1..=1 {
                            for dz in -1..=1 {
                                world.set_block(wx + dx, h + 5, wz + dz, blocks::OAK_LEAVES);
                            }
                        }
                    } else if lx == 4 && lz == 4 {
                        world.set_block(wx, h + 1, wz, blocks::GLASS);
                    } else if lx == 12 && lz == 12 {
                        world.set_block(wx, h + 1, wz, blocks::TORCH);
                    }
                }
            }
        }
    }
    (world, reg)
}

#[test]
fn stress_mesh_324_sections_and_async_pool_storm() {
    let (world, reg) = build_mixed_stress_world(4); // 9x9 = 81 chunks, 4 vertical sections each = 324 sections
    let world = Arc::new(world);
    let reg = Arc::new(reg);

    // Phase 1: Single-thread raw meshing throughput across 324 dense sections
    let t0 = Instant::now();
    let mut total_opaque_verts = 0usize;
    let mut total_trans_verts = 0usize;
    let mut non_empty_sections = 0usize;
    for cx in -4..=4 {
        for cz in -4..=4 {
            for sy in 0..4 {
                let mesh = mesh_section(&world, &reg, SectionPos::new(cx, sy, cz));
                if !mesh.vertices.is_empty() || !mesh.water_vertices.is_empty() {
                    non_empty_sections += 1;
                }
                total_opaque_verts += mesh.vertices.len();
                total_trans_verts += mesh.water_vertices.len();
            }
        }
    }
    let dt_sync = t0.elapsed();
    let sec_per_s = 324.0 / dt_sync.as_secs_f64().max(1e-6);
    assert!(
        non_empty_sections >= 240,
        "expected >= 240 non-empty sections, got {non_empty_sections}"
    );
    assert!(
        total_opaque_verts > 100_000,
        "expected > 100k opaque vertices across 324 dense sections, got {total_opaque_verts}"
    );
    assert!(
        total_trans_verts > 1_000,
        "expected translucent water/glass vertices, got {total_trans_verts}"
    );

    // Phase 2: Async PriorityMeshPool concurrent storm (submit 324 + 200 urgent edits + cancel_outside)
    let pool = PriorityMeshPool::with_workers(2);
    pool.set_player_focus(SectionPos::new(0, 1, 0));
    let t_async = Instant::now();
    let mut jobs = Vec::with_capacity(324);
    for cx in -4..=4 {
        for cz in -4..=4 {
            for sy in 0..4 {
                jobs.push((
                    SectionPos::new(cx, sy, cz),
                    Arc::clone(&world),
                    Arc::clone(&reg),
                ));
            }
        }
    }
    pool.submit_batch(jobs);

    // Inject 200 urgent block-edit remeshes near center while workers are running
    for i in 0..200 {
        let cx = (i % 3) - 1;
        let cz = ((i / 3) % 3) - 1;
        pool.submit_urgent(
            SectionPos::new(cx, 1, cz),
            Arc::clone(&world),
            Arc::clone(&reg),
        );
    }
    let cancelled = pool.cancel_outside(0, 0, 2);

    let mut received = 0usize;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        let batch = pool.try_recv_batch(64);
        received += batch.len();
        if pool.pending_count() == 0 && batch.is_empty() {
            std::thread::sleep(Duration::from_millis(20));
            let tail = pool.try_recv_batch(64);
            received += tail.len();
            if pool.pending_count() == 0 && tail.is_empty() {
                break;
            }
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let dt_async = t_async.elapsed();
    assert!(received >= 25, "expected async pool completions, got {received}");
    println!(
        "[STRESS:MESH] 324 sections sync={:.1}ms ({:.0} sec/s), opaque_verts={}, trans_verts={}, async_done={} (cancelled={}) in {:.1}ms",
        dt_sync.as_secs_f64() * 1000.0,
        sec_per_s,
        total_opaque_verts,
        total_trans_verts,
        received,
        cancelled,
        dt_async.as_secs_f64() * 1000.0
    );
}

#[test]
fn stress_protocol_779_high_rate_and_adversarial_fuzz() {
    let t0 = Instant::now();
    let mut decoded_ok = 0usize;

    // 1. 10,000 valid Protocol 779 Play packets (0x32 byte-array LightData, 0x68 LpVec3, 0x81 Teleport, 0x09 BlockUpdate)
    for i in 0..2500i32 {
        // 0x32 UpdateLight (26.4.1 byte-array BitSet format)
        let mut light = Vec::with_capacity(24);
        write_varint(&mut light, i % 32); // cx
        write_varint(&mut light, (i / 32) % 32); // cz
        // 4 empty ByteBitSets (sky_mask, block_mask, empty_sky_mask, empty_block_mask) + 2 empty arrays
        for _ in 0..6 {
            write_varint(&mut light, 0);
        }
        let ev = VanillaClientConn::parse_play_event_779(0x32, &light).unwrap();
        assert!(matches!(ev, Some(WorldEvent::ChunkLightUpdate { .. })));
        decoded_ok += 1;

        // 0x68 SetEntityMotion (26.4.1 LpVec3: alternating zero shorthand & packed vector)
        let mut vel = Vec::with_capacity(12);
        write_varint(&mut vel, 100 + i);
        if i % 2 == 0 {
            vel.push(0x00);
        } else {
            let packed: u64 = 1u64 | (24575u64 << 3) | (32766u64 << 18) | (8191u64 << 33);
            vel.push((packed & 0xFF) as u8);
            vel.push(((packed >> 8) & 0xFF) as u8);
            vel.extend_from_slice(&(((packed >> 16) as u32).to_be_bytes()));
        }
        let ev = VanillaClientConn::parse_play_event_779(0x68, &vel).unwrap();
        assert!(matches!(ev, Some(WorldEvent::EntityVelocity { .. })));
        decoded_ok += 1;

        // 0x81 TeleportEntity
        let mut tp = Vec::with_capacity(32);
        write_varint(&mut tp, 100 + i);
        tp.extend_from_slice(&((i as f64) * 0.25).to_be_bytes());
        tp.extend_from_slice(&64.0f64.to_be_bytes());
        tp.extend_from_slice(&(-(i as f64) * 0.25).to_be_bytes());
        let ev = VanillaClientConn::parse_play_event_779(0x81, &tp).unwrap();
        assert!(matches!(ev, Some(WorldEvent::EntityMove { .. })));
        decoded_ok += 1;

        // 0x09 BlockUpdate
        let mut bu = Vec::with_capacity(16);
        bu.extend_from_slice(&pack_block_pos(i % 64, 64, (i / 64) % 64).to_be_bytes());
        write_varint(&mut bu, (i % 16) + 1);
        let ev = VanillaClientConn::parse_play_event_779(0x09, &bu).unwrap();
        assert!(matches!(ev, Some(WorldEvent::BlockChanged { .. })));
        decoded_ok += 1;
    }
    let dt_valid = t0.elapsed();
    assert_eq!(decoded_ok, 10_000);

    // 2. 4,000 deterministic adversarial fuzz packets across Play S2C IDs 0x00..=0x90 (zero panics)
    let t_fuzz = Instant::now();
    let mut rng: u64 = 0x5EED_2641_7790_CAFE;
    let mut next_u8 = || -> u8 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (rng >> 56) as u8
    };
    let mut fuzz_handled = 0usize;
    for case in 0..4000usize {
        let pkt_id = (case % 0x91) as i32;
        let len = (next_u8() as usize) % 64;
        let mut payload = Vec::with_capacity(len);
        for _ in 0..len {
            payload.push(next_u8());
        }
        // Must never panic on any malformed/truncated/random payload
        let _ = VanillaClientConn::parse_play_event_779(pkt_id, &payload);
        fuzz_handled += 1;
    }
    let dt_fuzz = t_fuzz.elapsed();
    println!(
        "[STRESS:PROTO] 10,000 valid 779 packets in {:.2}ms ({:.0} pkt/s), 4,000 adversarial fuzz packets (0 panics) in {:.2}ms",
        dt_valid.as_secs_f64() * 1000.0,
        10_000.0 / dt_valid.as_secs_f64().max(1e-6),
        dt_fuzz.as_secs_f64() * 1000.0
    );
    assert_eq!(fuzz_handled, 4000);
}

#[test]
fn stress_physics_10000_ticks_world_collision_and_water() {
    let reg = BlockRegistry::bootstrap_vanilla_subset();
    let mut world = World::new();
    // Build a 160x32 test course with solid floor at y=63, periodic water pools, steps, and wall bumpers
    for x in -16..160 {
        for z in -16..16 {
            world.set_block(x, 63, z, blocks::STONE);
            // Water trench at x=30..36
            if (30..36).contains(&x) && (-4..=4).contains(&z) {
                world.set_block(x, 63, z, blocks::AIR);
                world.set_block(x, 62, z, blocks::STONE);
                world.set_block(x, 63, z, blocks::WATER);
            }
            // Step hurdle at x=60
            if x == 60 && (-4..=4).contains(&z) {
                world.set_block(x, 64, z, blocks::STONE);
            }
            // Enclosed arena boundary walls at x=-16/159 and z=-16/15
            if z == -16 || z == 15 || x == -16 || x == 159 {
                for y in 64..68 {
                    world.set_block(x, y, z, blocks::STONE);
                }
            }
        }
    }

    let mut player = PlayerState::spawn_at(Vec3::new(0.5, 64.0, 0.5));
    let mut max_x = player.pos.x;
    let mut min_y = player.pos.y;
    let mut max_y = player.pos.y;

    let t0 = Instant::now();
    for tick in 0..10_000usize {
        let phase = (tick / 500) % 4;
        let input = match phase {
            0 => MoveInput {
                forward: 1.0,
                strafe: 0.0,
                yaw: -std::f64::consts::FRAC_PI_2, // +X direction
                jump: tick % 15 == 0,
                sprint: true,
                sneak: false,
                is_nether: false,
                wearing_leather_boots: false,
            },
            1 => MoveInput {
                forward: 1.0,
                strafe: 0.5,
                yaw: -std::f64::consts::FRAC_PI_2,
                jump: tick % 8 == 0,
                sprint: false,
                sneak: false,
                is_nether: false,
                wearing_leather_boots: false,
            },
            2 => MoveInput {
                forward: -1.0,
                strafe: -0.3,
                yaw: -std::f64::consts::FRAC_PI_2,
                jump: false,
                sprint: false,
                sneak: true,
                is_nether: false,
                wearing_leather_boots: false,
            },
            _ => MoveInput {
                forward: 0.7,
                strafe: 0.7,
                yaw: 0.0,
                jump: tick % 20 == 0,
                sprint: true,
                sneak: false,
                is_nether: false,
                wearing_leather_boots: false,
            },
        };
        player.tick(&world, &reg, input);
        assert!(
            player.pos.x.is_finite() && player.pos.y.is_finite() && player.pos.z.is_finite(),
            "non-finite player pos at tick {tick}: {:?}",
            player.pos
        );
        assert!(
            player.pos.y >= 62.5,
            "player fell through floor at tick {tick}: y={}",
            player.pos.y
        );
        max_x = max_x.max(player.pos.x);
        min_y = min_y.min(player.pos.y);
        max_y = max_y.max(player.pos.y);
    }
    let dt = t0.elapsed();
    assert!(max_x > 10.0, "expected substantial +X travel, got max_x={max_x}");
    assert!(max_y > 64.9, "expected jump apex > 64.9, got max_y={max_y}");
    println!(
        "[STRESS:PHYSICS] 10,000 ticks in {:.2}ms ({:.2} us/tick), max_x={:.2}, y=[{:.2}, {:.2}]",
        dt.as_secs_f64() * 1000.0,
        dt.as_secs_f64() * 1_000_000.0 / 10_000.0,
        max_x,
        min_y,
        max_y
    );
}

/// Live 8-bot stress test against an official Minecraft Java 26.4.1 server at `127.0.0.1:25565`.
/// Run with:
/// `cargo test -p rc-app --test stress_simulation stress_live_official_26_4_1_multi_bot -- --ignored --nocapture`
#[test]
#[ignore]
fn stress_live_official_26_4_1_multi_bot() {
    let bot_count: usize = std::env::var("RC_STRESS_BOTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8);
    let duration_secs: u64 = std::env::var("RC_STRESS_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);

    let mut handles = Vec::with_capacity(bot_count);
    for idx in 0..bot_count {
        handles.push(std::thread::spawn(move || {
            let name = format!("StressBot{:02}", idx + 1);
            let bridge = NetBridge::spawn(
                "127.0.0.1".to_owned(),
                25565,
                name.clone(),
                None,
                ServerEdition::Java,
            );
            let mut connected = false;
            let mut disconnected: Option<String> = None;
            let mut chunks = 0usize;
            let mut light_updates = 0usize;
            let mut entity_vels = 0usize;
            let mut entity_spawns = 0usize;
            let mut chats = 0usize;
            let mut total_events = 0usize;
            let mut pos = (0.0f64, 80.0f64, 0.0f64);
            let mut got_pos = false;
            let mut c2s_moves = 0usize;

            let start = Instant::now();
            let connect_deadline = start + Duration::from_secs(20);
            let mut play_start: Option<Instant> = None;
            let mut last_tick = Instant::now();
            let mut tick_idx = 0usize;
            let mut sent_chat = false;

            loop {
                while let Ok(ev) = bridge.try_recv_ctrl() {
                    total_events += 1;
                    match ev {
                        NetEvent::Connected { .. } => {
                            connected = true;
                            if play_start.is_none() {
                                play_start = Some(Instant::now());
                            }
                        }
                        NetEvent::Error(reason) => {
                            disconnected = Some(reason);
                        }
                        NetEvent::World(we) => match we {
                            WorldEvent::Teleport { x, y, z, .. } => {
                                pos = (x, y, z);
                                got_pos = true;
                            }
                            WorldEvent::ChunkLightUpdate { .. } => light_updates += 1,
                            WorldEvent::EntityVelocity { .. } => entity_vels += 1,
                            WorldEvent::EntitySpawn { .. } => entity_spawns += 1,
                            WorldEvent::Chat { .. } => chats += 1,
                            _ => {}
                        },
                        _ => {}
                    }
                }
                while let Ok(ev) = bridge.try_recv_bulk() {
                    total_events += 1;
                    match ev {
                        NetEvent::ChunkLoaded(_) => chunks += 1,
                        NetEvent::World(WorldEvent::ChunkLightUpdate { .. }) => light_updates += 1,
                        NetEvent::World(WorldEvent::EntityVelocity { .. }) => entity_vels += 1,
                        NetEvent::World(WorldEvent::EntitySpawn { .. }) => entity_spawns += 1,
                        NetEvent::World(WorldEvent::Chat { .. }) => chats += 1,
                        _ => {}
                    }
                }

                if disconnected.is_some() {
                    break;
                }
                if !connected && Instant::now() > connect_deadline {
                    break;
                }
                if let Some(ps) = play_start {
                    if ps.elapsed() >= Duration::from_secs(duration_secs) {
                        break;
                    }
                    if got_pos && last_tick.elapsed() >= Duration::from_millis(50) {
                        last_tick = Instant::now();
                        tick_idx += 1;
                        let angle = (idx as f32) * 0.785 + (tick_idx as f32) * 0.05;
                        let yaw_deg = angle.to_degrees();
                        let pitch_deg = (angle * 0.5).sin() * 15.0;
                        // Gentle in-place rotation + small legal micro-step + periodic arm swing
                        let step_x = pos.0 + (angle.cos() as f64) * 0.05;
                        let step_z = pos.2 + (angle.sin() as f64) * 0.05;
                        pos.0 = step_x;
                        pos.2 = step_z;
                        bridge.send_move_look(pos.0, pos.1, pos.2, yaw_deg, pitch_deg, true, false);
                        c2s_moves += 1;
                        if tick_idx % 20 == 0 {
                            bridge.send_swing(true);
                        }
                        if !sent_chat && tick_idx == 20 + idx * 5 {
                            bridge.send_chat(format!("Stress ping from {name} (tick {tick_idx})"));
                            sent_chat = true;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let (rx_total, tx_total) = bridge.packet_totals();
            (
                name,
                connected,
                disconnected,
                chunks,
                light_updates,
                entity_vels,
                entity_spawns,
                chats,
                total_events,
                c2s_moves,
                rx_total,
                tx_total,
            )
        }));
        // Stagger joins by 150ms to mirror realistic multi-player burst
        std::thread::sleep(Duration::from_millis(150));
    }

    let mut connected_n = 0usize;
    let mut sum_chunks = 0usize;
    let mut sum_light = 0usize;
    let mut sum_vels = 0usize;
    let mut sum_spawns = 0usize;
    let mut sum_events = 0usize;
    let mut sum_moves = 0usize;
    let mut sum_rx = 0u64;
    let mut sum_tx = 0u64;
    let mut disconnects = Vec::new();

    for h in handles {
        let (name, conn, disc, chunks, light, vels, spawns, chats, evs, moves, rx, tx) =
            h.join().expect("bot thread panicked");
        if conn {
            connected_n += 1;
        }
        if let Some(r) = disc {
            disconnects.push((name.clone(), r));
        }
        sum_chunks += chunks;
        sum_light += light;
        sum_vels += vels;
        sum_spawns += spawns;
        sum_events += evs;
        sum_moves += moves;
        sum_rx += rx;
        sum_tx += tx;
        println!(
            "  [{name}] connected={conn} chunks={chunks} light={light} vel={vels} spawns={spawns} chats={chats} c2s_moves={moves} rx={rx} tx={tx}"
        );
    }

    println!(
        "[STRESS:LIVE_26_4_1] bots={connected_n}/{bot_count} disconnects={} total_chunks={sum_chunks} total_light={sum_light} total_vel={sum_vels} total_spawns={sum_spawns} total_events={sum_events} total_c2s_moves={sum_moves} rx_pkts={sum_rx} tx_pkts={sum_tx}",
        disconnects.len()
    );
    assert_eq!(
        connected_n, bot_count,
        "all {bot_count} bots must connect to official 26.4.1 server"
    );
    assert!(
        disconnects.is_empty(),
        "unexpected disconnects during stress run: {disconnects:?}"
    );
    assert!(sum_chunks >= bot_count * 10, "expected >= {} chunks, got {sum_chunks}", bot_count * 10);
    assert!(sum_moves >= bot_count * 50, "expected >= {} C2S moves, got {sum_moves}", bot_count * 50);
}
