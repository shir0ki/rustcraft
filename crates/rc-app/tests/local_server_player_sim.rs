//! Local authoritative Protocol 779 (Minecraft Java 26.4.1) TCP server + simulated RustCraft player E2E test.
//!
//! Spins up a real local TCP loopback server on `127.0.0.1` speaking Protocol 779, connects
//! RustCraft's `rc_net::net_bridge::NetBridge`, ingests server-sent chunks into `rc_world::World`,
//! meshes them via `rc_mesh::mesh_section`, runs 30 ticks of 20 Hz `rc_sim::PlayerState` physics
//! (walking + jumping), and performs real gameplay actions (hotbar switch, arm swing, block dig,
//! block place, entity attack, chat, KeepAlive) with full bidirectional server-authoritative verification.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rc_mesh::mesh_section;
use rc_net::net_bridge::{NetBridge, NetEvent};
use rc_proto::conn::{offline_uuid_bytes, pack_block_pos, unpack_block_pos};
use rc_proto::{
    HandshakeIntent, JAVA_LATEST_PROTOCOL, WorldEvent, frame_uncompressed, read_string,
    read_varint, read_varint_async, write_string, write_varint,
};
use rc_sim::{MoveInput, PlayerState, Vec3};
use rc_proto::ServerEdition;
use rc_world::{BlockRegistry, SectionPos, World, blocks};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Default, Debug)]
struct ServerTelemetry {
    username: String,
    confirm_teleport_id: Option<i32>,
    keep_alive_echoed: Option<i64>,
    chunk_batch_ack_cpt: Option<f32>,
    move_packets: usize,
    last_pos: Option<(f64, f64, f64)>,
    max_y: f64,
    carried_slot: Option<i16>,
    swings: usize,
    dug_blocks: Vec<(i32, i32, i32)>,
    placed_blocks: Vec<(i32, i32, i32)>,
    attacked_entities: Vec<i32>,
    chat_messages: Vec<String>,
}

fn write_nbt_utf8(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn write_nbt_int_field(out: &mut Vec<u8>, name: &str, value: i32) {
    out.push(0x03);
    write_nbt_utf8(out, name);
    out.extend_from_slice(&value.to_be_bytes());
}

fn write_nbt_float_field(out: &mut Vec<u8>, name: &str, value: f32) {
    out.push(0x05);
    write_nbt_utf8(out, name);
    out.extend_from_slice(&value.to_be_bytes());
}

fn build_network_nbt_compound(write_fields: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = vec![0x0A];
    write_fields(&mut out);
    out.push(0x00);
    out
}

async fn read_framed<R: AsyncReadExt + Unpin>(r: &mut R) -> Option<Vec<u8>> {
    let len = read_varint_async(r).await.ok()? as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await.ok()?;
    Some(buf)
}

/// Build a 24-section Overworld chunk (`min_y = -64 .. 320`) in Protocol 779 wire format:
/// sections `0..8` (`y = -64..63`) filled with solid Stone (`state = 1`),
/// sections `8..24` (`y = 64..319`) filled with Air (`state = 0`).
fn build_flat_chunk_779(chunk_x: i32, chunk_z: i32) -> Vec<u8> {
    let mut section_bytes = Vec::new();
    for sec_idx in 0..24usize {
        if sec_idx < 8 {
            // Solid stone section (block_count = 4096, fluid_count = 0, single-valued bpe = 0 -> state 1)
            section_bytes.extend_from_slice(&4096i16.to_be_bytes());
            section_bytes.extend_from_slice(&0i16.to_be_bytes());
            section_bytes.push(0u8);
            write_varint(&mut section_bytes, 1); // minecraft:stone
        } else {
            // Air section (block_count = 0, fluid_count = 0, single-valued bpe = 0 -> state 0)
            section_bytes.extend_from_slice(&0i16.to_be_bytes());
            section_bytes.extend_from_slice(&0i16.to_be_bytes());
            section_bytes.push(0u8);
            write_varint(&mut section_bytes, 0); // minecraft:air
        }
        // Single-valued biome palette -> biome id 0 (plains)
        section_bytes.push(0u8);
        write_varint(&mut section_bytes, 0);
    }

    let mut pkt = Vec::new();
    write_varint(&mut pkt, 0x2F); // LevelChunkWithLight (779)
    pkt.extend_from_slice(&chunk_x.to_be_bytes());
    pkt.extend_from_slice(&chunk_z.to_be_bytes());
    // 1 empty heightmap entry
    write_varint(&mut pkt, 1);
    write_varint(&mut pkt, 4); // MOTION_BLOCKING
    write_varint(&mut pkt, 1);
    pkt.extend_from_slice(&0i64.to_be_bytes());
    // Chunk section payload
    write_varint(&mut pkt, section_bytes.len() as i32);
    pkt.extend_from_slice(&section_bytes);
    // 0 block entities
    write_varint(&mut pkt, 0);
    // Empty LightData masks (4 empty BitSets + 2 empty array lists)
    for _ in 0..6 {
        write_varint(&mut pkt, 0);
    }
    pkt
}

fn build_sync_player_pos_779(teleport_id: i32, x: f64, y: f64, z: f64, yaw: f32, pitch: f32) -> Vec<u8> {
    let mut pkt = Vec::new();
    write_varint(&mut pkt, 0x4A); // SynchronizePlayerPosition (779)
    write_varint(&mut pkt, teleport_id);
    pkt.extend_from_slice(&x.to_be_bytes());
    pkt.extend_from_slice(&y.to_be_bytes());
    pkt.extend_from_slice(&z.to_be_bytes());
    pkt.extend_from_slice(&0.0f64.to_be_bytes()); // vx
    pkt.extend_from_slice(&0.0f64.to_be_bytes()); // vy
    pkt.extend_from_slice(&0.0f64.to_be_bytes()); // vz
    pkt.extend_from_slice(&yaw.to_be_bytes());
    pkt.extend_from_slice(&pitch.to_be_bytes());
    pkt.extend_from_slice(&0i32.to_be_bytes()); // absolute flags
    pkt
}

fn build_set_health_779(health: f32, food: i32, saturation: f32) -> Vec<u8> {
    let mut pkt = Vec::new();
    write_varint(&mut pkt, 0x6B); // SetHealth (779)
    pkt.extend_from_slice(&health.to_be_bytes());
    write_varint(&mut pkt, food);
    pkt.extend_from_slice(&saturation.to_be_bytes());
    pkt
}

fn build_add_entity_779(entity_id: i32, entity_type: i32, x: f64, y: f64, z: f64) -> Vec<u8> {
    let mut pkt = Vec::new();
    write_varint(&mut pkt, 0x01); // AddEntity (779)
    write_varint(&mut pkt, entity_id);
    pkt.extend_from_slice(&[0xABu8; 16]); // UUID
    write_varint(&mut pkt, entity_type);
    pkt.extend_from_slice(&x.to_be_bytes());
    pkt.extend_from_slice(&y.to_be_bytes());
    pkt.extend_from_slice(&z.to_be_bytes());
    pkt.push(0); // lpVec3 zero velocity
    pkt.push(0); // pitch
    pkt.push(0); // yaw
    pkt.push(0); // head_yaw
    write_varint(&mut pkt, 0); // data
    pkt
}

fn build_block_update_779(x: i32, y: i32, z: i32, block_state: i32) -> Vec<u8> {
    let mut pkt = Vec::new();
    write_varint(&mut pkt, 0x09); // BlockUpdate (779)
    pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
    write_varint(&mut pkt, block_state);
    pkt
}

fn build_block_ack_779(sequence: i32) -> Vec<u8> {
    let mut pkt = Vec::new();
    write_varint(&mut pkt, 0x04); // BlockChangedAck (779)
    write_varint(&mut pkt, sequence);
    pkt
}

fn build_hurt_animation_779(entity_id: i32, yaw: f32) -> Vec<u8> {
    let mut pkt = Vec::new();
    write_varint(&mut pkt, 0x2C); // HurtAnimation (779)
    write_varint(&mut pkt, entity_id);
    pkt.extend_from_slice(&yaw.to_be_bytes());
    pkt
}

fn build_system_chat_779(message: &str) -> Vec<u8> {
    let mut pkt = Vec::new();
    write_varint(&mut pkt, 0x7D); // SystemChat (779)
    pkt.push(0x08); // Network NBT root TAG_String
    write_nbt_utf8(&mut pkt, message);
    pkt.push(0u8); // overlay = false (chat box)
    pkt
}

#[test]
fn local_authoritative_server_and_simulated_player_e2e() {
    let telemetry = Arc::new(Mutex::new(ServerTelemetry::default()));
    let telemetry_srv = Arc::clone(&telemetry);

    // 1. Bind a real local TCP server on 127.0.0.1:<ephemeral_port>
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio runtime");

    let (port_tx, port_rx) = std::sync::mpsc::channel::<u16>();
    let server_handle = rt.spawn(async move {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local server on 127.0.0.1");
        let port = listener.local_addr().unwrap().port();
        port_tx.send(port).unwrap();
        println!("[LocalServer] Listening on 127.0.0.1:{port} (Protocol {JAVA_LATEST_PROTOCOL})");

        let (mut sock, peer) = listener.accept().await.expect("accept client");
        println!("[LocalServer] Accepted TCP connection from {peer}");

        // --- Handshake (0x00) ---
        let hs = read_framed(&mut sock).await.expect("handshake");
        let mut c = 0;
        assert_eq!(read_varint(&hs, &mut c).unwrap(), 0x00);
        let proto = read_varint(&hs, &mut c).unwrap();
        assert_eq!(proto, JAVA_LATEST_PROTOCOL);
        let _host = read_string(&hs, &mut c, 255).unwrap();
        c += 2; // port
        assert_eq!(
            read_varint(&hs, &mut c).unwrap(),
            HandshakeIntent::Login as i32
        );

        // --- Login Start (0x00) ---
        let ls_in = read_framed(&mut sock).await.expect("login start");
        let mut lc = 0;
        assert_eq!(read_varint(&ls_in, &mut lc).unwrap(), 0x00);
        let username = read_string(&ls_in, &mut lc, 16).unwrap();
        println!("[LocalServer] LoginStart from player '{username}' (proto {proto})");
        telemetry_srv.lock().unwrap().username = username.clone();

        // Send Login Success (0x02)
        let mut ls_out = Vec::new();
        write_varint(&mut ls_out, 0x02);
        ls_out.extend_from_slice(&offline_uuid_bytes(&username));
        write_string(&mut ls_out, &username);
        write_varint(&mut ls_out, 0);
        sock.write_all(&frame_uncompressed(&ls_out)).await.unwrap();

        // Expect Login Acknowledged (0x03)
        let ack = read_framed(&mut sock).await.expect("login ack");
        assert_eq!(ack, [0x03]);

        // --- Configuration Phase ---
        let mut reg = Vec::new();
        write_varint(&mut reg, 0x07);
        write_string(&mut reg, "minecraft:worldgen/biome");
        write_varint(&mut reg, 1);
        write_string(&mut reg, "minecraft:plains");
        reg.push(1);
        reg.extend_from_slice(&build_network_nbt_compound(|b| {
            write_nbt_float_field(b, "temperature", 0.8);
            write_nbt_float_field(b, "downfall", 0.4);
            b.push(0x0A);
            write_nbt_utf8(b, "effects");
            write_nbt_int_field(b, "sky_color", 0x78A7FF);
            write_nbt_int_field(b, "fog_color", 0xC0D8FF);
            write_nbt_int_field(b, "water_color", 0x3F76E4);
            b.push(0x00);
        }));
        sock.write_all(&frame_uncompressed(&reg)).await.unwrap();

        // Finish Configuration (0x03)
        sock.write_all(&frame_uncompressed(&[0x03])).await.unwrap();
        loop {
            let pkt = read_framed(&mut sock).await.expect("config pkt");
            let mut pc = 0;
            if read_varint(&pkt, &mut pc).unwrap() == 0x03 {
                break;
            }
        }
        println!("[LocalServer] Player '{username}' entered Play state!");

        // --- Play Phase Initial World Push ---
        // 1) Chunk (0, 0) + ChunkBatchFinished (0x0C)
        sock.write_all(&frame_uncompressed(&build_flat_chunk_779(0, 0)))
            .await
            .unwrap();
        let mut cbf = Vec::new();
        write_varint(&mut cbf, 0x0C);
        write_varint(&mut cbf, 1);
        sock.write_all(&frame_uncompressed(&cbf)).await.unwrap();

        // 2) SynchronizePlayerPosition (spawn at 8.5, 64.0, 8.5, teleport_id = 42)
        sock.write_all(&frame_uncompressed(&build_sync_player_pos_779(
            42, 8.5, 64.0, 8.5, 0.0, 0.0,
        )))
        .await
        .unwrap();

        // 3) SetHealth (20.0 HP, 20 food, 5.0 sat)
        sock.write_all(&frame_uncompressed(&build_set_health_779(20.0, 20, 5.0)))
            .await
            .unwrap();

        // 4) Spawn a Zombie (entity_id = 101) at (10.5, 64.0, 8.5)
        sock.write_all(&frame_uncompressed(&build_add_entity_779(
            101, 128, 10.5, 64.0, 8.5,
        )))
        .await
        .unwrap();

        // 5) KeepAlive (id = 0x55AA_1234)
        let mut ka = Vec::new();
        write_varint(&mut ka, 0x2E);
        ka.extend_from_slice(&0x55AA_1234i64.to_be_bytes());
        sock.write_all(&frame_uncompressed(&ka)).await.unwrap();

        // --- Play C2S Authoritative Loop ---
        while let Some(pkt) = read_framed(&mut sock).await {
            let mut pc = 0;
            let Ok(pid) = read_varint(&pkt, &mut pc) else {
                continue;
            };
            match pid {
                0x00 => {
                    // ConfirmTeleport
                    if let Ok(tid) = read_varint(&pkt, &mut pc) {
                        telemetry_srv.lock().unwrap().confirm_teleport_id = Some(tid);
                        println!("[LocalServer] <- ConfirmTeleport(id={tid})");
                    }
                }
                0x0B => {
                    // ChunkBatchReceived
                    if pkt.len() >= pc + 4 {
                        let cpt = f32::from_be_bytes(pkt[pc..pc + 4].try_into().unwrap());
                        telemetry_srv.lock().unwrap().chunk_batch_ack_cpt = Some(cpt);
                    }
                }
                0x1C => {
                    // KeepAlive echo
                    if pkt.len() >= pc + 8 {
                        let id = i64::from_be_bytes(pkt[pc..pc + 8].try_into().unwrap());
                        telemetry_srv.lock().unwrap().keep_alive_echoed = Some(id);
                        println!("[LocalServer] <- KeepAlive(0x{id:X}) OK");
                    }
                }
                0x1F => {
                    // MovePlayerPosRot
                    if pkt.len() >= pc + 33 {
                        let x = f64::from_be_bytes(pkt[pc..pc + 8].try_into().unwrap());
                        let y = f64::from_be_bytes(pkt[pc + 8..pc + 16].try_into().unwrap());
                        let z = f64::from_be_bytes(pkt[pc + 16..pc + 24].try_into().unwrap());
                        let mut t = telemetry_srv.lock().unwrap();
                        t.move_packets += 1;
                        t.last_pos = Some((x, y, z));
                        if y > t.max_y {
                            t.max_y = y;
                        }
                    }
                }
                0x36 => {
                    // SetCarriedItem
                    if pkt.len() >= pc + 2 {
                        let slot = i16::from_be_bytes(pkt[pc..pc + 2].try_into().unwrap());
                        telemetry_srv.lock().unwrap().carried_slot = Some(slot);
                        println!("[LocalServer] <- SetCarriedItem(slot={slot})");
                    }
                }
                0x3F => {
                    // Swing
                    telemetry_srv.lock().unwrap().swings += 1;
                }
                0x29 => {
                    // PlayerAction (dig)
                    let status = read_varint(&pkt, &mut pc).unwrap_or(0);
                    if pkt.len() >= pc + 9 {
                        let packed = i64::from_be_bytes(pkt[pc..pc + 8].try_into().unwrap());
                        pc += 8;
                        let _face = pkt[pc];
                        pc += 1;
                        let seq = read_varint(&pkt, &mut pc).unwrap_or(0);
                        let (bx, by, bz) = unpack_block_pos(packed);
                        if status == 3 {
                            telemetry_srv.lock().unwrap().dug_blocks.push((bx, by, bz));
                            println!("[LocalServer] <- FinishDig({bx}, {by}, {bz}, seq={seq}) -> broadcast AIR");
                            sock.write_all(&frame_uncompressed(&build_block_update_779(bx, by, bz, 0)))
                                .await
                                .unwrap();
                        }
                        sock.write_all(&frame_uncompressed(&build_block_ack_779(seq)))
                            .await
                            .unwrap();
                    }
                }
                0x42 => {
                    // UseItemOn (place block)
                    let _hand = read_varint(&pkt, &mut pc).unwrap_or(0);
                    if pkt.len() >= pc + 8 {
                        let packed = i64::from_be_bytes(pkt[pc..pc + 8].try_into().unwrap());
                        pc += 8;
                        let face = read_varint(&pkt, &mut pc).unwrap_or(1);
                        // skip cursor_x/y/z (12B) + inside (1B) + world_border_hit (1B)
                        pc += 14;
                        let seq = read_varint(&pkt, &mut pc).unwrap_or(0);
                        let (bx, by, bz) = unpack_block_pos(packed);
                        let (px, py, pz) = match face {
                            0 => (bx, by - 1, bz),
                            1 => (bx, by + 1, bz),
                            2 => (bx, by, bz - 1),
                            3 => (bx, by, bz + 1),
                            4 => (bx - 1, by, bz),
                            5 => (bx + 1, by, bz),
                            _ => (bx, by + 1, bz),
                        };
                        telemetry_srv
                            .lock()
                            .unwrap()
                            .placed_blocks
                            .push((px, py, pz));
                        println!(
                            "[LocalServer] <- Place({px}, {py}, {pz}, seq={seq}) -> broadcast STONE"
                        );
                        sock.write_all(&frame_uncompressed(&build_block_update_779(px, py, pz, 1)))
                            .await
                            .unwrap();
                        sock.write_all(&frame_uncompressed(&build_block_ack_779(seq)))
                            .await
                            .unwrap();
                    }
                }
                0x01 => {
                    // Java 26.4.1 Attack entity
                    if let Ok(eid) = read_varint(&pkt, &mut pc) {
                        telemetry_srv.lock().unwrap().attacked_entities.push(eid);
                        println!("[LocalServer] <- Attack(entity_id={eid}) -> broadcast HurtAnimation");
                        sock.write_all(&frame_uncompressed(&build_hurt_animation_779(eid, 90.0)))
                            .await
                            .unwrap();
                    }
                }
                0x09 => {
                    // ChatMessage
                    if let Ok(msg) = read_string(&pkt, &mut pc, 256) {
                        telemetry_srv.lock().unwrap().chat_messages.push(msg.clone());
                        let reply = format!("[Server] <{username}> {msg}");
                        println!("[LocalServer] <- Chat(\"{msg}\") -> echo SystemChat");
                        sock.write_all(&frame_uncompressed(&build_system_chat_779(&reply)))
                            .await
                            .unwrap();
                    }
                }
                _ => {}
            }
        }
    });

    let port = port_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("server port");

    // 2. Connect RustCraft's real NetBridge as simulated player "SimPlayer01"
    let mut bridge = NetBridge::spawn_with_explicit_port(
        "127.0.0.1".to_owned(),
        Some(port),
        "SimPlayer01".to_owned(),
        Some(JAVA_LATEST_PROTOCOL),
        ServerEdition::Java,
        HashMap::new(),
        None,
    );

    let registry = BlockRegistry::bootstrap_vanilla_subset();
    let mut world = World::new();
    let mut connected_proto = None;
    let mut spawn_pos = None;
    let mut player_health = None;
    let mut spawned_entity_id = None;
    let mut chunk_loaded = false;

    // Poll until initial world, spawn teleport, health, and entity arrive
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline
        && !(connected_proto.is_some()
            && chunk_loaded
            && spawn_pos.is_some()
            && player_health.is_some()
            && spawned_entity_id.is_some())
    {
        while let Ok(ev) = bridge.try_recv_ctrl() {
            match ev {
                NetEvent::Connected { protocol_version } => {
                    connected_proto = Some(protocol_version);
                    println!("[SimPlayer01] Connected (protocol {protocol_version})");
                }
                NetEvent::World(WorldEvent::Teleport { x, y, z, .. }) => {
                    spawn_pos = Some(Vec3::new(x, y, z));
                    println!("[SimPlayer01] Spawned at ({x:.2}, {y:.2}, {z:.2})");
                }
                NetEvent::World(WorldEvent::HealthUpdate {
                    health,
                    food,
                    saturation,
                }) => {
                    player_health = Some((health, food, saturation));
                    println!(
                        "[SimPlayer01] Vitals synced: HP={health:.1}, Food={food}, Sat={saturation:.1}"
                    );
                }
                NetEvent::World(WorldEvent::EntitySpawn { id, x, y, z, .. }) => {
                    spawned_entity_id = Some(id);
                    println!("[SimPlayer01] Saw entity #{id} at ({x:.1}, {y:.1}, {z:.1})");
                }
                NetEvent::Error(e) => panic!("Unexpected NetBridge error: {e}"),
                _ => {}
            }
        }
        while let Ok(ev) = bridge.try_recv_bulk() {
            if let NetEvent::ChunkLoaded(chunk) = ev {
                // Ingest chunk (0, 0) sections into rc_world::World (min_y = -64)
                for (sec_idx, sec) in chunk.sections.iter().enumerate() {
                    let base_y = -64 + (sec_idx as i32) * 16;
                    if !(0..=64).contains(&base_y) {
                        continue;
                    }
                    for ly in 0..16i32 {
                        for lz in 0..16i32 {
                            for lx in 0..16i32 {
                                let idx = ((ly as usize) << 8) | ((lz as usize) << 4) | (lx as usize);
                                let block = if sec.states[idx] == 1 {
                                    blocks::STONE
                                } else {
                                    blocks::AIR
                                };
                                world.set_block(
                                    chunk.chunk_x * 16 + lx,
                                    base_y + ly,
                                    chunk.chunk_z * 16 + lz,
                                    block,
                                );
                            }
                        }
                    }
                }
                chunk_loaded = true;
                println!(
                    "[SimPlayer01] Ingested chunk ({}, {}) ({} sections)",
                    chunk.chunk_x,
                    chunk.chunk_z,
                    chunk.sections.len()
                );
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(connected_proto, Some(JAVA_LATEST_PROTOCOL));
    assert!(chunk_loaded, "chunk (0, 0) must load");
    let start_pos = spawn_pos.expect("spawn teleport must arrive");
    assert_eq!(player_health, Some((20.0, 20, 5.0)));
    assert_eq!(spawned_entity_id, Some(101));

    // Verify chunk meshing on server-sent terrain
    let initial_mesh = mesh_section(&world, &registry, SectionPos::new(0, 3, 0));
    assert!(
        !initial_mesh.vertices.is_empty(),
        "server-sent surface section (0, 3, 0) must produce solid terrain vertices"
    );
    println!(
        "[SimPlayer01] Meshed surface section (0, 3, 0): {} vertices",
        initial_mesh.vertices.len()
    );

    // 3. Simulate 30 physics ticks (20 Hz): walk forward 15 ticks, then jump & land over 15 ticks
    let mut player = PlayerState::spawn_at(start_pos);
    player.on_ground = true;
    let mut sim_max_y = player.pos.y;
    for tick in 0..30usize {
        let input = MoveInput {
            forward: if tick < 15 { 1.0 } else { 0.5 },
            strafe: 0.0,
            yaw: 0.0, // facing +Z
            jump: tick == 15,
            sprint: tick < 10,
            sneak: false,
            wearing_leather_boots: false,
            is_nether: false,
        };
        player.tick(&world, &registry, input);
        if player.pos.y > sim_max_y {
            sim_max_y = player.pos.y;
        }
        bridge.send_move_look(
            player.pos.x,
            player.pos.y,
            player.pos.z,
            0.0,
            0.0,
            player.on_ground,
            player.horizontal_collision,
        );
    }
    println!(
        "[SimPlayer01] Completed 30 physics ticks: pos=({:.2}, {:.2}, {:.2}), peak_y={:.2}, on_ground={}",
        player.pos.x, player.pos.y, player.pos.z, sim_max_y, player.on_ground
    );
    assert!(
        (player.pos.x - start_pos.x).hypot(player.pos.z - start_pos.z) > 1.5,
        "simulated player must walk forward >1.5 blocks"
    );
    assert!(
        sim_max_y > 65.0,
        "simulated player jump must clear >1.0 block above y=64.0 (got {sim_max_y:.3})"
    );
    assert!(
        (player.pos.y - 64.0).abs() < 1e-4 && player.on_ground,
        "simulated player must land cleanly on solid server floor y=64.0"
    );

    // 4. Perform real gameplay actions over TCP
    bridge.send_held_slot(2);
    bridge.send_swing(true);
    let dig_seq = bridge.send_dig(8, 63, 9, 1);
    let place_seq = bridge.send_place(9, 63, 9, 1); // face +Y -> places at (9, 64, 9)
    bridge.send_interact_entity(101, true, false);
    bridge.send_chat("Hello from SimPlayer01!");

    // 5. Wait for all server-authoritative acknowledgements & world deltas
    let mut acked_seqs = Vec::new();
    let mut hurt_101 = false;
    let mut chat_echo = None;
    let mut dug_verified = false;
    let mut placed_verified = false;

    let action_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < action_deadline
        && !(dug_verified && placed_verified && hurt_101 && chat_echo.is_some() && acked_seqs.len() >= 2)
    {
        while let Ok(ev) = bridge.try_recv_ctrl() {
            match ev {
                NetEvent::World(WorldEvent::BlockChanged {
                    x,
                    y,
                    z,
                    state_id,
                }) => {
                    let blk = if state_id == 0 {
                        blocks::AIR
                    } else {
                        blocks::STONE
                    };
                    world.set_block(x, y, z, blk);
                    if (x, y, z) == (8, 63, 9) && state_id == 0 {
                        dug_verified = true;
                        println!("[SimPlayer01] Verified server BlockUpdate: (8, 63, 9) -> AIR");
                    }
                    if (x, y, z) == (9, 64, 9) && state_id == 1 {
                        placed_verified = true;
                        println!("[SimPlayer01] Verified server BlockUpdate: (9, 64, 9) -> STONE");
                    }
                }
                NetEvent::World(WorldEvent::BlockChangedAck { sequence }) => {
                    acked_seqs.push(sequence);
                }
                NetEvent::World(WorldEvent::HurtAnimation { id: 101, .. }) => {
                    hurt_101 = true;
                    println!("[SimPlayer01] Verified server HurtAnimation on entity #101");
                }
                NetEvent::World(WorldEvent::Chat { message, .. }) => {
                    println!("[SimPlayer01] Received chat: {message}");
                    chat_echo = Some(message);
                }
                NetEvent::Error(e) => panic!("Unexpected NetBridge error: {e}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(dug_verified, "server must confirm dig at (8, 63, 9)");
    assert!(placed_verified, "server must confirm place at (9, 64, 9)");
    assert!(acked_seqs.contains(&dig_seq), "dig sequence ack missing");
    assert!(acked_seqs.contains(&place_seq), "place sequence ack missing");
    assert!(hurt_101, "entity #101 hurt animation missing");
    assert_eq!(
        chat_echo.as_deref(),
        Some("[Server] <SimPlayer01> Hello from SimPlayer01!")
    );
    assert_eq!(world.get_block(8, 63, 9), blocks::AIR);
    assert_eq!(world.get_block(9, 64, 9), blocks::STONE);

    // Re-mesh updated surface section (0, 4, 0) where the new stone block was placed at (9, 64, 9)
    let placed_mesh = mesh_section(&world, &registry, SectionPos::new(0, 4, 0));
    assert!(
        !placed_mesh.vertices.is_empty(),
        "placed block at (9, 64, 9) must generate visible mesh geometry"
    );

    let (rx_total, tx_total) = bridge.packet_totals();
    drop(bridge); // Graceful TCP disconnect
    rt.block_on(async {
        let _ = tokio::time::timeout(Duration::from_secs(2), server_handle).await;
    });

    // 6. Verify authoritative server telemetry
    let t = telemetry.lock().unwrap();
    assert_eq!(t.username, "SimPlayer01");
    assert_eq!(t.confirm_teleport_id, Some(42));
    assert_eq!(t.keep_alive_echoed, Some(0x55AA_1234));
    assert!(t.chunk_batch_ack_cpt.is_some());
    assert!(t.move_packets >= 30, "expected >=30 MovePlayerPosRot packets, got {}", t.move_packets);
    assert!(t.max_y > 65.0);
    assert_eq!(t.carried_slot, Some(2));
    assert!(t.swings >= 1);
    assert_eq!(t.dug_blocks, vec![(8, 63, 9)]);
    assert_eq!(t.placed_blocks, vec![(9, 64, 9)]);
    assert_eq!(t.attacked_entities, vec![101]);
    assert_eq!(t.chat_messages, vec!["Hello from SimPlayer01!".to_owned()]);

    println!(
        "[Summary] PASS! rx={rx_total} tx={tx_total} | moves={} | peak_y={:.2} | dig={:?} | place={:?} | attack={:?}",
        t.move_packets, t.max_y, t.dug_blocks, t.placed_blocks, t.attacked_entities
    );
}
