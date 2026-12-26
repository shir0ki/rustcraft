//! Pure-Rust Minecraft: Bedrock Edition (26.70 / 26.71, Protocol 2259) client stack
//! over RakNet UDP (default port 19132), translating live MCBE Play packets into
//! RustCraft's edition-agnostic `WorldEvent` IR.
//!
//! Note on 2026 Bedrock transports:
//! - RakNet UDP (port 19132) works directly with Dragonfly, PocketMine-MP, Nukkit,
//!   GeyserMC, and RakNet-enabled Bedrock servers.
//! - Official Mojang BDS 26.60+ defaults to NetherNet (WebRTC signaling); RakNet
//!   fallback/proxy is required when connecting to stock BDS 26.60+.

use std::io::{Read, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use tokio::net::UdpSocket;

use crate::{
    BEDROCK_LATEST_PROTOCOL, BEDROCK_LATEST_VERSION, BossBarAction, ProtoError, WorldEvent,
};

/// Official RakNet offline message magic bytes (`0x00ffff00fefefefefdfdfdfd12345678`).
pub const RAKNET_MAGIC: [u8; 16] = [
    0x00, 0xFF, 0xFF, 0x00, 0xFE, 0xFE, 0xFE, 0xFE, 0xFD, 0xFD, 0xFD, 0xFD, 0x12, 0x34, 0x56, 0x78,
];

/// RakNet protocol version used by Minecraft Bedrock Edition.
pub const RAKNET_PROTOCOL_VERSION: u8 = 11;

/// Parsed response from a Bedrock RakNet `UnconnectedPong (0x1C)` packet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BedrockPongInfo {
    pub edition: String,
    pub motd: String,
    pub protocol_version: i32,
    pub version_name: String,
    pub online_players: i32,
    pub max_players: i32,
    pub sub_motd: String,
    pub gamemode: String,
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Parse the semicolon-separated Bedrock server advertisement string returned in `UnconnectedPong`.
/// Format: `MCPE;<motd>;<proto>;<ver>;<online>;<max>;<server_uid>;<sub_motd>;<gamemode>;...`
pub fn parse_bedrock_pong_string(raw: &str) -> Option<BedrockPongInfo> {
    let parts: Vec<&str> = raw.split(';').collect();
    if parts.len() < 6 {
        return None;
    }
    Some(BedrockPongInfo {
        edition: parts[0].to_owned(),
        motd: crate::text_component::strip_legacy_codes(parts[1]),
        protocol_version: parts[2].parse::<i32>().unwrap_or(BEDROCK_LATEST_PROTOCOL),
        version_name: parts[3].to_owned(),
        online_players: parts[4].parse::<i32>().unwrap_or(0),
        max_players: parts[5].parse::<i32>().unwrap_or(0),
        sub_motd: parts.get(7).copied().unwrap_or("").to_owned(),
        gamemode: parts.get(8).copied().unwrap_or("Survival").to_owned(),
    })
}

/// Minimal JSON string/integer extractor for BDS 26.50+ NetherNet `GET /v1/join` status JSON.
pub fn parse_nethernet_join_json(json: &str) -> Option<BedrockPongInfo> {
    let extract_str = |key: &str| -> Option<String> {
        let needle = format!("\"{key}\"");
        let pos = json.find(&needle)? + needle.len();
        let rest = json[pos..]
            .trim_start()
            .strip_prefix(':')?
            .trim_start()
            .strip_prefix('"')?;
        let end = rest.find('"')?;
        Some(rest[..end].to_owned())
    };
    let extract_i32 = |key: &str| -> Option<i32> {
        let needle = format!("\"{key}\"");
        let pos = json.find(&needle)? + needle.len();
        let rest = json[pos..].trim_start().strip_prefix(':')?.trim_start();
        let end = rest
            .find(|ch: char| !ch.is_ascii_digit() && ch != '-')
            .unwrap_or(rest.len());
        rest[..end].parse::<i32>().ok()
    };
    let version_name = extract_str("version")?;
    let protocol_version = extract_i32("protocol").unwrap_or(BEDROCK_LATEST_PROTOCOL);
    let motd = extract_str("name").unwrap_or_else(|| "Bedrock Dedicated Server".to_owned());
    let sub_motd = extract_str("level").unwrap_or_default();
    let online_players = extract_i32("players").unwrap_or(0);
    let max_players = extract_i32("maxPlayers").unwrap_or(0);
    let gamemode = match extract_i32("gameType").unwrap_or(0) {
        1 => "Creative",
        2 => "Adventure",
        _ => "Survival",
    }
    .to_owned();
    Some(BedrockPongInfo {
        edition: "MCPE-NetherNet".to_owned(),
        motd,
        protocol_version,
        version_name,
        online_players,
        max_players,
        sub_motd,
        gamemode,
    })
}

/// Probe a BDS 26.50+ server's NetherNet HTTP signaling endpoint (`GET http://<host>:<port>/v1/join`).
pub async fn ping_bedrock_nethernet(
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<BedrockPongInfo, ProtoError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    tokio::time::timeout(timeout, async {
        let mut stream = tokio::net::TcpStream::connect((host, port))
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        let req =
            format!("GET /v1/join HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        let mut resp = Vec::with_capacity(1024);
        stream
            .read_to_end(&mut resp)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        let text = String::from_utf8_lossy(&resp);
        let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(&text);
        if !text.starts_with("HTTP/1.") || !text.contains(" 200 ") {
            return Err(ProtoError::Io(format!(
                "unexpected NetherNet HTTP response: {}",
                text.lines().next().unwrap_or("")
            )));
        }
        parse_nethernet_join_json(body)
            .ok_or_else(|| ProtoError::Io(format!("malformed NetherNet /v1/join JSON: {body}")))
    })
    .await
    .map_err(|_| ProtoError::Io("Bedrock NetherNet HTTP ping timed out".to_owned()))?
}

/// Live Bedrock server probe: tries RakNet UDP (`0x01`/`0x1C`) first, and falls back to
/// BDS 26.50+ NetherNet HTTP signaling (`GET /v1/join` over TCP) when UDP times out.
pub async fn ping_bedrock_server(
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<BedrockPongInfo, ProtoError> {
    let raknet_timeout = (timeout / 2).max(Duration::from_millis(500));
    match ping_bedrock_raknet(host, port, raknet_timeout).await {
        Ok(info) => Ok(info),
        Err(raknet_err) => ping_bedrock_nethernet(host, port, raknet_timeout)
            .await
            .map_err(|_| raknet_err),
    }
}

/// Live RakNet `UnconnectedPing (0x01)` -> `UnconnectedPong (0x1C)` probe over UDP.
pub async fn ping_bedrock_raknet(
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<BedrockPongInfo, ProtoError> {
    tokio::time::timeout(timeout, async {
        let sock = UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        sock.connect((host, port))
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        let mut ping = Vec::with_capacity(33);
        ping.push(0x01); // ID_UNCONNECTED_PING
        ping.extend_from_slice(&now_millis().to_be_bytes());
        ping.extend_from_slice(&RAKNET_MAGIC);
        ping.extend_from_slice(&0x5255_5354_4352_4146u64.to_be_bytes()); // client GUID
        sock.send(&ping)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        let mut buf = vec![0u8; 2048];
        let n = sock
            .recv(&mut buf)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        if n < 35 || buf[0] != 0x1C {
            return Err(ProtoError::Io(format!(
                "unexpected RakNet pong packet: len={n}"
            )));
        }
        let str_len = u16::from_be_bytes([buf[33], buf[34]]) as usize;
        if 35 + str_len > n {
            return Err(ProtoError::UnexpectedEof);
        }
        let raw = String::from_utf8_lossy(&buf[35..35 + str_len]);
        parse_bedrock_pong_string(&raw)
            .ok_or_else(|| ProtoError::Io(format!("malformed Bedrock pong string: {raw}")))
    })
    .await
    .map_err(|_| ProtoError::Io("Bedrock UDP ping timed out".to_owned()))?
}

// ---------------------------------------------------------------------------
// Bedrock Unsigned VarInt / ZigZag VarInt / LE Primitives
// ---------------------------------------------------------------------------

pub fn write_uvarint(out: &mut Vec<u8>, mut value: u32) {
    loop {
        if (value & !0x7F) == 0 {
            out.push(value as u8);
            break;
        }
        out.push(((value & 0x7F) | 0x80) as u8);
        value >>= 7;
    }
}

pub fn read_uvarint(buf: &[u8], c: &mut usize) -> Result<u32, ProtoError> {
    let mut shift = 0u32;
    let mut result = 0u32;
    for _ in 0..5 {
        if *c >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let b = buf[*c];
        *c += 1;
        result |= ((b & 0x7F) as u32) << shift;
        if (b & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
    }
    Err(ProtoError::VarIntTooLong)
}

pub fn write_zigzag32(out: &mut Vec<u8>, value: i32) {
    let zz = ((value << 1) ^ (value >> 31)) as u32;
    write_uvarint(out, zz);
}

pub fn read_zigzag32(buf: &[u8], c: &mut usize) -> Result<i32, ProtoError> {
    let u = read_uvarint(buf, c)?;
    Ok(((u >> 1) as i32) ^ -((u & 1) as i32))
}

pub fn read_uvarlong(buf: &[u8], c: &mut usize) -> Result<u64, ProtoError> {
    let mut shift = 0u32;
    let mut result = 0u64;
    for _ in 0..10 {
        if *c >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let b = buf[*c];
        *c += 1;
        result |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
    }
    Err(ProtoError::VarIntTooLong)
}

pub fn write_uvarlong(out: &mut Vec<u8>, mut value: u64) {
    loop {
        if (value & !0x7F) == 0 {
            out.push(value as u8);
            break;
        }
        out.push(((value & 0x7F) | 0x80) as u8);
        value >>= 7;
    }
}

pub fn write_zigzag64(out: &mut Vec<u8>, value: i64) {
    let zz = ((value << 1) ^ (value >> 63)) as u64;
    write_uvarlong(out, zz);
}

pub fn read_zigzag64(buf: &[u8], c: &mut usize) -> Result<i64, ProtoError> {
    let u = read_uvarlong(buf, c)?;
    Ok(((u >> 1) as i64) ^ -((u & 1) as i64))
}

pub fn read_mcbe_string(buf: &[u8], c: &mut usize) -> Result<String, ProtoError> {
    let len = read_uvarint(buf, c)? as usize;
    let end = c
        .checked_add(len)
        .filter(|&e| e <= buf.len())
        .ok_or(ProtoError::UnexpectedEof)?;
    let s = String::from_utf8_lossy(&buf[*c..end]).into_owned();
    *c = end;
    Ok(s)
}

pub fn write_mcbe_string(out: &mut Vec<u8>, s: &str) {
    write_uvarint(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

fn read_f32_le(buf: &[u8], c: &mut usize) -> Result<f32, ProtoError> {
    if *c + 4 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = f32::from_le_bytes([buf[*c], buf[*c + 1], buf[*c + 2], buf[*c + 3]]);
    *c += 4;
    Ok(v)
}

fn write_u24_le(out: &mut Vec<u8>, v: u32) {
    out.push((v & 0xFF) as u8);
    out.push(((v >> 8) & 0xFF) as u8);
    out.push(((v >> 16) & 0xFF) as u8);
}

fn read_u24_le(buf: &[u8], c: &mut usize) -> Result<u32, ProtoError> {
    if *c + 3 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = (buf[*c] as u32) | ((buf[*c + 1] as u32) << 8) | ((buf[*c + 2] as u32) << 16);
    *c += 3;
    Ok(v)
}

/// Active async RakNet UDP client connection for Bedrock Edition (`26.70` / `26.71`, Proto `2259`).
pub struct BedrockClientConn {
    sock: UdpSocket,
    client_guid: u64,
    protocol_version: i32,
    tx_seq: u32,
    reliable_idx: u32,
    ordered_idx: u32,
    compression_enabled: bool,
    compression_algo: u8, // 0 = raw deflate (zlib), 0xFF = none
    runtime_entity_id: u64,
    auth_tick: u64,
    last_rx_seq: Option<u32>,
    pub split_assembler: crate::raknet_split::RakNetSplitAssembler,
    pub block_palette: crate::raknet_split::BedrockBlockPalette,
}

impl BedrockClientConn {
    /// Complete the RakNet UDP handshake (`OpenConnection1/2 -> ConnectionRequest -> NewIncomingConnection`)
    /// and enter the MCBE Login + ResourcePack + StartGame pipeline.
    pub async fn connect_offline(
        host: &str,
        port: u16,
        protocol_version: i32,
        username: &str,
        timeout: Duration,
    ) -> Result<Self, ProtoError> {
        let sock = UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        sock.connect((host, port))
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        let client_guid = 0x5255_5354_0000_0000u64 ^ now_millis();
        let mut conn = Self {
            auth_tick: 0,
            last_rx_seq: None,
            split_assembler: crate::raknet_split::RakNetSplitAssembler::default(),
            block_palette: crate::raknet_split::BedrockBlockPalette::default(),
            sock,
            client_guid,
            protocol_version,
            tx_seq: 0,
            reliable_idx: 0,
            ordered_idx: 0,
            compression_enabled: false,
            compression_algo: 0xFF,
            runtime_entity_id: 1,
        };

        tokio::time::timeout(timeout, async {
            // 1. Open Connection Request 1 (0x05) with MTU 1400 padding
            let mut ocr1 = vec![0u8; 1400 - 28];
            ocr1[0] = 0x05;
            ocr1[1..17].copy_from_slice(&RAKNET_MAGIC);
            ocr1[17] = RAKNET_PROTOCOL_VERSION;
            conn.sock
                .send(&ocr1)
                .await
                .map_err(|e| ProtoError::Io(e.to_string()))?;

            let mut buf = vec![0u8; 4096];
            let n = conn
                .sock
                .recv(&mut buf)
                .await
                .map_err(|e| ProtoError::Io(e.to_string()))?;
            if n < 28 || buf[0] != 0x06 {
                return Err(ProtoError::Io(format!(
                    "expected RakNet OpenConnectionReply1 (0x06), got 0x{:02x}",
                    buf.first().copied().unwrap_or(0)
                )));
            }
            let mtu = u16::from_be_bytes([buf[n - 2], buf[n - 1]]).clamp(576, 1464);

            // 2. Open Connection Request 2 (0x07)
            let mut ocr2 = Vec::with_capacity(34);
            ocr2.push(0x07);
            ocr2.extend_from_slice(&RAKNET_MAGIC);
            // Server address placeholder (IPv4 0.0.0.0:port)
            ocr2.push(4);
            ocr2.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
            ocr2.extend_from_slice(&port.to_be_bytes());
            ocr2.extend_from_slice(&mtu.to_be_bytes());
            ocr2.extend_from_slice(&conn.client_guid.to_be_bytes());
            conn.sock
                .send(&ocr2)
                .await
                .map_err(|e| ProtoError::Io(e.to_string()))?;

            let n2 = conn
                .sock
                .recv(&mut buf)
                .await
                .map_err(|e| ProtoError::Io(e.to_string()))?;
            if n2 < 30 || buf[0] != 0x08 {
                return Err(ProtoError::Io(format!(
                    "expected RakNet OpenConnectionReply2 (0x08), got 0x{:02x}",
                    buf.first().copied().unwrap_or(0)
                )));
            }

            // 3. Connection Request (0x09) inside ReliableOrdered FrameSet
            let mut cr = Vec::with_capacity(18);
            cr.push(0x09);
            cr.extend_from_slice(&conn.client_guid.to_be_bytes());
            cr.extend_from_slice(&now_millis().to_be_bytes());
            cr.push(0); // use_security = false
            conn.send_raknet_reliable(&cr).await?;

            // Wait for ConnectionRequestAccepted (0x10)
            let mut accepted = false;
            for _ in 0..16 {
                let payloads = conn.recv_raknet_payloads().await?;
                for p in payloads {
                    if p.first().copied() == Some(0x10) {
                        accepted = true;
                        break;
                    }
                }
                if accepted {
                    break;
                }
            }
            if !accepted {
                return Err(ProtoError::Io(
                    "timed out waiting for RakNet ConnectionRequestAccepted".to_owned(),
                ));
            }

            // 4. New Incoming Connection (0x13)
            let mut nic = Vec::with_capacity(96);
            nic.push(0x13);
            // Server address + 10 internal addresses (IPv4 0.0.0.0:0)
            for _ in 0..11 {
                nic.push(4);
                nic.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0, 0]);
            }
            nic.extend_from_slice(&now_millis().to_be_bytes());
            nic.extend_from_slice(&now_millis().to_be_bytes());
            conn.send_raknet_reliable(&nic).await?;

            // 5. MCBE RequestNetworkSettings (0xC1)
            let mut req_ns = Vec::with_capacity(6);
            write_uvarint(&mut req_ns, 0xC1);
            req_ns.extend_from_slice(&conn.protocol_version.to_be_bytes());
            conn.send_game_packet(&req_ns).await?;

            // Wait for NetworkSettings (0x8F)
            for _ in 0..16 {
                let packets = conn.recv_game_packets().await?;
                let mut got_ns = false;
                for (pid, body) in packets {
                    if pid == 0x8F && body.len() >= 4 {
                        let algo = u16::from_le_bytes([body[2], body[3]]);
                        conn.compression_enabled = true;
                        conn.compression_algo = if algo == 0 { 0x00 } else { 0xFF };
                        got_ns = true;
                        break;
                    }
                }
                if got_ns {
                    break;
                }
            }

            // 6. MCBE Offline Login (0x01)
            let login_pkt = build_offline_bedrock_login(conn.protocol_version, username);
            conn.send_game_packet(&login_pkt).await?;

            Ok(())
        })
        .await
        .map_err(|_| ProtoError::Io("Bedrock RakNet handshake timed out".to_owned()))??;

        Ok(conn)
    }

    pub fn protocol_version(&self) -> i32 {
        self.protocol_version
    }

    /// Wrap an arbitrary payload in a RakNet `FrameSet (0x84)` ReliableOrdered datagram.
    async fn send_raknet_reliable(&mut self, payload: &[u8]) -> Result<(), ProtoError> {
        let mut frame = Vec::with_capacity(payload.len() + 24);
        frame.push(0x84); // FrameSet packet
        write_u24_le(&mut frame, self.tx_seq);
        self.tx_seq = self.tx_seq.wrapping_add(1);

        // Reliability = 3 (ReliableOrdered) << 5 = 0x60
        frame.push(0x60);
        if payload.len() > 8191 {
            return Err(ProtoError::Io(format!(
                "RakNet payload too large without fragmentation: {}",
                payload.len()
            )));
        }
        let bit_len = (payload.len() * 8) as u16;
        frame.extend_from_slice(&bit_len.to_be_bytes());
        write_u24_le(&mut frame, self.reliable_idx);
        self.reliable_idx = self.reliable_idx.wrapping_add(1);
        write_u24_le(&mut frame, self.ordered_idx);
        self.ordered_idx = self.ordered_idx.wrapping_add(1);
        frame.push(0); // order_channel = 0
        frame.extend_from_slice(payload);

        self.sock
            .send(&frame)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        Ok(())
    }

    async fn send_raknet_ack(&mut self, seq: u32) -> Result<(), ProtoError> {
        let mut ack = Vec::with_capacity(7);
        ack.push(0xC0); // ACK
        ack.extend_from_slice(&1u16.to_be_bytes()); // record count
        ack.push(1); // single sequence number
        write_u24_le(&mut ack, seq);
        self.sock
            .send(&ack)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        Ok(())
    }

    async fn recv_raknet_payloads(&mut self) -> Result<Vec<Vec<u8>>, ProtoError> {
        let mut buf = vec![0u8; 65536];
        let n = self
            .sock
            .recv(&mut buf)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        if n == 0 {
            return Ok(Vec::new());
        }
        let head = buf[0];
        // FrameSet packets are 0x80..=0x8F
        if !(0x80..=0x8F).contains(&head) {
            return Ok(Vec::new());
        }
        let mut c = 1;
        let seq = read_u24_le(&buf[..n], &mut c)?;
        if let Some(prev) = self.last_rx_seq {
            let diff = seq.wrapping_sub(prev) & 0x00FF_FFFF;
            if diff > 1 && diff <= 64 {
                let _ = self.send_nack(prev + 1, seq - 1).await;
            }
        }
        self.last_rx_seq = Some(seq);
        let _ = self.send_raknet_ack(seq).await;

        let mut out = Vec::new();
        while c + 3 <= n {
            let flags = buf[c];
            c += 1;
            let reliability = (flags >> 5) & 0x07;
            let is_split = (flags & 0x10) != 0;
            let bit_len = u16::from_be_bytes([buf[c], buf[c + 1]]) as usize;
            c += 2;
            let byte_len = bit_len.div_ceil(8);
            // Skip reliability-dependent headers
            if matches!(reliability, 2 | 3 | 4 | 6 | 7) {
                c += 3; // reliable_index
            }
            if matches!(reliability, 1 | 4) {
                c += 3; // sequenced_index
            }
            if matches!(reliability, 1 | 3 | 4 | 7) {
                c += 4; // ordered_index (3) + channel (1)
            }
            let split_meta = if is_split {
                if c + 10 > n {
                    break;
                }
                let split_count = u32::from_be_bytes([buf[c], buf[c + 1], buf[c + 2], buf[c + 3]]);
                let split_id = u16::from_be_bytes([buf[c + 4], buf[c + 5]]);
                let split_index =
                    u32::from_be_bytes([buf[c + 6], buf[c + 7], buf[c + 8], buf[c + 9]]);
                c += 10;
                Some((split_id, split_count, split_index))
            } else {
                None
            };
            let Some(frag_end) = c.checked_add(byte_len).filter(|&e| e <= n) else {
                break;
            };
            let raw_frag = buf[c..frag_end].to_vec();
            c = frag_end;
            let payload = if let Some((sid, scount, sidx)) = split_meta {
                self.split_assembler.prune_stale(Duration::from_secs(15));
                match self.split_assembler.insert(sid, scount, sidx, raw_frag) {
                    Some(full) => full,
                    None => continue,
                }
            } else {
                raw_frag
            };
            // Handle ConnectedPing (0x00) automatically
            if payload.first().copied() == Some(0x00) && payload.len() >= 9 {
                let mut pong = Vec::with_capacity(17);
                pong.push(0x03);
                pong.extend_from_slice(&payload[1..9]);
                pong.extend_from_slice(&now_millis().to_be_bytes());
                let _ = self.send_raknet_reliable(&pong).await;
            } else {
                out.push(payload);
            }
        }
        Ok(out)
    }

    /// Frame and send a single MCBE game packet inside a `0xFE` batch wrapper.
    pub async fn send_game_packet(&mut self, game_payload: &[u8]) -> Result<(), ProtoError> {
        let mut batch = Vec::with_capacity(game_payload.len() + 8);
        write_uvarint(&mut batch, game_payload.len() as u32);
        batch.extend_from_slice(game_payload);

        let mut wrapped = Vec::with_capacity(batch.len() + 4);
        wrapped.push(0xFE);
        if self.compression_enabled {
            wrapped.push(self.compression_algo);
            if self.compression_algo == 0x00 {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::fast());
                enc.write_all(&batch)
                    .map_err(|e| ProtoError::Compression(e.to_string()))?;
                let comp = enc
                    .finish()
                    .map_err(|e| ProtoError::Compression(e.to_string()))?;
                wrapped.extend_from_slice(&comp);
            } else {
                wrapped.extend_from_slice(&batch);
            }
        } else {
            wrapped.extend_from_slice(&batch);
        }
        self.send_raknet_reliable(&wrapped).await
    }

    /// Receive the next batch of MCBE game packets `(packet_id, body)`.
    pub async fn recv_game_packets(&mut self) -> Result<Vec<(u32, Vec<u8>)>, ProtoError> {
        let payloads = self.recv_raknet_payloads().await?;
        let mut out = Vec::new();
        for p in payloads {
            if p.first().copied() != Some(0xFE) || p.len() < 2 {
                continue;
            }
            let raw_batch = if self.compression_enabled {
                let algo = p[1];
                let data = &p[2..];
                if algo == 0x00 {
                    const MAX_DECOMPRESSED_LEN: usize = 16 * 1024 * 1024;
                    let mut dec = DeflateDecoder::new(data).take((MAX_DECOMPRESSED_LEN + 1) as u64);
                    let mut decompressed = Vec::new();
                    if dec.read_to_end(&mut decompressed).is_err()
                        || decompressed.len() > MAX_DECOMPRESSED_LEN
                    {
                        continue;
                    }
                    decompressed
                } else {
                    data.to_vec()
                }
            } else {
                p[1..].to_vec()
            };

            let mut c = 0;
            while c < raw_batch.len() {
                let Ok(pkt_len) = read_uvarint(&raw_batch, &mut c) else {
                    break;
                };
                let Some(end) = c.checked_add(pkt_len as usize) else {
                    break;
                };
                if end > raw_batch.len() {
                    break;
                }
                let slice = &raw_batch[c..end];
                c = end;
                let mut pc = 0;
                if let Ok(header) = read_uvarint(slice, &mut pc) {
                    let pid = header & 0x3FF;
                    out.push((pid, slice[pc..].to_vec()));
                }
            }
        }
        Ok(out)
    }

    /// Automatically acknowledge Bedrock resource pack negotiation packets (`0x06` / `0x07`).
    pub async fn handle_resource_pack_handshake(&mut self, pid: u32) -> Result<bool, ProtoError> {
        match pid {
            0x06 => {
                // ResourcePacksInfo -> HaveAllPacks (status = 3)
                let mut resp = Vec::with_capacity(6);
                write_uvarint(&mut resp, 0x08);
                resp.push(3);
                resp.extend_from_slice(&0u16.to_le_bytes());
                self.send_game_packet(&resp).await?;
                Ok(true)
            }
            0x07 => {
                // ResourcePackStack -> Completed (status = 4)
                let mut resp = Vec::with_capacity(6);
                write_uvarint(&mut resp, 0x08);
                resp.push(4);
                resp.extend_from_slice(&0u16.to_le_bytes());
                self.send_game_packet(&resp).await?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Translate a decoded Bedrock Edition Play packet into our unified `WorldEvent`.
    pub fn parse_bedrock_event(
        &mut self,
        pid: u32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0;
        match pid {
            0x05 => {
                // Disconnect: reason (VarInt), hide_screen (bool), message (String)
                let _reason = read_zigzag32(body, &mut c).unwrap_or(0);
                let hide = c < body.len() && body[c] != 0;
                if c < body.len() {
                    c += 1;
                }
                let reason = if hide {
                    "Disconnected by Bedrock server".to_owned()
                } else {
                    read_mcbe_string(body, &mut c)
                        .map(|s| crate::text_component::strip_legacy_codes(&s))
                        .unwrap_or_else(|_| "Disconnected".to_owned())
                };
                Ok(Some(WorldEvent::Disconnect {
                    reason,
                    component: None,
                }))
            }
            0x09 => {
                // Text: type (u8), needs_translation (bool), [source], message
                if body.len() < 2 {
                    return Ok(None);
                }
                let text_type = body[0];
                c = 2;
                let msg = match text_type {
                    1 | 7 | 8 => {
                        let sender = read_mcbe_string(body, &mut c).unwrap_or_default();
                        let text = read_mcbe_string(body, &mut c).unwrap_or_default();
                        format!(
                            "<{}> {}",
                            sender,
                            crate::text_component::strip_legacy_codes(&text)
                        )
                    }
                    _ => read_mcbe_string(body, &mut c)
                        .map(|s| crate::text_component::strip_legacy_codes(&s))
                        .unwrap_or_default(),
                };
                if matches!(text_type, 4 | 5) {
                    Ok(Some(WorldEvent::ActionBarText {
                        text: msg,
                        component: None,
                    }))
                } else {
                    Ok(Some(WorldEvent::Chat {
                        message: msg,
                        component: None,
                        trust: crate::ChatTrustKind::System,
                        sender_uuid: None,
                        signature: None,
                    }))
                }
            }
            0x0A => {
                // SetTime: time (ZigZag VarInt)
                let t = read_zigzag32(body, &mut c)? as i64;
                Ok(Some(WorldEvent::TimeUpdate {
                    world_age: t,
                    time_of_day: t,
                }))
            }
            0x0B => {
                // StartGame: unique_id (ZigZag64), runtime_id (UVarLong), gamemode, pos (3x f32)
                let _uid = read_zigzag64(body, &mut c)?;
                let rid = read_uvarlong(body, &mut c)?;
                self.runtime_entity_id = rid;
                let _gm = read_zigzag32(body, &mut c)?;
                let x = read_f32_le(body, &mut c)? as f64;
                let y = read_f32_le(body, &mut c)? as f64;
                let z = read_f32_le(body, &mut c)? as f64;
                Ok(Some(WorldEvent::Teleport {
                    x,
                    y,
                    z,
                    vx: 0.0,
                    vy: 0.0,
                    vz: 0.0,
                    yaw: 0.0,
                    pitch: 0.0,
                    relatives: 0,
                    teleport_id: 0,
                }))
            }
            0x0E => {
                // RemoveActor: unique_id (ZigZag64)
                let uid = read_zigzag64(body, &mut c)? as i32;
                Ok(Some(WorldEvent::EntityRemove { ids: vec![uid] }))
            }
            0x13 => {
                // MovePlayer: runtime_id (UVarLong), pos (3x f32), pitch/yaw/head_yaw (3x f32)
                let rid = read_uvarlong(body, &mut c)?;
                let x = read_f32_le(body, &mut c)? as f64;
                let y = read_f32_le(body, &mut c)? as f64;
                let z = read_f32_le(body, &mut c)? as f64;
                let pitch = read_f32_le(body, &mut c)?;
                let yaw = read_f32_le(body, &mut c)?;
                if rid == self.runtime_entity_id {
                    Ok(Some(WorldEvent::Teleport {
                        x,
                        y,
                        z,
                        vx: 0.0,
                        vy: 0.0,
                        vz: 0.0,
                        yaw,
                        pitch,
                        relatives: 0,
                        teleport_id: 0,
                    }))
                } else {
                    Ok(Some(WorldEvent::EntityMove {
                        id: rid as i32,
                        x,
                        y,
                        z,
                    }))
                }
            }
            0x15 => {
                // UpdateBlock: x (ZigZag), y (UVarInt), z (ZigZag), runtime_id (UVarInt)
                let x = read_zigzag32(body, &mut c)?;
                let y = read_uvarint(body, &mut c)? as i32;
                let z = read_zigzag32(body, &mut c)?;
                let state_id = read_uvarint(body, &mut c)?;
                Ok(Some(WorldEvent::BlockChanged { x, y, z, state_id }))
            }
            0x28 => {
                // SetActorMotion: runtime_id, vx/vy/vz (3x f32)
                let rid = read_uvarlong(body, &mut c)? as i32;
                let vx = read_f32_le(body, &mut c)?;
                let vy = read_f32_le(body, &mut c)?;
                let vz = read_f32_le(body, &mut c)?;
                Ok(Some(WorldEvent::EntityVelocity {
                    id: rid,
                    vx,
                    vy,
                    vz,
                }))
            }
            0x2C => {
                // Animate: action (ZigZag), runtime_id (UVarLong)
                let action = read_zigzag32(body, &mut c)? as u8;
                let rid = read_uvarlong(body, &mut c)? as i32;
                Ok(Some(WorldEvent::EntityAnimation {
                    id: rid,
                    animation: if action == 1 { 0 } else { action },
                }))
            }
            0x4A => {
                // BossEvent: boss_uid (ZigZag64), event_type (UVarInt)
                let uid = read_zigzag64(body, &mut c)? as u64;
                let mut uuid = [0u8; 16];
                uuid[..8].copy_from_slice(&uid.to_be_bytes());
                let ev_type = read_uvarint(body, &mut c)?;
                let action = match ev_type {
                    0 => {
                        let title = crate::text_component::strip_legacy_codes(&read_mcbe_string(
                            body, &mut c,
                        )?);
                        let health = read_f32_le(body, &mut c)?;
                        BossBarAction::Add {
                            title,
                            title_component: None,
                            health,
                            color: 5,
                            division: 0,
                        }
                    }
                    2 => BossBarAction::Remove,
                    4 => BossBarAction::UpdateHealth {
                        health: read_f32_le(body, &mut c)?,
                    },
                    5 => BossBarAction::UpdateTitle {
                        title: crate::text_component::strip_legacy_codes(&read_mcbe_string(
                            body, &mut c,
                        )?),
                        title_component: None,
                    },
                    _ => return Ok(None),
                };
                Ok(Some(WorldEvent::BossBar { uuid, action }))
            }
            0x19 => {
                // Bedrock LevelEvent: event_id (ZigZag VarInt32), pos (3xf32), data (ZigZag VarInt32)
                if let Ok(ev_id) = read_zigzag32(body, &mut c) {
                    let masked = ev_id & 0xFFFF;
                    return match masked {
                        3001 => Ok(Some(WorldEvent::GameEvent {
                            event: 2,
                            value: 1.0,
                        })), // Start rain
                        3002 => Ok(Some(WorldEvent::GameEvent {
                            event: 8,
                            value: 1.0,
                        })), // Start thunder
                        3003 => Ok(Some(WorldEvent::GameEvent {
                            event: 1,
                            value: 0.0,
                        })), // Stop rain
                        3004 => Ok(Some(WorldEvent::GameEvent {
                            event: 8,
                            value: 0.0,
                        })), // Stop thunder
                        _ => Ok(None),
                    };
                }
                Ok(None)
            }
            0x30 => {
                // Bedrock PlayerHotbar: selected_slot (VarUInt32)
                let slot = read_uvarint(body, &mut c).unwrap_or(0).min(8) as u8;
                Ok(Some(WorldEvent::HeldSlotUpdate { slot }))
            }
            0xBB => {
                // Bedrock UpdateAbilities: lightweight may_fly / flying sync for RakNet servers
                if body.len() >= 12 {
                    let may_fly = (body[body.len() - 1] & 0x01) != 0;
                    let flags = if may_fly { 0x04 } else { 0x00 };
                    return Ok(Some(WorldEvent::PlayerAbilities {
                        flags,
                        fly_speed: 0.05,
                        fov_modifier: 0.1,
                    }));
                }
                Ok(None)
            }
            0x6A => {
                // RemoveObjective: objective_name (String)
                let name = read_mcbe_string(body, &mut c)?;
                Ok(Some(WorldEvent::ScoreboardObjective {
                    name,
                    mode: 1,
                    display_name: String::new(),
                    display_component: None,
                }))
            }
            0x6B => {
                // SetDisplayObjective: display_slot (String), objective_name (String), display_name (String)
                let slot = read_mcbe_string(body, &mut c)?;
                let name = read_mcbe_string(body, &mut c)?;
                let display_name =
                    crate::text_component::strip_legacy_codes(&read_mcbe_string(body, &mut c)?);
                if slot == "sidebar" {
                    Ok(Some(WorldEvent::ScoreboardObjective {
                        name,
                        mode: 0,
                        display_name,
                        display_component: None,
                    }))
                } else {
                    Ok(None)
                }
            }
            0x6C => {
                // SetScore: action (u8: 0=Change, 1=Remove), count (UVarInt), first entry
                if c >= body.len() {
                    return Ok(None);
                }
                let action = body[c];
                c += 1;
                let count = read_uvarint(body, &mut c)?;
                if count == 0 {
                    return Ok(None);
                }
                let entry_id = read_uvarlong(body, &mut c)?;
                let objective = read_mcbe_string(body, &mut c)?;
                if c + 4 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let score = i32::from_le_bytes([body[c], body[c + 1], body[c + 2], body[c + 3]]);
                c += 4;
                if action == 1 {
                    return Ok(Some(WorldEvent::ScoreboardReset {
                        owner: format!("be_{entry_id}"),
                        objective: Some(objective),
                    }));
                }
                let label = if c < body.len() && body[c] == 3 {
                    c += 1;
                    Some(crate::text_component::strip_legacy_codes(
                        &read_mcbe_string(body, &mut c).unwrap_or_default(),
                    ))
                } else {
                    None
                };
                Ok(Some(WorldEvent::ScoreboardScore {
                    owner: format!("be_{entry_id}"),
                    objective,
                    score,
                    display_name: label,
                    display_component: None,
                }))
            }
            0x1C => {
                // Bedrock MobEffect: runtime_id (UVarLong), event_id (u8: 1=Add, 2=Modify, 3=Remove), effect_id (ZigZag), amplifier (ZigZag), particles (bool), duration (ZigZag)
                let rid = read_uvarlong(body, &mut c)? as i32;
                if c >= body.len() {
                    return Ok(None);
                }
                let ev_id = body[c];
                c += 1;
                let effect_id = read_zigzag32(body, &mut c)?;
                let amplifier = read_zigzag32(body, &mut c).unwrap_or(0);
                if c < body.len() {
                    c += 1; // particles bool
                }
                let duration = read_zigzag32(body, &mut c).unwrap_or(200);
                if ev_id == 3 {
                    Ok(Some(WorldEvent::RemoveMobEffect {
                        entity_id: rid,
                        effect_id,
                    }))
                } else {
                    Ok(Some(WorldEvent::UpdateMobEffect {
                        entity_id: rid,
                        effect_id,
                        amplifier,
                        duration,
                        flags: 0x02,
                    }))
                }
            }
            0x1F => {
                // Bedrock MobEquipment: runtime_id (UVarLong), item network_id (ZigZag), slot (u8)
                let rid = read_uvarlong(body, &mut c)? as i32;
                let item_id = read_zigzag32(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::EntityEquipment {
                    entity_id: rid,
                    slots: vec![(0, item_id)],
                }))
            }
            0x27 => {
                // Bedrock SetActorData: runtime_id (UVarLong), metadata count -> extract generic flags byte
                let rid = read_uvarlong(body, &mut c)? as i32;
                let count = read_uvarint(body, &mut c).unwrap_or(0).min(32);
                let mut flags = 0u8;
                if count > 0 {
                    let key = read_uvarint(body, &mut c).unwrap_or(99);
                    let dtype = read_uvarint(body, &mut c).unwrap_or(99);
                    if key == 0 && dtype == 7 {
                        // Long bitflags: bit 0=onfire, bit 1=sneaking, bit 3=sprinting, bit 5=invisible, bit 32=gliding
                        if let Ok(raw) = read_uvarlong(body, &mut c) {
                            let val = ((raw >> 1) as i64) ^ -((raw & 1) as i64);
                            if (val & (1 << 0)) != 0 {
                                flags |= 0x01;
                            }
                            if (val & (1 << 1)) != 0 {
                                flags |= 0x02;
                            }
                            if (val & (1 << 3)) != 0 {
                                flags |= 0x08;
                            }
                            if (val & (1 << 5)) != 0 {
                                flags |= 0x20;
                            }
                            if (val & (1 << 32)) != 0 {
                                flags |= 0x80;
                            }
                        }
                    }
                }
                Ok(Some(WorldEvent::EntityMetadataFlags {
                    entity_id: rid,
                    flags,
                }))
            }
            0x2E => {
                // Bedrock ContainerOpen: window_id (u8), window_type (u8), pos (ZigZag, UVarInt, ZigZag)
                if body.len() < 2 {
                    return Ok(None);
                }
                let window_id = body[0] as i32;
                let window_type = body[1] as i32;
                let title = match window_type {
                    0 => "Chest",
                    1 => "Crafting Table",
                    2 => "Furnace",
                    3 => "Enchanting Table",
                    5 => "Anvil",
                    15 => "Villager Trade",
                    _ => "Bedrock Container",
                };
                Ok(Some(WorldEvent::ContainerOpen {
                    window_id,
                    window_type,
                    title: title.to_owned(),
                }))
            }
            0x2F => {
                // Bedrock ContainerClose: window_id (u8)
                if body.is_empty() {
                    return Ok(None);
                }
                Ok(Some(WorldEvent::ContainerClose {
                    window_id: body[0] as i32,
                }))
            }
            0x55 => {
                // Bedrock Transfer: server_address (String), port (u16 LE)
                let host = read_mcbe_string(body, &mut c)?;
                if c + 2 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let port = u16::from_le_bytes([body[c], body[c + 1]]);
                Ok(Some(WorldEvent::TransferServer { host, port }))
            }
            0x56 => {
                // Bedrock PlaySound: name (String), pos (3x ZigZag/UVarInt * 8), volume (f32), pitch (f32)
                let name = read_mcbe_string(body, &mut c)?;
                let x = read_zigzag32(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let y = read_uvarint(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let z = read_zigzag32(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let volume = read_f32_le(body, &mut c).unwrap_or(1.0);
                let pitch = read_f32_le(body, &mut c).unwrap_or(1.0);
                Ok(Some(WorldEvent::SoundEffect {
                    sound_id: -1,
                    sound_name: Some(name),
                    fixed_range: None,
                    category: 0,
                    x,
                    y,
                    z,
                    volume,
                    pitch,
                    seed: 0,
                }))
            }
            0x31 => {
                // Bedrock InventoryContent: window_id (UVarInt), count (UVarInt), simplified items
                let window_id = read_uvarint(body, &mut c)?;
                let count = read_uvarint(body, &mut c).unwrap_or(0).min(54) as usize;
                let mut slots = Vec::with_capacity(count);
                for _ in 0..count {
                    let net_id = read_zigzag32(body, &mut c).unwrap_or(0);
                    let cnt = if net_id != 0 && c + 2 <= body.len() {
                        let v = u16::from_le_bytes([body[c], body[c + 1]]) as i32;
                        c += 2;
                        v
                    } else {
                        0
                    };
                    slots.push((net_id, cnt));
                }
                Ok(Some(WorldEvent::BedrockInventoryContent {
                    window_id,
                    slots,
                }))
            }
            0x32 => {
                // Bedrock InventorySlot: window_id (UVarInt), slot (UVarInt), item network_id (ZigZag)
                let window_id = read_uvarint(body, &mut c)?;
                let slot = read_uvarint(body, &mut c)?;
                let item_id = read_zigzag32(body, &mut c).unwrap_or(0);
                let count = if item_id != 0 && c + 2 <= body.len() {
                    u16::from_le_bytes([body[c], body[c + 1]]) as i32
                } else {
                    0
                };
                Ok(Some(WorldEvent::BedrockInventorySlot {
                    window_id,
                    slot,
                    item_id,
                    count,
                }))
            }
            0x64 => {
                // Bedrock ModalFormRequest: form_id (UVarInt), form_data (JSON String)
                let form_id = read_uvarint(body, &mut c)?;
                let form_json = read_mcbe_string(body, &mut c)?;
                Ok(Some(WorldEvent::BedrockModalForm { form_id, form_json }))
            }
            0x79 => {
                // Bedrock NetworkChunkPublisherUpdate: x/y/z (ZigZag), radius (UVarInt)
                let x = read_zigzag32(body, &mut c)?;
                let y = read_zigzag32(body, &mut c)?;
                let z = read_zigzag32(body, &mut c)?;
                let radius_blocks = read_uvarint(body, &mut c).unwrap_or(96);
                Ok(Some(WorldEvent::BedrockChunkPublisher {
                    x,
                    y,
                    z,
                    radius_blocks,
                }))
            }
            0x8A => {
                // Bedrock Emote: runtime_id (UVarLong), emote_id (String)
                let rid = read_uvarlong(body, &mut c)? as i32;
                let emote_id = read_mcbe_string(body, &mut c).unwrap_or_default();
                Ok(Some(WorldEvent::BedrockEmote {
                    entity_id: rid,
                    emote_id,
                }))
            }
            0xBA => {
                // Bedrock ToastRequest: title (String), content (String) -> OreUI emerald banner
                let title =
                    crate::text_component::strip_legacy_codes(&read_mcbe_string(body, &mut c)?);
                let content = crate::text_component::strip_legacy_codes(
                    &read_mcbe_string(body, &mut c).unwrap_or_default(),
                );
                Ok(Some(WorldEvent::BedrockToast { title, content }))
            }
            0x58 => {
                // SetTitle: action (ZigZag), text (String)
                let action = read_zigzag32(body, &mut c)?;
                let text =
                    crate::text_component::strip_legacy_codes(&read_mcbe_string(body, &mut c)?);
                match action {
                    2 => Ok(Some(WorldEvent::TitleText {
                        text,
                        component: None,
                    })),
                    3 => Ok(Some(WorldEvent::SubtitleText {
                        text,
                        component: None,
                    })),
                    4 => Ok(Some(WorldEvent::ActionBarText {
                        text,
                        component: None,
                    })),
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// Send Bedrock `MovePlayer (0x13)` position/rotation update.
    pub async fn send_move_player(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(48);
        write_uvarint(&mut pkt, 0x13);
        write_uvarlong(&mut pkt, self.runtime_entity_id);
        pkt.extend_from_slice(&(x as f32).to_le_bytes());
        pkt.extend_from_slice(&((y + 1.62) as f32).to_le_bytes());
        pkt.extend_from_slice(&(z as f32).to_le_bytes());
        pkt.extend_from_slice(&pitch.to_le_bytes());
        pkt.extend_from_slice(&yaw.to_le_bytes());
        pkt.extend_from_slice(&yaw.to_le_bytes()); // head_yaw
        pkt.push(0); // mode = Normal
        pkt.push(u8::from(on_ground));
        write_uvarlong(&mut pkt, 0); // riding_runtime_id
        write_uvarlong(&mut pkt, 0); // tick
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `Text (0x09)` chat message.
    pub async fn send_chat_message(&mut self, username: &str, msg: &str) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(msg.len() + username.len() + 24);
        write_uvarint(&mut pkt, 0x09);
        pkt.push(1); // Type = Chat
        pkt.push(0); // needs_translation = false
        write_mcbe_string(&mut pkt, username);
        write_mcbe_string(&mut pkt, msg);
        write_mcbe_string(&mut pkt, ""); // xuid
        write_mcbe_string(&mut pkt, ""); // platform_chat_id
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `PlayerHotbar (0x30)` selected slot change.
    pub async fn send_player_hotbar(&mut self, slot: u8) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(8);
        write_uvarint(&mut pkt, 0x30);
        write_uvarint(&mut pkt, slot.min(8) as u32);
        pkt.push(0); // window_id = Inventory
        pkt.push(1); // select_hotbar_slot = true
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `ContainerClose (0x2F)` client acknowledgement.
    pub async fn send_container_close(&mut self, window_id: u8) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(6);
        write_uvarint(&mut pkt, 0x2F);
        pkt.push(window_id);
        pkt.push(0); // container_type
        pkt.push(0); // server_initiated = false
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `PlayerAction (0x24)` (e.g., StartBreak=0, StopBreak=2, StartSprint=9, StopSprint=10, StartSneak=11, StopSneak=12, StartGlide=15, StopGlide=16).
    pub async fn send_player_action(
        &mut self,
        action: i32,
        x: i32,
        y: i32,
        z: i32,
        face: i32,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(32);
        write_uvarint(&mut pkt, 0x24);
        write_uvarlong(&mut pkt, self.runtime_entity_id);
        write_zigzag32(&mut pkt, action);
        write_zigzag32(&mut pkt, x);
        write_uvarint(&mut pkt, y.max(0) as u32);
        write_zigzag32(&mut pkt, z);
        write_zigzag32(&mut pkt, x);
        write_uvarint(&mut pkt, y.max(0) as u32);
        write_zigzag32(&mut pkt, z);
        write_zigzag32(&mut pkt, face);
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `Respawn (0x2D)` client ready request.
    pub async fn send_respawn(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(24);
        write_uvarint(&mut pkt, 0x2D);
        pkt.extend_from_slice(&0.0f32.to_le_bytes());
        pkt.extend_from_slice(&0.0f32.to_le_bytes());
        pkt.extend_from_slice(&0.0f32.to_le_bytes());
        pkt.push(2); // ClientReadyToSpawn
        write_uvarlong(&mut pkt, self.runtime_entity_id);
        self.send_game_packet(&pkt).await
    }

    /// Send modern Bedrock `PlayerAuthInput (0x90)` server-authoritative movement packet (BDS/Dragonfly/Geyser).
    pub async fn send_player_auth_input(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        input_flags: u64,
    ) -> Result<(), ProtoError> {
        self.auth_tick = self.auth_tick.wrapping_add(1);
        let mut pkt = Vec::with_capacity(72);
        write_uvarint(&mut pkt, 0x90);
        pkt.extend_from_slice(&pitch.to_le_bytes());
        pkt.extend_from_slice(&yaw.to_le_bytes());
        pkt.extend_from_slice(&(x as f32).to_le_bytes());
        pkt.extend_from_slice(&((y + 1.62) as f32).to_le_bytes());
        pkt.extend_from_slice(&(z as f32).to_le_bytes());
        pkt.extend_from_slice(&0.0f32.to_le_bytes()); // move_vec_x
        pkt.extend_from_slice(&0.0f32.to_le_bytes()); // move_vec_z
        pkt.extend_from_slice(&yaw.to_le_bytes()); // head_yaw
        write_uvarlong(&mut pkt, input_flags); // input_data bitset
        write_uvarint(&mut pkt, 1); // input_mode = Mouse
        write_uvarint(&mut pkt, 0); // play_mode = Normal
        write_uvarint(&mut pkt, 0); // interaction_model = Touch/Crosshair
        write_uvarlong(&mut pkt, self.auth_tick); // tick
        pkt.extend_from_slice(&0.0f32.to_le_bytes()); // delta_x
        pkt.extend_from_slice(&0.0f32.to_le_bytes()); // delta_y
        pkt.extend_from_slice(&0.0f32.to_le_bytes()); // delta_z
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `ModalFormResponse (0x65)` replying to a server form (`form_id`, JSON string or `"null"`).
    pub async fn send_modal_form_response(
        &mut self,
        form_id: u32,
        json_data: &str,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(json_data.len() + 12);
        write_uvarint(&mut pkt, 0x65);
        write_uvarint(&mut pkt, form_id);
        if json_data == "null" {
            pkt.push(0); // has_response = false
            pkt.push(1); // has_cancel_reason = true
            pkt.push(0); // UserClosed
        } else {
            pkt.push(1); // has_response = true
            write_mcbe_string(&mut pkt, json_data);
            pkt.push(0); // has_cancel_reason = false
        }
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `ItemStackRequest (0x93)` for moving items between inventory/container slots.
    pub async fn send_item_stack_request(
        &mut self,
        req_id: i32,
        src_slot: u8,
        dst_slot: u8,
        count: u8,
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(24);
        write_uvarint(&mut pkt, 0x93);
        write_uvarint(&mut pkt, 1); // 1 request
        write_zigzag32(&mut pkt, req_id);
        write_uvarint(&mut pkt, 1); // 1 action
        pkt.push(1); // Action::Place
        pkt.push(count);
        pkt.push(28); // Container::Inventory
        pkt.push(src_slot);
        write_zigzag32(&mut pkt, 0); // stack_net_id
        pkt.push(28); // Container::Inventory
        pkt.push(dst_slot);
        write_zigzag32(&mut pkt, 0);
        write_uvarint(&mut pkt, 0); // filter_strings
        pkt.push(0); // filter_cause
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `SubChunkRequest (0xAF)` to stream subchunks on demand (BDS / Geyser).
    pub async fn send_subchunk_request(
        &mut self,
        dimension: i32,
        base_cx: i32,
        base_cy: i32,
        base_cz: i32,
        offsets: &[(i8, i8, i8)],
    ) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(24 + offsets.len() * 3);
        write_uvarint(&mut pkt, 0xAF);
        write_zigzag32(&mut pkt, dimension);
        write_zigzag32(&mut pkt, base_cx);
        write_zigzag32(&mut pkt, base_cy);
        write_zigzag32(&mut pkt, base_cz);
        pkt.extend_from_slice(&(offsets.len() as u32).to_le_bytes());
        for &(dx, dy, dz) in offsets {
            pkt.push(dx as u8);
            pkt.push(dy as u8);
            pkt.push(dz as u8);
        }
        self.send_game_packet(&pkt).await
    }

    /// Send RakNet `NACK (0xA0)` for a missing UDP datagram sequence range.
    pub async fn send_nack(&self, start_seq: u32, end_seq: u32) -> Result<(), ProtoError> {
        let frame = crate::raknet_split::build_raknet_nack(start_seq, end_seq);
        self.sock
            .send(&frame)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        Ok(())
    }

    /// Send Bedrock `Emote (0x8A)` gesture broadcast.
    pub async fn send_emote(&mut self, emote_id: &str) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(emote_id.len() + 24);
        write_uvarint(&mut pkt, 0x8A);
        write_uvarlong(&mut pkt, self.runtime_entity_id);
        write_mcbe_string(&mut pkt, emote_id);
        write_mcbe_string(&mut pkt, ""); // xuid
        write_mcbe_string(&mut pkt, ""); // platform_id
        pkt.push(0); // flags
        self.send_game_packet(&pkt).await
    }

    /// Send Bedrock `Animate (0x2C)` arm swing.
    pub async fn send_swing(&mut self) -> Result<(), ProtoError> {
        let mut pkt = Vec::with_capacity(12);
        write_uvarint(&mut pkt, 0x2C);
        write_zigzag32(&mut pkt, 1); // SwingArm
        write_uvarlong(&mut pkt, self.runtime_entity_id);
        self.send_game_packet(&pkt).await
    }
}

/// Build an unsigned offline-mode MCBE `Login (0x01)` packet for local/offline Bedrock servers.
fn build_offline_bedrock_login(protocol_version: i32, username: &str) -> Vec<u8> {
    let chain_json = format!(
        r#"{{"chain":["eyJhbGciOiJub25lIn0.{{\"extraData\":{{\"displayName\":\"{username}\",\"identity\":\"00000000-0000-3000-8000-000000000001\",\"XUID\":\"\"}}}}."]}}"#
    );
    let client_jwt = format!(
        r#"eyJhbGciOiJub25lIn0.{{"GameVersion":"{BEDROCK_LATEST_VERSION}","CurrentInputMode":1,"DeviceModel":"RustCraft","DeviceOS":7,"LanguageCode":"en_US"}}."#
    );
    let mut inner = Vec::with_capacity(chain_json.len() + client_jwt.len() + 16);
    inner.extend_from_slice(&(chain_json.len() as u32).to_le_bytes());
    inner.extend_from_slice(chain_json.as_bytes());
    inner.extend_from_slice(&(client_jwt.len() as u32).to_le_bytes());
    inner.extend_from_slice(client_jwt.as_bytes());

    let mut pkt = Vec::with_capacity(inner.len() + 16);
    write_uvarint(&mut pkt, 0x01);
    pkt.extend_from_slice(&protocol_version.to_be_bytes());
    write_uvarint(&mut pkt, inner.len() as u32);
    pkt.extend_from_slice(&inner);
    pkt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bedrock_2671_unconnected_pong_string() {
        let raw = "MCPE;§bRustCraft Bedrock;2259;26.71;5;20;13253860892328930865;Deep Freeze;Survival;1;19132;19133;";
        let info = parse_bedrock_pong_string(raw).unwrap();
        assert_eq!(info.edition, "MCPE");
        assert_eq!(info.motd, "RustCraft Bedrock");
        assert_eq!(info.protocol_version, 2259);
        assert_eq!(info.version_name, "26.71");
        assert_eq!((info.online_players, info.max_players), (5, 20));
        assert_eq!(info.gamemode, "Survival");
    }

    #[test]
    fn zigzag_varint_roundtrip_negative_coords() {
        for v in [0, 1, -1, 64, -64, 123456, -987654] {
            let mut buf = Vec::new();
            write_zigzag32(&mut buf, v);
            let mut c = 0;
            assert_eq!(read_zigzag32(&buf, &mut c).unwrap(), v);
        }
    }

    #[test]
    fn zigzag64_roundtrip_entity_ids() {
        for v in [0i64, 1, -1, 42, -42, 123_456_789_012, -987_654_321_098] {
            let mut buf = Vec::new();
            write_zigzag64(&mut buf, v);
            let mut c = 0;
            assert_eq!(read_zigzag64(&buf, &mut c).unwrap(), v);
        }
    }

    #[test]
    fn parses_bds_12671_nethernet_join_json() {
        let json = r#"{"name":"RustCraft BDS 26.71","protocol":2259,"version":"1.26.71","level":"Bedrock level","players":0,"maxPlayers":10,"gameType":0}"#;
        let info = parse_nethernet_join_json(json).unwrap();
        assert_eq!(info.edition, "MCPE-NetherNet");
        assert_eq!(info.motd, "RustCraft BDS 26.71");
        assert_eq!(info.protocol_version, 2259);
        assert_eq!(info.version_name, "1.26.71");
        assert_eq!((info.online_players, info.max_players), (0, 10));
        assert_eq!(info.sub_motd, "Bedrock level");
        assert_eq!(info.gamemode, "Survival");
    }
}
