//! World, chunk, block update, light, explosion & world-border packet decoders + block entity NBT parsing.

use crate::chunk::{
    DecodedChunk, decode_chunk_sections, read_f32_be, read_f64_be, read_i32_be, read_i64_be,
};
use crate::conn::{VanillaClientConn, unpack_block_pos, unpack_section_pos};
use crate::{ParticleExtra, ProtoError, WorldEvent, read_string, read_varint, read_varlong};

/// Authoritative Java `SynchronizePlayerPosition` payload including velocity and relative bitmask flags.
impl VanillaClientConn {
    pub fn parse_section_blocks_update(
        body: &[u8],
    ) -> Result<Vec<(i32, i32, i32, u32)>, ProtoError> {
        let mut c = 0;
        let packed_sp = read_i64_be(body, &mut c)?;
        let (sx, sy, sz) = unpack_section_pos(packed_sp);
        let raw_count = read_varint(body, &mut c)?;
        if !(0..=4096).contains(&raw_count) {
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
    pub fn parse_explode_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0;
        let x = read_f64_be(body, &mut c)?;
        let y = read_f64_be(body, &mut c)?;
        let z = read_f64_be(body, &mut c)?;
        let mut knockback = None;
        if c + 9 <= body.len() {
            let mut c2 = c + 8; // skip radius (f32) + block_count (i32)
            let has_kb = body[c2] != 0;
            c2 += 1;
            if has_kb && c2 + 24 <= body.len() {
                if let (Ok(kx), Ok(ky), Ok(kz)) = (
                    read_f64_be(body, &mut c2),
                    read_f64_be(body, &mut c2),
                    read_f64_be(body, &mut c2),
                ) {
                    if kx.is_finite() && ky.is_finite() && kz.is_finite() {
                        knockback = Some([kx, ky, kz]);
                    }
                }
            }
        } else if c < body.len() {
            let has_kb = body[c] != 0;
            c += 1;
            if has_kb && c + 24 <= body.len() {
                if let (Ok(kx), Ok(ky), Ok(kz)) = (
                    read_f64_be(body, &mut c),
                    read_f64_be(body, &mut c),
                    read_f64_be(body, &mut c),
                ) {
                    if kx.is_finite() && ky.is_finite() && kz.is_finite() {
                        knockback = Some([kx, ky, kz]);
                    }
                }
            }
        }
        Ok(WorldEvent::Explosion { x, y, z, knockback })
    }

    /// N18 (v187): Decode Java `SetPassengers` (`vehicle_id`, `count`, `passenger_ids[]`).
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
    pub fn parse_chunk_packet(
        &self,
        body: &[u8],
        section_count: usize,
    ) -> Result<DecodedChunk, ProtoError> {
        if self.protocol_version >= 779 {
            Self::parse_chunk_data_779(body, section_count)
        } else {
            Self::parse_chunk_data(body, section_count)
        }
    }

    pub fn parse_chunk_data_779(
        body: &[u8],
        section_count: usize,
    ) -> Result<DecodedChunk, ProtoError> {
        let mut c = 0;
        let chunk_x = read_i32_be(body, &mut c)?;
        let chunk_z = read_i32_be(body, &mut c)?;
        let hm_count = read_varint(body, &mut c)?;
        if hm_count < 0 {
            return Err(ProtoError::Io(format!(
                "negative heightmap count: {hm_count}"
            )));
        }
        for _ in 0..hm_count {
            let _hm_type = read_varint(body, &mut c)?;
            let longs_raw = read_varint(body, &mut c)?;
            if longs_raw < 0 {
                return Err(ProtoError::Io(format!(
                    "negative heightmap long_count: {longs_raw}"
                )));
            }
            let bytes = (longs_raw as usize)
                .checked_mul(8)
                .ok_or_else(|| ProtoError::Io("heightmap byte length overflow".to_owned()))?;
            if c.checked_add(bytes).is_none_or(|end| end > body.len()) {
                return Err(ProtoError::UnexpectedEof);
            }
            c += bytes;
        }
        let data_len_raw = read_varint(body, &mut c)?;
        if data_len_raw < 0 {
            return Err(ProtoError::Io(format!(
                "negative chunk data_len: {data_len_raw}"
            )));
        }
        let data_len = data_len_raw as usize;
        if c.checked_add(data_len).is_none_or(|end| end > body.len()) {
            return Err(ProtoError::UnexpectedEof);
        }
        let sections =
            crate::chunk::decode_chunk_sections_779(&body[c..c + data_len], section_count)?;
        c += data_len;
        let block_entities = parse_chunk_block_entities(body, &mut c, chunk_x, chunk_z);
        let light = if c < body.len() {
            let mut c779 = c;
            crate::light_packet::LightData::decode_779(body, &mut c779)
                .inspect(|_| {
                    c = c779;
                })
                .or_else(|_| Self::parse_light_data_tail(body, &mut c))
                .ok()
        } else {
            None
        };
        Ok(DecodedChunk {
            chunk_x,
            chunk_z,
            sections,
            block_entities,
            light,
        })
    }

    pub fn parse_chunk_data(body: &[u8], section_count: usize) -> Result<DecodedChunk, ProtoError> {
        let mut c = 0;
        let chunk_x = read_i32_be(body, &mut c)?;
        let chunk_z = read_i32_be(body, &mut c)?;
        // Skip heightmap array (VarInt count + entries).
        let hm_count = read_varint(body, &mut c)?;
        if hm_count < 0 || (hm_count as usize) > body.len().saturating_sub(c) {
            return Err(ProtoError::Io(format!(
                "invalid heightmap count: {hm_count}"
            )));
        }
        for _ in 0..hm_count {
            let _hm_type = read_varint(body, &mut c)?;
            let longs_i32 = read_varint(body, &mut c)?;
            if longs_i32 < 0 {
                return Err(ProtoError::Io(format!(
                    "negative heightmap longs: {longs_i32}"
                )));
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
            return Err(ProtoError::Io(format!(
                "negative chunk data_len: {data_len_i32}"
            )));
        }
        let data_len = data_len_i32 as usize;
        let data_end = c.checked_add(data_len).ok_or(ProtoError::UnexpectedEof)?;
        if data_end > body.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let sections = decode_chunk_sections(&body[c..c + data_len], section_count)?;
        c += data_len;
        let block_entities = parse_chunk_block_entities(body, &mut c, chunk_x, chunk_z);
        let light = if c < body.len() {
            Self::parse_light_data_tail(body, &mut c).ok()
        } else {
            None
        };
        Ok(DecodedChunk {
            chunk_x,
            chunk_z,
            sections,
            block_entities,
            light,
        })
    }

    pub(super) fn parse_world_event_779_with_registry(
        packet_id: i32,
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x04 => {
                // block_changed_ack (26.4.1): sequence (VarInt)
                let sequence = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::BlockChangedAck { sequence }))
            }
            0x09 => {
                // block_update: packed pos (i64), block_state (VarInt)
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                let state_id = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::BlockChanged {
                    x,
                    y,
                    z,
                    state_id: state_id as u32,
                }))
            }
            0x0C => {
                let batch_size = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ChunkBatchFinished { batch_size }))
            }
            0x24 => {
                // entity_position_sync (26.4.1): entity_id (VarInt), PositionPath (type VarInt: 0=Linear(x,y,z), 1=Stepped(count, [x,y,z,ticks]...))
                let id = read_varint(body, &mut c)?;
                let path_type = read_varint(body, &mut c)?;
                let (x, y, z) = if path_type == 0 {
                    (
                        read_f64_be(body, &mut c)?,
                        read_f64_be(body, &mut c)?,
                        read_f64_be(body, &mut c)?,
                    )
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
            0x2F => {
                // level_chunk_with_light (raw chunk bytes parsed via parse_chunk_data)
                Ok(None)
            }
            0x32 => {
                // light_update (26.4.1 / Protocol 779): chunk_x, chunk_z, LightData (byte-array BitSet)
                let pkt = crate::light_packet::UpdateLightPacket::decode_779(body)
                    .or_else(|_| crate::light_packet::UpdateLightPacket::decode(body))?;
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
            0x06 => Self::parse_world_event_with_registry(0x06, body, registry), // block_destruction
            0x07 => Self::parse_world_event_with_registry(0x07, body, registry), // block_entity_data
            0x08 => Self::parse_world_event_with_registry(0x08, body, registry), // block_event
            0x27 => {
                // forget_level_chunk (26.4.1): chunk_z (i32), chunk_x (i32)
                let chunk_z = read_i32_be(body, &mut c)?;
                let chunk_x = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::ChunkUnload { chunk_x, chunk_z }))
            }
            0x28 => {
                // game_event (26.4.1): event (u8), value (f32)
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let event = body[c];
                c += 1;
                let value = read_f32_be(body, &mut c)?;
                Ok(Some(WorldEvent::GameEvent { event, value }))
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
            0x2D => {
                // initialize_border (26.4.1 official)
                Self::parse_world_event_with_registry(0x25, body, registry)
            }
            0x30 => {
                // level_event (26.4.1 official)
                Self::parse_world_event_with_registry(0x29, body, registry)
            }
            0x31 => {
                // level_particles (26.4.1 official)
                Self::parse_world_event_with_registry(0x2A, body, registry)
            }
            0x35 => {
                // map_item_data (26.4.1 official)
                Self::parse_world_event_with_registry(0x2D, body, registry)
            }
            0x52 => {
                // resource_pack_pop (26.4.1 official)
                Self::parse_system_event(0x48, body)
            }
            0x57 => {
                // section_blocks_update (26.4.1 official): multi-block change
                Self::parse_world_event_with_registry(0x4D, body, registry)
            }
            0x5B => {
                // set_border_center (26.4.1 official)
                Self::parse_world_event_with_registry(0x52, body, registry)
            }
            0x5C => {
                // set_border_lerp_size (26.4.1 official)
                Self::parse_world_event_with_registry(0x53, body, registry)
            }
            0x5D => {
                // set_border_size (26.4.1 official)
                Self::parse_world_event_with_registry(0x51, body, registry)
            }
            0x77 => {
                // sound_entity (26.4.1 official)
                Self::parse_chat_ui_event(0x6F, body)
            }
            0x78 => {
                // sound (26.4.1 official)
                Self::parse_world_event_with_registry(0x6E, body, registry)
            }
            0x7A => {
                // stop_sound (26.4.1 official)
                Self::parse_world_event_with_registry(0x71, body, registry)
            }
            0x8D => {
                // server_links (26.4.1 official)
                Self::parse_entity_event_with_registry(0x7D, body, registry)
            }
            _ => Ok(None),
        }
    }

    pub(super) fn parse_world_event_with_registry(
        packet_id: i32,
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        match packet_id {
            0x04 => {
                // BlockChangedAck (Java Play S2C): sequence (VarInt)
                let sequence = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::BlockChangedAck { sequence }))
            }
            0x06 => {
                // BlockDestruction (1.21.4): entity_id (VarInt), packed pos (i64), destroy_stage (u8)
                let entity_id = read_varint(body, &mut c)?;
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                if c >= body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let stage = body[c];
                Ok(Some(WorldEvent::BlockDestruction {
                    entity_id,
                    x,
                    y,
                    z,
                    stage,
                }))
            }
            0x07 => {
                // BlockEntityData: packed pos (i64), type (VarInt), anonymous Network NBT compound
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                let kind = read_varint(body, &mut c)?;
                let nbt = if c < body.len() {
                    parse_block_entity_nbt_root_ex(body, &mut c).unwrap_or_default()
                } else {
                    ParsedBlockEntityNbt::default()
                };
                Ok(Some(WorldEvent::BlockEntityData {
                    x,
                    y,
                    z,
                    kind,
                    sign_text: nbt.sign_text,
                    banner_patterns: nbt.banner_patterns,
                    campfire_items: nbt.campfire_items,
                    spawner_entity: nbt.spawner_entity,
                    command_block: nbt.command_block,
                    structure_block: nbt.structure_block,
                }))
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
                Ok(Some(WorldEvent::BlockEvent {
                    x,
                    y,
                    z,
                    action_id,
                    action_param,
                    block_type,
                }))
            }
            0x71 => {
                // N32 (v201): StopSound: flags(u8: 0x01=category, 0x02=sound_name)
                let mut c = 0usize;
                if body.is_empty() {
                    return Ok(Some(WorldEvent::StopSound {
                        category: None,
                        sound_name: None,
                    }));
                }
                let flags = body[c];
                c += 1;
                let category = if (flags & 0x01) != 0 {
                    Some(read_varint(body, &mut c).unwrap_or(0).clamp(0, 9))
                } else {
                    None
                };
                let sound_name = if (flags & 0x02) != 0 {
                    read_string(body, &mut c, 256).ok()
                } else {
                    None
                };
                Ok(Some(WorldEvent::StopSound {
                    category,
                    sound_name,
                }))
            }
            0x0C => {
                // ChunkBatchFinished: batch_size (VarInt)
                let batch_size = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::ChunkBatchFinished { batch_size }))
            }
            0x29 => {
                // LevelEvent (1.21.4): event (i32), packed pos (i64), data (i32)
                let event = read_i32_be(body, &mut c)?;
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                let data = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::LevelEvent {
                    event,
                    x,
                    y,
                    z,
                    data,
                }))
            }
            0x21 => {
                // ForgetLevelChunk (1.21.4): packed ChunkPos long -> chunk_z (i32) then chunk_x (i32)
                let chunk_z = read_i32_be(body, &mut c)?;
                let chunk_x = read_i32_be(body, &mut c)?;
                Ok(Some(WorldEvent::ChunkUnload { chunk_x, chunk_z }))
            }
            0x2D => {
                // W54: MapItemData (map_id, scale, locked, optional decorations, optional patch rect)
                let map_id = read_varint(body, &mut c)?;
                let read_b = |buf: &[u8], cur: &mut usize| -> Result<u8, ProtoError> {
                    if *cur >= buf.len() {
                        return Err(ProtoError::UnexpectedEof);
                    }
                    let b = buf[*cur];
                    *cur += 1;
                    Ok(b)
                };
                let scale = read_b(body, &mut c)?;
                let locked = read_b(body, &mut c)? != 0;
                let has_decorations = read_b(body, &mut c)? != 0;
                let mut decorations = Vec::new();
                if has_decorations {
                    let count = read_varint(body, &mut c)?.clamp(0, 256) as usize;
                    for _ in 0..count {
                        let icon_type = read_varint(body, &mut c)?;
                        let x = read_b(body, &mut c)? as i8;
                        let z = read_b(body, &mut c)? as i8;
                        let rot = read_b(body, &mut c)?;
                        let has_name = read_b(body, &mut c)? != 0;
                        if has_name {
                            crate::nbt::skip_anonymous_nbt(body, &mut c)?;
                        }
                        decorations.push(crate::MapDecoration {
                            icon_type,
                            x,
                            z,
                            rot,
                        });
                    }
                }
                let (w, h, x, z, data) = if c < body.len() {
                    let w = read_b(body, &mut c)?;
                    if w > 0 && c + 3 <= body.len() {
                        let h = read_b(body, &mut c)?;
                        let x = read_b(body, &mut c)?;
                        let z = read_b(body, &mut c)?;
                        let len = read_varint(body, &mut c)?.max(0) as usize;
                        let end = c.saturating_add(len).min(body.len());
                        let bytes = body[c..end].to_vec();
                        (w, h, x, z, bytes)
                    } else {
                        (0, 0, 0, 0, Vec::new())
                    }
                } else {
                    (0, 0, 0, 0, Vec::new())
                };
                Ok(Some(WorldEvent::MapItemData {
                    map_id,
                    scale,
                    locked,
                    decorations,
                    x,
                    z,
                    w,
                    h,
                    data,
                }))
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
            0x6A => {
                // SetTime (1.21.4): world_age (i64), time_of_day (i64)
                let world_age = read_i64_be(body, &mut c)?;
                let time_of_day = read_i64_be(body, &mut c)?;
                Ok(Some(WorldEvent::TimeUpdate {
                    world_age,
                    time_of_day,
                }))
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
                Ok(Some(WorldEvent::WorldBorderInit {
                    x,
                    z,
                    old_diameter,
                    new_diameter,
                    speed_ms,
                    warning_blocks,
                }))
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
            0x51 => {
                // SetBorderSize (Java Play S2C): diameter (f64)
                let diameter = read_f64_be(body, &mut c)?;
                Ok(Some(WorldEvent::WorldBorderSize { diameter }))
            }
            0x52 => {
                // SetBorderCenter (Java Play S2C): x (f64), z (f64)
                if c + 16 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let x = read_f64_be(body, &mut c)?;
                let z = read_f64_be(body, &mut c)?;
                Ok(Some(WorldEvent::WorldBorderCenter { x, z }))
            }
            0x53 => {
                // SetBorderLerpSize (Java Play S2C): old_diameter (f64), new_diameter (f64), speed (VarLong ms)
                if c + 16 > body.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let old_diameter = read_f64_be(body, &mut c)?;
                let new_diameter = read_f64_be(body, &mut c)?;
                let speed_ms = read_varlong(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::WorldBorderLerpSize {
                    old_diameter,
                    new_diameter,
                    speed_ms,
                }))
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
                // W47: Decode optional extra payload, preferring dynamic `minecraft:particle_type`
                // registry names (Mojang RegistryFriendlyByteBuf semantics) with 26.4.1 numeric fallback.
                enum ParticlePayloadKind {
                    BlockState,
                    Dust,
                    ColorRgba,
                    Item,
                    None,
                }
                let payload_kind = match registry
                    .and_then(|r| r.resolve_particle_type_name(particle_id))
                    .map(|n| n.strip_prefix("minecraft:").unwrap_or(n))
                {
                    Some(
                        "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble",
                    ) => ParticlePayloadKind::BlockState,
                    Some("dust") => ParticlePayloadKind::Dust,
                    Some("entity_effect" | "tinted_leaves") => ParticlePayloadKind::ColorRgba,
                    Some("item") => ParticlePayloadKind::Item,
                    Some(_) | None => ParticlePayloadKind::None,
                };
                let rem = body.len().saturating_sub(c);
                let extra = match payload_kind {
                    ParticlePayloadKind::BlockState if rem >= 1 => {
                        let state = read_varint(body, &mut c).unwrap_or(0);
                        ParticleExtra::BlockState(state)
                    }
                    ParticlePayloadKind::Dust if rem >= 8 => {
                        if rem >= 16 {
                            let r = read_f32_be(body, &mut c).unwrap_or(1.0).clamp(0.0, 1.0);
                            let g = read_f32_be(body, &mut c).unwrap_or(0.0).clamp(0.0, 1.0);
                            let b = read_f32_be(body, &mut c).unwrap_or(0.0).clamp(0.0, 1.0);
                            let scale = read_f32_be(body, &mut c).unwrap_or(1.0).clamp(0.1, 4.0);
                            ParticleExtra::Dust {
                                rgb: [r, g, b],
                                scale,
                            }
                        } else {
                            let packed = read_i32_be(body, &mut c).unwrap_or(0x00FF_0000) as u32;
                            let scale = read_f32_be(body, &mut c).unwrap_or(1.0).clamp(0.1, 4.0);
                            let r = ((packed >> 16) & 0xFF) as f32 / 255.0;
                            let g = ((packed >> 8) & 0xFF) as f32 / 255.0;
                            let b = (packed & 0xFF) as f32 / 255.0;
                            ParticleExtra::Dust {
                                rgb: [r, g, b],
                                scale,
                            }
                        }
                    }
                    ParticlePayloadKind::ColorRgba if rem >= 4 => {
                        let rgba = read_i32_be(body, &mut c).unwrap_or(-1) as u32;
                        ParticleExtra::ColorRgba(rgba)
                    }
                    ParticlePayloadKind::Item if rem >= 2 => {
                        let _cnt = read_varint(body, &mut c).unwrap_or(0);
                        let item_id = read_varint(body, &mut c).unwrap_or(0);
                        ParticleExtra::Item(item_id)
                    }
                    _ => ParticleExtra::None,
                };
                Ok(Some(WorldEvent::LevelParticles {
                    particle_id,
                    x,
                    y,
                    z,
                    ox,
                    oy,
                    oz,
                    speed,
                    count,
                    extra,
                }))
            }
            0x4E => {
                let changes = Self::parse_section_blocks_update(body)?;
                Ok(Some(WorldEvent::MultiBlockChanged(changes)))
            }
            0x6E => {
                // N32 (v201): Sound (Java Play S2C): Holder<SoundEvent>, category(0..=9), x/y/z (i32 * 8), volume, pitch, seed
                let id_plus_one = read_varint(body, &mut c)?;
                let (sound_id, sound_name, fixed_range) = if id_plus_one == 0 {
                    let name = read_string(body, &mut c, 256).ok();
                    let range = if c < body.len() && body[c] != 0 {
                        c += 1;
                        read_f32_be(body, &mut c).ok()
                    } else {
                        if c < body.len() {
                            c += 1;
                        }
                        None
                    };
                    (-1, name, range)
                } else {
                    (id_plus_one - 1, None, None)
                };
                let category = read_varint(body, &mut c).unwrap_or(0).clamp(0, 9);
                let x = read_i32_be(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let y = read_i32_be(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let z = read_i32_be(body, &mut c).unwrap_or(0) as f64 / 8.0;
                let volume = read_f32_be(body, &mut c).unwrap_or(1.0);
                let pitch = read_f32_be(body, &mut c).unwrap_or(1.0);
                let seed = read_i64_be(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::SoundEffect {
                    sound_id,
                    sound_name,
                    fixed_range,
                    category,
                    x,
                    y,
                    z,
                    volume,
                    pitch,
                    seed,
                }))
            }
            _ => Ok(None),
        }
    }
}

fn extract_sign_line_from_str(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        return crate::text_component::strip_legacy_codes(&trimmed[1..trimmed.len() - 1]);
    }
    if trimmed.starts_with('{') {
        if let Some(t) = crate::text_component::extract_json_text_field(trimmed) {
            return crate::text_component::strip_legacy_codes(&t);
        }
    }
    crate::text_component::strip_legacy_codes(trimmed)
}

fn read_nbt_u16_be(buf: &[u8], c: &mut usize) -> Result<u16, ProtoError> {
    if *c + 2 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = u16::from_be_bytes([buf[*c], buf[*c + 1]]);
    *c += 2;
    Ok(v)
}

fn read_nbt_utf8(buf: &[u8], c: &mut usize) -> Result<String, ProtoError> {
    let len = read_nbt_u16_be(buf, c)? as usize;
    if *c + len > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let s = String::from_utf8_lossy(&buf[*c..*c + len]).into_owned();
    *c += len;
    Ok(s)
}

fn parse_sign_text_face_compound(
    buf: &[u8],
    c: &mut usize,
) -> Result<crate::chunk::SignTextFace, ProtoError> {
    let mut face = crate::chunk::SignTextFace::default();
    loop {
        if *c >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let tag = buf[*c];
        *c += 1;
        if tag == 0 {
            break;
        }
        let key = read_nbt_utf8(buf, c)?;
        match (key.as_str(), tag) {
            ("color", 8) => {
                face.color = read_nbt_utf8(buf, c)?;
            }
            ("has_glowing_text", 1) => {
                if *c >= buf.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                face.has_glowing_text = buf[*c] != 0;
                *c += 1;
            }
            ("messages", 9) => {
                if *c + 5 > buf.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let elem_tag = buf[*c];
                *c += 1;
                let count = i32::from_be_bytes([buf[*c], buf[*c + 1], buf[*c + 2], buf[*c + 3]]);
                *c += 4;
                // Cap sign message list entries to prevent DoS amplification on malformed NBT.
                let n = (count.max(0) as usize).min(64);
                #[allow(clippy::needless_range_loop)]
                for i in 0..n {
                    if i >= 4 {
                        crate::nbt::skip_nbt_payload(buf, c, elem_tag, 2)?;
                        continue;
                    }
                    let line = match elem_tag {
                        8 => extract_sign_line_from_str(&read_nbt_utf8(buf, c)?),
                        10 => {
                            // 1.21.5+ NBT compound TextComponent inside messages list (bounded to 4 lines)
                            let start = *c;
                            let remain = buf.len().saturating_sub(start).min(16_384);
                            let mut tmp = Vec::with_capacity(remain + 1);
                            tmp.push(10u8);
                            tmp.extend_from_slice(&buf[start..start + remain]);
                            let mut tc = 0usize;
                            if let Ok(s) =
                                crate::text_component::read_nbt_text_component(&tmp, &mut tc)
                            {
                                *c = start + tc.saturating_sub(1);
                                s
                            } else {
                                crate::nbt::skip_nbt_payload(buf, c, 10, 2)?;
                                String::new()
                            }
                        }
                        other => {
                            crate::nbt::skip_nbt_payload(buf, c, other, 2)?;
                            String::new()
                        }
                    };
                    face.lines[i] = line;
                }
            }
            (_, other) => {
                crate::nbt::skip_nbt_payload(buf, c, other, 1)?;
            }
        }
    }
    Ok(face)
}

/// Parse an anonymous Network NBT root compound (`TAG_Compound = 10` or `TAG_End = 0`)
/// and return `Some(SignNbtData)` if it contains sign fields (`front_text`, `back_text`, or `Text1..Text4`).
fn dye_id_to_name(id: i32) -> &'static str {
    match id {
        0 => "white",
        1 => "orange",
        2 => "magenta",
        3 => "light_blue",
        4 => "yellow",
        5 => "lime",
        6 => "pink",
        7 => "gray",
        8 => "light_gray",
        9 => "cyan",
        10 => "purple",
        11 => "blue",
        12 => "brown",
        13 => "green",
        14 => "red",
        _ => "black",
    }
}

fn parse_banner_patterns_list(
    buf: &[u8],
    c: &mut usize,
) -> Result<Vec<crate::chunk::BannerPatternLayer>, ProtoError> {
    if *c + 5 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let elem_tag = buf[*c];
    *c += 1;
    let count = i32::from_be_bytes([buf[*c], buf[*c + 1], buf[*c + 2], buf[*c + 3]]);
    *c += 4;
    let n = count.clamp(0, 32) as usize;
    let mut layers = Vec::new();
    for _ in 0..n {
        if elem_tag != 10 {
            crate::nbt::skip_nbt_payload(buf, c, elem_tag, 2)?;
            continue;
        }
        let mut pat = String::new();
        let mut col = "white".to_owned();
        loop {
            if *c >= buf.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let t = buf[*c];
            *c += 1;
            if t == 0 {
                break;
            }
            let k = read_nbt_utf8(buf, c)?;
            match (k.as_str(), t) {
                ("pattern" | "Pattern", 8) => pat = read_nbt_utf8(buf, c)?,
                ("color", 8) => col = read_nbt_utf8(buf, c)?,
                ("Color", 3) => {
                    if *c + 4 > buf.len() {
                        return Err(ProtoError::UnexpectedEof);
                    }
                    let cid = i32::from_be_bytes([buf[*c], buf[*c + 1], buf[*c + 2], buf[*c + 3]]);
                    *c += 4;
                    col = dye_id_to_name(cid).to_owned();
                }
                (_, other) => crate::nbt::skip_nbt_payload(buf, c, other, 2)?,
            }
        }
        if !pat.is_empty() {
            layers.push(crate::chunk::BannerPatternLayer {
                pattern: pat,
                color: col,
            });
        }
    }
    Ok(layers)
}

pub use crate::chunk::{CommandBlockNbtData, StructureBlockNbtData};

/// Extracted block entity NBT payload across signs, banners, campfires, spawners,
/// command blocks, and structure blocks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedBlockEntityNbt {
    pub sign_text: Option<crate::chunk::SignNbtData>,
    pub banner_patterns: Vec<crate::chunk::BannerPatternLayer>,
    pub campfire_items: [Option<String>; 4],
    pub spawner_entity: Option<String>,
    pub command_block: Option<CommandBlockNbtData>,
    pub structure_block: Option<StructureBlockNbtData>,
}

fn parse_campfire_items_list(buf: &[u8], c: &mut usize) -> Result<[Option<String>; 4], ProtoError> {
    let mut items: [Option<String>; 4] = Default::default();
    if (*c).checked_add(5).is_none_or(|end| end > buf.len()) {
        return Err(ProtoError::UnexpectedEof);
    }
    let elem_tag = buf[*c];
    *c += 1;
    let count = i32::from_be_bytes([buf[*c], buf[*c + 1], buf[*c + 2], buf[*c + 3]]);
    *c += 4;
    if count < 0 || (elem_tag == 0 && count > 0) {
        return Err(ProtoError::Io(format!(
            "invalid campfire Items list len: {count} (elem={elem_tag})"
        )));
    }
    if count == 0 {
        return Ok(items);
    }
    let count_usize = count as usize;
    if count_usize > buf.len().saturating_sub(*c) {
        return Err(ProtoError::UnexpectedEof);
    }
    if count_usize > 16 || elem_tag != 10 {
        for _ in 0..count_usize {
            crate::nbt::skip_nbt_payload(buf, c, elem_tag, 2)?;
        }
        return Ok(items);
    }
    for _ in 0..count_usize {
        let mut slot: Option<usize> = None;
        let mut item_id: Option<String> = None;
        loop {
            if *c >= buf.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let tag = buf[*c];
            *c += 1;
            if tag == 0 {
                break;
            }
            let key = read_nbt_utf8(buf, c)?;
            match (key.as_str(), tag) {
                ("Slot" | "slot", 1) => {
                    if *c >= buf.len() {
                        return Err(ProtoError::UnexpectedEof);
                    }
                    let s = buf[*c] as i8;
                    *c += 1;
                    if (0..4).contains(&s) {
                        slot = Some(s as usize);
                    }
                }
                ("id", 8) => {
                    item_id = Some(read_nbt_utf8(buf, c)?);
                }
                (_, other) => {
                    crate::nbt::skip_nbt_payload(buf, c, other, 2)?;
                }
            }
        }
        if let (Some(idx), Some(id)) = (slot, item_id) {
            items[idx] = Some(id);
        }
    }
    Ok(items)
}

fn parse_spawner_entity_compound(buf: &[u8], c: &mut usize) -> Result<Option<String>, ProtoError> {
    parse_spawner_entity_compound_depth(buf, c, 0)
}

fn parse_spawner_entity_compound_depth(
    buf: &[u8],
    c: &mut usize,
    depth: u8,
) -> Result<Option<String>, ProtoError> {
    if depth > 24 {
        return Err(ProtoError::Io(
            "spawner entity NBT recursion depth exceeded".to_owned(),
        ));
    }
    let mut found = None;
    loop {
        if *c >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let tag = buf[*c];
        *c += 1;
        if tag == 0 {
            break;
        }
        let key = read_nbt_utf8(buf, c)?;
        match (key.as_str(), tag) {
            ("entity", 10) => {
                found = parse_spawner_entity_compound_depth(buf, c, depth + 1)?;
            }
            ("id", 8) => {
                found = Some(read_nbt_utf8(buf, c)?);
            }
            (_, other) => {
                crate::nbt::skip_nbt_payload(buf, c, other, depth.saturating_add(2))?;
            }
        }
    }
    Ok(found)
}

fn read_nbt_bool(buf: &[u8], c: &mut usize) -> Result<bool, ProtoError> {
    if *c >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = buf[*c] != 0;
    *c += 1;
    Ok(v)
}

/// Parse an anonymous Network NBT root compound (`TAG_Compound = 10` or `TAG_End = 0`)
/// and extract sign text, banner patterns, campfire items (0..=3), spawner `SpawnData.entity.id`,
/// command block state, and structure block state.
pub fn parse_block_entity_nbt_root_ex(
    buf: &[u8],
    c: &mut usize,
) -> Result<ParsedBlockEntityNbt, ProtoError> {
    let mut out = ParsedBlockEntityNbt::default();
    if *c >= buf.len() {
        return Ok(out);
    }
    let root_tag = buf[*c];
    *c += 1;
    if root_tag == 0 {
        return Ok(out);
    }
    if root_tag != 10 {
        crate::nbt::skip_nbt_payload(buf, c, root_tag, 0)?;
        return Ok(out);
    }
    let mut data = crate::chunk::SignNbtData::default();
    let mut found_sign = false;
    let mut cmd = CommandBlockNbtData::default();
    let mut found_cmd = false;
    let mut sb = StructureBlockNbtData::default();
    let mut found_sb = false;
    let mut powered_flag: Option<bool> = None;
    loop {
        if *c >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let tag = buf[*c];
        *c += 1;
        if tag == 0 {
            break;
        }
        let key = read_nbt_utf8(buf, c)?;
        match (key.as_str(), tag) {
            ("front_text", 10) => {
                data.front_text = parse_sign_text_face_compound(buf, c)?;
                found_sign = true;
            }
            ("back_text", 10) => {
                data.back_text = parse_sign_text_face_compound(buf, c)?;
                found_sign = true;
            }
            ("Text1", 8) => {
                data.front_text.lines[0] = extract_sign_line_from_str(&read_nbt_utf8(buf, c)?);
                found_sign = true;
            }
            ("Text2", 8) => {
                data.front_text.lines[1] = extract_sign_line_from_str(&read_nbt_utf8(buf, c)?);
                found_sign = true;
            }
            ("Text3", 8) => {
                data.front_text.lines[2] = extract_sign_line_from_str(&read_nbt_utf8(buf, c)?);
                found_sign = true;
            }
            ("Text4", 8) => {
                data.front_text.lines[3] = extract_sign_line_from_str(&read_nbt_utf8(buf, c)?);
                found_sign = true;
            }
            ("Color", 8) => {
                data.front_text.color = read_nbt_utf8(buf, c)?;
                found_sign = true;
            }
            ("GlowingText", 1) => {
                data.front_text.has_glowing_text = read_nbt_bool(buf, c)?;
                found_sign = true;
            }
            ("patterns" | "Patterns", 9) => {
                out.banner_patterns = parse_banner_patterns_list(buf, c)?;
            }
            ("Items" | "items", 9) => {
                out.campfire_items = parse_campfire_items_list(buf, c)?;
            }
            ("SpawnData" | "spawn_data", 10) => {
                out.spawner_entity = parse_spawner_entity_compound(buf, c)?;
            }
            // Command block fields
            ("Command", 8) => {
                cmd.command = read_nbt_utf8(buf, c)?;
                found_cmd = true;
            }
            ("auto", 1) => {
                cmd.auto = read_nbt_bool(buf, c)?;
                found_cmd = true;
            }
            ("TrackOutput", 1) => {
                cmd.track_output = read_nbt_bool(buf, c)?;
                found_cmd = true;
            }
            ("LastOutput", 8) => {
                cmd.last_output = Some(read_nbt_utf8(buf, c)?);
                found_cmd = true;
            }
            ("conditionMet", 1) => {
                cmd.condition_met = read_nbt_bool(buf, c)?;
                found_cmd = true;
            }
            ("SuccessCount", 3) => {
                cmd.success_count = read_i32_be(buf, c)?;
                found_cmd = true;
            }
            ("UpdateLastExecution", 1) => {
                cmd.update_last_execution = read_nbt_bool(buf, c)?;
                found_cmd = true;
            }
            ("LastExecution", 4) => {
                cmd.last_execution = read_i64_be(buf, c)?;
                found_cmd = true;
            }
            // Structure block fields
            ("name", 8) => {
                sb.name = read_nbt_utf8(buf, c)?;
                found_sb = true;
            }
            ("posX", 3) => {
                sb.pos_x = read_i32_be(buf, c)?;
                found_sb = true;
            }
            ("posY", 3) => {
                sb.pos_y = read_i32_be(buf, c)?;
                found_sb = true;
            }
            ("posZ", 3) => {
                sb.pos_z = read_i32_be(buf, c)?;
                found_sb = true;
            }
            ("sizeX", 3) => {
                sb.size_x = read_i32_be(buf, c)?;
                found_sb = true;
            }
            ("sizeY", 3) => {
                sb.size_y = read_i32_be(buf, c)?;
                found_sb = true;
            }
            ("sizeZ", 3) => {
                sb.size_z = read_i32_be(buf, c)?;
                found_sb = true;
            }
            ("rotation", 8) => {
                sb.rotation = read_nbt_utf8(buf, c)?;
                found_sb = true;
            }
            ("mirror", 8) => {
                sb.mirror = read_nbt_utf8(buf, c)?;
                found_sb = true;
            }
            ("mode", 8) => {
                sb.mode = read_nbt_utf8(buf, c)?;
                found_sb = true;
            }
            ("integrity", 5) => {
                sb.integrity = read_f32_be(buf, c)?;
                found_sb = true;
            }
            ("seed", 4) => {
                sb.seed = read_i64_be(buf, c)?;
                found_sb = true;
            }
            ("metadata", 8) => {
                sb.metadata = read_nbt_utf8(buf, c)?;
                found_sb = true;
            }
            ("ignoreEntities", 1) => {
                sb.ignore_entities = read_nbt_bool(buf, c)?;
                found_sb = true;
            }
            ("showair", 1) => {
                sb.show_air = read_nbt_bool(buf, c)?;
                found_sb = true;
            }
            ("showboundingbox", 1) => {
                sb.show_bounding_box = read_nbt_bool(buf, c)?;
                found_sb = true;
            }
            ("strict", 1) => {
                sb.strict = read_nbt_bool(buf, c)?;
                found_sb = true;
            }
            // Shared flag between command block and structure block
            ("powered", 1) => {
                powered_flag = Some(read_nbt_bool(buf, c)?);
            }
            (_, other) => {
                crate::nbt::skip_nbt_payload(buf, c, other, 1)?;
            }
        }
    }
    if found_sign {
        out.sign_text = Some(data);
    }
    if found_cmd {
        if let Some(p) = powered_flag {
            cmd.powered = p;
        }
        out.command_block = Some(cmd);
    }
    if found_sb {
        if let Some(p) = powered_flag {
            sb.powered = p;
        }
        out.structure_block = Some(sb);
    }
    Ok(out)
}


/// Parse the trailing `block_entities` array in `ChunkData` (packed_xz: u8, y: i16, type: VarInt, NBT).
fn parse_chunk_block_entities(
    body: &[u8],
    c: &mut usize,
    chunk_x: i32,
    chunk_z: i32,
) -> Vec<crate::chunk::DecodedBlockEntity> {
    let mut out = Vec::new();
    if *c >= body.len() {
        return out;
    }
    let Ok(count_i32) = read_varint(body, c) else {
        return out;
    };
    if count_i32 <= 0 {
        return out;
    }
    let count = (count_i32 as usize).min(4096);
    for idx in 0..count {
        if (*c).checked_add(3).is_none_or(|end| end > body.len()) {
            break;
        }
        let packed_xz = body[*c];
        *c += 1;
        let y = i16::from_be_bytes([body[*c], body[*c + 1]]) as i32;
        *c += 2;
        let Ok(kind) = read_varint(body, c) else {
            break;
        };
        let nbt_start = *c;
        let nbt = match parse_block_entity_nbt_root_ex(body, c) {
            Ok(res) => res,
            Err(err) => {
                log::warn!(
                    "[rc-proto] chunk ({chunk_x},{chunk_z}) block entity #{idx} (kind={kind}) NBT decode failed: {err}"
                );
                *c = nbt_start;
                if crate::nbt::skip_anonymous_nbt(body, c).is_ok() {
                    continue;
                }
                break;
            }
        };
        let lx = ((packed_xz >> 4) & 0x0F) as i32;
        let lz = (packed_xz & 0x0F) as i32;
        out.push(crate::chunk::DecodedBlockEntity {
            x: chunk_x * 16 + lx,
            y,
            z: chunk_z * 16 + lz,
            kind,
            sign_text: nbt.sign_text,
            banner_patterns: nbt.banner_patterns,
            campfire_items: nbt.campfire_items,
            spawner_entity: nbt.spawner_entity,
            command_block: nbt.command_block,
            structure_block: nbt.structure_block,
        });
    }
    out
}

#[cfg(test)]
mod block_entity_nbt_tests {
    use super::*;
    use crate::write_varint;

    fn nbt_key(out: &mut Vec<u8>, tag: u8, name: &str) {
        out.push(tag);
        out.extend_from_slice(&(name.len() as u16).to_be_bytes());
        out.extend_from_slice(name.as_bytes());
    }

    fn nbt_str(out: &mut Vec<u8>, name: &str, value: &str) {
        nbt_key(out, 8, name);
        out.extend_from_slice(&(value.len() as u16).to_be_bytes());
        out.extend_from_slice(value.as_bytes());
    }

    fn nbt_byte(out: &mut Vec<u8>, name: &str, value: i8) {
        nbt_key(out, 1, name);
        out.push(value as u8);
    }

    fn nbt_int(out: &mut Vec<u8>, name: &str, value: i32) {
        nbt_key(out, 3, name);
        out.extend_from_slice(&value.to_be_bytes());
    }

    fn nbt_long(out: &mut Vec<u8>, name: &str, value: i64) {
        nbt_key(out, 4, name);
        out.extend_from_slice(&value.to_be_bytes());
    }

    fn nbt_float(out: &mut Vec<u8>, name: &str, value: f32) {
        nbt_key(out, 5, name);
        out.extend_from_slice(&value.to_be_bytes());
    }

    #[test]
    fn command_block_nbt_round_trips() {
        let mut buf = vec![10u8]; // anonymous root TAG_Compound
        nbt_str(&mut buf, "Command", "say hello world");
        nbt_byte(&mut buf, "auto", 1);
        nbt_byte(&mut buf, "TrackOutput", 1);
        nbt_str(&mut buf, "LastOutput", "{\"text\":\"[Server] hello\"}");
        nbt_byte(&mut buf, "powered", 0);
        nbt_byte(&mut buf, "conditionMet", 1);
        nbt_int(&mut buf, "SuccessCount", 3);
        nbt_byte(&mut buf, "UpdateLastExecution", 1);
        nbt_long(&mut buf, "LastExecution", 123456789);
        buf.push(0); // TAG_End

        let mut c = 0;
        let parsed = parse_block_entity_nbt_root_ex(&buf, &mut c).unwrap();
        assert_eq!(c, buf.len());
        let cmd = parsed.command_block.expect("expected command block NBT");
        assert_eq!(cmd.command, "say hello world");
        assert!(cmd.auto);
        assert!(cmd.track_output);
        assert_eq!(
            cmd.last_output.as_deref(),
            Some("{\"text\":\"[Server] hello\"}")
        );
        assert!(!cmd.powered);
        assert!(cmd.condition_met);
        assert_eq!(cmd.success_count, 3);
        assert!(cmd.update_last_execution);
        assert_eq!(cmd.last_execution, 123456789);
    }

    #[test]
    fn structure_block_nbt_round_trips() {
        let mut buf = vec![10u8]; // anonymous root TAG_Compound
        nbt_str(&mut buf, "name", "minecraft:test_house");
        nbt_int(&mut buf, "posX", -2);
        nbt_int(&mut buf, "posY", 1);
        nbt_int(&mut buf, "posZ", 4);
        nbt_int(&mut buf, "sizeX", 12);
        nbt_int(&mut buf, "sizeY", 8);
        nbt_int(&mut buf, "sizeZ", 10);
        nbt_str(&mut buf, "rotation", "CLOCKWISE_90");
        nbt_str(&mut buf, "mirror", "LEFT_RIGHT");
        nbt_str(&mut buf, "mode", "SAVE");
        nbt_float(&mut buf, "integrity", 0.75);
        nbt_long(&mut buf, "seed", 42);
        nbt_str(&mut buf, "metadata", "chest_loot");
        nbt_byte(&mut buf, "ignoreEntities", 1);
        nbt_byte(&mut buf, "showair", 0);
        nbt_byte(&mut buf, "showboundingbox", 1);
        nbt_byte(&mut buf, "powered", 1);
        buf.push(0); // TAG_End

        let mut c = 0;
        let parsed = parse_block_entity_nbt_root_ex(&buf, &mut c).unwrap();
        assert_eq!(c, buf.len());
        let sb = parsed
            .structure_block
            .expect("expected structure block NBT");
        assert_eq!(sb.name, "minecraft:test_house");
        assert_eq!((sb.pos_x, sb.pos_y, sb.pos_z), (-2, 1, 4));
        assert_eq!((sb.size_x, sb.size_y, sb.size_z), (12, 8, 10));
        assert_eq!(sb.rotation, "CLOCKWISE_90");
        assert_eq!(sb.mirror, "LEFT_RIGHT");
        assert_eq!(sb.mode, "SAVE");
        assert!((sb.integrity - 0.75).abs() < 1e-6);
        assert_eq!(sb.seed, 42);
        assert_eq!(sb.metadata, "chest_loot");
        assert!(sb.ignore_entities);
        assert!(!sb.show_air);
        assert!(sb.show_bounding_box);
        assert!(sb.powered);
    }

    #[test]
    fn campfire_items_list_skips_oversized_list_without_misaligning_cursor() {
        let mut buf = vec![10u8]; // root compound
        nbt_key(&mut buf, 9, "Items");
        buf.push(1); // elem_tag = TAG_Byte
        buf.extend_from_slice(&(80i32).to_be_bytes()); // > 64 entries
        buf.extend(std::iter::repeat_n(0x42u8, 80));
        nbt_str(&mut buf, "Command", "after_list");
        buf.push(0); // TAG_End

        let mut c = 0;
        let parsed = parse_block_entity_nbt_root_ex(&buf, &mut c).unwrap();
        assert_eq!(c, buf.len());
        assert_eq!(parsed.campfire_items, [None, None, None, None]);
        assert_eq!(
            parsed.command_block.expect("cursor stayed aligned").command,
            "after_list"
        );
    }

    #[test]
    fn chunk_block_entities_handles_corrupt_entry_safely() {
        let mut buf = Vec::new();
        write_varint(&mut buf, 2); // 2 block entities

        // Entry 0: valid sign block entity at local (3, 4), y=65, kind=7
        buf.push((3 << 4) | 4);
        buf.extend_from_slice(&65i16.to_be_bytes());
        write_varint(&mut buf, 7);
        buf.push(10); // TAG_Compound
        nbt_str(&mut buf, "Text1", "first_valid");
        buf.push(0); // TAG_End

        // Entry 1: truncated/corrupt NBT (missing TAG_End & truncated string)
        buf.push((1 << 4) | 2);
        buf.extend_from_slice(&64i16.to_be_bytes());
        write_varint(&mut buf, 1);
        buf.push(10); // TAG_Compound
        nbt_key(&mut buf, 8, "Command");
        buf.extend_from_slice(&50u16.to_be_bytes());
        buf.extend_from_slice(b"trunc");

        let mut c = 0;
        let entities = parse_chunk_block_entities(&buf, &mut c, 1, 2);
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].x, 16 + 3);
        assert_eq!(entities[0].y, 65);
        assert_eq!(entities[0].z, 32 + 4);
        assert_eq!(
            entities[0].sign_text.as_ref().unwrap().front_text.lines[0],
            "first_valid"
        );

        // Also ensure a leading corrupt entry with unrecoverable boundary exits safely with no panic.
        let mut bad_first = Vec::new();
        write_varint(&mut bad_first, 2);
        bad_first.push(0);
        bad_first.extend_from_slice(&64i16.to_be_bytes());
        write_varint(&mut bad_first, 1);
        bad_first.push(10);
        bad_first.push(99); // unknown NBT tag
        let mut c2 = 0;
        let res = parse_chunk_block_entities(&bad_first, &mut c2, 0, 0);
        assert!(res.is_empty());
    }
}
