//! 16-level Vanilla Sky + Block Light BFS propagation engine.
//!
//! Each 16x16x16 section stores a flat `Box<[u8; 4096]>` where:
//! - high nibble (`byte >> 4`) = sky light (`0..=15`)
//! - low  nibble (`byte & 0xF`) = block light (`0..=15`)

use std::collections::{HashMap, VecDeque};

use crate::{BlockRegistry, SECTION_SIZE, SECTION_VOLUME, SectionPos, World};

#[derive(Clone, Default, Debug)]
pub struct LightMap {
    sections: HashMap<SectionPos, Box<[u8; SECTION_VOLUME]>>,
    computed: bool,
}

impl LightMap {
    #[inline]
    fn idx(lx: usize, ly: usize, lz: usize) -> usize {
        (ly << 8) | (lz << 4) | lx
    }

    /// Returns `(sky_light, block_light)` in `0..=15`.
    /// Before light is computed, defaults to full sky light `(15, 0)`.
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        if !self.computed {
            return (15, 0);
        }
        let sp = SectionPos::new(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        let Some(arr) = self.sections.get(&sp) else {
            return (15, 0);
        };
        let v = arr[Self::idx(
            x.rem_euclid(16) as usize,
            y.rem_euclid(16) as usize,
            z.rem_euclid(16) as usize,
        )];
        (v >> 4, v & 0x0F)
    }

    #[inline]
    fn set_sky(&mut self, x: i32, y: i32, z: i32, sky: u8) {
        let sp = SectionPos::new(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        if let Some(arr) = self.sections.get_mut(&sp) {
            let i = Self::idx(
                x.rem_euclid(16) as usize,
                y.rem_euclid(16) as usize,
                z.rem_euclid(16) as usize,
            );
            arr[i] = (arr[i] & 0x0F) | ((sky & 0x0F) << 4);
        }
    }

    #[inline]
    fn set_block(&mut self, x: i32, y: i32, z: i32, blk: u8) {
        let sp = SectionPos::new(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        if let Some(arr) = self.sections.get_mut(&sp) {
            let i = Self::idx(
                x.rem_euclid(16) as usize,
                y.rem_euclid(16) as usize,
                z.rem_euclid(16) as usize,
            );
            arr[i] = (arr[i] & 0xF0) | (blk & 0x0F);
        }
    }

    /// Recompute 16-level sky sunlight & block point-light across all loaded sections.
    pub fn recompute(&mut self, world: &World, registry: &BlockRegistry) {
        self.sections.clear();
        if world.section_count() == 0 {
            self.computed = false;
            return;
        }

        let mut min_cx = i32::MAX;
        let mut max_cx = i32::MIN;
        let mut min_cy = i32::MAX;
        let mut max_cy = i32::MIN;
        let mut min_cz = i32::MAX;
        let mut max_cz = i32::MIN;

        for pos in world.section_positions() {
            min_cx = min_cx.min(pos.x);
            max_cx = max_cx.max(pos.x);
            min_cy = min_cy.min(pos.y);
            max_cy = max_cy.max(pos.y);
            min_cz = min_cz.min(pos.z);
            max_cz = max_cz.max(pos.z);
            self.sections.insert(pos, Box::new([0u8; SECTION_VOLUME]));
        }
        self.computed = true;

        let min_x = min_cx * 16;
        let max_x = (max_cx + 1) * 16 - 1;
        let min_y = min_cy * 16;
        let max_y = (max_cy + 1) * 16 - 1;
        let min_z = min_cz * 16;
        let max_z = (max_cz + 1) * 16 - 1;

        let mut sky_queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::with_capacity(8192);
        let mut blk_queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::with_capacity(2048);

        // 1. Direct top-down sky light columns + seed emissive blocks (Torches, Glowstone, Furnaces)
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let mut sky: u8 = 15;
                for y in (min_y..=max_y).rev() {
                    let state = world.get_block(x, y, z);
                    let props = registry.get(state);
                    if props.light_emission > 0 {
                        self.set_block(x, y, z, props.light_emission);
                        blk_queue.push_back((x, y, z, props.light_emission));
                    }
                    if props.opaque {
                        sky = 0;
                    } else if props.is_water {
                        sky = sky.saturating_sub(2);
                    }
                    if sky > 0 {
                        self.set_sky(x, y, z, sky);
                        if sky == 15 {
                            // Only enqueue boundary cells next to lower light to keep BFS ultra fast
                            if y == min_y || registry.is_opaque(world.get_block(x, y - 1, z)) {
                                sky_queue.push_back((x, y, z, sky));
                            }
                        } else {
                            sky_queue.push_back((x, y, z, sky));
                        }
                    }
                }
            }
        }

        // Also seed sky light laterally from open-sky cells adjacent to shaded overhangs/caves
        for pos in world.section_positions() {
            let bx0 = pos.x * 16;
            let by0 = pos.y * 16;
            let bz0 = pos.z * 16;
            for ly in 0..SECTION_SIZE {
                for lz in 0..SECTION_SIZE {
                    for lx in 0..SECTION_SIZE {
                        let wx = bx0 + lx as i32;
                        let wy = by0 + ly as i32;
                        let wz = bz0 + lz as i32;
                        let (s, _) = self.get(wx, wy, wz);
                        if s == 15 {
                            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                                let nx = wx + dx;
                                let nz = wz + dz;
                                if nx >= min_x && nx <= max_x && nz >= min_z && nz <= max_z {
                                    if !registry.is_opaque(world.get_block(nx, wy, nz)) && self.get(nx, wy, nz).0 < 14 {
                                        sky_queue.push_back((wx, wy, wz, 15));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        const DIRS: [(i32, i32, i32); 6] = [
            (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1),
        ];

        // 2. Sky light BFS
        while let Some((x, y, z, level)) = sky_queue.pop_front() {
            if level <= 1 {
                continue;
            }
            for (dx, dy, dz) in DIRS {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                if nx < min_x || nx > max_x || ny < min_y || ny > max_y || nz < min_z || nz > max_z {
                    continue;
                }
                let props = registry.get(world.get_block(nx, ny, nz));
                if props.opaque {
                    continue;
                }
                let next_lvl = level.saturating_sub(if props.is_water { 2 } else { 1 });
                if next_lvl > self.get(nx, ny, nz).0 {
                    self.set_sky(nx, ny, nz, next_lvl);
                    sky_queue.push_back((nx, ny, nz, next_lvl));
                }
            }
        }

        // 3. Block point-light BFS (Torches, Glowstone, Furnaces)
        while let Some((x, y, z, level)) = blk_queue.pop_front() {
            if level <= 1 {
                continue;
            }
            for (dx, dy, dz) in DIRS {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                if nx < min_x || nx > max_x || ny < min_y || ny > max_y || nz < min_z || nz > max_z {
                    continue;
                }
                let props = registry.get(world.get_block(nx, ny, nz));
                if props.opaque {
                    continue;
                }
                let next_lvl = level - 1;
                if next_lvl > self.get(nx, ny, nz).1 {
                    self.set_block(nx, ny, nz, next_lvl);
                    blk_queue.push_back((nx, ny, nz, next_lvl));
                }
            }
        }
    }

    /// Fast local 16-level light update restricted to the 3x3 chunk column neighborhood
    /// around `(wx, wy, wz)`. Ideal for interactive block breaking/placing & live multiplayer.
    pub fn update_around(&mut self, world: &World, registry: &BlockRegistry, wx: i32, _wy: i32, wz: i32) {
        if !self.computed {
            self.recompute(world, registry);
            return;
        }
        let cx0 = wx.div_euclid(16) - 1;
        let cx1 = wx.div_euclid(16) + 1;
        let cz0 = wz.div_euclid(16) - 1;
        let cz1 = wz.div_euclid(16) + 1;

        let mut min_cy = i32::MAX;
        let mut max_cy = i32::MIN;
        let mut local_secs = Vec::new();
        for pos in world.section_positions() {
            if pos.x >= cx0 && pos.x <= cx1 && pos.z >= cz0 && pos.z <= cz1 {
                min_cy = min_cy.min(pos.y);
                max_cy = max_cy.max(pos.y);
                local_secs.push(pos);
                self.sections.insert(pos, Box::new([0u8; SECTION_VOLUME]));
            }
        }
        if local_secs.is_empty() {
            return;
        }

        let min_x = cx0 * 16;
        let max_x = (cx1 + 1) * 16 - 1;
        let min_y = min_cy * 16;
        let max_y = (max_cy + 1) * 16 - 1;
        let min_z = cz0 * 16;
        let max_z = (cz1 + 1) * 16 - 1;

        let mut sky_queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::with_capacity(2048);
        let mut blk_queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::with_capacity(512);

        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let mut sky: u8 = 15;
                for y in (min_y..=max_y).rev() {
                    let state = world.get_block(x, y, z);
                    let props = registry.get(state);
                    if props.light_emission > 0 {
                        self.set_block(x, y, z, props.light_emission);
                        blk_queue.push_back((x, y, z, props.light_emission));
                    }
                    if props.opaque {
                        sky = 0;
                    } else if props.is_water {
                        sky = sky.saturating_sub(2);
                    }
                    if sky > 0 {
                        self.set_sky(x, y, z, sky);
                        if sky < 15 || y == min_y || registry.is_opaque(world.get_block(x, y - 1, z)) {
                            sky_queue.push_back((x, y, z, sky));
                        }
                    }
                }
            }
        }

        const DIRS: [(i32, i32, i32); 6] = [
            (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1),
        ];

        while let Some((x, y, z, level)) = sky_queue.pop_front() {
            if level <= 1 { continue; }
            for (dx, dy, dz) in DIRS {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if nx < min_x || nx > max_x || ny < min_y || ny > max_y || nz < min_z || nz > max_z {
                    continue;
                }
                let props = registry.get(world.get_block(nx, ny, nz));
                if props.opaque { continue; }
                let atten = if props.is_water { 2 } else { 1 };
                let next_lvl = level.saturating_sub(atten);
                if next_lvl > self.get(nx, ny, nz).0 {
                    self.set_sky(nx, ny, nz, next_lvl);
                    sky_queue.push_back((nx, ny, nz, next_lvl));
                }
            }
        }

        while let Some((x, y, z, level)) = blk_queue.pop_front() {
            if level <= 1 { continue; }
            for (dx, dy, dz) in DIRS {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if nx < min_x || nx > max_x || ny < min_y || ny > max_y || nz < min_z || nz > max_z {
                    continue;
                }
                if registry.is_opaque(world.get_block(nx, ny, nz)) { continue; }
                let next_lvl = level - 1;
                if next_lvl > self.get(nx, ny, nz).1 {
                    self.set_block(nx, ny, nz, next_lvl);
                    blk_queue.push_back((nx, ny, nz, next_lvl));
                }
            }
        }
    }
}
