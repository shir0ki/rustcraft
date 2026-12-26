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
    Text(String),
    OptText(Option<String>),
    Slot(EntitySlotData),
    VillagerData {
        villager_type: i32,
        profession: i32,
        level: i32,
    },
    Vector3([f32; 3]),
    Quaternion([f32; 4]),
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
    pub is_baby: Option<bool>,
    pub creeper_state: Option<i32>,
    /// Player metadata index 17 (`DATA_PLAYER_MODE_CUSTOMISATION`) bitmask.
    pub skin_layers_mask: Option<u8>,
    /// Mob-specific byte bitfield at index 17 (e.g., Sheep wool+sheared `0x10`, TamableAnimal tamed `0x04`, Bee nectar `0x08`).
    pub mob_data_byte: Option<u8>,
    /// Mob-specific boolean state at index 17 (e.g., Creeper powered, Ghast shooting, Enderman screaming, Pig saddled).
    pub mob_bool_flag: Option<bool>,
    /// Mob variant / state VarInt (Villager profession, Cat/Wolf/Frog/Pig/Cow/Chicken variant, Fox type, Copper Golem oxidation, Wither invuln).
    pub variant_id: Option<i32>,
    /// `minecraft:text_display` text component (index 23).
    pub display_text: Option<String>,
    /// `Display` entity translation vector (index 11).
    pub display_translation: Option<[f32; 3]>,
    /// `Display` entity scale vector (index 12).
    pub display_scale: Option<[f32; 3]>,
    /// `Display` entity left rotation quaternion (index 13).
    pub display_left_rot: Option<[f32; 4]>,
    /// `Display` entity right rotation quaternion (index 14).
    pub display_right_rot: Option<[f32; 4]>,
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
        Self::parse_set_entity_data_with_registry(body, None)
    }

    pub fn parse_set_entity_data_with_registry(
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<EntityDataPacket, ProtoError> {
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
        let mut is_baby = None;
        let mut creeper_state = None;
        let mut skin_layers_mask = None;
        let mut mob_data_byte = None;
        let mut mob_bool_flag = None;
        let mut variant_id = None;
        let mut display_text = None;
        let mut display_translation = None;
        let mut display_scale = None;
        let mut display_left_rot = None;
        let mut display_right_rot = None;
        let mut stop_after_entry = false;

        for _ in 0..255 {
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
                    } else if idx == 17 {
                        skin_layers_mask = Some(b);
                        mob_data_byte = Some(b);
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
                    } else if idx == 16 {
                        creeper_state = Some(v);
                    } else if matches!(idx, 17..=19) {
                        variant_id = Some(v);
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
                    // COMPONENT (NBT text component — e.g., TextDisplay index 23)
                    let start = c;
                    let txt = crate::text_component::read_nbt_text_component(body, &mut c)
                        .unwrap_or_else(|_| {
                            c = start;
                            let _ = skip_anonymous_nbt(body, &mut c);
                            String::new()
                        });
                    if idx == 23 && !txt.is_empty() {
                        display_text = Some(txt.clone());
                    }
                    EntityMetadataValue::Text(txt)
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
                        let (comps, parse_ok) =
                            super::inventory::decode_slot_components_26_4_1_with_registry(
                                body, &mut c, 0, registry,
                            );
                        if !parse_ok {
                            stop_after_entry = true;
                        }
                        let enchanted = comps
                            .as_ref()
                            .is_some_and(|dc| !dc.enchantments.is_empty());
                        EntitySlotData {
                            count,
                            item_id,
                            enchanted,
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
                    if idx == 16 {
                        is_baby = Some(b != 0);
                    } else if idx == 17 {
                        mob_bool_flag = Some(b != 0);
                    }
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
                16 => {
                    // COMPOUND_TAG (anonymous NBT)
                    if skip_anonymous_nbt(body, &mut c).is_err() {
                        break;
                    }
                    EntityMetadataValue::Skipped
                }
                18 => {
                    // VILLAGER_DATA (type: VarInt, profession: VarInt, level: VarInt)
                    let Ok(villager_type) = read_varint(body, &mut c) else {
                        break;
                    };
                    let Ok(profession) = read_varint(body, &mut c) else {
                        break;
                    };
                    let Ok(level) = read_varint(body, &mut c) else {
                        break;
                    };
                    variant_id = Some(profession);
                    EntityMetadataValue::VillagerData {
                        villager_type,
                        profession,
                        level,
                    }
                }
                21 | 22 | 23 | 25 | 26 | 27 => {
                    // CAT_VARIANT, WOLF_VARIANT, FROG_VARIANT, PAINTING_VARIANT, SNIFFER_STATE, ARMADILLO_STATE
                    // (+ 26.4.1 PIG/COW/CHICKEN/COPPER_GOLEM VarInt/Holder variants)
                    let Ok(v) = read_varint(body, &mut c) else {
                        break;
                    };
                    if val_type == 25 {
                        painting_variant = Some(v);
                    } else {
                        variant_id = Some(v);
                    }
                    EntityMetadataValue::VarInt(v)
                }
                24 => {
                    // OPTIONAL_GLOBAL_POS (bool + optional (Identifier dimension + i64 pos))
                    let Some(&present) = body.get(c) else { break };
                    c += 1;
                    if present != 0 {
                        if read_string(body, &mut c, 256).is_err() || c + 8 > body.len() {
                            break;
                        }
                        c += 8;
                    }
                    EntityMetadataValue::Skipped
                }
                28 => {
                    // VECTOR3 (3x f32 = 12 bytes, used by Display Entities)
                    let (Ok(x), Ok(y), Ok(z)) = (
                        read_f32_be(body, &mut c),
                        read_f32_be(body, &mut c),
                        read_f32_be(body, &mut c),
                    ) else {
                        break;
                    };
                    let vec3 = [x, y, z];
                    if idx == 11 {
                        display_translation = Some(vec3);
                    } else if idx == 12 {
                        display_scale = Some(vec3);
                    }
                    EntityMetadataValue::Vector3(vec3)
                }
                29 => {
                    // QUATERNION (4x f32 = 16 bytes, used by Display Entities)
                    let (Ok(x), Ok(y), Ok(z), Ok(w)) = (
                        read_f32_be(body, &mut c),
                        read_f32_be(body, &mut c),
                        read_f32_be(body, &mut c),
                        read_f32_be(body, &mut c),
                    ) else {
                        break;
                    };
                    let quat = [x, y, z, w];
                    if idx == 13 {
                        display_left_rot = Some(quat);
                    } else if idx == 14 {
                        display_right_rot = Some(quat);
                    }
                    EntityMetadataValue::Quaternion(quat)
                }
                _ => {
                    // Stop cleanly on unknown/exotic serializer (e.g., complex Particle payload)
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
            is_baby,
            creeper_state,
            skin_layers_mask,
            mob_data_byte,
            mob_bool_flag,
            variant_id,
            display_text,
            display_translation,
            display_scale,
            display_left_rot,
            display_right_rot,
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
    pub(super) fn parse_entity_event_779_with_registry(
        packet_id: i32,
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x01 => Self::parse_entity_event_with_registry(0x01, body, registry), // add_entity
            0x02 => Self::parse_entity_event_with_registry(0x02, body, registry), // animate (26.4.1 official)
            0x23 => Self::parse_entity_event_with_registry(0x1E, body, registry), // entity_event (26.4.1 official)
            0x39 => Ok(None),                                                     // move_entity_rot (no-op)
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
                // set_entity_data (26.4.1 official): entity_id + metadata entries
                Self::parse_entity_event_with_registry(0x5C, body, registry)
            }
            0x68 => {
                // set_entity_motion (26.4.1 official): entity_id (VarInt), velocity (LpVec3)
                let id = read_varint(body, &mut c)?;
                let (vx, vy, vz) = read_lp_vec3(body, &mut c)?;
                Ok(Some(WorldEvent::EntityVelocity {
                    id,
                    vx: vx as f32,
                    vy: vy as f32,
                    vz: vz as f32,
                }))
            }
            0x69 => {
                // set_equipment (26.4.1 official): entity_id + slot/item pairs
                Self::parse_entity_event_with_registry(0x5F, body, registry)
            }
            0x6E => {
                // set_passengers (26.4.1 official): vehicle_id (VarInt) + passenger_ids[]
                Ok(Some(Self::parse_set_passengers_packet(body)?))
            }
            0x70 => {
                // set_player_team (26.4.1 official)
                Self::parse_entity_event_with_registry(0x67, body, registry)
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

    pub(super) fn parse_entity_event_with_registry(
        packet_id: i32,
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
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
                let pkt = Self::parse_set_entity_data_with_registry(body, registry)?;
                let has_mob_ext = pkt.mob_bool_flag.is_some()
                    || pkt.variant_id.is_some()
                    || pkt.health.is_some();
                let present_count = usize::from(pkt.flags.is_some())
                    + usize::from(pkt.item_slot.is_some())
                    + usize::from(pkt.item_frame_rotation.is_some())
                    + usize::from(pkt.painting_variant.is_some())
                    + usize::from(pkt.is_baby.is_some())
                    + usize::from(pkt.creeper_state.is_some())
                    + usize::from(pkt.skin_layers_mask.is_some());
                if present_count >= 2 || has_mob_ext {
                    Ok(Some(WorldEvent::EntityDataBatch {
                        entity_id: pkt.entity_id,
                        flags: pkt.flags,
                        item_slot: pkt
                            .item_slot
                            .map(|s| (s.item_id, s.count, s.enchanted)),
                        item_frame_rotation: pkt.item_frame_rotation.map(|r| (r & 7) as u8),
                        painting_variant: pkt.painting_variant,
                        is_baby: pkt.is_baby,
                        creeper_state: pkt.creeper_state,
                        skin_layers_mask: pkt.skin_layers_mask,
                        mob_data_byte: pkt.mob_data_byte,
                        mob_bool_flag: pkt.mob_bool_flag,
                        variant_id: pkt.variant_id,
                        health: pkt.health,
                    }))
                } else if let Some(flags) = pkt.flags {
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
                } else if let Some(is_baby) = pkt.is_baby {
                    Ok(Some(WorldEvent::EntityBabyFlag {
                        entity_id: pkt.entity_id,
                        is_baby,
                    }))
                } else if let Some(state) = pkt.creeper_state {
                    Ok(Some(WorldEvent::EntityCreeperState {
                        entity_id: pkt.entity_id,
                        state,
                    }))
                } else if let Some(mask) = pkt.skin_layers_mask {
                    Ok(Some(WorldEvent::EntitySkinLayers {
                        entity_id: pkt.entity_id,
                        mask,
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
                        let Ok(id) = read_varint(body, &mut c) else {
                            break;
                        };
                        slots.push((slot, id));
                        let (_, comp_ok) =
                            super::inventory::decode_slot_components_26_4_1_with_registry(
                                body, &mut c, 0, registry,
                            );
                        if !comp_ok {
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
            0x65 => {
                // SetPassengers (1.21.4 Play S2C): vehicle_id (VarInt), count (VarInt), passenger_ids[]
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
            0x67 => {
                // SetPlayerTeam (1.21.4 Play S2C): name(String), mode(u8), [meta], [entities]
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

#[cfg(test)]
mod v10_entity_metadata_serializer_tests {
    use super::*;

    #[test]
    fn set_entity_data_continues_past_villager_global_pos_vec3_and_quaternion() {
        let mut body = Vec::new();
        body.push(7); // entity_id = 7
        // Entry 1: idx=18, type=18 (VILLAGER_DATA: 3 VarInts)
        body.extend_from_slice(&[18, 18, 1, 2, 3]);
        // Entry 2: idx=19, type=24 (OPTIONAL_GLOBAL_POS: present=1, dim="minecraft:overworld", pos=0i64)
        body.extend_from_slice(&[19, 24, 1]);
        let dim = b"minecraft:overworld";
        body.push(dim.len() as u8);
        body.extend_from_slice(dim);
        body.extend_from_slice(&0i64.to_be_bytes());
        // Entry 3: idx=11, type=28 (VECTOR3: 12 bytes)
        body.extend_from_slice(&[11, 28]);
        body.extend_from_slice(&[0u8; 12]);
        // Entry 4: idx=13, type=29 (QUATERNION: 16 bytes)
        body.extend_from_slice(&[13, 29]);
        body.extend_from_slice(&[0u8; 16]);
        // Entry 5: idx=6, type=20 (POSE = 5 crouching)
        body.extend_from_slice(&[6, 20, 5]);
        // Terminator
        body.push(0xFF);

        let pkt = VanillaClientConn::parse_set_entity_data(&body).expect("must decode without truncating");
        assert_eq!(pkt.entity_id, 7);
        assert_eq!(pkt.pose, Some(5));
        assert_eq!(pkt.entries.len(), 5);
    }
}

#[cfg(test)]
mod v13_entity_data_batch_tests {
    use super::*;
    use crate::write_varint;

    #[test]
    fn set_entity_data_with_multiple_fields_emits_aggregated_batch() {
        let mut body = Vec::new();
        write_varint(&mut body, 42);
        // idx 0: BYTE flags = 0x01 (on fire)
        body.push(0);
        write_varint(&mut body, 0);
        body.push(0x01);
        // idx 16: BOOLEAN is_baby = true
        body.push(16);
        write_varint(&mut body, 8);
        body.push(1);
        body.push(0xFF);

        let ev = VanillaClientConn::parse_play_event(0x5C, &body)
            .expect("decode")
            .expect("event");
        match ev {
            WorldEvent::EntityDataBatch {
                entity_id,
                flags,
                is_baby,
                ..
            } => {
                assert_eq!(entity_id, 42);
                assert_eq!(flags, Some(0x01));
                assert_eq!(is_baby, Some(true));
            }
            other => panic!("expected EntityDataBatch, got {other:?}"),
        }
    }

    #[test]
    fn protocol_779_decodes_entity_data_equipment_animate_and_event() {
        // 0x66 set_entity_data
        let mut data_body = Vec::new();
        write_varint(&mut data_body, 99);
        data_body.push(0);
        write_varint(&mut data_body, 0);
        data_body.push(0x40); // glowing
        data_body.push(0xFF);
        let ev_data = VanillaClientConn::parse_play_event_779(0x66, &data_body)
            .expect("779 set_entity_data")
            .expect("some");
        assert!(matches!(
            ev_data,
            WorldEvent::EntityMetadataFlags {
                entity_id: 99,
                flags: 0x40
            }
        ));

        // 0x69 set_equipment
        let mut eq_body = Vec::new();
        write_varint(&mut eq_body, 99);
        eq_body.push(0); // mainhand, no more
        write_varint(&mut eq_body, 1); // count
        write_varint(&mut eq_body, 850); // item_id
        write_varint(&mut eq_body, 0);
        write_varint(&mut eq_body, 0);
        let ev_eq = VanillaClientConn::parse_play_event_779(0x69, &eq_body)
            .expect("779 set_equipment")
            .expect("some");
        assert!(matches!(
            ev_eq,
            WorldEvent::EntityEquipment { entity_id: 99, .. }
        ));

        // 0x02 animate
        let mut anim_body = Vec::new();
        write_varint(&mut anim_body, 99);
        anim_body.push(0); // swing main arm
        let ev_anim = VanillaClientConn::parse_play_event_779(0x02, &anim_body)
            .expect("779 animate")
            .expect("some");
        assert!(matches!(
            ev_anim,
            WorldEvent::EntityAnimation {
                id: 99,
                animation: 0
            }
        ));

        // 0x23 entity_event
        let mut ev_body = Vec::new();
        ev_body.extend_from_slice(&99i32.to_be_bytes());
        ev_body.push(35); // totem
        let ev_status = VanillaClientConn::parse_play_event_779(0x23, &ev_body)
            .expect("779 entity_event")
            .expect("some");
        assert!(matches!(
            ev_status,
            WorldEvent::EntityEvent { id: 99, status: 35 }
        ));
    }

    #[test]
    fn decodes_display_transforms_villager_data_and_mob_substates() {
        let mut body = Vec::new();
        write_varint(&mut body, 55);
        // index 11: VECTOR3 translation (val_type = 28)
        body.push(11);
        write_varint(&mut body, 28);
        for f in [1.5_f32, 2.0, -0.5] {
            body.extend_from_slice(&f.to_be_bytes());
        }
        // index 13: QUATERNION left_rotation (val_type = 29)
        body.push(13);
        write_varint(&mut body, 29);
        for f in [0.0_f32, std::f32::consts::FRAC_1_SQRT_2, 0.0, std::f32::consts::FRAC_1_SQRT_2] {
            body.extend_from_slice(&f.to_be_bytes());
        }
        // index 17: BYTE mob_data_byte (e.g. sheared red sheep = 0x10 | 14)
        body.push(17);
        write_varint(&mut body, 0);
        body.push(0x1E);
        // index 17: BOOL mob_bool_flag (e.g. charged creeper = true)
        body.push(17);
        write_varint(&mut body, 8);
        body.push(1);
        // index 18: VILLAGER_DATA (val_type = 18: type=2, profession=5, level=3)
        body.push(18);
        write_varint(&mut body, 18);
        write_varint(&mut body, 2);
        write_varint(&mut body, 5);
        write_varint(&mut body, 3);
        // index 23: COMPONENT (val_type = 5: anonymous TAG_String "Hello")
        body.push(23);
        write_varint(&mut body, 5);
        body.push(8); // TAG_String
        body.extend_from_slice(&5u16.to_be_bytes());
        body.extend_from_slice(b"Hello");
        body.push(0xFF);

        let pkt = VanillaClientConn::parse_set_entity_data(&body).expect("parse entity data");
        assert_eq!(pkt.entity_id, 55);
        assert_eq!(pkt.display_translation, Some([1.5, 2.0, -0.5]));
        assert_eq!(pkt.display_left_rot, Some([0.0, std::f32::consts::FRAC_1_SQRT_2, 0.0, std::f32::consts::FRAC_1_SQRT_2]));
        assert_eq!(pkt.mob_data_byte, Some(0x1E));
        assert_eq!(pkt.mob_bool_flag, Some(true));
        assert_eq!(pkt.variant_id, Some(5));
        assert_eq!(pkt.display_text.as_deref(), Some("Hello"));
        assert!(pkt.entries.iter().any(|e| matches!(
            e.value,
            EntityMetadataValue::VillagerData {
                villager_type: 2,
                profession: 5,
                level: 3
            }
        )));
    }
}

/// Decode Java 26.4.1 `Vec3.LP_STREAM_CODEC` (low-precision packed 3D velocity vector).
fn read_lp_vec3(buf: &[u8], cursor: &mut usize) -> Result<(f64, f64, f64), ProtoError> {
    if *cursor >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let flags = buf[*cursor];
    *cursor += 1;
    if flags == 0 {
        return Ok((0.0, 0.0, 0.0));
    }
    if *cursor + 5 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let b1 = buf[*cursor] as u64;
    *cursor += 1;
    let hi = u32::from_be_bytes([
        buf[*cursor],
        buf[*cursor + 1],
        buf[*cursor + 2],
        buf[*cursor + 3],
    ]) as u64;
    *cursor += 4;
    let packed: u64 = (hi << 16) | (b1 << 8) | (flags as u64);
    let mut scale: i64 = (flags & 0x03) as i64;
    if (flags & 0x04) != 0 {
        let extra = read_varint(buf, cursor)? as i64;
        scale |= extra << 2;
    }
    let unpack = |bits: u64| -> f64 {
        let q = (bits & 0x7FFF) as f64;
        ((q / 16383.5) - 1.0) * (scale as f64)
    };
    Ok((
        unpack(packed >> 3),
        unpack(packed >> 18),
        unpack(packed >> 33),
    ))
}
