//! Pure-Rust async client connection implementing the Minecraft Java Edition
//! `Handshake -> Login -> Configuration -> Play` state machine over `tokio` TCP.
//!
//! Zero C dependencies (`no aws-lc-sys`). Designed to talk directly to a local
//! vanilla Java Edition server while keeping packet IDs isolated in one place.

use tokio::net::TcpStream;

use crate::WorldEvent;
use crate::crypto::{
    Aes128Cfb8, RsaPrivateKey, fill_os_random, parse_pem_der, parse_rsa_private_key_pem,
};

mod config;
mod framing;
mod handshake;
mod play;
#[cfg(test)]
mod tests;

pub use handshake::{
    DisconnectKind, classify_disconnect_error, format_disconnect_diagnostic, offline_uuid_bytes,
};
pub use play::{pack_block_pos, unpack_block_pos, unpack_section_pos};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ConnState {
    Login,
    Configuration,
    Play,
}

/// Active async TCP connection to a Minecraft Java Edition backend.
/// N26 (v195): Active Mojang RSA-2048 signed chat session state (rolling 20-message LastSeen window).
pub(crate) struct ChatSessionState {
    pub session_id: [u8; 16],
    pub sender_uuid: [u8; 16],
    pub private_key: RsaPrivateKey,
    pub public_key_der: Vec<u8>,
    pub public_key_signature: Vec<u8>,
    pub expires_at_ms: i64,
    pub message_index: i32,
    pub last_seen_signatures: Vec<[u8; 256]>,
    /// Count of newly received incoming S2C `PlayerChat` signatures since the last acknowledgement.
    pub last_seen_offset: i32,
    pub session_sent: bool,
}

impl ChatSessionState {
    pub fn from_mojang_session(
        sender_uuid: [u8; 16],
        cert: &crate::mojang_auth::MojangChatCert,
    ) -> Option<Self> {
        let private_key = parse_rsa_private_key_pem(&cert.private_key_pem).ok()?;
        let public_key_der = parse_pem_der(&cert.public_key_pem).ok()?;
        let public_key_signature =
            crate::mojang_auth::base64_decode(&cert.public_key_signature_v2).unwrap_or_default();
        let mut session_id = [0u8; 16];
        let _ = fill_os_random(&mut session_id);
        // Set RFC 4122 UUID v4 version & variant bits.
        session_id[6] = (session_id[6] & 0x0F) | 0x40;
        session_id[8] = (session_id[8] & 0x3F) | 0x80;
        Some(Self {
            session_id,
            sender_uuid,
            private_key,
            public_key_der,
            public_key_signature,
            expires_at_ms: (cert.expires_at_unix as i64).saturating_mul(1000),
            message_index: 0,
            last_seen_signatures: Vec::with_capacity(20),
            last_seen_offset: 0,
            session_sent: false,
        })
    }

    /// Record an incoming S2C `PlayerChat` message signature in the 20-slot `LastSeenMessages` ring buffer.
    pub fn push_last_seen(&mut self, sig: [u8; 256]) {
        if self.last_seen_signatures.len() >= 20 {
            self.last_seen_signatures.remove(0);
        }
        self.last_seen_signatures.push(sig);
        self.last_seen_offset = self.last_seen_offset.saturating_add(1);
    }
}

pub struct VanillaClientConn {
    /// Active async TCP connection to a Minecraft Java Edition backend.
    pub(super) rx_buf: Vec<u8>,
    pub(super) rx_pos: usize,
    pub(super) stream: TcpStream,
    pub(crate) state: ConnState,
    pub(super) compression_threshold: Option<usize>,
    pub(crate) protocol_version: i32,
    pub(super) cipher_tx: Option<Aes128Cfb8>,
    pub(super) cipher_rx: Option<Aes128Cfb8>,
    pub(super) registry: crate::java_registry::VanillaRegistryStore,
    pub(super) config_resource_packs: Vec<WorldEvent>,
    pub(crate) brand_sent: bool,
    pub(super) mojang_session: Option<crate::mojang_auth::MojangSessionConfig>,
    pub(crate) chat_session: Option<ChatSessionState>,
}
