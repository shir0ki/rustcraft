//! 16-level Vanilla Sky + Block Light BFS propagation engine.
//!
//! Each 16x16x16 section stores a flat `Box<[u8; 4096]>` where:
//! - high nibble (`byte >> 4`) = sky light (`0..=15`)
//! - low  nibble (`byte & 0xF`) = block light (`0..=15`)

use std::collections::{HashMap, VecDeque};

use crate::{BlockRegistry, SECTION_SIZE, SECTION_VOLUME, SectionPos, World};

#[derive(Clone, Debug)]
pub struct LightMap {
    sections: HashMap<SectionPos, Box<[u8; SECTION_VOLUME]>>,
    computed: bool,
    has_sky_light: bool,
}

impl Default for LightMap {
    fn default() -> Self {
        Self {
            sections: HashMap::new(),
            computed: false,
            has_sky_light: true,
        }
    }
}

impl LightMap {
    #[inline]
    fn idx(lx: usize, ly: usize, lz: usize) -> usize {
        (ly << 8) | (lz << 4) | lx
    }

    #[inline]
    fn column_sky_attenuation(props: &crate::BlockProps) -> u8 {
        if props.opaque {
            return 15;
        }
        if props.is_water {
            return 2;
        }
        let name = props.name.as_ref();
        if name.contains("tinted_glass") {
            15
        } else if name.contains("leaves")
            || name.contains("ice")
            || name.contains("cobweb")
            || name.contains("honey_block")
            || name.contains("slime_block")
            || (props.is_translucent && !props.is_portal)
        {
            1
        } else {
            0
        }
    }

    #[inline]
    fn bfs_attenuation(props: &crate::BlockProps) -> u8 {
        if props.opaque || props.name.as_ref().contains("tinted_glass") {
            15
        } else if props.is_water {
            2
        } else {
            1
        }
    }

    /// Clone only the light sections for `center` and its 26 neighbors (max 27 × 4 KiB).
    pub fn snapshot_around(&self, center: SectionPos) -> Self {
        if !self.computed {
            return Self {
                sections: HashMap::new(),
                computed: false,
                has_sky_light: self.has_sky_light,
            };
        }
        let mut sections = HashMap::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let sp = SectionPos::new(center.x + dx, center.y + dy, center.z + dz);
                    if let Some(arr) = self.sections.get(&sp) {
                        sections.insert(sp, arr.clone());
                    }
                }
            }
        }
        Self {
            sections,
            computed: true,
            has_sky_light: self.has_sky_light,
        }
    }

    #[inline]
    fn get_loaded(&self, x: i32, y: i32, z: i32) -> Option<(u8, u8)> {
        let sp = SectionPos::new(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        let arr = self.sections.get(&sp)?;
        let v = arr[Self::idx(
            x.rem_euclid(16) as usize,
            y.rem_euclid(16) as usize,
            z.rem_euclid(16) as usize,
        )];
        Some((v >> 4, v & 0x0F))
    }

    /// Number of loaded 16×16×16 light sections currently resident in memory.
    #[inline]
    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    /// Approximate heap memory used by loaded light sections in bytes.
    #[inline]
    pub fn approx_memory_bytes(&self) -> usize {
        self.sections.len() * SECTION_VOLUME
    }

    /// Unload every light section in chunk column `(cx, cz)` and shrink excess capacity.
    pub fn remove_chunk_column(&mut self, cx: i32, cz: i32) -> usize {
        let before = self.sections.len();
        self.sections.retain(|sp, _| sp.x != cx || sp.z != cz);
        let removed = before - self.sections.len();
        if self.sections.is_empty() {
            self.computed = false;
        }
        if removed > 0 && self.sections.capacity() > self.sections.len().saturating_mul(4).max(64) {
            self.sections.shrink_to_fit();
        }
        removed
    }

    /// Unload all light sections outside Chebyshev radius `radius` from `(center_cx, center_cz)`.
    pub fn remove_chunks_outside(&mut self, center_cx: i32, center_cz: i32, radius: i32) -> usize {
        let r_u32 = radius.max(0) as u32;
        let before = self.sections.len();
        self.sections.retain(|sp, _| {
            sp.x.abs_diff(center_cx).max(sp.z.abs_diff(center_cz)) <= r_u32
        });
        let removed = before - self.sections.len();
        if self.sections.is_empty() {
            self.computed = false;
        }
        if removed > 0 && self.sections.capacity() > self.sections.len().saturating_mul(4).max(64) {
            self.sections.shrink_to_fit();
        }
        removed
    }

    /// Returns `(sky_light, block_light)` in `0..=15`.
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        let default_sky = if self.has_sky_light { 15 } else { 0 };
        if !self.computed {
            return (default_sky, 0);
        }
        self.get_loaded(x, y, z).unwrap_or((default_sky, 0))
    }

    /// Returns sky light (`0..=15`) at world coordinates `(x, y, z)`.
    #[inline]
    pub fn get_sky_light(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get(x, y, z).0
    }

    /// Returns block light (`0..=15`) at world coordinates `(x, y, z)`.
    #[inline]
    pub fn get_block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get(x, y, z).1
    }

    #[inline]
    pub fn has_sky_light(&self) -> bool {
        self.has_sky_light
    }

    #[inline]
    pub fn set_has_sky_light(&mut self, has_sky_light: bool) {
        self.has_sky_light = has_sky_light;
    }

    #[inline]
    pub fn is_computed(&self) -> bool {
        self.computed
    }

    /// Apply a Vanilla 2048-byte sky light nibble array (YZX layout) directly to section `sp`.
    pub fn apply_sky_nibble_section(&mut self, sp: SectionPos, nibbles: &[u8; 2048]) {
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| Box::new([0u8; SECTION_VOLUME]));
        for i in 0..SECTION_VOLUME {
            let byte = nibbles[i >> 1];
            let sky = if (i & 1) == 0 { byte & 0x0F } else { (byte >> 4) & 0x0F };
            entry[i] = (entry[i] & 0x0F) | (sky << 4);
        }
        self.computed = true;
    }

    /// Apply a Vanilla 2048-byte block light nibble array (YZX layout) directly to section `sp`.
    pub fn apply_block_nibble_section(&mut self, sp: SectionPos, nibbles: &[u8; 2048]) {
        let default_cell = if self.has_sky_light { 0xF0u8 } else { 0x00u8 };
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| Box::new([default_cell; SECTION_VOLUME]));
        for i in 0..SECTION_VOLUME {
            let byte = nibbles[i >> 1];
            let blk = if (i & 1) == 0 { byte & 0x0F } else { (byte >> 4) & 0x0F };
            entry[i] = (entry[i] & 0xF0) | blk;
        }
        self.computed = true;
    }

    /// Clear sky light to `0` across section `sp` (handles Vanilla `empty_sky_y_mask`).
    pub fn clear_sky_section(&mut self, sp: SectionPos) {
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| Box::new([0u8; SECTION_VOLUME]));
        for cell in entry.iter_mut() {
            *cell &= 0x0F;
        }
        self.computed = true;
    }

    /// Clear block light to `0` across section `sp` (handles Vanilla `empty_block_y_mask`).
    pub fn clear_block_section(&mut self, sp: SectionPos) {
        let default_cell = if self.has_sky_light { 0xF0u8 } else { 0x00u8 };
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| Box::new([default_cell; SECTION_VOLUME]));
        for cell in entry.iter_mut() {
            *cell &= 0xF0;
        }
        self.computed = true;
    }

    /// Apply decoded server sky & block light section updates for chunk column `(chunk_x, chunk_z)`.
    /// Each slice item is `(section_y, Some(&[u8; 2048]))` for nibble data or `(section_y, None)`
    /// for an explicit empty (all-zero) section from `empty_*_y_mask`.
    pub fn apply_server_chunk_light(
        &mut self,
        chunk_x: i32,
        chunk_z: i32,
        sky_sections: &[(i32, Option<&[u8; 2048]>)],
        block_sections: &[(i32, Option<&[u8; 2048]>)],
    ) {
        for &(sy, data) in sky_sections {
            let sp = SectionPos::new(chunk_x, sy, chunk_z);
            match data {
                Some(nibbles) => self.apply_sky_nibble_section(sp, nibbles),
                None => self.clear_sky_section(sp),
            }
        }
        for &(sy, data) in block_sections {
            let sp = SectionPos::new(chunk_x, sy, chunk_z);
            match data {
                Some(nibbles) => self.apply_block_nibble_section(sp, nibbles),
                None => self.clear_block_section(sp),
            }
        }
    }

    #[inline]
    fn set_sky(&mut self, x: i32, y: i32, z: i32, sky: u8) -> bool {
        let sp = SectionPos::new(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        if let Some(arr) = self.sections.get_mut(&sp) {
            let i = Self::idx(
                x.rem_euclid(16) as usize,
                y.rem_euclid(16) as usize,
                z.rem_euclid(16) as usize,
            );
            arr[i] = (arr[i] & 0x0F) | ((sky & 0x0F) << 4);
            true
        } else {
            false
        }
    }

    #[inline]
    fn set_block(&mut self, x: i32, y: i32, z: i32, blk: u8) -> bool {
        let sp = SectionPos::new(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        if let Some(arr) = self.sections.get_mut(&sp) {
            let i = Self::idx(
                x.rem_euclid(16) as usize,
                y.rem_euclid(16) as usize,
                z.rem_euclid(16) as usize,
            );
            arr[i] = (arr[i] & 0xF0) | (blk & 0x0F);
            true
        } else {
            false
        }
    }

    /// Recompute 16-level sky sunlight & block point-light across all loaded sections.
    pub fn recompute(&mut self, world: &World, registry: &BlockRegistry) {
        self.recompute_with_sky(world, registry, true);
    }

    /// Dimension-aware full light recompute (`has_sky_light = false` in Nether/End).
    pub fn recompute_with_sky(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        has_sky_light: bool,
    ) {
        self.sections.clear();
        self.has_sky_light = has_sky_light;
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
        }
        let mut loaded_cols: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
        for pos in world.section_positions() {
            self.sections.insert(pos, Box::new([0u8; SECTION_VOLUME]));
            loaded_cols.insert((pos.x, pos.z));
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

        for &(cx, cz) in &loaded_cols {
            for lz in 0..SECTION_SIZE as i32 {
                let z = cz * 16 + lz;
                for lx in 0..SECTION_SIZE as i32 {
                    let x = cx * 16 + lx;
                    let mut sky: u8 = if has_sky_light { 15 } else { 0 };
                    for y in (min_y..=max_y).rev() {
                        let state = world.get_block(x, y, z);
                        let props = registry.get(state);
                        if props.light_emission > 0 {
                            self.set_block(x, y, z, props.light_emission);
                            blk_queue.push_back((x, y, z, props.light_emission));
                        }
                        if has_sky_light {
                            let atten = Self::column_sky_attenuation(props);
                            if atten >= 15 {
                                sky = 0;
                            } else if atten > 0 {
                                sky = sky.saturating_sub(atten);
                            }
                            if sky > 0 {
                                self.set_sky(x, y, z, sky);
                                if sky == 15 {
                                    if y == min_y
                                        || Self::column_sky_attenuation(
                                            registry.get(world.get_block(x, y - 1, z)),
                                        ) > 0
                                    {
                                        sky_queue.push_back((x, y, z, sky));
                                    }
                                } else {
                                    sky_queue.push_back((x, y, z, sky));
                                }
                            }
                        }
                    }
                }
            }
        }

        if has_sky_light {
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
                                    if nx >= min_x
                                        && nx <= max_x
                                        && nz >= min_z
                                        && nz <= max_z
                                        && Self::bfs_attenuation(
                                            registry.get(world.get_block(nx, wy, nz)),
                                        ) < 15
                                        && self.get(nx, wy, nz).0 < 14
                                    {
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

        if has_sky_light {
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
                    let atten = Self::bfs_attenuation(registry.get(world.get_block(nx, ny, nz)));
                    if atten >= 15 {
                        continue;
                    }
                    let next_lvl = level.saturating_sub(atten);
                    if next_lvl > self.get(nx, ny, nz).0 && self.set_sky(nx, ny, nz, next_lvl) {
                        sky_queue.push_back((nx, ny, nz, next_lvl));
                    }
                }
            }
        }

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
                let atten = Self::bfs_attenuation(registry.get(world.get_block(nx, ny, nz)));
                if atten >= 15 {
                    continue;
                }
                let next_lvl = level.saturating_sub(atten);
                if next_lvl > self.get(nx, ny, nz).1 && self.set_block(nx, ny, nz, next_lvl) {
                    blk_queue.push_back((nx, ny, nz, next_lvl));
                }
            }
        }
    }

    /// Fast local 16-level light update restricted to the 3x3 chunk column neighborhood
    /// around `(wx, wy, wz)`. Ideal for interactive block breaking/placing & live multiplayer.
    pub fn update_around(&mut self, world: &World, registry: &BlockRegistry, wx: i32, wy: i32, wz: i32) {
        self.update_around_with_sky(world, registry, [wx, wy, wz], true);
    }

    /// Dimension-aware local 16-level light update with 1-block outer boundary shell re-seeding
    /// so neighboring chunks do not suffer dark seams.
    pub fn update_around_with_sky(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        center: [i32; 3],
        has_sky_light: bool,
    ) {
        if !self.computed || self.has_sky_light != has_sky_light {
            self.recompute_with_sky(world, registry, has_sky_light);
            return;
        }
        let [wx, _wy, wz] = center;
        let cx0 = wx.div_euclid(16) - 1;
        let cx1 = wx.div_euclid(16) + 1;
        let cz0 = wz.div_euclid(16) - 1;
        let cz1 = wz.div_euclid(16) + 1;

        let mut min_cy = i32::MAX;
        let mut max_cy = i32::MIN;
        let mut local_secs = Vec::with_capacity(64);
        world.for_each_section_in_columns(cx0, cx1, cz0, cz1, |pos| {
            min_cy = min_cy.min(pos.y);
            max_cy = max_cy.max(pos.y);
            local_secs.push(pos);
            if let Some(existing) = self.sections.get_mut(&pos) {
                existing.fill(0);
            } else {
                self.sections.insert(pos, Box::new([0u8; SECTION_VOLUME]));
            }
        });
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
                let mut sky: u8 = if has_sky_light { 15 } else { 0 };
                for y in (min_y..=max_y).rev() {
                    let state = world.get_block(x, y, z);
                    let props = registry.get(state);
                    if props.light_emission > 0 {
                        self.set_block(x, y, z, props.light_emission);
                        blk_queue.push_back((x, y, z, props.light_emission));
                    }
                    if has_sky_light {
                        let atten = Self::column_sky_attenuation(props);
                        if atten >= 15 {
                            sky = 0;
                        } else if atten > 0 {
                            sky = sky.saturating_sub(atten);
                        }
                        if sky > 0 {
                            self.set_sky(x, y, z, sky);
                            if sky < 15
                                || y == min_y
                                || Self::column_sky_attenuation(
                                    registry.get(world.get_block(x, y - 1, z)),
                                ) > 0
                            {
                                sky_queue.push_back((x, y, z, sky));
                            }
                        }
                    }
                }
            }
        }

        // Seed sky light laterally from open-sky cells adjacent to shaded overhangs/caves inside local_secs
        if has_sky_light {
            for &pos in &local_secs {
                let bx0 = pos.x * 16;
                let by0 = pos.y * 16;
                let bz0 = pos.z * 16;
                for ly in 0..SECTION_SIZE {
                    for lz in 0..SECTION_SIZE {
                        for lx in 0..SECTION_SIZE {
                            let wx = bx0 + lx as i32;
                            let wy = by0 + ly as i32;
                            let wz = bz0 + lz as i32;
                            if self.get(wx, wy, wz).0 == 15 {
                                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                                    let nx = wx + dx;
                                    let nz = wz + dz;
                                    if nx >= min_x
                                        && nx <= max_x
                                        && nz >= min_z
                                        && nz <= max_z
                                        && Self::bfs_attenuation(registry.get(world.get_block(nx, wy, nz))) < 15
                                        && self.get(nx, wy, nz).0 < 14
                                    {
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

        // Re-seed from the 1-block outer boundary shell immediately outside [min_x..=max_x] x [min_z..=max_z]
        for y in min_y..=max_y {
            for z in min_z..=max_z {
                for &(ox, ix) in &[(min_x - 1, min_x), (max_x + 1, max_x)] {
                    if let Some((os, ob)) = self.get_loaded(ox, y, z) {
                        let atten = Self::bfs_attenuation(registry.get(world.get_block(ix, y, z)));
                        if atten < 15 {
                            if has_sky_light && os > atten {
                                let ns = os - atten;
                                if ns > self.get(ix, y, z).0 && self.set_sky(ix, y, z, ns) {
                                    sky_queue.push_back((ix, y, z, ns));
                                }
                            }
                            if ob > atten {
                                let nb = ob - atten;
                                if nb > self.get(ix, y, z).1 && self.set_block(ix, y, z, nb) {
                                    blk_queue.push_back((ix, y, z, nb));
                                }
                            }
                        }
                    }
                }
            }
            for x in min_x..=max_x {
                for &(oz, iz) in &[(min_z - 1, min_z), (max_z + 1, max_z)] {
                    if let Some((os, ob)) = self.get_loaded(x, y, oz) {
                        let atten = Self::bfs_attenuation(registry.get(world.get_block(x, y, iz)));
                        if atten < 15 {
                            if has_sky_light && os > atten {
                                let ns = os - atten;
                                if ns > self.get(x, y, iz).0 && self.set_sky(x, y, iz, ns) {
                                    sky_queue.push_back((x, y, iz, ns));
                                }
                            }
                            if ob > atten {
                                let nb = ob - atten;
                                if nb > self.get(x, y, iz).1 && self.set_block(x, y, iz, nb) {
                                    blk_queue.push_back((x, y, iz, nb));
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

        if has_sky_light {
            while let Some((x, y, z, level)) = sky_queue.pop_front() {
                if level <= 1 { continue; }
                for (dx, dy, dz) in DIRS {
                    let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                    if nx < min_x || nx > max_x || ny < min_y || ny > max_y || nz < min_z || nz > max_z {
                        continue;
                    }
                    let atten = Self::bfs_attenuation(registry.get(world.get_block(nx, ny, nz)));
                    if atten >= 15 { continue; }
                    let next_lvl = level.saturating_sub(atten);
                    if next_lvl > self.get(nx, ny, nz).0 && self.set_sky(nx, ny, nz, next_lvl) {
                        sky_queue.push_back((nx, ny, nz, next_lvl));
                    }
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
                let atten = Self::bfs_attenuation(registry.get(world.get_block(nx, ny, nz)));
                if atten >= 15 { continue; }
                let next_lvl = level.saturating_sub(atten);
                if next_lvl > self.get(nx, ny, nz).1 && self.set_block(nx, ny, nz, next_lvl) {
                    blk_queue.push_back((nx, ny, nz, next_lvl));
                }
            }
        }
    }

    /// Batch incremental light update for `SectionBlocksUpdate` / multi-block changes:
    /// deduplicates affected chunk columns so 50 edits in one chunk only propagate once.
    pub fn update_blocks_with_sky(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        positions: &[[i32; 3]],
        has_sky_light: bool,
    ) {
        if positions.is_empty() {
            return;
        }
        if !self.computed || self.has_sky_light != has_sky_light {
            self.recompute_with_sky(world, registry, has_sky_light);
            return;
        }
        let mut seen_cols: Vec<(i32, i32)> = Vec::new();
        for &[wx, wy, wz] in positions {
            let col = (wx.div_euclid(16), wz.div_euclid(16));
            if !seen_cols.contains(&col) {
                seen_cols.push(col);
                self.update_around_with_sky(world, registry, [wx, wy, wz], has_sky_light);
            }
        }
    }
}

#[cfg(test)]
mod v71_light_tests {
    use crate::{BlockRegistry, BlockStateId, World};

    #[test]
    fn nether_has_zero_skylight() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut w = World::new();
        w.set_block(0, 10, 0, BlockStateId(1)); // Stone
        w.recompute_light_with_sky(&reg, false);
        assert_eq!(w.get_light(0, 12, 0).0, 0);
        // Unloaded section also returns 0 sky light when has_sky_light == false
        assert_eq!(w.get_light(500, 12, 500).0, 0);
        // Overworld has 15 sky light above open stone
        w.recompute_light_with_sky(&reg, true);
        assert_eq!(w.get_light(0, 12, 0).0, 15);
    }
}

#[cfg(test)]
mod v81_server_light_tests {
    use super::*;

    fn set_nibble(buf: &mut [u8; 2048], lx: usize, ly: usize, lz: usize, val: u8) {
        let idx = (ly << 8) | (lz << 4) | lx;
        let b = &mut buf[idx >> 1];
        if (idx & 1) == 0 {
            *b = (*b & 0xF0) | (val & 0x0F);
        } else {
            *b = (*b & 0x0F) | ((val & 0x0F) << 4);
        }
    }

    #[test]
    fn server_nibble_sections_store_and_clear_independently() {
        let mut lm = LightMap::default();
        let mut sky = [0u8; 2048];
        let mut blk = [0u8; 2048];
        set_nibble(&mut sky, 2, 4, 6, 15);
        set_nibble(&mut sky, 3, 4, 6, 9);
        set_nibble(&mut blk, 2, 4, 6, 12);

        lm.apply_server_chunk_light(
            -1,
            2,
            &[(0, Some(&sky)), (-1, None)],
            &[(0, Some(&blk))],
        );
        assert!(lm.is_computed());
        // World coords for chunk (-1, 0, 2): x = -16 + lx, y = ly, z = 32 + lz
        assert_eq!(lm.get(-14, 4, 38), (15, 12));
        assert_eq!(lm.get(-13, 4, 38), (9, 0));
        // Empty sky section (-1, -1, 2) must return sky=0, not default 15
        assert_eq!(lm.get(-14, -4, 38), (0, 0));

        // Clearing block light preserves sky light
        lm.clear_block_section(SectionPos::new(-1, 0, 2));
        assert_eq!(lm.get(-14, 4, 38), (15, 0));
    }
}
