//! 16-level Vanilla Sky + Block Light BFS propagation engine with sparse folding.
//!
//! Each 16x16x16 section stores sky and block light independently via [`CompactLightSection`]:
//! - `Uniform(u8)`: 0-byte heap footprint for all-dark (`0`) or full-sun (`15`) sections
//! - `Dense(Box<[u8; 2048]>)`: 2 KiB packed nibble array allocated only on mixed-light sections

use std::collections::{HashMap, VecDeque};

use crate::{BlockRegistry, SECTION_SIZE, SECTION_VOLUME, SectionPos, World};

/// Exact byte length of one packed 16×16×16 light nibble channel (4096 × 4 bits).
pub const LIGHT_NIBBLE_BYTES: usize = 2048;

/// Maximum Vanilla sky/block light level (`0..=15`).
pub const MAX_LIGHT_LEVEL: u8 = 15;
/// Light attenuation through opaque / tinted-glass blocks (blocks all light).
pub const OPAQUE_LIGHT_ATTENUATION: u8 = 15;
/// Light attenuation per water block during vertical & BFS propagation.
pub const WATER_LIGHT_ATTENUATION: u8 = 2;
/// Light attenuation per translucent/air step during BFS propagation.
pub const TRANSLUCENT_LIGHT_ATTENUATION: u8 = 1;

/// Packed nibble light value: high 4 bits = sky light (`0..=15`), low 4 bits = block light (`0..=15`).
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PackedLight(pub u8);

impl PackedLight {
    #[inline]
    pub const fn new(sky: u8, block: u8) -> Self {
        Self(((sky & 0x0F) << 4) | (block & 0x0F))
    }

    #[inline]
    pub const fn sky(self) -> u8 {
        (self.0 >> 4) & 0x0F
    }

    #[inline]
    pub const fn block(self) -> u8 {
        self.0 & 0x0F
    }

    #[inline]
    pub const fn to_pair(self) -> (u8, u8) {
        (self.sky(), self.block())
    }

    #[inline]
    pub const fn with_sky(self, sky: u8) -> Self {
        Self::new(sky, self.block())
    }

    #[inline]
    pub const fn with_block(self, block: u8) -> Self {
        Self::new(self.sky(), block)
    }
}

/// Sparse-folded 16×16×16 light nibble array (4 bits per block).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CompactLightSection {
    /// Entire 16×16×16 section shares a single 4-bit light level (`0..=15`), 0 heap bytes.
    Uniform(u8),
    /// Mixed light values stored in a packed 2048-byte nibble array (`2 KiB`).
    Dense(Box<[u8; LIGHT_NIBBLE_BYTES]>),
}

/// Alias matching protocol nibble naming.
pub type CompactNibbleArray = CompactLightSection;

impl CompactLightSection {
    #[inline]
    pub const fn uniform(level: u8) -> Self {
        Self::Uniform(level & 0x0F)
    }

    /// Word-wide (`u64`) scan of a 2048-byte Vanilla nibble array: returns `Some(level)`
    /// if all 4,096 nibbles hold the same value (including all-`0x00` -> `0` and all-`0xFF` -> `15`).
    #[inline]
    pub fn detect_uniform(nibbles: &[u8; LIGHT_NIBBLE_BYTES]) -> Option<u8> {
        let first = nibbles[0];
        let lo = first & 0x0F;
        let hi = (first >> 4) & 0x0F;
        if lo != hi {
            return None;
        }
        let target_word = u64::from_ne_bytes([first; 8]);
        for chunk in nibbles.chunks_exact(8) {
            let word = u64::from_ne_bytes([
                chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
            ]);
            if word != target_word {
                return None;
            }
        }
        Some(lo)
    }

    /// Construct from a 2048-byte network nibble slice, folding uniform sections to `Uniform`
    /// with zero heap allocation.
    pub fn from_nibble_slice(nibbles: &[u8; LIGHT_NIBBLE_BYTES]) -> Self {
        if let Some(level) = Self::detect_uniform(nibbles) {
            Self::Uniform(level)
        } else {
            Self::Dense(Box::new(*nibbles))
        }
    }

    #[inline]
    pub fn get_nibble(&self, idx: usize) -> u8 {
        debug_assert!(idx < SECTION_VOLUME);
        match self {
            Self::Uniform(v) => *v,
            Self::Dense(buf) => {
                let b = buf[idx >> 1];
                if (idx & 1) == 0 {
                    b & 0x0F
                } else {
                    (b >> 4) & 0x0F
                }
            }
        }
    }

    /// Set a single 4-bit nibble, lazily expanding `Uniform` into `Dense` only when writing a different value.
    #[inline]
    pub fn set_nibble(&mut self, idx: usize, val: u8) {
        debug_assert!(idx < SECTION_VOLUME);
        let v = val & 0x0F;
        match self {
            Self::Uniform(cur) => {
                if *cur == v {
                    return;
                }
                let fill = (*cur) | (*cur << 4);
                let mut buf = Box::new([fill; LIGHT_NIBBLE_BYTES]);
                let b = &mut buf[idx >> 1];
                if (idx & 1) == 0 {
                    *b = (*b & 0xF0) | v;
                } else {
                    *b = (*b & 0x0F) | (v << 4);
                }
                *self = Self::Dense(buf);
            }
            Self::Dense(buf) => {
                let b = &mut buf[idx >> 1];
                if (idx & 1) == 0 {
                    *b = (*b & 0xF0) | v;
                } else {
                    *b = (*b & 0x0F) | (v << 4);
                }
            }
        }
    }

    /// Fold a `Dense` section back to zero-heap `Uniform` if all 4,096 nibbles are identical.
    pub fn try_compact(&mut self) -> bool {
        if let Self::Dense(buf) = self {
            if let Some(level) = Self::detect_uniform(buf) {
                *self = Self::Uniform(level);
                return true;
            }
        }
        false
    }

    #[inline]
    pub fn heap_bytes(&self) -> usize {
        match self {
            Self::Uniform(_) => 0,
            Self::Dense(_) => LIGHT_NIBBLE_BYTES,
        }
    }
}

#[derive(Clone, Debug)]
struct SectionLight {
    sky: CompactLightSection,
    block: CompactLightSection,
}

impl SectionLight {
    #[inline]
    const fn uniform(sky: u8, block: u8) -> Self {
        Self {
            sky: CompactLightSection::uniform(sky),
            block: CompactLightSection::uniform(block),
        }
    }

    #[inline]
    fn get(&self, idx: usize) -> (u8, u8) {
        (self.sky.get_nibble(idx), self.block.get_nibble(idx))
    }

    #[inline]
    fn approx_bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.sky.heap_bytes() + self.block.heap_bytes()
    }

    fn try_compact(&mut self) {
        self.sky.try_compact();
        self.block.try_compact();
    }
}

#[derive(Clone, Debug)]
pub struct LightMap {
    sections: HashMap<SectionPos, SectionLight>,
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
            return OPAQUE_LIGHT_ATTENUATION;
        }
        if props.is_water {
            return WATER_LIGHT_ATTENUATION;
        }
        let name = props.name.as_ref();
        if name.contains("tinted_glass") {
            OPAQUE_LIGHT_ATTENUATION
        } else if name.contains("leaves")
            || name.contains("ice")
            || name.contains("cobweb")
            || name.contains("honey_block")
            || name.contains("slime_block")
            || (props.is_translucent && !props.is_portal)
        {
            TRANSLUCENT_LIGHT_ATTENUATION
        } else {
            0
        }
    }

    #[inline]
    fn bfs_attenuation(props: &crate::BlockProps) -> u8 {
        if props.opaque || props.name.as_ref().contains("tinted_glass") {
            OPAQUE_LIGHT_ATTENUATION
        } else if props.is_water {
            WATER_LIGHT_ATTENUATION
        } else {
            TRANSLUCENT_LIGHT_ATTENUATION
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
        let sec = self.sections.get(&sp)?;
        Some(sec.get(Self::idx(
            x.rem_euclid(16) as usize,
            y.rem_euclid(16) as usize,
            z.rem_euclid(16) as usize,
        )))
    }

    /// Number of loaded 16×16×16 light sections currently resident in memory.
    #[inline]
    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    /// Approximate memory used by loaded light sections in bytes (folded Uniform sections use 0 heap bytes).
    #[inline]
    pub fn approx_memory_bytes(&self) -> usize {
        self.sections.values().map(SectionLight::approx_bytes).sum()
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
        self.sections
            .retain(|sp, _| sp.x.abs_diff(center_cx).max(sp.z.abs_diff(center_cz)) <= r_u32);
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

    /// Returns packed `(sky, block)` light at world coordinates `(x, y, z)`.
    #[inline]
    pub fn get_packed(&self, x: i32, y: i32, z: i32) -> PackedLight {
        let (sky, block) = self.get(x, y, z);
        PackedLight::new(sky, block)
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

    /// Apply a Vanilla 2048-byte sky light nibble array (YZX layout) directly to section `sp`,
    /// folding all-`0x00` / all-`0xFF` arrays to zero-heap `Uniform`.
    pub fn apply_sky_nibble_section(&mut self, sp: SectionPos, nibbles: &[u8; 2048]) {
        let compact = CompactLightSection::from_nibble_slice(nibbles);
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| SectionLight::uniform(0, 0));
        entry.sky = compact;
        self.computed = true;
    }

    /// Apply a uniform sky light level (`0..=15`) to section `sp` with zero heap allocation.
    pub fn apply_sky_uniform_section(&mut self, sp: SectionPos, level: u8) {
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| SectionLight::uniform(0, 0));
        entry.sky = CompactLightSection::uniform(level);
        self.computed = true;
    }

    /// Apply a Vanilla 2048-byte block light nibble array (YZX layout) directly to section `sp`,
    /// folding all-`0x00` / all-`0xFF` arrays to zero-heap `Uniform`.
    pub fn apply_block_nibble_section(&mut self, sp: SectionPos, nibbles: &[u8; 2048]) {
        let default_sky = if self.has_sky_light { 15 } else { 0 };
        let compact = CompactLightSection::from_nibble_slice(nibbles);
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| SectionLight::uniform(default_sky, 0));
        entry.block = compact;
        self.computed = true;
    }

    /// Apply a uniform block light level (`0..=15`) to section `sp` with zero heap allocation.
    pub fn apply_block_uniform_section(&mut self, sp: SectionPos, level: u8) {
        let default_sky = if self.has_sky_light { 15 } else { 0 };
        let entry = self
            .sections
            .entry(sp)
            .or_insert_with(|| SectionLight::uniform(default_sky, 0));
        entry.block = CompactLightSection::uniform(level);
        self.computed = true;
    }

    /// Clear sky light to `0` across section `sp` (handles Vanilla `empty_sky_y_mask`).
    pub fn clear_sky_section(&mut self, sp: SectionPos) {
        self.apply_sky_uniform_section(sp, 0);
    }

    /// Clear block light to `0` across section `sp` (handles Vanilla `empty_block_y_mask`).
    pub fn clear_block_section(&mut self, sp: SectionPos) {
        self.apply_block_uniform_section(sp, 0);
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
        if let Some(sec) = self.sections.get_mut(&sp) {
            let i = Self::idx(
                x.rem_euclid(16) as usize,
                y.rem_euclid(16) as usize,
                z.rem_euclid(16) as usize,
            );
            sec.sky.set_nibble(i, sky);
            true
        } else {
            false
        }
    }

    #[inline]
    fn set_block(&mut self, x: i32, y: i32, z: i32, blk: u8) -> bool {
        let sp = SectionPos::new(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        if let Some(sec) = self.sections.get_mut(&sp) {
            let i = Self::idx(
                x.rem_euclid(16) as usize,
                y.rem_euclid(16) as usize,
                z.rem_euclid(16) as usize,
            );
            sec.block.set_nibble(i, blk);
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
        let mut loaded_cols: std::collections::HashSet<(i32, i32)> =
            std::collections::HashSet::new();
        for pos in world.section_positions() {
            self.sections.insert(pos, SectionLight::uniform(0, 0));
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
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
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
                    if nx < min_x
                        || nx > max_x
                        || ny < min_y
                        || ny > max_y
                        || nz < min_z
                        || nz > max_z
                    {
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
                if nx < min_x || nx > max_x || ny < min_y || ny > max_y || nz < min_z || nz > max_z
                {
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

        for sec in self.sections.values_mut() {
            sec.try_compact();
        }
    }

    /// Fast local 16-level light update restricted to the 3x3 chunk column neighborhood
    /// around `(wx, wy, wz)`. Ideal for interactive block breaking/placing & live multiplayer.
    pub fn update_around(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        wx: i32,
        wy: i32,
        wz: i32,
    ) {
        self.update_around_with_sky(world, registry, [wx, wy, wz], true);
    }

    /// Ultra-fast (~5 µs) local lighting update for a single block change `(wx, wy, wz)`.
    /// Never wipes surrounding chunks or triggers a full-world recompute, making it safe to run
    /// on every `BlockChanged` / `MultiBlockChanged` packet and local dig prediction on the main thread.
    pub fn update_block_light_fast(
        &mut self,
        world: &World,
        registry: &BlockRegistry,
        wx: i32,
        wy: i32,
        wz: i32,
        has_sky_light: bool,
    ) {
        let state = world.get_block(wx, wy, wz);
        let props = registry.get(state);

        // 1. Update block light at (wx, wy, wz): emission or max(6 neighbors) - attenuation
        let mut new_blk = props.light_emission;
        if Self::bfs_attenuation(props) < 15 {
            let atten = Self::bfs_attenuation(props);
            for (dx, dy, dz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let nb = self.get(wx + dx, wy + dy, wz + dz).1;
                if nb > atten {
                    new_blk = new_blk.max(nb - atten);
                }
            }
        }
        self.set_block(wx, wy, wz, new_blk);

        // 2. Update sky light at (wx, wy, wz) and propagate straight down the column (max 64 steps)
        if !has_sky_light {
            return;
        }
        let above_sky = self.get(wx, wy + 1, wz).0;
        let col_atten = Self::column_sky_attenuation(props);
        let mut new_sky = if col_atten >= 15 {
            0
        } else {
            above_sky.saturating_sub(col_atten)
        };
        if Self::bfs_attenuation(props) < 15 {
            let atten = Self::bfs_attenuation(props);
            for (dx, dy, dz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let ns = self.get(wx + dx, wy + dy, wz + dz).0;
                if ns > atten {
                    new_sky = new_sky.max(ns - atten);
                }
            }
        }
        self.set_sky(wx, wy, wz, new_sky);

        // Propagate vertical skylight down into any open shaft/hole directly below (wx, wy, wz)
        let mut cur_sky = new_sky;
        for step in 1..=64 {
            let y = wy - step;
            let sp = SectionPos::new(wx.div_euclid(16), y.div_euclid(16), wz.div_euclid(16));
            if world.section(sp).is_none() {
                break;
            }
            let st = world.get_block(wx, y, wz);
            let pr = registry.get(st);
            let ca = Self::column_sky_attenuation(pr);
            if ca >= 15 {
                break;
            }
            cur_sky = cur_sky.saturating_sub(ca);
            if self.get(wx, y, wz).0 == cur_sky {
                break;
            }
            self.set_sky(wx, y, wz, cur_sky);
        }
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
            self.sections.insert(pos, SectionLight::uniform(0, 0));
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
                                || Self::column_sky_attenuation(registry.get(world.get_block(
                                    x,
                                    y - 1,
                                    z,
                                ))) > 0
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
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ];

        if has_sky_light {
            while let Some((x, y, z, level)) = sky_queue.pop_front() {
                if level <= 1 {
                    continue;
                }
                for (dx, dy, dz) in DIRS {
                    let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                    if nx < min_x
                        || nx > max_x
                        || ny < min_y
                        || ny > max_y
                        || nz < min_z
                        || nz > max_z
                    {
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
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                if nx < min_x || nx > max_x || ny < min_y || ny > max_y || nz < min_z || nz > max_z
                {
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

        for &pos in &local_secs {
            if let Some(sec) = self.sections.get_mut(&pos) {
                sec.try_compact();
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

    #[test]
    fn torch_block_light_decays_by_manhattan_distance() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut w = World::new();
        w.set_block(0, 4, 0, crate::blocks::TORCH); // Torch (emission 14)
        w.recompute_light(&reg);
        assert_eq!(w.light_map().get_packed(0, 4, 0).block(), 14);
        assert_eq!(w.light_map().get_packed(1, 4, 0).block(), 13);
        assert_eq!(w.light_map().get_packed(2, 4, 0).block(), 12);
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

        lm.apply_server_chunk_light(-1, 2, &[(0, Some(&sky)), (-1, None)], &[(0, Some(&blk))]);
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

    #[test]
    fn compact_light_section_folds_uniform_and_expands_lazily() {
        let all_zero = [0x00u8; 2048];
        let all_full = [0xFFu8; 2048];
        let z = CompactLightSection::from_nibble_slice(&all_zero);
        let f = CompactLightSection::from_nibble_slice(&all_full);
        assert_eq!(z, CompactLightSection::Uniform(0));
        assert_eq!(f, CompactLightSection::Uniform(15));
        assert_eq!(z.heap_bytes(), 0);
        assert_eq!(f.heap_bytes(), 0);

        let mut sec = f;
        // Setting same value stays Uniform
        sec.set_nibble(123, 15);
        assert_eq!(sec.heap_bytes(), 0);
        // Setting distinct value expands to Dense (2 KiB)
        sec.set_nibble(123, 7);
        assert_eq!(sec.heap_bytes(), 2048);
        assert_eq!(sec.get_nibble(123), 7);
        assert_eq!(sec.get_nibble(124), 15);
        // Restoring back to 15 allows try_compact to reclaim the 2 KiB buffer
        sec.set_nibble(123, 15);
        assert!(sec.try_compact());
        assert_eq!(sec, CompactLightSection::Uniform(15));
        assert_eq!(sec.heap_bytes(), 0);
    }
}
