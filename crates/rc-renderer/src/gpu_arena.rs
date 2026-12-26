//! Large-block GPU Arena Sub-Allocator (`GpuArena`) and Hardware Multi-Draw Indirect Command Pool.
//!
//! Consolidates thousands of small chunk section meshes into 32 MiB slab pages (`VERTEX | COPY_DST`,
//! `INDEX | COPY_DST`, instance buffer) managed by a coalescing free-list sub-allocator, minimizing
//! driver buffer bindings and VRAM fragmentation.

use super::types::{DrawIndexedIndirect, GpuPackedVertex, GpuSectionInstance};

/// Default vertex capacity per arena page (`32 MiB` / 16 bytes per `GpuPackedVertex` = 2,097,152 verts).
pub(super) const ARENA_PAGE_VERTEX_CAP: u32 =
    (32 * 1024 * 1024) / (std::mem::size_of::<GpuPackedVertex>() as u32);
/// Default index capacity per arena page (`16 MiB` / 4 bytes per `u32` = 4,194,304 indices).
pub(super) const ARENA_PAGE_INDEX_CAP: u32 =
    (16 * 1024 * 1024) / (std::mem::size_of::<u32>() as u32);
/// Default instance slots per arena page (`4096` × 64 bytes = 256 KiB).
pub(super) const ARENA_PAGE_INSTANCE_CAP: u32 = 4096;

/// Coalescing free-list sub-allocator over a linear element range `[0..capacity)`.
///
/// Adjacent freed blocks are immediately merged on `free()` to prevent fragmentation leaks.
#[derive(Clone, Debug)]
pub(super) struct FreeListAllocator {
    capacity: u32,
    /// Sorted, non-overlapping, non-adjacent `(offset, len)` free intervals.
    free_ranges: Vec<(u32, u32)>,
    used: u32,
}

impl FreeListAllocator {
    pub(super) fn new(capacity: u32) -> Self {
        let mut free_ranges = Vec::with_capacity(64);
        if capacity > 0 {
            free_ranges.push((0, capacity));
        }
        Self {
            capacity,
            free_ranges,
            used: 0,
        }
    }

    /// Allocate `count` contiguous elements using first-fit; returns starting offset.
    pub(super) fn alloc(&mut self, count: u32) -> Option<u32> {
        if count == 0 {
            return Some(0);
        }
        for i in 0..self.free_ranges.len() {
            let (off, len) = self.free_ranges[i];
            if len >= count {
                if len == count {
                    self.free_ranges.remove(i);
                } else {
                    self.free_ranges[i] = (off + count, len - count);
                }
                self.used = self.used.saturating_add(count);
                return Some(off);
            }
        }
        None
    }

    /// Free `[offset, offset + count)` and immediately coalesce with neighboring free ranges.
    pub(super) fn free(&mut self, offset: u32, count: u32) {
        if count == 0 || offset >= self.capacity {
            return;
        }
        let clamped_count = count.min(self.capacity - offset);
        self.used = self.used.saturating_sub(clamped_count);
        let pos = self
            .free_ranges
            .binary_search_by_key(&offset, |&(o, _)| o)
            .unwrap_or_else(|e| e);
        self.free_ranges.insert(pos, (offset, clamped_count));

        // Merge with next range if directly adjacent
        if pos + 1 < self.free_ranges.len() {
            let (o0, l0) = self.free_ranges[pos];
            let (o1, l1) = self.free_ranges[pos + 1];
            if o0.saturating_add(l0) == o1 {
                self.free_ranges[pos] = (o0, l0.saturating_add(l1));
                self.free_ranges.remove(pos + 1);
            }
        }
        // Merge with previous range if directly adjacent
        if pos > 0 {
            let (o_prev, l_prev) = self.free_ranges[pos - 1];
            let (o_cur, l_cur) = self.free_ranges[pos];
            if o_prev.saturating_add(l_prev) == o_cur {
                self.free_ranges[pos - 1] = (o_prev, l_prev.saturating_add(l_cur));
                self.free_ranges.remove(pos);
            }
        }
    }

    #[inline]
    pub(super) fn used(&self) -> u32 {
        self.used
    }

    #[cfg(test)]
    #[inline]
    pub(super) fn capacity(&self) -> u32 {
        self.capacity
    }

    #[cfg(test)]
    #[inline]
    pub(super) fn free_range_count(&self) -> usize {
        self.free_ranges.len()
    }
}

/// Handle to a pooled section submesh inside [`GpuArena`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) struct SlabAllocation {
    pub(super) page_id: usize,
    pub(super) base_vertex: i32,
    pub(super) vertex_count: u32,
    pub(super) first_index: u32,
    pub(super) index_count: u32,
    pub(super) instance_slot: u32,
    pub(super) vbo_bytes: usize,
}

pub(super) struct GpuSlabPage {
    pub(super) vbo: wgpu::Buffer,
    pub(super) ibo: wgpu::Buffer,
    pub(super) instance_buf: wgpu::Buffer,
    vert_alloc: FreeListAllocator,
    idx_alloc: FreeListAllocator,
    inst_free: Vec<u32>,
    inst_next: u32,
    inst_cap: u32,
}

impl GpuSlabPage {
    fn new(
        device: &wgpu::Device,
        page_id: usize,
        vert_cap: u32,
        idx_cap: u32,
        inst_cap: u32,
    ) -> Self {
        let vbo = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("arena-page-{page_id}-vbo")),
            size: (vert_cap as u64) * (std::mem::size_of::<GpuPackedVertex>() as u64),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ibo = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("arena-page-{page_id}-ibo")),
            size: (idx_cap as u64) * (std::mem::size_of::<u32>() as u64),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("arena-page-{page_id}-instances")),
            size: (inst_cap as u64) * (std::mem::size_of::<GpuSectionInstance>() as u64),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            vbo,
            ibo,
            instance_buf,
            vert_alloc: FreeListAllocator::new(vert_cap),
            idx_alloc: FreeListAllocator::new(idx_cap),
            inst_free: Vec::with_capacity(64),
            inst_next: 0,
            inst_cap,
        }
    }

    fn try_alloc(&mut self, vert_count: u32, idx_count: u32) -> Option<(u32, u32, u32)> {
        let inst_slot = if let Some(s) = self.inst_free.pop() {
            s
        } else if self.inst_next < self.inst_cap {
            let s = self.inst_next;
            self.inst_next += 1;
            s
        } else {
            return None;
        };
        let Some(v_off) = self.vert_alloc.alloc(vert_count) else {
            self.inst_free.push(inst_slot);
            return None;
        };
        let Some(i_off) = self.idx_alloc.alloc(idx_count) else {
            self.vert_alloc.free(v_off, vert_count);
            self.inst_free.push(inst_slot);
            return None;
        };
        Some((v_off, i_off, inst_slot))
    }

    fn free(&mut self, alloc: SlabAllocation) {
        self.vert_alloc
            .free(alloc.base_vertex as u32, alloc.vertex_count);
        self.idx_alloc.free(alloc.first_index, alloc.index_count);
        self.inst_free.push(alloc.instance_slot);
    }

    fn used_bytes(&self) -> usize {
        let v_bytes = (self.vert_alloc.used() as usize) * std::mem::size_of::<GpuPackedVertex>();
        let i_bytes = (self.idx_alloc.used() as usize) * std::mem::size_of::<u32>();
        let inst_used = (self.inst_next as usize).saturating_sub(self.inst_free.len());
        let inst_bytes = inst_used * std::mem::size_of::<GpuSectionInstance>();
        v_bytes + i_bytes + inst_bytes
    }
}

/// Large-block GPU Arena Sub-Allocator pooling chunk section vertex, index, and instance buffers.
///
/// Groups draws by `page_id` so each 32 MiB slab page binds its VBO/IBO/Instance buffer once per
/// render pass (and dispatches a single `multi_draw_indexed_indirect` when supported).
pub(super) struct GpuArena {
    pub(super) pages: Vec<GpuSlabPage>,
    scratch_verts: Vec<GpuPackedVertex>,
}

impl GpuArena {
    /// Total GPU memory reserved across all arena pages (VBO + IBO + instance buffers).
    pub(super) fn allocated_pool_bytes(&self) -> usize {
        self.pages
            .iter()
            .map(|p| (p.vbo.size() + p.ibo.size() + p.instance_buf.size()) as usize)
            .sum()
    }

    /// Actively used bytes across all arena pages.
    pub(super) fn used_bytes(&self) -> usize {
        self.pages.iter().map(|p| p.used_bytes()).sum()
    }

    pub(super) fn new() -> Self {
        Self {
            pages: Vec::with_capacity(4),
            scratch_verts: Vec::with_capacity(4096),
        }
    }

    pub(super) fn alloc_submesh(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        verts: &[rc_mesh::PackedVertex],
        indices: &[u32],
        inst: &GpuSectionInstance,
    ) -> Option<SlabAllocation> {
        if verts.is_empty() || indices.is_empty() {
            return None;
        }
        let v_count = verts.len() as u32;
        let i_count = indices.len() as u32;

        let mut chosen = None;
        for (pid, page) in self.pages.iter_mut().enumerate() {
            if let Some((v_off, i_off, inst_slot)) = page.try_alloc(v_count, i_count) {
                chosen = Some((pid, v_off, i_off, inst_slot));
                break;
            }
        }
        let (page_id, v_off, i_off, inst_slot) = match chosen {
            Some(c) => c,
            None => {
                let pid = self.pages.len();
                let v_cap = ARENA_PAGE_VERTEX_CAP.max(v_count);
                let i_cap = ARENA_PAGE_INDEX_CAP.max(i_count);
                self.pages.push(GpuSlabPage::new(
                    device,
                    pid,
                    v_cap,
                    i_cap,
                    ARENA_PAGE_INSTANCE_CAP,
                ));
                let (v_off, i_off, inst_slot) = self.pages[pid]
                    .try_alloc(v_count, i_count)
                    .expect("fresh arena page has sufficient capacity");
                (pid, v_off, i_off, inst_slot)
            }
        };

        self.scratch_verts.clear();
        self.scratch_verts
            .extend(verts.iter().map(|v| GpuPackedVertex {
                word0: v.word0,
                word1: v.word1,
                word2: v.word2,
                word3: v.word3,
            }));
        let page = &self.pages[page_id];
        let v_byte_off = (v_off as u64) * (std::mem::size_of::<GpuPackedVertex>() as u64);
        let i_byte_off = (i_off as u64) * (std::mem::size_of::<u32>() as u64);
        let inst_byte_off = (inst_slot as u64) * (std::mem::size_of::<GpuSectionInstance>() as u64);
        queue.write_buffer(
            &page.vbo,
            v_byte_off,
            bytemuck::cast_slice(&self.scratch_verts),
        );
        queue.write_buffer(&page.ibo, i_byte_off, bytemuck::cast_slice(indices));
        queue.write_buffer(&page.instance_buf, inst_byte_off, bytemuck::bytes_of(inst));

        Some(SlabAllocation {
            page_id,
            base_vertex: v_off as i32,
            vertex_count: v_count,
            first_index: i_off,
            index_count: i_count,
            instance_slot: inst_slot,
            vbo_bytes: self.scratch_verts.len() * std::mem::size_of::<GpuPackedVertex>(),
        })
    }

    pub(super) fn update_indices(
        &self,
        queue: &wgpu::Queue,
        alloc: SlabAllocation,
        indices: &[u32],
    ) {
        if let Some(page) = self.pages.get(alloc.page_id) {
            if indices.len() == alloc.index_count as usize {
                let i_byte_off = (alloc.first_index as u64) * (std::mem::size_of::<u32>() as u64);
                queue.write_buffer(&page.ibo, i_byte_off, bytemuck::cast_slice(indices));
            }
        }
    }

    pub(super) fn free_submesh(&mut self, alloc: SlabAllocation) {
        if let Some(page) = self.pages.get_mut(alloc.page_id) {
            page.free(alloc);
        }
        // P1-F10-02: Reclaim completely empty trailing slab pages when > 2 pages are allocated
        // (preserves valid `page_id` indices for all remaining lower-indexed pages).
        while self.pages.len() > 2 && self.pages.last().is_some_and(|p| p.used_bytes() == 0) {
            self.pages.pop();
        }
    }

    pub(super) fn clear(&mut self) {
        self.pages.clear();
    }
}

/// Contiguous range of `DrawIndexedIndirect` commands targeting a single `GpuArena` page.
#[derive(Copy, Clone, Debug)]
pub(super) struct IndirectPageSpan {
    pub(super) page_id: usize,
    pub(super) first_cmd: u32,
    pub(super) cmd_count: u32,
}

/// Persistent GPU indirect draw command buffer with geometric 2x capacity growth.
pub(super) struct DynamicIndirectBuffer {
    label: &'static str,
    buf: Option<wgpu::Buffer>,
    capacity_bytes: u64,
}

impl DynamicIndirectBuffer {
    pub(super) fn new(label: &'static str) -> Self {
        Self {
            label,
            buf: None,
            capacity_bytes: 0,
        }
    }

    pub(super) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cmds: &[DrawIndexedIndirect],
    ) {
        if cmds.is_empty() {
            return;
        }
        let raw: &[u8] = bytemuck::cast_slice(cmds);
        let needed = raw.len() as u64;
        if needed > self.capacity_bytes || self.buf.is_none() {
            let cap = (self.capacity_bytes.saturating_mul(2))
                .max(needed.next_power_of_two())
                .max(4096);
            self.buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: cap,
                usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.capacity_bytes = cap;
        }
        if let Some(ref b) = self.buf {
            queue.write_buffer(b, 0, raw);
        }
    }

    #[inline]
    pub(super) fn buffer(&self) -> Option<&wgpu::Buffer> {
        self.buf.as_ref()
    }
}

/// Pack a slice of `SlabAllocation`s into `cmds` and append contiguous per-page `IndirectPageSpan`s.
pub(super) fn append_indirect_spans(
    allocs: &[SlabAllocation],
    cmds: &mut Vec<DrawIndexedIndirect>,
    spans: &mut Vec<IndirectPageSpan>,
) {
    spans.clear();
    for &a in allocs {
        let cmd_idx = cmds.len() as u32;
        cmds.push(DrawIndexedIndirect {
            index_count: a.index_count,
            instance_count: 1,
            first_index: a.first_index,
            base_vertex: a.base_vertex,
            first_instance: a.instance_slot,
        });
        if let Some(last) = spans.last_mut() {
            if last.page_id == a.page_id {
                last.cmd_count += 1;
                continue;
            }
        }
        spans.push(IndirectPageSpan {
            page_id: a.page_id,
            first_cmd: cmd_idx,
            cmd_count: 1,
        });
    }
}

/// Pack a slice of `(distance_sq, SlabAllocation)` pairs into `cmds` and contiguous per-page spans.
pub(super) fn append_indirect_spans_pairs(
    allocs: &[(f32, SlabAllocation)],
    cmds: &mut Vec<DrawIndexedIndirect>,
    spans: &mut Vec<IndirectPageSpan>,
) {
    spans.clear();
    for &(_, a) in allocs {
        let cmd_idx = cmds.len() as u32;
        cmds.push(DrawIndexedIndirect {
            index_count: a.index_count,
            instance_count: 1,
            first_index: a.first_index,
            base_vertex: a.base_vertex,
            first_instance: a.instance_slot,
        });
        if let Some(last) = spans.last_mut() {
            if last.page_id == a.page_id {
                last.cmd_count += 1;
                continue;
            }
        }
        spans.push(IndirectPageSpan {
            page_id: a.page_id,
            first_cmd: cmd_idx,
            cmd_count: 1,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_list_alloc_free_and_coalesce_all_directions() {
        let mut fl = FreeListAllocator::new(1000);
        assert_eq!(fl.capacity(), 1000);
        assert_eq!(fl.used(), 0);
        assert_eq!(fl.free_range_count(), 1);

        let a = fl.alloc(200).unwrap();
        let b = fl.alloc(300).unwrap();
        let c = fl.alloc(500).unwrap();
        assert_eq!((a, b, c), (0, 200, 500));
        assert_eq!(fl.used(), 1000);
        assert_eq!(fl.free_range_count(), 0);
        assert!(fl.alloc(1).is_none());

        // Free left and right, leaving middle allocated (2 non-adjacent free ranges)
        fl.free(a, 200);
        fl.free(c, 500);
        assert_eq!(fl.used(), 300);
        assert_eq!(fl.free_range_count(), 2);

        // Freeing middle block must coalesce with both neighbors into a single 1000-element range
        fl.free(b, 300);
        assert_eq!(fl.used(), 0);
        assert_eq!(fl.free_range_count(), 1);

        // Full capacity is once again allocatable as one contiguous block
        assert_eq!(fl.alloc(1000), Some(0));
    }

    #[test]
    fn free_list_first_fit_reuses_freed_holes() {
        let mut fl = FreeListAllocator::new(512);
        let a = fl.alloc(128).unwrap();
        let b = fl.alloc(128).unwrap();
        let _c = fl.alloc(128).unwrap();
        fl.free(a, 128);
        // Should fit in the freed 128-slot hole at offset 0
        let d = fl.alloc(64).unwrap();
        assert_eq!(d, 0);
        let e = fl.alloc(64).unwrap();
        assert_eq!(e, 64);
        // Free b (128..256) and coalesce with remaining tail? Tail is at 384..512 (not adjacent)
        fl.free(b, 128);
        assert_eq!(fl.free_range_count(), 2);
        assert_eq!(fl.alloc(128), Some(128));
    }

    #[test]
    fn indirect_spans_merge_contiguous_pages() {
        let mk = |page_id: usize, first_index: u32| SlabAllocation {
            page_id,
            base_vertex: 0,
            vertex_count: 24,
            first_index,
            index_count: 36,
            instance_slot: 0,
            vbo_bytes: 384,
        };
        let allocs = [mk(0, 0), mk(0, 36), mk(1, 0), mk(0, 72)];
        let mut cmds = Vec::new();
        let mut spans = Vec::new();
        append_indirect_spans(&allocs, &mut cmds, &mut spans);
        assert_eq!(cmds.len(), 4);
        assert_eq!(spans.len(), 3);
        assert_eq!(
            (spans[0].page_id, spans[0].first_cmd, spans[0].cmd_count),
            (0, 0, 2)
        );
        assert_eq!(
            (spans[1].page_id, spans[1].first_cmd, spans[1].cmd_count),
            (1, 2, 1)
        );
        assert_eq!(
            (spans[2].page_id, spans[2].first_cmd, spans[2].cmd_count),
            (0, 3, 1)
        );
    }
}
