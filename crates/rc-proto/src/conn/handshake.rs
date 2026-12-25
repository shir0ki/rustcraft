//! TCP handshake, login start, offline UUID generation, and disconnect diagnostics.

use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use crate::{HandshakeIntent, HandshakePacket, ProtoError, write_string, write_varint};

use super::{ChatSessionState, ConnState, VanillaClientConn};

/// Structured disconnect classification for clear player-facing diagnostics.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DisconnectKind {
    DnsOrSrvFailed,
    TcpTimeoutOrRefused,
    ProtocolMismatch,
    SessionVerificationFailed,
    ServerKick,
    DecodeError,
    IoOther,
}

/// Classify a [`ProtoError`] into a structured [`DisconnectKind`] and user-readable message.
pub fn classify_disconnect_error(err: &ProtoError, target: &str) -> (DisconnectKind, String) {
    match err {
        ProtoError::UnexpectedEof
        | ProtoError::VarIntTooLong
        | ProtoError::InvalidUtf8
        | ProtoError::StringTooLong { .. }
        | ProtoError::Compression(_) => (
            DisconnectKind::DecodeError,
            format!("协议解码异常 ({target}): {err}"),
        ),
        ProtoError::Io(raw) => {
            let lower = raw.to_ascii_lowercase();
            if lower.contains("failed to lookup address")
                || lower.contains("nodename nor servname")
                || lower.contains("no such host")
                || lower.contains("name or service not known")
                || lower.contains("dns")
                || lower.contains("srv")
            {
                (
                    DisconnectKind::DnsOrSrvFailed,
                    format!("DNS/SRV 解析失败 ({target}): {raw}"),
                )
            } else if lower.contains("timed out")
                || lower.contains("timeout")
                || lower.contains("connection refused")
                || lower.contains("os error 111")
                || lower.contains("os error 10061")
                || lower.contains("network is unreachable")
                || lower.contains("host is unreachable")
            {
                (
                    DisconnectKind::TcpTimeoutOrRefused,
                    format!("TCP 连接超时或被拒绝 ({target}): {raw}"),
                )
            } else if lower.contains("outdated_client")
                || lower.contains("outdated client")
                || lower.contains("outdated_server")
                || lower.contains("outdated server")
                || lower.contains("incompatible")
                || lower.contains("protocol mismatch")
                || lower.contains("unsupported protocol")
            {
                (
                    DisconnectKind::ProtocolMismatch,
                    format!("协议版本不匹配（期望 Java 26.4.1 / Protocol 779）: {raw}"),
                )
            } else if lower.contains("sessionserver")
                || lower.contains("online-mode server requires")
                || lower.contains("invalid_session")
                || lower.contains("invalid session")
                || lower.contains("failed to verify username")
                || lower.contains("unverified_username")
                || lower.contains("authentication servers are down")
                || lower.contains("missing profile public key")
                || lower.contains("expired_public_key")
            {
                (
                    DisconnectKind::SessionVerificationFailed,
                    format!("正版 Session 校验失败: {raw}"),
                )
            } else if let Some(reason) = raw
                .strip_prefix("disconnected during login: ")
                .or_else(|| raw.strip_prefix("disconnected during config: "))
                .or_else(|| raw.strip_prefix("server disconnected: "))
            {
                (
                    DisconnectKind::ServerKick,
                    format!("服务端主动断开连接: {reason}"),
                )
            } else {
                (
                    DisconnectKind::IoOther,
                    format!("网络连接中断 ({target}): {raw}"),
                )
            }
        }
    }
}

/// Format a [`ProtoError`] into a concise diagnostic string suitable for disconnect modals.
pub fn format_disconnect_diagnostic(err: &ProtoError, target: &str) -> String {
    classify_disconnect_error(err, target).1
}

/// Best-effort conversion of a JSON Login Disconnect text component into readable plain text.
pub(super) fn extract_login_disconnect_text(raw_json: &str) -> String {
    let trimmed = raw_json.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') || trimmed.starts_with('"') {
        if let Ok(comp) = crate::text_component::parse_text_component_json(trimmed) {
            let spans = crate::text_component::flatten_text_component(&comp, &|_| None);
            let plain = crate::text_component::spans_plain_text(&spans);
            if !plain.trim().is_empty() {
                return plain;
            }
        }
    }
    trimmed.to_owned()
}

/// Pure-Rust MD5 (RFC 1321) used exclusively for Vanilla Minecraft offline-mode UUID v3.
fn md5_digest(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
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

fn parse_uuid_hex_bytes(uuid: &str) -> Option<[u8; 16]> {
    let clean: String = uuid.chars().filter(|c| *c != '-').collect();
    if clean.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

impl VanillaClientConn {
    pub async fn connect_offline(
        host: &str,
        port: u16,
        protocol_version: i32,
        username: &str,
        timeout: Duration,
    ) -> Result<Self, ProtoError> {
        Self::connect_with_session(host, port, protocol_version, username, None, timeout).await
    }

    pub async fn connect_with_session(
        host: &str,
        port: u16,
        protocol_version: i32,
        username: &str,
        mojang_session: Option<crate::mojang_auth::MojangSessionConfig>,
        timeout: Duration,
    ) -> Result<Self, ProtoError> {
        Self::connect_with_session_and_intent(
            host,
            port,
            protocol_version,
            username,
            mojang_session,
            HandshakeIntent::Login,
            timeout,
        )
        .await
    }

    /// Connect with an explicit Handshake intent (`Login = 2` or `Transfer = 3` for cross-server transfers).
    pub async fn connect_with_session_and_intent(
        host: &str,
        port: u16,
        protocol_version: i32,
        username: &str,
        mojang_session: Option<crate::mojang_auth::MojangSessionConfig>,
        intent: HandshakeIntent,
        timeout: Duration,
    ) -> Result<Self, ProtoError> {
        let stream = tokio::time::timeout(timeout, TcpStream::connect((host, port)))
            .await
            .map_err(|_| ProtoError::Io("connection timed out".to_owned()))?
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        let _ = stream.set_nodelay(true);

        let login_uuid = mojang_session
            .as_ref()
            .and_then(|s| parse_uuid_hex_bytes(&s.profile_uuid))
            .unwrap_or_else(|| offline_uuid_bytes(username));

        let chat_session = mojang_session
            .as_ref()
            .and_then(|s| s.chat_cert.as_ref())
            .and_then(|cert| ChatSessionState::from_mojang_session(login_uuid, cert));

        let mut conn = Self {
            rx_buf: Vec::with_capacity(8192),
            rx_pos: 0,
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
            mojang_session,
            chat_session,
        };

        // 1. Handshake (Login=2 or Transfer=3 intent)
        let hs = HandshakePacket {
            protocol_version,
            server_address: host.to_owned(),
            server_port: port,
            intent,
        };
        conn.stream
            .write_all(&hs.encode_framed())
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;

        // 2. Login Start (packet ID 0x00 in Login state)
        let mut login = Vec::with_capacity(username.len() + 20);
        write_varint(&mut login, 0x00);
        write_string(&mut login, username);
        login.extend_from_slice(&login_uuid);
        conn.send_raw(&login).await?;

        Ok(conn)
    }
}
