//! Java Edition `26.4.1` (Protocol 779 & 769) Vanilla `LightData` & `UpdateLight` wire decoder.
//!
//! Decodes the official Mojang `LightData` format embedded in both `LevelChunkWithLight` and
//! standalone `UpdateLight` packets:
//! - `sky_y_mask` (`BitSet`), `block_y_mask` (`BitSet`)
//! - `empty_sky_y_mask` (`BitSet`), `empty_block_y_mask` (`BitSet`)
//! - `sky_updates` (`Vec<[u8; 2048]>`), `block_updates` (`Vec<[u8; 2048]>`)
//!
//! Every nibble array is strictly validated to be exactly `2048` bytes (`4096` blocks × 4 bits),
//! and section counts are bounded to prevent OOM or panic on malformed packets.

use crate::chunk::read_i64_be;
use crate::{ProtoError, read_varint, write_varint};

/// Exact byte length of one 16×16×16 Vanilla nibble light section (4096 × 4 bits).
pub const LIGHT_SECTION_BYTES: usize = 2048;

/// Hard upper bound on light sections per chunk column (Overworld uses 26: 24 + below + above).
pub const MAX_LIGHT_SECTIONS: usize = 64;

/// Hard upper bound on `u64` words in a Vanilla `LightData` `BitSet` (256 bits).
pub const MAX_BITSET_LONGS: usize = 4;

/// Vanilla Java Edition `BitSet` (VarInt `long_count` followed by big-endian `u64` words).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LightBitSet {
    pub words: Vec<u64>,
}

impl LightBitSet {
    pub fn from_u64(mask: u64) -> Self {
        if mask == 0 {
            Self { words: Vec::new() }
        } else {
            Self { words: vec![mask] }
        }
    }

    pub fn decode(buf: &[u8], cursor: &mut usize) -> Result<Self, ProtoError> {
        let len_raw = read_varint(buf, cursor)?;
        if len_raw < 0 || (len_raw as usize) > MAX_BITSET_LONGS {
            return Err(ProtoError::Io(format!(
                "invalid LightData BitSet word count: {len_raw}"
            )));
        }
        let len = len_raw as usize;
        let mut words = Vec::with_capacity(len);
        for _ in 0..len {
            let v = read_i64_be(buf, cursor)? as u64;
            words.push(v);
        }
        Ok(Self { words })
    }

    /// Decode Java 26.4.1 (`ByteBufCodecs.BIT_SET`, Protocol 779+) byte-array BitSet
    /// (`VarInt byte_len` + little-endian bytes, matching `BitSet.valueOf(byte[])`).
    pub fn decode_bytes(buf: &[u8], cursor: &mut usize) -> Result<Self, ProtoError> {
        let len_raw = read_varint(buf, cursor)?;
        let max_bytes = MAX_BITSET_LONGS * 8;
        if len_raw < 0 || (len_raw as usize) > max_bytes {
            return Err(ProtoError::Io(format!(
                "invalid LightData BitSet byte count: {len_raw}"
            )));
        }
        let len = len_raw as usize;
        let end = cursor.checked_add(len).ok_or(ProtoError::UnexpectedEof)?;
        if end > buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let slice = &buf[*cursor..end];
        *cursor = end;
        let word_count = len.div_ceil(8);
        let mut words = vec![0u64; word_count];
        for (i, &b) in slice.iter().enumerate() {
            words[i / 8] |= (b as u64) << ((i % 8) * 8);
        }
        Ok(Self { words })
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        write_varint(out, self.words.len() as i32);
        for &w in &self.words {
            out.extend_from_slice(&w.to_be_bytes());
        }
    }

    #[inline]
    pub fn is_set(&self, bit: usize) -> bool {
        let word_idx = bit / 64;
        let bit_idx = bit % 64;
        self.words
            .get(word_idx)
            .map(|&w| ((w >> bit_idx) & 1) != 0)
            .unwrap_or(false)
    }

    pub fn set(&mut self, bit: usize) {
        let word_idx = bit / 64;
        let bit_idx = bit % 64;
        if word_idx >= MAX_BITSET_LONGS {
            return;
        }
        if self.words.len() <= word_idx {
            self.words.resize(word_idx + 1, 0);
        }
        self.words[word_idx] |= 1u64 << bit_idx;
    }

    #[inline]
    pub fn count_ones(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// Return all set bit indices in ascending order.
    pub fn set_bits(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.count_ones());
        for (wi, &word) in self.words.iter().enumerate() {
            let mut rem = word;
            while rem != 0 {
                let tz = rem.trailing_zeros() as usize;
                out.push(wi * 64 + tz);
                rem &= rem - 1;
            }
        }
        out
    }

    #[inline]
    pub fn low_u64(&self) -> u64 {
        self.words.first().copied().unwrap_or(0)
    }
}

/// Sparse-folded 2048-byte Vanilla light nibble array decoded directly from the wire.
///
/// Uses a word-wide (`u64`) scan on receipt so uniform sections (`0x00` -> `Uniform(0)`,
/// `0xFF` -> `Uniform(15)`, or any constant level) incur zero 2 KiB heap allocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CompactNibbleArray {
    Uniform(u8),
    Dense(Box<[u8; LIGHT_SECTION_BYTES]>),
}

impl CompactNibbleArray {
    /// Word-wide (`u64`) scan over a 2048-byte slice to detect uniform nibble values.
    #[inline]
    pub fn detect_uniform(slice: &[u8]) -> Option<u8> {
        if slice.len() != LIGHT_SECTION_BYTES {
            return None;
        }
        let first = slice[0];
        let lo = first & 0x0F;
        let hi = (first >> 4) & 0x0F;
        if lo != hi {
            return None;
        }
        let target_word = u64::from_ne_bytes([first; 8]);
        for chunk in slice.chunks_exact(8) {
            let word = u64::from_ne_bytes([
                chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
            ]);
            if word != target_word {
                return None;
            }
        }
        Some(lo)
    }

    /// Build from a 2048-byte wire slice, folding uniform sections to `Uniform(level)` with 0 heap bytes.
    pub fn from_wire_slice(slice: &[u8]) -> Self {
        debug_assert_eq!(slice.len(), LIGHT_SECTION_BYTES);
        if let Some(level) = Self::detect_uniform(slice) {
            Self::Uniform(level)
        } else {
            let mut arr = Box::new([0u8; LIGHT_SECTION_BYTES]);
            arr.copy_from_slice(slice);
            Self::Dense(arr)
        }
    }

    /// Encode back to exact 2048-byte Vanilla wire representation.
    pub fn encode_bytes(&self, out: &mut Vec<u8>) {
        match self {
            Self::Uniform(level) => {
                let b = (*level & 0x0F) | ((*level & 0x0F) << 4);
                out.resize(out.len() + LIGHT_SECTION_BYTES, b);
            }
            Self::Dense(arr) => out.extend_from_slice(arr.as_ref()),
        }
    }

    #[inline]
    pub fn get_nibble(&self, lx: usize, ly: usize, lz: usize) -> u8 {
        match self {
            Self::Uniform(v) => *v,
            Self::Dense(arr) => {
                let idx = (ly << 8) | (lz << 4) | lx;
                let b = arr[idx >> 1];
                if (idx & 1) == 0 {
                    b & 0x0F
                } else {
                    (b >> 4) & 0x0F
                }
            }
        }
    }
}

/// Complete Vanilla `LightData` payload (shared by `LevelChunkWithLight` and `UpdateLight`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LightData {
    pub sky_y_mask: LightBitSet,
    pub block_y_mask: LightBitSet,
    pub empty_sky_y_mask: LightBitSet,
    pub empty_block_y_mask: LightBitSet,
    pub sky_updates: Vec<CompactNibbleArray>,
    pub block_updates: Vec<CompactNibbleArray>,
}

impl LightData {
    /// Decode Vanilla `LightData` from `buf` starting at `cursor`.
    pub fn decode(buf: &[u8], cursor: &mut usize) -> Result<Self, ProtoError> {
        let sky_y_mask = LightBitSet::decode(buf, cursor)?;
        let block_y_mask = LightBitSet::decode(buf, cursor)?;
        let empty_sky_y_mask = LightBitSet::decode(buf, cursor)?;
        let empty_block_y_mask = LightBitSet::decode(buf, cursor)?;

        let sky_updates =
            decode_nibble_array_list(buf, cursor, "sky_updates", sky_y_mask.count_ones())?;
        let block_updates =
            decode_nibble_array_list(buf, cursor, "block_updates", block_y_mask.count_ones())?;

        Ok(Self {
            sky_y_mask,
            block_y_mask,
            empty_sky_y_mask,
            empty_block_y_mask,
            sky_updates,
            block_updates,
        })
    }

    /// Decode Java 26.4.1 (Protocol 779) `LightData` using byte-array `ByteBufCodecs.BIT_SET`.
    pub fn decode_779(buf: &[u8], cursor: &mut usize) -> Result<Self, ProtoError> {
        let sky_y_mask = LightBitSet::decode_bytes(buf, cursor)?;
        let block_y_mask = LightBitSet::decode_bytes(buf, cursor)?;
        let empty_sky_y_mask = LightBitSet::decode_bytes(buf, cursor)?;
        let empty_block_y_mask = LightBitSet::decode_bytes(buf, cursor)?;

        let sky_updates =
            decode_nibble_array_list(buf, cursor, "sky_updates", sky_y_mask.count_ones())?;
        let block_updates =
            decode_nibble_array_list(buf, cursor, "block_updates", block_y_mask.count_ones())?;

        Ok(Self {
            sky_y_mask,
            block_y_mask,
            empty_sky_y_mask,
            empty_block_y_mask,
            sky_updates,
            block_updates,
        })
    }

    /// Encode `LightData` in exact Vanilla wire format.
    pub fn encode(&self, out: &mut Vec<u8>) {
        self.sky_y_mask.encode(out);
        self.block_y_mask.encode(out);
        self.empty_sky_y_mask.encode(out);
        self.empty_block_y_mask.encode(out);
        encode_nibble_array_list(&self.sky_updates, out);
        encode_nibble_array_list(&self.block_updates, out);
    }

    /// Map sky light masks + nibble arrays to `(section_y, Option<&[u8; 2048]>)`.
    /// Per Vanilla protocol, bit `0` corresponds to `min_section_y - 1` (one section below world bottom).
    /// `None` indicates an empty (all-zero) sky section from `empty_sky_y_mask`.
    pub fn sky_sections(&self, min_section_y: i32) -> Vec<(i32, Option<&CompactNibbleArray>)> {
        map_masked_sections(
            &self.sky_y_mask,
            &self.empty_sky_y_mask,
            &self.sky_updates,
            min_section_y,
        )
    }

    /// Map block light masks + nibble arrays to `(section_y, Option<&CompactNibbleArray>)`.
    /// Per Vanilla protocol, bit `0` corresponds to `min_section_y - 1`.
    /// `None` indicates an empty (all-zero) block section from `empty_block_y_mask`.
    pub fn block_sections(&self, min_section_y: i32) -> Vec<(i32, Option<&CompactNibbleArray>)> {
        map_masked_sections(
            &self.block_y_mask,
            &self.empty_block_y_mask,
            &self.block_updates,
            min_section_y,
        )
    }
}

fn map_masked_sections<'a>(
    present_mask: &LightBitSet,
    empty_mask: &LightBitSet,
    updates: &'a [CompactNibbleArray],
    min_section_y: i32,
) -> Vec<(i32, Option<&'a CompactNibbleArray>)> {
    let base_y = min_section_y.saturating_sub(1);
    let mut out = Vec::with_capacity(updates.len() + empty_mask.count_ones());

    for bit in empty_mask.set_bits() {
        if !present_mask.is_set(bit) {
            out.push((base_y.saturating_add(bit as i32), None));
        }
    }
    for (bit, arr) in present_mask.set_bits().into_iter().zip(updates.iter()) {
        out.push((base_y.saturating_add(bit as i32), Some(arr)));
    }
    out
}

fn decode_nibble_array_list(
    buf: &[u8],
    cursor: &mut usize,
    label: &str,
    expected_count: usize,
) -> Result<Vec<CompactNibbleArray>, ProtoError> {
    let count_raw = read_varint(buf, cursor)?;
    if count_raw < 0 || (count_raw as usize) > MAX_LIGHT_SECTIONS {
        return Err(ProtoError::Io(format!(
            "invalid LightData {label} section count: {count_raw}"
        )));
    }
    let count = count_raw as usize;
    if count != expected_count {
        return Err(ProtoError::Io(format!(
            "LightData {label} count ({count}) does not match mask bits ({expected_count})"
        )));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let byte_len = read_varint(buf, cursor)?;
        if byte_len != LIGHT_SECTION_BYTES as i32 {
            return Err(ProtoError::Io(format!(
                "invalid LightData {label} section byte length: {byte_len} (expected {LIGHT_SECTION_BYTES})"
            )));
        }
        let end = cursor
            .checked_add(LIGHT_SECTION_BYTES)
            .ok_or(ProtoError::UnexpectedEof)?;
        if end > buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let compact = CompactNibbleArray::from_wire_slice(&buf[*cursor..end]);
        *cursor = end;
        out.push(compact);
    }
    Ok(out)
}

fn encode_nibble_array_list(arrays: &[CompactNibbleArray], out: &mut Vec<u8>) {
    write_varint(out, arrays.len() as i32);
    for arr in arrays {
        write_varint(out, LIGHT_SECTION_BYTES as i32);
        arr.encode_bytes(out);
    }
}

/// Standalone Play S2C `UpdateLight` packet (`chunk_x`, `chunk_z`, `LightData`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateLightPacket {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub light: LightData,
}

impl UpdateLightPacket {
    pub fn decode(body: &[u8]) -> Result<Self, ProtoError> {
        let mut cursor = 0usize;
        let chunk_x = read_varint(body, &mut cursor)?;
        let chunk_z = read_varint(body, &mut cursor)?;
        let light = LightData::decode(body, &mut cursor)?;
        if cursor != body.len() {
            return Err(ProtoError::Io(format!(
                "UpdateLightPacket has {} trailing byte(s)",
                body.len() - cursor
            )));
        }
        Ok(Self {
            chunk_x,
            chunk_z,
            light,
        })
    }

    /// Decode Java 26.4.1 (Protocol 779) `ClientboundLightUpdatePacket` (`ByteBufCodecs.BIT_SET`).
    pub fn decode_779(body: &[u8]) -> Result<Self, ProtoError> {
        let mut cursor = 0usize;
        let chunk_x = read_varint(body, &mut cursor)?;
        let chunk_z = read_varint(body, &mut cursor)?;
        let light = LightData::decode_779(body, &mut cursor)?;
        if cursor != body.len() {
            return Err(ProtoError::Io(format!(
                "UpdateLightPacket(779) has {} trailing byte(s)",
                body.len() - cursor
            )));
        }
        Ok(Self {
            chunk_x,
            chunk_z,
            light,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        write_varint(&mut out, self.chunk_x);
        write_varint(&mut out, self.chunk_z);
        self.light.encode(&mut out);
        out
    }
}

/// Read a 4-bit light value (`0..=15`) from a Vanilla 2048-byte `DataLayer` nibble array.
///
/// Exact Vanilla YZX layout: `index = (ly << 8) | (lz << 4) | lx`,
/// `byte = data[index >> 1]`, even `index` -> low nibble (`& 0x0F`), odd `index` -> high nibble (`>> 4`).
/// Returns `0` if any local coordinate is `>= 16`.
#[inline]
pub fn nibble_get(data: &[u8; LIGHT_SECTION_BYTES], lx: usize, ly: usize, lz: usize) -> u8 {
    if lx >= 16 || ly >= 16 || lz >= 16 {
        return 0;
    }
    let idx = (ly << 8) | (lz << 4) | lx;
    let byte = data[idx >> 1];
    if (idx & 1) == 0 {
        byte & 0x0F
    } else {
        (byte >> 4) & 0x0F
    }
}

/// Write a 4-bit light value (`0..=15`) into a Vanilla 2048-byte `DataLayer` nibble array.
/// No-op if any local coordinate is `>= 16`.
#[inline]
pub fn nibble_set(
    data: &mut [u8; LIGHT_SECTION_BYTES],
    lx: usize,
    ly: usize,
    lz: usize,
    value: u8,
) {
    if lx >= 16 || ly >= 16 || lz >= 16 {
        return;
    }
    let idx = (ly << 8) | (lz << 4) | lx;
    let v = value & 0x0F;
    let byte = &mut data[idx >> 1];
    if (idx & 1) == 0 {
        *byte = (*byte & 0xF0) | v;
    } else {
        *byte = (*byte & 0x0F) | (v << 4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nibble_get_set_matches_vanilla_yzx_packing() {
        let mut arr = [0u8; LIGHT_SECTION_BYTES];
        // Even index (x=0, y=3, z=5) -> low nibble; odd index (x=1, y=3, z=5) -> high nibble
        nibble_set(&mut arr, 0, 3, 5, 11);
        nibble_set(&mut arr, 1, 3, 5, 14);
        let byte_idx = ((3 << 8) | (5 << 4)) >> 1;
        assert_eq!(arr[byte_idx], (14 << 4) | 11);
        assert_eq!(nibble_get(&arr, 0, 3, 5), 11);
        assert_eq!(nibble_get(&arr, 1, 3, 5), 14);
        assert_eq!(nibble_get(&arr, 16, 0, 0), 0);
    }

    #[test]
    fn update_light_packet_roundtrip_and_section_mapping() {
        let mut sky_arr = [0u8; LIGHT_SECTION_BYTES];
        nibble_set(&mut sky_arr, 4, 8, 12, 15);
        let mut blk_arr = [0u8; LIGHT_SECTION_BYTES];
        nibble_set(&mut blk_arr, 7, 2, 9, 13);

        let mut sky_mask = LightBitSet::default();
        sky_mask.set(5); // min_section_y (-4) - 1 + 5 = section y=0
        let mut empty_sky_mask = LightBitSet::default();
        empty_sky_mask.set(0); // section y=-5

        let mut block_mask = LightBitSet::default();
        block_mask.set(6); // section y=1
        let mut empty_block_mask = LightBitSet::default();
        empty_block_mask.set(1); // section y=-4

        let pkt = UpdateLightPacket {
            chunk_x: -3,
            chunk_z: 12,
            light: LightData {
                sky_y_mask: sky_mask,
                block_y_mask: block_mask,
                empty_sky_y_mask: empty_sky_mask,
                empty_block_y_mask: empty_block_mask,
                sky_updates: vec![CompactNibbleArray::from_wire_slice(&sky_arr)],
                block_updates: vec![CompactNibbleArray::from_wire_slice(&blk_arr)],
            },
        };

        let wire = pkt.encode();
        let decoded = UpdateLightPacket::decode(&wire).expect("roundtrip decode ok");
        assert_eq!(decoded, pkt);

        let sky_secs = decoded.light.sky_sections(-4);
        assert_eq!(sky_secs.len(), 2);
        assert_eq!(sky_secs[0], (-5, None));
        assert_eq!(sky_secs[1].0, 0);
        assert_eq!(sky_secs[1].1.unwrap().get_nibble(4, 8, 12), 15);

        let blk_secs = decoded.light.block_sections(-4);
        assert_eq!(blk_secs.len(), 2);
        assert_eq!(blk_secs[0], (-4, None));
        assert_eq!(blk_secs[1].0, 1);
        assert_eq!(blk_secs[1].1.unwrap().get_nibble(7, 2, 9), 13);

        // Uniform 0x00 and 0xFF wire arrays fold directly to Uniform(0) / Uniform(15)
        assert_eq!(
            CompactNibbleArray::from_wire_slice(&[0x00u8; LIGHT_SECTION_BYTES]),
            CompactNibbleArray::Uniform(0)
        );
        assert_eq!(
            CompactNibbleArray::from_wire_slice(&[0xFFu8; LIGHT_SECTION_BYTES]),
            CompactNibbleArray::Uniform(15)
        );
    }

    #[test]
    fn rejects_invalid_nibble_length_truncated_and_oversized_counts() {
        // 1. Invalid nibble array length (1024 != 2048)
        let mut bad_len = Vec::new();
        write_varint(&mut bad_len, 0); // chunk_x
        write_varint(&mut bad_len, 0); // chunk_z
        LightBitSet::from_u64(1).encode(&mut bad_len); // sky_mask (1 bit)
        LightBitSet::default().encode(&mut bad_len); // block_mask
        LightBitSet::default().encode(&mut bad_len); // empty_sky
        LightBitSet::default().encode(&mut bad_len); // empty_block
        write_varint(&mut bad_len, 1); // 1 sky array
        write_varint(&mut bad_len, 1024); // WRONG length
        bad_len.extend_from_slice(&[0u8; 1024]);
        write_varint(&mut bad_len, 0); // 0 block arrays
        assert!(UpdateLightPacket::decode(&bad_len).is_err());

        // 2. Oversized section count (> MAX_LIGHT_SECTIONS)
        let mut huge = Vec::new();
        write_varint(&mut huge, 0);
        write_varint(&mut huge, 0);
        LightBitSet::default().encode(&mut huge);
        LightBitSet::default().encode(&mut huge);
        LightBitSet::default().encode(&mut huge);
        LightBitSet::default().encode(&mut huge);
        write_varint(&mut huge, 10_000);
        assert!(UpdateLightPacket::decode(&huge).is_err());

        // 3. Truncated nibble bytes
        let mut trunc = Vec::new();
        write_varint(&mut trunc, 0);
        write_varint(&mut trunc, 0);
        LightBitSet::from_u64(1).encode(&mut trunc);
        LightBitSet::default().encode(&mut trunc);
        LightBitSet::default().encode(&mut trunc);
        LightBitSet::default().encode(&mut trunc);
        write_varint(&mut trunc, 1);
        write_varint(&mut trunc, 2048);
        trunc.extend_from_slice(&[0u8; 500]); // EOF mid-array
        assert!(UpdateLightPacket::decode(&trunc).is_err());

        // 4. Mask count mismatch
        let mut mismatch = Vec::new();
        write_varint(&mut mismatch, 0);
        write_varint(&mut mismatch, 0);
        LightBitSet::from_u64(0b11).encode(&mut mismatch); // 2 bits set
        LightBitSet::default().encode(&mut mismatch);
        LightBitSet::default().encode(&mut mismatch);
        LightBitSet::default().encode(&mut mismatch);
        write_varint(&mut mismatch, 1); // only 1 array provided
        write_varint(&mut mismatch, 2048);
        mismatch.extend_from_slice(&[0u8; 2048]);
        write_varint(&mut mismatch, 0);
        assert!(UpdateLightPacket::decode(&mismatch).is_err());
    }
}
