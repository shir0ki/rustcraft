//! Java Edition Play-phase server-to-client (S2C) packet & chunk decoders (1.21.4/769 & 26.4.1/779).

use crate::chunk::{
    DecodedChunk, decode_chunk_sections, read_f32_be, read_f64_be, read_i32_be, read_i64_be,
};
use crate::conn::{VanillaClientConn, unpack_block_pos, unpack_section_pos};
use crate::nbt::{read_i16_be, read_uuid, skip_anonymous_nbt};
use crate::text::decode_text_component_lossy;
use crate::{BossBarAction, PlayerListDelta, ProtoError, WorldEvent, read_string, read_varint, read_varlong};

/// Authoritative Java `SynchronizePlayerPosition` payload including velocity and relative bitmask flags.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PlayerPositionSync {
    pub teleport_id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub relatives: i32,
}

impl PlayerPositionSync {
    pub const REL_X: i32 = 0x01;
    pub const REL_Y: i32 = 0x02;
    pub const REL_Z: i32 = 0x04;
    pub const REL_Y_ROT: i32 = 0x08;
    pub const REL_X_ROT: i32 = 0x10;
    pub const REL_DELTA_X: i32 = 0x20;
    pub const REL_DELTA_Y: i32 = 0x40;
    pub const REL_DELTA_Z: i32 = 0x80;
    pub const REL_ROTATE_DELTA: i32 = 0x100;

    /// Apply relative bitmask flags to current client position/velocity/rotation.
    pub fn apply_to(
        &self,
        cur_pos: [f64; 3],
        cur_vel: [f64; 3],
        cur_yaw: f32,
        cur_pitch: f32,
    ) -> ([f64; 3], [f64; 3], f32, f32) {
        let pos = [
            if (self.relatives & Self::REL_X) != 0 { cur_pos[0] + self.x } else { self.x },
            if (self.relatives & Self::REL_Y) != 0 { cur_pos[1] + self.y } else { self.y },
            if (self.relatives & Self::REL_Z) != 0 { cur_pos[2] + self.z } else { self.z },
        ];
        let yaw = if (self.relatives & Self::REL_Y_ROT) != 0 { cur_yaw + self.yaw } else { self.yaw };
        let pitch = if (self.relatives & Self::REL_X_ROT) != 0 {
            (cur_pitch + self.pitch).clamp(-90.0, 90.0)
        } else {
            self.pitch.clamp(-90.0, 90.0)
        };
        let (mut vx, vy, mut vz) = (
            if (self.relatives & Self::REL_DELTA_X) != 0 { cur_vel[0] + self.vx } else { self.vx },
            if (self.relatives & Self::REL_DELTA_Y) != 0 { cur_vel[1] + self.vy } else { self.vy },
            if (self.relatives & Self::REL_DELTA_Z) != 0 { cur_vel[2] + self.vz } else { self.vz },
        );
        if (self.relatives & Self::REL_ROTATE_DELTA) != 0 {
            let (s, c) = f64::from(yaw - cur_yaw).to_radians().sin_cos();
            let rvx = vx * c - vz * s;
            let rvz = vx * s + vz * c;
            vx = rvx;
            vz = rvz;
        }
        (pos, [vx, vy, vz], yaw, pitch)
    }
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
}

/// Single attribute base entry from Java `UpdateAttributes`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct EntityAttributeEntry {
    pub attribute_id: i32,
    pub base_value: f64,
    pub modifier_count: usize,
}

/// Parsed `UpdateAttributes` packet (movement speed, max health, etc.).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityAttributesPacket {
    pub entity_id: i32,
    pub entries: Vec<EntityAttributeEntry>,
}

impl VanillaClientConn {
    /// Protocol-aware Play packet decoder supporting both Java `26.4.1` (779) and `1.21.4` (769).
    pub fn parse_play_packet(&self, packet_id: i32, body: &[u8]) -> Result<Option<WorldEvent>, ProtoError> {
        if self.protocol_version >= 779 {
            Self::parse_play_event_779(packet_id, body)
        } else {
            Self::parse_play_event(packet_id, body)
        }
    }

    /// Strictly parse `SynchronizePlayerPosition` (`0x4A` on 779, `0x41` on 769) preserving velocity & relative flags.
    pub fn parse_player_position_sync(body: &[u8]) -> Result<PlayerPositionSync, ProtoError> {
        let mut c = 0;
        let teleport_id = read_varint(body, &mut c)?;
        let x = read_f64_be(body, &mut c)?;
        let y = read_f64_be(body, &mut c)?;
        let z = read_f64_be(body, &mut c)?;
        let vx = read_f64_be(body, &mut c)?;
        let vy = read_f64_be(body, &mut c)?;
        let vz = read_f64_be(body, &mut c)?;
        let yaw = read_f32_be(body, &mut c)?;
        let pitch = read_f32_be(body, &mut c)?;
        let relatives = read_i32_be(body, &mut c)?;
        if !x.is_finite() || !y.is_finite() || !z.is_finite()
            || !vx.is_finite() || !vy.is_finite() || !vz.is_finite()
            || !yaw.is_finite() || !pitch.is_finite()
        {
            return Err(ProtoError::UnexpectedEof);
        }
        Ok(PlayerPositionSync { teleport_id, x, y, z, vx, vy, vz, yaw, pitch, relatives })
    }

    /// Strictly parse `SectionBlocksUpdate` (`0x4D` on 769, `0x4E` multi-block) with bounded allocation.
    pub fn parse_section_blocks_update(body: &[u8]) -> Result<Vec<(i32, i32, i32, u32)>, ProtoError> {
        let mut c = 0;
        let packed_sp = read_i64_be(body, &mut c)?;
        let (sx, sy, sz) = unpack_section_pos(packed_sp);
        let raw_count = read_varint(body, &mut c)?;
        if raw_count < 0 || raw_count > 4096 {
            return Err(ProtoError::UnexpectedEof);
        }
        let count = raw_count as usize;
        let mut changes = Vec::with_capacity(count);
        for _ in 0..count {
            let entry = read_varlong(body, &mut c)? as u64;
            let state_id = (entry >> 12) as u32;
            let lx = ((entry >> 8) & 0xF) as i32;
            let lz = ((entry >> 4) & 0xF) as i32;
            let ly = (entry & 0xF) as i32;
            changes.push((sx * 16 + lx, sy * 16 + ly, sz * 16 + lz, state_id));
        }
        Ok(changes)
    }

    /// Parse Java `SetEntityData` safely, extracting flags/health/pose/custom_name and stopping cleanly
    /// on unrecognized serializer IDs without corrupting the packet stream.
    pub fn parse_set_entity_data(body: &[u8]) -> Result<EntityDataPacket, ProtoError> {
        let mut c = 0;
        let entity_id = read_varint(body, &mut c)?;
        let mut entries = Vec::new();
        let mut flags = None;
        let mut health = None;
        let mut pose = None;
        let mut custom_name = None;

        for _ in 0..64 {
            let Some(&idx) = body.get(c) else { break };
            c += 1;
            if idx == 0xFF {
                break;
            }
            let Ok(val_type) = read_varint(body, &mut c) else { break };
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
                    let Ok(v) = read_varint(body, &mut c) else { break };
                    EntityMetadataValue::VarInt(v)
                }
                2 => {
                    // LONG (VarLong)
                    if read_varlong(body, &mut c).is_err() { break; }
                    EntityMetadataValue::Skipped
                }
                3 => {
                    // FLOAT
                    let Ok(f) = read_f32_be(body, &mut c) else { break };
                    if idx == 9 && f.is_finite() {
                        health = Some(f);
                    }
                    EntityMetadataValue::Float(f)
                }
                4 => {
                    // STRING
                    if read_string(body, &mut c, 32_767).is_err() { break; }
                    EntityMetadataValue::Skipped
                }
                5 => {
                    // COMPONENT (NBT)
                    if skip_anonymous_nbt(body, &mut c).is_err() { break; }
                    EntityMetadataValue::Skipped
                }
                6 => {
                    // OPTIONAL_COMPONENT (bool + optional NBT text)
                    let Some(&present) = body.get(c) else { break };
                    c += 1;
                    if present != 0 {
                        let start = c;
                        let txt = crate::text::read_nbt_text_component(body, &mut c)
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
                8 => {
                    // BOOLEAN
                    let Some(&b) = body.get(c) else { break };
                    c += 1;
                    EntityMetadataValue::Bool(b != 0)
                }
                9 => {
                    // ROTATIONS (3x f32)
                    if c + 12 > body.len() { break; }
                    c += 12;
                    EntityMetadataValue::Skipped
                }
                10 => {
                    // BLOCK_POS (i64)
                    if c + 8 > body.len() { break; }
                    c += 8;
                    EntityMetadataValue::Skipped
                }
                11 => {
                    // OPTIONAL_BLOCK_POS
                    let Some(&present) = body.get(c) else { break };
                    c += 1;
                    if present != 0 {
                        if c + 8 > body.len() { break; }
                        c += 8;
                    }
                    EntityMetadataValue::Skipped
                }
                12 | 14 | 15 | 19 | 20 => {
                    // DIRECTION, BLOCK_STATE, OPTIONAL_BLOCK_STATE, OPTIONAL_UNSIGNED_INT, POSE
                    let Ok(v) = read_varint(body, &mut c) else { break };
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
                        if c + 16 > body.len() { break; }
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
        }

        Ok(EntityDataPacket { entity_id, entries, flags, health, pose, custom_name })
    }

    /// Parse Java `UpdateAttributes` safely (entity_id, base values, and modifier counts).
    pub fn parse_update_attributes(body: &[u8]) -> Result<EntityAttributesPacket, ProtoError> {
        let mut c = 0;
        let entity_id = read_varint(body, &mut c)?;
        let raw_count = read_varint(body, &mut c)?;
        if raw_count < 0 || raw_count > 128 {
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
            if raw_mods < 0 || raw_mods > 64 {
                return Err(ProtoError::UnexpectedEof);
            }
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
            }
            entries.push(EntityAttributeEntry {
                attribute_id,
                base_value,
                modifier_count: raw_mods as usize,
            });
        }
        Ok(EntityAttributesPacket { entity_id, entries })
    }

    /// Safely decode Java `DisguisedChat` text component without failing on fallback payloads.
    pub fn parse_disguised_chat(body: &[u8]) -> Result<String, ProtoError> {
        if body.is_empty() {
            return Err(ProtoError::UnexpectedEof);
        }
        let mut c = 0;
        let msg = crate::text::read_nbt_text_component(body, &mut c).unwrap_or_else(|_| {
            c = 0;
            decode_text_component_lossy(body, &mut c)
        });
        Ok(msg)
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
            0x32 => {
                // light_update (26.4.1 / Protocol 779): chunk_x, chunk_z, LightData
                let pkt = crate::light_packet::UpdateLightPacket::decode(body)?;
                let sky_mask = pkt.light.sky_y_mask.low_u64();
                let block_mask = pkt.light.block_y_mask.low_u64();
                Ok(Some(WorldEvent::ChunkLightUpdate {
                    chunk_x: pkt.chunk_x,
                    chunk_z: pkt.chunk_z,
                    sky_mask,
                    block_mask,
                    light: Some(pkt.light),
                }))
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
                let p = Self::parse_player_position_sync(body)?;
                Ok(Some(WorldEvent::Teleport {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    teleport_id: p.teleport_id,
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
                let raw_count = read_varint(body, &mut c)?;
                if raw_count < 0 {
                    return Err(ProtoError::UnexpectedEof);
                }
                let count = raw_count.min(128) as usize;
                let mut slots = Vec::with_capacity(count);
                for _ in 0..count {
                    let item_count = match read_varint(body, &mut c) {
                        Ok(v) => v,
                        Err(_) => break,
                    };
                    if item_count <= 0 {
                        slots.push((0, 0));
                    } else {
                        let Ok(item_id) = read_varint(body, &mut c) else { break; };
                        let Ok(added) = read_varint(body, &mut c) else { break; };
                        let Ok(removed) = read_varint(body, &mut c) else { break; };
                        slots.push((item_count, item_id));
                        if !(0..=32).contains(&added) || !(0..=32).contains(&removed) {
                            break;
                        }
                        // Skip common 1.21.4+ / 26.4.1 survival data components
                        let mut skip_ok = true;
                        for _ in 0..added {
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
                let item_count = read_varint(body, &mut c)?;
                let item_id = if item_count > 0 {
                    read_varint(body, &mut c)?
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
                let dimension_name = read_string(body, &mut c, 256)?;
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
                if let Ok(map_len) = read_varint(body, &mut c) {
                    if map_len > 0 {
                        let _clock_id = read_varint(body, &mut c).unwrap_or(0);
                        if let Ok(ticks) = read_varlong(body, &mut c) {
                            return Ok(Some(WorldEvent::TimeUpdate {
                                world_age,
                                time_of_day: ticks,
                            }));
                        }
                    }
                }
                // Empty clockUpdates is a gameTime-only heartbeat; never overwrite the active WorldClock time_of_day.
                Ok(None)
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
            0x16 => {
                // cookie_request (Play)
                Ok(Some(Self::parse_cookie_request_packet(body)?))
            }
            0x19 => {
                // custom_payload (Play)
                Ok(Some(Self::parse_custom_payload_packet(body)?))
            }
            0x52 => {
                // resource_pack_pop (26.4.1 official)
                Self::parse_play_event(0x49, body)
            }
            0x53 => {
                // resource_pack_push (26.4.1 official)
                Self::parse_play_event(0x4A, body)
            }
            0x7B => {
                // store_cookie (26.4.1 official)
                Ok(Some(Self::parse_store_cookie_packet(body)?))
            }
            0x85 => {
                // transfer (26.4.1 official)
                Self::parse_play_event(0x7A, body)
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
                let pkt = Self::parse_set_entity_data(body)?;
                Ok(pkt.flags.map(|flags| WorldEvent::EntityMetadataFlags {
                    entity_id: pkt.entity_id,
                    flags,
                }))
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
                        if has_sig {
                            if c + 256 > body.len() {
                                return Ok(None);
                            }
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
                let raw_slot_count = read_varint(body, &mut c)?;
                if raw_slot_count < 0 {
                    return Err(ProtoError::UnexpectedEof);
                }
                let slot_count = raw_slot_count.min(128) as usize;
                let mut slots = Vec::with_capacity(slot_count);
                for _ in 0..slot_count {
                    let Ok(item_count) = read_varint(body, &mut c) else { break };
                    if item_count <= 0 {
                        slots.push((0, 0));
                    } else {
                        let Ok(item_id) = read_varint(body, &mut c) else { break };
                        // Skip data-component prefix counts if present (0/0 for plain items).
                        let Ok(added) = read_varint(body, &mut c) else { break };
                        let Ok(removed) = read_varint(body, &mut c) else { break };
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
                    let start = c;
                    Some(
                        crate::text::read_nbt_text_component(body, &mut c).unwrap_or_else(|_| {
                            c = start;
                            decode_text_component_lossy(body, &mut c)
                        }),
                    )
                } else {
                    None
                };
                Ok(Some(WorldEvent::ResourcePackPush { uuid, url, hash, forced, prompt }))
            }
            0x14 => {
                // ContainerSetData (Java 1.21.4): window_id (VarInt), property (i16), value (i16)
                let window_id = read_varint(body, &mut c)?;
                let property = read_i16_be(body, &mut c)?;
                let value = read_i16_be(body, &mut c)?;
                Ok(Some(WorldEvent::ContainerSetData { window_id, property, value }))
            }
            0x15 => {
                // ContainerSetSlot (Java): window_id (VarInt), state_id (VarInt), slot (i16), item_count (VarInt), [item_id (VarInt)]
                let window_id = read_varint(body, &mut c)?;
                let state_id = read_varint(body, &mut c)?;
                let slot = read_i16_be(body, &mut c)?;
                let item_count = read_varint(body, &mut c)?;
                let item_id = if item_count > 0 {
                    read_varint(body, &mut c)?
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
            0x16 => {
                Ok(Some(Self::parse_cookie_request_packet(body)?))
            }
            0x19 => {
                Ok(Some(Self::parse_custom_payload_packet(body)?))
            }
            0x76 => {
                Ok(Some(Self::parse_store_cookie_packet(body)?))
            }
            0x7E => {
                Ok(Some(Self::parse_update_recipes_packet(body)?))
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
                let raw_count = read_varint(body, &mut c)?.max(0) as usize;
                let count = raw_count.min(body.len().saturating_sub(c));
                let mut ids = Vec::with_capacity(count.min(4096));
                for _ in 0..count {
                    ids.push(read_varint(body, &mut c)?);
                }
                Ok(Some(WorldEvent::EntityRemove { ids }))
            }
            0x4D => {
                let changes = Self::parse_section_blocks_update(body)?;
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
                // UpdateLight (Java Play S2C 1.21.4 / Protocol 769): strict LightData nibble decode.
                let pkt = crate::light_packet::UpdateLightPacket::decode(body)?;
                let sky_mask = pkt.light.sky_y_mask.low_u64();
                let block_mask = pkt.light.block_y_mask.low_u64();
                Ok(Some(WorldEvent::ChunkLightUpdate {
                    chunk_x: pkt.chunk_x,
                    chunk_z: pkt.chunk_z,
                    sky_mask,
                    block_mask,
                    light: Some(pkt.light),
                }))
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
                let changes = Self::parse_section_blocks_update(body)?;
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


    /// Decode a `BlockUpdate` packet (`0x09` in Play).
    pub fn parse_block_update(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let packed_pos = read_i64_be(body, &mut c)?;
        let (x, y, z) = unpack_block_pos(packed_pos);
        let state_id = read_varint(body, &mut c)? as u32;
        Ok(WorldEvent::BlockChanged { x, y, z, state_id })
    }

    /// Decode a standalone Play S2C `UpdateLight` packet (`26.4.1` / `1.21.4`).
    pub fn parse_update_light_packet(
        body: &[u8],
    ) -> Result<crate::light_packet::UpdateLightPacket, ProtoError> {
        crate::light_packet::UpdateLightPacket::decode(body)
    }

    /// Decode the trailing Vanilla `LightData` section from a `LevelChunkWithLight` packet body.
    pub fn parse_light_data_tail(
        body: &[u8],
        cursor: &mut usize,
    ) -> Result<crate::light_packet::LightData, ProtoError> {
        crate::light_packet::LightData::decode(body, cursor)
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
        if hm_count < 0 || (hm_count as usize) > body.len().saturating_sub(c) {
            return Err(ProtoError::Io(format!("invalid heightmap count: {hm_count}")));
        }
        for _ in 0..hm_count {
            let _hm_type = read_varint(body, &mut c)?;
            let longs_i32 = read_varint(body, &mut c)?;
            if longs_i32 < 0 {
                return Err(ProtoError::Io(format!("negative heightmap longs: {longs_i32}")));
            }
            let bytes = (longs_i32 as usize)
                .checked_mul(8)
                .ok_or(ProtoError::UnexpectedEof)?;
            let end = c.checked_add(bytes).ok_or(ProtoError::UnexpectedEof)?;
            if end > body.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            c = end;
        }
        let data_len_i32 = read_varint(body, &mut c)?;
        if data_len_i32 < 0 {
            return Err(ProtoError::Io(format!("negative chunk data_len: {data_len_i32}")));
        }
        let data_len = data_len_i32 as usize;
        let data_end = c.checked_add(data_len).ok_or(ProtoError::UnexpectedEof)?;
        if data_end > body.len() {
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
