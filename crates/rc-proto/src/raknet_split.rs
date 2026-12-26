//! RakNet Split-Packet Reassembler, NACK Builder & Bedrock FNV-1a Block Runtime Palette.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Reassembles fragmented RakNet encapsulated payloads (`split_count > 1`).
#[derive(Default)]
pub struct RakNetSplitAssembler {
    buckets: HashMap<u16, SplitBucket>,
}

const MAX_SPLIT_REASSEMBLED_BYTES: usize = 8 * 1024 * 1024;

struct SplitBucket {
    total: u32,
    received: u32,
    total_bytes: usize,
    parts: Vec<Option<Vec<u8>>>,
    created: Instant,
}

impl RakNetSplitAssembler {
    /// Insert one split fragment. Returns the complete reassembled payload once all parts arrive.
    pub fn insert(
        &mut self,
        split_id: u16,
        split_count: u32,
        split_index: u32,
        data: Vec<u8>,
    ) -> Option<Vec<u8>> {
        if split_count == 0 || split_count > 512 || split_index >= split_count {
            return None;
        }
        if !self.buckets.contains_key(&split_id) && self.buckets.len() >= 64 {
            if let Some(&oldest_id) = self
                .buckets
                .iter()
                .min_by_key(|(_, b)| b.created)
                .map(|(k, _)| k)
            {
                self.buckets.remove(&oldest_id);
            }
        }
        if data.len() > MAX_SPLIT_REASSEMBLED_BYTES {
            return None;
        }
        let bucket = self.buckets.entry(split_id).or_insert_with(|| SplitBucket {
            total: split_count,
            received: 0,
            total_bytes: 0,
            parts: vec![None; split_count as usize],
            created: Instant::now(),
        });
        if bucket.total != split_count {
            return None;
        }
        let idx = split_index as usize;
        if bucket.parts[idx].is_none() {
            let Some(new_total) = bucket.total_bytes.checked_add(data.len()) else {
                self.buckets.remove(&split_id);
                return None;
            };
            if new_total > MAX_SPLIT_REASSEMBLED_BYTES {
                self.buckets.remove(&split_id);
                return None;
            }
            bucket.total_bytes = new_total;
            bucket.parts[idx] = Some(data);
            bucket.received += 1;
        }
        if bucket.received == bucket.total {
            let done = self.buckets.remove(&split_id)?;
            let total_len: usize = done
                .parts
                .iter()
                .flatten()
                .try_fold(0usize, |acc, v| acc.checked_add(v.len()))?;
            let mut out = Vec::with_capacity(total_len);
            for part in done.parts.into_iter().flatten() {
                out.extend_from_slice(&part);
            }
            Some(out)
        } else {
            None
        }
    }

    pub fn prune_stale(&mut self, max_age: Duration) {
        let now = Instant::now();
        self.buckets
            .retain(|_, b| now.duration_since(b.created) < max_age);
    }

    pub fn pending_count(&self) -> usize {
        self.buckets.len()
    }
}

/// Build a RakNet `NACK (0xA0)` frame requesting retransmission of missing sequence range `[start..=end]`.
pub fn build_raknet_nack(start_seq: u32, end_seq: u32) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(12);
    pkt.push(0xA0);
    pkt.extend_from_slice(&1u16.to_be_bytes());
    if start_seq == end_seq {
        pkt.push(1);
        write_u24_le(&mut pkt, start_seq);
    } else {
        pkt.push(0);
        write_u24_le(&mut pkt, start_seq);
        write_u24_le(&mut pkt, end_seq);
    }
    pkt
}

#[inline]
fn write_u24_le(out: &mut Vec<u8>, v: u32) {
    out.push((v & 0xFF) as u8);
    out.push(((v >> 8) & 0xFF) as u8);
    out.push(((v >> 16) & 0xFF) as u8);
}

/// Official Bedrock FNV-1a 32-bit hash used when `block_network_ids_are_hashed = true`.
#[inline]
pub fn bedrock_fnv1a_32(bytes: &[u8]) -> u32 {
    const OFFSET_BASIS: u32 = 0x811C_9DC5;
    const PRIME: u32 = 0x0100_0193;
    let mut hash = OFFSET_BASIS;
    for &b in bytes {
        hash ^= b as u32;
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Runtime Bedrock block hash/ID -> local engine `BlockStateId` (u32) palette.
#[derive(Clone, Debug)]
pub struct BedrockBlockPalette {
    by_runtime_id: HashMap<u32, u32>,
}

impl Default for BedrockBlockPalette {
    fn default() -> Self {
        let mut p = Self {
            by_runtime_id: HashMap::new(),
        };
        p.seed_vanilla_hashes();
        p
    }
}

impl BedrockBlockPalette {
    pub fn seed_vanilla_hashes(&mut self) {
        let core = [
            ("minecraft:air", 0u32),
            ("minecraft:grass_block", 1),
            ("minecraft:dirt", 2),
            ("minecraft:stone", 3),
            ("minecraft:oak_planks", 4),
            ("minecraft:oak_log", 5),
            ("minecraft:cobblestone", 12),
            ("minecraft:water", 7),
            ("minecraft:glass", 8),
            ("minecraft:oak_leaves", 9),
            ("minecraft:sand", 10),
            ("minecraft:snow_block", 11),
            ("minecraft:torch", 17),
            ("minecraft:obsidian", 34),
            ("minecraft:netherrack", 36),
            ("minecraft:soul_sand", 37),
        ];
        for (name, local_id) in core {
            self.by_runtime_id
                .insert(bedrock_fnv1a_32(name.as_bytes()), local_id);
        }
        // Verified Bedrock 1.26.70/71 (protocol 2259) NBT FNV-1a 32-bit hashes & sequential runtime IDs
        let v2259: &[(u32, u32, u32)] = &[
            (0xdbf44120, 19888, 0),  // minecraft:air
            (0xde3128b4, 17307, 1),  // minecraft:grass_block
            (0x824eef86, 15657, 2),  // minecraft:dirt
            (0x80310e21, 3524, 3),   // minecraft:stone
            (0x3b4268e2, 1836, 3),   // minecraft:deepslate
            (0x728b1ab6, 22976, 4),  // minecraft:oak_planks
            (0x313a7e23, 2102, 5),   // minecraft:oak_log
            (0x1e3f1465, 10598, 5),  // minecraft:spruce_log
            (0x54dd8d12, 3527, 5),   // minecraft:birch_log
            (0x483b8b2a, 14898, 7),  // minecraft:water
            (0x7dcef1fd, 3803, 9),   // minecraft:oak_leaves
            (0x53ba17b3, 11326, 9),  // minecraft:spruce_leaves
            (0x67bdede8, 10368, 9),  // minecraft:birch_leaves
            (0x08437963, 10518, 10), // minecraft:sand
            (0x5b235f1a, 25006, 10), // minecraft:gravel
            (0x8727cc34, 10517, 11), // minecraft:snow
            (0xdc83ac42, 1219, 11),  // minecraft:snow_layer
            (0x67d16e2e, 7506, 12),  // minecraft:cobblestone
            (0xf5ac7cfb, 20764, 3),  // minecraft:bedrock
            (0x28da1ff9, 10602, 3),  // minecraft:coal_ore
            (0x79275ade, 12529, 3),  // minecraft:iron_ore
            (0xa7e0222d, 7088, 3),   // minecraft:copper_ore
            (0x7fcc1b36, 4291, 3),   // minecraft:gold_ore
            (0x54a1d0fd, 11202, 3),  // minecraft:diamond_ore
            (0x68702cc0, 16552, 4),  // minecraft:crafting_table
            (0xce70c659, 23692, 12), // minecraft:furnace
            (0x2c383c60, 21177, 4),  // minecraft:chest
        ];
        for &(fnv_hash, seq_id, local_id) in v2259 {
            self.by_runtime_id.insert(fnv_hash, local_id);
            self.by_runtime_id.insert(seq_id, local_id);
        }
    }

    pub fn register_runtime(&mut self, runtime_id: u32, local_block_id: u32) {
        self.by_runtime_id.insert(runtime_id, local_block_id);
    }

    pub fn map(&self, runtime_id: u32) -> u32 {
        self.by_runtime_id.get(&runtime_id).copied().unwrap_or(3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raknet_split_reassembles_out_of_order_fragments() {
        let mut asm = RakNetSplitAssembler::default();
        assert!(asm.insert(7, 3, 2, b"WORLD".to_vec()).is_none());
        assert!(asm.insert(7, 3, 0, b"HELLO".to_vec()).is_none());
        let done = asm.insert(7, 3, 1, b"_".to_vec()).unwrap();
        assert_eq!(done, b"HELLO_WORLD");
        assert_eq!(asm.pending_count(), 0);
    }

    #[test]
    fn bedrock_fnv1a_palette_maps_core_blocks() {
        let pal = BedrockBlockPalette::default();
        let h_stone = bedrock_fnv1a_32(b"minecraft:stone");
        assert_eq!(pal.map(h_stone), 3);
    }
}
