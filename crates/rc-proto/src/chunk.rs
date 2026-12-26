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
    /// Full 4x4x4 quart-resolution biome registry IDs indexed as `(by << 4) | (bz << 2) | bx`.
    pub biomes_4x4x4: Option<[u16; 64]>,
}

/// Decoded text face (front or back) of a Vanilla `minecraft:sign` or `minecraft:hanging_sign`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignTextFace {
    pub lines: [String; 4],
    /// Vanilla dye color name (e.g. `"black"`, `"white"`, `"yellow"`, `"cyan"`).
    pub color: String,
    /// True when dyed with a Glow Ink Sac (`has_glowing_text: 1b`).
    pub has_glowing_text: bool,
}

impl Default for SignTextFace {
    fn default() -> Self {
        Self {
            lines: std::array::from_fn(|_| String::new()),
            color: "black".to_owned(),
            has_glowing_text: false,
        }
    }
}

/// Decoded double-sided sign NBT (`front_text` + `back_text`).
#[derive(Clone, Debug, Eq, PartialEq, Default)]
pub struct SignNbtData {
    pub front_text: SignTextFace,
    pub back_text: SignTextFace,
}

/// Single decoded layer in a Vanilla Banner's `patterns` NBT list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BannerPatternLayer {
    /// Pattern identifier or legacy 2-letter code (e.g. `"minecraft:border"`, `"stripe_center"`, `"bo"`).
    pub pattern: String,
    /// Vanilla dye color name (e.g. `"white"`, `"red"`, `"yellow"`).
    pub color: String,
}

/// Decoded NBT payload for a Vanilla command block (`Command`, `auto`, `TrackOutput`, `LastOutput`, etc.).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandBlockNbtData {
    pub command: String,
    pub auto: bool,
    pub track_output: bool,
    pub last_output: Option<String>,
    pub powered: bool,
    pub condition_met: bool,
    pub success_count: i32,
    pub update_last_execution: bool,
    pub last_execution: i64,
}

/// Decoded NBT payload for a Vanilla structure block (`name`, `posX/Y/Z`, `sizeX/Y/Z`, `rotation`,
/// `mirror`, `mode`, `integrity`, `seed`, `metadata`, flags).
#[derive(Clone, Debug, PartialEq)]
pub struct StructureBlockNbtData {
    pub name: String,
    pub pos_x: i32,
    pub pos_y: i32,
    pub pos_z: i32,
    pub size_x: i32,
    pub size_y: i32,
    pub size_z: i32,
    pub rotation: String,
    pub mirror: String,
    pub mode: String,
    pub integrity: f32,
    pub seed: i64,
    pub metadata: String,
    pub ignore_entities: bool,
    pub show_air: bool,
    pub show_bounding_box: bool,
    pub strict: bool,
    pub powered: bool,
}

impl Default for StructureBlockNbtData {
    fn default() -> Self {
        Self {
            name: String::new(),
            pos_x: 0,
            pos_y: 0,
            pos_z: 0,
            size_x: 0,
            size_y: 0,
            size_z: 0,
            rotation: String::new(),
            mirror: String::new(),
            mode: String::new(),
            integrity: 1.0,
            seed: 0,
            metadata: String::new(),
            ignore_entities: false,
            show_air: false,
            show_bounding_box: false,
            strict: false,
            powered: false,
        }
    }
}

/// Decoded block entity entry carried inside `ChunkData` or `BlockEntityData`.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedBlockEntity {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub kind: i32,
    pub sign_text: Option<SignNbtData>,
    pub banner_patterns: Vec<BannerPatternLayer>,
    pub campfire_items: [Option<String>; 4],
    pub spawner_entity: Option<String>,
    pub command_block: Option<CommandBlockNbtData>,
    pub structure_block: Option<StructureBlockNbtData>,
}

/// Decoded chunk column `(chunk_x, chunk_z)` emitted from `rc-proto` to the engine.
#[derive(Clone, Debug)]
pub struct DecodedChunk {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub sections: Vec<DecodedSection>,
    pub block_entities: Vec<DecodedBlockEntity>,
    /// Inline sky/block light data trailing `LevelChunkWithLight` when present.
    pub light: Option<crate::light_packet::LightData>,
}

#[inline]
pub fn read_i16_be(buf: &[u8], cursor: &mut usize) -> Result<i16, ProtoError> {
    let end = (*cursor).checked_add(2).ok_or(ProtoError::UnexpectedEof)?;
    if end > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let val = i16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]);
    *cursor = end;
    Ok(val)
}

#[inline]
pub fn read_i32_be(buf: &[u8], cursor: &mut usize) -> Result<i32, ProtoError> {
    let end = (*cursor).checked_add(4).ok_or(ProtoError::UnexpectedEof)?;
    if end > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let val = i32::from_be_bytes([
        buf[*cursor],
        buf[*cursor + 1],
        buf[*cursor + 2],
        buf[*cursor + 3],
    ]);
    *cursor = end;
    Ok(val)
}

#[inline]
pub fn read_i64_be(buf: &[u8], cursor: &mut usize) -> Result<i64, ProtoError> {
    let end = (*cursor).checked_add(8).ok_or(ProtoError::UnexpectedEof)?;
    let slice = buf.get(*cursor..end).ok_or(ProtoError::UnexpectedEof)?;
    let arr: [u8; 8] = slice.try_into().map_err(|_| ProtoError::UnexpectedEof)?;
    *cursor = end;
    Ok(i64::from_be_bytes(arr))
}

#[inline]
pub fn read_f64_be(buf: &[u8], cursor: &mut usize) -> Result<f64, ProtoError> {
    let end = (*cursor).checked_add(8).ok_or(ProtoError::UnexpectedEof)?;
    let slice = buf.get(*cursor..end).ok_or(ProtoError::UnexpectedEof)?;
    let arr: [u8; 8] = slice.try_into().map_err(|_| ProtoError::UnexpectedEof)?;
    *cursor = end;
    Ok(f64::from_be_bytes(arr))
}

#[inline]
pub fn read_f32_be(buf: &[u8], cursor: &mut usize) -> Result<f32, ProtoError> {
    let end = (*cursor).checked_add(4).ok_or(ProtoError::UnexpectedEof)?;
    let slice = buf.get(*cursor..end).ok_or(ProtoError::UnexpectedEof)?;
    let arr: [u8; 4] = slice.try_into().map_err(|_| ProtoError::UnexpectedEof)?;
    *cursor = end;
    Ok(f32::from_be_bytes(arr))
}

/// Decode a single vanilla `PalettedContainer<BlockState>` (4096 entries).
pub fn decode_block_paletted_container(
    buf: &[u8],
    cursor: &mut usize,
) -> Result<Vec<u32>, ProtoError> {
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
            return Err(ProtoError::Io(format!(
                "invalid palette length: {palette_len}"
            )));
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
        return Err(ProtoError::Io(format!(
            "negative long_count: {long_count_raw}"
        )));
    }
    let long_count = long_count_raw as usize;
    let byte_len = long_count
        .checked_mul(8)
        .ok_or_else(|| ProtoError::Io("long_count overflow".to_owned()))?;
    if (*cursor)
        .checked_add(byte_len)
        .is_none_or(|end| end > buf.len())
    {
        return Err(ProtoError::UnexpectedEof);
    }

    let mask = if bpe >= 64 {
        u64::MAX
    } else {
        (1u64 << bpe) - 1
    };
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
fn decode_biome_paletted_container_grid(
    buf: &[u8],
    cursor: &mut usize,
) -> Result<(Option<u32>, Option<[u16; 64]>), ProtoError> {
    if *cursor >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let bpe = buf[*cursor] as usize;
    *cursor += 1;
    if bpe == 0 {
        let biome_id = read_varint(buf, cursor)?.max(0) as u32;
        return Ok((
            Some(biome_id),
            Some([biome_id.min(u16::MAX as u32) as u16; 64]),
        ));
    }
    let mut palette = Vec::new();
    if bpe <= 3 {
        let palette_len = read_varint(buf, cursor)?;
        if !(0..=4096).contains(&palette_len) {
            return Err(ProtoError::Io(format!(
                "invalid biome palette length: {palette_len}"
            )));
        }
        palette.reserve(palette_len as usize);
        for _ in 0..palette_len {
            palette.push(read_varint(buf, cursor)?.max(0) as u32);
        }
    }
    let long_count_raw = read_varint(buf, cursor)?;
    if long_count_raw < 0 {
        return Err(ProtoError::Io(format!(
            "negative biome long_count: {long_count_raw}"
        )));
    }
    let long_count = long_count_raw as usize;
    let byte_len = long_count
        .checked_mul(8)
        .ok_or_else(|| ProtoError::Io("biome long_count overflow".to_owned()))?;
    if (*cursor)
        .checked_add(byte_len)
        .is_none_or(|end| end > buf.len())
    {
        return Err(ProtoError::UnexpectedEof);
    }
    let start = *cursor;
    *cursor += byte_len;
    let mut primary = palette.first().copied();
    let mut grid = [primary.unwrap_or(0) as u16; 64];
    if bpe > 0 && bpe <= 64 && long_count > 0 {
        let entries_per_long = (64 / bpe).max(1);
        let mask = if bpe == 64 {
            u64::MAX
        } else {
            (1u64 << bpe) - 1
        };
        for (sample_idx, cell) in grid.iter_mut().enumerate() {
            let long_idx = sample_idx / entries_per_long;
            if long_idx >= long_count {
                break;
            }
            let bit_off = (sample_idx % entries_per_long) * bpe;
            let off = start + long_idx * 8;
            let word = u64::from_be_bytes([
                buf[off],
                buf[off + 1],
                buf[off + 2],
                buf[off + 3],
                buf[off + 4],
                buf[off + 5],
                buf[off + 6],
                buf[off + 7],
            ]);
            let raw = ((word >> bit_off) & mask) as u32;
            let val = if bpe <= 3 {
                palette.get(raw as usize).copied().or(primary).unwrap_or(0)
            } else {
                raw
            };
            *cell = val.min(u16::MAX as u32) as u16;
        }
        primary = Some(grid[42] as u32); // center (2, 2, 2) in 4x4x4
    }
    Ok((primary, Some(grid)))
}

/// Decode a biome `PalettedContainer` (64 entries = 4x4x4), returning the center-voxel biome ID.
pub fn decode_biome_paletted_container(
    buf: &[u8],
    cursor: &mut usize,
) -> Result<Option<u32>, ProtoError> {
    Ok(decode_biome_paletted_container_grid(buf, cursor)?.0)
}

/// Skip a biome `PalettedContainer` (64 entries = 4x4x4).
pub fn skip_biome_paletted_container(buf: &[u8], cursor: &mut usize) -> Result<(), ProtoError> {
    let _ = decode_biome_paletted_container(buf, cursor)?;
    Ok(())
}

/// Decode all `section_count` vertical sections from a chunk column `data` byte slice.
pub fn decode_chunk_sections(
    data: &[u8],
    section_count: usize,
) -> Result<Vec<DecodedSection>, ProtoError> {
    let mut cursor = 0;
    let mut sections = Vec::with_capacity(section_count);
    for _ in 0..section_count {
        let block_count = read_i16_be(data, &mut cursor)?;
        let states = decode_block_paletted_container(data, &mut cursor)?;
        let (primary_biome, biomes_4x4x4) =
            decode_biome_paletted_container_grid(data, &mut cursor)?;
        sections.push(DecodedSection {
            block_count,
            states,
            primary_biome,
            biomes_4x4x4,
        });
    }
    Ok(sections)
}

/// Decode a 26.4.1 (`protocol >= 779`) `PalettedContainer<BlockState>` using `readFixedSizeLongArray`
/// (no VarInt long_count prefix before the `u64` array).
pub fn decode_block_paletted_container_779(
    buf: &[u8],
    cursor: &mut usize,
) -> Result<Vec<u32>, ProtoError> {
    if *cursor >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let bpe = buf[*cursor] as usize;
    *cursor += 1;
    if bpe == 0 {
        let single_id = read_varint(buf, cursor)? as u32;
        return Ok(vec![single_id; SECTION_VOLUME]);
    }
    if bpe > 24 {
        return Err(ProtoError::Io(format!("invalid block bpe: {bpe}")));
    }
    let palette = if bpe <= 8 {
        let palette_len = read_varint(buf, cursor)?;
        if !(0..=4096).contains(&palette_len) {
            return Err(ProtoError::Io(format!(
                "invalid palette length: {palette_len}"
            )));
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
    let byte_len = long_count
        .checked_mul(8)
        .ok_or_else(|| ProtoError::Io("long_count overflow".to_owned()))?;
    if (*cursor)
        .checked_add(byte_len)
        .is_none_or(|end| end > buf.len())
    {
        return Err(ProtoError::UnexpectedEof);
    }
    let mask = if bpe >= 64 {
        u64::MAX
    } else {
        (1u64 << bpe) - 1
    };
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
fn decode_biome_paletted_container_779_grid(
    buf: &[u8],
    cursor: &mut usize,
) -> Result<(Option<u32>, Option<[u16; 64]>), ProtoError> {
    if *cursor >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let bpe = buf[*cursor] as usize;
    *cursor += 1;
    if bpe == 0 {
        let biome_id = read_varint(buf, cursor)?.max(0) as u32;
        return Ok((
            Some(biome_id),
            Some([biome_id.min(u16::MAX as u32) as u16; 64]),
        ));
    }
    if bpe > 16 {
        return Err(ProtoError::Io(format!("invalid biome bpe: {bpe}")));
    }
    let mut palette = Vec::new();
    if bpe <= 3 {
        let palette_len = read_varint(buf, cursor)?;
        if !(0..=4096).contains(&palette_len) {
            return Err(ProtoError::Io(format!(
                "invalid biome palette length: {palette_len}"
            )));
        }
        palette.reserve(palette_len as usize);
        for _ in 0..palette_len {
            palette.push(read_varint(buf, cursor)?.max(0) as u32);
        }
    }
    let entries_per_long = 64 / bpe;
    // Java 26.4.1 upgraded section biomes (`Strategy.createForBiomes`) to 16x16x16 (4096 entries)!
    let long_count = SECTION_VOLUME.div_ceil(entries_per_long);
    let byte_len = long_count
        .checked_mul(8)
        .ok_or_else(|| ProtoError::Io("biome long_count overflow".to_owned()))?;
    if (*cursor)
        .checked_add(byte_len)
        .is_none_or(|end| end > buf.len())
    {
        return Err(ProtoError::UnexpectedEof);
    }
    let start = *cursor;
    *cursor += byte_len;
    let mut primary = palette.first().copied();
    let mut grid = [primary.unwrap_or(0) as u16; 64];
    if long_count > 0 {
        let mask = if bpe == 64 {
            u64::MAX
        } else {
            (1u64 << bpe) - 1
        };
        let sample_at = |sample_idx: usize| -> Option<u32> {
            let long_idx = sample_idx / entries_per_long;
            if long_idx >= long_count {
                return None;
            }
            let bit_off = (sample_idx % entries_per_long) * bpe;
            let off = start + long_idx * 8;
            let word = u64::from_be_bytes([
                buf[off],
                buf[off + 1],
                buf[off + 2],
                buf[off + 3],
                buf[off + 4],
                buf[off + 5],
                buf[off + 6],
                buf[off + 7],
            ]);
            let raw = ((word >> bit_off) & mask) as u32;
            if bpe <= 3 {
                palette.get(raw as usize).copied().or(primary)
            } else {
                Some(raw)
            }
        };
        // Downsample 16x16x16 biome container to 4x4x4 quart centers (bx*4+2, by*4+2, bz*4+2)
        for by in 0..4usize {
            let y = by * 4 + 2;
            for bz in 0..4usize {
                let z = bz * 4 + 2;
                for bx in 0..4usize {
                    let x = bx * 4 + 2;
                    let idx16 = (y << 8) | (z << 4) | x;
                    if let Some(v) = sample_at(idx16) {
                        grid[(by << 4) | (bz << 2) | bx] = v.min(u16::MAX as u32) as u16;
                    }
                }
            }
        }
        let center_idx = (8 << 8) | (8 << 4) | 8; // center (8, 8, 8)
        if let Some(v) = sample_at(center_idx) {
            primary = Some(v);
        }
    }
    Ok((primary, Some(grid)))
}

/// Decode a 26.4.1 (`protocol >= 779`) biome `PalettedContainer` (4096 entries, fixed-size long array),
/// returning the center-voxel biome registry ID.
pub fn decode_biome_paletted_container_779(
    buf: &[u8],
    cursor: &mut usize,
) -> Result<Option<u32>, ProtoError> {
    Ok(decode_biome_paletted_container_779_grid(buf, cursor)?.0)
}

/// Skip a 26.4.1 (`protocol >= 779`) biome `PalettedContainer`.
pub fn skip_biome_paletted_container_779(buf: &[u8], cursor: &mut usize) -> Result<(), ProtoError> {
    let _ = decode_biome_paletted_container_779(buf, cursor)?;
    Ok(())
}

/// Decode chunk sections for Java `26.4.1` (`protocol >= 779`).
pub fn decode_chunk_sections_779(
    data: &[u8],
    section_count: usize,
) -> Result<Vec<DecodedSection>, ProtoError> {
    let mut cursor = 0;
    let mut sections = Vec::with_capacity(section_count);
    for _ in 0..section_count {
        if cursor >= data.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let block_count = read_i16_be(data, &mut cursor)?;
        let _fluid_count = read_i16_be(data, &mut cursor)?;
        let states = decode_block_paletted_container_779(data, &mut cursor)?;
        let (primary_biome, biomes_4x4x4) =
            decode_biome_paletted_container_779_grid(data, &mut cursor)?;
        sections.push(DecodedSection {
            block_count,
            states,
            primary_biome,
            biomes_4x4x4,
        });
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
        assert_eq!(
            decode_biome_paletted_container_779(&single, &mut c).unwrap(),
            Some(47)
        );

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
        assert_eq!(
            decode_biome_paletted_container_779(&indirect, &mut c2).unwrap(),
            Some(41)
        );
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
