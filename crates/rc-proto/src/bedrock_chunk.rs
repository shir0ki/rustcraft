//! Pure-Rust Minecraft: Bedrock Edition `LevelChunk (0x3A)` SubChunk (v8 / v9)
//! paletted block-storage decoder, converting Bedrock `XZY` column-major sections
//! into RustCraft's unified `DecodedChunk` (`YZX` layout) for zero-copy rendering.

use crate::ProtoError;
use crate::bedrock::{read_uvarint, read_zigzag32};
use crate::chunk::{DecodedChunk, DecodedSection};

/// Decode a Bedrock `LevelChunk (0x3A)` packet body into a unified `DecodedChunk`.
pub fn decode_bedrock_level_chunk(body: &[u8]) -> Result<DecodedChunk, ProtoError> {
    let mut c = 0usize;
    let chunk_x = read_zigzag32(body, &mut c)?;
    let chunk_z = read_zigzag32(body, &mut c)?;
    let _dimension = read_zigzag32(body, &mut c)?;
    let sub_chunk_count = read_uvarint(body, &mut c)?;
    if sub_chunk_count == u32::MAX || sub_chunk_count == u32::MAX - 1 {
        // SubChunk request mode (v1.18+ dynamic subchunk streaming): return empty placeholder column
        return Ok(DecodedChunk {
            chunk_x,
            chunk_z,
            sections: Vec::new(),
            block_entities: Vec::new(),
            light: None,
        });
    }
    if c >= body.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let cache_enabled = body[c] != 0;
    c += 1;
    if cache_enabled {
        let blob_count = read_uvarint(body, &mut c)? as usize;
        let blob_end = blob_count
            .checked_mul(8)
            .and_then(|n| c.checked_add(n))
            .filter(|&end| end <= body.len())
            .ok_or(ProtoError::UnexpectedEof)?;
        c = blob_end;
    }

    let payload_len = read_uvarint(body, &mut c)? as usize;
    let payload_end = c
        .checked_add(payload_len)
        .filter(|&end| end <= body.len())
        .ok_or(ProtoError::UnexpectedEof)?;
    let payload = &body[c..payload_end];
    let sections = decode_bedrock_subchunks(payload, sub_chunk_count.min(24) as usize)?;
    Ok(DecodedChunk {
        chunk_x,
        chunk_z,
        sections,
        block_entities: Vec::new(),
        light: None,
    })
}

/// Decode `count` consecutive Bedrock SubChunks (v8 / v9 paletted block storage).
pub fn decode_bedrock_subchunks(
    payload: &[u8],
    count: usize,
) -> Result<Vec<DecodedSection>, ProtoError> {
    let mut c = 0usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if c >= payload.len() {
            break;
        }
        let version = payload[c];
        c += 1;
        let storage_layers = match version {
            8 => {
                if c >= payload.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let n = payload[c] as usize;
                c += 1;
                n
            }
            9 => {
                if c + 2 > payload.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let n = payload[c] as usize;
                let _sub_y = payload[c + 1] as i8;
                c += 2;
                n
            }
            _ => {
                // Unknown/legacy subchunk format: stop cleanly without panicking
                break;
            }
        };

        // Bedrock 1.26.71 minecraft:air is never 0 (FNV-1a hash = 0xDBF4_4120, sequential 2259 ID = 19888)
        const BEDROCK_AIR_HASH: u32 = 0xDBF4_4120;
        const BEDROCK_AIR_SEQ_2259: u32 = 19888;
        let mut primary_states = vec![0u32; 4096];
        let mut block_count = 0i16;
        for layer_idx in 0..storage_layers {
            let states = decode_paletted_storage(payload, &mut c)?;
            if layer_idx == 0 {
                for (i, &st) in states.iter().enumerate() {
                    let is_air = st == 0 || st == BEDROCK_AIR_HASH || st == BEDROCK_AIR_SEQ_2259;
                    let normalized = if is_air { 0 } else { st };
                    if normalized != 0 {
                        block_count = block_count.saturating_add(1);
                    }
                    // Convert Bedrock XZY (`(x << 8) | (z << 4) | y`) to RustCraft YZX (`(y << 8) | (z << 4) | x`)
                    let x = (i >> 8) & 0xF;
                    let z = (i >> 4) & 0xF;
                    let y = i & 0xF;
                    primary_states[(y << 8) | (z << 4) | x] = normalized;
                }
            }
        }
        out.push(DecodedSection {
            block_count,
            primary_biome: None,
            biomes_4x4x4: None,
            states: primary_states,
        });
    }
    Ok(out)
}

fn decode_paletted_storage(buf: &[u8], c: &mut usize) -> Result<Vec<u32>, ProtoError> {
    if *c >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let header = buf[*c];
    *c += 1;
    let bits_per_block = (header >> 1) as usize;
    if bits_per_block == 0 {
        let single_runtime_id = read_zigzag32(buf, c)? as u32;
        return Ok(vec![single_runtime_id; 4096]);
    }

    let blocks_per_word = 32 / bits_per_block;
    if blocks_per_word == 0 {
        return Err(ProtoError::Io(format!(
            "invalid Bedrock bits_per_block: {bits_per_block}"
        )));
    }
    let word_count = 4096usize.div_ceil(blocks_per_word);
    if *c + word_count * 4 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let mut words = Vec::with_capacity(word_count);
    for _ in 0..word_count {
        let w = u32::from_le_bytes([buf[*c], buf[*c + 1], buf[*c + 2], buf[*c + 3]]);
        *c += 4;
        words.push(w);
    }

    let raw_palette_len = read_zigzag32(buf, c)?;
    if !(0..=4096).contains(&raw_palette_len) {
        return Err(ProtoError::Io("bedrock palette_len exceeds 4096".into()));
    }
    let palette_len = raw_palette_len as usize;
    let mut palette = Vec::with_capacity(palette_len);
    for _ in 0..palette_len {
        palette.push(read_zigzag32(buf, c)? as u32);
    }

    let mask = if bits_per_block >= 32 {
        u32::MAX
    } else {
        (1u32 << bits_per_block) - 1
    };
    let mut out = vec![0u32; 4096];
    for i in 0..4096 {
        let w = words[i / blocks_per_word];
        let shift = (i % blocks_per_word) * bits_per_block;
        let idx = ((w >> shift) & mask) as usize;
        out[i] = palette.get(idx).copied().unwrap_or(0);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bedrock::write_zigzag32;

    #[test]
    fn decodes_bedrock_v9_single_value_subchunk() {
        let mut sub = vec![
            9,    // SubChunk v9
            1,    // 1 storage layer
            0,    // sub_y = 0
            0x01, // bits_per_block = 0 (network runtime single-value)
        ];
        write_zigzag32(&mut sub, 42);

        let secs = decode_bedrock_subchunks(&sub, 1).unwrap();
        assert_eq!(secs.len(), 1);
        assert_eq!(secs[0].block_count, 4096);
        assert_eq!(secs[0].states[0], 42);
        assert_eq!(secs[0].states[4095], 42);
    }
}

#[cfg(test)]
mod bedrock_chunk_overflow_tests {
    use super::*;
    use crate::bedrock::write_uvarint;

    #[test]
    fn rejects_overflowing_blob_count_and_payload_len() {
        let mut body = Vec::new();
        write_uvarint(&mut body, 0); // chunk_x
        write_uvarint(&mut body, 0); // chunk_z
        write_uvarint(&mut body, 0); // dimension
        write_uvarint(&mut body, 1); // sub_chunk_count
        body.push(1); // cache_enabled = true
        write_uvarint(&mut body, u32::MAX); // malicious huge blob_count
        assert!(decode_bedrock_level_chunk(&body).is_err());

        let mut body2 = Vec::new();
        write_uvarint(&mut body2, 0);
        write_uvarint(&mut body2, 0);
        write_uvarint(&mut body2, 0);
        write_uvarint(&mut body2, 1);
        body2.push(0); // cache_enabled = false
        write_uvarint(&mut body2, u32::MAX); // malicious huge payload_len
        assert!(decode_bedrock_level_chunk(&body2).is_err());
    }
}
