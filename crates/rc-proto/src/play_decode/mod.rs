//! Clientbound Play-state packet decoding organized by protocol domain:
//! `world`, `entity`, `inventory`, `chat_ui`, and `system`.

mod chat_ui;
mod entity;
mod inventory;
mod system;
mod world;

pub use entity::{
    EntityAttributeEntry, EntityAttributeModifier, EntityAttributesPacket, EntityDataPacket,
    EntityMetadataEntry, EntityMetadataValue, EntitySlotData, FireworkExplosion, FireworkShape,
};
pub use system::PlayerPositionSync;

use crate::conn::VanillaClientConn;
use crate::{ProtoError, WorldEvent};

impl VanillaClientConn {
    /// Protocol-aware Play-state packet dispatcher (routes Java 26.4.1 / protocol 779 vs legacy).
    pub fn parse_play_packet(
        &self,
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        if self.protocol_version >= 779 {
            Self::parse_play_event_779(packet_id, body)
        } else {
            Self::parse_play_event(packet_id, body)
        }
    }

    /// Java 26.4.1 (protocol 779) clientbound Play packet dispatcher.
    pub fn parse_play_event_779(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        if let Some(ev) = Self::parse_world_event_779(packet_id, body)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_entity_event_779(packet_id, body)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_inventory_event_779(packet_id, body)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_chat_ui_event_779(packet_id, body)? {
            return Ok(Some(ev));
        }
        Self::parse_system_event_779(packet_id, body)
    }

    /// Base / legacy clientbound Play packet dispatcher.
    pub fn parse_play_event(packet_id: i32, body: &[u8]) -> Result<Option<WorldEvent>, ProtoError> {
        if let Some(ev) = Self::parse_world_event(packet_id, body)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_entity_event(packet_id, body)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_inventory_event(packet_id, body)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_chat_ui_event(packet_id, body)? {
            return Ok(Some(ev));
        }
        Self::parse_system_event(packet_id, body)
    }
}
