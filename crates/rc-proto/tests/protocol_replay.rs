//! Protocol replay & roundtrip integration test suite for Minecraft Java Edition 26.4.1 (protocol 779).
//!
//! Covers all 7 core domains required by F41 (v121):
//! 1. Handshake & Login -> Configuration -> Play framing/state-machine
//! 2. Configuration RegistryData & UpdateTags
//! 3. Chunk sections (779 fixed-size long arrays + fluid_count), LightData, block updates & block entities
//! 4. Entity spawn, 26.4.1 VecDelta movement, teleport, velocity, attributes, mob effects, hurt & removal
//! 5. 26.4.1 structured Item Data Components, tooltips & C2S container/workstation packets
//! 6. Rich Text Components (JSON & Network NBT, style inheritance, SystemChat, ActionBar, BossBar, Disconnect)
//! 7. Cross-server Transfer (`HandshakeIntent::Transfer`, `TransferServer`, `StoreCookie`, `CookieRequest` loopback)

use std::collections::HashMap;
use std::time::Duration;

use rc_proto::chunk::SECTION_VOLUME;
use rc_proto::conn::{
    ConnState, VanillaClientConn, offline_uuid_bytes, pack_block_pos, unpack_block_pos,
};
use rc_proto::item_components::{
    ItemRarity, build_item_tooltip, durability_bar_color, roman_numeral,
};
use rc_proto::java_registry::{VanillaRegistryStore, srgb_u32_to_linear};
use rc_proto::light_packet::{
    CompactNibbleArray, LIGHT_SECTION_BYTES, LightBitSet, LightData, UpdateLightPacket, nibble_set,
};
use rc_proto::play_send::{
    MoveFlags, SlotItem, encode_confirm_teleport, encode_container_click,
    encode_move_player_pos_rot, encode_rename_item, encode_set_beacon,
};
use rc_proto::text_component::{
    ClickEvent, HoverEvent, TextContent, decode_network_text_component, flatten_text_component,
    parse_text_component_json, parse_text_component_nbt, spans_plain_text,
};
use rc_proto::{
    BossBarAction, ChatTrustKind, HandshakeIntent, HandshakePacket, JAVA_LATEST_PROTOCOL,
    JAVA_LATEST_VERSION, PlayerPositionSync, WorldEvent, decode_compressed, frame_compressed,
    frame_uncompressed, read_string, read_varint, read_varint_async, write_string, write_varint,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

// ---------------------------------------------------------------------------
// Minimal Network NBT helpers for test payload construction
// ---------------------------------------------------------------------------

fn write_nbt_utf8(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn write_nbt_string_field(out: &mut Vec<u8>, name: &str, value: &str) {
    out.push(0x08); // TAG_String
    write_nbt_utf8(out, name);
    write_nbt_utf8(out, value);
}

fn write_nbt_int_field(out: &mut Vec<u8>, name: &str, value: i32) {
    out.push(0x03); // TAG_Int
    write_nbt_utf8(out, name);
    out.extend_from_slice(&value.to_be_bytes());
}

fn write_nbt_float_field(out: &mut Vec<u8>, name: &str, value: f32) {
    out.push(0x05); // TAG_Float
    write_nbt_utf8(out, name);
    out.extend_from_slice(&value.to_be_bytes());
}

fn write_nbt_byte_field(out: &mut Vec<u8>, name: &str, value: i8) {
    out.push(0x01); // TAG_Byte
    write_nbt_utf8(out, name);
    out.push(value as u8);
}

/// Encode a Network NBT root string tag (`0x08` + u16 len + UTF-8 bytes).
fn write_network_nbt_string(out: &mut Vec<u8>, text: &str) {
    out.push(0x08);
    write_nbt_utf8(out, text);
}

/// Encode a Network NBT root compound (`0x0A` without root name, body, `0x00`).
fn build_network_nbt_compound(write_fields: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = vec![0x0A];
    write_fields(&mut out);
    out.push(0x00);
    out
}

/// Pack a 26.4.1 section position `(sx: 22b, sz: 22b, sy: 20b)`.
fn pack_section_pos(sx: i32, sy: i32, sz: i32) -> i64 {
    (((sx as i64) & 0x3F_FFFF) << 42) | (((sz as i64) & 0x3F_FFFF) << 20) | ((sy as i64) & 0xF_FFFF)
}

/// Write a Minecraft VarLong (up to 10 bytes).
fn write_varlong(out: &mut Vec<u8>, value: i64) {
    let mut u = value as u64;
    loop {
        if (u & !0x7F) == 0 {
            out.push(u as u8);
            break;
        }
        out.push(((u & 0x7F) | 0x80) as u8);
        u >>= 7;
    }
}

/// Read one uncompressed framed packet from an async stream.
async fn read_framed_uncompressed<R: AsyncReadExt + Unpin>(r: &mut R) -> Vec<u8> {
    let len = read_varint_async(r).await.expect("frame length") as usize;
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).await.expect("frame body");
    buf
}

fn assert_rgb_close(actual: [f32; 3], expected_srgb: u32) {
    let expected = srgb_u32_to_linear(expected_srgb);
    for i in 0..3 {
        assert!(
            (actual[i] - expected[i]).abs() < 1e-4,
            "channel {i}: actual {} != expected {} (0x{expected_srgb:06X})",
            actual[i],
            expected[i]
        );
    }
}

// ---------------------------------------------------------------------------
// 1. Handshake & Login -> Configuration -> Play Replay
// ---------------------------------------------------------------------------

#[test]
fn replay_handshake_intents_and_26_4_host_normalization() {
    assert_eq!(JAVA_LATEST_VERSION, "26.4.1");
    assert_eq!(JAVA_LATEST_PROTOCOL, 779);

    for (intent, expected_code, raw_host, expected_host) in [
        (
            HandshakeIntent::Status,
            1,
            "play.example.net",
            "play.example.net",
        ),
        (
            HandshakeIntent::Login,
            2,
            "realm42@play.example.net",
            "play.example.net?_id=realm42",
        ),
        (
            HandshakeIntent::Transfer,
            3,
            "lobby@node2.example.net",
            "node2.example.net?_id=lobby",
        ),
    ] {
        let pkt = HandshakePacket {
            protocol_version: JAVA_LATEST_PROTOCOL,
            server_address: raw_host.to_owned(),
            server_port: 25565,
            intent,
        };
        let framed = pkt.encode_framed();
        let mut c = 0;
        let frame_len = read_varint(&framed, &mut c).unwrap() as usize;
        assert_eq!(c + frame_len, framed.len());
        assert_eq!(read_varint(&framed, &mut c).unwrap(), 0x00);
        assert_eq!(read_varint(&framed, &mut c).unwrap(), 779);
        assert_eq!(read_string(&framed, &mut c, 255).unwrap(), expected_host);
        let port = u16::from_be_bytes([framed[c], framed[c + 1]]);
        c += 2;
        assert_eq!(port, 25565);
        assert_eq!(read_varint(&framed, &mut c).unwrap(), expected_code);
        assert_eq!(c, framed.len());
    }

    // Verify compressed framing roundtrip across both below-threshold and zlib paths.
    let small_payload = vec![0x2E, 0, 0, 0, 0, 0, 0, 0, 99];
    let small_frame = frame_compressed(&small_payload, 256).unwrap();
    let mut c = 0;
    let len = read_varint(&small_frame, &mut c).unwrap() as usize;
    assert_eq!(
        decode_compressed(&small_frame[c..c + len]).unwrap(),
        small_payload
    );

    let large_payload = vec![0x5A; 2048];
    let large_frame = frame_compressed(&large_payload, 256).unwrap();
    assert!(large_frame.len() < large_payload.len());
    let mut c2 = 0;
    let len2 = read_varint(&large_frame, &mut c2).unwrap() as usize;
    assert_eq!(
        decode_compressed(&large_frame[c2..c2 + len2]).unwrap(),
        large_payload
    );
}

#[tokio::test]
async fn replay_handshake_login_config_to_play_loopback_779() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();

        // Expect Handshake (0x00, proto 779, Login=2)
        let hs = read_framed_uncompressed(&mut sock).await;
        let mut c = 0;
        assert_eq!(read_varint(&hs, &mut c).unwrap(), 0x00);
        assert_eq!(read_varint(&hs, &mut c).unwrap(), JAVA_LATEST_PROTOCOL);
        assert_eq!(read_string(&hs, &mut c, 255).unwrap(), "127.0.0.1");
        c += 2; // port
        assert_eq!(
            read_varint(&hs, &mut c).unwrap(),
            HandshakeIntent::Login as i32
        );

        // Expect Login Start (0x00, username, offline UUID v3)
        let login_start = read_framed_uncompressed(&mut sock).await;
        let mut lc = 0;
        assert_eq!(read_varint(&login_start, &mut lc).unwrap(), 0x00);
        let username = read_string(&login_start, &mut lc, 16).unwrap();
        assert_eq!(username, "ReplayTester");
        assert_eq!(
            &login_start[lc..lc + 16],
            &offline_uuid_bytes("ReplayTester")
        );

        // Send Login Success (0x02): UUID + username + 0 properties
        let mut ls = Vec::new();
        write_varint(&mut ls, 0x02);
        ls.extend_from_slice(&offline_uuid_bytes("ReplayTester"));
        write_string(&mut ls, "ReplayTester");
        write_varint(&mut ls, 0);
        sock.write_all(&frame_uncompressed(&ls)).await.unwrap();

        // Expect Login Acknowledged (0x03)
        let ack = read_framed_uncompressed(&mut sock).await;
        assert_eq!(ack, [0x03]);

        // Send Configuration RegistryData (0x07) with one biome entry
        let mut reg = Vec::new();
        write_varint(&mut reg, 0x07);
        write_string(&mut reg, "minecraft:worldgen/biome");
        write_varint(&mut reg, 1);
        write_string(&mut reg, "minecraft:plains");
        reg.push(1); // has_data = true
        reg.extend_from_slice(&build_network_nbt_compound(|b| {
            write_nbt_float_field(b, "temperature", 0.8);
            write_nbt_float_field(b, "downfall", 0.4);
            b.push(0x0A); // effects compound
            write_nbt_utf8(b, "effects");
            write_nbt_int_field(b, "sky_color", 0x78A7FF);
            write_nbt_int_field(b, "fog_color", 0xC0D8FF);
            write_nbt_int_field(b, "water_color", 0x3F76E4);
            b.push(0x00);
        }));
        sock.write_all(&frame_uncompressed(&reg)).await.unwrap();

        // Send Configuration UpdateTags (0x0E on protocol 779)
        let mut tags = Vec::new();
        write_varint(&mut tags, 0x0E);
        write_varint(&mut tags, 1); // 1 registry
        write_string(&mut tags, "minecraft:block");
        write_varint(&mut tags, 1); // 1 tag
        write_string(&mut tags, "minecraft:logs");
        write_varint(&mut tags, 2); // 2 block IDs
        write_varint(&mut tags, 17);
        write_varint(&mut tags, 162);
        sock.write_all(&frame_uncompressed(&tags)).await.unwrap();

        // Send Finish Configuration (0x03)
        sock.write_all(&frame_uncompressed(&[0x03])).await.unwrap();

        // Drain client configuration packets until FinishConfigurationAck (0x03)
        loop {
            let pkt = read_framed_uncompressed(&mut sock).await;
            let mut pc = 0;
            if read_varint(&pkt, &mut pc).unwrap() == 0x03 {
                break;
            }
        }
    });

    let mut conn = VanillaClientConn::connect_with_session_and_intent(
        "127.0.0.1",
        addr.port(),
        JAVA_LATEST_PROTOCOL,
        "ReplayTester",
        None,
        HandshakeIntent::Login,
        Duration::from_secs(3),
    )
    .await
    .expect("handshake + login start");

    conn.complete_login_to_play(Duration::from_secs(3))
        .await
        .expect("enter play");
    server.await.unwrap();

    assert_eq!(conn.state(), ConnState::Play);
    assert_eq!(conn.protocol_version(), JAVA_LATEST_PROTOCOL);
    assert_eq!(
        conn.registry()
            .registry_entry_count("minecraft:worldgen/biome"),
        1
    );
    let plains = conn
        .registry()
        .biome_by_name("minecraft:plains")
        .expect("plains biome");
    assert_rgb_close(plains.sky_color, 0x78A7FF);
    assert_rgb_close(plains.water_color, 0x3F76E4);
    assert!(conn.registry().block_has_tag("minecraft:logs", 17));
    assert!(conn.registry().block_has_tag("minecraft:logs", 162));
    assert!(!conn.registry().block_has_tag("minecraft:logs", 1));
}

// ---------------------------------------------------------------------------
// 2. RegistryData & UpdateTags Replay
// ---------------------------------------------------------------------------

#[test]
fn replay_registry_data_and_update_tags_26_4_1() {
    let mut store = VanillaRegistryStore::default();

    // 2a. Biome registry (hex string colors + numeric colors)
    let mut biome_body = Vec::new();
    write_string(&mut biome_body, "minecraft:worldgen/biome");
    write_varint(&mut biome_body, 2);
    write_string(&mut biome_body, "minecraft:cherry_grove");
    biome_body.push(1);
    biome_body.extend_from_slice(&build_network_nbt_compound(|b| {
        write_nbt_float_field(b, "temperature", 0.5);
        write_nbt_float_field(b, "downfall", 0.8);
        b.push(0x0A);
        write_nbt_utf8(b, "effects");
        write_nbt_string_field(b, "sky_color", "#7FA1FF");
        write_nbt_string_field(b, "water_color", "#5DB7EF");
        write_nbt_string_field(b, "grass_color", "#B6DB61");
        b.push(0x00);
    }));
    write_string(&mut biome_body, "minecraft:nether_wastes");
    biome_body.push(0); // no NBT payload -> vanilla default
    VanillaClientConn::parse_registry_data_packet(&biome_body, &mut store).unwrap();

    assert_eq!(store.registry_entry_count("minecraft:worldgen/biome"), 2);
    let cherry = store
        .biome_by_network_id(0)
        .expect("cherry_grove at network_id 0");
    assert_eq!(cherry.id, "minecraft:cherry_grove");
    assert_rgb_close(cherry.sky_color, 0x7FA1FF);
    assert_rgb_close(cherry.water_color, 0x5DB7EF);
    assert_rgb_close(cherry.grass_color.expect("cherry grass_color"), 0xB6DB61);
    assert!(store.biome_by_name("minecraft:nether_wastes").is_some());

    // 2b. DimensionType registry
    let mut dim_body = Vec::new();
    write_string(&mut dim_body, "minecraft:dimension_type");
    write_varint(&mut dim_body, 1);
    write_string(&mut dim_body, "minecraft:overworld");
    dim_body.push(1);
    dim_body.extend_from_slice(&build_network_nbt_compound(|b| {
        write_nbt_int_field(b, "min_y", -64);
        write_nbt_int_field(b, "height", 384);
        write_nbt_byte_field(b, "has_skylight", 1);
        write_nbt_byte_field(b, "has_ceiling", 0);
        write_nbt_float_field(b, "ambient_light", 0.0);
    }));
    VanillaClientConn::parse_registry_data_packet(&dim_body, &mut store).unwrap();
    let overworld = store
        .dimension_type_by_name("minecraft:overworld")
        .expect("overworld dim");
    assert_eq!(overworld.min_y, -64);
    assert_eq!(overworld.height, 384);
    assert_eq!(overworld.section_count(), 24);
    assert!(overworld.has_skylight);

    // 2c. PaintingVariant registry
    let mut paint_body = Vec::new();
    write_string(&mut paint_body, "minecraft:painting_variant");
    write_varint(&mut paint_body, 1);
    write_string(&mut paint_body, "minecraft:kebab");
    paint_body.push(1);
    paint_body.extend_from_slice(&build_network_nbt_compound(|b| {
        write_nbt_string_field(b, "asset_id", "minecraft:kebab");
        write_nbt_int_field(b, "width", 1);
        write_nbt_int_field(b, "height", 1);
    }));
    VanillaClientConn::parse_registry_data_packet(&paint_body, &mut store).unwrap();
    let kebab = store
        .painting_variant_by_network_id(0)
        .expect("kebab painting");
    assert_eq!(kebab.asset_id, "minecraft:kebab");
    assert_eq!((kebab.width, kebab.height), (1, 1));

    // 2d. UpdateTags
    let mut tags_body = Vec::new();
    write_varint(&mut tags_body, 1);
    write_string(&mut tags_body, "minecraft:block");
    write_varint(&mut tags_body, 1);
    write_string(&mut tags_body, "minecraft:mineable/pickaxe");
    write_varint(&mut tags_body, 3);
    write_varint(&mut tags_body, 1);
    write_varint(&mut tags_body, 4);
    write_varint(&mut tags_body, 49);
    VanillaClientConn::parse_update_tags_packet(&tags_body, &mut store).unwrap();
    assert!(store.block_has_tag("minecraft:mineable/pickaxe", 49));
    assert!(!store.block_has_tag("minecraft:mineable/pickaxe", 2));
}

// ---------------------------------------------------------------------------
// 3. Chunk (26.4.1), LightData, Block Updates & Block Entities Replay
// ---------------------------------------------------------------------------

#[test]
fn replay_chunk_779_light_and_block_updates() {
    // Build 2 sections for protocol 779:
    // Section 0: single-valued stone (state_id=1), single-valued biome (id=7)
    // Section 1: indirect bpe=4 (16 entries/long -> 256 longs, NO long_count prefix in 779!)
    //            palette [0 (air), 9 (grass_block), 10 (dirt)]
    let mut section_bytes = Vec::new();

    // Section 0
    section_bytes.extend_from_slice(&4096i16.to_be_bytes()); // block_count
    section_bytes.extend_from_slice(&0i16.to_be_bytes()); // fluid_count (26.4.1)
    section_bytes.push(0u8); // bpe = 0 (single-valued)
    write_varint(&mut section_bytes, 1); // stone
    section_bytes.push(0u8); // biome bpe = 0
    write_varint(&mut section_bytes, 7); // biome id 7

    // Section 1
    section_bytes.extend_from_slice(&2i16.to_be_bytes()); // block_count
    section_bytes.extend_from_slice(&0i16.to_be_bytes()); // fluid_count (26.4.1)
    section_bytes.push(4u8); // bpe = 4 -> 16 entries per u64 -> 256 u64s
    write_varint(&mut section_bytes, 3); // palette len
    write_varint(&mut section_bytes, 0); // idx 0 -> air
    write_varint(&mut section_bytes, 9); // idx 1 -> grass_block
    write_varint(&mut section_bytes, 10); // idx 2 -> dirt
    for word_idx in 0..256usize {
        // Put idx 1 at voxel 0 (bits 0..4) and idx 2 at voxel 1 (bits 4..8) in word 0
        let word: u64 = if word_idx == 0 {
            (1u64) | (2u64 << 4)
        } else {
            0
        };
        section_bytes.extend_from_slice(&word.to_be_bytes());
    }
    section_bytes.push(0u8); // biome bpe = 0
    write_varint(&mut section_bytes, 12);

    // Assemble LevelChunkWithLight body (protocol 779)
    let mut chunk_body = Vec::new();
    chunk_body.extend_from_slice(&(-3i32).to_be_bytes()); // chunk_x
    chunk_body.extend_from_slice(&5i32.to_be_bytes()); // chunk_z
    write_varint(&mut chunk_body, 1); // 1 heightmap
    write_varint(&mut chunk_body, 4); // MOTION_BLOCKING
    write_varint(&mut chunk_body, 1); // 1 long
    chunk_body.extend_from_slice(&0i64.to_be_bytes());
    write_varint(&mut chunk_body, section_bytes.len() as i32);
    chunk_body.extend_from_slice(&section_bytes);

    // 1 BlockEntity: Sign at local (2, 65, 3) -> world (-46, 65, 83)
    write_varint(&mut chunk_body, 1);
    chunk_body.push((2u8 << 4) | 3u8); // packed_xz
    chunk_body.extend_from_slice(&65i16.to_be_bytes()); // y
    write_varint(&mut chunk_body, 7); // sign block entity type
    chunk_body.extend_from_slice(&build_network_nbt_compound(|b| {
        b.push(0x0A); // front_text compound
        write_nbt_utf8(b, "front_text");
        write_nbt_string_field(b, "color", "black");
        b.push(0x09); // TAG_List "messages" of TAG_String (0x08), len 1
        write_nbt_utf8(b, "messages");
        b.push(0x08);
        b.extend_from_slice(&1i32.to_be_bytes());
        write_nbt_utf8(b, "Hello 26.4.1");
        b.push(0x00); // end front_text
    }));

    let decoded =
        VanillaClientConn::parse_chunk_data_779(&chunk_body, 2).expect("decode 779 chunk");
    assert_eq!((decoded.chunk_x, decoded.chunk_z), (-3, 5));
    assert_eq!(decoded.sections.len(), 2);
    assert_eq!(decoded.sections[0].block_count, 4096);
    assert_eq!(decoded.sections[0].states.len(), SECTION_VOLUME);
    assert_eq!(decoded.sections[0].states[0], 1);
    assert_eq!(decoded.sections[0].primary_biome, Some(7));
    assert_eq!(decoded.sections[1].states[0], 9);
    assert_eq!(decoded.sections[1].states[1], 10);
    assert_eq!(decoded.sections[1].states[2], 0);
    assert_eq!(decoded.sections[1].primary_biome, Some(12));
    assert_eq!(decoded.block_entities.len(), 1);
    assert_eq!(
        (
            decoded.block_entities[0].x,
            decoded.block_entities[0].y,
            decoded.block_entities[0].z
        ),
        (-46, 65, 83)
    );
    let sign = decoded.block_entities[0]
        .sign_text
        .as_ref()
        .expect("sign NBT parsed");
    assert_eq!(sign.front_text.lines[0], "Hello 26.4.1");

    // LightData / UpdateLightPacket roundtrip
    let mut raw_sky = [0u8; LIGHT_SECTION_BYTES];
    nibble_set(&mut raw_sky, 3, 4, 5, 14);
    let light_pkt = UpdateLightPacket {
        chunk_x: -3,
        chunk_z: 5,
        light: LightData {
            sky_y_mask: LightBitSet::from_u64(0b10),
            block_y_mask: LightBitSet::from_u64(0b01),
            empty_sky_y_mask: LightBitSet::from_u64(0),
            empty_block_y_mask: LightBitSet::from_u64(0),
            sky_updates: vec![CompactNibbleArray::from_wire_slice(&raw_sky)],
            block_updates: vec![CompactNibbleArray::Uniform(11)],
        },
    };
    let light_wire = light_pkt.encode();
    let light_dec = VanillaClientConn::parse_update_light_packet(&light_wire).unwrap();
    assert_eq!((light_dec.chunk_x, light_dec.chunk_z), (-3, 5));
    assert_eq!(light_dec.light.sky_updates[0].get_nibble(3, 4, 5), 14);
    assert_eq!(light_dec.light.block_updates[0].get_nibble(0, 0, 0), 11);

    // BlockUpdate (0x09), SectionBlocksUpdate, ChunkBatchFinished (0x0C), BlockChangedAck (0x04)
    let packed = pack_block_pos(-123, 64, 456);
    assert_eq!(unpack_block_pos(packed), (-123, 64, 456));
    let mut bu = Vec::new();
    bu.extend_from_slice(&packed.to_be_bytes());
    write_varint(&mut bu, 245);
    match VanillaClientConn::parse_play_event_779(0x09, &bu).unwrap() {
        Some(WorldEvent::BlockChanged { x, y, z, state_id }) => {
            assert_eq!((x, y, z, state_id), (-123, 64, 456, 245));
        }
        other => panic!("expected BlockChanged, got {other:?}"),
    }

    let mut sbu = Vec::new();
    sbu.extend_from_slice(&pack_section_pos(1, 4, -2).to_be_bytes());
    write_varint(&mut sbu, 1);
    let entry = (33u64 << 12) | (5u64 << 8) | (6u64 << 4) | 7u64;
    write_varlong(&mut sbu, entry as i64);
    let changes = VanillaClientConn::parse_section_blocks_update(&sbu).unwrap();
    assert_eq!(changes, vec![(21, 71, -26, 33)]);

    let mut cbf = Vec::new();
    write_varint(&mut cbf, 12);
    assert!(matches!(
        VanillaClientConn::parse_play_event_779(0x0C, &cbf).unwrap(),
        Some(WorldEvent::ChunkBatchFinished { batch_size: 12 })
    ));

    let mut ack = Vec::new();
    write_varint(&mut ack, 77);
    assert!(matches!(
        VanillaClientConn::parse_play_event_779(0x04, &ack).unwrap(),
        Some(WorldEvent::BlockChangedAck { sequence: 77 })
    ));
}

// ---------------------------------------------------------------------------
// 4. Entity & Player Position Sync Replay (26.4.1)
// ---------------------------------------------------------------------------

#[test]
fn replay_entity_packets_and_position_sync_779() {
    // 4a. AddEntity (0x01)
    let uuid = [0x11u8; 16];
    let mut add = Vec::new();
    write_varint(&mut add, 101); // entity_id
    add.extend_from_slice(&uuid);
    write_varint(&mut add, 148); // entity_type
    add.extend_from_slice(&12.5f64.to_be_bytes());
    add.extend_from_slice(&64.0f64.to_be_bytes());
    add.extend_from_slice(&(-8.25f64).to_be_bytes());
    add.extend_from_slice(&[0, 0, 0]); // pitch, yaw, head_yaw
    write_varint(&mut add, 0); // data
    add.extend_from_slice(&[0; 6]); // vx, vy, vz
    match VanillaClientConn::parse_play_event_779(0x01, &add).unwrap() {
        Some(WorldEvent::EntitySpawn {
            id,
            uuid: u,
            entity_type,
            x,
            y,
            z,
        }) => {
            assert_eq!((id, u, entity_type), (101, uuid, 148));
            assert!((x - 12.5).abs() < 1e-6 && (y - 64.0).abs() < 1e-6 && (z + 8.25).abs() < 1e-6);
        }
        other => panic!("expected EntitySpawn, got {other:?}"),
    }

    // 4b. MoveEntityPos (0x37 on 779) — 26.4.1 multi-step VecDelta (step_count=2)
    let mut mv = Vec::new();
    write_varint(&mut mv, 101);
    write_varint(&mut mv, (2 << 1) | 1); // step_count = 2, onGround = true
    mv.push(1); // startImmediately = true
    write_varint(&mut mv, 1); // ticks
    mv.extend_from_slice(&4096i16.to_be_bytes()); // +1.0
    mv.extend_from_slice(&0i16.to_be_bytes());
    mv.extend_from_slice(&(-2048i16).to_be_bytes()); // -0.5
    write_varint(&mut mv, 2); // ticks
    mv.extend_from_slice(&2048i16.to_be_bytes()); // +0.5
    mv.extend_from_slice(&4096i16.to_be_bytes()); // +1.0
    mv.extend_from_slice(&0i16.to_be_bytes());
    match VanillaClientConn::parse_play_event_779(0x37, &mv).unwrap() {
        Some(WorldEvent::EntityMoveDelta { id, dx, dy, dz }) => {
            assert_eq!(id, 101);
            assert!((dx - 1.5).abs() < 1e-6);
            assert!((dy - 1.0).abs() < 1e-6);
            assert!((dz + 0.5).abs() < 1e-6);
        }
        other => panic!("expected EntityMoveDelta, got {other:?}"),
    }

    // 4c. TeleportEntity (0x81 on 779)
    let mut tp = Vec::new();
    write_varint(&mut tp, 101);
    tp.extend_from_slice(&100.0f64.to_be_bytes());
    tp.extend_from_slice(&70.0f64.to_be_bytes());
    tp.extend_from_slice(&(-50.0f64).to_be_bytes());
    match VanillaClientConn::parse_play_event_779(0x81, &tp).unwrap() {
        Some(WorldEvent::EntityMove { id, x, y, z }) => {
            assert_eq!(id, 101);
            assert!((x - 100.0).abs() < 1e-6 && (y - 70.0).abs() < 1e-6 && (z + 50.0).abs() < 1e-6);
        }
        other => panic!("expected EntityMove, got {other:?}"),
    }

    // 4d. SetEntityMotion (0x68 on 779, Java 26.4.1 LpVec3 wire format)
    let mut vel_zero = Vec::new();
    write_varint(&mut vel_zero, 101);
    vel_zero.push(0x00); // LpVec3 zero-velocity shorthand
    match VanillaClientConn::parse_play_event_779(0x68, &vel_zero).unwrap() {
        Some(WorldEvent::EntityVelocity { id, vx, vy, vz }) => {
            assert_eq!(id, 101);
            assert!(vx.abs() < 1e-6 && vy.abs() < 1e-6 && vz.abs() < 1e-6);
        }
        other => panic!("expected zero EntityVelocity, got {other:?}"),
    }
    let pack_lp = |v: f64, scale: f64| -> u64 {
        (((v / scale) * 0.5 + 0.5) * 32766.0).round().clamp(0.0, 32767.0) as u64
    };
    let packed: u64 = 1u64
        | (pack_lp(0.5, 1.0) << 3)
        | (pack_lp(1.0, 1.0) << 18)
        | (pack_lp(-0.5, 1.0) << 33);
    let mut vel = Vec::new();
    write_varint(&mut vel, 101);
    vel.push((packed & 0xFF) as u8);
    vel.push(((packed >> 8) & 0xFF) as u8);
    vel.extend_from_slice(&(((packed >> 16) as u32).to_be_bytes()));
    match VanillaClientConn::parse_play_event_779(0x68, &vel).unwrap() {
        Some(WorldEvent::EntityVelocity { id, vx, vy, vz }) => {
            assert_eq!(id, 101);
            assert!((vx - 0.5).abs() < 1e-3 && (vy - 1.0).abs() < 1e-3 && (vz + 0.5).abs() < 1e-3);
        }
        other => panic!("expected EntityVelocity, got {other:?}"),
    }

    // 4e. UpdateMobEffect (0x88) & RemoveMobEffect (0x50) & HurtAnimation (0x2C) & RemoveEntities (0x4F)
    let mut eff = Vec::new();
    write_varint(&mut eff, 101);
    write_varint(&mut eff, 1); // speed
    write_varint(&mut eff, 2); // amp
    write_varint(&mut eff, 600); // duration
    eff.push(0x03);
    assert!(matches!(
        VanillaClientConn::parse_play_event_779(0x88, &eff).unwrap(),
        Some(WorldEvent::UpdateMobEffect {
            entity_id: 101,
            effect_id: 1,
            amplifier: 2,
            duration: 600,
            flags: 0x03
        })
    ));

    let mut reff = Vec::new();
    write_varint(&mut reff, 101);
    write_varint(&mut reff, 1);
    assert!(matches!(
        VanillaClientConn::parse_play_event_779(0x50, &reff).unwrap(),
        Some(WorldEvent::RemoveMobEffect {
            entity_id: 101,
            effect_id: 1
        })
    ));

    let mut hurt = Vec::new();
    write_varint(&mut hurt, 101);
    hurt.extend_from_slice(&45.0f32.to_be_bytes());
    assert!(matches!(
        VanillaClientConn::parse_play_event_779(0x2C, &hurt).unwrap(),
        Some(WorldEvent::HurtAnimation { id: 101, yaw }) if (yaw - 45.0).abs() < 1e-4
    ));

    let mut rem = Vec::new();
    write_varint(&mut rem, 2);
    write_varint(&mut rem, 101);
    write_varint(&mut rem, 102);
    match VanillaClientConn::parse_play_event_779(0x4F, &rem).unwrap() {
        Some(WorldEvent::EntityRemove { ids }) => assert_eq!(ids, vec![101, 102]),
        other => panic!("expected EntityRemove, got {other:?}"),
    }

    // 4f. SynchronizePlayerPosition (0x4A) + C2S ConfirmTeleport & MovePlayerPosRot roundtrip
    let mut sync = Vec::new();
    write_varint(&mut sync, 9); // teleport_id
    sync.extend_from_slice(&5.0f64.to_be_bytes()); // dx (relative)
    sync.extend_from_slice(&72.0f64.to_be_bytes()); // abs y
    sync.extend_from_slice(&(-10.0f64).to_be_bytes()); // abs z
    sync.extend_from_slice(&0.5f64.to_be_bytes()); // vx
    sync.extend_from_slice(&0.0f64.to_be_bytes()); // vy
    sync.extend_from_slice(&0.0f64.to_be_bytes()); // vz
    sync.extend_from_slice(&90.0f32.to_be_bytes()); // yaw
    sync.extend_from_slice(&15.0f32.to_be_bytes()); // pitch
    sync.extend_from_slice(&PlayerPositionSync::REL_X.to_be_bytes());
    let parsed_sync = VanillaClientConn::parse_player_position_sync(&sync).unwrap();
    let (new_pos, _, new_yaw, new_pitch) =
        parsed_sync.apply_to([10.0, 60.0, 0.0], [0.0; 3], 0.0, 0.0);
    assert!(
        (new_pos[0] - 15.0).abs() < 1e-6
            && (new_pos[1] - 72.0).abs() < 1e-6
            && (new_pos[2] + 10.0).abs() < 1e-6
    );
    assert!((new_yaw - 90.0).abs() < 1e-4 && (new_pitch - 15.0).abs() < 1e-4);

    let c2s_confirm = encode_confirm_teleport(
        JAVA_LATEST_PROTOCOL,
        9,
        new_pos[0],
        new_pos[1],
        new_pos[2],
        new_yaw,
        new_pitch,
    );
    let mut cc = 0;
    assert_eq!(read_varint(&c2s_confirm, &mut cc).unwrap(), 0x00);
    assert_eq!(read_varint(&c2s_confirm, &mut cc).unwrap(), 9);

    let c2s_move = encode_move_player_pos_rot(
        JAVA_LATEST_PROTOCOL,
        new_pos[0],
        new_pos[1],
        new_pos[2],
        new_yaw,
        new_pitch,
        MoveFlags {
            on_ground: true,
            horizontal_collision: false,
        },
    );
    let mut mc = 0;
    let move_id = read_varint(&c2s_move, &mut mc).unwrap();
    assert!(move_id > 0);
    assert_eq!(c2s_move.len() - mc, 8 * 3 + 4 * 2 + 1);
}

// ---------------------------------------------------------------------------
// 5. 26.4.1 Item Data Components & C2S Container Packets Replay
// ---------------------------------------------------------------------------

#[test]
fn replay_item_components_779_and_tooltip() {
    // Build ContainerSetSlot (0x15 on 779) carrying an enchanted, named, damaged diamond sword with lore
    let mut slot_pkt = Vec::new();
    write_varint(&mut slot_pkt, 0); // window_id = player inventory
    write_varint(&mut slot_pkt, 7); // state_id
    slot_pkt.extend_from_slice(&36i16.to_be_bytes()); // hotbar slot 0
    write_varint(&mut slot_pkt, 1); // count = 1
    write_varint(&mut slot_pkt, 815); // item_id
    write_varint(&mut slot_pkt, 7); // 7 added components
    write_varint(&mut slot_pkt, 0); // 0 removed components

    // 2 = max_damage (1561)
    write_varint(&mut slot_pkt, 2);
    write_varint(&mut slot_pkt, 1561);
    // 3 = damage (312)
    write_varint(&mut slot_pkt, 3);
    write_varint(&mut slot_pkt, 312);
    // 4 = unbreakable (0 bytes)
    write_varint(&mut slot_pkt, 4);
    // 5 = custom_name (Network NBT string)
    write_varint(&mut slot_pkt, 5);
    write_network_nbt_string(&mut slot_pkt, "Frostmourne");
    // 9 = lore (1 line Network NBT string)
    write_varint(&mut slot_pkt, 9);
    write_varint(&mut slot_pkt, 1);
    write_network_nbt_string(&mut slot_pkt, "Forged in 26.4.1");
    // 12 = rarity (3 = Epic)
    write_varint(&mut slot_pkt, 12);
    write_varint(&mut slot_pkt, 3);
    // 13 = enchantments (1 entry: sharpness V)
    write_varint(&mut slot_pkt, 13);
    write_varint(&mut slot_pkt, 1);
    write_varint(&mut slot_pkt, 0); // sharpness
    write_varint(&mut slot_pkt, 5); // level V

    match VanillaClientConn::parse_play_event_779(0x15, &slot_pkt).unwrap() {
        Some(WorldEvent::ContainerSetSlot {
            window_id,
            state_id,
            slot,
            item_count,
            item_id,
            components,
        }) => {
            assert_eq!(
                (window_id, state_id, slot, item_count, item_id),
                (0, 7, 36, 1, 815)
            );
            let comp = components.expect("decoded 26.4.1 components");
            assert_eq!(comp.max_damage, Some(1561));
            assert_eq!(comp.damage, Some(312));
            assert!(comp.unbreakable);
            assert_eq!(comp.rarity, ItemRarity::Epic);
            assert_eq!(comp.enchantments.len(), 1);
            assert_eq!(comp.enchantments[0].1, 5);
            assert_eq!(roman_numeral(5), "V");
            assert!(durability_bar_color(312, 1561).is_some());

            let tooltip = build_item_tooltip(&comp, &|_| None);
            let lines_text: Vec<String> =
                tooltip.lines.iter().map(|l| spans_plain_text(l)).collect();
            assert!(lines_text.iter().any(|s| s.contains("Frostmourne")));
            assert!(lines_text.iter().any(|s| s.contains("Forged in 26.4.1")));
        }
        other => panic!("expected ContainerSetSlot, got {other:?}"),
    }

    // Also verify ContainerSetContent (0x13 on 779) with potion_contents (component 36)
    let mut content_pkt = Vec::new();
    write_varint(&mut content_pkt, 0); // window_id
    write_varint(&mut content_pkt, 8); // state_id
    write_varint(&mut content_pkt, 2); // 2 slots
    write_varint(&mut content_pkt, 0); // slot 0 empty
    write_varint(&mut content_pkt, 1); // slot 1 count = 1
    write_varint(&mut content_pkt, 999); // potion item_id
    write_varint(&mut content_pkt, 1); // 1 added component
    write_varint(&mut content_pkt, 0); // 0 removed
    write_varint(&mut content_pkt, 36); // potion_contents
    content_pkt.push(1); // has_potion = true
    write_varint(&mut content_pkt, 13); // Swiftness
    content_pkt.push(1); // has_color = true
    content_pkt.extend_from_slice(&0x0033EBFFi32.to_be_bytes());
    write_varint(&mut content_pkt, 0); // 0 custom effects
    content_pkt.push(0); // no custom_name
    write_varint(&mut content_pkt, 0); // carried empty

    match VanillaClientConn::parse_play_event_779(0x13, &content_pkt).unwrap() {
        Some(WorldEvent::ContainerSetContent {
            slots,
            slot_components,
            ..
        }) => {
            assert_eq!(slots, vec![(0, 0), (1, 999)]);
            let pcomp = slot_components[1].as_ref().expect("potion component");
            assert_eq!(pcomp.potion_name.as_deref(), Some("Swiftness"));
            assert_eq!(pcomp.potion_color, Some(0x33EBFF));
        }
        other => panic!("expected ContainerSetContent, got {other:?}"),
    }

    // C2S container click, rename item & set beacon roundtrip for 779
    let click = encode_container_click(
        JAVA_LATEST_PROTOCOL,
        2,
        11,
        36,
        0,
        0,
        &[(
            36,
            Some(SlotItem {
                item_id: 815,
                count: 1,
            }),
        )],
        None,
    );
    assert!(!click.is_empty());
    let rename = encode_rename_item(JAVA_LATEST_PROTOCOL, "Frostmourne");
    assert!(rename.ends_with(b"Frostmourne"));
    let beacon = encode_set_beacon(JAVA_LATEST_PROTOCOL, Some(1), Some(10));
    assert!(!beacon.is_empty());
}

// ---------------------------------------------------------------------------
// 6. Rich Text Components (JSON, Network NBT & Play UI Packets) Replay
// ---------------------------------------------------------------------------

#[test]
fn replay_rich_text_components_json_nbt_and_play_packets_779() {
    // 6a. JSON text component with nested extra, hex color, translate, click & hover events
    let json = r##"{
        "text": "[Server] ",
        "color": "#FFAA00",
        "bold": true,
        "extra": [
            {
                "translate": "chat.type.text",
                "color": "aqua",
                "italic": true,
                "with": [
                    {"text": "Alex"},
                    {
                        "text": "click here",
                        "click_event": {"action": "open_url", "url": "https://example.org"},
                        "hover_event": {"action": "show_text", "value": {"text": "Visit docs"}}
                    }
                ]
            }
        ]
    }"##;
    let parsed = parse_text_component_json(json).expect("parse rich JSON component");
    let spans = flatten_text_component(&parsed, &|key| {
        (key == "chat.type.text").then_some("<%s> %s".to_owned())
    });
    assert_eq!(spans_plain_text(&spans), "[Server] <Alex> click here");
    assert!(spans[0].bold);
    assert_eq!(spans[0].color_srgb[0..3], [0xFF, 0xAA, 0x00]);
    let link_span = spans
        .iter()
        .find(|s| s.text == "click here")
        .expect("link span");
    assert!(link_span.italic);
    assert_eq!(
        link_span.click_event,
        Some(ClickEvent::OpenUrl("https://example.org".to_owned()))
    );
    assert_eq!(
        link_span.hover_event,
        Some(HoverEvent::ShowText("Visit docs".to_owned()))
    );

    // 6b. Network NBT compound text component
    let nbt_bytes = build_network_nbt_compound(|b| {
        write_nbt_string_field(b, "text", "Boss ");
        write_nbt_string_field(b, "color", "red");
        write_nbt_byte_field(b, "bold", 1);
    });
    let (nbt_comp, consumed) =
        parse_text_component_nbt(&nbt_bytes).expect("parse NBT text component");
    assert_eq!(consumed, nbt_bytes.len());
    assert_eq!(nbt_comp.content, TextContent::Literal("Boss ".to_owned()));
    assert_eq!(nbt_comp.style.bold, Some(true));

    let mut c = 0;
    let (decoded_comp, plain) = decode_network_text_component(&nbt_bytes, &mut c);
    assert_eq!(plain, "Boss ");
    assert_eq!(decoded_comp.style.bold, Some(true));

    // 6c. Play 779 SystemChat (0x7D) — Chat vs ActionBar
    let mut chat_body = nbt_bytes.clone();
    chat_body.push(0); // overlay = false
    match VanillaClientConn::parse_play_event_779(0x7D, &chat_body).unwrap() {
        Some(WorldEvent::Chat {
            message,
            component,
            trust,
            ..
        }) => {
            assert_eq!(message, "Boss ");
            assert!(component.is_some());
            assert_eq!(trust, ChatTrustKind::System);
        }
        other => panic!("expected Chat, got {other:?}"),
    }

    let mut bar_body = nbt_bytes.clone();
    bar_body.push(1); // overlay = true
    match VanillaClientConn::parse_play_event_779(0x7D, &bar_body).unwrap() {
        Some(WorldEvent::ActionBarText { text, component }) => {
            assert_eq!(text, "Boss ");
            assert!(component.is_some());
        }
        other => panic!("expected ActionBarText, got {other:?}"),
    }

    // 6d. Play 779 BossEvent (0x0A) Add with styled NBT title
    let boss_uuid = [0xAAu8; 16];
    let mut boss_body = Vec::new();
    boss_body.extend_from_slice(&boss_uuid);
    write_varint(&mut boss_body, 0); // Add
    boss_body.extend_from_slice(&nbt_bytes);
    boss_body.extend_from_slice(&0.75f32.to_be_bytes());
    write_varint(&mut boss_body, 1); // color
    write_varint(&mut boss_body, 2); // division
    match VanillaClientConn::parse_play_event_779(0x0A, &boss_body).unwrap() {
        Some(WorldEvent::BossBar {
            uuid,
            action:
                BossBarAction::Add {
                    title,
                    health,
                    color,
                    division,
                    ..
                },
        }) => {
            assert_eq!(uuid, boss_uuid);
            assert_eq!(title, "Boss ");
            assert!((health - 0.75).abs() < 1e-6);
            assert_eq!((color, division), (1, 2));
        }
        other => panic!("expected BossBar::Add, got {other:?}"),
    }

    // 6e. Play 779 Disconnect (0x21) with styled NBT reason
    match VanillaClientConn::parse_play_event_779(0x21, &nbt_bytes).unwrap() {
        Some(WorldEvent::Disconnect { reason, component }) => {
            assert_eq!(reason, "Boss ");
            assert!(component.is_some());
        }
        other => panic!("expected Disconnect, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// 7. Cross-Server Transfer & Cookie Continuity Replay (26.4.1)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn replay_transfer_and_cookie_roundtrip_779() {
    // 7a. Decode Play 779 StoreCookie (0x7B), CookieRequest (0x16), and TransferServer (0x85)
    let mut sc_body = Vec::new();
    write_string(&mut sc_body, "rustcraft:session_token");
    write_varint(&mut sc_body, 4);
    sc_body.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    let (cookie_key, cookie_val) =
        match VanillaClientConn::parse_play_event_779(0x7B, &sc_body).unwrap() {
            Some(WorldEvent::StoreCookie { key, payload }) => (key, payload),
            other => panic!("expected StoreCookie, got {other:?}"),
        };
    assert_eq!(cookie_key, "rustcraft:session_token");
    assert_eq!(cookie_val, vec![0xDE, 0xAD, 0xBE, 0xEF]);

    let mut cr_body = Vec::new();
    write_string(&mut cr_body, "rustcraft:session_token");
    assert!(matches!(
        VanillaClientConn::parse_play_event_779(0x16, &cr_body).unwrap(),
        Some(WorldEvent::CookieRequest { ref key }) if key == "rustcraft:session_token"
    ));

    // Bind Target Server B and encode TransferServer (0x85) pointing to it
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target_port = listener.local_addr().unwrap().port();

    let mut tr_body = Vec::new();
    write_string(&mut tr_body, "127.0.0.1");
    write_varint(&mut tr_body, target_port as i32);
    let (target_host, parsed_port) =
        match VanillaClientConn::parse_play_event_779(0x85, &tr_body).unwrap() {
            Some(WorldEvent::TransferServer { host, port }) => (host, port),
            other => panic!("expected TransferServer, got {other:?}"),
        };
    assert_eq!(
        (target_host.as_str(), parsed_port),
        ("127.0.0.1", target_port)
    );

    // 7b. Loopback Target Server B verifies HandshakeIntent::Transfer (3) and Configuration CookieRequest -> CookieResponse
    let expected_cookie = cookie_val.clone();
    let server_b = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();

        // Handshake must carry intent = Transfer (3)
        let hs = read_framed_uncompressed(&mut sock).await;
        let mut c = 0;
        assert_eq!(read_varint(&hs, &mut c).unwrap(), 0x00);
        assert_eq!(read_varint(&hs, &mut c).unwrap(), JAVA_LATEST_PROTOCOL);
        let _host = read_string(&hs, &mut c, 255).unwrap();
        c += 2;
        assert_eq!(
            read_varint(&hs, &mut c).unwrap(),
            HandshakeIntent::Transfer as i32
        );

        // Login Start -> Login Success -> Login Ack
        let _login_start = read_framed_uncompressed(&mut sock).await;
        let mut ls = Vec::new();
        write_varint(&mut ls, 0x02);
        ls.extend_from_slice(&offline_uuid_bytes("TransferPlayer"));
        write_string(&mut ls, "TransferPlayer");
        write_varint(&mut ls, 0);
        sock.write_all(&frame_uncompressed(&ls)).await.unwrap();
        let ack = read_framed_uncompressed(&mut sock).await;
        assert_eq!(ack, [0x03]);

        // Configuration CookieRequest (0x00)
        let mut req = Vec::new();
        write_varint(&mut req, 0x00);
        write_string(&mut req, "rustcraft:session_token");
        sock.write_all(&frame_uncompressed(&req)).await.unwrap();

        // Read client frames until CookieResponse (0x01) arrives and verify payload
        let mut verified_cookie = false;
        while !verified_cookie {
            let pkt = read_framed_uncompressed(&mut sock).await;
            let mut pc = 0;
            let pid = read_varint(&pkt, &mut pc).unwrap();
            if pid == 0x01 {
                let k = read_string(&pkt, &mut pc, 256).unwrap();
                assert_eq!(k, "rustcraft:session_token");
                assert_eq!(pkt[pc], 1); // has_payload = true
                pc += 1;
                let plen = read_varint(&pkt, &mut pc).unwrap() as usize;
                assert_eq!(&pkt[pc..pc + plen], expected_cookie.as_slice());
                verified_cookie = true;
            }
        }

        // Finish Configuration (0x03)
        sock.write_all(&frame_uncompressed(&[0x03])).await.unwrap();
        loop {
            let pkt = read_framed_uncompressed(&mut sock).await;
            let mut pc = 0;
            if read_varint(&pkt, &mut pc).unwrap() == 0x03 {
                break;
            }
        }
    });

    let mut conn_b = VanillaClientConn::connect_with_session_and_intent(
        &target_host,
        parsed_port,
        JAVA_LATEST_PROTOCOL,
        "TransferPlayer",
        None,
        HandshakeIntent::Transfer,
        Duration::from_secs(3),
    )
    .await
    .expect("transfer connect");

    let mut initial_cookies = HashMap::new();
    initial_cookies.insert(cookie_key, cookie_val);
    conn_b.set_initial_cookies(initial_cookies);

    conn_b
        .complete_login_to_play(Duration::from_secs(3))
        .await
        .expect("transfer enter play");
    server_b.await.unwrap();

    assert_eq!(conn_b.state(), ConnState::Play);
    assert_eq!(
        conn_b.registry().get_cookie("rustcraft:session_token"),
        Some([0xDE, 0xAD, 0xBE, 0xEF].as_slice())
    );
}


#[tokio::test]
async fn replay_login_compression_immediate_779() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let _hs = read_framed_uncompressed(&mut sock).await;
        let _ls = read_framed_uncompressed(&mut sock).await;

        // Send LoginCompression (0x03) with threshold = 16
        let mut comp = Vec::new();
        write_varint(&mut comp, 0x03);
        write_varint(&mut comp, 16);
        sock.write_all(&frame_uncompressed(&comp)).await.unwrap();

        // Immediately send LoginSuccess (0x02) framed with compression threshold = 16!
        let mut ls = Vec::new();
        write_varint(&mut ls, 0x02);
        ls.extend_from_slice(&offline_uuid_bytes("CompUser"));
        write_string(&mut ls, "CompUser");
        write_varint(&mut ls, 0);
        sock.write_all(&frame_compressed(&ls, 16).unwrap())
            .await
            .unwrap();

        // Expect compressed-framed LoginAcknowledged (0x03)
        let pkt_len = read_varint_async(&mut sock).await.unwrap() as usize;
        let mut buf = vec![0u8; pkt_len];
        sock.read_exact(&mut buf).await.unwrap();
        let ack = decode_compressed(&buf).unwrap();
        assert_eq!(ack, vec![0x03]);

        // Read ClientInformation (compressed-framed)
        let ci_len = read_varint_async(&mut sock).await.unwrap() as usize;
        let mut ci_buf = vec![0u8; ci_len];
        sock.read_exact(&mut ci_buf).await.unwrap();
        let ci = decode_compressed(&ci_buf).unwrap();
        assert_eq!(ci[0], 0x00);

        // Send FinishConfiguration (0x03) compressed-framed
        sock.write_all(&frame_compressed(&[0x03], 16).unwrap())
            .await
            .unwrap();
        let fc_len = read_varint_async(&mut sock).await.unwrap() as usize;
        let mut fc_buf = vec![0u8; fc_len];
        sock.read_exact(&mut fc_buf).await.unwrap();
        let fc = decode_compressed(&fc_buf).unwrap();
        assert_eq!(fc, vec![0x03]);
    });

    let mut conn = VanillaClientConn::connect_offline(
        "127.0.0.1",
        port,
        JAVA_LATEST_PROTOCOL,
        "CompUser",
        Duration::from_secs(3),
    )
    .await
    .unwrap();
    conn.complete_login_to_play(Duration::from_secs(3))
        .await
        .unwrap();
    server.await.unwrap();
}

#[test]
fn replay_chunk_779_inline_light_and_spawner_depth_guard() {
    // 1. LevelChunkWithLight (779) with 1 empty section + 0 block entities + inline LightData
    let mut body = Vec::new();
    body.extend_from_slice(&2i32.to_be_bytes()); // chunk_x
    body.extend_from_slice(&(-3i32).to_be_bytes()); // chunk_z
    write_varint(&mut body, 0); // 0 heightmaps
    // 1 section: block_count(i16=0), block paletted single(0, state=0), biome paletted single(0, biome=1)
    let mut sec = Vec::new();
    sec.extend_from_slice(&0i16.to_be_bytes()); // block_count
    sec.extend_from_slice(&0i16.to_be_bytes()); // fluid_count (26.4.1)
    sec.push(0); // block bpe=0
    write_varint(&mut sec, 0);
    sec.push(0); // biome bpe=0
    write_varint(&mut sec, 1);
    write_varint(&mut body, sec.len() as i32);
    body.extend_from_slice(&sec);
    write_varint(&mut body, 0); // 0 block entities
    // Inline LightData: empty bitsets & 0 updates
    for _ in 0..4 {
        write_varint(&mut body, 0); // 0 longs in BitSet
    }
    write_varint(&mut body, 0); // 0 sky arrays
    write_varint(&mut body, 0); // 0 block arrays

    let decoded = VanillaClientConn::parse_chunk_data_779(&body, 1).unwrap();
    assert_eq!(decoded.chunk_x, 2);
    assert_eq!(decoded.chunk_z, -3);
    assert!(decoded.light.is_some(), "inline LightData must be decoded");

    // 2. Spawner NBT recursion guard (>24 nested `entity` compounds must fail cleanly, never stack overflow)
    let mut be_pkt = Vec::new();
    be_pkt.extend_from_slice(&0i64.to_be_bytes()); // packed block pos (0,0,0)
    write_varint(&mut be_pkt, 8); // mob_spawner
    be_pkt.push(0x0A); // root compound
    be_pkt.push(0x0A); // TAG_Compound "SpawnData"
    write_nbt_utf8(&mut be_pkt, "SpawnData");
    for _ in 0..40 {
        be_pkt.push(0x0A);
        write_nbt_utf8(&mut be_pkt, "entity");
    }
    be_pkt.resize(be_pkt.len() + 42, 0x00);
    // parse_play_event(0x07) handles BlockEntityData; must not panic/overflow
    let _ = VanillaClientConn::parse_play_event_779(0x07, &be_pkt);
}

#[test]
fn replay_update_tags_isolation_and_entity_metadata_skin_layers() {
    // 1. UpdateTags isolates registries
    let mut tags = Vec::new();
    write_varint(&mut tags, 2);
    write_string(&mut tags, "minecraft:block");
    write_varint(&mut tags, 1);
    write_string(&mut tags, "minecraft:test_tag");
    write_varint(&mut tags, 1);
    write_varint(&mut tags, 10);
    write_string(&mut tags, "minecraft:item");
    write_varint(&mut tags, 1);
    write_string(&mut tags, "minecraft:test_tag");
    write_varint(&mut tags, 1);
    write_varint(&mut tags, 99);

    let mut store = rc_proto::java_registry::VanillaRegistryStore::default();
    VanillaClientConn::parse_update_tags_packet(&tags, &mut store).unwrap();
    assert!(store.registry_has_tag("minecraft:block", "minecraft:test_tag", 10));
    assert!(!store.registry_has_tag("minecraft:block", "minecraft:test_tag", 99));
    assert!(store.registry_has_tag("minecraft:item", "minecraft:test_tag", 99));
    assert!(store.block_has_tag("minecraft:test_tag", 10));
    assert!(!store.block_has_tag("minecraft:test_tag", 99));

    // 2. SetEntityData: ITEM_STACK with component (damage=5, comp id 3) followed by skin_layers_mask (idx 17)
    let mut meta = Vec::new();
    write_varint(&mut meta, 42); // entity_id
    meta.push(8); // idx 8 (item)
    write_varint(&mut meta, 7); // ITEM_STACK
    write_varint(&mut meta, 1); // count=1
    write_varint(&mut meta, 777); // item_id
    write_varint(&mut meta, 1); // added=1
    write_varint(&mut meta, 0); // removed=0
    write_varint(&mut meta, 3); // component id 3 = damage (VarInt)
    write_varint(&mut meta, 5);
    meta.push(17); // idx 17 (DATA_PLAYER_MODE_CUSTOMISATION)
    write_varint(&mut meta, 0); // BYTE
    meta.push(0x3E);
    meta.push(0xFF); // terminator

    let parsed = VanillaClientConn::parse_set_entity_data(&meta).unwrap();
    assert_eq!(parsed.entity_id, 42);
    assert_eq!(parsed.skin_layers_mask, Some(0x3E));
    assert_eq!(parsed.item_slot.unwrap().item_id, 777);

    // 3. PlayerInfoUpdate with InitializeChat has_sig=true preserves subsequent fields
    let mut pi = Vec::new();
    pi.push(0x02 | 0x04 | 0x10); // InitializeChat | UpdateGameMode | UpdateLatency
    write_varint(&mut pi, 1);
    pi.extend_from_slice(&[7u8; 16]); // uuid
    pi.push(1); // has_sig = true
    pi.extend_from_slice(&[9u8; 16]); // session_id
    pi.extend_from_slice(&123456i64.to_be_bytes()); // expires_at
    write_varint(&mut pi, 4);
    pi.extend_from_slice(&[1, 2, 3, 4]); // public_key
    write_varint(&mut pi, 4);
    pi.extend_from_slice(&[5, 6, 7, 8]); // signature
    write_varint(&mut pi, 1); // gamemode = Creative
    write_varint(&mut pi, 42); // ping_ms = 42

    match VanillaClientConn::parse_play_event(0x40, &pi).unwrap() {
        Some(WorldEvent::PlayerInfoUpdate { entries }) => {
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].gamemode, Some(1));
            assert_eq!(entries[0].ping_ms, Some(42));
        }
        other => panic!("unexpected PlayerInfoUpdate parse: {other:?}"),
    }
}

#[test]
fn replay_relative_teleport_and_move_flags_779() {
    let mut tp = Vec::new();
    write_varint(&mut tp, 99); // teleport_id
    tp.extend_from_slice(&1.5f64.to_be_bytes());
    tp.extend_from_slice(&2.5f64.to_be_bytes());
    tp.extend_from_slice(&(-3.5f64).to_be_bytes());
    tp.extend_from_slice(&0.25f64.to_be_bytes()); // vx
    tp.extend_from_slice(&0.5f64.to_be_bytes()); // vy
    tp.extend_from_slice(&(-0.75f64).to_be_bytes()); // vz
    tp.extend_from_slice(&15.0f32.to_be_bytes()); // yaw
    tp.extend_from_slice(&(-10.0f32).to_be_bytes()); // pitch
    tp.extend_from_slice(&0x07i32.to_be_bytes()); // REL_X | REL_Y | REL_Z

    match VanillaClientConn::parse_play_event_779(0x4A, &tp).unwrap() {
        Some(WorldEvent::Teleport {
            x,
            y,
            z,
            vx,
            vy,
            vz,
            relatives,
            teleport_id,
            ..
        }) => {
            assert_eq!(teleport_id, 99);
            assert_eq!((x, y, z), (1.5, 2.5, -3.5));
            assert_eq!((vx, vy, vz), (0.25, 0.5, -0.75));
            assert_eq!(relatives, 0x07);
        }
        other => panic!("unexpected Teleport parse: {other:?}"),
    }

    let mv = rc_proto::play_send::encode_move_player_pos_rot(
        JAVA_LATEST_PROTOCOL,
        10.0,
        64.0,
        -5.0,
        90.0,
        0.0,
        rc_proto::play_send::MoveFlags {
            on_ground: true,
            horizontal_collision: true,
        },
    );
    assert_eq!(*mv.last().unwrap(), 0x03);
}


#[test]
fn replay_play_ping_pong_779_and_769() {
    let ping_id: i32 = 0x1234_5678;
    let body = ping_id.to_be_bytes();

    // Protocol 779: S2C Ping = 0x3F -> C2S Pong = 0x2D
    let ev779 = VanillaClientConn::parse_play_event_779(0x3F, &body)
        .expect("decode 779 Ping")
        .expect("WorldEvent::Ping");
    assert!(matches!(ev779, WorldEvent::Ping { id } if id == ping_id));
    let pong779 = VanillaClientConn::encode_play_pong(779, ping_id);
    assert_eq!(pong779[0], 0x2D);
    assert_eq!(&pong779[1..5], &ping_id.to_be_bytes());

    // Protocol 769: S2C Ping = 0x36 -> C2S Pong = 0x2A
    let ev769 = VanillaClientConn::parse_play_event(0x36, &body)
        .expect("decode 769 Ping")
        .expect("WorldEvent::Ping");
    assert!(matches!(ev769, WorldEvent::Ping { id } if id == ping_id));
    let pong769 = VanillaClientConn::encode_play_pong(769, ping_id);
    assert_eq!(pong769[0], 0x2B);
    assert_eq!(&pong769[1..5], &ping_id.to_be_bytes());
}

#[test]
fn replay_slot_components_crc32c_and_removed_ids_779() {
    // Build ContainerSetSlot (0x14) with 1 added component (max_damage=2, val=500) + 1 removed (19)
    let mut body = Vec::new();
    body.push(0); // window_id = 0 (player inventory)
    write_varint(&mut body, 7); // state_id
    body.extend_from_slice(&36i16.to_be_bytes()); // slot = 36 (hotbar 0)
    write_varint(&mut body, 1); // count = 1
    write_varint(&mut body, 777); // item_id = 777
    write_varint(&mut body, 1); // added_count = 1
    write_varint(&mut body, 1); // removed_count = 1
    write_varint(&mut body, 2); // component_id = 2 (max_damage)
    write_varint(&mut body, 500); // max_damage value
    write_varint(&mut body, 19); // removed component_id = 19 (repair_cost)

    let ev = VanillaClientConn::parse_play_event_779(0x15, &body)
        .expect("decode ContainerSetSlot")
        .expect("WorldEvent::ContainerSetSlot");
    match ev {
        WorldEvent::ContainerSetSlot {
            item_id,
            item_count,
            components,
            ..
        } => {
            assert_eq!(item_id, 777);
            assert_eq!(item_count, 1);
            let comp = components.expect("ItemDisplayComponents must be populated");
            assert_eq!(comp.max_damage, Some(500));
            assert_eq!(comp.added_component_hashes.len(), 1);
            assert_eq!(comp.added_component_hashes[0].0, 2);
            assert_ne!(comp.added_component_hashes[0].1, 0);
            assert_eq!(comp.removed_component_ids, vec![19]);
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[test]
fn replay_commands_tree_extended_parsers_and_bossbar_flags_779() {
    // Commands (0x11) on 779 with root node 0 -> literal "give" (node 1) -> arg nodes using
    // parser 8 (block_pos), 31 (score_holder u8), 43 (time i32), 44 (resource_or_tag String).
    let mut cmd = Vec::new();
    write_varint(&mut cmd, 6); // 6 nodes
    // Node 0: root (flags=0), child=[1]
    cmd.push(0x00);
    write_varint(&mut cmd, 1);
    write_varint(&mut cmd, 1);
    // Node 1: literal "give" (flags=1), children=[2, 3, 4, 5]
    cmd.push(0x01);
    write_varint(&mut cmd, 4);
    for ch in 2..=5 {
        write_varint(&mut cmd, ch);
    }
    write_string(&mut cmd, "give");
    // Node 2: arg "pos" parser 8 (block_pos, 0 extra bytes)
    cmd.push(0x02);
    write_varint(&mut cmd, 0);
    write_string(&mut cmd, "pos");
    write_varint(&mut cmd, 8);
    // Node 3: arg "target" parser 31 (score_holder on 779, 1 byte flags)
    cmd.push(0x02);
    write_varint(&mut cmd, 0);
    write_string(&mut cmd, "target");
    write_varint(&mut cmd, 31);
    cmd.push(0x01);
    // Node 4: arg "duration" parser 43 (time on 779, 4 bytes i32)
    cmd.push(0x02);
    write_varint(&mut cmd, 0);
    write_string(&mut cmd, "duration");
    write_varint(&mut cmd, 43);
    cmd.extend_from_slice(&0i32.to_be_bytes());
    // Node 5: arg "item" parser 44 (resource_or_tag on 779, String)
    cmd.push(0x02);
    write_varint(&mut cmd, 0);
    write_string(&mut cmd, "item");
    write_varint(&mut cmd, 44);
    write_string(&mut cmd, "minecraft:item");
    // Root index = 0
    write_varint(&mut cmd, 0);

    let ev = VanillaClientConn::parse_play_event_779(0x11, &cmd)
        .expect("decode Commands 779")
        .expect("WorldEvent::CommandsTree");
    match ev {
        WorldEvent::CommandsTree { root_commands } => {
            assert_eq!(root_commands, vec!["give".to_owned()]);
        }
        other => panic!("unexpected event: {other:?}"),
    }

    // BossEvent (0x0A) action 5 = UpdateFlags
    let uuid = [0x42u8; 16];
    let mut boss = Vec::new();
    boss.extend_from_slice(&uuid);
    write_varint(&mut boss, 5);
    boss.push(0x05); // darken_sky | create_fog
    let bev = VanillaClientConn::parse_play_event_779(0x0A, &boss)
        .expect("decode BossEvent UpdateFlags")
        .expect("WorldEvent::BossBar");
    assert!(matches!(
        bev,
        WorldEvent::BossBar {
            uuid: u,
            action: rc_proto::BossBarAction::UpdateFlags { flags: 0x05 }
        } if u == uuid
    ));
}

#[test]
fn replay_entity_skin_layers_and_batch_779() {
    // Single skin_layers_mask (idx=17, type=0 Byte, val=0x3F) on 779 packet 0x64
    let mut body = Vec::new();
    write_varint(&mut body, 42);
    body.push(17);
    write_varint(&mut body, 0);
    body.push(0x3F);
    body.push(0xFF);

    let ev = VanillaClientConn::parse_play_event_779(0x66, &body)
        .expect("decode 0x64 SetEntityData")
        .expect("WorldEvent::EntitySkinLayers");
    assert!(matches!(
        ev,
        WorldEvent::EntitySkinLayers {
            entity_id: 42,
            mask: 0x3F
        }
    ));

    // Combined flags (idx=0) + skin_layers_mask (idx=17) -> EntityDataBatch
    let mut batch = Vec::new();
    write_varint(&mut batch, 43);
    batch.push(0);
    write_varint(&mut batch, 0);
    batch.push(0x02); // sneaking
    batch.push(17);
    write_varint(&mut batch, 0);
    batch.push(0x7E);
    batch.push(0xFF);
    let ev2 = VanillaClientConn::parse_play_event_779(0x66, &batch)
        .expect("decode 0x64 EntityDataBatch")
        .expect("WorldEvent::EntityDataBatch");
    assert!(matches!(
        ev2,
        WorldEvent::EntityDataBatch {
            entity_id: 43,
            flags: Some(0x02),
            skin_layers_mask: Some(0x7E),
            ..
        }
    ));
}


#[test]
fn replay_779_previously_unrouted_play_packets_and_resource_pack_pop() {
    // 0x52 with 17B [1, uuid...] must decode as ResourcePackPop (NOT ResetScore!)
    let rp_uuid = [0x99u8; 16];
    let mut rp_pop = vec![1u8];
    rp_pop.extend_from_slice(&rp_uuid);
    let ev_pop = VanillaClientConn::parse_play_event_779(0x52, &rp_pop)
        .expect("decode 779 0x52 resource_pack_pop")
        .expect("WorldEvent::ResourcePackPop");
    assert!(matches!(ev_pop, WorldEvent::ResourcePackPop { uuid: Some(u) } if u == rp_uuid));

    // 0x02 animate (EntityAnimation)
    let mut anim = Vec::new();
    write_varint(&mut anim, 17);
    anim.push(0); // swing main arm
    let ev_anim = VanillaClientConn::parse_play_event_779(0x02, &anim)
        .expect("decode 779 animate")
        .expect("WorldEvent::EntityAnimation");
    assert!(matches!(ev_anim, WorldEvent::EntityAnimation { id: 17, animation: 0 }));

    // 0x23 entity_event (EntityEvent status=35 totem)
    let mut eev = Vec::new();
    eev.extend_from_slice(&17i32.to_be_bytes());
    eev.push(35);
    let ev_ent = VanillaClientConn::parse_play_event_779(0x23, &eev)
        .expect("decode 779 entity_event")
        .expect("WorldEvent::EntityEvent");
    assert!(matches!(ev_ent, WorldEvent::EntityEvent { id: 17, status: 35 }));

    // 0x42 player_abilities
    let mut ab = Vec::new();
    ab.push(0x07); // invulnerable | flying | allow_flying
    ab.extend_from_slice(&0.05f32.to_be_bytes());
    ab.extend_from_slice(&0.1f32.to_be_bytes());
    let ev_ab = VanillaClientConn::parse_play_event_779(0x42, &ab)
        .expect("decode 779 player_abilities")
        .expect("WorldEvent::PlayerAbilities");
    assert!(matches!(ev_ab, WorldEvent::PlayerAbilities { flags: 0x07, .. }));

    // 0x47 player_info_remove
    let mut pir = Vec::new();
    write_varint(&mut pir, 1);
    pir.extend_from_slice(&rp_uuid);
    let ev_pir = VanillaClientConn::parse_play_event_779(0x47, &pir)
        .expect("decode 779 player_info_remove")
        .expect("WorldEvent::PlayerInfoRemove");
    assert!(matches!(ev_pir, WorldEvent::PlayerInfoRemove { uuids } if uuids == vec![rp_uuid]));

    // 0x57 section_blocks_update (MultiBlockChanged)
    let mut sbu = Vec::new();
    // section pos (sx=1, sy=4, sz=2)
    let packed_sec: i64 = ((1i64 & 0x3F_FFFF) << 42) | ((2i64 & 0x3F_FFFF) << 20) | (4i64 & 0xF_FFFF);
    sbu.extend_from_slice(&packed_sec.to_be_bytes());
    write_varint(&mut sbu, 1); // 1 block change
    // state_id=10 << 12 | (lx=3 << 8 | lz=5 << 4 | ly=2)
    let entry: u64 = (10u64 << 12) | ((3u64 << 8) | (5u64 << 4) | 2u64);
    let mut v = entry;
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        sbu.push(b);
        if v == 0 {
            break;
        }
    }
    let ev_sbu = VanillaClientConn::parse_play_event_779(0x57, &sbu)
        .expect("decode 779 section_blocks_update")
        .expect("WorldEvent::MultiBlockChanged");
    assert!(matches!(ev_sbu, WorldEvent::MultiBlockChanged(ref ch) if ch == &[(19, 66, 37, 10)]));
}

#[test]
fn replay_779_player_chat_global_index_signature_and_tab_advancements() {
    // 26.4.1 (779) PlayerChat (0x43) prepends global_index: VarInt before sender_uuid
    let sender = [0x42u8; 16];
    let sig = [0xA5u8; 256];
    let mut body = Vec::new();
    write_varint(&mut body, 7); // global_index (26.4.1+)
    body.extend_from_slice(&sender);
    write_varint(&mut body, 3); // sender_index
    body.push(1); // has_signature = true
    body.extend_from_slice(&sig);
    write_string(&mut body, "Hello Vanilla 26.4.1!");

    match VanillaClientConn::parse_play_event_779(0x43, &body).unwrap() {
        Some(WorldEvent::Chat {
            message,
            trust,
            sender_uuid,
            signature,
            ..
        }) => {
            assert_eq!(message, "Hello Vanilla 26.4.1!");
            assert_eq!(trust, ChatTrustKind::Signed);
            assert_eq!(sender_uuid, Some(sender));
            assert_eq!(signature, Some(sig));
        }
        other => panic!("expected signed WorldEvent::Chat, got {other:?}"),
    }

    // 779 TabList (0x7E)
    let hdr = build_network_nbt_compound(|b| write_nbt_string_field(b, "text", "Header"));
    let ftr = build_network_nbt_compound(|b| write_nbt_string_field(b, "text", "Footer"));
    let mut tab_body = Vec::new();
    tab_body.extend_from_slice(&hdr);
    tab_body.extend_from_slice(&ftr);
    match VanillaClientConn::parse_play_event_779(0x7E, &tab_body).unwrap() {
        Some(WorldEvent::TabListHeaderFooter { header, footer, .. }) => {
            assert_eq!(header, "Header");
            assert_eq!(footer, "Footer");
        }
        other => panic!("expected TabListHeaderFooter, got {other:?}"),
    }

    // 779 UpdateAdvancements (0x86)
    let mut adv_body = vec![1u8]; // reset = true
    write_varint(&mut adv_body, 1);
    write_string(&mut adv_body, "minecraft:story/root");
    match VanillaClientConn::parse_play_event_779(0x86, &adv_body).unwrap() {
        Some(WorldEvent::AdvancementsSync { reset, added, .. }) => {
            assert!(reset);
            assert_eq!(added.len(), 1);
            assert_eq!(added[0].0, "minecraft:story/root");
        }
        other => panic!("expected AdvancementsSync, got {other:?}"),
    }
}

#[test]
fn replay_c2s_move_vehicle_on_ground_and_swing_779() {
    // MoveVehicle must include trailing on_ground bool (total 1 + 24 + 8 + 1 = 34 bytes)
    let mv_779 = VanillaClientConn::encode_move_vehicle(779, 10.5, 64.0, -3.25, 90.0, 0.0, true);
    assert_eq!(mv_779.len(), 34);
    assert_eq!(mv_779[0], 0x22);
    assert_eq!(*mv_779.last().unwrap(), 1);

    let mv_769 = VanillaClientConn::encode_move_vehicle(769, 1.0, 2.0, 3.0, 0.0, 0.0, false);
    assert_eq!(mv_769.len(), 34);
    assert_eq!(mv_769[0], 0x20);
    assert_eq!(*mv_769.last().unwrap(), 0);

    // Swing must send 0x3F on 779 and 0x36 on 769
    assert_eq!(VanillaClientConn::encode_swing(779, true), vec![0x3F, 0x00]);
    assert_eq!(VanillaClientConn::encode_swing(779, false), vec![0x3F, 0x01]);
    assert_eq!(VanillaClientConn::encode_swing(769, true), vec![0x3A, 0x00]);
}

#[test]
fn replay_779_v16_login_passengers_scoreboard_titles_sound_merchant_and_links() {
    // 0x33 login (26.4.1 official): entity_id = 4242
    let mut login = Vec::new();
    login.extend_from_slice(&4242_i32.to_be_bytes());
    let ev_login = VanillaClientConn::parse_play_event_779(0x33, &login)
        .unwrap()
        .expect("Login");
    assert!(matches!(ev_login, WorldEvent::Login { entity_id: 4242 }));

    // 0x6E set_passengers (26.4.1 official): vehicle_id=90, passengers=[4242]
    let mut pass = Vec::new();
    write_varint(&mut pass, 90);
    write_varint(&mut pass, 1);
    write_varint(&mut pass, 4242);
    let ev_pass = VanillaClientConn::parse_play_event_779(0x6E, &pass)
        .unwrap()
        .expect("SetPassengers");
    assert!(matches!(
        ev_pass,
        WorldEvent::SetPassengers { vehicle_id: 90, ref passenger_ids } if passenger_ids == &[4242]
    ));

    // 0x6D set_objective (26.4.1 official)
    let mut obj = Vec::new();
    write_string(&mut obj, "kills");
    obj.push(0); // create
    obj.push(8); // TAG_String
    obj.extend_from_slice(&(5_u16).to_be_bytes());
    obj.extend_from_slice(b"Kills");
    let ev_obj = VanillaClientConn::parse_play_event_779(0x6D, &obj)
        .unwrap()
        .expect("ScoreboardObjective");
    assert!(matches!(
        ev_obj,
        WorldEvent::ScoreboardObjective { ref name, mode: 0, .. } if name == "kills"
    ));

    // 0x71 set_score (26.4.1 official)
    let mut sc = Vec::new();
    write_string(&mut sc, "Steve");
    write_string(&mut sc, "kills");
    write_varint(&mut sc, 7);
    sc.push(0);
    let ev_sc = VanillaClientConn::parse_play_event_779(0x71, &sc)
        .unwrap()
        .expect("ScoreboardScore");
    assert!(matches!(
        ev_sc,
        WorldEvent::ScoreboardScore { ref owner, ref objective, score: 7, .. }
            if owner == "Steve" && objective == "kills"
    ));

    // 0x78 sound & 0x7A stop_sound (26.4.1 official)
    let mut snd = Vec::new();
    write_varint(&mut snd, 15); // id_plus_one -> sound_id = 14
    write_varint(&mut snd, 4); // category
    snd.extend_from_slice(&(80_i32).to_be_bytes());
    snd.extend_from_slice(&(512_i32).to_be_bytes());
    snd.extend_from_slice(&(-16_i32).to_be_bytes());
    snd.extend_from_slice(&1.0_f32.to_be_bytes());
    snd.extend_from_slice(&1.0_f32.to_be_bytes());
    snd.extend_from_slice(&99_i64.to_be_bytes());
    let ev_snd = VanillaClientConn::parse_play_event_779(0x78, &snd)
        .unwrap()
        .expect("SoundEffect");
    assert!(matches!(ev_snd, WorldEvent::SoundEffect { sound_id: 14, category: 4, .. }));

    let mut stop = Vec::new();
    stop.push(0x01); // category only
    write_varint(&mut stop, 2);
    let ev_stop = VanillaClientConn::parse_play_event_779(0x7A, &stop)
        .unwrap()
        .expect("StopSound");
    assert!(matches!(ev_stop, WorldEvent::StopSound { category: Some(2), sound_name: None }));

    // 0x36 merchant_offers (26.4.1 official): 1 offer with 0 predicates
    let mut mo = Vec::new();
    write_varint(&mut mo, 3); // window_id
    write_varint(&mut mo, 1); // 1 offer
    write_varint(&mut mo, 720); // cost_a_id (emerald)
    write_varint(&mut mo, 5); // cost_a_count
    write_varint(&mut mo, 0); // 0 predicates
    write_varint(&mut mo, 1); // result_count
    write_varint(&mut mo, 800); // result_id
    write_varint(&mut mo, 0); // result added components
    write_varint(&mut mo, 0); // result removed components
    mo.push(0); // has_cost_b = false
    mo.push(0); // out_of_stock = false
    mo.extend_from_slice(&2_i32.to_be_bytes()); // uses
    mo.extend_from_slice(&12_i32.to_be_bytes()); // max_uses
    mo.extend_from_slice(&5_i32.to_be_bytes()); // xp
    mo.extend_from_slice(&0_i32.to_be_bytes()); // special_price_diff
    mo.extend_from_slice(&0.05_f32.to_be_bytes()); // price_multiplier
    mo.extend_from_slice(&0_i32.to_be_bytes()); // demand
    let ev_mo = VanillaClientConn::parse_play_event_779(0x36, &mo)
        .unwrap()
        .expect("MerchantOffers");
    assert!(matches!(
        ev_mo,
        WorldEvent::MerchantOffers { window_id: 3, ref offers }
            if offers.as_slice() == [(720, 5, 800, 1, 2, 12)]
    ));

    // 0x75 set_title_text & 0x76 set_titles_animation (26.4.1 official)
    let mut tt = Vec::new();
    tt.push(8);
    tt.extend_from_slice(&(5_u16).to_be_bytes());
    tt.extend_from_slice(b"Hello");
    let ev_tt = VanillaClientConn::parse_play_event_779(0x75, &tt)
        .unwrap()
        .expect("TitleText");
    assert!(matches!(ev_tt, WorldEvent::TitleText { ref text, .. } if text == "Hello"));

    let mut ta = Vec::new();
    ta.extend_from_slice(&10_i32.to_be_bytes());
    ta.extend_from_slice(&70_i32.to_be_bytes());
    ta.extend_from_slice(&20_i32.to_be_bytes());
    let ev_ta = VanillaClientConn::parse_play_event_779(0x76, &ta)
        .unwrap()
        .expect("TitleTimes");
    assert!(matches!(ev_ta, WorldEvent::TitlesAnimation { fade_in: 10, stay: 70, fade_out: 20 }));
}
