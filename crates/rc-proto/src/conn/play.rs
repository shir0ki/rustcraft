//! Play-state coordinate packing, connection accessors, and Configuration re-entry.

use std::time::Duration;

use crate::ProtoError;

use super::{ConnState, VanillaClientConn};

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
    (((x as i64) & 0x3FF_FFFF) << 38) | (((z as i64) & 0x3FF_FFFF) << 12) | ((y as i64) & 0xFFF)
}

/// Unpack a Minecraft packed 64-bit section position `(sx: 22b, sz: 22b, sy: 20b)`.
#[inline]
pub fn unpack_section_pos(packed: i64) -> (i32, i32, i32) {
    let sx = (packed >> 42) as i32;
    let sz = ((packed << 22) >> 42) as i32;
    let sy = ((packed << 44) >> 44) as i32;
    (sx, sy, sz)
}

impl VanillaClientConn {
    pub fn state(&self) -> ConnState {
        self.state
    }

    pub fn protocol_version(&self) -> i32 {
        self.protocol_version
    }

    pub fn registry(&self) -> &crate::java_registry::VanillaRegistryStore {
        &self.registry
    }
    pub fn has_signed_chat_session(&self) -> bool {
        self.chat_session.is_some()
    }
    /// N27 (v196): Smoothly re-enter Configuration state from Play without dropping TCP
    /// (`AcknowledgeConfiguration` -> `RegistryData` / `KnownPacks` / `FinishConfiguration` -> Play).
    pub async fn reenter_configuration(&mut self, timeout: Duration) -> Result<(), ProtoError> {
        self.send_acknowledge_configuration().await?;
        self.state = ConnState::Configuration;
        self.brand_sent = false;
        if let Some(cs) = self.chat_session.as_mut() {
            cs.session_sent = false;
            cs.message_index = 0;
            cs.last_seen_signatures.clear();
            cs.last_seen_offset = 0;
        }
        self.send_config_client_info().await?;
        self.complete_login_to_play(timeout).await
    }
}
