//! Clientbound Play-state packet decoding organized by protocol domain:
//! `world`, `entity`, `inventory`, `chat_ui`, and `system`.

mod chat_ui;
mod entity;
mod inventory;
mod item_components_codec;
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
    /// Protocol-aware Play-state packet dispatcher (routes Java 26.4.1 / protocol 779 vs legacy)
    /// with live Configuration-synced `VanillaRegistryStore` context (equivalent to vanilla
    /// `RegistryFriendlyByteBuf`).
    pub fn parse_play_packet(
        &self,
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        if self.protocol_version >= 779 {
            Self::parse_play_event_779_with_registry(packet_id, body, Some(&self.registry))
        } else {
            Self::parse_play_event_with_registry(packet_id, body, Some(&self.registry))
        }
    }

    /// Java 26.4.1 (protocol 779) clientbound Play packet dispatcher (stateless fallback).
    pub fn parse_play_event_779(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        Self::parse_play_event_779_with_registry(packet_id, body, None)
    }

    /// Java 26.4.1 (protocol 779) clientbound Play packet dispatcher with dynamic registry context.
    pub fn parse_play_event_779_with_registry(
        packet_id: i32,
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        if let Some(ev) = Self::parse_world_event_779_with_registry(packet_id, body, registry)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_entity_event_779_with_registry(packet_id, body, registry)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_inventory_event_779_with_registry(packet_id, body, registry)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_chat_ui_event_779(packet_id, body)? {
            return Ok(Some(ev));
        }
        Self::parse_system_event_779(packet_id, body)
    }

    /// Base / legacy clientbound Play packet dispatcher (stateless fallback).
    pub fn parse_play_event(packet_id: i32, body: &[u8]) -> Result<Option<WorldEvent>, ProtoError> {
        Self::parse_play_event_with_registry(packet_id, body, None)
    }

    /// Base / legacy clientbound Play packet dispatcher with dynamic registry context.
    pub fn parse_play_event_with_registry(
        packet_id: i32,
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        if let Some(ev) = Self::parse_world_event_with_registry(packet_id, body, registry)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_entity_event_with_registry(packet_id, body, registry)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_inventory_event_with_registry(packet_id, body, registry)? {
            return Ok(Some(ev));
        }
        if let Some(ev) = Self::parse_chat_ui_event(packet_id, body)? {
            return Ok(Some(ev));
        }
        Self::parse_system_event(packet_id, body)
    }
}

#[cfg(test)]
mod dynamic_registry_world_tests {
    use crate::conn::VanillaClientConn;
    use crate::java_registry::VanillaRegistryStore;
    use crate::{ParticleExtra, WorldEvent};

    #[test]
    fn level_particles_779_uses_dynamic_particle_type_registry() {
        let mut reg = VanillaRegistryStore::default();
        // Remap particle ID 0 -> minecraft:tinted_leaves (hardcoded ID 0 has no extra payload)
        reg.registry_entries.insert(
            "minecraft:particle_type".to_owned(),
            vec!["minecraft:tinted_leaves".to_owned()],
        );
        let mut body = Vec::new();
        body.push(0); // long_distance
        body.push(0); // always_visible
        body.extend_from_slice(&1.0f64.to_be_bytes());
        body.extend_from_slice(&64.0f64.to_be_bytes());
        body.extend_from_slice(&2.0f64.to_be_bytes());
        body.extend_from_slice(&0.0f32.to_be_bytes());
        body.extend_from_slice(&0.0f32.to_be_bytes());
        body.extend_from_slice(&0.0f32.to_be_bytes());
        body.extend_from_slice(&0.0f32.to_be_bytes());
        body.extend_from_slice(&1i32.to_be_bytes());
        body.push(0); // particle_id = 0 (VarInt)
        body.extend_from_slice(&0xFF33_AA55u32.to_be_bytes()); // RGBA color payload

        let ev = VanillaClientConn::parse_play_event_779_with_registry(0x31, &body, Some(&reg))
            .expect("decode ok")
            .expect("event present");
        match ev {
            WorldEvent::LevelParticles {
                particle_id, extra, ..
            } => {
                assert_eq!(particle_id, 0);
                assert_eq!(extra, ParticleExtra::ColorRgba(0xFF33_AA55));
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn set_entity_data_779_uses_dynamic_enchantment_registry() {
        let mut reg = VanillaRegistryStore::default();
        reg.registry_entries.insert(
            "minecraft:enchantment".to_owned(),
            vec!["minecraft:mending".to_owned()],
        );
        let mut body = Vec::new();
        body.push(42); // entity_id = 42
        body.push(8); // metadata index 8 (item stack)
        body.push(7); // serializer 7 (ITEM_STACK)
        body.push(1); // count = 1
        body.push(10); // item_id = 10
        body.push(1); // added_components = 1
        body.push(0); // removed_components = 0
        body.push(13); // component 13 = enchantments
        body.push(1); // 1 enchantment entry
        body.push(0); // enchantment_id = 0 -> minecraft:mending
        body.push(1); // level = 1
        body.push(0xFF); // metadata terminator

        let ev = VanillaClientConn::parse_play_event_779_with_registry(0x66, &body, Some(&reg))
            .expect("decode ok")
            .expect("event present");
        match ev {
            WorldEvent::EntityItemData {
                entity_id,
                item_id,
                count,
                enchanted,
            } => {
                assert_eq!(entity_id, 42);
                assert_eq!(item_id, 10);
                assert_eq!(count, 1);
                assert!(enchanted);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
