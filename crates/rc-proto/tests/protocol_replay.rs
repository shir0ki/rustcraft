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

    // 4d. SetEntityMotion (0x66 on 779)
    let mut vel = Vec::new();
    write_varint(&mut vel, 101);
    vel.extend_from_slice(&4000i16.to_be_bytes()); // 0.5
    vel.extend_from_slice(&8000i16.to_be_bytes()); // 1.0
    vel.extend_from_slice(&(-4000i16).to_be_bytes()); // -0.5
    match VanillaClientConn::parse_play_event_779(0x66, &vel).unwrap() {
        Some(WorldEvent::EntityVelocity { id, vx, vy, vz }) => {
            assert_eq!(id, 101);
            assert!((vx - 0.5).abs() < 1e-4 && (vy - 1.0).abs() < 1e-4 && (vz + 0.5).abs() < 1e-4);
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
