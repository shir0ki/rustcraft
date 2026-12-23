//! Pure-Rust Minecraft Java Edition `PalettedContainer` & chunk section decoder.
//!
//! Matches the vanilla non-spanning `u64` long array wire format (1.16+ through 26.x).

use crate::{ProtoError, read_varint};

pub const SECTION_SIZE: usize = 16;
pub const SECTION_VOLUME: usize = SECTION_SIZE * SECTION_SIZE * SECTION_SIZE;

/// Decoded 16x16x16 block state section using raw vanilla global block-state IDs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedSection {
    pub block_count: i16,
    /// Flat array indexed as `(y << 8) | (z << 4) | x`.
    pub states: Vec<u32>,
    /// Primary (center-voxel) biome registry ID decoded from the section's biome container.
    pub primary_biome: Option<u32>,
}

/// Decoded chunk column `(chunk_x, chunk_z)` emitted from `rc-proto` to the engine.
#[derive(Clone, Debug)]
pub struct DecodedChunk {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub sections: Vec<DecodedSection>,
}

#[inline]
pub fn read_i16_be(buf: &[u8], cursor: &mut usize) -> Result<i16, ProtoError> {
    if *cursor + 2 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let val = i16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]);
    *cursor += 2;
    Ok(val)
}

#[inline]
pub fn read_i32_be(buf: &[u8], cursor: &mut usize) -> Result<i32, ProtoError> {
    if *cursor + 4 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let val = i32::from_be_bytes([
        buf[*cursor],
        buf[*cursor + 1],
        buf[*cursor + 2],
        buf[*cursor + 3],
    ]);
    *cursor += 4;
    Ok(val)
}

#[inline]
pub fn read_i64_be(buf: &[u8], cursor: &mut usize) -> Result<i64, ProtoError> {
    if *cursor + 8 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let val = i64::from_be_bytes(buf[*cursor..*cursor + 8].try_into().unwrap());
    *cursor += 8;
    Ok(val)
}

#[inline]
pub fn read_f64_be(buf: &[u8], cursor: &mut usize) -> Result<f64, ProtoError> {
    if *cursor + 8 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let val = f64::from_be_bytes(buf[*cursor..*cursor + 8].try_into().unwrap());
    *cursor += 8;
    Ok(val)
}

#[inline]
pub fn read_f32_be(buf: &[u8], cursor: &mut usize) -> Result<f32, ProtoError> {
    if *cursor + 4 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let val = f32::from_be_bytes(buf[*cursor..*cursor + 4].try_into().unwrap());
    *cursor += 4;
    Ok(val)
}

/// Decode a single vanilla `PalettedContainer<BlockState>` (4096 entries).
pub fn decode_block_paletted_container(buf: &[u8], cursor: &mut usize) -> Result<Vec<u32>, ProtoError> {
    if *cursor >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let bpe = buf[*cursor] as usize;
    *cursor += 1;

    // Single-valued palette (entire 16x16x16 section is one block state).
    if bpe == 0 {
        let single_id = read_varint(buf, cursor)? as u32;
        return Ok(vec![single_id; SECTION_VOLUME]);
    }

    // Indirect palette (bpe 1..=8) vs Direct global palette (bpe >= 9).
    let palette = if bpe <= 8 {
        let palette_len = read_varint(buf, cursor)?;
        if !(0..=4096).contains(&palette_len) {
            return Err(ProtoError::Io(format!("invalid palette length: {palette_len}")));
        }
        let mut p = Vec::with_capacity(palette_len as usize);
        for _ in 0..palette_len {
            p.push(read_varint(buf, cursor)? as u32);
        }
        Some(p)
    } else {
        None
    };

    if bpe > 64 {
        return Err(ProtoError::Io(format!("invalid bits_per_entry: {bpe}")));
    }
    let entries_per_long = 64 / bpe;
    let expected_longs = SECTION_VOLUME.div_ceil(entries_per_long);
    let long_count_raw = read_varint(buf, cursor)?;
    if long_count_raw < 0 {
        return Err(ProtoError::Io(format!("negative long_count: {long_count_raw}")));
    }
    let long_count = long_count_raw as usize;
    let byte_len = long_count
        .checked_mul(8)
        .ok_or_else(|| ProtoError::Io("long_count overflow".to_owned()))?;
    if (*cursor)
        .checked_add(byte_len)
        .map_or(true, |end| end > buf.len())
    {
        return Err(ProtoError::UnexpectedEof);
    }

    let mask = if bpe >= 64 { u64::MAX } else { (1u64 << bpe) - 1 };
    let mut out = vec![0u32; SECTION_VOLUME];
    let mut out_idx = 0usize;

    for l in 0..long_count {
        let word = read_i64_be(buf, cursor)? as u64;
        if l >= expected_longs {
            continue;
        }
        for slot in 0..entries_per_long {
            if out_idx >= SECTION_VOLUME {
                break;
            }
            let raw = ((word >> (slot * bpe)) & mask) as usize;
            out[out_idx] = match &palette {
                Some(p) => p.get(raw).copied().unwrap_or(0),
                None => raw as u32,
            };
            out_idx += 1;
        }
    }

    Ok(out)
}

/// Decode a biome `PalettedContainer` (64 entries = 4x4x4), returning the center biome registry ID.
pub fn decode_biome_paletted_container(buf: &[u8], cursor: &mut usize) -> Result<Option<u32>, ProtoError> {
    if *cursor >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let bpe = buf[*cursor] as usize;
    *cursor += 1;
    if bpe == 0 {
        let biome_id = read_varint(buf, cursor)?.max(0) as u32;
        return Ok(Some(biome_id));
    }
    let mut palette = Vec::new();
    if bpe <= 3 {
        let palette_len = read_varint(buf, cursor)?;
        if palette_len < 0 || palette_len > 4096 {
            return Err(ProtoError::Io(format!("invalid biome palette length: {palette_len}")));
        }
        palette.reserve(palette_len as usize);
        for _ in 0..palette_len {
            palette.push(read_varint(buf, cursor)?.max(0) as u32);
        }
    }
    let long_count_raw = read_varint(buf, cursor)?;
    if long_count_raw < 0 {
        return Err(ProtoError::Io(format!("negative biome long_count: {long_count_raw}")));
    }
    let long_count = long_count_raw as usize;
    let byte_len = long_count
        .checked_mul(8)
        .ok_or_else(|| ProtoError::Io("biome long_count overflow".to_owned()))?;
    if (*cursor)
        .checked_add(byte_len)
        .map_or(true, |end| end > buf.len())
    {
        return Err(ProtoError::UnexpectedEof);
    }
    let start = *cursor;
    *cursor += byte_len;
    let mut primary = palette.first().copied();
    if bpe > 0 && bpe <= 64 && long_count > 0 {
        let entries_per_long = (64 / bpe).max(1);
        let sample_idx = 42usize; // center (2, 2, 2) in 4x4x4
        let long_idx = sample_idx / entries_per_long;
        let bit_off = (sample_idx % entries_per_long) * bpe;
        if long_idx < long_count {
            let off = start + long_idx * 8;
            let word = u64::from_be_bytes([
                buf[off], buf[off + 1], buf[off + 2], buf[off + 3],
                buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7],
            ]);
            let mask = if bpe == 64 { u64::MAX } else { (1u64 << bpe) - 1 };
            let raw = ((word >> bit_off) & mask) as u32;
            primary = if bpe <= 3 {
                palette.get(raw as usize).copied().or(primary)
            } else {
                Some(raw)
            };
        }
    }
    Ok(primary)
}

/// Skip a biome `PalettedContainer` (64 entries = 4x4x4).
pub fn skip_biome_paletted_container(buf: &[u8], cursor: &mut usize) -> Result<(), ProtoError> {
    let _ = decode_biome_paletted_container(buf, cursor)?;
    Ok(())
}

/// Decode all `section_count` vertical sections from a chunk column `data` byte slice.
pub fn decode_chunk_sections(data: &[u8], section_count: usize) -> Result<Vec<DecodedSection>, ProtoError> {
    let mut cursor = 0;
    let mut sections = Vec::with_capacity(section_count);
    for _ in 0..section_count {
        let block_count = read_i16_be(data, &mut cursor)?;
        let states = decode_block_paletted_container(data, &mut cursor)?;
        let primary_biome = decode_biome_paletted_container(data, &mut cursor)?;
        sections.push(DecodedSection { block_count, states, primary_biome });
    }
    Ok(sections)
}


/// Decode a 26.4.1 (`protocol >= 779`) `PalettedContainer<BlockState>` using `readFixedSizeLongArray`
/// (no VarInt long_count prefix before the `u64` array).
pub fn decode_block_paletted_container_779(buf: &[u8], cursor: &mut usize) -> Result<Vec<u32>, ProtoError> {
    if *cursor >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let bpe = buf[*cursor] as usize;
    *cursor += 1;
    if bpe == 0 {
        let single_id = read_varint(buf, cursor)? as u32;
        return Ok(vec![single_id; SECTION_VOLUME]);
    }
    if bpe > 64 {
        return Err(ProtoError::Io(format!("invalid block bpe: {bpe}")));
    }
    let palette = if bpe <= 8 {
        let palette_len = read_varint(buf, cursor)?;
        if palette_len < 0 || palette_len > 4096 {
            return Err(ProtoError::Io(format!("invalid palette length: {palette_len}")));
        }
        let mut pal = Vec::with_capacity(palette_len as usize);
        for _ in 0..palette_len {
            pal.push(read_varint(buf, cursor)? as u32);
        }
        Some(pal)
    } else {
        None
    };
    let entries_per_long = 64 / bpe;
    let long_count = SECTION_VOLUME.div_ceil(entries_per_long);
    if *cursor + long_count * 8 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let mask = if bpe >= 64 { u64::MAX } else { (1u64 << bpe) - 1 };
    let mut out = vec![0u32; SECTION_VOLUME];
    let mut out_idx = 0usize;
    for _ in 0..long_count {
        let word = read_i64_be(buf, cursor)? as u64;
        for slot in 0..entries_per_long {
            if out_idx >= SECTION_VOLUME {
                break;
            }
            let raw = ((word >> (slot * bpe)) & mask) as usize;
            out[out_idx] = match &palette {
                Some(pal) => pal.get(raw).copied().unwrap_or(0),
                None => raw as u32,
            };
            out_idx += 1;
        }
    }
    Ok(out)
}

/// Decode a 26.4.1 (`protocol >= 779`) biome `PalettedContainer` (4096 entries, fixed-size long array),
/// returning the center-voxel biome registry ID.
pub fn decode_biome_paletted_container_779(buf: &[u8], cursor: &mut usize) -> Result<Option<u32>, ProtoError> {
    if *cursor >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let bpe = buf[*cursor] as usize;
    *cursor += 1;
    if bpe == 0 {
        let biome_id = read_varint(buf, cursor)?.max(0) as u32;
        return Ok(Some(biome_id));
    }
    if bpe > 64 {
        return Err(ProtoError::Io(format!("invalid biome bpe: {bpe}")));
    }
    let mut palette = Vec::new();
    if bpe <= 3 {
        let palette_len = read_varint(buf, cursor)?;
        if palette_len < 0 || palette_len > 4096 {
            return Err(ProtoError::Io(format!("invalid biome palette length: {palette_len}")));
        }
        palette.reserve(palette_len as usize);
        for _ in 0..palette_len {
            palette.push(read_varint(buf, cursor)?.max(0) as u32);
        }
    }
    let entries_per_long = 64 / bpe;
    // Java 26.4.1 upgraded section biomes (`Strategy.createForBiomes`) to 16x16x16 (4096 entries)!
    let long_count = SECTION_VOLUME.div_ceil(entries_per_long);
    let byte_len = long_count * 8;
    if *cursor + byte_len > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let start = *cursor;
    *cursor += byte_len;
    let mut primary = palette.first().copied();
    if long_count > 0 {
        let sample_idx = (8 << 8) | (8 << 4) | 8; // center (8, 8, 8)
        let long_idx = sample_idx / entries_per_long;
        let bit_off = (sample_idx % entries_per_long) * bpe;
        if long_idx < long_count {
            let off = start + long_idx * 8;
            let word = u64::from_be_bytes([
                buf[off], buf[off + 1], buf[off + 2], buf[off + 3],
                buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7],
            ]);
            let mask = if bpe == 64 { u64::MAX } else { (1u64 << bpe) - 1 };
            let raw = ((word >> bit_off) & mask) as u32;
            primary = if bpe <= 3 {
                palette.get(raw as usize).copied().or(primary)
            } else {
                Some(raw)
            };
        }
    }
    Ok(primary)
}

/// Skip a 26.4.1 (`protocol >= 779`) biome `PalettedContainer`.
pub fn skip_biome_paletted_container_779(buf: &[u8], cursor: &mut usize) -> Result<(), ProtoError> {
    let _ = decode_biome_paletted_container_779(buf, cursor)?;
    Ok(())
}

/// Decode chunk sections for Java `26.4.1` (`protocol >= 779`).
pub fn decode_chunk_sections_779(data: &[u8], section_count: usize) -> Result<Vec<DecodedSection>, ProtoError> {
    let mut cursor = 0;
    let mut sections = Vec::with_capacity(section_count);
    for _ in 0..section_count {
        if cursor >= data.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let block_count = read_i16_be(data, &mut cursor)?;
        let _fluid_count = read_i16_be(data, &mut cursor)?;
        let states = decode_block_paletted_container_779(data, &mut cursor)?;
        let primary_biome = decode_biome_paletted_container_779(data, &mut cursor)?;
        sections.push(DecodedSection { block_count, states, primary_biome });
    }
    Ok(sections)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_varint;

    #[test]
    fn single_valued_section_decodes_all_4096_blocks() {
        let mut buf = vec![0u8]; // bpe = 0
        write_varint(&mut buf, 42);
        let mut cursor = 0;
        let states = decode_block_paletted_container(&buf, &mut cursor).unwrap();
        assert_eq!(states.len(), SECTION_VOLUME);
        assert!(states.iter().all(|&id| id == 42));
        assert_eq!(cursor, buf.len());
    }

    #[test]
    fn biome_paletted_container_779_decodes_single_and_indirect() {
        let mut single = vec![0u8];
        write_varint(&mut single, 47);
        let mut c = 0;
        assert_eq!(decode_biome_paletted_container_779(&single, &mut c).unwrap(), Some(47));

        let mut indirect = vec![2u8]; // bpe=2 -> 32 entries/long -> 128 longs
        write_varint(&mut indirect, 3);
        write_varint(&mut indirect, 10);
        write_varint(&mut indirect, 25);
        write_varint(&mut indirect, 41);
        let sample_idx = (8 << 8) | (8 << 4) | 8; // 2184
        let long_idx = sample_idx / 32;
        let bit_off = (sample_idx % 32) * 2;
        for i in 0..128usize {
            let w: u64 = if i == long_idx { 2u64 << bit_off } else { 0 };
            indirect.extend_from_slice(&w.to_be_bytes());
        }
        let mut c2 = 0;
        assert_eq!(decode_biome_paletted_container_779(&indirect, &mut c2).unwrap(), Some(41));
    }

    #[test]
    fn indirect_palette_section_decodes_non_spanning_bits() {
        let mut buf = vec![4u8]; // bpe = 4 (16 entries per u64)
        write_varint(&mut buf, 2); // palette length
        write_varint(&mut buf, 0); // index 0 -> air
        write_varint(&mut buf, 1); // index 1 -> stone

        let long_count = SECTION_VOLUME.div_ceil(16);
        write_varint(&mut buf, long_count as i32);
        for l in 0..long_count {
            // Put stone (palette index 1) at slot 0 of the first long only.
            let word: u64 = if l == 0 { 1u64 } else { 0u64 };
            buf.extend_from_slice(&word.to_be_bytes());
        }

        let mut cursor = 0;
        let states = decode_block_paletted_container(&buf, &mut cursor).unwrap();
        assert_eq!(states[0], 1);
        assert_eq!(states[1], 0);
        assert_eq!(states[4095], 0);
    }
}
