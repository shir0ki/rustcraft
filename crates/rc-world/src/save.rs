//! Binary world save/load persistence (`RCW2` with backward-compatible `RCW1` loader).

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::dimension::Dimension;
use crate::{BlockStateId, SECTION_SIZE, World};

const MAGIC_V1: &[u8; 4] = b"RCW1";
const MAGIC_V2: &[u8; 4] = b"RCW2";
const META_V2_LEN: usize = 26;

/// Backward-compatible Vanilla player/world metadata stored in `RCW2` headers.
/// Legacy `RCW1` saves load cleanly with `SaveMetadata::default()`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SaveMetadata {
    pub saturation: f32,
    /// `0` = Peaceful, `1` = Easy, `2` = Normal, `3` = Hard.
    pub difficulty: u8,
    pub dimension: Dimension,
    pub xp_level: u32,
    pub xp_progress: f32,
    pub spawn_point: [i32; 3],
}

impl Default for SaveMetadata {
    fn default() -> Self {
        Self {
            saturation: 5.0,
            difficulty: 2,
            dimension: Dimension::Overworld,
            xp_level: 0,
            xp_progress: 0.0,
            spawn_point: [0, 66, 0],
        }
    }
}

impl SaveMetadata {
    fn to_le_bytes(self) -> [u8; META_V2_LEN] {
        let mut buf = [0u8; META_V2_LEN];
        let dim_id: u8 = match self.dimension {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::TheEnd => 2,
        };
        let sat = if self.saturation.is_finite() {
            self.saturation.clamp(0.0, 20.0)
        } else {
            5.0
        };
        let xp_prog = if self.xp_progress.is_finite() {
            self.xp_progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        buf[0..4].copy_from_slice(&sat.to_le_bytes());
        buf[4] = self.difficulty.min(3);
        buf[5] = dim_id;
        buf[6..10].copy_from_slice(&self.xp_level.to_le_bytes());
        buf[10..14].copy_from_slice(&xp_prog.to_le_bytes());
        buf[14..18].copy_from_slice(&self.spawn_point[0].to_le_bytes());
        buf[18..22].copy_from_slice(&self.spawn_point[1].to_le_bytes());
        buf[22..26].copy_from_slice(&self.spawn_point[2].to_le_bytes());
        buf
    }

    fn from_le_bytes(buf: [u8; META_V2_LEN]) -> Self {
        let dimension = match buf[5] {
            1 => Dimension::Nether,
            2 => Dimension::TheEnd,
            _ => Dimension::Overworld,
        };
        let raw_sat = f32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let raw_xp = f32::from_le_bytes([buf[10], buf[11], buf[12], buf[13]]);
        Self {
            saturation: if raw_sat.is_finite() {
                raw_sat.clamp(0.0, 20.0)
            } else {
                5.0
            },
            difficulty: buf[4].min(3),
            dimension,
            xp_level: u32::from_le_bytes([buf[6], buf[7], buf[8], buf[9]]),
            xp_progress: if raw_xp.is_finite() {
                raw_xp.clamp(0.0, 1.0)
            } else {
                0.0
            },
            spawn_point: [
                i32::from_le_bytes([buf[14], buf[15], buf[16], buf[17]]),
                i32::from_le_bytes([buf[18], buf[19], buf[20], buf[21]]),
                i32::from_le_bytes([buf[22], buf[23], buf[24], buf[25]]),
            ],
        }
    }
}

impl World {
    /// Save all non-air blocks within the loaded sections to `path` using default metadata (`RCW2`).
    pub fn save_to_file(&self, path: &Path) -> io::Result<usize> {
        self.save_to_file_with_metadata(path, &SaveMetadata::default())
    }

    /// Save all non-air blocks plus `SaveMetadata` to `path` (`RCW2`).
    pub fn save_to_file_with_metadata(
        &self,
        path: &Path,
        meta: &SaveMetadata,
    ) -> io::Result<usize> {
        let mut entries: Vec<(i32, i32, i32, u32)> = Vec::new();
        for (&sp, sec) in &self.sections {
            if sec.is_empty() {
                continue;
            }
            let bx = sp.x * SECTION_SIZE as i32;
            let by = sp.y * SECTION_SIZE as i32;
            let bz = sp.z * SECTION_SIZE as i32;
            for y in 0..SECTION_SIZE {
                for z in 0..SECTION_SIZE {
                    for x in 0..SECTION_SIZE {
                        let st = sec.get(x, y, z);
                        if st != BlockStateId::AIR {
                            entries.push((bx + x as i32, by + y as i32, bz + z as i32, st.0));
                        }
                    }
                }
            }
        }

        let count = u32::try_from(entries.len()).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "world entry count exceeds u32::MAX",
            )
        })?;
        static SAVE_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = SAVE_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(format!(".{}.{seq}.tmp", std::process::id()));
        let tmp_path = std::path::PathBuf::from(tmp_os);
        let write_res: io::Result<()> = (|| {
            let mut w = BufWriter::new(File::create(&tmp_path)?);
            w.write_all(MAGIC_V2)?;
            w.write_all(&count.to_le_bytes())?;
            w.write_all(&meta.to_le_bytes())?;
            for (x, y, z, id) in &entries {
                w.write_all(&x.to_le_bytes())?;
                w.write_all(&y.to_le_bytes())?;
                w.write_all(&z.to_le_bytes())?;
                w.write_all(&id.to_le_bytes())?;
            }
            w.flush()?;
            w.get_ref().sync_all()?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e);
        }
        crate::atomic_replace_file(&tmp_path, path)?;
        Ok(entries.len())
    }

    /// Load a previously saved world file (`RCW1` or `RCW2`), returning the number of blocks restored.
    pub fn load_from_file(path: &Path) -> io::Result<(Self, usize)> {
        let (world, _meta, count) = Self::load_from_file_with_metadata(path)?;
        Ok((world, count))
    }

    /// Load a previously saved world file (`RCW1` or `RCW2`) along with `SaveMetadata`.
    /// Legacy `RCW1` files deserialize cleanly using `SaveMetadata::default()`.
    pub fn load_from_file_with_metadata(path: &Path) -> io::Result<(Self, SaveMetadata, usize)> {
        let file = File::open(path)?;
        let file_len = file.metadata()?.len();
        let mut r = BufReader::new(file);
        let mut magic = [0u8; 4];
        r.read_exact(&mut magic)?;
        let header_len: u64 = match &magic {
            m if m == MAGIC_V1 => 8,
            m if m == MAGIC_V2 => 8 + META_V2_LEN as u64,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid rustcraft world magic header",
                ));
            }
        };
        let mut u32_buf = [0u8; 4];
        r.read_exact(&mut u32_buf)?;
        let count = u32::from_le_bytes(u32_buf) as usize;
        let expected_len =
            header_len.checked_add((count as u64).checked_mul(16).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "world block record length overflow",
                )
            })?);
        if expected_len != Some(file_len) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "rustcraft world file length does not match header count",
            ));
        }

        let meta = if &magic == MAGIC_V2 {
            let mut mbuf = [0u8; META_V2_LEN];
            r.read_exact(&mut mbuf)?;
            SaveMetadata::from_le_bytes(mbuf)
        } else {
            SaveMetadata::default()
        };

        let mut world = World::new();
        let mut rec = [0u8; 16];
        for _ in 0..count {
            r.read_exact(&mut rec)?;
            let x = i32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]);
            let y = i32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]);
            let z = i32::from_le_bytes([rec[8], rec[9], rec[10], rec[11]]);
            let id = u32::from_le_bytes([rec[12], rec[13], rec[14], rec[15]]);
            world.set_block(x, y, z, BlockStateId(id));
        }
        Ok((world, meta, count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_binary_save_and_load_roundtrip() {
        let mut world = World::new();
        world.set_block(0, 0, 0, BlockStateId(11));
        world.set_block(-3, 5, 12, BlockStateId(15));
        world.set_block(17, 2, -8, BlockStateId(17));

        let path = std::env::temp_dir().join("rustcraft_save_roundtrip_test.world");
        let saved = world.save_to_file(&path).unwrap();
        assert_eq!(saved, 3);

        let (loaded, count) = World::load_from_file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(count, 3);
        assert_eq!(loaded.get_block(0, 0, 0), BlockStateId(11));
        assert_eq!(loaded.get_block(-3, 5, 12), BlockStateId(15));
        assert_eq!(loaded.get_block(17, 2, -8), BlockStateId(17));
        assert_eq!(loaded.get_block(1, 1, 1), BlockStateId::AIR);
    }

    #[test]
    fn world_v2_metadata_roundtrip_and_v1_legacy_compat() {
        let mut world = World::new();
        world.set_block(2, 64, -4, BlockStateId(11));
        let meta = SaveMetadata {
            saturation: 14.5,
            difficulty: 3,
            dimension: Dimension::Nether,
            xp_level: 17,
            xp_progress: 0.625,
            spawn_point: [12, 70, -8],
        };
        let path_v2 = std::env::temp_dir().join("rustcraft_save_v2_meta_test.world");
        assert_eq!(
            world.save_to_file_with_metadata(&path_v2, &meta).unwrap(),
            1
        );
        let (loaded, loaded_meta, count) = World::load_from_file_with_metadata(&path_v2).unwrap();
        let _ = std::fs::remove_file(&path_v2);
        assert_eq!(count, 1);
        assert_eq!(loaded.get_block(2, 64, -4), BlockStateId(11));
        assert_eq!(loaded_meta, meta);

        // Construct a legacy RCW1 file and ensure it loads cleanly with default metadata.
        let path_v1 = std::env::temp_dir().join("rustcraft_save_v1_compat_test.world");
        {
            let mut f = File::create(&path_v1).unwrap();
            f.write_all(MAGIC_V1).unwrap();
            f.write_all(&1u32.to_le_bytes()).unwrap();
            f.write_all(&5i32.to_le_bytes()).unwrap();
            f.write_all(&60i32.to_le_bytes()).unwrap();
            f.write_all(&(-2i32).to_le_bytes()).unwrap();
            f.write_all(&15u32.to_le_bytes()).unwrap();
        }
        let (legacy_world, legacy_meta, legacy_count) =
            World::load_from_file_with_metadata(&path_v1).unwrap();
        let _ = std::fs::remove_file(&path_v1);
        assert_eq!(legacy_count, 1);
        assert_eq!(legacy_world.get_block(5, 60, -2), BlockStateId(15));
        assert_eq!(legacy_meta, SaveMetadata::default());
    }
}
