//! Entity spawn, movement, velocity, metadata, attributes, passengers & status effect packet decoders.

use crate::chunk::{read_f32_be, read_f64_be, read_i32_be};
use crate::conn::VanillaClientConn;
use crate::nbt::{read_i16_be, read_uuid, skip_anonymous_nbt};
use crate::text_component::decode_text_component_lossy;
use crate::{ProtoError, WorldEvent, read_string, read_varint, read_varlong};

/// Authoritative Java `SynchronizePlayerPosition` payload including velocity and relative bitmask flags.
/// W49: Vanilla firework explosion shape (`minecraft:firework_explosion` data component).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FireworkShape {
    SmallBall = 0,
    LargeBall = 1,
    Star = 2,
    Creeper = 3,
    Burst = 4,
}

impl FireworkShape {
    pub fn from_varint(id: i32) -> Self {
        match id {
            1 => Self::LargeBall,
            2 => Self::Star,
            3 => Self::Creeper,
            4 => Self::Burst,
            _ => Self::SmallBall,
        }
    }
}

/// W49: Parsed `minecraft:firework_explosion` component (used on `EntityEvent status = 17`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FireworkExplosion {
    pub shape: FireworkShape,
    pub colors: Vec<u32>,
    pub fade_colors: Vec<u32>,
    pub has_trail: bool,
    pub has_twinkle: bool,
}

impl FireworkExplosion {
    /// Parse a single Java 1.20.5+ / 26.4.1 `minecraft:firework_explosion` wire component.
    pub fn decode(body: &[u8], c: &mut usize) -> Result<Self, ProtoError> {
        let shape = FireworkShape::from_varint(read_varint(body, c)?);
        let color_len = read_varint(body, c)?.clamp(0, 64) as usize;
        let mut colors = Vec::with_capacity(color_len);
        for _ in 0..color_len {
            colors.push(read_i32_be(body, c)? as u32 & 0x00FF_FFFF);
        }
        let fade_len = read_varint(body, c)?.clamp(0, 64) as usize;
        let mut fade_colors = Vec::with_capacity(fade_len);
        for _ in 0..fade_len {
            fade_colors.push(read_i32_be(body, c)? as u32 & 0x00FF_FFFF);
        }
        if *c + 2 > body.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let has_trail = body[*c] != 0;
        let has_twinkle = body[*c + 1] != 0;
        *c += 2;
        Ok(Self {
            shape,
            colors,
            fade_colors,
            has_trail,
            has_twinkle,
        })
    }

    /// Fallback celebratory palette cycled by entity ID when server `EntityEvent(17)` arrives
    /// without a cached firework data component.
    pub fn fallback_for_entity(entity_id: i32) -> Self {
        let shape = FireworkShape::from_varint(entity_id.unsigned_abs() as i32 % 5);
        let (colors, fade_colors) = match entity_id.unsigned_abs() % 4 {
            0 => (vec![0xFF3B30, 0xFFD60A], vec![0xFF9F0A, 0xFFFFFF]),
            1 => (vec![0x32ADE6, 0x5E5CE6], vec![0x64D2FF, 0xE5E5EA]),
            2 => (vec![0x30D158, 0xA8FF60], vec![0xFFD60A, 0xFFFFFF]),
            _ => (vec![0xFF375F, 0xBF5AF2], vec![0xFF9F0A, 0x64D2FF]),
        };
        Self {
            shape,
            colors,
            fade_colors,
            has_trail: true,
            has_twinkle: true,
        }
    }
}

/// Decoded `Slot` (`ITEM_STACK`) payload from Java `SetEntityData` packets (e.g., `minecraft:item`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EntitySlotData {
    pub count: i32,
    pub item_id: i32,
    pub enchanted: bool,
}

/// Decoded entity metadata value from Java `SetEntityData` packets.
#[derive(Clone, Debug, PartialEq)]
pub enum EntityMetadataValue {
    Byte(u8),
    VarInt(i32),
    Float(f32),
    Pose(i32),
    Bool(bool),
    OptText(Option<String>),
    Slot(EntitySlotData),
    Skipped,
}

/// Single metadata entry `(index, value)` from `SetEntityData`.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityMetadataEntry {
    pub index: u8,
    pub value: EntityMetadataValue,
}

/// Parsed `SetEntityData` packet with extracted high-frequency gameplay fields.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityDataPacket {
    pub entity_id: i32,
    pub entries: Vec<EntityMetadataEntry>,
    pub flags: Option<u8>,
    pub health: Option<f32>,
    pub pose: Option<i32>,
    pub custom_name: Option<String>,
    pub item_slot: Option<EntitySlotData>,
    pub item_frame_rotation: Option<i32>,
    pub painting_variant: Option<i32>,
}

/// Single attribute modifier from Java `UpdateAttributes` (`0=AddValue`, `1=AddMultipliedBase`, `2=AddMultipliedTotal`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct EntityAttributeModifier {
    pub amount: f64,
    pub operation: u8,
}

/// Single attribute entry from Java `UpdateAttributes` (base value + full modifier list).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityAttributeEntry {
    pub attribute_id: i32,
    pub base_value: f64,
    pub modifier_count: usize,
    pub modifiers: Vec<EntityAttributeModifier>,
}

/// Parsed `UpdateAttributes` packet (movement speed, max health, etc.).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityAttributesPacket {
    pub entity_id: i32,
    pub entries: Vec<EntityAttributeEntry>,
}

impl VanillaClientConn {
    pub fn parse_set_entity_data(body: &[u8]) -> Result<EntityDataPacket, ProtoError> {
        let mut c = 0;
        let entity_id = read_varint(body, &mut c)?;
        let mut entries = Vec::new();
        let mut flags = None;
        let mut health = None;
        let mut pose = None;
        let mut custom_name = None;
        let mut item_slot = None;
        let mut item_frame_rotation = None;
        let mut painting_variant = None;
        let mut stop_after_entry = false;

        for _ in 0..64 {
            let Some(&idx) = body.get(c) else { break };
            c += 1;
            if idx == 0xFF {
                break;
            }
            let Ok(val_type) = read_varint(body, &mut c) else {
                break;
            };
            let value = match val_type {
                0 => {
                    // BYTE
                    let Some(&b) = body.get(c) else { break };
                    c += 1;
                    if idx == 0 {
                        flags = Some(b);
                    }
                    EntityMetadataValue::Byte(b)
                }
                1 => {
                    // INT (VarInt)
                    let Ok(v) = read_varint(body, &mut c) else {
                        break;
                    };
                    if idx == 9 {
                        item_frame_rotation = Some(v & 7);
                    } else if idx == 8 {
                        painting_variant = Some(v);
                    }
                    EntityMetadataValue::VarInt(v)
                }
                2 => {
                    // LONG (VarLong)
                    if read_varlong(body, &mut c).is_err() {
                        break;
                    }
                    EntityMetadataValue::Skipped
                }
                3 => {
                    // FLOAT
                    let Ok(f) = read_f32_be(body, &mut c) else {
                        break;
                    };
                    if idx == 9 && f.is_finite() {
                        health = Some(f);
                    }
                    EntityMetadataValue::Float(f)
                }
                4 => {
                    // STRING
                    if read_string(body, &mut c, 32_767).is_err() {
                        break;
                    }
                    EntityMetadataValue::Skipped
                }
                5 => {
                    // COMPONENT (NBT)
                    if skip_anonymous_nbt(body, &mut c).is_err() {
                        break;
                    }
                    EntityMetadataValue::Skipped
                }
                6 => {
                    // OPTIONAL_COMPONENT (bool + optional NBT text)
                    let Some(&present) = body.get(c) else { break };
                    c += 1;
                    if present != 0 {
                        let start = c;
                        let txt = crate::text_component::read_nbt_text_component(body, &mut c)
                            .unwrap_or_else(|_| {
                                c = start;
                                decode_text_component_lossy(body, &mut c)
                            });
                        if idx == 2 {
                            custom_name = Some(txt.clone());
                        }
                        EntityMetadataValue::OptText(Some(txt))
                    } else {
                        EntityMetadataValue::OptText(None)
                    }
                }
                7 => {
                    // ITEM_STACK (Slot): count (VarInt), if >0: item_id (VarInt), added_count (VarInt), removed_count (VarInt)
                    let Ok(count) = read_varint(body, &mut c) else {
                        break;
                    };
                    let slot = if count > 0 {
                        let Ok(item_id) = read_varint(body, &mut c) else {
                            break;
                        };
                        let Ok(added_count) = read_varint(body, &mut c) else {
                            break;
                        };
                        let Ok(removed_count) = read_varint(body, &mut c) else {
                            break;
                        };
                        if added_count < 0
                            || removed_count < 0
                            || added_count > 64
                            || removed_count > 64
                        {
                            break;
                        }
                        if added_count != 0 || removed_count != 0 {
                            // Component payloads vary across protocol revisions; capture item_id/count safely and stop.
                            stop_after_entry = true;
                        }
                        EntitySlotData {
                            count,
                            item_id,
                            enchanted: false,
                        }
                    } else {
                        EntitySlotData {
                            count: 0,
                            item_id: 0,
                            enchanted: false,
                        }
                    };
                    if idx == 8 || item_slot.is_none() {
                        item_slot = Some(slot);
                    }
                    EntityMetadataValue::Slot(slot)
                }
                8 => {
                    // BOOLEAN
                    let Some(&b) = body.get(c) else { break };
                    c += 1;
                    EntityMetadataValue::Bool(b != 0)
                }
                9 => {
                    // ROTATIONS (3x f32)
                    if c + 12 > body.len() {
                        break;
                    }
                    c += 12;
                    EntityMetadataValue::Skipped
                }
                10 => {
                    // BLOCK_POS (i64)
                    if c + 8 > body.len() {
                        break;
                    }
                    c += 8;
                    EntityMetadataValue::Skipped
                }
                11 => {
                    // OPTIONAL_BLOCK_POS
                    let Some(&present) = body.get(c) else { break };
                    c += 1;
                    if present != 0 {
                        if c + 8 > body.len() {
                            break;
                        }
                        c += 8;
                    }
                    EntityMetadataValue::Skipped
                }
                12 | 14 | 15 | 19 | 20 => {
                    // DIRECTION, BLOCK_STATE, OPTIONAL_BLOCK_STATE, OPTIONAL_UNSIGNED_INT, POSE
                    let Ok(v) = read_varint(body, &mut c) else {
                        break;
                    };
                    if val_type == 20 {
                        pose = Some(v);
                        EntityMetadataValue::Pose(v)
                    } else {
                        EntityMetadataValue::VarInt(v)
                    }
                }
                13 => {
                    // OPTIONAL_UUID
                    let Some(&present) = body.get(c) else { break };
                    c += 1;
                    if present != 0 {
                        if c + 16 > body.len() {
                            break;
                        }
                        c += 16;
                    }
                    EntityMetadataValue::Skipped
                }
                _ => {
                    // Stop cleanly on unknown/complex serializer (e.g., Slot/Particle/VillagerData)
                    break;
                }
            };
            entries.push(EntityMetadataEntry { index: idx, value });
            if stop_after_entry {
                break;
            }
        }

        Ok(EntityDataPacket {
            entity_id,
            entries,
            flags,
            health,
            pose,
            custom_name,
            item_slot,
            item_frame_rotation,
            painting_variant,
        })
    }

    /// Parse Java `UpdateAttributes` safely (entity_id, base values, and modifier counts).
    pub fn parse_update_attributes(body: &[u8]) -> Result<EntityAttributesPacket, ProtoError> {
        let mut c = 0;
        let entity_id = read_varint(body, &mut c)?;
        let raw_count = read_varint(body, &mut c)?;
        if !(0..=128).contains(&raw_count) {
            return Err(ProtoError::UnexpectedEof);
        }
        let mut entries = Vec::with_capacity(raw_count as usize);
        for _ in 0..raw_count {
            let attribute_id = read_varint(body, &mut c)?;
            let base_value = read_f64_be(body, &mut c)?;
            if !base_value.is_finite() {
                return Err(ProtoError::UnexpectedEof);
            }
            let raw_mods = read_varint(body, &mut c)?;
            if !(0..=64).contains(&raw_mods) {
                return Err(ProtoError::UnexpectedEof);
            }
            let mut modifiers = Vec::with_capacity(raw_mods as usize);
            for _ in 0..raw_mods {
                let _id = read_string(body, &mut c, 256)?;
                let amount = read_f64_be(body, &mut c)?;
                if !amount.is_finite() || c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let op = body[c];
                if op > 2 {
                    return Err(ProtoError::UnexpectedEof);
                }
                c += 1; // operation (byte: 0=add, 1=multiply_base, 2=multiply_total)
                modifiers.push(EntityAttributeModifier {
                    amount,
                    operation: op,
                });
            }
            entries.push(EntityAttributeEntry {
                attribute_id,
                base_value,
                modifier_count: raw_mods as usize,
                modifiers,
            });
        }
        Ok(EntityAttributesPacket { entity_id, entries })
    }

    /// Safely decode Java `DisguisedChat` text component into `(TextComponent, plain_text)`.
    pub fn parse_set_passengers_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let vehicle_id = read_varint(body, &mut c)?;
        let count = read_varint(body, &mut c)?.clamp(0, 16) as usize;
        let mut passenger_ids = Vec::with_capacity(count);
        for _ in 0..count {
            if let Ok(pid) = read_varint(body, &mut c) {
                passenger_ids.push(pid);
            }
        }
        Ok(WorldEvent::SetPassengers {
            vehicle_id,
            passenger_ids,
        })
    }

    /// N21 (v190): Decode Java Brigadier `Commands (0x11)` DAG and extract root literal command names.
    pub(super) fn parse_entity_event_779(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x01 => Self::parse_play_event(0x01, body), // add_entity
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
            0x4C => {
                // recipe_book_add (26.4.1 official)
                Ok(Some(Self::parse_recipe_book_add_packet(body)?))
            }
            0x4D => {
                // recipe_book_remove (26.4.1 official)
                Ok(Some(Self::parse_recipe_book_remove_packet(body)?))
            }
            0x4E => {
                // recipe_book_settings (26.4.1 official)
                Ok(Some(Self::parse_recipe_book_settings_packet(body)?))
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
            0x2C => {
                // hurt_animation (26.4.1): entity_id (VarInt), yaw (f32)
                let id = read_varint(body, &mut c)?;
                let yaw = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::HurtAnimation { id, yaw }))
            }
            0x50 => {
                // remove_mob_effect (26.4.1): entity_id (VarInt), effect_id (VarInt)
                let entity_id = read_varint(body, &mut c)?;
                let effect_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::RemoveMobEffect {
                    entity_id,
                    effect_id,
                }))
            }
            0x81 => {
                // teleport_entity: entity_id (VarInt), x,y,z (f64), vx,vy,vz (f64), yaw,pitch (f32), relatives (i32), on_ground (bool)
                let id = read_varint(body, &mut c)?;
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                if !x.is_finite()
                    || !y.is_finite()
                    || !z.is_finite()
                    || x.abs() > 30_000_000.0
                    || y.abs() > 10_000.0
                    || z.abs() > 30_000_000.0
                {
                    return Ok(None);
                }
                Ok(Some(WorldEvent::EntityMove { id, x, y, z }))
            }
            0x66 => {
                // set_entity_motion (26.4.1 official): entity_id (VarInt), vx/vy/vz (i16 / 8000.0)
                Self::parse_play_event(0x5E, body)
            }
            0x6E => {
                // N32 (v201): Sound (26.4.1 official) — Registry ID or inline resource_location,
                // SoundSource 0..=9, fixed-point x/8, y/8, z/8, volume, pitch, seed
                Self::parse_play_event(0x6E, body)
            }
            0x71 => {
                // N32 (v201): StopSound (26.4.1 official)
                Self::parse_play_event(0x71, body)
            }
            0x87 => {
                // update_attributes (26.4.1 official)
                let p = Self::parse_update_attributes(body)?;
                Ok(Some(WorldEvent::EntityAttributes {
                    entity_id: p.entity_id,
                    entries: p.entries,
                }))
            }
            0x89 => {
                // update_recipes (26.4.1 official)
                Ok(Some(Self::parse_update_recipes_packet(body)?))
            }
            0x88 => {
                // update_mob_effect (26.4.1): entity_id, effect_id, amplifier, duration, flags
                let entity_id = read_varint(body, &mut c)?;
                let effect_id = read_varint(body, &mut c)?;
                let amplifier = read_varint(body, &mut c)?;
                let duration = read_varint(body, &mut c)?;
                let flags = body.get(c).copied().unwrap_or(0);
                Ok(Some(WorldEvent::UpdateMobEffect {
                    entity_id,
                    effect_id,
                    amplifier,
                    duration,
                    flags,
                }))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn parse_entity_event(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x01 => {
                // AddEntity: entity_id (VarInt), uuid (16B), type (VarInt), x,y,z (f64)
                let id = read_varint(body, &mut c)?;
                let uuid = read_uuid(body, &mut c)?;
                let entity_type = read_varint(body, &mut c)?;
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                Ok(Some(WorldEvent::EntitySpawn {
                    id,
                    uuid,
                    entity_type,
                    x,
                    y,
                    z,
                }))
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
            0x5C => {
                let pkt = Self::parse_set_entity_data(body)?;
                if let Some(flags) = pkt.flags {
                    Ok(Some(WorldEvent::EntityMetadataFlags {
                        entity_id: pkt.entity_id,
                        flags,
                    }))
                } else if let Some(slot) = pkt.item_slot {
                    Ok(Some(WorldEvent::EntityItemData {
                        entity_id: pkt.entity_id,
                        item_id: slot.item_id,
                        count: slot.count,
                        enchanted: slot.enchanted,
                    }))
                } else if let Some(rot) = pkt.item_frame_rotation {
                    Ok(Some(WorldEvent::EntityFrameRotation {
                        entity_id: pkt.entity_id,
                        rotation: (rot & 7) as u8,
                    }))
                } else if let Some(variant_id) = pkt.painting_variant {
                    Ok(Some(WorldEvent::EntityPaintingVariant {
                        entity_id: pkt.entity_id,
                        variant_id,
                    }))
                } else {
                    Ok(None)
                }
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
            0x7D => {
                // ServerLinks: count (VarInt), repeated (is_builtin bool, label/builtin_id, url string)
                let mut c = 0usize;
                let count = read_varint(body, &mut c)?.clamp(0, 32) as usize;
                let mut links = Vec::with_capacity(count);
                for _ in 0..count {
                    if c >= body.len() {
                        break;
                    }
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
                            7 => "Forums".to_owned(),
                            8 => "News".to_owned(),
                            9 => "Announcements".to_owned(),
                            _ => "Server Link".to_owned(),
                        }
                    } else {
                        crate::text_component::decode_text_component_lossy(body, &mut c)
                    };
                    let url = read_string(body, &mut c, 512).unwrap_or_default();
                    if !url.is_empty() {
                        links.push((label, url));
                    }
                }
                Ok(Some(WorldEvent::ServerLinks { links }))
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
            0x20 | 0x74 => {
                // TeleportEntity / EntityPositionSync: entity_id (VarInt), x, y, z (f64)
                let id = read_varint(body, &mut c)?;
                let x = read_f64_be(body, &mut c)?;
                let y = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                Ok(Some(WorldEvent::EntityMove { id, x, y, z }))
            }
            0x24 => {
                // HurtAnimation (1.21.4): entity_id (VarInt), yaw (f32)
                let id = read_varint(body, &mut c)?;
                let yaw = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::HurtAnimation { id, yaw }))
            }
            0x2E | 0x2F => {
                // MoveEntityPos (0x2E) / MoveEntityPosRot (0x2F):
                // entity_id (VarInt), dx/dy/dz (i16 fixed-point / 4096.0)
                let id = read_varint(body, &mut c)?;
                let dx = read_i16_be(body, &mut c)? as f64 / 4096.0;
                let dy = read_i16_be(body, &mut c)? as f64 / 4096.0;
                let dz = read_i16_be(body, &mut c)? as f64 / 4096.0;
                Ok(Some(WorldEvent::EntityMoveDelta { id, dx, dy, dz }))
            }
            0x42 => {
                // RemoveEntities: count (VarInt) + ids (VarInt[])
                let raw_count = read_varint(body, &mut c)?.max(0) as usize;
                let count = raw_count.min(body.len().saturating_sub(c));
                let mut ids = Vec::with_capacity(count.min(4096));
                for _ in 0..count {
                    ids.push(read_varint(body, &mut c)?);
                }
                Ok(Some(WorldEvent::EntityRemove { ids }))
            }
            0x5E => {
                // SetEntityVelocity (1.21.4): entity_id (VarInt), vx/vy/vz (i16 / 8000.0)
                let id = read_varint(body, &mut c)?;
                let vx = read_i16_be(body, &mut c)? as f32 / 8000.0;
                let vy = read_i16_be(body, &mut c)? as f32 / 8000.0;
                let vz = read_i16_be(body, &mut c)? as f32 / 8000.0;
                Ok(Some(WorldEvent::EntityVelocity { id, vx, vy, vz }))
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
                Ok(Some(WorldEvent::SetPassengers {
                    vehicle_id,
                    passenger_ids,
                }))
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
                    if c < body.len() {
                        c += 1;
                    } // friendly flags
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
                Ok(Some(WorldEvent::TeamUpdate {
                    name,
                    mode,
                    prefix,
                    suffix,
                    color,
                    entities,
                }))
            }
            0x43 => {
                // RemoveMobEffect (Java Play S2C): entity_id(VarInt), effect_id(VarInt)
                let entity_id = read_varint(body, &mut c)?;
                let effect_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::RemoveMobEffect {
                    entity_id,
                    effect_id,
                }))
            }
            0x7C => {
                // UpdateMobEffect (Java Play S2C): entity_id, effect_id, amplifier, duration, flags(u8)
                let entity_id = read_varint(body, &mut c)?;
                let effect_id = read_varint(body, &mut c)?;
                let amplifier = read_varint(body, &mut c)?;
                let duration = read_varint(body, &mut c)?;
                let flags = if c < body.len() { body[c] } else { 0 };
                Ok(Some(WorldEvent::UpdateMobEffect {
                    entity_id,
                    effect_id,
                    amplifier,
                    duration,
                    flags,
                }))
            }
            _ => Ok(None),
        }
    }
}
