use super::*;
use crate::{
    HandshakeIntent, ProtoError, WorldEvent, decode_compressed, frame_compressed,
    frame_uncompressed, read_string, read_varint, read_varint_async, write_string, write_varint,
};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[cfg(test)]
mod core_tests {
    use super::*;
    use crate::BossBarAction;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn recv_packet_is_cancel_safe_across_fragmented_encrypted_stream() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let secret = [0x42u8; 16];

        let mut payload = Vec::new();
        write_varint(&mut payload, 0x1A);
        write_string(&mut payload, "hello-cancel-safe-world!");
        let frame_plain = frame_uncompressed(&payload);
        let mut frame_enc = frame_plain.clone();
        let mut srv_enc = Aes128Cfb8::new(secret);
        srv_enc.encrypt_in_place(&mut frame_enc);

        let srv = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            // Drip-feed encrypted frame across multiple slow chunks so timeouts fire mid-VarInt and mid-body.
            let split1 = 1.min(frame_enc.len());
            let split2 = 8.min(frame_enc.len());
            sock.write_all(&frame_enc[..split1]).await.unwrap();
            sock.flush().await.unwrap();
            tokio::time::sleep(Duration::from_millis(60)).await;
            sock.write_all(&frame_enc[split1..split2]).await.unwrap();
            sock.flush().await.unwrap();
            tokio::time::sleep(Duration::from_millis(60)).await;
            sock.write_all(&frame_enc[split2..]).await.unwrap();
            sock.flush().await.unwrap();
        });

        let stream = TcpStream::connect(addr).await.unwrap();
        let mut conn = VanillaClientConn {
            rx_buf: Vec::with_capacity(64),
            rx_pos: 0,
            stream,
            state: ConnState::Play,
            compression_threshold: None,
            protocol_version: 779,
            cipher_tx: Some(Aes128Cfb8::new(secret)),
            cipher_rx: Some(Aes128Cfb8::new(secret)),
            registry: crate::java_registry::VanillaRegistryStore::default(),
            config_resource_packs: Vec::new(),
            brand_sent: false,
            mojang_session: None,
            chat_session: None,
        };

        let mut timeouts = 0usize;
        let (pid, body) = loop {
            match tokio::time::timeout(Duration::from_millis(16), conn.recv_packet()).await {
                Ok(res) => break res.unwrap(),
                Err(_) => {
                    timeouts += 1;
                    assert!(
                        timeouts < 40,
                        "too many timeouts waiting for fragmented frame"
                    );
                }
            }
        };
        assert!(timeouts >= 2, "expected mid-frame timeouts to occur");
        assert_eq!(pid, 0x1A);
        let mut c = 0;
        assert_eq!(
            read_string(&body, &mut c, 64).unwrap(),
            "hello-cancel-safe-world!"
        );
        srv.await.unwrap();
    }

    #[tokio::test]
    async fn offline_login_to_play_state_machine_loopback() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            // Receive Handshake
            let hs_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut hs = vec![0u8; hs_len];
            sock.read_exact(&mut hs).await.unwrap();
            // Receive Login Start
            let ls_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut ls = vec![0u8; ls_len];
            sock.read_exact(&mut ls).await.unwrap();

            // Send Set Compression (threshold 256)
            let mut comp = Vec::new();
            write_varint(&mut comp, 0x03);
            write_varint(&mut comp, 256);
            sock.write_all(&frame_uncompressed(&comp)).await.unwrap();

            // Send Login Finished (compressed frame)
            let mut fin = Vec::new();
            write_varint(&mut fin, 0x02);
            fin.extend_from_slice(&[0u8; 16]);
            write_string(&mut fin, "RustCraftTest");
            write_varint(&mut fin, 0);
            sock.write_all(&frame_compressed(&fin, 256).unwrap())
                .await
                .unwrap();

            // Receive Login Acknowledged (0x03)
            let ack_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut ack = vec![0u8; ack_len];
            sock.read_exact(&mut ack).await.unwrap();
            assert_eq!(decode_compressed(&ack).unwrap(), [0x03]);

            // Receive ClientInformation (0x00)
            let ci_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut ci = vec![0u8; ci_len];
            sock.read_exact(&mut ci).await.unwrap();
            let ci_payload = decode_compressed(&ci).unwrap();
            assert_eq!(ci_payload[0], 0x00);

            // Send KnownPacks (0x0E) with 0 entries
            sock.write_all(&frame_compressed(&[0x0E, 0x00], 256).unwrap())
                .await
                .unwrap();

            // Receive KnownPacks Ack (0x07, 0x00)
            let kp_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut kp = vec![0u8; kp_len];
            sock.read_exact(&mut kp).await.unwrap();
            assert_eq!(decode_compressed(&kp).unwrap(), [0x07, 0x00]);

            // Send Finish Configuration (0x03)
            sock.write_all(&frame_compressed(&[0x03], 256).unwrap())
                .await
                .unwrap();

            // Receive Finish Configuration Ack (0x03)
            let f_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut f_ack = vec![0u8; f_len];
            sock.read_exact(&mut f_ack).await.unwrap();
            assert_eq!(decode_compressed(&f_ack).unwrap(), [0x03]);
        });

        let mut client = VanillaClientConn::connect_offline(
            "127.0.0.1",
            addr.port(),
            769,
            "RustCraftTest",
            Duration::from_secs(3),
        )
        .await
        .unwrap();
        client
            .complete_login_to_play(Duration::from_secs(3))
            .await
            .unwrap();
        assert_eq!(client.state(), ConnState::Play);
        server.await.unwrap();
    }

    #[test]
    fn block_pos_pack_unpack_roundtrip_negative_coords() {
        for (x, y, z) in [(0, 0, 0), (-123, -64, 456), (30_000_000, 319, -30_000_000)] {
            let packed = pack_block_pos(x, y, z);
            assert_eq!(unpack_block_pos(packed), (x, y, z));
        }
    }

    #[test]
    fn decode_1214_time_weather_velocity_and_block_entity_packets() {
        // TimeUpdate (0x6A)
        let mut tbuf = Vec::new();
        tbuf.extend_from_slice(&12000_i64.to_be_bytes());
        tbuf.extend_from_slice(&6000_i64.to_be_bytes());
        match VanillaClientConn::parse_play_event(0x6A, &tbuf).unwrap() {
            Some(WorldEvent::TimeUpdate {
                world_age,
                time_of_day,
            }) => {
                assert_eq!(world_age, 12000);
                assert_eq!(time_of_day, 6000);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // GameEvent (0x22) rain level = 1.0
        let mut gbuf = vec![7u8];
        gbuf.extend_from_slice(&1.0_f32.to_be_bytes());
        match VanillaClientConn::parse_play_event(0x22, &gbuf).unwrap() {
            Some(WorldEvent::GameEvent { event, value }) => {
                assert_eq!(event, 7);
                assert!((value - 1.0).abs() < 1e-6);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // EntityVelocity (0x5E)
        let mut vbuf = Vec::new();
        write_varint(&mut vbuf, 42);
        vbuf.extend_from_slice(&4000_i16.to_be_bytes());
        vbuf.extend_from_slice(&8000_i16.to_be_bytes());
        vbuf.extend_from_slice(&(-2000_i16).to_be_bytes());
        match VanillaClientConn::parse_play_event(0x5E, &vbuf).unwrap() {
            Some(WorldEvent::EntityVelocity { id, vx, vy, vz }) => {
                assert_eq!(id, 42);
                assert!((vx - 0.5).abs() < 1e-4);
                assert!((vy - 1.0).abs() < 1e-4);
                assert!((vz + 0.25).abs() < 1e-4);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // BlockEntityData (0x07)
        let mut bbuf = Vec::new();
        bbuf.extend_from_slice(&pack_block_pos(-12, 64, 33).to_be_bytes());
        write_varint(&mut bbuf, 1); // Chest
        match VanillaClientConn::parse_play_event(0x07, &bbuf).unwrap() {
            Some(WorldEvent::BlockEntityData { x, y, z, kind, .. }) => {
                assert_eq!((x, y, z, kind), (-12, 64, 33, 1));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn move_entity_pos_decodes_fixed_point_deltas() {
        let mut body = Vec::new();
        write_varint(&mut body, 42);
        body.extend_from_slice(&(4096i16).to_be_bytes());
        body.extend_from_slice(&(-2048i16).to_be_bytes());
        body.extend_from_slice(&(1024i16).to_be_bytes());
        body.push(1); // on_ground
        match VanillaClientConn::parse_play_event(0x2E, &body).unwrap() {
            Some(WorldEvent::EntityMoveDelta { id, dx, dy, dz }) => {
                assert_eq!(id, 42);
                assert!((dx - 1.0).abs() < 1e-6);
                assert!((dy + 0.5).abs() < 1e-6);
                assert!((dz - 0.25).abs() < 1e-6);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn decode_1214_health_xp_chunk_unload_and_boss_bar() {
        // SetHealth (0x61)
        let mut hbuf = Vec::new();
        hbuf.extend_from_slice(&14.5f32.to_be_bytes());
        write_varint(&mut hbuf, 18);
        hbuf.extend_from_slice(&5.0f32.to_be_bytes());
        match VanillaClientConn::parse_play_event(0x61, &hbuf).unwrap() {
            Some(WorldEvent::HealthUpdate {
                health,
                food,
                saturation,
            }) => {
                assert!((health - 14.5).abs() < 1e-5);
                assert_eq!(food, 18);
                assert!((saturation - 5.0).abs() < 1e-5);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // ForgetLevelChunk (0x21): chunk_z then chunk_x
        let mut ubuf = Vec::new();
        ubuf.extend_from_slice(&(-7i32).to_be_bytes());
        ubuf.extend_from_slice(&12i32.to_be_bytes());
        match VanillaClientConn::parse_play_event(0x21, &ubuf).unwrap() {
            Some(WorldEvent::ChunkUnload { chunk_x, chunk_z }) => {
                assert_eq!((chunk_x, chunk_z), (12, -7));
            }
            other => panic!("unexpected: {other:?}"),
        }

        // BossEvent Add (0x0A) with TAG_String title
        let mut bbuf = Vec::new();
        bbuf.extend_from_slice(&[3u8; 16]);
        write_varint(&mut bbuf, 0); // Add
        bbuf.push(8); // TAG_String
        bbuf.extend_from_slice(&12u16.to_be_bytes());
        bbuf.extend_from_slice(b"Ender Dragon");
        bbuf.extend_from_slice(&0.75f32.to_be_bytes());
        write_varint(&mut bbuf, 5); // Purple
        write_varint(&mut bbuf, 0); // No notches
        match VanillaClientConn::parse_play_event(0x0A, &bbuf).unwrap() {
            Some(WorldEvent::BossBar {
                action:
                    BossBarAction::Add {
                        title,
                        health,
                        color,
                        division,
                        ..
                    },
                ..
            }) => {
                assert_eq!(title, "Ender Dragon");
                assert!((health - 0.75).abs() < 1e-5);
                assert_eq!((color, division), (5, 0));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_java_command_suggestions_and_resource_pack() {
        // CommandSuggestions (0x10)
        let mut body = Vec::new();
        write_varint(&mut body, 42);
        write_varint(&mut body, 1);
        write_varint(&mut body, 3);
        write_varint(&mut body, 2);
        write_string(&mut body, "gamemode");
        body.push(0); // no tooltip
        write_string(&mut body, "give");
        body.push(0);
        let ev = VanillaClientConn::parse_play_event(0x10, &body)
            .unwrap()
            .unwrap();
        match ev {
            WorldEvent::CommandSuggestions {
                id,
                start,
                length,
                matches,
            } => {
                assert_eq!((id, start, length), (42, 1, 3));
                assert_eq!(matches, vec!["gamemode", "give"]);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // AddResourcePack (0x4A)
        let mut rp = Vec::new();
        rp.extend_from_slice(&[7u8; 16]);
        write_string(&mut rp, "https://example.invalid/pack.zip");
        write_string(&mut rp, "deadbeef");
        rp.push(1); // forced
        rp.push(0); // no prompt
        let ev2 = VanillaClientConn::parse_play_event(0x4A, &rp)
            .unwrap()
            .unwrap();
        match ev2 {
            WorldEvent::ResourcePackPush {
                uuid,
                url,
                hash,
                forced,
                prompt,
            } => {
                assert_eq!(uuid, [7u8; 16]);
                assert_eq!(url, "https://example.invalid/pack.zip");
                assert_eq!(hash, "deadbeef");
                assert!(forced);
                assert!(prompt.is_none());
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn parse_779_container_content_skips_damage_and_trim_components() {
        // Window 0, state 7, 3 slots:
        // slot 0: damaged Iron Pickaxe (id=1070, component 3=damage(12))
        // slot 1: trimmed Diamond Chestplate (id=1090, component 59=trim(mat=2, pat=5))
        // slot 2: Netherite Upgrade Smithing Template (id=1607, no components)
        let mut buf = Vec::new();
        write_varint(&mut buf, 0); // window_id
        write_varint(&mut buf, 7); // state_id
        write_varint(&mut buf, 3); // slot count
        // Slot 0
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 1070);
        write_varint(&mut buf, 1); // 1 added component
        write_varint(&mut buf, 0); // 0 removed
        write_varint(&mut buf, 3); // minecraft:damage
        write_varint(&mut buf, 12);
        // Slot 1
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 1090);
        write_varint(&mut buf, 1); // 1 added component
        write_varint(&mut buf, 0); // 0 removed
        write_varint(&mut buf, 59); // minecraft:trim
        write_varint(&mut buf, 2); // material holder
        write_varint(&mut buf, 5); // pattern holder
        // Slot 2
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 1607);
        write_varint(&mut buf, 0);
        write_varint(&mut buf, 0);

        match VanillaClientConn::parse_play_event_779(0x13, &buf).unwrap() {
            Some(WorldEvent::ContainerSetContent {
                window_id: 0,
                state_id: 7,
                slots,
                ..
            }) => {
                assert_eq!(slots, vec![(1, 1070), (1, 1090), (1, 1607)]);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // Respawn (0x55) -> minecraft:the_nether & minecraft:the_end
        let mut rbuf = Vec::new();
        write_varint(&mut rbuf, 1);
        write_string(&mut rbuf, "minecraft:the_nether");
        match VanillaClientConn::parse_play_event_779(0x55, &rbuf).unwrap() {
            Some(WorldEvent::DimensionRespawn { dimension_name, .. }) => {
                assert_eq!(dimension_name, "minecraft:the_nether");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_biome_registry_data_hex_colors_into_store() {
        let mut body = Vec::new();
        write_string(&mut body, "minecraft:worldgen/biome");
        write_varint(&mut body, 1);
        write_string(&mut body, "minecraft:dappled_forest");
        body.push(1); // has_data = true
        body.push(10); // TAG_Compound
        // child: "effects" (TAG_Compound = 10)
        body.push(10);
        body.extend_from_slice(&(7u16).to_be_bytes());
        body.extend_from_slice(b"effects");
        for (k, v) in [
            ("grass_color", "#df6827"),
            ("foliage_color", "#e68e30"),
            ("water_color", "#375154"),
        ] {
            body.push(8); // TAG_String
            body.extend_from_slice(&(k.len() as u16).to_be_bytes());
            body.extend_from_slice(k.as_bytes());
            body.extend_from_slice(&(v.len() as u16).to_be_bytes());
            body.extend_from_slice(v.as_bytes());
        }
        body.push(0); // end effects
        body.push(0); // end root compound

        let mut store = crate::java_registry::VanillaRegistryStore::default();
        VanillaClientConn::parse_registry_data_packet(&body, &mut store).unwrap();
        let atmo = store
            .biomes
            .get("minecraft:dappled_forest")
            .expect("dappled_forest biome parsed");
        let g = atmo.grass_color.expect("grass_color present");
        let f = atmo.foliage_color.expect("foliage_color present");
        assert!(
            g[0] > 0.65 && g[1] < 0.25 && g[2] < 0.05,
            "expected orange-warm grass linear RGB, got {g:?}"
        );
        assert!(
            f[0] > 0.70 && f[1] > 0.20 && f[2] < 0.06,
            "expected gold-orange foliage linear RGB, got {f:?}"
        );
    }

    #[test]
    fn parses_registry_data_and_update_tags_packets() {
        let mut store = crate::java_registry::VanillaRegistryStore::default();

        // RegistryData: minecraft:worldgen/biome with 2 entries:
        // 1) minecraft:plains (has_data = true, root network NBT compound { temperature: 0.8f })
        // 2) minecraft:desert (has_data = false)
        let mut reg = Vec::new();
        write_string(&mut reg, "minecraft:worldgen/biome");
        write_varint(&mut reg, 2);
        write_string(&mut reg, "minecraft:plains");
        reg.push(1); // has_data = true
        reg.push(10); // TAG_Compound
        reg.push(5); // TAG_Float
        let k = b"temperature";
        reg.extend_from_slice(&(k.len() as u16).to_be_bytes());
        reg.extend_from_slice(k);
        reg.extend_from_slice(&0.8f32.to_be_bytes());
        reg.push(0); // TAG_End
        write_string(&mut reg, "minecraft:desert");
        reg.push(0); // has_data = false

        VanillaClientConn::parse_registry_data_packet(&reg, &mut store).unwrap();
        assert_eq!(store.registry_entry_count("minecraft:worldgen/biome"), 2);
        assert_eq!(
            store
                .registry_entries
                .get("minecraft:worldgen/biome")
                .unwrap(),
            &vec!["minecraft:plains".to_owned(), "minecraft:desert".to_owned()]
        );

        // UpdateTags: 2 registries
        let mut tags = Vec::new();
        write_varint(&mut tags, 2);
        write_string(&mut tags, "minecraft:block");
        write_varint(&mut tags, 1);
        write_string(&mut tags, "minecraft:climbable");
        write_varint(&mut tags, 2);
        write_varint(&mut tags, 65);
        write_varint(&mut tags, 106);

        write_string(&mut tags, "minecraft:fluid");
        write_varint(&mut tags, 1);
        write_string(&mut tags, "minecraft:water");
        write_varint(&mut tags, 1);
        write_varint(&mut tags, 9);

        VanillaClientConn::parse_update_tags_packet(&tags, &mut store).unwrap();
        assert!(store.block_has_tag("minecraft:climbable", 65));
        assert!(store.block_has_tag("minecraft:climbable", 106));
        assert!(store.block_has_tag("minecraft:water", 9));
        assert!(!store.block_has_tag("minecraft:climbable", 999));
    }

    #[test]
    fn parses_custom_payload_and_update_recipes_packets() {
        // CustomPayload: minecraft:brand = "paper"
        let mut cp = Vec::new();
        write_string(&mut cp, "minecraft:brand");
        write_string(&mut cp, "paper");
        match VanillaClientConn::parse_play_event_779(0x19, &cp).unwrap() {
            Some(WorldEvent::CustomPayload { channel, data }) => {
                assert_eq!(channel, "minecraft:brand");
                let mut c = 0;
                assert_eq!(read_string(&data, &mut c, 64).unwrap(), "paper");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Oversized CustomPayload rejected cleanly (> 1 MiB)
        let mut huge = Vec::new();
        write_string(&mut huge, "mod:huge");
        huge.resize(huge.len() + 1_048_577, 0u8);
        assert!(VanillaClientConn::parse_custom_payload_packet(&huge).is_err());

        // UpdateRecipes: 1 property set + 3 stonecutter recipes
        let mut ur = Vec::new();
        write_varint(&mut ur, 1);
        write_string(&mut ur, "minecraft:smithing_base");
        write_varint(&mut ur, 2);
        write_varint(&mut ur, 100);
        write_varint(&mut ur, 101);
        write_varint(&mut ur, 3);
        match VanillaClientConn::parse_play_event_779(0x89, &ur).unwrap() {
            Some(WorldEvent::UpdateRecipes {
                property_set_count: 1,
                stonecutter_count: 3,
            }) => {}
            other => panic!("unexpected event: {other:?}"),
        }

        // CookieRequest (0x16)
        let mut cr = Vec::new();
        write_string(&mut cr, "proxy:node");
        match VanillaClientConn::parse_play_event_779(0x16, &cr).unwrap() {
            Some(WorldEvent::CookieRequest { key }) => assert_eq!(key, "proxy:node"),
            other => panic!("unexpected event: {other:?}"),
        }

        // StoreCookie (0x76) valid + >5120B cap rejection
        let mut sc = Vec::new();
        write_string(&mut sc, "proxy:node");
        write_varint(&mut sc, 3);
        sc.extend_from_slice(b"eu1");
        match VanillaClientConn::parse_play_event_779(0x7B, &sc).unwrap() {
            Some(WorldEvent::StoreCookie { key, payload }) => {
                assert_eq!(key, "proxy:node");
                assert_eq!(payload, b"eu1");
            }
            other => panic!("unexpected event: {other:?}"),
        }
        let mut sc_big = Vec::new();
        write_string(&mut sc_big, "proxy:big");
        write_varint(&mut sc_big, 5121);
        sc_big.resize(sc_big.len() + 5121, 0u8);
        assert!(VanillaClientConn::parse_store_cookie_packet(&sc_big).is_err());

        // TransferServer (0x7A) on 779
        let mut tr = Vec::new();
        write_string(&mut tr, "lobby.example.com");
        write_varint(&mut tr, 25565);
        match VanillaClientConn::parse_play_event_779(0x85, &tr).unwrap() {
            Some(WorldEvent::TransferServer { host, port }) => {
                assert_eq!(host, "lobby.example.com");
                assert_eq!(port, 25565);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Truncated UpdateRecipes falls back cleanly without error
        let mut trunc = Vec::new();
        write_varint(&mut trunc, 5);
        match VanillaClientConn::parse_update_recipes_packet(&trunc).unwrap() {
            WorldEvent::UpdateRecipes {
                property_set_count: 5,
                stonecutter_count: 0,
            } => {}
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn config_phase_syncs_registries_tags_brand_and_resource_pack_loopback() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let pack_uuid = [0x11u8; 16];
        let pack_url = "https://example.com/server_pack.zip";
        let pack_hash = "0123456789abcdef0123456789abcdef01234567";

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            // Read Handshake + Login Start
            let len_hs = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut hs = vec![0u8; len_hs];
            sock.read_exact(&mut hs).await.unwrap();
            let len_ls = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut ls = vec![0u8; len_ls];
            sock.read_exact(&mut ls).await.unwrap();

            // Login Success (0x02)
            let mut ok = Vec::new();
            write_varint(&mut ok, 0x02);
            ok.extend_from_slice(&[1u8; 16]);
            write_string(&mut ok, "Tester");
            write_varint(&mut ok, 0);
            sock.write_all(&frame_uncompressed(&ok)).await.unwrap();

            // Read Login Acknowledged (0x03)
            let len_ack = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut ack = vec![0u8; len_ack];
            sock.read_exact(&mut ack).await.unwrap();
            assert_eq!(ack[0], 0x03);

            // Read ClientInformation (0x00) sent immediately upon entering Configuration
            let len_ci = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut ci = vec![0u8; len_ci];
            sock.read_exact(&mut ci).await.unwrap();
            assert_eq!(ci[0], 0x00);

            // Config CookieRequest (0x00) -> verify client returns pre-seeded cookie payload
            let mut cr_pkt = Vec::new();
            write_varint(&mut cr_pkt, 0x00);
            write_string(&mut cr_pkt, "proxy:session");
            sock.write_all(&frame_uncompressed(&cr_pkt)).await.unwrap();

            let ck_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut ck_buf = vec![0u8; ck_len];
            sock.read_exact(&mut ck_buf).await.unwrap();
            let mut kc = 0;
            assert_eq!(read_varint(&ck_buf, &mut kc).unwrap(), 0x01);
            assert_eq!(read_string(&ck_buf, &mut kc, 64).unwrap(), "proxy:session");
            assert_eq!(ck_buf[kc], 1); // has_payload = true
            kc += 1;
            let plen = read_varint(&ck_buf, &mut kc).unwrap() as usize;
            assert_eq!(&ck_buf[kc..kc + plen], b"tok-42");

            // Config CustomPayload (0x01): minecraft:brand = "vanilla"
            let mut brand_pkt = Vec::new();
            write_varint(&mut brand_pkt, 0x01);
            write_string(&mut brand_pkt, "minecraft:brand");
            write_string(&mut brand_pkt, "vanilla");
            sock.write_all(&frame_uncompressed(&brand_pkt))
                .await
                .unwrap();

            // Verify client replies with Config CustomPayload (0x02): minecraft:brand = "rustcraft"
            let c_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut c_brand = vec![0u8; c_len];
            sock.read_exact(&mut c_brand).await.unwrap();
            let mut cc = 0;
            assert_eq!(read_varint(&c_brand, &mut cc).unwrap(), 0x02);
            assert_eq!(
                read_string(&c_brand, &mut cc, 64).unwrap(),
                "minecraft:brand"
            );
            assert_eq!(read_string(&c_brand, &mut cc, 64).unwrap(), "rustcraft");

            // Config RegistryData (0x07)
            let mut reg_pkt = Vec::new();
            write_varint(&mut reg_pkt, 0x07);
            write_string(&mut reg_pkt, "minecraft:worldgen/biome");
            write_varint(&mut reg_pkt, 1);
            write_string(&mut reg_pkt, "minecraft:plains");
            reg_pkt.push(0);
            sock.write_all(&frame_uncompressed(&reg_pkt)).await.unwrap();

            // Config UpdateTags (0x0E on 779)
            let mut tag_pkt = Vec::new();
            write_varint(&mut tag_pkt, 0x0E);
            write_varint(&mut tag_pkt, 1);
            write_string(&mut tag_pkt, "minecraft:block");
            write_varint(&mut tag_pkt, 1);
            write_string(&mut tag_pkt, "minecraft:logs");
            write_varint(&mut tag_pkt, 1);
            write_varint(&mut tag_pkt, 17);
            sock.write_all(&frame_uncompressed(&tag_pkt)).await.unwrap();

            // Config AddResourcePack (0x09)
            let mut rp_pkt = Vec::new();
            write_varint(&mut rp_pkt, 0x09);
            rp_pkt.extend_from_slice(&pack_uuid);
            write_string(&mut rp_pkt, pack_url);
            write_string(&mut rp_pkt, pack_hash);
            rp_pkt.push(1); // forced
            rp_pkt.push(0); // no prompt
            sock.write_all(&frame_uncompressed(&rp_pkt)).await.unwrap();

            // Read 2 ResourcePackResponse acks (3 = ACCEPTED, 0 = SUCCESSFULLY_LOADED)
            let mut seen = Vec::new();
            for _ in 0..3 {
                let r_len = read_varint_async(&mut sock).await.unwrap() as usize;
                let mut r_buf = vec![0u8; r_len];
                sock.read_exact(&mut r_buf).await.unwrap();
                let mut rc = 0;
                assert_eq!(read_varint(&r_buf, &mut rc).unwrap(), 0x06);
                let mut got_uuid = [0u8; 16];
                got_uuid.copy_from_slice(&r_buf[rc..rc + 16]);
                rc += 16;
                assert_eq!(got_uuid, pack_uuid);
                seen.push(read_varint(&r_buf, &mut rc).unwrap());
            }
            assert_eq!(seen, vec![3, 4, 0]);

            // Finish Configuration (0x03)
            sock.write_all(&frame_uncompressed(&[0x03])).await.unwrap();
            let f_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut f_buf = vec![0u8; f_len];
            sock.read_exact(&mut f_buf).await.unwrap();
            assert_eq!(f_buf, vec![0x03]);
        });

        let mut conn = VanillaClientConn::connect_offline(
            "127.0.0.1",
            port,
            779,
            "Tester",
            Duration::from_secs(3),
        )
        .await
        .unwrap();
        let mut seed_cookies = std::collections::HashMap::new();
        seed_cookies.insert("proxy:session".to_owned(), b"tok-42".to_vec());
        conn.set_initial_cookies(seed_cookies);
        conn.complete_login_to_play(Duration::from_secs(3))
            .await
            .unwrap();
        assert_eq!(conn.state(), ConnState::Play);
        assert_eq!(
            conn.registry()
                .registry_entry_count("minecraft:worldgen/biome"),
            1
        );
        assert!(conn.registry().block_has_tag("minecraft:logs", 17));
        let packs = conn.take_config_resource_packs();
        assert_eq!(packs.len(), 1);
        match &packs[0] {
            WorldEvent::ResourcePackPush {
                uuid,
                url,
                hash,
                forced,
                prompt,
            } => {
                assert_eq!(*uuid, pack_uuid);
                assert_eq!(url, pack_url);
                assert_eq!(hash, pack_hash);
                assert!(*forced);
                assert!(prompt.is_none());
            }
            other => panic!("unexpected queued pack: {other:?}"),
        }
        server.await.unwrap();
    }
}

#[cfg(test)]
mod v71_uuid_tests {
    use super::*;

    #[test]
    fn offline_uuid_matches_vanilla_md5_v3() {
        // Java: UUID.nameUUIDFromBytes("OfflinePlayer:Notch".getBytes(UTF_8))
        let u = offline_uuid_bytes("Notch");
        assert_eq!(
            u,
            [
                0xb5, 0x0a, 0xd3, 0x85, 0x82, 0x9d, 0x31, 0x41, 0xa2, 0x16, 0x7e, 0x7d, 0x75, 0x39,
                0xba, 0x7f,
            ]
        );
    }
}

#[cfg(test)]
mod v76_workstation_protocol_tests {
    use super::*;
    use crate::{
        SlotItem, encode_container_button_click, encode_container_click, encode_rename_item,
        encode_select_trade, encode_set_beacon,
    };

    #[test]
    fn c2s_workstation_packets_encode_and_decode_roundtrip_779_and_769() {
        // 1. ContainerClick with changed_slots map (empty + populated) & carried item
        let changed = [
            (0i16, None),
            (
                36i16,
                Some(SlotItem {
                    item_id: 1070,
                    count: 1,
                }),
            ),
        ];
        let carried = Some(SlotItem {
            item_id: 805,
            count: 16,
        });
        for (proto, expected_pid) in [(779, 0x12), (769, 0x0F)] {
            let pkt = encode_container_click(proto, 3, 42, 36, 0, 1, &changed, carried);
            let mut c = 0usize;
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), expected_pid);
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), 3); // window_id
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), 42); // state_id
            assert_eq!(i16::from_be_bytes([pkt[c], pkt[c + 1]]), 36);
            c += 2;
            assert_eq!(pkt[c] as i8, 0);
            c += 1;
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), 1); // mode = quick_move
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), 2); // 2 changed slots
            // Slot 0 -> empty
            assert_eq!(i16::from_be_bytes([pkt[c], pkt[c + 1]]), 0);
            c += 2;
            if proto >= 770 {
                // HashedStack wire format (26.4.1 / 779)
                assert_eq!(pkt[c], 0);
                c += 1;
                // Slot 36 -> present, item_id=1070, count=1, 0 added hashes, 0 removed IDs
                assert_eq!(i16::from_be_bytes([pkt[c], pkt[c + 1]]), 36);
                c += 2;
                assert_eq!(pkt[c], 1);
                c += 1;
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 1070);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 1);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
                // Carried -> present, item_id=805, count=16, 0 added hashes, 0 removed IDs
                assert_eq!(pkt[c], 1);
                c += 1;
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 805);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 16);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
            } else {
                // Full Slot wire format (1.21.4 / 769)
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
                // Slot 36 -> 1x item 1070 (0 added, 0 removed)
                assert_eq!(i16::from_be_bytes([pkt[c], pkt[c + 1]]), 36);
                c += 2;
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 1);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 1070);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
                // Carried -> 16x item 805
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 16);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 805);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
                assert_eq!(read_varint(&pkt, &mut c).unwrap(), 0);
            }
            assert_eq!(c, pkt.len());
        }

        // 2. ContainerButtonClick (Enchanting Table / Loom / Stonecutter / Lectern)
        for (proto, expected_pid) in [(779, 0x11), (769, 0x0E)] {
            let pkt = encode_container_button_click(proto, 5, 2);
            let mut c = 0;
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), expected_pid);
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), 5);
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), 2);
            assert_eq!(c, pkt.len());
        }

        // 3. RenameItem (Anvil)
        for (proto, expected_pid) in [(779, 0x31), (769, 0x29)] {
            let pkt = encode_rename_item(proto, "Excalibur 锋利V");
            let mut c = 0;
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), expected_pid);
            assert_eq!(read_string(&pkt, &mut c, 64).unwrap(), "Excalibur 锋利V");
            assert_eq!(c, pkt.len());
        }

        // 4. SelectTrade (Villager)
        for (proto, expected_pid) in [(779, 0x34), (769, 0x2E)] {
            let pkt = encode_select_trade(proto, 4);
            let mut c = 0;
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), expected_pid);
            assert_eq!(read_varint(&pkt, &mut c).unwrap(), 4);
            assert_eq!(c, pkt.len());
        }

        // 5. SetBeacon (primary + secondary, primary-only, none)
        for (proto, expected_pid) in [(779, 0x35), (769, 0x32)] {
            let pkt_both = encode_set_beacon(proto, Some(1), Some(10));
            let mut c = 0;
            assert_eq!(read_varint(&pkt_both, &mut c).unwrap(), expected_pid);
            assert_eq!(pkt_both[c], 1);
            c += 1;
            assert_eq!(read_varint(&pkt_both, &mut c).unwrap(), 1);
            assert_eq!(pkt_both[c], 1);
            c += 1;
            assert_eq!(read_varint(&pkt_both, &mut c).unwrap(), 10);
            assert_eq!(c, pkt_both.len());

            let pkt_primary = encode_set_beacon(proto, Some(3), None);
            let mut c = 0;
            assert_eq!(read_varint(&pkt_primary, &mut c).unwrap(), expected_pid);
            assert_eq!(pkt_primary[c], 1);
            c += 1;
            assert_eq!(read_varint(&pkt_primary, &mut c).unwrap(), 3);
            assert_eq!(pkt_primary[c], 0);
            c += 1;
            assert_eq!(c, pkt_primary.len());

            let pkt_none = encode_set_beacon(proto, None, None);
            let mut c = 0;
            assert_eq!(read_varint(&pkt_none, &mut c).unwrap(), expected_pid);
            assert_eq!(pkt_none[c], 0);
            c += 1;
            assert_eq!(pkt_none[c], 0);
            c += 1;
            assert_eq!(c, pkt_none.len());
        }
    }

    #[test]
    fn s2c_container_data_slot_respawn_and_experience_decode_779_and_769() {
        // ContainerSetData (0x14 on both 779 & 769): furnace burn progress property=2, value=140
        let mut d_buf = Vec::new();
        write_varint(&mut d_buf, 2);
        d_buf.extend_from_slice(&2i16.to_be_bytes());
        d_buf.extend_from_slice(&140i16.to_be_bytes());
        assert!(matches!(
            VanillaClientConn::parse_play_event_779(0x14, &d_buf).unwrap(),
            Some(WorldEvent::ContainerSetData {
                window_id: 2,
                property: 2,
                value: 140
            })
        ));
        assert!(matches!(
            VanillaClientConn::parse_play_event(0x14, &d_buf).unwrap(),
            Some(WorldEvent::ContainerSetData {
                window_id: 2,
                property: 2,
                value: 140
            })
        ));

        // ContainerSetSlot (0x15 on both 779 & 769): populated & empty + truncated error
        let mut s_buf = Vec::new();
        write_varint(&mut s_buf, 1);
        write_varint(&mut s_buf, 9);
        s_buf.extend_from_slice(&2i16.to_be_bytes());
        write_varint(&mut s_buf, 64);
        write_varint(&mut s_buf, 312);
        assert!(matches!(
            VanillaClientConn::parse_play_event_779(0x15, &s_buf).unwrap(),
            Some(WorldEvent::ContainerSetSlot {
                window_id: 1,
                state_id: 9,
                slot: 2,
                item_count: 64,
                item_id: 312,
                ..
            })
        ));
        assert!(matches!(
            VanillaClientConn::parse_play_event(0x15, &s_buf).unwrap(),
            Some(WorldEvent::ContainerSetSlot {
                window_id: 1,
                state_id: 9,
                slot: 2,
                item_count: 64,
                item_id: 312,
                ..
            })
        ));
        // Empty slot (count = 0, no item_id)
        let mut empty_slot = Vec::new();
        write_varint(&mut empty_slot, 1);
        write_varint(&mut empty_slot, 10);
        empty_slot.extend_from_slice(&2i16.to_be_bytes());
        write_varint(&mut empty_slot, 0);
        assert!(matches!(
            VanillaClientConn::parse_play_event_779(0x15, &empty_slot).unwrap(),
            Some(WorldEvent::ContainerSetSlot {
                window_id: 1,
                state_id: 10,
                slot: 2,
                item_count: 0,
                item_id: 0,
                ..
            })
        ));
        // Truncated ContainerSetSlot must fail cleanly
        assert!(VanillaClientConn::parse_play_event_779(0x15, &s_buf[..4]).is_err());

        // SetExperience (0x6A on 779, 0x60 on 769)
        let mut xp_buf = Vec::new();
        xp_buf.extend_from_slice(&0.75f32.to_be_bytes());
        write_varint(&mut xp_buf, 30);
        write_varint(&mut xp_buf, 1395);
        match VanillaClientConn::parse_play_event_779(0x6A, &xp_buf).unwrap() {
            Some(WorldEvent::ExperienceUpdate {
                progress,
                level: 30,
                total_xp: 1395,
            }) => {
                assert!((progress - 0.75).abs() < 1e-6);
            }
            other => panic!("unexpected 779 xp: {other:?}"),
        }
        match VanillaClientConn::parse_play_event(0x60, &xp_buf).unwrap() {
            Some(WorldEvent::ExperienceUpdate {
                progress,
                level: 30,
                total_xp: 1395,
            }) => {
                assert!((progress - 0.75).abs() < 1e-6);
            }
            other => panic!("unexpected 769 xp: {other:?}"),
        }

        // Respawn (0x55 on 779, 0x4B on 769) + truncated check
        let mut r_buf = Vec::new();
        write_varint(&mut r_buf, 2);
        write_string(&mut r_buf, "minecraft:the_end");
        match VanillaClientConn::parse_play_event_779(0x55, &r_buf).unwrap() {
            Some(WorldEvent::DimensionRespawn { dimension_name, .. }) => {
                assert_eq!(dimension_name, "minecraft:the_end");
            }
            other => panic!("unexpected 779 respawn: {other:?}"),
        }
        match VanillaClientConn::parse_play_event(0x4B, &r_buf).unwrap() {
            Some(WorldEvent::DimensionRespawn { dimension_name, .. }) => {
                assert_eq!(dimension_name, "minecraft:the_end");
            }
            other => panic!("unexpected 769 respawn: {other:?}"),
        }
        assert!(VanillaClientConn::parse_play_event_779(0x55, &[2]).is_err());

        // Truncated ContainerSetContent must not fabricate bogus (item_count, 0) slots
        let mut trunc_cc = Vec::new();
        write_varint(&mut trunc_cc, 1);
        write_varint(&mut trunc_cc, 2);
        write_varint(&mut trunc_cc, 1);
        write_varint(&mut trunc_cc, 5); // item_count=5, missing item_id/added/removed
        match VanillaClientConn::parse_play_event_779(0x13, &trunc_cc).unwrap() {
            Some(WorldEvent::ContainerSetContent { slots, .. }) => assert!(slots.is_empty()),
            other => panic!("unexpected truncated container content: {other:?}"),
        }
    }
}

#[cfg(test)]
mod v77_sync_protocol_tests {
    use super::*;
    use crate::{
        EntityMetadataValue, MoveFlags, PlayerCommandAction, PlayerPositionSync, SequenceCounter,
        WorldEvent, encode_confirm_teleport, encode_move_player_pos, encode_move_player_pos_rot,
        encode_move_player_rot, encode_move_player_status_only, encode_player_command,
        encode_use_item, encode_use_item_on, read_varint, read_varlong, write_string, write_varint,
    };

    #[test]
    fn c2s_high_freq_move_command_and_use_packets_roundtrip_779_and_769() {
        let flags = MoveFlags {
            on_ground: true,
            horizontal_collision: true,
        };
        assert_eq!(flags.to_wire_byte(), 0x03);

        // ConfirmTeleportation
        let tp_779 = encode_confirm_teleport(779, 99, 1.0, 64.0, -2.0, 45.0, -10.0);
        let mut c = 0;
        assert_eq!(read_varint(&tp_779, &mut c).unwrap(), 0x00);
        assert_eq!(read_varint(&tp_779, &mut c).unwrap(), 99);
        assert_eq!(c + 32, tp_779.len());
        let tp_769 = encode_confirm_teleport(769, 99, 1.0, 64.0, -2.0, 45.0, -10.0);
        let mut c = 0;
        assert_eq!(read_varint(&tp_769, &mut c).unwrap(), 0x00);
        assert_eq!(read_varint(&tp_769, &mut c).unwrap(), 99);
        assert_eq!(c, tp_769.len());

        // MovePlayerPos / PosRot / Rot / StatusOnly
        for (proto, p_id, pr_id, r_id, s_id) in
            [(779, 0x1E, 0x1F, 0x20, 0x21), (769, 0x1C, 0x1D, 0x1E, 0x1F)]
        {
            let p_pos = encode_move_player_pos(proto, 10.5, 64.0, -5.25, flags);
            let mut c = 0;
            assert_eq!(read_varint(&p_pos, &mut c).unwrap(), p_id);
            assert_eq!(p_pos.last().copied().unwrap(), 0x03);
            assert_eq!(p_pos.len(), c + 24 + 1);

            let p_pr = encode_move_player_pos_rot(proto, 10.5, 64.0, -5.25, 90.0, 0.0, flags);
            let mut c = 0;
            assert_eq!(read_varint(&p_pr, &mut c).unwrap(), pr_id);
            assert_eq!(p_pr.last().copied().unwrap(), 0x03);
            assert_eq!(p_pr.len(), c + 32 + 1);

            let p_rot = encode_move_player_rot(
                proto,
                90.0,
                -15.0,
                MoveFlags {
                    on_ground: false,
                    horizontal_collision: true,
                },
            );
            let mut c = 0;
            assert_eq!(read_varint(&p_rot, &mut c).unwrap(), r_id);
            assert_eq!(p_rot.last().copied().unwrap(), 0x02);
            assert_eq!(p_rot.len(), c + 8 + 1);

            let p_st = encode_move_player_status_only(proto, flags);
            let mut c = 0;
            assert_eq!(read_varint(&p_st, &mut c).unwrap(), s_id);
            assert_eq!(p_st[c], 0x03);
        }

        // PlayerCommand (StartFallFlying = 8)
        let cmd = encode_player_command(779, 12, PlayerCommandAction::StartFallFlying as i32, 0);
        let mut c = 0;
        assert_eq!(read_varint(&cmd, &mut c).unwrap(), 0x2A);
        assert_eq!(read_varint(&cmd, &mut c).unwrap(), 12);
        assert_eq!(read_varint(&cmd, &mut c).unwrap(), 8);
        assert_eq!(read_varint(&cmd, &mut c).unwrap(), 0);
        assert_eq!(c, cmd.len());

        // SequenceCounter + UseItem / UseItemOn
        let mut seq = SequenceCounter::new();
        let s1 = seq.next();
        let s2 = seq.next();
        assert_eq!((s1, s2), (1, 2));
        let u = encode_use_item(779, 0, s1, 10.0, 20.0);
        let mut c = 0;
        assert_eq!(read_varint(&u, &mut c).unwrap(), 0x43);
        assert_eq!(read_varint(&u, &mut c).unwrap(), 0);
        assert_eq!(read_varint(&u, &mut c).unwrap(), 1);
        assert_eq!(u.len(), c + 8);

        let uo = encode_use_item_on(779, 0, 5, 64, -3, 1, [0.5, 1.0, 0.5], false, false, s2);
        let mut c = 0;
        assert_eq!(read_varint(&uo, &mut c).unwrap(), 0x42);
        assert_eq!(read_varint(&uo, &mut c).unwrap(), 0);
        let pos_i64 = i64::from_be_bytes(uo[c..c + 8].try_into().unwrap());
        c += 8;
        assert_eq!(unpack_block_pos(pos_i64), (5, 64, -3));
        assert_eq!(read_varint(&uo, &mut c).unwrap(), 1);
        c += 12 + 2;
        assert_eq!(read_varint(&uo, &mut c).unwrap(), 2);
        assert_eq!(c, uo.len());
    }

    #[test]
    fn s2c_player_pos_section_blocks_entity_data_attrs_and_chat_decode() {
        // 1. SynchronizePlayerPosition (with velocity & relative flags) + truncation check
        let mut tp = Vec::new();
        write_varint(&mut tp, 77);
        for v in [1.0f64, 2.0, 3.0, 0.1, 0.2, 0.3] {
            tp.extend_from_slice(&v.to_be_bytes());
        }
        tp.extend_from_slice(&90.0f32.to_be_bytes());
        tp.extend_from_slice(&(-5.0f32).to_be_bytes());
        tp.extend_from_slice(
            &(PlayerPositionSync::REL_X | PlayerPositionSync::REL_DELTA_Y).to_be_bytes(),
        );
        let p = VanillaClientConn::parse_player_position_sync(&tp).unwrap();
        assert_eq!(p.teleport_id, 77);
        assert_eq!(
            p.relatives,
            PlayerPositionSync::REL_X | PlayerPositionSync::REL_DELTA_Y
        );
        let (pos, vel, yaw, pitch) = p.apply_to([10.0, 0.0, 0.0], [0.0, 0.5, 0.0], 0.0, 0.0);
        assert_eq!(pos, [11.0, 2.0, 3.0]);
        assert!((vel[1] - 0.7).abs() < 1e-9);
        assert_eq!((yaw, pitch), (90.0, -5.0));
        assert!(VanillaClientConn::parse_player_position_sync(&tp[..12]).is_err());

        // 2. SectionBlocksUpdate (bounded + exact coords)
        let mut sbu = Vec::new();
        let packed_sp = ((1i64 & 0x3F_FFFF) << 42) | ((2i64 & 0x3F_FFFF) << 20) | (4i64 & 0xF_FFFF);
        sbu.extend_from_slice(&packed_sp.to_be_bytes());
        write_varint(&mut sbu, 1);
        let entry = (34i64 << 12) | (3 << 8) | (5 << 4) | 7;
        let mut ev = entry as u64;
        loop {
            let mut b = (ev & 0x7F) as u8;
            ev >>= 7;
            if ev != 0 {
                b |= 0x80;
            }
            sbu.push(b);
            if ev == 0 {
                break;
            }
        }
        let changes = VanillaClientConn::parse_section_blocks_update(&sbu).unwrap();
        assert_eq!(changes, vec![(19, 71, 37, 34)]);
        // Reject negative / absurd count
        let mut bad_sbu = packed_sp.to_be_bytes().to_vec();
        write_varint(&mut bad_sbu, -1);
        assert!(VanillaClientConn::parse_section_blocks_update(&bad_sbu).is_err());

        // 3. SetEntityData (health + flags + pose, skipping leading VarInt cleanly)
        let mut ed = Vec::new();
        write_varint(&mut ed, 55);
        ed.push(1);
        write_varint(&mut ed, 1);
        write_varint(&mut ed, 300); // air ticks VarInt
        ed.push(0);
        write_varint(&mut ed, 0);
        ed.push(0x20); // invisible flag byte
        ed.push(9);
        write_varint(&mut ed, 3);
        ed.extend_from_slice(&14.5f32.to_be_bytes()); // health float
        ed.push(6);
        write_varint(&mut ed, 20);
        write_varint(&mut ed, 5); // pose=5 (crouching)
        ed.push(0xFF);
        let parsed_ed = VanillaClientConn::parse_set_entity_data(&ed).unwrap();
        assert_eq!(parsed_ed.entity_id, 55);
        assert_eq!(parsed_ed.flags, Some(0x20));
        assert_eq!(parsed_ed.health, Some(14.5));
        assert_eq!(parsed_ed.pose, Some(5));
        assert!(
            parsed_ed
                .entries
                .iter()
                .any(|e| matches!(e.value, EntityMetadataValue::Pose(5)))
        );
        assert!(matches!(
            VanillaClientConn::parse_play_event(0x5C, &ed).unwrap(),
            Some(WorldEvent::EntityDataBatch {
                entity_id: 55,
                flags: Some(0x20),
                health: Some(h),
                ..
            }) if (h - 14.5).abs() < 1e-4
        ));

        // 4. UpdateAttributes (movement_speed + 1 modifier)
        let mut attr = Vec::new();
        write_varint(&mut attr, 1);
        write_varint(&mut attr, 1);
        write_varint(&mut attr, 17); // attribute id
        attr.extend_from_slice(&0.1f64.to_be_bytes());
        write_varint(&mut attr, 1);
        write_string(&mut attr, "minecraft:sprinting");
        attr.extend_from_slice(&0.3f64.to_be_bytes());
        attr.push(2); // multiply_total
        let parsed_attr = VanillaClientConn::parse_update_attributes(&attr).unwrap();
        assert_eq!(parsed_attr.entity_id, 1);
        assert_eq!(parsed_attr.entries.len(), 1);
        assert!((parsed_attr.entries[0].base_value - 0.1).abs() < 1e-9);
        assert_eq!(parsed_attr.entries[0].modifier_count, 1);

        // 5. DisguisedChat + SystemChat empty guard
        assert!(VanillaClientConn::parse_disguised_chat(&[]).is_err());
        let _ = read_varlong;
    }
}

#[cfg(test)]
mod n30_phase_n3_loopback_tests {
    use super::*;
    use crate::java_registry::VanillaRegistryStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_frame(stream: &mut tokio::net::TcpStream) -> Vec<u8> {
        let len = read_varint_async(stream).await.expect("read frame len") as usize;
        let mut buf = vec![0u8; len];
        stream.read_exact(&mut buf).await.expect("read frame body");
        buf
    }

    async fn write_frame(stream: &mut tokio::net::TcpStream, packet_id: i32, body: &[u8]) {
        let mut payload = Vec::with_capacity(body.len() + 5);
        write_varint(&mut payload, packet_id);
        payload.extend_from_slice(body);
        let framed = frame_uncompressed(&payload);
        stream.write_all(&framed).await.expect("write frame");
    }

    fn build_single_biome_registry_body(entry_id: &str) -> Vec<u8> {
        let mut body = Vec::new();
        write_string(&mut body, "minecraft:worldgen/biome");
        write_varint(&mut body, 1);
        write_string(&mut body, entry_id);
        body.push(0); // no NBT payload
        body
    }

    async fn complete_server_login_and_config(
        stream: &mut tokio::net::TcpStream,
        expected_intent: i32,
        biome_entry: &str,
    ) {
        let hs = read_frame(stream).await;
        let mut c = 0usize;
        assert_eq!(read_varint(&hs, &mut c).unwrap(), 0x00); // Handshake
        assert_eq!(read_varint(&hs, &mut c).unwrap(), 779);
        let _addr = read_string(&hs, &mut c, 255).unwrap();
        let _port = u16::from_be_bytes([hs[c], hs[c + 1]]);
        c += 2;
        assert_eq!(read_varint(&hs, &mut c).unwrap(), expected_intent);

        let login_start = read_frame(stream).await;
        let mut c = 0usize;
        assert_eq!(read_varint(&login_start, &mut c).unwrap(), 0x00);

        // Send Login Success (0x02): UUID(16B) + name + 0 props
        let mut ls = Vec::new();
        ls.extend_from_slice(&[0x11u8; 16]);
        write_string(&mut ls, "Tester");
        write_varint(&mut ls, 0);
        write_frame(stream, 0x02, &ls).await;

        let ack = read_frame(stream).await;
        assert_eq!(ack, vec![0x03]); // Login Acknowledged

        let cinfo = read_frame(stream).await;
        assert_eq!(cinfo[0], 0x00); // ClientInformation

        write_frame(stream, 0x07, &build_single_biome_registry_body(biome_entry)).await;
        write_frame(stream, 0x03, &[]).await; // FinishConfiguration

        let fin_ack = read_frame(stream).await;
        assert_eq!(fin_ack, vec![0x03]);
    }

    #[tokio::test]
    async fn play_to_start_configuration_hot_reconfig_loopback_779() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            complete_server_login_and_config(&mut sock, 2, "minecraft:plains").await;

            // Play -> send StartConfiguration (0x79 on Protocol 779)
            write_frame(&mut sock, 0x79, &[]).await;

            // Client must reply AcknowledgeConfiguration (0x0F on 779) on SAME TCP socket
            let ack_cfg = read_frame(&mut sock).await;
            assert_eq!(ack_cfg, vec![0x0F]);

            // Client re-sends ClientInformation (0x00) in Configuration state
            let cinfo2 = read_frame(&mut sock).await;
            assert_eq!(cinfo2[0], 0x00);

            // Server sends updated RegistryData + FinishConfiguration
            write_frame(
                &mut sock,
                0x07,
                &build_single_biome_registry_body("minecraft:desert"),
            )
            .await;
            write_frame(&mut sock, 0x03, &[]).await;

            let fin2 = read_frame(&mut sock).await;
            assert_eq!(fin2, vec![0x03]);
        });

        let mut conn = VanillaClientConn::connect_offline(
            "127.0.0.1",
            port,
            779,
            "Tester",
            Duration::from_secs(3),
        )
        .await
        .unwrap();
        conn.complete_login_to_play(Duration::from_secs(3))
            .await
            .unwrap();
        assert_eq!(conn.state(), ConnState::Play);
        assert_eq!(
            conn.registry()
                .registry_entry_count("minecraft:worldgen/biome"),
            1
        );

        let (pid, body) = conn.recv_packet().await.unwrap();
        let ev = conn.parse_play_packet(pid, &body).unwrap();
        assert!(matches!(ev, Some(WorldEvent::StartConfiguration)));

        // Smooth re-entry without closing TCP
        conn.reenter_configuration(Duration::from_secs(3))
            .await
            .unwrap();
        assert_eq!(conn.state(), ConnState::Play);
        assert_eq!(
            conn.registry()
                .registry_entry_count("minecraft:worldgen/biome"),
            1
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn store_cookie_caps_and_transfer_intent_3_loopback_779() {
        // 1. Verify cookie_jar 64-entry cap and 5KB payload cap
        let mut reg = VanillaRegistryStore::default();
        for i in 0..70 {
            reg.store_cookie(format!("rc:key_{i}"), vec![i as u8; 8]);
        }
        assert_eq!(reg.cookies.len(), VanillaRegistryStore::MAX_COOKIES);

        let mut oversized = Vec::new();
        write_string(&mut oversized, "rc:big");
        write_varint(&mut oversized, 5121);
        oversized.extend(std::iter::repeat_n(0xAAu8, 5121));
        assert!(VanillaClientConn::parse_store_cookie_packet(&oversized).is_err());

        // 2. Two-server Transfer (Intent=3) loopback with cookie_jar handoff
        let listener1 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port1 = listener1.local_addr().unwrap().port();
        let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port2 = listener2.local_addr().unwrap().port();

        let srv1 = tokio::spawn(async move {
            let (mut sock, _) = listener1.accept().await.unwrap();
            complete_server_login_and_config(&mut sock, 2, "minecraft:plains").await;

            // Send Play StoreCookie (0x7B on 779)
            let mut sc = Vec::new();
            write_string(&mut sc, "proxy:session_token");
            write_varint(&mut sc, 7);
            sc.extend_from_slice(b"tok-779");
            write_frame(&mut sock, 0x7B, &sc).await;

            // Send Play Transfer (0x85 on 779)
            let mut tr = Vec::new();
            write_string(&mut tr, "127.0.0.1");
            write_varint(&mut tr, port2 as i32);
            write_frame(&mut sock, 0x85, &tr).await;
        });

        let srv2 = tokio::spawn(async move {
            let (mut sock, _) = listener2.accept().await.unwrap();
            // Handshake MUST carry Intent = 3 (Transfer)
            let hs = read_frame(&mut sock).await;
            let mut c = 0usize;
            assert_eq!(read_varint(&hs, &mut c).unwrap(), 0x00);
            assert_eq!(read_varint(&hs, &mut c).unwrap(), 779);
            let _addr = read_string(&hs, &mut c, 255).unwrap();
            c += 2;
            assert_eq!(read_varint(&hs, &mut c).unwrap(), 3);

            let _ls = read_frame(&mut sock).await;
            let mut lsucc = Vec::new();
            lsucc.extend_from_slice(&[0x22u8; 16]);
            write_string(&mut lsucc, "Tester");
            write_varint(&mut lsucc, 0);
            write_frame(&mut sock, 0x02, &lsucc).await;

            assert_eq!(read_frame(&mut sock).await, vec![0x03]);
            assert_eq!(read_frame(&mut sock).await[0], 0x00);

            // Request the transferred cookie in Configuration (0x00)
            let mut creq = Vec::new();
            write_string(&mut creq, "proxy:session_token");
            write_frame(&mut sock, 0x00, &creq).await;

            // Read Config CookieResponse (0x01) and assert exact payload match
            let cresp = read_frame(&mut sock).await;
            let mut rc = 0usize;
            assert_eq!(read_varint(&cresp, &mut rc).unwrap(), 0x01);
            assert_eq!(
                read_string(&cresp, &mut rc, 32767).unwrap(),
                "proxy:session_token"
            );
            assert_eq!(cresp[rc], 1);
            rc += 1;
            let plen = read_varint(&cresp, &mut rc).unwrap() as usize;
            assert_eq!(&cresp[rc..rc + plen], b"tok-779");

            write_frame(&mut sock, 0x03, &[]).await;
            assert_eq!(read_frame(&mut sock).await, vec![0x03]);
        });

        let mut conn1 = VanillaClientConn::connect_offline(
            "127.0.0.1",
            port1,
            779,
            "Tester",
            Duration::from_secs(3),
        )
        .await
        .unwrap();
        conn1
            .complete_login_to_play(Duration::from_secs(3))
            .await
            .unwrap();

        let (p1, b1) = conn1.recv_packet().await.unwrap();
        match conn1.parse_play_packet(p1, &b1).unwrap() {
            Some(WorldEvent::StoreCookie { key, payload }) => conn1.store_cookie(key, payload),
            other => panic!("expected StoreCookie, got {other:?}"),
        }
        let (p2, b2) = conn1.recv_packet().await.unwrap();
        let (target_host, target_port) = match conn1.parse_play_packet(p2, &b2).unwrap() {
            Some(WorldEvent::TransferServer { host, port }) => (host, port),
            other => panic!("expected TransferServer, got {other:?}"),
        };
        let saved_cookies = conn1.registry().cookies.clone();
        drop(conn1);

        let mut conn2 = VanillaClientConn::connect_with_session_and_intent(
            &target_host,
            target_port,
            779,
            "Tester",
            None,
            HandshakeIntent::Transfer,
            Duration::from_secs(3),
        )
        .await
        .unwrap();
        conn2.set_initial_cookies(saved_cookies);
        conn2
            .complete_login_to_play(Duration::from_secs(3))
            .await
            .unwrap();
        assert_eq!(conn2.state(), ConnState::Play);

        srv1.await.unwrap();
        srv2.await.unwrap();
    }
}

#[cfg(test)]
mod disconnect_diagnostic_tests {
    use super::*;

    #[test]
    fn classifies_all_six_disconnect_categories() {
        let (k1, m1) = classify_disconnect_error(
            &ProtoError::Io(
                "failed to lookup address information: Name or service not known".to_owned(),
            ),
            "play.example.invalid:25565",
        );
        assert_eq!(k1, DisconnectKind::DnsOrSrvFailed);
        assert!(m1.contains("DNS/SRV"));

        let (k2, m2) = classify_disconnect_error(
            &ProtoError::Io("Connection refused (os error 111)".to_owned()),
            "127.0.0.1:25565",
        );
        assert_eq!(k2, DisconnectKind::TcpTimeoutOrRefused);
        assert!(m2.contains("TCP"));

        let (k3, m3) = classify_disconnect_error(
            &ProtoError::Io(
                "disconnected during login: Outdated client! Please use 26.4.1".to_owned(),
            ),
            "mc.example.com:25565",
        );
        assert_eq!(k3, DisconnectKind::ProtocolMismatch);
        assert!(m3.contains("26.4.1") && m3.contains("779"));

        let (k4, m4) = classify_disconnect_error(
            &ProtoError::Io("Mojang sessionserver join failed: HTTP 403".to_owned()),
            "mc.example.com:25565",
        );
        assert_eq!(k4, DisconnectKind::SessionVerificationFailed);
        assert!(m4.contains("Session"));

        let (k5, m5) = classify_disconnect_error(
            &ProtoError::Io(
                "disconnected during config: You are not whitelisted on this server".to_owned(),
            ),
            "mc.example.com:25565",
        );
        assert_eq!(k5, DisconnectKind::ServerKick);
        assert!(m5.contains("whitelisted"));

        let (k6, m6) =
            classify_disconnect_error(&ProtoError::UnexpectedEof, "mc.example.com:25565");
        assert_eq!(k6, DisconnectKind::DecodeError);
        assert!(m6.contains("解码异常"));
    }
}
