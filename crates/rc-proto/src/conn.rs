//! Pure-Rust async client connection implementing the Minecraft Java Edition
//! `Handshake -> Login -> Configuration -> Play` state machine over `tokio` TCP.
//!
//! Zero C dependencies (`no aws-lc-sys`). Designed to talk directly to a local
//! vanilla Java Edition server while keeping packet IDs isolated in one place.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::chunk::{read_i32_be, read_i64_be};
use crate::crypto::{Aes128Cfb8, generate_shared_secret, mojang_server_hash, rsa_pkcs1_v15_encrypt};
use crate::nbt::{parse_biome_nbt_compound, read_uuid, skip_nbt_payload};
use crate::text::decode_text_component_lossy;
use crate::{
    HandshakeIntent, HandshakePacket, ProtoError, WorldEvent,
    decode_compressed, frame_compressed, frame_uncompressed, read_string, read_varint,
    read_varint_async, write_string, write_varint,
};

/// Unpack a Minecraft packed 64-bit block position `(x: 26b, z: 26b, y: 12b)`.
#[inline]
pub fn unpack_block_pos(packed: i64) -> (i32, i32, i32) {
    let x = (packed >> 38) as i32;
    let y = ((packed << 52) >> 52) as i32;
    let z = ((packed << 26) >> 38) as i32;
    (x, y, z)
}

/// Pack a Minecraft block position into a 64-bit integer `(x: 26b, z: 26b, y: 12b)`.
#[inline]
pub fn pack_block_pos(x: i32, y: i32, z: i32) -> i64 {
    (((x as i64) & 0x3FF_FFFF) << 38)
        | (((z as i64) & 0x3FF_FFFF) << 12)
        | ((y as i64) & 0xFFF)
}

/// Unpack a Minecraft packed 64-bit section position `(sx: 22b, sz: 22b, sy: 20b)`.
#[inline]
pub fn unpack_section_pos(packed: i64) -> (i32, i32, i32) {
    let sx = (packed >> 42) as i32;
    let sz = ((packed << 22) >> 42) as i32;
    let sy = ((packed << 44) >> 44) as i32;
    (sx, sy, sz)
}


#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ConnState {
    Login,
    Configuration,
    Play,
}

/// Pure-Rust MD5 (RFC 1321) used exclusively for Vanilla Minecraft offline-mode UUID v3.
fn md5_digest(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0): (u32, u32, u32, u32) =
        (0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476);
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let tmp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

/// Vanilla Minecraft Java Edition offline-mode UUID v3: `UUID.nameUUIDFromBytes("OfflinePlayer:" + username)`.
pub fn offline_uuid_bytes(username: &str) -> [u8; 16] {
    let mut out = md5_digest(format!("OfflinePlayer:{username}").as_bytes());
    // Mark UUID version 3 / RFC 4122 variant bits.
    out[6] = (out[6] & 0x0F) | 0x30;
    out[8] = (out[8] & 0x3F) | 0x80;
    out
}

/// Active async TCP connection to a Minecraft Java Edition backend.
pub struct VanillaClientConn {
    stream: TcpStream,
    pub(crate) state: ConnState,
    compression_threshold: Option<usize>,
    pending_compression_threshold: Option<usize>,
    pub(crate) protocol_version: i32,
    cipher_tx: Option<Aes128Cfb8>,
    cipher_rx: Option<Aes128Cfb8>,
    registry: crate::java_registry::VanillaRegistryStore,
    config_resource_packs: Vec<WorldEvent>,
    pub(crate) brand_sent: bool,
}

impl VanillaClientConn {
    pub async fn connect_offline(
        host: &str,
        port: u16,
        protocol_version: i32,
        username: &str,
        timeout: Duration,
    ) -> Result<Self, ProtoError> {
        let stream = tokio::time::timeout(timeout, TcpStream::connect((host, port)))
            .await
            .map_err(|_| ProtoError::Io("connection timed out".to_owned()))?
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        let _ = stream.set_nodelay(true);

        let mut conn = Self {
            stream,
            state: ConnState::Login,
            compression_threshold: None,
            pending_compression_threshold: None,
            protocol_version,
            cipher_tx: None,
            cipher_rx: None,
            registry: crate::java_registry::VanillaRegistryStore::default(),
            config_resource_packs: Vec::new(),
            brand_sent: false,
        };

        // 1. Handshake (Login intent)
        let hs = HandshakePacket {
            protocol_version,
            server_address: host.to_owned(),
            server_port: port,
            intent: HandshakeIntent::Login,
        };
        conn.stream
            .write_all(&hs.encode_framed())
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        // 2. Login Start (packet ID 0x00 in Login state)
        let mut login = Vec::with_capacity(username.len() + 20);
        write_varint(&mut login, 0x00);
        write_string(&mut login, username);
        login.extend_from_slice(&offline_uuid_bytes(username));
        conn.send_raw(&login).await?;

        Ok(conn)
    }

    pub fn state(&self) -> ConnState {
        self.state
    }

    pub fn protocol_version(&self) -> i32 {
        self.protocol_version
    }

    pub fn registry(&self) -> &crate::java_registry::VanillaRegistryStore {
        &self.registry
    }

    pub fn set_initial_cookies(&mut self, cookies: std::collections::HashMap<String, Vec<u8>>) {
        self.registry.cookies.extend(cookies);
    }

    pub fn store_cookie(&mut self, key: String, payload: Vec<u8>) {
        self.registry.store_cookie(key, payload);
    }

    pub fn take_config_resource_packs(&mut self) -> Vec<WorldEvent> {
        std::mem::take(&mut self.config_resource_packs)
    }

    /// Decode Java `CookieRequest` (`0x00` Config / `0x16` Play).
    pub fn parse_cookie_request_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let key = read_string(body, &mut c, 32767)?;
        Ok(WorldEvent::CookieRequest { key })
    }

    /// Decode Java `StoreCookie` (`0x0A` Config / `0x76` Play); enforces Vanilla 5 KiB cookie limit.
    pub fn parse_store_cookie_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let key = read_string(body, &mut c, 32767)?;
        let len = read_varint(body, &mut c)?;
        if !(0..=5120).contains(&len) {
            return Err(ProtoError::Io(format!("invalid StoreCookie length: {len}")));
        }
        let end = c.checked_add(len as usize).ok_or(ProtoError::UnexpectedEof)?;
        if end > body.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let payload = body[c..end].to_vec();
        Ok(WorldEvent::StoreCookie { key, payload })
    }

    /// Decode Java `CustomPayload` (`0x01` Config / `0x19` Play) into `WorldEvent::CustomPayload`.
    pub fn parse_custom_payload_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let channel = read_string(body, &mut c, 32767)?;
        let max_len = 1_048_576usize;
        let remaining = body.len().saturating_sub(c);
        if remaining > max_len {
            return Err(ProtoError::Io(format!("CustomPayload too large: {remaining}")));
        }
        let data = body[c..].to_vec();
        Ok(WorldEvent::CustomPayload { channel, data })
    }

    /// Decode Java 1.21.2+/26.4.1 `UpdateRecipes` summary counts (`property_set_count`, `stonecutter_count`).
    pub fn parse_update_recipes_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let property_set_count = read_varint(body, &mut c)?.max(0) as usize;
        // Skip property set entries safely; fall back to 0 stonecutter recipes if variable entries terminate early.
        let mut stonecutter_count = 0usize;
        for _ in 0..property_set_count.min(256) {
            if read_string(body, &mut c, 256).is_err() {
                return Ok(WorldEvent::UpdateRecipes { property_set_count, stonecutter_count: 0 });
            }
            let Ok(item_count) = read_varint(body, &mut c) else {
                return Ok(WorldEvent::UpdateRecipes { property_set_count, stonecutter_count: 0 });
            };
            if !(0..=65_536).contains(&item_count) {
                return Ok(WorldEvent::UpdateRecipes { property_set_count, stonecutter_count: 0 });
            }
            for _ in 0..(item_count as usize) {
                if read_varint(body, &mut c).is_err() {
                    return Ok(WorldEvent::UpdateRecipes { property_set_count, stonecutter_count: 0 });
                }
            }
        }
        if let Ok(sc) = read_varint(body, &mut c) {
            stonecutter_count = sc.max(0) as usize;
        }
        Ok(WorldEvent::UpdateRecipes { property_set_count, stonecutter_count })
    }

    /// Parse Configuration `RegistryData (0x07)` entries into `VanillaRegistryStore`.
    pub fn parse_registry_data_packet(
        body: &[u8],
        store: &mut crate::java_registry::VanillaRegistryStore,
    ) -> Result<(), ProtoError> {
        let mut c = 0;
        let registry_id = read_string(body, &mut c, 256)?;
        let entry_count = read_varint(body, &mut c)?;
        if !(0..=65_536).contains(&entry_count) {
            return Err(ProtoError::Io(format!("invalid RegistryData entry_count: {entry_count}")));
        }
        let mut entries = Vec::with_capacity((entry_count as usize).min(4096));
        let is_biome_reg = registry_id == "minecraft:worldgen/biome"
            || registry_id.ends_with("/biome");
        for _ in 0..(entry_count as usize) {
            let entry_id = read_string(body, &mut c, 256)?;
            if c >= body.len() {
                break;
            }
            let has_data = body[c] != 0;
            c += 1;
            if has_data && c < body.len() {
                let tag = body[c];
                c += 1;
                if is_biome_reg && tag == 10 {
                    match parse_biome_nbt_compound(body, &mut c, &entry_id) {
                        Ok(atmo) => store.register_biome(entry_id.clone(), atmo),
                        Err(_) => {
                            entries.push(entry_id);
                            break;
                        }
                    }
                } else if skip_nbt_payload(body, &mut c, tag, 0).is_err() {
                    entries.push(entry_id);
                    break;
                }
            }
            entries.push(entry_id);
        }
        store.register_registry_entries(registry_id, entries);
        Ok(())
    }

    /// Parse Configuration `UpdateTags (0x0D)` registries and tag ID lists into `VanillaRegistryStore`.
    pub fn parse_update_tags_packet(
        body: &[u8],
        store: &mut crate::java_registry::VanillaRegistryStore,
    ) -> Result<(), ProtoError> {
        let mut c = 0;
        let registry_count = read_varint(body, &mut c)?;
        if !(0..=4_096).contains(&registry_count) {
            return Err(ProtoError::Io(format!("invalid UpdateTags registry_count: {registry_count}")));
        }
        for _ in 0..(registry_count as usize) {
            let _registry_id = read_string(body, &mut c, 256)?;
            let tag_count = read_varint(body, &mut c)?;
            if !(0..=65_536).contains(&tag_count) {
                break;
            }
            for _ in 0..(tag_count as usize) {
                let tag_name = read_string(body, &mut c, 256)?;
                let id_count = read_varint(body, &mut c)?;
                if !(0..=65_536).contains(&id_count) {
                    break;
                }
                let mut ids = Vec::with_capacity((id_count as usize).min(4096));
                for _ in 0..(id_count as usize) {
                    if let Ok(id) = read_varint(body, &mut c) {
                        ids.push(id);
                    } else {
                        break;
                    }
                }
                store.register_tag(tag_name, ids);
            }
        }
        Ok(())
    }

    /// Read a single VarInt from the TCP stream (transparently AES-128/CFB8 decrypted if active).
    async fn read_varint_stream(&mut self) -> Result<i32, ProtoError> {
        if self.cipher_rx.is_none() {
            return read_varint_async(&mut self.stream).await;
        }
        let mut num_read = 0u32;
        let mut result = 0u32;
        loop {
            let mut b = [0u8; 1];
            self.stream
                .read_exact(&mut b)
                .await
                .map_err(|e| ProtoError::Io(e.to_string()))?;
            if let Some(dec) = self.cipher_rx.as_mut() {
                dec.decrypt_in_place(&mut b);
            }
            let byte = b[0];
            if num_read >= 5 {
                return Err(ProtoError::VarIntTooLong);
            }
            result |= ((byte & 0x7F) as u32) << (7 * num_read);
            num_read += 1;
            if (byte & 0x80) == 0 {
                break;
            }
        }
        Ok(result as i32)
    }

    /// Encode & send a single packet payload (transparently AES-128/CFB8 encrypted if active).
    pub async fn send_raw(&mut self, payload: &[u8]) -> Result<(), ProtoError> {
        let mut frame = match self.compression_threshold {
            Some(threshold) => frame_compressed(payload, threshold)?,
            None => frame_uncompressed(payload),
        };
        if let Some(enc) = self.cipher_tx.as_mut() {
            enc.encrypt_in_place(&mut frame);
        }
        self.stream
            .write_all(&frame)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))
    }

    /// Read the next framed (and decrypted/decompressed if enabled) packet `(packet_id, body)`.
    pub async fn recv_packet(&mut self) -> Result<(i32, Vec<u8>), ProtoError> {
        let frame_len = self.read_varint_stream().await?;
        if frame_len <= 0 || frame_len > 16 * 1024 * 1024 {
            return Err(ProtoError::Io(format!("invalid frame length: {frame_len}")));
        }
        let mut raw = vec![0u8; frame_len as usize];
        self.stream
            .read_exact(&mut raw)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        if let Some(dec) = self.cipher_rx.as_mut() {
            dec.decrypt_in_place(&mut raw);
        }

        let payload = if self.compression_threshold.is_some() {
            decode_compressed(&raw)?
        } else {
            raw
        };

        let mut cursor = 0;
        let packet_id = read_varint(&payload, &mut cursor)?;
        Ok((packet_id, payload[cursor..].to_vec()))
    }

    /// Send `ClientInformation` (`0x00` in Configuration state) so real vanilla servers
    /// know our view distance, locale, and skin layers.
    async fn send_config_client_info(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(32);
        write_varint(&mut pkt, 0x00);
        write_string(&mut pkt, "en_us");
        pkt.push(10); // view_distance = 10 chunks
        write_varint(&mut pkt, 0); // chat_mode = enabled
        pkt.push(1); // chat_colors = true
        pkt.push(0x7F); // displayed_skin_parts = all
        write_varint(&mut pkt, 1); // main_hand = right
        pkt.push(0); // enable_text_filtering = false
        pkt.push(1); // allow_server_listings = true
        write_varint(&mut pkt, 0); // particle_status = all (1.21.2+)
        self.send_raw(&pkt).await
    }

    /// Drive `Login -> Configuration -> Play` handshake automatically against a real vanilla server.
    pub async fn complete_login_to_play(&mut self, timeout: Duration) -> Result<(), ProtoError> {
        tokio::time::timeout(timeout, async {
            loop {
                let (id, body) = self.recv_packet().await?;
                let mut c = 0;
                match self.state {
                    ConnState::Login => match id {
                        0x00 => {
                            let reason = read_string(&body, &mut c, 32767)?;
                            return Err(ProtoError::Io(format!("disconnected during login: {reason}")));
                        }
                        0x01 => {
                            // EncryptionRequest (Hello): server_id, public_key (DER), verify_token, should_authenticate
                            let server_id = read_string(&body, &mut c, 64)?;
                            let pk_len = read_varint(&body, &mut c)?.max(0) as usize;
                            if c + pk_len > body.len() {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            let public_key = &body[c..c + pk_len];
                            c += pk_len;
                            let vt_len = read_varint(&body, &mut c)?.max(0) as usize;
                            if c + vt_len > body.len() {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            let verify_token = &body[c..c + vt_len];
                            c += vt_len;
                            let should_auth = c >= body.len() || body[c] != 0;

                            let shared_secret = generate_shared_secret()?;
                            let server_hash = mojang_server_hash(&server_id, &shared_secret, public_key);
                            if should_auth {
                                let session = crate::mojang_auth::MojangSessionConfig::load(None)
                                    .ok_or_else(|| {
                                        ProtoError::Io(
                                            "online-mode server requires Mojang session config, but none was found"
                                                .to_owned(),
                                        )
                                    })?;
                                session.join_sessionserver(&server_hash).map_err(|e| {
                                    ProtoError::Io(format!("Mojang sessionserver join failed: {e}"))
                                })?;
                            }

                            let enc_secret = rsa_pkcs1_v15_encrypt(public_key, &shared_secret)?;
                            let enc_token = rsa_pkcs1_v15_encrypt(public_key, verify_token)?;

                            // Send C2S EncryptionResponse (0x01) in plaintext, then activate AES-128/CFB8!
                            let mut resp = Vec::with_capacity(enc_secret.len() + enc_token.len() + 12);
                            write_varint(&mut resp, 0x01);
                            write_varint(&mut resp, enc_secret.len() as i32);
                            resp.extend_from_slice(&enc_secret);
                            write_varint(&mut resp, enc_token.len() as i32);
                            resp.extend_from_slice(&enc_token);
                            self.send_raw(&resp).await?;

                            self.cipher_tx = Some(Aes128Cfb8::new(shared_secret));
                            self.cipher_rx = Some(Aes128Cfb8::new(shared_secret));
                        }
                        0x02 => {
                            // Login Finished -> acknowledge (uncompressed on 26.4.1 if compression was deferred),
                            // then activate deferred compression and enter Configuration state.
                            self.send_raw(&[0x03]).await?;
                            if let Some(th) = self.pending_compression_threshold.take() {
                                self.compression_threshold = Some(th);
                            }
                            self.state = ConnState::Configuration;
                            // Immediately send ClientInformation as expected by modern vanilla servers.
                            self.send_config_client_info().await?;
                        }
                        0x03 => {
                            let threshold = read_varint(&body, &mut c)?;
                            let parsed = if threshold >= 0 {
                                Some(threshold as usize)
                            } else {
                                None
                            };
                            if self.protocol_version >= 779 {
                                // Java 26.4.1 (protocol 779) defers activating compression until Configuration state.
                                self.pending_compression_threshold = parsed;
                            } else {
                                self.compression_threshold = parsed;
                            }
                        }
                        0x04 => {
                            // Login Plugin Request: message_id (VarInt), channel (Identifier), data (remaining)
                            // Reply with C2S Login Plugin Response (0x02, message_id, understood=false).
                            let message_id = read_varint(&body, &mut c)?;
                            let mut resp = Vec::with_capacity(8);
                            write_varint(&mut resp, 0x02);
                            write_varint(&mut resp, message_id);
                            resp.push(0); // understood = false
                            self.send_raw(&resp).await?;
                        }
                        0x06 => {
                            // Java 26.4+ `minecraft:apply_options` -> acknowledge with `options_applied` (0x05)
                            // so compression/encryption transitions cleanly on 26.4 / 26.4.1 servers.
                            self.send_raw(&[0x05]).await?;
                        }
                        _ => {}
                    },
                    ConnState::Configuration => match id {
                        0x02 => {
                            let reason = crate::text::read_nbt_text_component(&body, &mut c)
                                .unwrap_or_else(|_| {
                                    c = 0;
                                    decode_text_component_lossy(&body, &mut c)
                                });
                            return Err(ProtoError::Io(format!("disconnected during config: {reason}")));
                        }
                        0x03 => {
                            // Finish Configuration -> acknowledge and enter Play state.
                            self.send_raw(&[0x03]).await?;
                            self.state = ConnState::Play;
                            return Ok(());
                        }
                        0x01 => {
                            // Configuration CustomPayload: respond to minecraft:brand with client brand.
                            if let Ok(WorldEvent::CustomPayload { channel, .. }) =
                                Self::parse_custom_payload_packet(&body[c..])
                            {
                                if channel == "minecraft:brand" {
                                    let _ = self.send_client_brand("rustcraft").await;
                                }
                            }
                        }
                        0x00 => {
                            // Configuration CookieRequest: key (Identifier) -> CookieResponse (0x01 C2S)
                            if let Ok(key) = read_string(&body, &mut c, 256) {
                                let stored = self.registry.get_cookie(&key).map(|v| v.to_vec());
                                self.send_cookie_response(&key, stored.as_deref()).await?;
                            }
                        }
                        0x04 => {
                            // Configuration KeepAlive -> echo id back.
                            let ka_id = read_i64_be(&body, &mut c)?;
                            let mut ack = Vec::with_capacity(9);
                            write_varint(&mut ack, 0x04);
                            ack.extend_from_slice(&ka_id.to_be_bytes());
                            self.send_raw(&ack).await?;
                        }
                        0x05 => {
                            // Configuration Ping (i32) -> Pong (`0x05` C2S).
                            let ping_id = read_i32_be(&body, &mut c)?;
                            let mut pong = Vec::with_capacity(5);
                            write_varint(&mut pong, 0x05);
                            pong.extend_from_slice(&ping_id.to_be_bytes());
                            self.send_raw(&pong).await?;
                        }
                        0x07 => {
                            // Configuration RegistryData -> parse into VanillaRegistryStore
                            let _ = Self::parse_registry_data_packet(&body[c..], &mut self.registry);
                        }
                        x if x == if self.protocol_version >= 779 { 0x0B } else { 0x0A } => {
                            // Configuration StoreCookie -> persist cookie in VanillaRegistryStore
                            if let Ok(WorldEvent::StoreCookie { key, payload }) =
                                Self::parse_store_cookie_packet(&body[c..])
                            {
                                self.registry.store_cookie(key, payload);
                            }
                        }
                        x if x == if self.protocol_version >= 779 { 0x0E } else { 0x0D } => {
                            // Configuration UpdateTags -> parse into VanillaRegistryStore
                            let _ = Self::parse_update_tags_packet(&body[c..], &mut self.registry);
                        }
                        0x09 => {
                            // Configuration AddResourcePack: uuid (16B), url, hash, forced, [prompt]
                            if let Ok(uuid) = read_uuid(&body, &mut c) {
                                let url = read_string(&body, &mut c, 32767).unwrap_or_default();
                                let hash = read_string(&body, &mut c, 40).unwrap_or_default();
                                let forced = if c < body.len() {
                                    let v = body[c] != 0;
                                    c += 1;
                                    v
                                } else {
                                    false
                                };
                                let prompt = if c < body.len() {
                                    let has_prompt = body[c] != 0;
                                    c += 1;
                                    if has_prompt {
                                        crate::text::read_nbt_text_component(&body, &mut c).ok()
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                                if !url.is_empty() {
                                    self.config_resource_packs.push(WorldEvent::ResourcePackPush {
                                        uuid,
                                        url,
                                        hash,
                                        forced,
                                        prompt,
                                    });
                                }
                                // Acknowledge ACCEPTED (3) then SUCCESSFULLY_LOADED (0) during Configuration
                                // so servers requiring a pack before FinishConfiguration don't stall;
                                // Play entry immediately downloads and applies queued packs via NetCache.
                                for status in [3i32, 0i32] {
                                    let mut ack = Vec::with_capacity(20);
                                    write_varint(&mut ack, 0x06);
                                    ack.extend_from_slice(&uuid);
                                    write_varint(&mut ack, status);
                                    self.send_raw(&ack).await?;
                                }
                            }
                        }
                        x if x == if self.protocol_version >= 779 { 0x0F } else { 0x0E } => {
                            // Clientbound KnownPacks (0x0E on 1.21.4, 0x0F on 26.4.1) -> respond with Serverbound KnownPacks (`0x07`, 0 packs)
                            // so the server sends full RegistryData or continues cleanly.
                            let mut ack = Vec::with_capacity(2);
                            write_varint(&mut ack, 0x07);
                            write_varint(&mut ack, 0);
                            self.send_raw(&ack).await?;
                        }
                        _ => {}
                    },
                    ConnState::Play => return Ok(()),
                }
            }
        })
        .await
        .map_err(|_| ProtoError::Io("timed out waiting to enter Play state".to_owned()))?
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BossBarAction;
    use tokio::net::TcpListener;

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
            sock.write_all(&frame_compressed(&fin, 256).unwrap()).await.unwrap();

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
            sock.write_all(&frame_compressed(&[0x0E, 0x00], 256).unwrap()).await.unwrap();

            // Receive KnownPacks Ack (0x07, 0x00)
            let kp_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut kp = vec![0u8; kp_len];
            sock.read_exact(&mut kp).await.unwrap();
            assert_eq!(decode_compressed(&kp).unwrap(), [0x07, 0x00]);

            // Send Finish Configuration (0x03)
            sock.write_all(&frame_compressed(&[0x03], 256).unwrap()).await.unwrap();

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
        client.complete_login_to_play(Duration::from_secs(3)).await.unwrap();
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
            Some(WorldEvent::TimeUpdate { world_age, time_of_day }) => {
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
            Some(WorldEvent::BlockEntityData { x, y, z, kind }) => {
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
            Some(WorldEvent::HealthUpdate { health, food, saturation }) => {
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
            Some(WorldEvent::BossBar { action: BossBarAction::Add { title, health, color, division }, .. }) => {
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
        let ev = VanillaClientConn::parse_play_event(0x10, &body).unwrap().unwrap();
        match ev {
            WorldEvent::CommandSuggestions { id, start, length, matches } => {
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
        let ev2 = VanillaClientConn::parse_play_event(0x4A, &rp).unwrap().unwrap();
        match ev2 {
            WorldEvent::ResourcePackPush { uuid, url, hash, forced, prompt } => {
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
            Some(WorldEvent::ContainerSetContent { window_id: 0, state_id: 7, slots }) => {
                assert_eq!(slots, vec![(1, 1070), (1, 1090), (1, 1607)]);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // Respawn (0x55) -> minecraft:the_nether & minecraft:the_end
        let mut rbuf = Vec::new();
        write_varint(&mut rbuf, 1);
        write_string(&mut rbuf, "minecraft:the_nether");
        match VanillaClientConn::parse_play_event_779(0x55, &rbuf).unwrap() {
            Some(WorldEvent::DimensionRespawn { dimension_name }) => {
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
        for (k, v) in [("grass_color", "#df6827"), ("foliage_color", "#e68e30"), ("water_color", "#375154")] {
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
        let atmo = store.biomes.get("minecraft:dappled_forest").expect("dappled_forest biome parsed");
        let g = atmo.grass_color.expect("grass_color present");
        let f = atmo.foliage_color.expect("foliage_color present");
        assert!(g[0] > 0.65 && g[1] < 0.25 && g[2] < 0.05, "expected orange-warm grass linear RGB, got {g:?}");
        assert!(f[0] > 0.70 && f[1] > 0.20 && f[2] < 0.06, "expected gold-orange foliage linear RGB, got {f:?}");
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
            store.registry_entries.get("minecraft:worldgen/biome").unwrap(),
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
            Some(WorldEvent::UpdateRecipes { property_set_count: 1, stonecutter_count: 3 }) => {}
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
            WorldEvent::UpdateRecipes { property_set_count: 5, stonecutter_count: 0 } => {}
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
            sock.write_all(&frame_uncompressed(&brand_pkt)).await.unwrap();

            // Verify client replies with Config CustomPayload (0x02): minecraft:brand = "rustcraft"
            let c_len = read_varint_async(&mut sock).await.unwrap() as usize;
            let mut c_brand = vec![0u8; c_len];
            sock.read_exact(&mut c_brand).await.unwrap();
            let mut cc = 0;
            assert_eq!(read_varint(&c_brand, &mut cc).unwrap(), 0x02);
            assert_eq!(read_string(&c_brand, &mut cc, 64).unwrap(), "minecraft:brand");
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
            for _ in 0..2 {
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
            assert_eq!(seen, vec![3, 0]);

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
        conn.complete_login_to_play(Duration::from_secs(3)).await.unwrap();
        assert_eq!(conn.state(), ConnState::Play);
        assert_eq!(conn.registry().registry_entry_count("minecraft:worldgen/biome"), 1);
        assert!(conn.registry().block_has_tag("minecraft:logs", 17));
        let packs = conn.take_config_resource_packs();
        assert_eq!(packs.len(), 1);
        match &packs[0] {
            WorldEvent::ResourcePackPush { uuid, url, hash, forced, prompt } => {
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
                0xb5, 0x0a, 0xd3, 0x85, 0x82, 0x9d, 0x31, 0x41,
                0xa2, 0x16, 0x7e, 0x7d, 0x75, 0x39, 0xba, 0x7f,
            ]
        );
    }
}
