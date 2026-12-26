//! Pure-Rust Minecraft: Bedrock Edition NetherNet (WebRTC + HTTP Signaling) client transport
//! for official Mojang BDS `1.26.50+` / `1.26.71.1` (Protocol `2259`).
//!
//! Flow:
//! 1. Full-ICE WebRTC `RTCPeerConnection` with `ReliableDataChannel` & `UnreliableDataChannel`.
//! 2. `POST http://<host>:<port>/v1/join/<network_id>` (`Content-Type: application/sdp`).
//! 3. Strip `a=identity:` attribute from SDP answer, set remote description, establish DTLS+SCTP.
//! 4. Exchange MCBE game packets over `ReliableDataChannel` with NetherNet 1-byte fragmentation framing.

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use webrtc::api::APIBuilder;
use webrtc::data_channel::RTCDataChannel;
use webrtc::data_channel::data_channel_init::RTCDataChannelInit;
use webrtc::peer_connection::RTCPeerConnection;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;

use crate::ProtoError;
use crate::bedrock::{read_uvarint, write_uvarint};

/// Maximum payload per NetherNet DataChannel fragment (excluding 1-byte header).
const NETHERNET_MAX_FRAGMENT: usize = 10_000;

/// Active NetherNet (WebRTC DTLS+SCTP) Bedrock client connection.
pub struct NetherNetClientConn {
    peer: Arc<RTCPeerConnection>,
    reliable: Arc<webrtc::data::data_channel::DataChannel>,
    _unreliable: Arc<RTCDataChannel>,
    rx: mpsc::Receiver<Vec<u8>>,
    protocol_version: i32,
    pub compression_enabled: bool,
    pub compression_algo: u8, // 0x00 = raw deflate, 0xFF = none
    pub use_fe_prefix: bool,
    pub runtime_entity_id: u64,
    pub auth_tick: u64,
    reassembly: Vec<u8>,
    expected_remaining: Option<u8>,
}

fn gen_network_id() -> u64 {
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678_9ABC_DEF0);
    ns ^ 0x5255_5354_4352_4146
}

// Remove `a=identity:...` lines from an SDP document before passing it to `webrtc-rs`.

/// Build and inject a self-signed ES384 `a=identity:` attribute (RFC 8827 §5 / Mojang NetherNet)
/// into the client's SDP offer so `online-mode=false` BDS 1.26.60+ accepts the signaling handshake.
pub fn inject_offline_sdp_identity(
    sdp: &str,
    username: &str,
    signing_key: &p384::ecdsa::SigningKey,
) -> Result<String, ProtoError> {
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use p384::ecdsa::Signature;
    use p384::ecdsa::signature::Signer;
    use p384::pkcs8::EncodePublicKey;

    let mut fingerprints = Vec::new();
    for line in sdp.lines() {
        if let Some(rest) = line.strip_prefix("a=fingerprint:") {
            let mut parts = rest.trim().splitn(2, ' ');
            if let (Some(alg), Some(dig)) = (parts.next(), parts.next()) {
                fingerprints.push(format!(
                    r#"{{"algorithm":"{}","digest":"{}"}}"#,
                    alg.to_ascii_lowercase(),
                    dig.trim()
                ));
            }
        }
    }
    if fingerprints.is_empty() {
        return Err(ProtoError::Io(
            "local SDP offer has no a=fingerprint line".to_owned(),
        ));
    }

    let spki_der = signing_key
        .verifying_key()
        .to_public_key_der()
        .map_err(|e| ProtoError::Io(format!("P-384 SPKI encode failed: {e}")))?;
    let cpk = STANDARD.encode(spki_der.as_bytes());

    let sign_es384 = |input: &[u8]| -> String {
        let sig: Signature = signing_key.sign(input);
        URL_SAFE_NO_PAD.encode(sig.to_bytes())
    };

    // 1. Self-signed JWT carrying cpk
    let jwt_hdr = URL_SAFE_NO_PAD.encode(br#"{"alg":"ES384","typ":"JWT"}"#);
    let jwt_pay = URL_SAFE_NO_PAD.encode(
        format!(
            r#"{{"cpk":"{cpk}","xname":"{username}","xid":"","mid":"00000000-0000-3000-8000-000000000001"}}"#
        )
        .as_bytes(),
    );
    let jwt_sig = sign_es384(format!("{jwt_hdr}.{jwt_pay}").as_bytes());
    let token_jwt = format!("{jwt_hdr}.{jwt_pay}.{jwt_sig}");

    // 2. Detached JWS over canonical fingerprint JSON
    let canon_fp = format!(r#"{{"fingerprint":[{}]}}"#, fingerprints.join(","));
    let jws_hdr = URL_SAFE_NO_PAD.encode(br#"{"alg":"ES384"}"#);
    let jws_pay = URL_SAFE_NO_PAD.encode(canon_fp.as_bytes());
    let jws_sig = sign_es384(format!("{jws_hdr}.{jws_pay}").as_bytes());
    let detached_jws = format!("{jws_hdr}..{jws_sig}");

    let assertion = format!(r#"{{"token":"{token_jwt}","fingerprints":"{detached_jws}"}}"#);
    let escaped_assertion = assertion.replace("\\", "\\\\").replace("\"", "\\\"");
    let envelope = format!(
        r#"{{"idp":{{"domain":"authorization.franchise.minecraft-services.net","protocol":"default"}},"assertion":"{escaped_assertion}"}}"#
    );
    let identity_b64 = STANDARD.encode(envelope.as_bytes());

    // Insert session-level a=identity right before the first m= line
    let mut out = String::with_capacity(sdp.len() + identity_b64.len() + 32);
    let mut inserted = false;
    for line in sdp.split("\r\n") {
        if line.is_empty() {
            continue;
        }
        if !inserted && line.starts_with("m=") {
            out.push_str("a=identity:");
            out.push_str(&identity_b64);
            out.push_str("\r\n");
            inserted = true;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    if !inserted {
        out.push_str("a=identity:");
        out.push_str(&identity_b64);
        out.push_str("\r\n");
    }
    Ok(out)
}

pub fn strip_sdp_identity_lines(sdp: &str) -> String {
    let mut out = String::with_capacity(sdp.len());
    for line in sdp.split("\r\n") {
        if line.is_empty() {
            continue;
        }
        if line.starts_with("a=identity:") {
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out
}

/// Perform HTTP `POST /v1/join/{network_id}` with `Content-Type: application/sdp`.
pub async fn http_post_nethernet_sdp(
    host: &str,
    port: u16,
    network_id: u64,
    offer_sdp: &str,
    timeout: Duration,
) -> Result<(u16, String), ProtoError> {
    tokio::time::timeout(timeout, async {
        let mut stream = TcpStream::connect((host, port))
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        let req = format!(
            "POST /v1/join/{network_id} HTTP/1.1\r\n\
             Host: {host}:{port}\r\n\
             Content-Type: application/sdp\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n{}",
            offer_sdp.len(),
            offer_sdp
        );
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        let mut raw = Vec::with_capacity(4096);
        const MAX_HTTP_BODY_BYTES: u64 = 4 * 1024 * 1024;
        stream
            .take(MAX_HTTP_BODY_BYTES + 1)
            .read_to_end(&mut raw)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        if (raw.len() as u64) > MAX_HTTP_BODY_BYTES {
            return Err(ProtoError::Io(
                "NetherNet HTTP response exceeded size cap".to_owned(),
            ));
        }
        let sep_pos = raw.windows(4).position(|w| w == b"\r\n\r\n");
        let (header_bytes, raw_body) = match sep_pos {
            Some(pos) => (&raw[..pos], &raw[pos + 4..]),
            None => (&raw[..], &[][..]),
        };
        let headers_text = String::from_utf8_lossy(header_bytes);
        let status_line = headers_text.lines().next().unwrap_or("");
        let status_code = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        let is_chunked = headers_text
            .to_ascii_lowercase()
            .contains("transfer-encoding: chunked");
        let body_bytes = if is_chunked {
            decode_http_chunked(raw_body)
        } else {
            raw_body.to_vec()
        };
        let body = String::from_utf8_lossy(&body_bytes).into_owned();
        Ok((status_code, body))
    })
    .await
    .map_err(|_| ProtoError::Io("NetherNet HTTP POST /v1/join timed out".to_owned()))?
}

fn decode_http_chunked(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(pos) = rest.windows(2).position(|w| w == b"\r\n") {
        let size_line = &rest[..pos];
        let after = &rest[pos + 2..];
        let size_str = std::str::from_utf8(size_line).unwrap_or("");
        let size_hex = size_str.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        if len == 0 || after.len() < len {
            break;
        }
        out.extend_from_slice(&after[..len]);
        rest = &after[len..];
        if let Some(stripped) = rest.strip_prefix(b"\r\n") {
            rest = stripped;
        }
    }
    out
}

impl NetherNetClientConn {
    /// Connect to a BDS 1.26.50+ server over NetherNet HTTP signaling + WebRTC DataChannels,
    /// then execute MCBE `RequestNetworkSettings (0xC1)` -> `NetworkSettings (0x8F)` -> `Login (0x01)`.
    pub async fn connect_offline(
        host: &str,
        port: u16,
        protocol_version: i32,
        username: &str,
        timeout: Duration,
    ) -> Result<Self, ProtoError> {
        let mut se = webrtc::api::setting_engine::SettingEngine::default();
        se.set_include_loopback_candidate(true);
        se.detach_data_channels();
        let api = APIBuilder::new().with_setting_engine(se).build();
        let peer = Arc::new(
            api.new_peer_connection(RTCConfiguration::default())
                .await
                .map_err(|e| ProtoError::Io(format!("WebRTC peer init failed: {e}")))?,
        );

        let reliable = peer
            .create_data_channel(
                "ReliableDataChannel",
                Some(RTCDataChannelInit {
                    ordered: Some(true),
                    ..Default::default()
                }),
            )
            .await
            .map_err(|e| ProtoError::Io(format!("ReliableDataChannel create failed: {e}")))?;

        let unreliable = peer
            .create_data_channel(
                "UnreliableDataChannel",
                Some(RTCDataChannelInit {
                    ordered: Some(false),
                    max_retransmits: Some(0),
                    ..Default::default()
                }),
            )
            .await
            .map_err(|e| ProtoError::Io(format!("UnreliableDataChannel create failed: {e}")))?;

        let (open_tx, open_rx) =
            tokio::sync::oneshot::channel::<Arc<webrtc::data::data_channel::DataChannel>>();
        let open_tx = Arc::new(tokio::sync::Mutex::new(Some(open_tx)));
        const NETHERNET_RX_QUEUE_CAPACITY: usize = 4096;
        let (tx, rx) = mpsc::channel::<Vec<u8>>(NETHERNET_RX_QUEUE_CAPACITY);
        let reliable_for_open = reliable.clone();
        reliable.on_open(Box::new(move || {
            let reliable_for_open = reliable_for_open.clone();
            let open_tx = open_tx.clone();
            Box::pin(async move {
                match reliable_for_open.detach().await {
                    Ok(raw_dc) => {
                        let reader_dc = raw_dc.clone();
                        tokio::spawn(async move {
                            let mut buf = vec![0u8; 4 * 1024 * 1024];
                            loop {
                                match reader_dc.read(&mut buf).await {
                                    Ok(n) if n > 0 => {
                                        if tx.send(buf[..n].to_vec()).await.is_err() {
                                            break;
                                        }
                                    }
                                    Ok(_) => break,
                                    Err(e) => {
                                        log::warn!("[DC] Detached read ended: {e}");
                                        break;
                                    }
                                }
                            }
                        });
                        if let Some(sender) = open_tx.lock().await.take() {
                            let _ = sender.send(raw_dc);
                        }
                    }
                    Err(e) => {
                        log::warn!("[DC] detach failed: {e}");
                    }
                }
            })
        }));

        let offer = peer
            .create_offer(None)
            .await
            .map_err(|e| ProtoError::Io(format!("WebRTC create_offer failed: {e}")))?;
        let mut gather_complete = peer.gathering_complete_promise().await;
        peer.set_local_description(offer)
            .await
            .map_err(|e| ProtoError::Io(format!("WebRTC set_local_description failed: {e}")))?;
        let _ = tokio::time::timeout(timeout, gather_complete.recv()).await;

        let local_desc = peer
            .local_description()
            .await
            .ok_or_else(|| ProtoError::Io("missing local SDP after ICE gathering".to_owned()))?;

        let net_id = gen_network_id();
        let login_signing_key = p384::ecdsa::SigningKey::random(&mut rand::rngs::OsRng);
        let signed_offer =
            inject_offline_sdp_identity(&local_desc.sdp, username, &login_signing_key)?;
        let (status, answer_body) =
            http_post_nethernet_sdp(host, port, net_id, &signed_offer, timeout).await?;
        if !(200..300).contains(&status) {
            return Err(ProtoError::Io(format!(
                "NetherNet POST /v1/join/{net_id} returned HTTP {status}: {}",
                answer_body.trim()
            )));
        }

        let mut clean_answer = strip_sdp_identity_lines(&answer_body);
        if !clean_answer.contains("a=candidate:") {
            clean_answer.push_str(&format!(
                "a=candidate:1 1 udp 2130706431 {host} {port} typ host\r\n"
            ));
        }
        let remote = RTCSessionDescription::answer(clean_answer)
            .map_err(|e| ProtoError::Io(format!("invalid SDP answer: {e}")))?;
        peer.set_remote_description(remote)
            .await
            .map_err(|e| ProtoError::Io(format!("WebRTC set_remote_description failed: {e}")))?;

        let raw_reliable = tokio::time::timeout(timeout, open_rx)
            .await
            .map_err(|_| {
                ProtoError::Io("timed out waiting for ReliableDataChannel open".to_owned())
            })?
            .map_err(|_| ProtoError::Io("ReliableDataChannel open channel dropped".to_owned()))?;

        let mut conn = Self {
            peer,
            reliable: raw_reliable,
            _unreliable: unreliable,
            rx,
            protocol_version,
            compression_enabled: false,
            compression_algo: 0xFF,
            use_fe_prefix: false,
            runtime_entity_id: 1,
            auth_tick: 0,
            reassembly: Vec::new(),
            expected_remaining: None,
        };

        // Send RequestNetworkSettings (0xC1)
        let mut req_ns = Vec::with_capacity(6);
        write_uvarint(&mut req_ns, 0xC1);
        req_ns.extend_from_slice(&protocol_version.to_be_bytes());
        conn.send_game_packet(&req_ns).await?;

        // Wait for NetworkSettings (0x8F)
        let deadline = tokio::time::Instant::now() + timeout;
        let mut got_ns = false;
        while tokio::time::Instant::now() < deadline {
            let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(rem, conn.recv_game_packets()).await {
                Ok(Ok(packets)) => {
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
                Ok(Err(e)) => return Err(e),
                Err(_) => break,
            }
        }
        if !got_ns {
            return Err(ProtoError::Io(
                "timed out waiting for MCBE NetworkSettings (0x8F) over NetherNet".to_owned(),
            ));
        }

        // Send Offline Login (0x01)
        let login_pkt = build_offline_login_packet(protocol_version, username, &login_signing_key);
        conn.send_game_packet(&login_pkt).await?;

        Ok(conn)
    }

    pub fn protocol_version(&self) -> i32 {
        self.protocol_version
    }

    /// Send a raw reassembled NetherNet message with 1-byte fragmentation framing over `ReliableDataChannel`.
    pub async fn send_nethernet_message(&mut self, payload: &[u8]) -> Result<(), ProtoError> {
        let chunks: Vec<&[u8]> = if payload.is_empty() {
            vec![&[]]
        } else {
            payload.chunks(NETHERNET_MAX_FRAGMENT).collect()
        };
        let total = chunks.len();
        if total > 256 {
            return Err(ProtoError::Io(
                "NetherNet message exceeds 256 fragments".into(),
            ));
        }
        for (i, chunk) in chunks.into_iter().enumerate() {
            let remaining = (total - 1 - i) as u8;
            let mut framed = Vec::with_capacity(1 + chunk.len());
            framed.push(remaining);
            framed.extend_from_slice(chunk);
            self.reliable
                .write(&Bytes::from(framed))
                .await
                .map_err(|e| ProtoError::Io(format!("ReliableDataChannel send failed: {e}")))?;
        }
        Ok(())
    }

    /// Receive the next complete reassembled NetherNet message from `ReliableDataChannel`.
    pub async fn recv_nethernet_message(&mut self) -> Result<Vec<u8>, ProtoError> {
        const MAX_REASSEMBLY_BYTES: usize = NETHERNET_MAX_FRAGMENT * 256;
        loop {
            let seg =
                self.rx.recv().await.ok_or_else(|| {
                    ProtoError::Io("NetherNet ReliableDataChannel closed".to_owned())
                })?;
            if seg.is_empty() {
                continue;
            }
            let remaining = seg[0];
            if let Some(expected) = self.expected_remaining {
                if remaining != expected {
                    self.reassembly.clear();
                    self.expected_remaining = None;
                    return Err(ProtoError::Io(format!(
                        "NetherNet out-of-order fragment: expected remaining={expected}, got {remaining}"
                    )));
                }
            }
            let chunk = &seg[1..];
            if self.reassembly.len().saturating_add(chunk.len()) > MAX_REASSEMBLY_BYTES {
                self.reassembly.clear();
                self.expected_remaining = None;
                return Err(ProtoError::Io(
                    "NetherNet reassembly buffer exceeded max message size".to_owned(),
                ));
            }
            self.reassembly.extend_from_slice(chunk);
            if remaining == 0 {
                self.expected_remaining = None;
                return Ok(std::mem::take(&mut self.reassembly));
            }
            self.expected_remaining = Some(remaining - 1);
        }
    }

    /// Frame and send a single MCBE game packet over NetherNet.
    pub async fn send_game_packet(&mut self, game_payload: &[u8]) -> Result<(), ProtoError> {
        let mut batch = Vec::with_capacity(game_payload.len() + 8);
        write_uvarint(&mut batch, game_payload.len() as u32);
        batch.extend_from_slice(game_payload);

        let mut wrapped = Vec::with_capacity(batch.len() + 4);
        if self.use_fe_prefix {
            wrapped.push(0xFE);
        }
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
        self.send_nethernet_message(&wrapped).await
    }

    /// Receive and decode the next batch of MCBE game packets `(packet_id, body)` over NetherNet.
    pub async fn recv_game_packets(&mut self) -> Result<Vec<(u32, Vec<u8>)>, ProtoError> {
        let msg = self.recv_nethernet_message().await?;
        if msg.is_empty() {
            return Ok(Vec::new());
        }
        // Handle both 0xFE-prefixed and non-prefixed batches seamlessly
        let body = if msg[0] == 0xFE { &msg[1..] } else { &msg[..] };
        if body.is_empty() {
            return Ok(Vec::new());
        }

        let raw_batch = if self.compression_enabled {
            let algo = body[0];
            let data = &body[1..];
            if algo == 0x00 {
                const MAX_DECOMPRESSED_LEN: usize = 16 * 1024 * 1024;
                let mut dec = DeflateDecoder::new(data).take((MAX_DECOMPRESSED_LEN + 1) as u64);
                let mut decompressed = Vec::new();
                if dec.read_to_end(&mut decompressed).is_err()
                    || decompressed.len() > MAX_DECOMPRESSED_LEN
                {
                    return Ok(Vec::new());
                }
                decompressed
            } else {
                data.to_vec()
            }
        } else {
            body.to_vec()
        };

        let mut out = Vec::new();
        let mut c = 0usize;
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
        Ok(out)
    }

    /// Close the underlying WebRTC PeerConnection cleanly.
    pub async fn close(&self) {
        let _ = self.peer.close().await;
    }
}

/// Summary of a completed NetherNet BDS `1.26.50+` join sequence (`StartGame` + `PLAYER_SPAWN`).
#[derive(Debug, Clone)]
pub struct NetherNetJoinInfo {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub player_gamemode: i32,
    pub spawn_pos: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub world_seed: i64,
    pub dimension: i32,
    pub chunks_received: usize,
    pub inventory_packets: usize,
    pub health: Option<f32>,
    pub hunger: Option<f32>,
    pub spawned: bool,
}

/// Parsed MCBE `BossEvent (0x4A)` payload.
#[derive(Debug, Clone)]
pub struct BedrockBossEvent {
    pub boss_unique_id: i64,
    pub event_type: u8,
    pub title: String,
    pub health_pct: f32,
}

/// Parsed MCBE `AddActor (0x0D)` header.
#[derive(Debug, Clone)]
pub struct BedrockActorSpawn {
    pub unique_id: i64,
    pub runtime_id: u64,
    pub entity_type: String,
    pub pos: [f32; 3],
}

fn write_uvarint64(buf: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        buf.push(b);
        if v == 0 {
            break;
        }
    }
}

fn read_uvarint64(buf: &[u8], c: &mut usize) -> Option<u64> {
    let mut out = 0u64;
    let mut shift = 0u32;
    for _ in 0..10 {
        let b = *buf.get(*c)?;
        *c += 1;
        out |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(out);
        }
        shift += 7;
    }
    None
}

fn read_zigzag32(buf: &[u8], c: &mut usize) -> Option<i32> {
    let v = read_uvarint(buf, c).ok()?;
    Some(((v >> 1) as i32) ^ -((v & 1) as i32))
}

fn read_zigzag64_opt(buf: &[u8], c: &mut usize) -> Option<i64> {
    let v = read_uvarint64(buf, c)?;
    Some(((v >> 1) as i64) ^ -((v & 1) as i64))
}

fn write_zigzag32(buf: &mut Vec<u8>, v: i32) {
    let zz = ((v << 1) ^ (v >> 31)) as u32;
    write_uvarint(buf, zz);
}

fn write_mcbe_string(buf: &mut Vec<u8>, s: &str) {
    write_uvarint(buf, s.len() as u32);
    buf.extend_from_slice(s.as_bytes());
}

fn read_mcbe_string(buf: &[u8], c: &mut usize) -> Option<String> {
    let len = read_uvarint(buf, c).ok()? as usize;
    let end = c.checked_add(len).filter(|&e| e <= buf.len())?;
    let s = String::from_utf8_lossy(&buf[*c..end]).into_owned();
    *c = end;
    Some(s)
}

fn read_f32_le(buf: &[u8], c: &mut usize) -> Option<f32> {
    if *c + 4 > buf.len() {
        return None;
    }
    let v = f32::from_le_bytes([buf[*c], buf[*c + 1], buf[*c + 2], buf[*c + 3]]);
    *c += 4;
    Some(v)
}

/// Probe `GET http://<host>:<port>/v1/join` to detect if a BDS 1.26.50+ server supports NetherNet HTTP signaling.
pub async fn probe_nethernet_http(host: &str, port: u16, timeout: Duration) -> Option<i32> {
    let res = tokio::time::timeout(timeout, async {
        let mut stream = TcpStream::connect((host, port)).await.ok()?;
        let req =
            format!("GET /v1/join HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.ok()?;
        let mut raw = Vec::with_capacity(512);
        stream.read_to_end(&mut raw).await.ok()?;
        let text = String::from_utf8_lossy(&raw);
        let proto_key = "\"protocol\":";
        let idx = text.find(proto_key)?;
        let rest = &text[idx + proto_key.len()..];
        let digits: String = rest
            .chars()
            .skip_while(|c| c.is_whitespace())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<i32>().ok()
    })
    .await;
    res.ok().flatten()
}

/// Parse `BossEvent (0x4A)` for BDS 1.26.71.
pub fn parse_boss_event(body: &[u8]) -> Option<BedrockBossEvent> {
    let mut c = 0usize;
    let boss_unique_id = read_zigzag64_opt(body, &mut c)?;
    let event_type = *body.get(c)?;
    c += 1;
    let title = read_mcbe_string(body, &mut c).unwrap_or_default();
    let _filtered = read_mcbe_string(body, &mut c).unwrap_or_default();
    let health_pct = read_f32_le(body, &mut c).unwrap_or(0.0);
    Some(BedrockBossEvent {
        boss_unique_id,
        event_type,
        title,
        health_pct,
    })
}

/// Parse `AddActor (0x0D)` header for BDS 1.26.71.
pub fn parse_add_actor(body: &[u8]) -> Option<BedrockActorSpawn> {
    let mut c = 0usize;
    let unique_id = read_zigzag64_opt(body, &mut c)?;
    let runtime_id = read_uvarint64(body, &mut c)?;
    let entity_type = read_mcbe_string(body, &mut c)?;
    let x = read_f32_le(body, &mut c)?;
    let y = read_f32_le(body, &mut c)?;
    let z = read_f32_le(body, &mut c)?;
    Some(BedrockActorSpawn {
        unique_id,
        runtime_id,
        entity_type,
        pos: [x, y, z],
    })
}

/// Extract `(runtime_eid, health, hunger)` from `UpdateAttributes (0x1D)` if present.
pub fn parse_update_attributes_vitals(body: &[u8]) -> Option<(u64, Option<f32>, Option<f32>)> {
    let mut c = 0usize;
    let runtime_id = read_uvarint64(body, &mut c)?;
    let count = read_uvarint(body, &mut c).ok()? as usize;
    let mut health = None;
    let mut hunger = None;
    for _ in 0..count.min(64) {
        let _min = read_f32_le(body, &mut c)?;
        let _max = read_f32_le(body, &mut c)?;
        let current = read_f32_le(body, &mut c)?;
        let _default_min = read_f32_le(body, &mut c)?;
        let _default_max = read_f32_le(body, &mut c)?;
        let _default = read_f32_le(body, &mut c)?;
        let name = read_mcbe_string(body, &mut c)?;
        let mod_count = read_uvarint(body, &mut c).ok()? as usize;
        for _ in 0..mod_count.min(16) {
            let _id = read_mcbe_string(body, &mut c)?;
            let _mname = read_mcbe_string(body, &mut c)?;
            let _amount = read_f32_le(body, &mut c)?;
            c = c.checked_add(9)?; // i32 op + i32 operand + bool serializable
        }
        if name == "minecraft:health" {
            health = Some(current);
        } else if name == "minecraft:player.hunger" {
            hunger = Some(current);
        }
    }
    Some((runtime_id, health, hunger))
}

/// Extract `(runtime_eid, health, hunger, server_tick)` from `UpdateAttributes (0x1D)`.
#[allow(clippy::type_complexity)]
pub fn parse_update_attributes_vitals_with_tick(
    body: &[u8],
) -> Option<(u64, Option<f32>, Option<f32>, Option<u64>)> {
    let mut c = 0usize;
    let runtime_id = read_uvarint64(body, &mut c)?;
    let count = read_uvarint(body, &mut c).ok()? as usize;
    let mut health = None;
    let mut hunger = None;
    for _ in 0..count.min(64) {
        let _min = read_f32_le(body, &mut c)?;
        let _max = read_f32_le(body, &mut c)?;
        let current = read_f32_le(body, &mut c)?;
        let _default_min = read_f32_le(body, &mut c)?;
        let _default_max = read_f32_le(body, &mut c)?;
        let _default = read_f32_le(body, &mut c)?;
        let name = read_mcbe_string(body, &mut c)?;
        let mod_count = read_uvarint(body, &mut c).ok()? as usize;
        for _ in 0..mod_count.min(16) {
            let _id = read_mcbe_string(body, &mut c)?;
            let _mname = read_mcbe_string(body, &mut c)?;
            let _amount = read_f32_le(body, &mut c)?;
            c = c.checked_add(9)?;
        }
        if name == "minecraft:health" {
            health = Some(current);
        } else if name == "minecraft:player.hunger" {
            hunger = Some(current);
        }
    }
    let tick = read_uvarint64(body, &mut c);
    Some((runtime_id, health, hunger, tick))
}

impl NetherNetClientConn {
    /// Complete the BDS `1.26.71` join handshake (`0x03 -> 0x04`, `0x06/0x07 -> 0x08`, `0x0B StartGame`,
    /// `0x45 RequestChunkRadius`, `0x02 PlayStatus(3)` -> `0x71 SetLocalPlayerAsInitialized`).
    pub async fn complete_join(
        &mut self,
        chunk_radius: i32,
        timeout: Duration,
    ) -> Result<NetherNetJoinInfo, ProtoError> {
        let deadline = tokio::time::Instant::now() + timeout;
        let mut info = NetherNetJoinInfo {
            entity_unique_id: 0,
            entity_runtime_id: 1,
            player_gamemode: 0,
            spawn_pos: [0.0, 64.0, 0.0],
            pitch: 0.0,
            yaw: 0.0,
            world_seed: 0,
            dimension: 0,
            chunks_received: 0,
            inventory_packets: 0,
            health: None,
            hunger: None,
            spawned: false,
        };
        let mut got_start_game = false;

        while tokio::time::Instant::now() < deadline {
            let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
            let packets = match tokio::time::timeout(rem, self.recv_game_packets()).await {
                Ok(Ok(p)) => p,
                Ok(Err(e)) => return Err(e),
                Err(_) => break,
            };
            for (pid, body) in packets {
                match pid {
                    0x03 => {
                        let mut resp = Vec::with_capacity(2);
                        write_uvarint(&mut resp, 0x04);
                        self.send_game_packet(&resp).await?;
                    }
                    0x05 => {
                        return Err(ProtoError::Io(format!(
                            "BDS disconnected during join: {:?}",
                            String::from_utf8_lossy(&body)
                        )));
                    }
                    0x06 => {
                        let mut resp = Vec::with_capacity(32);
                        write_uvarint(&mut resp, 0x08);
                        write_uvarint(&mut resp, 2);
                        write_mcbe_string(&mut resp, "downloadingfinished");
                        self.send_game_packet(&resp).await?;
                    }
                    0x07 => {
                        let mut resp = Vec::with_capacity(36);
                        write_uvarint(&mut resp, 0x08);
                        write_uvarint(&mut resp, 3);
                        write_mcbe_string(&mut resp, "resourcepackstackfinished");
                        self.send_game_packet(&resp).await?;
                    }
                    0x0B => {
                        got_start_game = true;
                        let mut c = 0usize;
                        if let Some(uid) = read_zigzag64_opt(&body, &mut c) {
                            info.entity_unique_id = uid;
                        }
                        if let Some(rid) = read_uvarint64(&body, &mut c) {
                            info.entity_runtime_id = rid;
                            self.runtime_entity_id = rid;
                        }
                        if let Some(gm) = read_zigzag32(&body, &mut c) {
                            info.player_gamemode = gm;
                        }
                        if let (Some(x), Some(y), Some(z)) = (
                            read_f32_le(&body, &mut c),
                            read_f32_le(&body, &mut c),
                            read_f32_le(&body, &mut c),
                        ) {
                            info.spawn_pos = [x, y, z];
                        }
                        if let Some(pitch) = read_f32_le(&body, &mut c) {
                            info.pitch = pitch;
                        }
                        if let Some(yaw) = read_f32_le(&body, &mut c) {
                            info.yaw = yaw;
                        }
                        if let Some(arr) = body
                            .get(c..c + 8)
                            .and_then(|s| <[u8; 8]>::try_from(s).ok())
                        {
                            info.world_seed = i64::from_le_bytes(arr);
                            c += 8;
                        }
                        if c + 2 <= body.len() {
                            c += 2; // SpawnBiomeType
                        }
                        let _ = read_mcbe_string(&body, &mut c); // UserDefinedBiomeName
                        if let Some(dim) = read_zigzag32(&body, &mut c) {
                            info.dimension = dim;
                        }
                        // RequestChunkRadius (0x45)
                        let mut rcr = Vec::with_capacity(8);
                        write_uvarint(&mut rcr, 0x45);
                        write_zigzag32(&mut rcr, chunk_radius);
                        rcr.push(chunk_radius.clamp(2, 16) as u8);
                        self.send_game_packet(&rcr).await?;
                    }
                    0x1D => {
                        if let Some((rid, hp, food, tick)) =
                            parse_update_attributes_vitals_with_tick(&body)
                        {
                            if let Some(t) = tick {
                                if t > self.auth_tick {
                                    self.auth_tick = t;
                                }
                            }
                            if rid == info.entity_runtime_id {
                                if hp.is_some() {
                                    info.health = hp;
                                }
                                if food.is_some() {
                                    info.hunger = food;
                                }
                            }
                        }
                    }
                    0x31 => {
                        info.inventory_packets += 1;
                    }
                    0x3A => {
                        info.chunks_received += 1;
                    }
                    0x02 if body.len() >= 4 => {
                        {
                            let status = i32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                            if status == 3 {
                                info.spawned = true;
                                let mut ls1 = Vec::with_capacity(8);
                                write_uvarint(&mut ls1, 0x138);
                                write_zigzag32(&mut ls1, 1);
                                ls1.push(0);
                                let _ = self.send_game_packet(&ls1).await;

                                let mut init = Vec::with_capacity(12);
                                write_uvarint(&mut init, 0x71);
                                write_uvarint64(&mut init, info.entity_runtime_id);
                                self.send_game_packet(&init).await?;

                                let mut ls2 = Vec::with_capacity(8);
                                write_uvarint(&mut ls2, 0x138);
                                write_zigzag32(&mut ls2, 2);
                                ls2.push(0);
                                let _ = self.send_game_packet(&ls2).await;
                                return Ok(info);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if got_start_game {
            Ok(info)
        } else {
            Err(ProtoError::Io(
                "timed out waiting for StartGame / PLAYER_SPAWN".to_owned(),
            ))
        }
    }

    /// Send `PlayerAuthInput (0x90)` formatted for BDS `1.26.71` (protocol `2259`).
    pub async fn send_player_auth_input(
        &mut self,
        pos: [f32; 3],
        yaw: f32,
        pitch: f32,
        move_vec: [f32; 2],
        delta: [f32; 3],
        input_flags: u64,
    ) -> Result<(), ProtoError> {
        self.auth_tick = self.auth_tick.saturating_add(1);
        let mut p = Vec::with_capacity(128);
        write_uvarint(&mut p, 0x90);
        p.extend_from_slice(&pitch.to_le_bytes());
        p.extend_from_slice(&yaw.to_le_bytes());
        for v in pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        for v in move_vec {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.extend_from_slice(&yaw.to_le_bytes()); // HeadYaw
        // InputFlagList (1.26.70+): Varuint32 count followed by Varint32 (zigzag) flag IDs
        let mut flag_ids = Vec::new();
        for bit in 0..64 {
            if (input_flags & (1u64 << bit)) != 0 {
                flag_ids.push(bit);
            }
        }
        write_uvarint(&mut p, flag_ids.len() as u32);
        for id in flag_ids {
            write_zigzag32(&mut p, id);
        }
        write_uvarint(&mut p, 1); // InputMode: Mouse/Keyboard
        write_uvarint(&mut p, 0); // PlayMode: Normal
        write_zigzag32(&mut p, 0); // InteractionModel: Touch/Crosshair
        p.extend_from_slice(&pitch.to_le_bytes()); // InteractPitch
        p.extend_from_slice(&yaw.to_le_bytes()); // InteractYaw
        write_uvarint64(&mut p, self.auth_tick); // Tick
        for v in delta {
            p.extend_from_slice(&v.to_le_bytes());
        }
        // 5 Optional fields: ItemInteractionData, ItemStackRequest, BlockActions, VehicleRotation, ClientPredictedVehicle
        p.extend_from_slice(&[0u8; 5]);
        // AnalogueMoveVector (Vec2)
        for v in move_vec {
            p.extend_from_slice(&v.to_le_bytes());
        }
        // CameraOrientation (Vec3)
        let yaw_rad = yaw.to_radians();
        let pitch_rad = pitch.to_radians();
        let cx = -yaw_rad.sin() * pitch_rad.cos();
        let cy = -pitch_rad.sin();
        let cz = yaw_rad.cos() * pitch_rad.cos();
        p.extend_from_slice(&cx.to_le_bytes());
        p.extend_from_slice(&cy.to_le_bytes());
        p.extend_from_slice(&cz.to_le_bytes());
        // RawMoveVector (Vec2)
        for v in move_vec {
            p.extend_from_slice(&v.to_le_bytes());
        }
        self.send_game_packet(&p).await
    }

    /// Send `PlayerAuthInput (0x90)` carrying Bedrock `BlockActions` (`InputFlagPerformBlockActions = 35`).
    /// Each action tuple is `(action_id, [x, y, z], face)` where e.g. `0 = StartBreak`, `2 = StopBreak`, `26 = PredictDestroyBlock`.
    pub async fn send_player_auth_input_block_actions(
        &mut self,
        pos: [f32; 3],
        yaw: f32,
        pitch: f32,
        actions: &[(i32, [i32; 3], i32)],
    ) -> Result<(), ProtoError> {
        self.auth_tick = self.auth_tick.saturating_add(1);
        let mut p = Vec::with_capacity(140 + actions.len() * 16);
        write_uvarint(&mut p, 0x90);
        p.extend_from_slice(&pitch.to_le_bytes());
        p.extend_from_slice(&yaw.to_le_bytes());
        for v in pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.extend_from_slice(&0.0f32.to_le_bytes()); // MoveVector X
        p.extend_from_slice(&0.0f32.to_le_bytes()); // MoveVector Z
        p.extend_from_slice(&yaw.to_le_bytes()); // HeadYaw
        // InputFlagList: 1 flag -> 35 (InputFlagPerformBlockActions)
        write_uvarint(&mut p, 1);
        write_zigzag32(&mut p, 35);
        write_uvarint(&mut p, 1); // InputMode: Mouse/Keyboard
        write_uvarint(&mut p, 0); // PlayMode: Normal
        write_zigzag32(&mut p, 0); // InteractionModel: Touch/Crosshair
        p.extend_from_slice(&pitch.to_le_bytes());
        p.extend_from_slice(&yaw.to_le_bytes());
        write_uvarint64(&mut p, self.auth_tick);
        for _ in 0..3 {
            p.extend_from_slice(&0.0f32.to_le_bytes()); // Delta
        }
        // Optional 1: ItemInteractionData = absent
        p.push(0);
        // Optional 2: ItemStackRequest = absent
        p.push(0);
        // Optional 3: BlockActions = present (Slice = Varuint32 len, each PlayerBlockAction = Varint32 + BlockPos(3*Varint32) + Varint32)
        p.push(1);
        write_uvarint(&mut p, actions.len() as u32);
        for &(act, bpos, face) in actions {
            write_zigzag32(&mut p, act);
            write_zigzag32(&mut p, bpos[0]);
            write_zigzag32(&mut p, bpos[1]);
            write_zigzag32(&mut p, bpos[2]);
            write_zigzag32(&mut p, face);
        }
        // Optional 4 & 5: VehicleRotation, ClientPredictedVehicle = absent
        p.push(0);
        p.push(0);
        // AnalogueMoveVector (Vec2)
        p.extend_from_slice(&[0u8; 8]);
        // CameraOrientation (Vec3)
        let yaw_rad = yaw.to_radians();
        let pitch_rad = pitch.to_radians();
        let cx = -yaw_rad.sin() * pitch_rad.cos();
        let cy = -pitch_rad.sin();
        let cz = yaw_rad.cos() * pitch_rad.cos();
        p.extend_from_slice(&cx.to_le_bytes());
        p.extend_from_slice(&cy.to_le_bytes());
        p.extend_from_slice(&cz.to_le_bytes());
        // RawMoveVector (Vec2)
        p.extend_from_slice(&[0u8; 8]);
        self.send_game_packet(&p).await
    }

    /// Send `SubChunkRequest (0xAF)` for a chunk column's vertical subchunk offsets.
    pub async fn send_sub_chunk_request(
        &mut self,
        dimension: i32,
        center: [i32; 3],
        offsets: &[[i8; 3]],
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(24 + offsets.len() * 3);
        write_uvarint(&mut p, 0xAF);
        write_zigzag32(&mut p, dimension);
        write_uvarint(&mut p, offsets.len() as u32);
        for off in offsets {
            p.push(off[0] as u8);
            p.push(off[1] as u8);
            p.push(off[2] as u8);
        }
        p.extend_from_slice(&center[0].to_le_bytes());
        p.extend_from_slice(&center[1].to_le_bytes());
        p.extend_from_slice(&center[2].to_le_bytes());
        self.send_game_packet(&p).await
    }

    /// Send a chat message via `Text (0x09)` formatted for BDS `1.26.71`.
    pub async fn send_text_chat(
        &mut self,
        username: &str,
        message: &str,
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(64 + message.len());
        write_uvarint(&mut p, 0x09);
        p.push(0); // NeedsTranslation = false
        p.push(1); // CategoryType = TextCategoryAuthoredMessage (1)
        p.push(1); // TextType = TextTypeChat (1)
        write_mcbe_string(&mut p, username);
        write_mcbe_string(&mut p, message);
        write_mcbe_string(&mut p, ""); // XUID
        write_mcbe_string(&mut p, ""); // PlatformChatID
        p.push(0); // FilteredMessage Optional = absent
        self.send_game_packet(&p).await
    }

    /// Send `Animate (0x2C)` arm swing for BDS `1.26.71`.
    pub async fn send_animate_swing(&mut self) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(16);
        write_uvarint(&mut p, 0x2C);
        p.push(1); // ActionType = SwingArm (1)
        write_uvarint64(&mut p, self.runtime_entity_id);
        p.extend_from_slice(&0.0f32.to_le_bytes()); // Data
        p.push(0); // SwingSource Optional = absent
        p.push(0); // Hand = MainHand (0)
        self.send_game_packet(&p).await
    }

    /// Send `MobEquipment (0x1F)` to confirm active hotbar slot and held item on BDS `1.26.71`.
    pub async fn send_mob_equipment(
        &mut self,
        slot: u8,
        item_raw: &[u8],
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(16 + item_raw.len());
        write_uvarint(&mut p, 0x1F);
        write_uvarint64(&mut p, self.runtime_entity_id);
        p.extend_from_slice(item_raw);
        p.push(slot); // InventorySlot
        p.push(slot); // HotBarSlot
        p.push(0); // WindowID = Inventory (0)
        self.send_game_packet(&p).await
    }

    /// Send `Interact (0x21)` `MouseOverEntity (4)` so BDS registers the targeted actor before attack.
    pub async fn send_interact_mouse_over(
        &mut self,
        target_runtime_id: u64,
        pos: [f32; 3],
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(28);
        write_uvarint(&mut p, 0x21);
        p.push(4); // InteractActionMouseOverEntity
        write_uvarint64(&mut p, target_runtime_id);
        p.push(1); // Optional Position = present
        for v in pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        self.send_game_packet(&p).await
    }

    /// Send `InventoryTransaction (0x1E)` `UseItemOnEntity` Attack (`ActionType = 1`) for BDS `1.26.71`.
    pub async fn send_attack_entity(
        &mut self,
        target_runtime_id: u64,
        hotbar_slot: i32,
        player_pos: [f32; 3],
        click_pos: [f32; 3],
    ) -> Result<(), ProtoError> {
        self.send_attack_entity_with_item(
            target_runtime_id,
            hotbar_slot,
            &[0u8; 8],
            player_pos,
            click_pos,
        )
        .await
    }

    pub async fn send_attack_entity_with_item(
        &mut self,
        target_runtime_id: u64,
        hotbar_slot: i32,
        held_item_raw: &[u8],
        player_pos: [f32; 3],
        click_pos: [f32; 3],
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(64 + held_item_raw.len());
        write_uvarint(&mut p, 0x1E);
        write_zigzag32(&mut p, 0); // LegacyRequestID = 0
        p.push(0); // hasLegacy = false
        write_uvarint(&mut p, 3); // TransactionDataType = UseItemOnEntity (3)
        write_uvarint(&mut p, 0); // Actions count = 0
        // UseItemOnEntityTransactionData
        write_uvarint64(&mut p, target_runtime_id);
        write_zigzag32(&mut p, 1); // ActionType = Attack (1)
        write_zigzag32(&mut p, hotbar_slot);
        p.push(0); // Hand = MainHand (0)
        p.extend_from_slice(held_item_raw);
        for v in player_pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        for v in click_pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        self.send_game_packet(&p).await
    }

    /// Send `InventoryTransaction (0x1E)` `UseItem` (`TransactionDataType = 2`) for block placement / right-click use.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_use_item_on_block(
        &mut self,
        action_type: i32,
        block_pos: [i32; 3],
        face: u8,
        hotbar_slot: i32,
        held_item_raw: &[u8],
        player_pos: [f32; 3],
        click_pos: [f32; 3],
        block_runtime_id: u32,
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(64 + held_item_raw.len());
        write_uvarint(&mut p, 0x1E);
        write_zigzag32(&mut p, 0); // LegacyRequestID
        p.push(0); // hasLegacy = false
        write_uvarint(&mut p, 2); // TransactionDataType = UseItem (2)
        write_uvarint(&mut p, 0); // Actions count = 0
        write_zigzag32(&mut p, action_type); // 0=ClickBlock, 1=ClickAir, 2=BreakBlock
        p.push(1); // TriggerType = PlayerInput (1)
        write_zigzag32(&mut p, block_pos[0]);
        write_zigzag32(&mut p, block_pos[1]);
        write_zigzag32(&mut p, block_pos[2]);
        p.push(face);
        write_zigzag32(&mut p, hotbar_slot);
        p.push(0); // Hand = MainHand (0)
        p.extend_from_slice(held_item_raw);
        for v in player_pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        for v in click_pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        write_uvarint(&mut p, block_runtime_id);
        p.push(1); // ClientPrediction = Success (1)
        p.push(0); // ClientCooldownState = Off (0)
        self.send_game_packet(&p).await
    }

    /// Send `InventoryTransaction (0x1E)` `ReleaseItem` (`TransactionDataType = 4`) for BDS `1.26.71`.
    pub async fn send_release_item(
        &mut self,
        hotbar_slot: i32,
        held_item_raw: &[u8],
        head_pos: [f32; 3],
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(48 + held_item_raw.len());
        write_uvarint(&mut p, 0x1E);
        write_zigzag32(&mut p, 0); // LegacyRequestID = 0
        p.push(0); // hasLegacy = 0
        write_uvarint(&mut p, 4); // TransactionDataType = ReleaseItem (4)
        write_uvarint(&mut p, 0); // Actions count = 0
        write_zigzag32(&mut p, 0); // ActionType = 0
        write_zigzag32(&mut p, hotbar_slot);
        p.extend_from_slice(held_item_raw);
        for v in head_pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.push(0); // Hand = MainHand (0)
        self.send_game_packet(&p).await
    }

    /// Send `Respawn (0x2D)` with `RespawnStateClientReadyToSpawn = 2` for BDS `1.26.71`.
    pub async fn send_respawn(&mut self, pos: [f32; 3]) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(24);
        write_uvarint(&mut p, 0x2D);
        for v in pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.push(2); // RespawnStateClientReadyToSpawn
        write_uvarint64(&mut p, self.runtime_entity_id);
        self.send_game_packet(&p).await
    }

    /// Send `ContainerClose (0x2F)` for BDS `1.26.71`.
    pub async fn send_container_close(
        &mut self,
        window_id: u8,
        container_type: u8,
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(6);
        write_uvarint(&mut p, 0x2F);
        p.push(window_id);
        p.push(container_type);
        p.push(0); // ServerSide = false
        self.send_game_packet(&p).await
    }

    /// Send `PlayerAction (0x24)` (e.g. `14 = DimensionChangeDone`) for BDS `1.26.71`.
    pub async fn send_player_action(
        &mut self,
        action_type: i32,
        block_pos: [i32; 3],
        result_pos: [i32; 3],
        face: i32,
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(32);
        write_uvarint(&mut p, 0x24);
        write_uvarint64(&mut p, self.runtime_entity_id);
        write_zigzag32(&mut p, action_type);
        for v in block_pos {
            write_zigzag32(&mut p, v);
        }
        for v in result_pos {
            write_zigzag32(&mut p, v);
        }
        write_zigzag32(&mut p, face);
        self.send_game_packet(&p).await
    }

    /// Send `InventoryTransaction (0x1E)` `UseItemOnEntity` `Interact (ActionType = 0)` (e.g. open Villager trade).
    pub async fn send_interact_entity_with_item(
        &mut self,
        target_runtime_id: u64,
        hotbar_slot: i32,
        held_item_raw: &[u8],
        player_pos: [f32; 3],
        click_pos: [f32; 3],
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(64 + held_item_raw.len());
        write_uvarint(&mut p, 0x1E);
        write_zigzag32(&mut p, 0); // LegacyRequestID = 0
        p.push(0); // hasLegacy = false
        write_uvarint(&mut p, 3); // TransactionDataType = UseItemOnEntity (3)
        write_uvarint(&mut p, 0); // Actions = 0
        write_uvarint64(&mut p, target_runtime_id);
        write_zigzag32(&mut p, 0); // ActionType = Interact (0)
        write_zigzag32(&mut p, hotbar_slot);
        p.push(0); // Hand = MainHand (0)
        p.extend_from_slice(held_item_raw);
        for v in player_pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        for v in click_pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        self.send_game_packet(&p).await
    }

    /// Send `PlayerAuthInput (0x90)` carrying `ItemInteractionData` (`InputFlagPerformItemInteraction = 34`)
    /// to right-click a block (Enchanting Table, Anvil, Furnace, Chest, Smithing Table) on BDS `1.26.71`.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_player_auth_input_click_block(
        &mut self,
        pos: [f32; 3],
        yaw: f32,
        pitch: f32,
        block_pos: [i32; 3],
        face: u8,
        hotbar_slot: i32,
        held_item_raw: &[u8],
        click_pos: [f32; 3],
        block_runtime_id: u32,
    ) -> Result<(), ProtoError> {
        self.auth_tick = self.auth_tick.saturating_add(1);
        let mut p = Vec::with_capacity(180 + held_item_raw.len());
        write_uvarint(&mut p, 0x90);
        p.extend_from_slice(&pitch.to_le_bytes());
        p.extend_from_slice(&yaw.to_le_bytes());
        for v in pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.extend_from_slice(&[0u8; 8]); // MoveVector
        p.extend_from_slice(&yaw.to_le_bytes()); // HeadYaw
        // InputFlagList: 1 flag -> 34 (InputFlagPerformItemInteraction)
        write_uvarint(&mut p, 1);
        write_zigzag32(&mut p, 34);
        write_uvarint(&mut p, 1); // InputMode: Mouse
        write_uvarint(&mut p, 0); // PlayMode: Normal
        write_zigzag32(&mut p, 0); // InteractionModel: Touch
        p.extend_from_slice(&pitch.to_le_bytes());
        p.extend_from_slice(&yaw.to_le_bytes());
        write_uvarint64(&mut p, self.auth_tick);
        p.extend_from_slice(&[0u8; 12]); // Delta
        // Optional 1: ItemInteractionData = present
        p.push(1);
        write_zigzag32(&mut p, 0); // LegacyRequestID = 0
        p.push(0); // LegacySetItemSlots Optional = absent
        write_uvarint(&mut p, 0); // Actions count = 0
        write_zigzag32(&mut p, 0); // ActionType = ClickBlock (0)
        p.push(1); // TriggerType = PlayerInput (1)
        for v in block_pos {
            write_zigzag32(&mut p, v);
        }
        p.push(face);
        write_zigzag32(&mut p, hotbar_slot);
        p.push(0); // Hand = MainHand (0)
        p.extend_from_slice(held_item_raw);
        for v in pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        for v in click_pos {
            p.extend_from_slice(&v.to_le_bytes());
        }
        write_uvarint(&mut p, block_runtime_id);
        p.push(1); // ClientPrediction = Success (1)
        p.push(0); // ClientCooldownState = Off (0)
        // Optionals 2..5: ItemStackRequest, BlockActions, VehicleRotation, ClientPredictedVehicle = absent
        p.extend_from_slice(&[0u8; 4]);
        // AnalogueMoveVector
        p.extend_from_slice(&[0u8; 8]);
        // CameraOrientation
        let yaw_rad = yaw.to_radians();
        let pitch_rad = pitch.to_radians();
        p.extend_from_slice(&(-yaw_rad.sin() * pitch_rad.cos()).to_le_bytes());
        p.extend_from_slice(&(-pitch_rad.sin()).to_le_bytes());
        p.extend_from_slice(&(yaw_rad.cos() * pitch_rad.cos()).to_le_bytes());
        // RawMoveVector
        p.extend_from_slice(&[0u8; 8]);
        self.send_game_packet(&p).await
    }

    /// Send `ServerBoundLoadingScreen (0x138)` (`screen_type`: `1=Start`, `2=End`) with optional `loading_screen_id`.
    pub async fn send_server_bound_loading_screen(
        &mut self,
        screen_type: i32,
        loading_screen_id: Option<u32>,
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(16);
        write_uvarint(&mut p, 0x138);
        write_zigzag32(&mut p, screen_type);
        match loading_screen_id {
            Some(id) => {
                p.push(1);
                p.extend_from_slice(&id.to_le_bytes());
            }
            None => p.push(0),
        }
        self.send_game_packet(&p).await
    }

    /// Send `ItemStackRequest (0x93)` with a single `Place (id=1)` transfer action (`1.26.71 / 2259`).
    #[allow(clippy::too_many_arguments)]
    pub async fn send_item_stack_request_place(
        &mut self,
        request_id: i32,
        count: u8,
        src_container: u8,
        src_slot: u8,
        src_stack_net_id: i32,
        dst_container: u8,
        dst_slot: u8,
        dst_stack_net_id: i32,
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(48);
        write_uvarint(&mut p, 0x93);
        write_uvarint(&mut p, 1); // Requests slice len = 1
        write_zigzag32(&mut p, request_id);
        write_uvarint(&mut p, 1); // Actions slice len = 1
        // StackRequestAction: Place -> variant=1 (Varuint32), legacy_id=1 (u8)
        write_uvarint(&mut p, 1);
        p.push(1);
        p.push(count);
        // Source StackRequestSlotInfo (FullContainerName + Slot + StackNetworkID i32 LE)
        p.push(src_container);
        p.push(0); // DynamicContainerID = absent
        p.push(src_slot);
        p.extend_from_slice(&src_stack_net_id.to_le_bytes());
        // Destination StackRequestSlotInfo
        p.push(dst_container);
        p.push(0); // DynamicContainerID = absent
        p.push(dst_slot);
        p.extend_from_slice(&dst_stack_net_id.to_le_bytes());
        write_uvarint(&mut p, 0); // FilterStrings = empty
        p.extend_from_slice(&0i32.to_le_bytes()); // FilterCause = 0
        self.send_game_packet(&p).await
    }

    /// Send `ItemStackRequest (0x93)` with `CraftRecipeOptional (id=15, variant=13)` + filter string
    /// (used for Enchanting Table selection and Anvil renaming on `1.26.71 / 2259`).
    pub async fn send_item_stack_request_craft_optional(
        &mut self,
        request_id: i32,
        recipe_network_id: u32,
        filter_string: Option<&str>,
    ) -> Result<(), ProtoError> {
        let mut p = Vec::with_capacity(64);
        write_uvarint(&mut p, 0x93);
        write_uvarint(&mut p, 1); // Requests len = 1
        write_zigzag32(&mut p, request_id);
        write_uvarint(&mut p, 1); // Actions len = 1
        // CraftRecipeOptional: id=15 > TakeOutContainer(8) => variant = 15 - 2 = 13
        write_uvarint(&mut p, 13);
        p.push(15);
        write_uvarint(&mut p, recipe_network_id);
        let filter_idx: i32 = if filter_string.is_some() { 0 } else { -1 };
        p.extend_from_slice(&filter_idx.to_le_bytes());
        if let Some(fs) = filter_string {
            write_uvarint(&mut p, 1);
            write_mcbe_string(&mut p, fs);
        } else {
            write_uvarint(&mut p, 0);
        }
        p.extend_from_slice(&0i32.to_le_bytes()); // FilterCause = 0
        self.send_game_packet(&p).await
    }
}

fn build_offline_login_packet(
    protocol_version: i32,
    username: &str,
    signing_key: &p384::ecdsa::SigningKey,
) -> Vec<u8> {
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use p384::ecdsa::Signature;
    use p384::ecdsa::signature::Signer;
    use p384::pkcs8::EncodePublicKey;

    let spki_der = signing_key
        .verifying_key()
        .to_public_key_der()
        .expect("P-384 SPKI");
    let pub_b64 = STANDARD.encode(spki_der.as_bytes());

    let sign_jwt = |payload_json: &str| -> String {
        let hdr =
            URL_SAFE_NO_PAD.encode(format!(r#"{{"alg":"ES384","x5u":"{pub_b64}"}}"#).as_bytes());
        let pay = URL_SAFE_NO_PAD.encode(payload_json.as_bytes());
        let sig: Signature = signing_key.sign(format!("{hdr}.{pay}").as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        format!("{hdr}.{pay}.{sig_b64}")
    };

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_790_000_000);
    let nbf = now.saturating_sub(3600);
    let exp = now + 21_600;

    // Exact gophertunnel EncodeOffline (legacy=false) for BDS 1.26.71:
    // AuthenticationType: 2, Certificate: "{\"chain\":[\"\"]}", Token with empty ipt/mid/tid/xid
    let token_payload = format!(
        r#"{{"aud":"api://auth-minecraft-services/multiplayer","exp":{exp},"nbf":{nbf},"ipt":"","mid":"","tid":"","cpk":"{pub_b64}","xid":"","xname":"{username}","leguuid":"00000000-0000-3000-8000-000000000001"}}"#
    );
    let token_jwt = sign_jwt(&token_payload);
    let auth_envelope = format!(
        r#"{{"Certificate":"{{\"chain\":[\"\"]}}","AuthenticationType":2,"Token":"{token_jwt}"}}"#
    );

    // 64x32 RGBA opaque skin (8192 bytes) matching gophertunnel defaultClientData
    let mut skin_rgba = Vec::with_capacity(64 * 32 * 4);
    for _ in 0..(64 * 32) {
        skin_rgba.extend_from_slice(&[0u8, 0, 0, 255]);
    }
    let skin_data = STANDARD.encode(&skin_rgba);
    let skin_patch = STANDARD.encode(br#"{"geometry":{"default":"geometry.humanoid.custom"}}"#);
    let skin_geom = STANDARD.encode(br#"{}"#);
    let skin_geom_ver = STANDARD.encode(b"0.0.0");

    let client_payload = format!(
        r##"{{"AnimatedImageData":[],"ArmSize":"wide","CapeData":"","CapeId":"","CapeImageHeight":0,"CapeImageWidth":0,"CapeOnClassicSkin":false,"ClientRandomId":1234567890123,"CompatibleWithClientSideChunkGen":false,"CurrentInputMode":1,"DefaultInputMode":1,"DeviceId":"00000000000030008000000000000001","DeviceModel":"RustCraft","DeviceOS":1,"GameVersion":"1.26.71","GraphicsMode":1,"GuiScale":0,"FilterProfanity":false,"ClientEditorConnectionIntent":0,"ClientIsEditorCapable":false,"LanguageCode":"en_GB","MaxViewDistance":12,"MemoryTier":3,"OverrideSkin":false,"PersonaPieces":[],"PersonaSkin":false,"PieceTintColors":[],"PlatformOfflineId":"","PlatformOnlineId":"","PlatformType":0,"PlayFabId":"0123456789abcdef","PremiumSkin":false,"SelfSignedId":"00000000-0000-3000-8000-000000000001","ServerAddress":"127.0.0.1:19132","SkinAnimationData":"","SkinColor":"#0","SkinData":"{skin_data}","SkinGeometryData":"{skin_geom}","SkinGeometryDataEngineVersion":"{skin_geom_ver}","SkinId":"00000000-0000-3000-8000-000000000002","SkinImageHeight":32,"SkinImageWidth":64,"SkinResourcePatch":"{skin_patch}","ThirdPartyName":"{username}","ThirdPartyNameOnly":false,"TrustedSkin":false,"UIProfile":0}}"##
    );
    let client_jwt = sign_jwt(&client_payload);

    let mut inner = Vec::with_capacity(auth_envelope.len() + client_jwt.len() + 16);
    inner.extend_from_slice(&(auth_envelope.len() as u32).to_le_bytes());
    inner.extend_from_slice(auth_envelope.as_bytes());
    inner.extend_from_slice(&(client_jwt.len() as u32).to_le_bytes());
    inner.extend_from_slice(client_jwt.as_bytes());

    let mut pkt = Vec::with_capacity(inner.len() + 16);
    write_uvarint(&mut pkt, 0x01);
    pkt.extend_from_slice(&protocol_version.to_be_bytes());
    write_uvarint(&mut pkt, inner.len() as u32);
    pkt.extend_from_slice(&inner);
    pkt
}

/// Parse `SubChunk (0xAE)` response packet -> `(dimension, center_pos, Vec<(offset, result_code, raw_subchunk_payload)>)`.
#[allow(clippy::type_complexity)]
pub fn parse_sub_chunk_response(
    body: &[u8],
) -> Option<(i32, [i32; 3], Vec<([i8; 3], u8, Vec<u8>)>)> {
    let mut c = 0usize;
    let _cache_enabled = *body.get(c)? != 0;
    c += 1;
    let dim = read_zigzag32(body, &mut c)?;
    if c + 12 > body.len() {
        return None;
    }
    let cx = i32::from_le_bytes(body[c..c + 4].try_into().ok()?);
    let cy = i32::from_le_bytes(body[c + 4..c + 8].try_into().ok()?);
    let cz = i32::from_le_bytes(body[c + 8..c + 12].try_into().ok()?);
    c += 12;
    let count = read_uvarint(body, &mut c).ok()? as usize;
    let mut entries = Vec::with_capacity(count.min(64));
    for _ in 0..count {
        if c + 4 > body.len() {
            break;
        }
        let off = [body[c] as i8, body[c + 1] as i8, body[c + 2] as i8];
        let result = body[c + 3];
        c += 4;
        // Optional RawPayload
        let has_payload = *body.get(c)? != 0;
        c += 1;
        let payload = if has_payload {
            let plen = read_uvarint(body, &mut c).ok()? as usize;
            let Some(pend) = c.checked_add(plen).filter(|&e| e <= body.len()) else {
                break;
            };
            let slice = body[c..pend].to_vec();
            c = pend;
            slice
        } else {
            Vec::new()
        };
        // HeightMapType (u8) + Optional HeightMap (16 rows of [Varuint32(16) + 16 i8])
        let _hm_type = *body.get(c)?;
        c += 1;
        let has_hm = *body.get(c)? != 0;
        c += 1;
        if has_hm {
            for _ in 0..16 {
                let row_len = read_uvarint(body, &mut c).ok()? as usize;
                c = c.checked_add(row_len)?;
                if c > body.len() {
                    return None;
                }
            }
        }
        // RenderHeightMapType (u8) + Optional RenderHeightMap
        let _rhm_type = *body.get(c)?;
        c += 1;
        let has_rhm = *body.get(c)? != 0;
        c += 1;
        if has_rhm {
            for _ in 0..16 {
                let row_len = read_uvarint(body, &mut c).ok()? as usize;
                c = c.checked_add(row_len)?;
                if c > body.len() {
                    return None;
                }
            }
        }
        // Optional BlobHash (u64)
        let has_blob = *body.get(c)? != 0;
        c += 1;
        if has_blob {
            c = c.checked_add(8)?;
        }
        entries.push((off, result, payload));
    }
    Some((dim, [cx, cy, cz], entries))
}

/// Parse `RemoveEntity (0x0E)` -> entity unique ID (`zigzag64`).
pub fn parse_remove_entity(body: &[u8]) -> Option<i64> {
    let mut c = 0usize;
    read_zigzag64_opt(body, &mut c)
}

/// Parse `EntityEvent (0x1B)` -> `(entity_runtime_id, event_id)` (e.g. `3 = DeathAnimation`, `2 = HurtAnimation`).
pub fn parse_entity_event(body: &[u8]) -> Option<(u64, u8)> {
    let mut c = 0usize;
    let rid = read_uvarint64(body, &mut c)?;
    let ev = *body.get(c)?;
    Some((rid, ev))
}

/// Parse `UpdateBlock (0x15)` -> `(block_pos, new_block_runtime_id, flags, layer)`.
pub fn parse_update_block(body: &[u8]) -> Option<([i32; 3], u32, u32, u32)> {
    let mut c = 0usize;
    let x = read_zigzag32(body, &mut c)?;
    let y = read_zigzag32(body, &mut c)?;
    let z = read_zigzag32(body, &mut c)?;
    let rid = read_uvarint(body, &mut c).ok()?;
    let flags = read_uvarint(body, &mut c).ok()?;
    let layer = read_uvarint(body, &mut c).ok()?;
    Some(([x, y, z], rid, flags, layer))
}

/// Parse `SetTime (0x0A)` -> world time ticks (`Varint32`).
pub fn parse_set_time(body: &[u8]) -> Option<i32> {
    let mut c = 0usize;
    read_zigzag32(body, &mut c)
}

/// Parse `LevelEvent (0x19)` -> `(event_type, position, event_data)`.
pub fn parse_level_event(body: &[u8]) -> Option<(i32, [f32; 3], i32)> {
    let mut c = 0usize;
    let ev = read_zigzag32(body, &mut c)?;
    let x = read_f32_le(body, &mut c)?;
    let y = read_f32_le(body, &mut c)?;
    let z = read_f32_le(body, &mut c)?;
    let data = read_zigzag32(body, &mut c)?;
    Some((ev, [x, y, z], data))
}

/// Parse `MoveActorAbsolute (0x12)` -> `(runtime_id, flags, pos, [pitch, yaw, head_yaw])`.
pub fn parse_move_actor_absolute(body: &[u8]) -> Option<(u64, u8, [f32; 3], [f32; 3])> {
    let mut c = 0usize;
    let rid = read_uvarint64(body, &mut c)?;
    let flags = *body.get(c)?;
    c += 1;
    let x = read_f32_le(body, &mut c)?;
    let y = read_f32_le(body, &mut c)?;
    let z = read_f32_le(body, &mut c)?;
    let rx = (*body.get(c)? as f32) * (360.0 / 256.0);
    let ry = (*body.get(c + 1)? as f32) * (360.0 / 256.0);
    let rz = (*body.get(c + 2)? as f32) * (360.0 / 256.0);
    Some((rid, flags, [x, y, z], [rx, ry, rz]))
}

/// Parse `MoveActorDelta (0x6F)` (1.26.70+ per-field Optional bool format) -> `(runtime_id, [opt_x, opt_y, opt_z], on_ground)`.
pub fn parse_move_actor_delta(body: &[u8]) -> Option<(u64, [Option<f32>; 3], bool)> {
    let mut c = 0usize;
    let rid = read_uvarint64(body, &mut c)?;
    let mut pos = [None; 3];
    for slot in &mut pos {
        let present = *body.get(c)? != 0;
        c += 1;
        if present {
            *slot = Some(read_f32_le(body, &mut c)?);
        }
    }
    for _ in 0..3 {
        let present = *body.get(c)? != 0;
        c += 1;
        if present {
            c = c.checked_add(1)?; // ByteFloat
        }
    }
    let on_ground = *body.get(c)? != 0;
    Some((rid, pos, on_ground))
}

/// Parse `ContainerOpen (0x2E)` -> `(window_id, container_type, block_pos, entity_unique_id)`.
pub fn parse_container_open(body: &[u8]) -> Option<(u8, u8, [i32; 3], i64)> {
    let mut c = 0usize;
    let window_id = *body.get(c)?;
    let container_type = *body.get(c + 1)?;
    c += 2;
    let x = read_zigzag32(body, &mut c)?;
    let y = read_zigzag32(body, &mut c)?;
    let z = read_zigzag32(body, &mut c)?;
    let eid = read_zigzag64_opt(body, &mut c)?;
    Some((window_id, container_type, [x, y, z], eid))
}

/// Parse `UpdateTrade (0x50)` -> `(window_id, window_type, trade_tier, display_name, offers_nbt_len)`.
pub fn parse_update_trade(body: &[u8]) -> Option<(u8, u8, i32, String, usize)> {
    let mut c = 0usize;
    let window_id = *body.get(c)?;
    let window_type = *body.get(c + 1)?;
    c += 2;
    let _size = read_zigzag32(body, &mut c)?;
    let tier = read_zigzag32(body, &mut c)?;
    let _villager_uid = read_zigzag64_opt(body, &mut c)?;
    let _entity_uid = read_zigzag64_opt(body, &mut c)?;
    let display_name = read_mcbe_string(body, &mut c)?;
    let _new_ui = *body.get(c)?;
    let _demand = *body.get(c + 1)?;
    c += 2;
    let offers_len = body.len().saturating_sub(c);
    Some((window_id, window_type, tier, display_name, offers_len))
}

/// Parse `PlayerEnchantOptions (0x92)` -> `Vec<(cost, name, recipe_network_id)>`.
pub fn parse_player_enchant_options(body: &[u8]) -> Option<Vec<(u8, String, u32)>> {
    let mut c = 0usize;
    let count = read_uvarint(body, &mut c).ok()? as usize;
    let mut out = Vec::with_capacity(count.min(8));
    for _ in 0..count.min(8) {
        let cost = *body.get(c)?;
        c += 1;
        c = c.checked_add(4)?; // ItemEnchantments.Slot (i32 LE)
        for _ in 0..3 {
            let ec = read_uvarint(body, &mut c).ok()? as usize;
            c = ec.checked_mul(2).and_then(|n| c.checked_add(n))?; // each EnchantmentInstance = Type(u8) + Level(u8)
        }
        let name = read_mcbe_string(body, &mut c)?;
        let recipe_id = read_uvarint(body, &mut c).ok()?;
        out.push((cost, name, recipe_id));
    }
    Some(out)
}

/// Parse `ChangeDimension (0x3D)` -> `(dimension, pos, respawn)`.
pub fn parse_change_dimension(body: &[u8]) -> Option<(i32, [f32; 3], bool)> {
    let (dim, pos, respawn, _) = parse_change_dimension_full(body)?;
    Some((dim, pos, respawn))
}

/// Parse `ChangeDimension (0x3D)` including optional `loading_screen_id` (`1.26.71 / 2259`).
pub fn parse_change_dimension_full(body: &[u8]) -> Option<(i32, [f32; 3], bool, Option<u32>)> {
    let mut c = 0usize;
    let dim = read_zigzag32(body, &mut c)?;
    let x = read_f32_le(body, &mut c)?;
    let y = read_f32_le(body, &mut c)?;
    let z = read_f32_le(body, &mut c)?;
    let respawn = *body.get(c)? != 0;
    c += 1;
    let loading_id = if c < body.len() && body[c] != 0 {
        c += 1;
        if c + 4 <= body.len() {
            Some(u32::from_le_bytes([
                body[c],
                body[c + 1],
                body[c + 2],
                body[c + 3],
            ]))
        } else {
            None
        }
    } else {
        None
    };
    Some((dim, [x, y, z], respawn, loading_id))
}

/// Parse `Respawn (0x2D)` -> `(pos, state, runtime_entity_id)`.
pub fn parse_respawn(body: &[u8]) -> Option<([f32; 3], u8, u64)> {
    let mut c = 0usize;
    let x = read_f32_le(body, &mut c)?;
    let y = read_f32_le(body, &mut c)?;
    let z = read_f32_le(body, &mut c)?;
    let state = *body.get(c)?;
    c += 1;
    let rid = read_uvarint64(body, &mut c)?;
    Some(([x, y, z], state, rid))
}

/// Decoded Bedrock `1.26.71 (2259)` `ItemInstance` summary (for `0x31` / `0x32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BedrockItemInstance {
    pub network_id: i16,
    pub count: u16,
    pub metadata: u32,
    pub stack_network_id: i32,
    pub block_runtime_id: u32,
}

/// Encode a `BedrockItemInstance` into BDS `1.26.71 (2259)` wire bytes.
pub fn encode_item_instance(item: &BedrockItemInstance) -> Vec<u8> {
    if item.network_id == 0 {
        return vec![0u8; 8];
    }
    let mut out = Vec::with_capacity(16);
    out.extend_from_slice(&item.network_id.to_le_bytes());
    out.extend_from_slice(&item.count.to_le_bytes());
    write_uvarint(&mut out, item.metadata);
    let has_net_id = item.stack_network_id != 0;
    out.push(if has_net_id { 1 } else { 0 });
    if has_net_id {
        write_zigzag32(&mut out, item.stack_network_id);
    }
    write_uvarint(&mut out, item.block_runtime_id);
    out.push(0u8); // empty itemUserData ByteSlice (len = 0)
    out
}

fn read_item_instance(body: &[u8], c: &mut usize) -> Option<BedrockItemInstance> {
    if *c + 4 > body.len() {
        return None;
    }
    let network_id = i16::from_le_bytes([body[*c], body[*c + 1]]);
    *c += 2;
    let count = u16::from_le_bytes([body[*c], body[*c + 1]]);
    *c += 2;
    let metadata = read_uvarint(body, c).ok()?;
    let has_net_id = *body.get(*c)? != 0;
    *c += 1;
    let stack_network_id = if has_net_id {
        read_zigzag32(body, c)?
    } else {
        0
    };
    let block_runtime_id = read_uvarint(body, c).ok()?;
    // itemUserData is a length-prefixed ByteSlice
    let extra_len = read_uvarint(body, c).ok()? as usize;
    *c = c.checked_add(extra_len)?;
    if *c > body.len() {
        return None;
    }
    Some(BedrockItemInstance {
        network_id,
        count,
        metadata,
        stack_network_id,
        block_runtime_id,
    })
}

/// Parse `InventoryContent (0x31)` -> `(window_id, items)`.
pub fn parse_inventory_content(body: &[u8]) -> Option<(u32, Vec<BedrockItemInstance>)> {
    let mut c = 0usize;
    let window_id = read_uvarint(body, &mut c).ok()?;
    let count = read_uvarint(body, &mut c).ok()? as usize;
    let mut items = Vec::with_capacity(count.min(128));
    for _ in 0..count.min(128) {
        items.push(read_item_instance(body, &mut c)?);
    }
    Some((window_id, items))
}

/// Parse `InventorySlot (0x32)` -> `(window_id, slot, item)`.
pub fn parse_inventory_slot(body: &[u8]) -> Option<(u32, u32, BedrockItemInstance)> {
    let mut c = 0usize;
    let window_id = read_uvarint(body, &mut c).ok()?;
    let slot = read_uvarint(body, &mut c).ok()?;
    // Optional<FullContainerName>
    let has_container = *body.get(c)? != 0;
    c += 1;
    if has_container {
        c = c.checked_add(1)?; // ContainerID
        let has_dyn = *body.get(c)? != 0;
        c += 1;
        if has_dyn {
            c = c.checked_add(4)?;
        }
    }
    // Optional<ItemInstance> StorageItem
    let has_storage = *body.get(c)? != 0;
    c += 1;
    if has_storage {
        let _ = read_item_instance(body, &mut c)?;
    }
    let item = read_item_instance(body, &mut c)?;
    Some((window_id, slot, item))
}

/// Parse `ItemStackResponse (0x94)` -> `Vec<(status, request_id)>` (`status == 0` means OK).
pub fn parse_item_stack_response(body: &[u8]) -> Option<Vec<(u8, i32)>> {
    let mut c = 0usize;
    let count = read_uvarint(body, &mut c).ok()? as usize;
    let mut out = Vec::with_capacity(count.min(64));
    for _ in 0..count.min(64) {
        let status = *body.get(c)?;
        c += 1;
        let req_id = read_zigzag32(body, &mut c)?;
        out.push((status, req_id));
        // Skip Optional<Slice<StackResponseContainerInfo>>
        let has_containers = *body.get(c)? != 0;
        c += 1;
        if has_containers {
            let n_cont = read_uvarint(body, &mut c).ok()? as usize;
            for _ in 0..n_cont.min(32) {
                c = c.checked_add(1)?; // ContainerID
                let has_dyn = *body.get(c)? != 0;
                c += 1;
                if has_dyn {
                    c = c.checked_add(4)?;
                }
                let n_slots = read_uvarint(body, &mut c).ok()? as usize;
                for _ in 0..n_slots.min(64) {
                    c = c.checked_add(3)?; // Slot + HotbarSlot + Count
                    // Optional<Varint32> StackNetworkID
                    if *body.get(c)? != 0 {
                        c += 1;
                        let _ = read_zigzag32(body, &mut c)?;
                    } else {
                        c += 1;
                    }
                    let _ = read_mcbe_string(body, &mut c)?; // CustomName
                    // Optional<String> FilteredCustomName
                    if *body.get(c)? != 0 {
                        c += 1;
                        let _ = read_mcbe_string(body, &mut c)?;
                    } else {
                        c += 1;
                    }
                    let _ = read_zigzag32(body, &mut c)?; // DurabilityCorrection
                }
            }
        }
    }
    Some(out)
}

/// Decode MCBE `Text (0x09)` packet payload into a clean chat/system string.
pub fn parse_text_chat(body: &[u8]) -> Option<String> {
    if body.len() >= 2 {
        let mut c = 0usize;
        let text_type = body[c];
        c += 1;
        let _needs_translation = body[c] != 0;
        c += 1;
        match text_type {
            // Chat (1): source + message
            1 => {
                if let (Some(source), Some(message)) = (
                    read_mcbe_string(body, &mut c),
                    read_mcbe_string(body, &mut c),
                ) {
                    let msg = message.trim();
                    if !msg.is_empty() {
                        let src = source.trim();
                        return Some(if src.is_empty() {
                            msg.to_owned()
                        } else {
                            format!("<{src}> {msg}")
                        });
                    }
                }
            }
            // Raw (0), Tip (7), System (9): message
            0 | 7 | 9 => {
                if let Some(message) = read_mcbe_string(body, &mut c) {
                    let msg = message.trim();
                    if !msg.is_empty() {
                        return Some(msg.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    // Safe fallback to printable ASCII/UTF-8 substring if format differs
    let fallback: String = String::from_utf8_lossy(body)
        .chars()
        .filter(|ch| !ch.is_control() || *ch == ' ')
        .collect();
    let trimmed = fallback.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_sdp_identity_attribute() {
        let sdp = "v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\na=identity:eyJpZHAiOnt9fQ==\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n";
        let clean = strip_sdp_identity_lines(sdp);
        assert!(!clean.contains("a=identity:"));
        assert!(clean.contains("m=application 9 UDP/DTLS/SCTP webrtc-datachannel"));
    }

    #[test]
    fn offline_login_packet_has_valid_json_envelopes() {
        let key = p384::ecdsa::SigningKey::random(&mut rand::rngs::OsRng);
        let pkt = build_offline_login_packet(2259, "SteveBE", &key);
        assert_eq!(pkt[0], 0x01);
        assert_eq!(i32::from_be_bytes([pkt[1], pkt[2], pkt[3], pkt[4]]), 2259);
        let mut c = 5usize;
        let inner_len = read_uvarint(&pkt, &mut c).expect("inner_len") as usize;
        let inner = &pkt[c..c + inner_len];
        let auth_len = u32::from_le_bytes(inner[0..4].try_into().unwrap()) as usize;
        let auth_str = std::str::from_utf8(&inner[4..4 + auth_len]).expect("auth utf8");
        assert!(auth_str.contains(r#""AuthenticationType":2"#));
        assert!(auth_str.contains(r#""Certificate":"{\"chain\":[\"\"]}""#));
        let tok = auth_str
            .split(r#""Token":""#)
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        assert_eq!(tok.split('.').count(), 3);
    }
}
