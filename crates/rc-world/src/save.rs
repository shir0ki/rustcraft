//! Compact binary world persistence (`rustcraft.world`).
//!
//! Stores only non-air blocks in a tiny little-endian format with magic header
//! so builds survive restarts with zero external serialization bloat.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::{BlockStateId, SECTION_SIZE, World};

const MAGIC: &[u8; 4] = b"RCW1";

impl World {
    /// Save all non-air blocks within the loaded sections to `path`.
    pub fn save_to_file(&self, path: &Path) -> io::Result<usize> {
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
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        let tmp_path = std::path::PathBuf::from(tmp_os);
        {
            let mut w = BufWriter::new(File::create(&tmp_path)?);
            w.write_all(MAGIC)?;
            w.write_all(&count.to_le_bytes())?;
            for (x, y, z, id) in &entries {
                w.write_all(&x.to_le_bytes())?;
                w.write_all(&y.to_le_bytes())?;
                w.write_all(&z.to_le_bytes())?;
                w.write_all(&id.to_le_bytes())?;
            }
            w.flush()?;
            w.get_ref().sync_all()?;
        }
        std::fs::rename(&tmp_path, path)?;
        Ok(entries.len())
    }

    /// Load a previously saved world file, returning the number of blocks restored.
    pub fn load_from_file(path: &Path) -> io::Result<(Self, usize)> {
        let file = File::open(path)?;
        let file_len = file.metadata()?.len();
        let mut r = BufReader::new(file);
        let mut magic = [0u8; 4];
        r.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid rustcraft world magic header",
            ));
        }
        let mut u32_buf = [0u8; 4];
        r.read_exact(&mut u32_buf)?;
        let count = u32::from_le_bytes(u32_buf) as usize;
        let expected_len = 8u64.checked_add((count as u64).saturating_mul(16));
        if expected_len != Some(file_len) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "rustcraft world file length does not match header count",
            ));
        }

        let mut world = World::new();
        let mut rec = [0u8; 16];
        for _ in 0..count {
            r.read_exact(&mut rec)?;
            let x = i32::from_le_bytes(rec[0..4].try_into().unwrap());
            let y = i32::from_le_bytes(rec[4..8].try_into().unwrap());
            let z = i32::from_le_bytes(rec[8..12].try_into().unwrap());
            let id = u32::from_le_bytes(rec[12..16].try_into().unwrap());
            world.set_block(x, y, z, BlockStateId(id));
        }
        Ok((world, count))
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

        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target_save_roundtrip_test.world");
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
}
