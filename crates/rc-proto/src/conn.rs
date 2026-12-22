//! Pure-Rust async client connection implementing the Minecraft Java Edition
//! `Handshake -> Login -> Configuration -> Play` state machine over `tokio` TCP.
//!
//! Zero C dependencies (`no aws-lc-sys`). Designed to talk directly to a local
//! vanilla Java Edition server while keeping packet IDs isolated in one place.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::chunk::{DecodedChunk, decode_chunk_sections, read_f32_be, read_f64_be, read_i32_be, read_i64_be};
use crate::crypto::{Aes128Cfb8, generate_shared_secret, mojang_server_hash, rsa_pkcs1_v15_encrypt};
use crate::text::decode_text_component_lossy;
use crate::{
    BossBarAction, HandshakeIntent, HandshakePacket, PlayerListDelta, ProtoError, WorldEvent,
    decode_compressed, frame_compressed, frame_uncompressed, read_string, read_varint,
    read_varint_async, read_varlong, write_string, write_varint,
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

fn read_i16_be(buf: &[u8], cursor: &mut usize) -> Result<i16, ProtoError> {
    if *cursor + 2 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = i16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]);
    *cursor += 2;
    Ok(v)
}

fn read_uuid(buf: &[u8], cursor: &mut usize) -> Result<[u8; 16], ProtoError> {
    if *cursor + 16 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let mut out = [0u8; 16];
    out.copy_from_slice(&buf[*cursor..*cursor + 16]);
    *cursor += 16;
    Ok(out)
}

fn skip_nbt_payload(buf: &[u8], c: &mut usize, tag: u8, depth: u8) -> Result<(), ProtoError> {
    if depth > 24 {
        return Err(ProtoError::Io("NBT skip depth exceeded".to_owned()));
    }
    let advance = |buf: &[u8], c: &mut usize, n: usize| -> Result<(), ProtoError> {
        if (*c).checked_add(n).map_or(true, |end| end > buf.len()) {
            return Err(ProtoError::UnexpectedEof);
        }
        *c += n;
        Ok(())
    };
    let read_u8 = |buf: &[u8], c: &mut usize| -> Result<u8, ProtoError> {
        if *c >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let v = buf[*c];
        *c += 1;
        Ok(v)
    };
    let read_u16_be = |buf: &[u8], c: &mut usize| -> Result<u16, ProtoError> {
        if *c + 2 > buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let v = u16::from_be_bytes([buf[*c], buf[*c + 1]]);
        *c += 2;
        Ok(v)
    };
    match tag {
        0 => Ok(()),
        1 => advance(buf, c, 1),
        2 => advance(buf, c, 2),
        3 | 5 => advance(buf, c, 4),
        4 | 6 => advance(buf, c, 8),
        7 => {
            let n = read_i32_be(buf, c)?;
            if n < 0 {
                return Err(ProtoError::Io(format!("negative NBT byte array len: {n}")));
            }
            advance(buf, c, n as usize)
        }
        8 => {
            let n = read_u16_be(buf, c)? as usize;
            advance(buf, c, n)
        }
        9 => {
            let elem_tag = read_u8(buf, c)?;
            let n = read_i32_be(buf, c)?;
            if n < 0 {
                return Err(ProtoError::Io(format!("negative NBT list len: {n}")));
            }
            for _ in 0..(n as usize).min(4096) {
                skip_nbt_payload(buf, c, elem_tag, depth + 1)?;
            }
            Ok(())
        }
        10 => loop {
            let t = read_u8(buf, c)?;
            if t == 0 {
                return Ok(());
            }
            let name_len = read_u16_be(buf, c)? as usize;
            advance(buf, c, name_len)?;
            skip_nbt_payload(buf, c, t, depth + 1)?;
        },
        11 => {
            let n = read_i32_be(buf, c)?;
            if n < 0 {
                return Err(ProtoError::Io(format!("negative NBT int array len: {n}")));
            }
            let bytes = (n as usize)
                .checked_mul(4)
                .ok_or_else(|| ProtoError::Io("NBT int array overflow".to_owned()))?;
            advance(buf, c, bytes)
        }
        12 => {
            let n = read_i32_be(buf, c)?;
            if n < 0 {
                return Err(ProtoError::Io(format!("negative NBT long array len: {n}")));
            }
            let bytes = (n as usize)
                .checked_mul(8)
                .ok_or_else(|| ProtoError::Io("NBT long array overflow".to_owned()))?;
            advance(buf, c, bytes)
        }
        other => Err(ProtoError::Io(format!("unknown NBT tag: {other}"))),
    }
}

fn skip_anonymous_nbt(buf: &[u8], c: &mut usize) -> Result<(), ProtoError> {
    if *c >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let tag = buf[*c];
    *c += 1;
    skip_nbt_payload(buf, c, tag, 0)
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ConnState {
    Login,
    Configuration,
    Play,
}

/// Deterministic offline-mode UUID v3-shaped placeholder for local vanilla testing.
pub fn offline_uuid_bytes(username: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in format!("OfflinePlayer:{username}").as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    out[0..8].copy_from_slice(&h.to_be_bytes());
    out[8..16].copy_from_slice(&h.rotate_left(17).to_be_bytes());
    // Mark UUID version 3 / RFC 4122 variant bits.
    out[6] = (out[6] & 0x0F) | 0x30;
    out[8] = (out[8] & 0x3F) | 0x80;
    out
}

/// Active async TCP connection to a Minecraft Java Edition backend.
pub struct VanillaClientConn {
    stream: TcpStream,
    state: ConnState,
    compression_threshold: Option<usize>,
    pending_compression_threshold: Option<usize>,
    protocol_version: i32,
    cipher_tx: Option<Aes128Cfb8>,
    cipher_rx: Option<Aes128Cfb8>,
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
            result |= ((byte & 0x7F) as u32) << (7 * num_read);
            num_read += 1;
            if num_read > 5 {
                return Err(ProtoError::VarIntTooLong);
            }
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

                            let shared_secret = generate_shared_secret();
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
                        0x00 => {
                            // Configuration CookieRequest: key (Identifier) -> CookieResponse (0x01 C2S, has_payload=false)
                            if let Ok(key) = read_string(&body, &mut c, 256) {
                                let mut resp = Vec::with_capacity(key.len() + 6);
                                write_varint(&mut resp, 0x01);
                                write_string(&mut resp, &key);
                                resp.push(0); // no stored cookie payload
                                self.send_raw(&resp).await?;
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
                            // Configuration RegistryData: registry_id (Identifier), entry_count (VarInt)
                            let _ = read_string(&body, &mut c, 256);
                            let _ = read_varint(&body, &mut c);
                        }
                        0x0D => {
                            // Configuration UpdateTags: registry_count (VarInt)
                            let _ = read_varint(&body, &mut c);
                        }
                        0x09 => {
                            // Configuration AddResourcePack: uuid (16B), url, hash, forced, [prompt]
                            if body.len() >= c + 16 {
                                let mut uuid = [0u8; 16];
                                uuid.copy_from_slice(&body[c..c + 16]);
                                // Acknowledge ACCEPTED (3) then SUCCESSFULLY_LOADED (0) so forced packs don't kick.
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

    /// Protocol-aware Play packet decoder supporting both Java `26.4.1` (779) and `1.21.4` (769).
    pub fn parse_play_packet(&self, packet_id: i32, body: &[u8]) -> Result<Option<WorldEvent>, ProtoError> {
        if self.protocol_version >= 779 {
            Self::parse_play_event_779(packet_id, body)
        } else {
            Self::parse_play_event(packet_id, body)
        }
    }

    /// Official Mojang Java `26.4.1` (protocol 779) clientbound Play packet decoder.
    pub fn parse_play_event_779(packet_id: i32, body: &[u8]) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0;
        match packet_id {
            0x01 => Self::parse_play_event(0x01, body), // add_entity
            0x09 => {
                // block_update: packed pos (i64), block_state (VarInt)
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                let state_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::BlockChanged { x, y, z, state_id: state_id as u32 }))
            }
            0x0A => Self::parse_play_event(0x0A, body), // boss_event
            0x0C => {
                let batch_size = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ChunkBatchFinished { batch_size }))
            }
            0x21 => {
                // disconnect (text component NBT or string)
                let reason = crate::text::read_nbt_text_component(body, &mut c)
                    .unwrap_or_else(|_| {
                        c = 0;
                        decode_text_component_lossy(body, &mut c)
                    });
                Ok(Some(WorldEvent::Disconnect { reason }))
            }
            0x24 => {
                // entity_position_sync (26.4.1): entity_id (VarInt), PositionPath (type VarInt: 0=Linear(x,y,z), 1=Stepped(count, [x,y,z,ticks]...))
                let id = read_varint(body, &mut c)?;
                let path_type = read_varint(body, &mut c)?;
                let (x, y, z) = if path_type == 0 {
                    (read_f64_be(body, &mut c)?, read_f64_be(body, &mut c)?, read_f64_be(body, &mut c)?)
                } else {
                    let count = read_varint(body, &mut c)?.clamp(0, 128) as usize;
                    let mut last = None;
                    for _ in 0..count {
                        let sx = read_f64_be(body, &mut c)?;
                        let sy = read_f64_be(body, &mut c)?;
                        let sz = read_f64_be(body, &mut c)?;
                        let _ticks = read_varint(body, &mut c)?;
                        last = Some((sx, sy, sz));
                    }
                    match last {
                        Some(p) => p,
                        None => return Ok(None),
                    }
                };
                if !x.is_finite() || !y.is_finite() || !z.is_finite()
                    || x.abs() > 30_000_000.0 || y.abs() > 10_000.0 || z.abs() > 30_000_000.0
                {
                    return Ok(None);
                }
                Ok(Some(WorldEvent::EntityMove { id, x, y, z }))
            }
            0x2E => {
                // keep_alive (i64)
                let id = read_i64_be(body, &mut c)?;
                Ok(Some(WorldEvent::KeepAlive { id }))
            }
            0x2F => {
                // level_chunk_with_light (raw chunk bytes parsed via parse_chunk_data)
                Ok(None)
            }
            0x37 | 0x38 => {
                // move_entity_pos / pos_rot (26.4.1): entity_id (VarInt), properties (VarInt: bit0=onGround, >>1=stepCount), VecDelta
                let id = read_varint(body, &mut c)?;
                let props = read_varint(body, &mut c)?;
                let step_count = ((props as u32) >> 1) as usize;
                let (mut dx, mut dy, mut dz) = (0.0f64, 0.0f64, 0.0f64);
                if step_count == 0 {
                    dx = read_i16_be(body, &mut c)? as f64 / 4096.0;
                    dy = read_i16_be(body, &mut c)? as f64 / 4096.0;
                    dz = read_i16_be(body, &mut c)? as f64 / 4096.0;
                } else {
                    if c >= body.len() {
                        return Err(ProtoError::UnexpectedEof);
                    }
                    c += 1; // startImmediately bool
                    for _ in 0..step_count.min(64) {
                        let _ticks = read_varint(body, &mut c)?;
                        dx += read_i16_be(body, &mut c)? as f64 / 4096.0;
                        dy += read_i16_be(body, &mut c)? as f64 / 4096.0;
                        dz += read_i16_be(body, &mut c)? as f64 / 4096.0;
                    }
                }
                Ok(Some(WorldEvent::EntityMoveDelta { id, dx, dy, dz }))
            }
            0x4A => {
                // player_position: teleport_id (VarInt), x,y,z (f64), vx,vy,vz (f64), yaw,pitch (f32), relatives (i32)
                let teleport_id = read_varint(body, &mut c)?;
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                let _vx = read_f64_be(body, &mut c)?;
                let _vy = read_f64_be(body, &mut c)?;
                let _vz = read_f64_be(body, &mut c)?;
                let yaw = read_f32_be(body, &mut c)?;
                let pitch = read_f32_be(body, &mut c)?;
                let _relatives = if c + 4 <= body.len() {
                    read_i32_be(body, &mut c)?
                } else {
                    0
                };
                Ok(Some(WorldEvent::Teleport {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    teleport_id,
                }))
            }
            0x4F => {
                // remove_entities: count (VarInt), ids...
                let count = read_varint(body, &mut c)?.clamp(0, 1024) as usize;
                let mut ids = Vec::with_capacity(count);
                for _ in 0..count {
                    ids.push(read_varint(body, &mut c)?);
                }
                Ok(Some(WorldEvent::EntityRemove { ids }))
            }
            0x6B => {
                // set_health: health (f32), food (VarInt), saturation (f32)
                let health = read_f32_be(body, &mut c)?;
                let food = read_varint(body, &mut c)?;
                let saturation = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::HealthUpdate { health, food, saturation }))
            }
            0x7D => {
                // system_chat: NBT text component + overlay bool
                let msg = crate::text::read_nbt_text_component(body, &mut c)
                    .unwrap_or_else(|_| {
                        c = 0;
                        decode_text_component_lossy(body, &mut c)
                    });
                let overlay = c < body.len() && body[c] != 0;
                if overlay {
                    Ok(Some(WorldEvent::ActionBarText { text: msg }))
                } else {
                    Ok(Some(WorldEvent::Chat { message: msg }))
                }
            }
            0x06 => Self::parse_play_event(0x06, body), // block_destruction
            0x12 => {
                // container_close (26.4.1): window_id (VarInt)
                let window_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ContainerClose { window_id }))
            }
            0x13 => {
                // container_set_content (26.4.1): window_id (VarInt), state_id (VarInt), count (VarInt), slots...
                let window_id = read_varint(body, &mut c)?;
                let state_id = read_varint(body, &mut c)?;
                let count = read_varint(body, &mut c)?.clamp(0, 128) as usize;
                let mut slots = Vec::with_capacity(count);
                for _ in 0..count {
                    let item_count = match read_varint(body, &mut c) {
                        Ok(v) => v,
                        Err(_) => break,
                    };
                    if item_count <= 0 {
                        slots.push((0, 0));
                    } else {
                        let item_id = read_varint(body, &mut c).unwrap_or(0);
                        let added = read_varint(body, &mut c).unwrap_or(0);
                        let removed = read_varint(body, &mut c).unwrap_or(0);
                        slots.push((item_count, item_id));
                        // Skip common 1.21.4+ / 26.4.1 survival data components
                        let mut skip_ok = true;
                        for _ in 0..added.clamp(0, 32) {
                            let Ok(comp_id) = read_varint(body, &mut c) else { skip_ok = false; break; };
                            match comp_id {
                                0 => {
                                    // custom_data -> anonymous NBT compound/tag
                                    if skip_anonymous_nbt(body, &mut c).is_err() {
                                        skip_ok = false;
                                        break;
                                    }
                                }
                                1 | 2 | 3 | 12 | 19 => {
                                    // max_stack_size, max_damage, damage, rarity, repair_cost -> VarInt
                                    if read_varint(body, &mut c).is_err() { skip_ok = false; break; }
                                }
                                4 => {} // unbreakable -> 0 bytes
                                5 | 8 => {
                                    // custom_name / item_name -> Network NBT text component
                                    if skip_anonymous_nbt(body, &mut c).is_err() {
                                        skip_ok = false;
                                        break;
                                    }
                                }
                                9 => {
                                    // lore -> VarInt count of Network NBT text components
                                    let Ok(lcnt) = read_varint(body, &mut c) else { skip_ok = false; break; };
                                    if lcnt < 0 { skip_ok = false; break; }
                                    for _ in 0..(lcnt as usize).min(256) {
                                        if skip_anonymous_nbt(body, &mut c).is_err() {
                                            skip_ok = false;
                                            break;
                                        }
                                    }
                                    if !skip_ok { break; }
                                }
                                13 | 46 => {
                                    // enchantments / stored_enchantments -> VarInt count, [VarInt id, VarInt level]
                                    let Ok(ecnt) = read_varint(body, &mut c) else { skip_ok = false; break; };
                                    if ecnt < 0 { skip_ok = false; break; }
                                    for _ in 0..(ecnt as usize).min(64) {
                                        if read_varint(body, &mut c).is_err() || read_varint(body, &mut c).is_err() {
                                            skip_ok = false;
                                            break;
                                        }
                                    }
                                    if !skip_ok { break; }
                                }
                                15 => {
                                    // attribute_modifiers -> VarInt count, [VarInt attr_id, Identifier id, f64 amount, VarInt op, VarInt slot_group]
                                    let Ok(acnt) = read_varint(body, &mut c) else { skip_ok = false; break; };
                                    if acnt < 0 { skip_ok = false; break; }
                                    for _ in 0..(acnt as usize).min(64) {
                                        if read_varint(body, &mut c).is_err()
                                            || read_string(body, &mut c, 256).is_err()
                                            || read_f64_be(body, &mut c).is_err()
                                            || read_varint(body, &mut c).is_err()
                                            || read_varint(body, &mut c).is_err()
                                        {
                                            skip_ok = false;
                                            break;
                                        }
                                    }
                                    if !skip_ok { break; }
                                }
                                21 => {
                                    // enchantment_glint_override -> bool
                                    if c >= body.len() { skip_ok = false; break; }
                                    c += 1;
                                }
                                36 => {
                                    // potion_contents -> opt VarInt potion, opt i32 custom_color, VarInt custom_effects (bail on non-empty), opt string custom_name
                                    if c >= body.len() { skip_ok = false; break; }
                                    let has_potion = body[c] != 0; c += 1;
                                    if has_potion && read_varint(body, &mut c).is_err() { skip_ok = false; break; }
                                    if c >= body.len() { skip_ok = false; break; }
                                    let has_color = body[c] != 0; c += 1;
                                    if has_color && read_i32_be(body, &mut c).is_err() { skip_ok = false; break; }
                                    let Ok(eff_cnt) = read_varint(body, &mut c) else { skip_ok = false; break; };
                                    if eff_cnt != 0 { skip_ok = false; break; }
                                    if c < body.len() {
                                        let has_name = body[c] != 0; c += 1;
                                        if has_name && read_string(body, &mut c, 256).is_err() { skip_ok = false; break; }
                                    }
                                }
                                40 => {
                                    // dyed_color -> i32 RGB
                                    if read_i32_be(body, &mut c).is_err() { skip_ok = false; break; }
                                }
                                59 => {
                                    // minecraft:trim (26.4.1): Holder<TrimMaterial> (VarInt>0) + Holder<TrimPattern> (VarInt>0)
                                    let Ok(mat) = read_varint(body, &mut c) else { skip_ok = false; break; };
                                    let Ok(pat) = read_varint(body, &mut c) else { skip_ok = false; break; };
                                    if mat == 0 || pat == 0 {
                                        skip_ok = false;
                                        break;
                                    }
                                }
                                _ => {
                                    skip_ok = false;
                                    break;
                                }
                            }
                        }
                        if skip_ok {
                            for _ in 0..removed.clamp(0, 32) {
                                if read_varint(body, &mut c).is_err() { skip_ok = false; break; }
                            }
                        }
                        if !skip_ok {
                            break;
                        }
                    }
                }
                Ok(Some(WorldEvent::ContainerSetContent { window_id, state_id, slots }))
            }
            0x14 => {
                // container_set_data (26.4.1): window_id (VarInt), property (i16), value (i16)
                let window_id = read_varint(body, &mut c)?;
                let property = read_i16_be(body, &mut c)?;
                let value = read_i16_be(body, &mut c)?;
                Ok(Some(WorldEvent::ContainerSetData { window_id, property, value }))
            }
            0x15 => {
                // container_set_slot (26.4.1): window_id (VarInt), state_id (VarInt), slot (i16), count (VarInt), [item_id]
                let window_id = read_varint(body, &mut c)?;
                let state_id = read_varint(body, &mut c)?;
                let slot = read_i16_be(body, &mut c)?;
                let item_count = read_varint(body, &mut c).unwrap_or(0);
                let item_id = if item_count > 0 {
                    read_varint(body, &mut c).unwrap_or(0)
                } else {
                    0
                };
                Ok(Some(WorldEvent::ContainerSetSlot { window_id, state_id, slot, item_count, item_id }))
            }
            0x27 => {
                // forget_level_chunk (26.4.1): chunk_z (i32), chunk_x (i32)
                let chunk_z = read_i32_be(body, &mut c)?;
                let chunk_x = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::ChunkUnload { chunk_x, chunk_z }))
            }
            0x28 => {
                // game_event (26.4.1): event (u8), value (f32)
                if c >= body.len() { return Err(ProtoError::UnexpectedEof); }
                let event = body[c];
                c += 1;
                let value = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::GameEvent { event, value }))
            }
            0x2C => {
                // hurt_animation (26.4.1): entity_id (VarInt), yaw (f32)
                let id = read_varint(body, &mut c)?;
                let yaw = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::HurtAnimation { id, yaw }))
            }
            0x36 => {
                // merchant_offers (26.4.1): window_id (VarInt), size (VarInt)
                let window_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::MerchantOffers { window_id, offers: Vec::new() }))
            }
            0x3D => {
                // open_screen (26.4.1): window_id (VarInt), window_type (VarInt), title (NBT text)
                let window_id = read_varint(body, &mut c)?;
                let window_type = read_varint(body, &mut c)?;
                let title = crate::text::read_nbt_text_component(body, &mut c).unwrap_or_default();
                Ok(Some(WorldEvent::ContainerOpen { window_id, window_type, title }))
            }
            0x50 => {
                // remove_mob_effect (26.4.1): entity_id (VarInt), effect_id (VarInt)
                let entity_id = read_varint(body, &mut c)?;
                let effect_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::RemoveMobEffect { entity_id, effect_id }))
            }
            0x55 => {
                // respawn (26.4.1): dimension_type (VarInt), dimension_name (String)
                let _dim_type = read_varint(body, &mut c)?;
                let dimension_name = read_string(body, &mut c, 256).unwrap_or_else(|_| "minecraft:overworld".to_owned());
                Ok(Some(WorldEvent::DimensionRespawn { dimension_name }))
            }
            0x6A => {
                // set_experience (26.4.1): progress (f32), level (VarInt), total_xp (VarInt)
                let progress = read_f32_be(body, &mut c)?;
                let level = read_varint(body, &mut c)?;
                let total_xp = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ExperienceUpdate { progress, level, total_xp }))
            }
            0x6C => {
                // set_held_slot (26.4.1): slot (VarInt)
                let slot = read_varint(body, &mut c)?.clamp(0, 8) as u8;
                Ok(Some(WorldEvent::HeldSlotUpdate { slot }))
            }
            0x74 => {
                // set_time (26.4.1): gameTime (i64), clockUpdates (VarInt count, [clock_id VarInt, total_ticks VarLong, partial_tick f32, rate f32])
                let world_age = read_i64_be(body, &mut c)?;
                let mut time_of_day = world_age % 24_000;
                if let Ok(map_len) = read_varint(body, &mut c) {
                    if map_len > 0 {
                        let _clock_id = read_varint(body, &mut c).unwrap_or(0);
                        if let Ok(ticks) = read_varlong(body, &mut c) {
                            time_of_day = ticks;
                        }
                    }
                }
                Ok(Some(WorldEvent::TimeUpdate { world_age, time_of_day }))
            }
            0x81 => {
                // teleport_entity: entity_id (VarInt), x,y,z (f64), vx,vy,vz (f64), yaw,pitch (f32), relatives (i32), on_ground (bool)
                let id = read_varint(body, &mut c)?;
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                if !x.is_finite() || !y.is_finite() || !z.is_finite()
                    || x.abs() > 30_000_000.0 || y.abs() > 10_000.0 || z.abs() > 30_000_000.0
                {
                    return Ok(None);
                }
                Ok(Some(WorldEvent::EntityMove { id, x, y, z }))
            }
            0x88 => {
                // update_mob_effect (26.4.1): entity_id, effect_id, amplifier, duration, flags
                let entity_id = read_varint(body, &mut c)?;
                let effect_id = read_varint(body, &mut c)?;
                let amplifier = read_varint(body, &mut c)?;
                let duration = read_varint(body, &mut c)?;
                let flags = body.get(c).copied().unwrap_or(0);
                Ok(Some(WorldEvent::UpdateMobEffect { entity_id, effect_id, amplifier, duration, flags }))
            }
            _ => Ok(None),
        }
    }

    /// Decode a common Play packet into our version-agnostic `WorldEvent`.
    pub fn parse_play_event(packet_id: i32, body: &[u8]) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0;
        match packet_id {
            0x01 => {
                // AddEntity: entity_id (VarInt), uuid (16B), type (VarInt), x,y,z (f64)
                let id = read_varint(body, &mut c)?;
                if c + 16 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                c += 16;
                let entity_type = read_varint(body, &mut c)?;
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                Ok(Some(WorldEvent::EntitySpawn { id, entity_type, x, y, z }))
            }
            0x02 => {
                // EntityAnimation: entity_id (VarInt), animation (u8)
                let id = read_varint(body, &mut c)?;
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let animation = body[c];
                Ok(Some(WorldEvent::EntityAnimation { id, animation }))
            }
            0x06 => {
                // BlockDestruction (1.21.4): entity_id (VarInt), packed pos (i64), destroy_stage (u8)
                let entity_id = read_varint(body, &mut c)?;
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let stage = body[c];
                Ok(Some(WorldEvent::BlockDestruction { entity_id, x, y, z, stage }))
            }
            0x07 => {
                // BlockEntityData: packed pos (i64), type (VarInt)
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                let kind = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::BlockEntityData { x, y, z, kind }))
            }
            0x0A => {
                // BossEvent (1.21.4): uuid (16B), action (VarInt)
                let uuid = read_uuid(body, &mut c)?;
                let action_id = read_varint(body, &mut c)?;
                let action = match action_id {
                    0 => {
                        let title = decode_text_component_lossy(body, &mut c);
                        let health = read_f32_be(body, &mut c)?;
                        let color = read_varint(body, &mut c)? as u8;
                        let division = read_varint(body, &mut c)? as u8;
                        BossBarAction::Add { title, health, color, division }
                    }
                    1 => BossBarAction::Remove,
                    2 => {
                        let health = read_f32_be(body, &mut c)?;
                        BossBarAction::UpdateHealth { health }
                    }
                    3 => {
                        let title = decode_text_component_lossy(body, &mut c);
                        BossBarAction::UpdateTitle { title }
                    }
                    4 => {
                        let color = read_varint(body, &mut c)? as u8;
                        let division = read_varint(body, &mut c)? as u8;
                        BossBarAction::UpdateStyle { color, division }
                    }
                    _ => return Ok(None),
                };
                Ok(Some(WorldEvent::BossBar { uuid, action }))
            }
            0x08 => {
                // BlockEvent (Java Play S2C): pos (i64 packed), action_id (u8), action_param (u8), block_type (VarInt)
                let packed = read_i64_be(body, &mut c)?;
                let (x, y, z) = unpack_block_pos(packed);
                if c + 2 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let action_id = body[c];
                let action_param = body[c + 1];
                c += 2;
                let block_type = read_varint(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::BlockEvent { x, y, z, action_id, action_param, block_type }))
            }
            0x5C => {
                // SetEntityData (Java Play S2C): entity_id (VarInt), metadata entries (index u8, type VarInt, value)
                let entity_id = read_varint(body, &mut c)?;
                let mut flags_opt: Option<u8> = None;
                while c < body.len() {
                    let idx = body[c];
                    c += 1;
                    if idx == 0xFF {
                        break;
                    }
                    let Ok(val_type) = read_varint(body, &mut c) else { break };
                    if idx == 0 && val_type == 0 && c < body.len() {
                        flags_opt = Some(body[c]);
                        break;
                    } else {
                        // Stop cleanly if earlier non-byte metadata precedes index 0
                        break;
                    }
                }
                Ok(flags_opt.map(|flags| WorldEvent::EntityMetadataFlags { entity_id, flags }))
            }
            0x5F => {
                // SetEquipment (Java Play S2C): entity_id (VarInt), repeated [slot u8 (bit 0x80 = more), item_count VarInt, ?item_id VarInt]
                let entity_id = read_varint(body, &mut c)?;
                let mut slots = Vec::new();
                for _ in 0..8 {
                    if c >= body.len() {
                        break;
                    }
                    let raw_slot = body[c];
                    c += 1;
                    let slot = raw_slot & 0x7F;
                    let has_more = (raw_slot & 0x80) != 0;
                    let item_count = read_varint(body, &mut c).unwrap_or(0);
                    let item_id = if item_count > 0 {
                        let id = read_varint(body, &mut c).unwrap_or(0);
                        let added = read_varint(body, &mut c).unwrap_or(0);
                        let removed = read_varint(body, &mut c).unwrap_or(0);
                        slots.push((slot, id));
                        if added != 0 || removed != 0 {
                            break;
                        }
                        id
                    } else {
                        slots.push((slot, 0));
                        0
                    };
                    let _ = item_id;
                    if !has_more {
                        break;
                    }
                }
                Ok(Some(WorldEvent::EntityEquipment { entity_id, slots }))
            }
            0x73 => {
                // TabList (Java Play S2C): header (Network NBT), footer (Network NBT)
                let header = decode_text_component_lossy(body, &mut c);
                let footer = decode_text_component_lossy(body, &mut c);
                Ok(Some(WorldEvent::TabListHeaderFooter { header, footer }))
            }
            0x3B => {
                // Java PlayerChat (signed player chat): extract readable UTF-8 text segment safely
                if body.len() > 24 {
                    // Skip sender UUID (16B) + index (VarInt) + optional signature
                    let mut c = 16usize;
                    let _ = read_varint(body, &mut c);
                    if c < body.len() {
                        let has_sig = body[c] != 0;
                        c += 1;
                        if has_sig && c + 256 <= body.len() {
                            c += 256;
                        }
                    }
                    if let Ok(msg) = read_string(body, &mut c, 512) {
                        if !msg.is_empty() {
                            return Ok(Some(WorldEvent::Chat { message: crate::text::strip_legacy_codes(&msg) }));
                        }
                    }
                }
                Ok(None)
            }
            0x6F => {
                // SoundEntity: sound_id (VarInt), category (VarInt), entity_id (VarInt), volume (f32), pitch (f32)
                let mut c = 0usize;
                let sound_id = read_varint(body, &mut c)?;
                let _cat = read_varint(body, &mut c).unwrap_or(0);
                let _eid = read_varint(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::SoundEffect {
                    sound_id,
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                    volume: 1.0,
                    pitch: 1.0,
                }))
            }
            0x7D => {
                // ServerLinks: count (VarInt), repeated (is_builtin bool, label/builtin_id, url string)
                let mut c = 0usize;
                let count = read_varint(body, &mut c)?.clamp(0, 16) as usize;
                let mut links = Vec::with_capacity(count);
                for _ in 0..count {
                    if c >= body.len() { break; }
                    let is_builtin = body[c] != 0;
                    c += 1;
                    let label = if is_builtin {
                        match read_varint(body, &mut c).unwrap_or(0) {
                            0 => "Bug Report".to_owned(),
                            1 => "Community Guidelines".to_owned(),
                            2 => "Support".to_owned(),
                            3 => "Status".to_owned(),
                            4 => "Feedback".to_owned(),
                            5 => "Community".to_owned(),
                            6 => "Website".to_owned(),
                            _ => "Server Link".to_owned(),
                        }
                    } else {
                        crate::text::decode_text_component_lossy(body, &mut c)
                    };
                    let url = read_string(body, &mut c, 512).unwrap_or_default();
                    if !url.is_empty() {
                        links.push((label, url));
                    }
                }
                Ok(Some(WorldEvent::ServerLinks { links }))
            }
            0x7B => {
                // UpdateAdvancements (Java Play S2C): reset (bool), mapping_count (VarInt), [id, ...]
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let _reset = body[c] != 0;
                c += 1;
                let count = read_varint(body, &mut c).unwrap_or(0);
                if count > 0 {
                    if let Ok(id) = read_string(body, &mut c, 256) {
                        let nice = id
                            .rsplit('/')
                            .next()
                            .unwrap_or(&id)
                            .replace('_', " ")
                            .to_ascii_uppercase();
                        return Ok(Some(WorldEvent::AdvancementUnlocked { id, title: nice }));
                    }
                }
                Ok(None)
            }
            0x0C => {
                // ChunkBatchFinished: batch_size (VarInt)
                let batch_size = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ChunkBatchFinished { batch_size }))
            }
            0x10 => {
                // CommandSuggestions (Java Play S2C): id, start, length, count, [match, has_tooltip, ?tooltip]
                let id = read_varint(body, &mut c)?;
                let start = read_varint(body, &mut c)?;
                let length = read_varint(body, &mut c)?;
                let count = read_varint(body, &mut c)?.clamp(0, 64) as usize;
                let mut matches = Vec::with_capacity(count);
                for _ in 0..count {
                    let Ok(entry) = read_string(body, &mut c, 32767) else { break };
                    matches.push(entry);
                    if c < body.len() {
                        let has_tooltip = body[c] != 0;
                        c += 1;
                        if has_tooltip {
                            let _ = decode_text_component_lossy(body, &mut c);
                        }
                    }
                }
                Ok(Some(WorldEvent::CommandSuggestions { id, start, length, matches }))
            }
            0x12 => {
                // ContainerClose (Java): window_id (VarInt)
                let window_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ContainerClose { window_id }))
            }
            0x13 => {
                // ContainerSetContent (Java Play S2C): window_id, state_id, slot_count, [item_count, ?item_id, ?comps]
                let window_id = read_varint(body, &mut c)?;
                let state_id = read_varint(body, &mut c)?;
                let slot_count = read_varint(body, &mut c)?.clamp(0, 128) as usize;
                let mut slots = Vec::with_capacity(slot_count);
                for _ in 0..slot_count {
                    let Ok(item_count) = read_varint(body, &mut c) else { break };
                    if item_count <= 0 {
                        slots.push((0, 0));
                    } else {
                        let item_id = read_varint(body, &mut c).unwrap_or(0);
                        // Skip data-component prefix counts if present (0/0 for plain items).
                        let added = read_varint(body, &mut c).unwrap_or(0);
                        let removed = read_varint(body, &mut c).unwrap_or(0);
                        slots.push((item_count, item_id));
                        if added != 0 || removed != 0 {
                            // Structured NBT components vary by type; stop safely after capturing prefix slots.
                            break;
                        }
                    }
                }
                Ok(Some(WorldEvent::ContainerSetContent { window_id, state_id, slots }))
            }
            0x48 => {
                // RemoveResourcePack (Java Play S2C): has_uuid (bool), [uuid (16B)]
                let has_uuid = c < body.len() && body[c] != 0;
                if c < body.len() {
                    c += 1;
                }
                let uuid = if has_uuid && c + 16 <= body.len() {
                    let mut u = [0u8; 16];
                    u.copy_from_slice(&body[c..c + 16]);
                    Some(u)
                } else {
                    None
                };
                Ok(Some(WorldEvent::ResourcePackPop { uuid }))
            }
            0x4A => {
                // AddResourcePack (Java Play S2C): uuid (16B), url, hash, forced, has_prompt, [prompt]
                if c + 16 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let mut uuid = [0u8; 16];
                uuid.copy_from_slice(&body[c..c + 16]);
                c += 16;
                let url = read_string(body, &mut c, 32767).unwrap_or_default();
                let hash = read_string(body, &mut c, 64).unwrap_or_default();
                let forced = c < body.len() && body[c] != 0;
                if c < body.len() {
                    c += 1;
                }
                let has_prompt = c < body.len() && body[c] != 0;
                if c < body.len() {
                    c += 1;
                }
                let prompt = if has_prompt {
                    Some(decode_text_component_lossy(body, &mut c))
                } else {
                    None
                };
                Ok(Some(WorldEvent::ResourcePackPush { uuid, url, hash, forced, prompt }))
            }
            0x15 => {
                // ContainerSetSlot (Java): window_id (VarInt), state_id (VarInt), slot (i16), item_count (VarInt), [item_id (VarInt)]
                let window_id = read_varint(body, &mut c)?;
                let state_id = read_varint(body, &mut c)?;
                let slot = read_i16_be(body, &mut c)?;
                let item_count = read_varint(body, &mut c).unwrap_or(0);
                let item_id = if item_count > 0 {
                    read_varint(body, &mut c).unwrap_or(0)
                } else {
                    0
                };
                Ok(Some(WorldEvent::ContainerSetSlot {
                    window_id,
                    state_id,
                    slot,
                    item_count,
                    item_id,
                }))
            }
            0x34 => {
                // OpenScreen (Java): window_id (VarInt), window_type (VarInt), title (Network NBT)
                let window_id = read_varint(body, &mut c)?;
                let window_type = read_varint(body, &mut c)?;
                let title = decode_text_component_lossy(body, &mut c);
                Ok(Some(WorldEvent::ContainerOpen {
                    window_id,
                    window_type,
                    title,
                }))
            }
            0x1D => {
                let reason = decode_text_component_lossy(body, &mut c);
                Ok(Some(WorldEvent::Disconnect { reason }))
            }
            0x1E => {
                // EntityEvent (1.21.4): entity_id (i32), status (u8)
                let id = read_i32_be(body, &mut c)?;
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let status = body[c];
                Ok(Some(WorldEvent::EntityEvent { id, status }))
            }
            0x29 => {
                // LevelEvent (1.21.4): event (i32), packed pos (i64), data (i32)
                let event = read_i32_be(body, &mut c)?;
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                let data = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::LevelEvent { event, x, y, z, data }))
            }
            0x20 | 0x74 => {
                // TeleportEntity / EntityPositionSync: entity_id (VarInt), x, y, z (f64)
                let id = read_varint(body, &mut c)?;
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                Ok(Some(WorldEvent::EntityMove { id, x, y, z }))
            }
            0x21 => {
                // ForgetLevelChunk (1.21.4): packed ChunkPos long -> chunk_z (i32) then chunk_x (i32)
                let chunk_z = read_i32_be(body, &mut c)?;
                let chunk_x = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::ChunkUnload { chunk_x, chunk_z }))
            }
            0x24 => {
                // HurtAnimation (1.21.4): entity_id (VarInt), yaw (f32)
                let id = read_varint(body, &mut c)?;
                let yaw = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::HurtAnimation { id, yaw }))
            }
            0x2C => {
                // Login (Play, 1.21.4): entity_id (i32) at byte 0
                let entity_id = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::Login { entity_id }))
            }
            0x27 => Ok(Some(WorldEvent::KeepAlive {
                id: read_i64_be(body, &mut c)?,
            })),
            0x2E | 0x2F => {
                // MoveEntityPos (0x2E) / MoveEntityPosRot (0x2F):
                // entity_id (VarInt), dx/dy/dz (i16 fixed-point / 4096.0)
                let id = read_varint(body, &mut c)?;
                let dx = read_i16_be(body, &mut c)? as f64 / 4096.0;
                let dy = read_i16_be(body, &mut c)? as f64 / 4096.0;
                let dz = read_i16_be(body, &mut c)? as f64 / 4096.0;
                Ok(Some(WorldEvent::EntityMoveDelta { id, dx, dy, dz }))
            }
            0x41 => {
                let teleport_id = read_varint(body, &mut c)?;
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                let _vx = read_f64_be(body, &mut c)?;
                let _vy = read_f64_be(body, &mut c)?;
                let _vz = read_f64_be(body, &mut c)?;
                let yaw = read_f32_be(body, &mut c)?;
                let pitch = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::Teleport {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    teleport_id,
                }))
            }
            0x42 => {
                // RemoveEntities: count (VarInt) + ids (VarInt[])
                let count = read_varint(body, &mut c)?.max(0) as usize;
                let mut ids = Vec::with_capacity(count.min(4096));
                for _ in 0..count {
                    ids.push(read_varint(body, &mut c)?);
                }
                Ok(Some(WorldEvent::EntityRemove { ids }))
            }
            0x4D => {
                // SectionBlocksUpdate: packed section_pos (i64) + count (VarInt) + VarLong[]
                let packed_sp = read_i64_be(body, &mut c)?;
                let (sx, sy, sz) = unpack_section_pos(packed_sp);
                let count = read_varint(body, &mut c)?.max(0) as usize;
                let mut changes = Vec::with_capacity(count.min(4096));
                for _ in 0..count {
                    let entry = read_varlong(body, &mut c)? as u64;
                    let state_id = (entry >> 12) as u32;
                    let lx = ((entry >> 8) & 0xF) as i32;
                    let lz = ((entry >> 4) & 0xF) as i32;
                    let ly = (entry & 0xF) as i32;
                    changes.push((sx * 16 + lx, sy * 16 + ly, sz * 16 + lz, state_id));
                }
                Ok(Some(WorldEvent::MultiBlockChanged(changes)))
            }
            0x22 => {
                // GameEvent (1.21.4): event (u8), value (f32) — rain/thunder/gamemode
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let event = body[c];
                c += 1;
                let value = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::GameEvent { event, value }))
            }
            0x5E => {
                // SetEntityVelocity (1.21.4): entity_id (VarInt), vx/vy/vz (i16 / 8000.0)
                let id = read_varint(body, &mut c)?;
                let vx = read_i16_be(body, &mut c)? as f32 / 8000.0;
                let vy = read_i16_be(body, &mut c)? as f32 / 8000.0;
                let vz = read_i16_be(body, &mut c)? as f32 / 8000.0;
                Ok(Some(WorldEvent::EntityVelocity { id, vx, vy, vz }))
            }
            0x6A => {
                // SetTime (1.21.4): world_age (i64), time_of_day (i64)
                let world_age = read_i64_be(body, &mut c)?;
                let time_of_day = read_i64_be(body, &mut c)?;
                Ok(Some(WorldEvent::TimeUpdate { world_age, time_of_day }))
            }
            0x3F => {
                // PlayerInfoRemove (1.21.4): count (VarInt) + uuid[]
                let count = read_varint(body, &mut c)?.max(0) as usize;
                let mut uuids = Vec::with_capacity(count.min(256));
                for _ in 0..count.min(256) {
                    uuids.push(read_uuid(body, &mut c)?);
                }
                Ok(Some(WorldEvent::PlayerInfoRemove { uuids }))
            }
            0x40 => {
                // PlayerInfoUpdate (1.21.4): actions bitmask (u8) + count (VarInt) + entries
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let actions = body[c];
                c += 1;
                let count = read_varint(body, &mut c)?.max(0) as usize;
                let mut entries = Vec::with_capacity(count.min(256));
                for _ in 0..count.min(256) {
                    let uuid = read_uuid(body, &mut c)?;
                    let mut delta = PlayerListDelta {
                        uuid,
                        name: None,
                        gamemode: None,
                        ping_ms: None,
                        listed: None,
                        skin_url: None,
                    };
                    if (actions & 0x01) != 0 {
                        // AddPlayer: name + properties[]
                        let name = read_string(body, &mut c, 64)?;
                        delta.name = Some(name);
                        let prop_count = read_varint(body, &mut c)?.max(0) as usize;
                        for _ in 0..prop_count.min(32) {
                            let pname = read_string(body, &mut c, 32767)?;
                            let pval = read_string(body, &mut c, 32767)?;
                            if pname == "textures" {
                                if let Some(url) = crate::mojang_auth::extract_skin_url_from_textures_b64(&pval) {
                                    delta.skin_url = Some(url);
                                }
                            }
                            if c >= body.len() {
                                return Err(ProtoError::UnexpectedEof);
                            }
                            let is_signed = body[c] != 0;
                            c += 1;
                            if is_signed {
                                let _sig = read_string(body, &mut c, 32767)?;
                            }
                        }
                    }
                    if (actions & 0x02) != 0 {
                        // InitializeChat: has_sig (bool) -> skip if present
                        if c < body.len() {
                            let has_sig = body[c] != 0;
                            c += 1;
                            if has_sig {
                                // Complex chat session payload: bail cleanly on remaining actions for this packet
                                entries.push(delta);
                                break;
                            }
                        }
                    }
                    if (actions & 0x04) != 0 {
                        delta.gamemode = Some(read_varint(body, &mut c)?);
                    }
                    if (actions & 0x08) != 0 {
                        if c >= body.len() {
                            return Err(ProtoError::UnexpectedEof);
                        }
                        delta.listed = Some(body[c] != 0);
                        c += 1;
                    }
                    if (actions & 0x10) != 0 {
                        delta.ping_ms = Some(read_varint(body, &mut c)?);
                    }
                    if (actions & 0x20) != 0 {
                        if c < body.len() {
                            let has_display = body[c] != 0;
                            c += 1;
                            if has_display {
                                let _ = decode_text_component_lossy(body, &mut c);
                            }
                        }
                    }
                    entries.push(delta);
                }
                Ok(Some(WorldEvent::PlayerInfoUpdate { entries }))
            }
            0x49 => {
                // ResetScore (1.21.4+): owner (String), has_objective (bool), [objective (String)]
                let owner = read_string(body, &mut c, 32767)?;
                let objective = if c < body.len() && body[c] != 0 {
                    c += 1;
                    Some(read_string(body, &mut c, 256)?)
                } else {
                    None
                };
                Ok(Some(WorldEvent::ScoreboardReset { owner, objective }))
            }
            0x5D => {
                // SetDisplayObjective: position (VarInt: 0=List, 1=Sidebar, 2=BelowName), name (String)
                let position = read_varint(body, &mut c)?;
                let name = read_string(body, &mut c, 256)?;
                Ok(Some(WorldEvent::ScoreboardDisplay { position, name }))
            }
            0x63 => {
                // SetObjective: name (String), mode (u8: 0=Create, 1=Remove, 2=Update), [display_name]
                let name = read_string(body, &mut c, 256)?;
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let mode = body[c];
                c += 1;
                let display_name = if mode != 1 {
                    decode_text_component_lossy(body, &mut c)
                } else {
                    String::new()
                };
                Ok(Some(WorldEvent::ScoreboardObjective { name, mode, display_name }))
            }
            0x66 => {
                // SetScore: owner (String), objective (String), score (VarInt), has_display (bool), [display]
                let owner = read_string(body, &mut c, 32767)?;
                let objective = read_string(body, &mut c, 256)?;
                let score = read_varint(body, &mut c)?;
                let display_name = if c < body.len() && body[c] != 0 {
                    c += 1;
                    Some(decode_text_component_lossy(body, &mut c))
                } else {
                    None
                };
                Ok(Some(WorldEvent::ScoreboardScore { owner, objective, score, display_name }))
            }
            0x25 => {
                // InitializeBorder (Java Play S2C): x,z,old_d,new_d (f64), speed(VarLong), portal_bound(VarInt), warn_blocks(VarInt), warn_time(VarInt)
                if c + 32 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let x = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                let old_diameter = read_f64_be(body, &mut c)?;
                let new_diameter = read_f64_be(body, &mut c)?;
                let speed_ms = read_varlong(body, &mut c).unwrap_or(0);
                let _portal = read_varint(body, &mut c).unwrap_or(29_999_984);
                let warning_blocks = read_varint(body, &mut c).unwrap_or(5);
                Ok(Some(WorldEvent::WorldBorderInit { x, z, old_diameter, new_diameter, speed_ms, warning_blocks }))
            }
            0x2B => {
                // UpdateLight (Java Play S2C): chunk_x, chunk_z (VarInt), sky_mask (BitSet), block_mask (BitSet)
                let chunk_x = read_varint(body, &mut c)?;
                let chunk_z = read_varint(body, &mut c)?;
                let sky_len = read_varint(body, &mut c).unwrap_or(0).clamp(0, 4) as usize;
                let mut sky_mask = 0u64;
                for i in 0..sky_len {
                    let v = read_i64_be(body, &mut c).unwrap_or(0) as u64;
                    if i == 0 { sky_mask = v; }
                }
                let block_len = read_varint(body, &mut c).unwrap_or(0).clamp(0, 4) as usize;
                let mut block_mask = 0u64;
                for i in 0..block_len {
                    let v = read_i64_be(body, &mut c).unwrap_or(0) as u64;
                    if i == 0 { block_mask = v; }
                }
                Ok(Some(WorldEvent::ChunkLightUpdate { chunk_x, chunk_z, sky_mask, block_mask }))
            }
            0x33 => {
                // OpenBook (Java Play S2C): hand (VarInt)
                let hand = read_varint(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::OpenBook { hand }))
            }
            0x35 => {
                // OpenSignEditor (Java Play S2C): pos (i64 packed), is_front (bool)
                let packed = read_i64_be(body, &mut c)?;
                let (x, y, z) = unpack_block_pos(packed);
                let is_front = c < body.len() && body[c] != 0;
                Ok(Some(WorldEvent::OpenSignEditor { x, y, z, is_front }))
            }
            0x51 => {
                // SetBorderSize (Java Play S2C): diameter (f64)
                let diameter = read_f64_be(body, &mut c)?;
                Ok(Some(WorldEvent::WorldBorderSize { diameter }))
            }
            0x64 => {
                // SetPassengers (Java Play S2C): vehicle_id (VarInt), count (VarInt), passenger_ids[]
                let vehicle_id = read_varint(body, &mut c)?;
                let count = read_varint(body, &mut c)?.clamp(0, 16) as usize;
                let mut passenger_ids = Vec::with_capacity(count);
                for _ in 0..count {
                    if let Ok(pid) = read_varint(body, &mut c) {
                        passenger_ids.push(pid);
                    }
                }
                Ok(Some(WorldEvent::SetPassengers { vehicle_id, passenger_ids }))
            }
            0x65 => {
                // SetPlayerTeam (Java Play S2C): name(String), mode(u8), [meta], [entities]
                let name = read_string(body, &mut c, 64)?;
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let mode = body[c];
                c += 1;
                let mut prefix = String::new();
                let mut suffix = String::new();
                let mut color = 15i32;
                let mut entities = Vec::new();
                if mode == 0 || mode == 2 {
                    let _display = decode_text_component_lossy(body, &mut c);
                    if c < body.len() { c += 1; } // friendly flags
                    let _nametag_vis = read_string(body, &mut c, 40).unwrap_or_default();
                    let _collision = read_string(body, &mut c, 40).unwrap_or_default();
                    color = read_varint(body, &mut c).unwrap_or(15);
                    prefix = decode_text_component_lossy(body, &mut c);
                    suffix = decode_text_component_lossy(body, &mut c);
                }
                if mode == 0 || mode == 3 || mode == 4 {
                    let count = read_varint(body, &mut c).unwrap_or(0).clamp(0, 128) as usize;
                    for _ in 0..count {
                        if let Ok(ent) = read_string(body, &mut c, 64) {
                            entities.push(ent);
                        }
                    }
                }
                Ok(Some(WorldEvent::TeamUpdate { name, mode, prefix, suffix, color, entities }))
            }
            0x2A => {
                // LevelParticles (Java Play S2C): long_distance(bool), always_visible(bool), x,y,z(f64), ox,oy,oz(f32), speed(f32), count(i32), particle_id(VarInt)
                if c + 2 + 24 + 16 + 4 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                c += 2; // long_distance + always_visible
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                let ox = read_f32_be(body, &mut c)?;
                let oy = read_f32_be(body, &mut c)?;
                let oz = read_f32_be(body, &mut c)?;
                let speed = read_f32_be(body, &mut c)?;
                let count = read_i32_be(body, &mut c)?;
                let particle_id = read_varint(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::LevelParticles { particle_id, x, y, z, ox, oy, oz, speed, count }))
            }
            0x39 => {
                // PlayerAbilities (Java Play S2C): flags(u8), fly_speed(f32), fov_modifier(f32)
                if c + 9 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let flags = body[c];
                c += 1;
                let fly_speed = read_f32_be(body, &mut c)?;
                let fov_modifier = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::PlayerAbilities { flags, fly_speed, fov_modifier }))
            }
            0x43 => {
                // RemoveMobEffect (Java Play S2C): entity_id(VarInt), effect_id(VarInt)
                let entity_id = read_varint(body, &mut c)?;
                let effect_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::RemoveMobEffect { entity_id, effect_id }))
            }
            0x4E => {
                // SectionBlocksUpdate (Java Play S2C): packed section pos (i64), count (VarInt), VarLong[]
                let packed = read_i64_be(body, &mut c)?;
                let sec_x = (packed >> 42) as i32;
                let sec_z = ((packed << 22) >> 42) as i32;
                let sec_y = ((packed << 44) >> 44) as i32;
                let count = read_varint(body, &mut c)?.clamp(0, 4096) as usize;
                let mut changes = Vec::with_capacity(count);
                for _ in 0..count {
                    let Ok(entry) = read_varlong(body, &mut c) else { break };
                    let state_id = (entry >> 12) as u32;
                    let local = (entry & 0xFFF) as i32;
                    let lx = (local >> 8) & 0xF;
                    let lz = (local >> 4) & 0xF;
                    let ly = local & 0xF;
                    changes.push((sec_x * 16 + lx, sec_y * 16 + ly, sec_z * 16 + lz, state_id));
                }
                Ok(Some(WorldEvent::MultiBlockChanged(changes)))
            }
            0x6E => {
                // SoundEffect (Java Play S2C): sound_id (VarInt+1 or 0=inline), category (VarInt), x,y,z (i32 * 8), volume (f32), pitch (f32)
                let id_plus_one = read_varint(body, &mut c)?;
                let sound_id = if id_plus_one == 0 {
                    let _ = read_string(body, &mut c, 256);
                    if c < body.len() && body[c] != 0 {
                        c += 1;
                        let _ = read_f32_be(body, &mut c);
                    } else if c < body.len() {
                        c += 1;
                    }
                    0
                } else {
                    id_plus_one - 1
                };
                let _category = read_varint(body, &mut c).unwrap_or(0);
                let x = read_i32_be(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let y = read_i32_be(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let z = read_i32_be(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let volume = read_f32_be(body, &mut c).unwrap_or(1.0);
                let pitch = read_f32_be(body, &mut c).unwrap_or(1.0);
                Ok(Some(WorldEvent::SoundEffect { sound_id, x, y, z, volume, pitch }))
            }
            0x7A => {
                // Transfer (Java 1.20.5-26.4.1 Play S2C): host(String), port(VarInt)
                let host = read_string(body, &mut c, 256)?;
                let port = read_varint(body, &mut c)?.clamp(1, 65535) as u16;
                Ok(Some(WorldEvent::TransferServer { host, port }))
            }
            0x7C => {
                // UpdateMobEffect (Java Play S2C): entity_id, effect_id, amplifier, duration, flags(u8)
                let entity_id = read_varint(body, &mut c)?;
                let effect_id = read_varint(body, &mut c)?;
                let amplifier = read_varint(body, &mut c)?;
                let duration = read_varint(body, &mut c)?;
                let flags = if c < body.len() { body[c] } else { 0 };
                Ok(Some(WorldEvent::UpdateMobEffect { entity_id, effect_id, amplifier, duration, flags }))
            }
            0x4B => {
                // Respawn (1.21.4): dimension_type (VarInt), dimension_name (String)
                let _dim_type = read_varint(body, &mut c)?;
                let dimension_name = read_string(body, &mut c, 256)?;
                Ok(Some(WorldEvent::DimensionRespawn { dimension_name }))
            }
            0x50 => {
                // SetActionBarText (1.21.4)
                let text = decode_text_component_lossy(body, &mut c);
                Ok(Some(WorldEvent::ActionBarText { text }))
            }
            0x60 => {
                // SetExperience (1.21.4): progress (f32), level (VarInt), total_xp (VarInt)
                let progress = read_f32_be(body, &mut c)?;
                let level = read_varint(body, &mut c)?;
                let total_xp = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ExperienceUpdate { progress, level, total_xp }))
            }
            0x61 => {
                // SetHealth (1.21.4): health (f32), food (VarInt), food_saturation (f32)
                let health = read_f32_be(body, &mut c)?;
                let food = read_varint(body, &mut c)?;
                let saturation = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::HealthUpdate { health, food, saturation }))
            }
            0x62 => {
                // SetHeldSlot (1.21.4): slot (VarInt 0..=8)
                let slot = read_varint(body, &mut c)?.clamp(0, 8) as u8;
                Ok(Some(WorldEvent::HeldSlotUpdate { slot }))
            }
            0x69 => {
                // SetSubtitleText (1.21.4)
                let text = decode_text_component_lossy(body, &mut c);
                Ok(Some(WorldEvent::SubtitleText { text }))
            }
            0x6B => {
                // SetTitleText (1.21.4)
                let text = decode_text_component_lossy(body, &mut c);
                Ok(Some(WorldEvent::TitleText { text }))
            }
            0x6C => {
                // SetTitlesAnimation (1.21.4): fade_in, stay, fade_out (i32 ticks)
                let fade_in = read_i32_be(body, &mut c)?;
                let stay = read_i32_be(body, &mut c)?;
                let fade_out = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::TitlesAnimation { fade_in, stay, fade_out }))
            }
            0x72 => {
                // SystemChat (1.21.4): Network NBT text component + overlay (bool)
                let message = decode_text_component_lossy(body, &mut c);
                let overlay = c < body.len() && body[c] != 0;
                if overlay {
                    Ok(Some(WorldEvent::ActionBarText { text: message }))
                } else {
                    Ok(Some(WorldEvent::Chat { message }))
                }
            }
            _ => Ok(None),
        }
    }

    /// Send `ChunkBatchReceived` (`0x09` in Play) so the vanilla server keeps streaming chunks.
    pub async fn send_chunk_batch_received(&mut self, chunks_per_tick: f32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(5);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x0B } else { 0x09 });
        pkt.extend_from_slice(&chunks_per_tick.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send a plain chat message (`0x07` in Play).
    pub async fn send_chat_message(&mut self, msg: &str) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(msg.len() + 32);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x09 } else { 0x07 });
        write_string(&mut pkt, msg);
        // timestamp + salt + has_signature=false + message_count=0 + ack_bitset(3 bytes)
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0);
        write_varint(&mut pkt, 0);
        pkt.extend_from_slice(&[0u8; 3]);
        self.send_raw(&pkt).await
    }

    /// Send a slash command without leading `/` (`0x05` in Play).
    pub async fn send_chat_command(&mut self, cmd: &str) -> Result<(), ProtoError> {
        let clean = cmd.strip_prefix('/').unwrap_or(cmd);
        let mut pkt = Vec::with_capacity(clean.len() + 8);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x07 } else { 0x05 });
        write_string(&mut pkt, clean);
        self.send_raw(&pkt).await
    }

    /// Send `ConfirmTeleportation` (`0x00` in Play).
    /// On Java `26.4.1` (protocol >= 779), includes `(teleport_id, x, y, z, yaw, pitch)`.
    pub async fn send_confirm_teleport_pos(
        &mut self,
        teleport_id: i32,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(40);
        write_varint(&mut pkt, 0x00);
        write_varint(&mut pkt, teleport_id);
        if self.protocol_version >= 779 {
            pkt.extend_from_slice(&x.to_be_bytes());
            pkt.extend_from_slice(&y.to_be_bytes());
            pkt.extend_from_slice(&z.to_be_bytes());
            pkt.extend_from_slice(&yaw.to_be_bytes());
            pkt.extend_from_slice(&pitch.to_be_bytes());
        }
        self.send_raw(&pkt).await
    }

    /// Send `ConfirmTeleportation` (`0x00` in Play) with zeroed position fallback.
    pub async fn send_confirm_teleport(&mut self, teleport_id: i32) -> Result<(), ProtoError> {
        self.send_confirm_teleport_pos(teleport_id, 0.0, 0.0, 0.0, 0.0, 0.0).await
    }

    /// Send Play `KeepAlive` acknowledgment (`0x1A`).
    pub async fn send_keep_alive(&mut self, id: i64) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(9);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x1C } else { 0x1A });
        pkt.extend_from_slice(&id.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send `SetPlayerPositionAndRotation` (`0x1D` in Play).
    pub async fn send_player_move_look(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(34);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x1F } else { 0x1D });
        pkt.extend_from_slice(&x.to_be_bytes());
        pkt.extend_from_slice(&y.to_be_bytes());
        pkt.extend_from_slice(&z.to_be_bytes());
        pkt.extend_from_slice(&yaw.to_be_bytes());
        pkt.extend_from_slice(&pitch.to_be_bytes());
        // Flags bit 0 = on_ground
        pkt.push(if on_ground { 0x01 } else { 0x00 });
        self.send_raw(&pkt).await
    }

    /// Send `PlayerAction` (digging start=0, finish=2) (`0x25` in Play).
    pub async fn send_player_dig(
        &mut self,
        status: i32,
        x: i32,
        y: i32,
        z: i32,
        face: u8,
        sequence: i32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(18);
        let wire_status = if self.protocol_version >= 779 {
            // 26.4.1 Action enum: 0=START, 1=CHANGE_DIR, 2=ABORT, 3=STOP
            match status {
                1 => 2,
                2 => 3,
                other => other,
            }
        } else {
            status
        };
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x29 } else { 0x25 });
        write_varint(&mut pkt, wire_status);
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(face);
        write_varint(&mut pkt, sequence);
        self.send_raw(&pkt).await
    }

    /// Send `ClientCommand` (`0x0A` in Play): `0` = Perform Respawn, `1` = Request Stats.
    pub async fn send_client_command(&mut self, action_id: i32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x0C } else { 0x0A });
        write_varint(&mut pkt, action_id);
        self.send_raw(&pkt).await
    }

    /// Send `Interact` (`0x16` in Play): attack (`attack=true`, type=1) or interact (type=0).
    pub async fn send_interact_entity(
        &mut self,
        entity_id: i32,
        attack: bool,
        sneaking: bool,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        if self.protocol_version >= 779 && attack {
            // Java 26.4.1 (protocol 779): dedicated `minecraft:attack` (0x01, VarInt entity_id)
            write_varint(&mut pkt, 0x01);
            write_varint(&mut pkt, entity_id);
        } else {
            write_varint(&mut pkt, if self.protocol_version >= 779 { 0x1A } else { 0x16 });
            write_varint(&mut pkt, entity_id);
            write_varint(&mut pkt, if attack { 1 } else { 0 });
            if !attack {
                write_varint(&mut pkt, 0); // main hand
            }
            pkt.push(u8::from(sneaking));
        }
        self.send_raw(&pkt).await
    }

    /// Send `PlayerCommand` (`0x26` on 1.21.4, `0x2A` on 26.4.1+): 0=StartSneak, 1=StopSneak, 3=StartSprint, 4=StopSprint.
    pub async fn send_player_command(
        &mut self,
        entity_id: i32,
        action_id: i32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x2A } else { 0x26 });
        write_varint(&mut pkt, entity_id);
        write_varint(&mut pkt, action_id);
        write_varint(&mut pkt, 0); // jump boost
        self.send_raw(&pkt).await
    }

    /// Send `SetCarriedItem` (`0x2F` in Play): sync active hotbar slot `0..=8`.
    pub async fn send_set_carried_item(&mut self, slot: u16) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x36 } else { 0x2F });
        pkt.extend_from_slice(&(slot.min(8) as i16).to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send `Swing` (`0x36` in Play): arm swing animation (0=main hand, 1=off hand).
    pub async fn send_player_loaded(&mut self) -> Result<(), ProtoError> {
        if self.protocol_version >= 779 {
            self.send_raw(&[0x2C]).await?;
        }
        Ok(())
    }

    /// Send Java `PlayerAction` status=5 (`ReleaseUseItem`) for bow release, eating stop, shield lower.
    pub async fn send_release_use_item(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(14);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x29 } else { 0x28 });
        write_varint(&mut pkt, if self.protocol_version >= 779 { 6 } else { 5 });
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0);
        write_varint(&mut pkt, 0);
        self.send_raw(&pkt).await
    }

    pub async fn send_swing(&mut self, main_hand: bool) -> Result<(), ProtoError> {
        if self.protocol_version >= 779 {
            return Ok(()); // 26.4.1 folds arm swing into attack/use_item; 0x36 is set_carried_item!
        }
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, 0x36);
        write_varint(&mut pkt, if main_hand { 0 } else { 1 });
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAction` status=6 (`SwapItemWithOffhand`, `F` key) (`0x25` in Play).
    pub async fn send_swap_offhand(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(14);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x29 } else { 0x25 });
        write_varint(&mut pkt, if self.protocol_version >= 779 { 8 } else { 6 }); // SwapItemWithOffhand
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0); // face
        write_varint(&mut pkt, 0); // sequence
        self.send_raw(&pkt).await
    }

    /// Send Java `ContainerClick` (`0x0F` in Play) for server chests & custom plugin GUIs.
    pub async fn send_container_click(
        &mut self,
        window_id: i32,
        state_id: i32,
        slot: i16,
        button: i8,
        mode: i32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(20);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x12 } else { 0x0F });
        write_varint(&mut pkt, window_id);
        write_varint(&mut pkt, state_id);
        pkt.extend_from_slice(&slot.to_be_bytes());
        pkt.push(button as u8);
        write_varint(&mut pkt, mode);
        write_varint(&mut pkt, 0); // changed_slots = 0
        write_varint(&mut pkt, 0); // carried_item count = 0 (empty)
        self.send_raw(&pkt).await
    }

    /// Send Java `ContainerClose` (`0x10` in Play).
    pub async fn send_container_close(&mut self, window_id: i32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(6);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x13 } else { 0x10 });
        write_varint(&mut pkt, window_id);
        self.send_raw(&pkt).await
    }

    /// Send Java `CommandSuggestionRequest` (`0x0B` in Play) for Tab completion.
    pub async fn send_command_suggestion_request(&mut self, id: i32, text: &str) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12 + text.len());
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x0F } else { 0x0B });
        write_varint(&mut pkt, id);
        write_string(&mut pkt, text);
        self.send_raw(&pkt).await
    }

    /// Send Java `ResourcePackResponse` (`0x2D` in Play): 0=Loaded, 1=Declined, 2=Failed, 3=Accepted.
    pub async fn send_resource_pack_response(&mut self, uuid: [u8; 16], result: i32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(20);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x32 } else { 0x2D });
        pkt.extend_from_slice(&uuid);
        write_varint(&mut pkt, result);
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAbilities` (`0x27` in Play): flags bit 0x02 = is_flying.
    pub async fn send_player_abilities(&mut self, flying: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(3);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x28 } else { 0x27 });
        pkt.push(if flying { 0x02 } else { 0x00 });
        self.send_raw(&pkt).await
    }

    /// Send Java `UseItem` (`0x3D` in Play) for eating, bow draw, shield raise, ender pearl.
    pub async fn send_use_item(&mut self, hand: i32, seq: i32, yaw: f32, pitch: f32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(16);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x43 } else { 0x3D });
        write_varint(&mut pkt, hand);
        write_varint(&mut pkt, seq);
        pkt.extend_from_slice(&yaw.to_be_bytes());
        pkt.extend_from_slice(&pitch.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerAction` (`0x28` in Play) drop item: status 3 = whole stack (`Ctrl+Q`), 4 = single (`Q`).
    pub async fn send_drop_item(&mut self, entire_stack: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(16);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x29 } else { 0x28 });
        let drop_action = if self.protocol_version >= 779 {
            if entire_stack { 4 } else { 5 }
        } else {
            if entire_stack { 3 } else { 4 }
        };
        write_varint(&mut pkt, drop_action);
        pkt.extend_from_slice(&0i64.to_be_bytes());
        pkt.push(0);
        write_varint(&mut pkt, 0);
        self.send_raw(&pkt).await
    }

    /// Send Java `SignUpdate` (`0x35` in Play) with 4 edited sign lines.
    pub async fn send_sign_update(&mut self, x: i32, y: i32, z: i32, is_front: bool, lines: [&str; 4]) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(64);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x3E } else { 0x35 });
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(if is_front { 1 } else { 0 });
        for line in lines {
            write_string(&mut pkt, line);
        }
        self.send_raw(&pkt).await
    }

    /// Send Java `RenameItem` (`0x29` in Play) for Anvil item renaming.
    pub async fn send_rename_item(&mut self, name: &str) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(8 + name.len());
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x31 } else { 0x29 });
        write_string(&mut pkt, name);
        self.send_raw(&pkt).await
    }

    /// Send Java `MoveVehicle` (`0x1E` in Play) when riding a boat/minecart/mount.
    pub async fn send_move_vehicle(&mut self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(36);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x22 } else { 0x1E });
        pkt.extend_from_slice(&x.to_be_bytes());
        pkt.extend_from_slice(&y.to_be_bytes());
        pkt.extend_from_slice(&z.to_be_bytes());
        pkt.extend_from_slice(&yaw.to_be_bytes());
        pkt.extend_from_slice(&pitch.to_be_bytes());
        self.send_raw(&pkt).await
    }

    /// Send Java `PaddleBoat` (`0x25` in Play).
    pub async fn send_paddle_boat(&mut self, left: bool, right: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(4);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x23 } else { 0x25 });
        pkt.push(u8::from(left));
        pkt.push(u8::from(right));
        self.send_raw(&pkt).await
    }

    /// Send Java `PlayerInput` (`0x26` in Play): bitflags (0x01=fwd, 0x02=back, 0x04=left, 0x08=right, 0x10=jump, 0x20=sneak, 0x40=sprint).
    pub async fn send_player_input(&mut self, flags: u8) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(3);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x2B } else { 0x26 });
        pkt.push(flags);
        self.send_raw(&pkt).await
    }

    /// Send Java `PickItemFromBlock` (`0x20` in Play) on middle-click.
    pub async fn send_pick_item_from_block(&mut self, x: i32, y: i32, z: i32, include_data: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x24 } else { 0x20 });
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        pkt.push(u8::from(include_data));
        self.send_raw(&pkt).await
    }

    /// Send Java `PlaceRecipe` (`0x24` in Play) from our Bedrock-style Recipe Book.
    /// Send `EnchantItem (0x0E)` when clicking one of the 3 enchanting table tiers (button 0..=2).
    pub async fn send_enchant_item(&mut self, window_id: i32, button_id: u8) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(8);
        write_varint(&mut p, if self.protocol_version >= 779 { 0x11 } else { 0x0E });
        write_varint(&mut p, window_id);
        p.push(button_id);
        self.send_raw(&p).await
    }

    /// Send `SelectTrade (0x2E)` when picking a villager trade offer index.
    pub async fn send_select_trade(&mut self, slot: i32) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(8);
        write_varint(&mut p, if self.protocol_version >= 779 { 0x34 } else { 0x2E });
        write_varint(&mut p, slot);
        self.send_raw(&p).await
    }

    pub async fn send_place_recipe(&mut self, window_id: i32, recipe_id: i32, make_all: bool) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x27 } else { 0x24 });
        write_varint(&mut pkt, window_id);
        write_varint(&mut pkt, recipe_id);
        pkt.push(u8::from(make_all));
        self.send_raw(&pkt).await
    }

    /// Send `UseItemOn` block placement (`0x38` in Play).
    pub async fn send_use_item_on(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        face: i32,
        sequence: i32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(28);
        write_varint(&mut pkt, if self.protocol_version >= 779 { 0x42 } else { 0x38 });
        write_varint(&mut pkt, 0); // main hand
        pkt.extend_from_slice(&pack_block_pos(x, y, z).to_be_bytes());
        write_varint(&mut pkt, face);
        // Cursor hit offset inside face (center)
        pkt.extend_from_slice(&0.5f32.to_be_bytes());
        pkt.extend_from_slice(&0.5f32.to_be_bytes());
        pkt.extend_from_slice(&0.5f32.to_be_bytes());
        pkt.push(0); // inside_block = false
        pkt.push(0); // world_border_hit = false
        write_varint(&mut pkt, sequence);
        self.send_raw(&pkt).await
    }

    /// Decode a `BlockUpdate` packet (`0x09` in Play).
    pub fn parse_block_update(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let packed_pos = read_i64_be(body, &mut c)?;
        let (x, y, z) = unpack_block_pos(packed_pos);
        let state_id = read_varint(body, &mut c)? as u32;
        Ok(WorldEvent::BlockChanged { x, y, z, state_id })
    }

    /// Decode a `LevelChunkWithLight` packet body (overworld default = 24 sections).
    /// Protocol-aware chunk packet decoder supporting both Java `26.4.1` (779) and `1.21.4` (769).
    pub fn parse_chunk_packet(&self, body: &[u8], section_count: usize) -> Result<DecodedChunk, ProtoError> {
        if self.protocol_version >= 779 {
            Self::parse_chunk_data_779(body, section_count)
        } else {
            Self::parse_chunk_data(body, section_count)
        }
    }

    pub fn parse_chunk_data_779(body: &[u8], section_count: usize) -> Result<DecodedChunk, ProtoError> {
        let mut c = 0;
        let chunk_x = read_i32_be(body, &mut c)?;
        let chunk_z = read_i32_be(body, &mut c)?;
        let hm_count = read_varint(body, &mut c)?;
        if hm_count < 0 {
            return Err(ProtoError::Io(format!("negative heightmap count: {hm_count}")));
        }
        for _ in 0..hm_count {
            let _hm_type = read_varint(body, &mut c)?;
            let longs_raw = read_varint(body, &mut c)?;
            if longs_raw < 0 {
                return Err(ProtoError::Io(format!("negative heightmap long_count: {longs_raw}")));
            }
            let bytes = (longs_raw as usize)
                .checked_mul(8)
                .ok_or_else(|| ProtoError::Io("heightmap byte length overflow".to_owned()))?;
            if c.checked_add(bytes).map_or(true, |end| end > body.len()) {
                return Err(ProtoError::UnexpectedEof);
            }
            c += bytes;
        }
        let data_len_raw = read_varint(body, &mut c)?;
        if data_len_raw < 0 {
            return Err(ProtoError::Io(format!("negative chunk data_len: {data_len_raw}")));
        }
        let data_len = data_len_raw as usize;
        if c.checked_add(data_len).map_or(true, |end| end > body.len()) {
            return Err(ProtoError::UnexpectedEof);
        }
        let sections = crate::chunk::decode_chunk_sections_779(&body[c..c + data_len], section_count)?;
        Ok(DecodedChunk { chunk_x, chunk_z, sections })
    }

    pub fn parse_chunk_data(body: &[u8], section_count: usize) -> Result<DecodedChunk, ProtoError> {
        let mut c = 0;
        let chunk_x = read_i32_be(body, &mut c)?;
        let chunk_z = read_i32_be(body, &mut c)?;
        // Skip heightmap array (VarInt count + entries).
        let hm_count = read_varint(body, &mut c)?;
        for _ in 0..hm_count {
            let _hm_type = read_varint(body, &mut c)?;
            let longs = read_varint(body, &mut c)? as usize;
            let bytes = longs * 8;
            if c + bytes > body.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            c += bytes;
        }
        let data_len = read_varint(body, &mut c)? as usize;
        if c + data_len > body.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let sections = decode_chunk_sections(&body[c..c + data_len], section_count)?;
        Ok(DecodedChunk {
            chunk_x,
            chunk_z,
            sections,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
