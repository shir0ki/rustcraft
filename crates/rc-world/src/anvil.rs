//! Standard Minecraft Java Edition Anvil `.mca` Region File & `level.dat` reader/writer.
//!
//! Pure Rust implementation of the official Anvil 8 KiB header format:
//! - Bytes `0..4096`: 1024 big-endian 4-byte chunk location entries (`3B sector_offset | 1B sector_count`)
//! - Bytes `4096..8192`: 1024 big-endian 4-byte UNIX timestamps
//! - Bytes `8192..`: 4096-byte aligned chunk payloads (`4B length | 1B compression_type | payload`)
//!   - Compression `1` = GZip, `2` = Zlib (standard), `3` = Uncompressed.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};

pub const SECTOR_BYTES: usize = 4096;
pub const HEADER_BYTES: usize = SECTOR_BYTES * 2;

/// Region coordinates (`r.<rx>.<rz>.mca`, 32x32 chunks per region).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct RegionCoord {
    pub rx: i32,
    pub rz: i32,
}

impl RegionCoord {
    #[inline]
    pub fn from_chunk(cx: i32, cz: i32) -> Self {
        Self {
            rx: cx.div_euclid(32),
            rz: cz.div_euclid(32),
        }
    }

    pub fn filename(self) -> String {
        format!("r.{}.{}.mca", self.rx, self.rz)
    }

    pub fn path_in(self, region_dir: &Path) -> PathBuf {
        region_dir.join(self.filename())
    }
}

#[inline]
fn chunk_slot(cx: i32, cz: i32) -> usize {
    let lx = cx.rem_euclid(32) as usize;
    let lz = cz.rem_euclid(32) as usize;
    (lz << 5) | lx
}

/// In-memory Anvil `.mca` region buffer for reading and writing standard Minecraft chunks.
#[derive(Clone, Debug)]
pub struct AnvilRegion {
    pub coord: RegionCoord,
    chunks: Vec<Option<(u32, Vec<u8>)>>, // (timestamp, uncompressed NBT bytes)
}

impl AnvilRegion {
    pub fn new(coord: RegionCoord) -> Self {
        Self {
            coord,
            chunks: vec![None; 1024],
        }
    }

    /// Parse an existing `.mca` file buffer into memory.
    pub fn from_bytes(coord: RegionCoord, data: &[u8]) -> io::Result<Self> {
        let mut region = Self::new(coord);
        if data.len() < HEADER_BYTES {
            return Ok(region);
        }
        for slot in 0..1024 {
            let loc = u32::from_be_bytes([
                data[slot * 4],
                data[slot * 4 + 1],
                data[slot * 4 + 2],
                data[slot * 4 + 3],
            ]);
            let sector_offset = (loc >> 8) as usize;
            let sector_count = (loc & 0xFF) as usize;
            if sector_offset < 2 || sector_count == 0 {
                continue;
            }
            let ts_off = SECTOR_BYTES + slot * 4;
            let timestamp = u32::from_be_bytes([
                data[ts_off],
                data[ts_off + 1],
                data[ts_off + 2],
                data[ts_off + 3],
            ]);
            let Some(byte_off) = sector_offset.checked_mul(SECTOR_BYTES) else {
                continue;
            };
            if byte_off.checked_add(5).is_none_or(|end| end > data.len()) {
                continue;
            }
            let payload_len = u32::from_be_bytes([
                data[byte_off],
                data[byte_off + 1],
                data[byte_off + 2],
                data[byte_off + 3],
            ]) as usize;
            let Some(payload_end) = byte_off.checked_add(4).and_then(|o| o.checked_add(payload_len))
            else {
                continue;
            };
            if payload_len == 0 || payload_end > data.len() {
                continue;
            }
            let comp_type = data[byte_off + 4];
            let compressed = &data[byte_off + 5..payload_end];
            const MAX_CHUNK_NBT_BYTES: usize = 16 * 1024 * 1024;
            let mut raw = Vec::new();
            match comp_type {
                1 => {
                    GzDecoder::new(compressed)
                        .take((MAX_CHUNK_NBT_BYTES + 1) as u64)
                        .read_to_end(&mut raw)?;
                    if raw.len() > MAX_CHUNK_NBT_BYTES {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "chunk NBT exceeds 16 MiB limit",
                        ));
                    }
                }
                2 => {
                    ZlibDecoder::new(compressed)
                        .take((MAX_CHUNK_NBT_BYTES + 1) as u64)
                        .read_to_end(&mut raw)?;
                    if raw.len() > MAX_CHUNK_NBT_BYTES {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "chunk NBT exceeds 16 MiB limit",
                        ));
                    }
                }
                3 => {
                    if compressed.len() > MAX_CHUNK_NBT_BYTES {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "chunk NBT exceeds 16 MiB limit",
                        ));
                    }
                    raw.extend_from_slice(compressed);
                }
                _ => continue,
            }
            region.chunks[slot] = Some((timestamp, raw));
        }
        Ok(region)
    }

    /// Serialize this region back into a standard 4096-byte-aligned `.mca` binary file.
    pub fn to_bytes(&self) -> io::Result<Vec<u8>> {
        let mut header = vec![0u8; HEADER_BYTES];
        let mut body = Vec::new();
        let mut next_sector = 2usize;

        for (slot, entry) in self.chunks.iter().enumerate() {
            let Some((ts, raw_nbt)) = entry else {
                continue;
            };
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
            enc.write_all(raw_nbt)?;
            let compressed = enc.finish()?;

            let total_chunk_bytes = 5 + compressed.len();
            let sectors = total_chunk_bytes.div_ceil(SECTOR_BYTES).max(1);
            if sectors > 255 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("chunk slot {slot} exceeds 255 Anvil sectors ({sectors})"),
                ));
            }
            if next_sector >= (1 << 24) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Anvil region sector offset overflow at slot {slot} ({next_sector})"),
                ));
            }

            let loc = ((next_sector as u32) << 8) | (sectors as u32);
            header[slot * 4..slot * 4 + 4].copy_from_slice(&loc.to_be_bytes());
            header[SECTOR_BYTES + slot * 4..SECTOR_BYTES + slot * 4 + 4]
                .copy_from_slice(&ts.to_be_bytes());

            let length_field = (compressed.len() + 1) as u32;
            body.extend_from_slice(&length_field.to_be_bytes());
            body.push(2); // Zlib compression
            body.extend_from_slice(&compressed);

            let pad = sectors * SECTOR_BYTES - total_chunk_bytes;
            if pad > 0 {
                body.resize(body.len() + pad, 0);
            }
            next_sector += sectors;
        }

        header.extend_from_slice(&body);
        Ok(header)
    }

    pub fn set_chunk_nbt(&mut self, cx: i32, cz: i32, timestamp: u32, raw_nbt: Vec<u8>) {
        self.chunks[chunk_slot(cx, cz)] = Some((timestamp, raw_nbt));
    }

    pub fn get_chunk_nbt(&self, cx: i32, cz: i32) -> Option<&[u8]> {
        self.chunks[chunk_slot(cx, cz)]
            .as_ref()
            .map(|(_, bytes)| bytes.as_slice())
    }

    pub fn load_file(coord: RegionCoord, region_dir: &Path) -> io::Result<Self> {
        let path = coord.path_in(region_dir);
        if !path.exists() {
            return Ok(Self::new(coord));
        }
        let bytes = std::fs::read(path)?;
        Self::from_bytes(coord, &bytes)
    }

    pub fn save_file(&self, region_dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(region_dir)?;
        let bytes = self.to_bytes()?;
        let path = self.coord.path_in(region_dir);
        static ANVIL_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = ANVIL_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_extension(format!("mca.{}.{seq}.tmp", std::process::id()));
        let write_res: std::io::Result<()> = (|| {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        let res = crate::atomic_replace_file(&tmp, &path);
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        res
    }
}

/// Minimal Vanilla `level.dat` metadata persisted as GZip-compressed NBT.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VanillaLevelDat {
    pub level_name: String,
    pub seed: i64,
    pub spawn: [i32; 3],
    pub game_type: i32,
    pub day_time: i64,
}

impl VanillaLevelDat {
    /// Encode as standard GZip-compressed Java `level.dat` NBT (`"" -> "Data" -> fields`).
    pub fn to_gzip_nbt(&self) -> io::Result<Vec<u8>> {
        let mut nbt = Vec::with_capacity(256);
        // Root TAG_Compound ""
        nbt.push(10);
        nbt.extend_from_slice(&0u16.to_be_bytes());
        // Nested TAG_Compound "Data"
        write_nbt_header(&mut nbt, 10, "Data");
        write_nbt_string(&mut nbt, "LevelName", &self.level_name);
        write_nbt_i64(&mut nbt, "RandomSeed", self.seed);
        write_nbt_i32(&mut nbt, "SpawnX", self.spawn[0]);
        write_nbt_i32(&mut nbt, "SpawnY", self.spawn[1]);
        write_nbt_i32(&mut nbt, "SpawnZ", self.spawn[2]);
        write_nbt_i32(&mut nbt, "GameType", self.game_type);
        write_nbt_i64(&mut nbt, "DayTime", self.day_time);
        nbt.push(0); // End "Data"
        nbt.push(0); // End root

        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(&nbt)?;
        gz.finish()
    }
}

fn clamp_nbt_str(s: &str) -> &str {
    let max = u16::MAX as usize;
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn write_nbt_header(out: &mut Vec<u8>, tag: u8, name: &str) {
    let name = clamp_nbt_str(name);
    out.push(tag);
    out.extend_from_slice(&(name.len() as u16).to_be_bytes());
    out.extend_from_slice(name.as_bytes());
}

fn write_nbt_string(out: &mut Vec<u8>, name: &str, val: &str) {
    let val = clamp_nbt_str(val);
    write_nbt_header(out, 8, name);
    out.extend_from_slice(&(val.len() as u16).to_be_bytes());
    out.extend_from_slice(val.as_bytes());
}

fn write_nbt_i32(out: &mut Vec<u8>, name: &str, val: i32) {
    write_nbt_header(out, 3, name);
    out.extend_from_slice(&val.to_be_bytes());
}

fn write_nbt_i64(out: &mut Vec<u8>, name: &str, val: i64) {
    write_nbt_header(out, 4, name);
    out.extend_from_slice(&val.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anvil_region_roundtrip_preserves_chunk_nbt() {
        let mut r = AnvilRegion::new(RegionCoord { rx: 0, rz: 0 });
        let sample = b"VANILLA_CHUNK_NBT_PAYLOAD_V26".to_vec();
        r.set_chunk_nbt(3, 5, 1_766_000_000, sample.clone());
        let encoded = r.to_bytes().unwrap();
        assert_eq!(encoded.len() % SECTOR_BYTES, 0);
        let decoded = AnvilRegion::from_bytes(RegionCoord { rx: 0, rz: 0 }, &encoded).unwrap();
        assert_eq!(decoded.get_chunk_nbt(3, 5), Some(sample.as_slice()));
    }
}
