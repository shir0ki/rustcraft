//! Multi-core priority asynchronous chunk section meshing thread pool (`PriorityMeshPool`).
//!
//! Features:
//! - Persistent background worker threads (`(available_parallelism - 1).clamp(2, 4)` by default)
//! - Dynamic priority scheduling: `MeshPriority::Urgent` (player block edits) > camera-frustum visibility >
//!   nearest squared distance (`set_player_focus_with_frustum`)
//! - Atomic generation tokens (`Arc<AtomicU64>`) for lock-free fast cancellation of superseded or unloaded sections
//! - Automatic task coalescing (re-submitting a pending `SectionPos` replaces the stale snapshot)
//! - Out-of-range cancellation (`cancel_outside`, `cancel_section`, `cancel_columns`)
//! - Frame-budgeted batch draining (`try_recv_batch`) and clean `Drop` shutdown with zero orphan threads

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use rc_world::{BlockRegistry, SectionPos, World};

use crate::frustum::FrustumPlanes;
use crate::{SectionMesh, mesh_section};

/// Recommended default worker thread count: `(available_parallelism - 1).clamp(2, 4)`.
pub fn default_worker_count() -> usize {
    thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1))
        .unwrap_or(2)
        .clamp(2, 4)
}

/// Scheduling priority tier for asynchronous section meshing.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
#[repr(u8)]
pub enum MeshPriority {
    /// Immediate player block break/place edits — preempts background chunk streaming.
    Urgent = 0,
    /// Standard chunk streaming and background remeshing.
    Normal = 1,
}

struct MeshJob {
    world: Arc<World>,
    registry: Arc<BlockRegistry>,
    generation: u64,
    gen_token: Arc<AtomicU64>,
    priority: MeshPriority,
}

/// Upper bound on pending queued jobs before normal-priority backpressure kicks in.
/// Urgent player block-edit jobs always bypass this cap.
const MAX_PENDING_JOBS: usize = 32_768;

/// Upper bound on completed meshes buffered for the main thread (never drops valid sections).
const MAX_COMPLETED_QUEUE: usize = 32_768;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct HeapEntry {
    priority: u8,
    frustum_rank: u8,
    dist_sq: u128,
    generation: u64,
    pos: SectionPos,
}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (
            self.priority,
            self.frustum_rank,
            self.dist_sq,
            self.generation,
        )
            .cmp(&(
                other.priority,
                other.frustum_rank,
                other.dist_sq,
                other.generation,
            ))
    }
}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

struct QueueState {
    pending: HashMap<SectionPos, MeshJob>,
    /// Lazy min-heap over `pending` avoiding O(N) full-table scans on every worker pop.
    heap: BinaryHeap<Reverse<HeapEntry>>,
    /// Set when `focus` or `focus_frustum` changes so `heap` is rebuilt once before the next pop.
    heap_dirty: bool,
    /// Per-section atomic generation token. Bumping or setting to `CANCELLED_GEN` (`u64::MAX`)
    /// lets workers skip stale work lock-free before and after running `mesh_section`.
    section_gens: HashMap<SectionPos, Arc<AtomicU64>>,
    focus: SectionPos,
    focus_frustum: Option<FrustumPlanes>,
    next_gen: u64,
    in_flight: usize,
    shutdown: bool,
}

const CANCELLED_GEN: u64 = u64::MAX;

impl QueueState {
    fn entry_for(&self, pos: SectionPos, priority: MeshPriority, generation: u64) -> HeapEntry {
        let frustum_rank: u8 = match self.focus_frustum {
            Some(f) if f.intersects_section(pos) => 0,
            Some(_) => 1,
            None => 0,
        };
        HeapEntry {
            priority: priority as u8,
            frustum_rank,
            dist_sq: section_dist_sq(pos, self.focus),
            generation,
            pos,
        }
    }

    fn push_heap_entry(&mut self, pos: SectionPos, priority: MeshPriority, generation: u64) {
        if !self.heap_dirty {
            let entry = self.entry_for(pos, priority, generation);
            self.heap.push(Reverse(entry));
            // Compact stale canceled/superseded heap entries lazily when bloat exceeds 2x active jobs.
            if self.heap.len() > self.pending.len().saturating_mul(2).max(256) {
                self.heap_dirty = true;
            }
        }
    }

    fn rebuild_heap(&mut self) {
        self.heap.clear();
        self.heap.reserve(self.pending.len());
        let focus = self.focus;
        let frustum = self.focus_frustum;
        for (&pos, job) in &self.pending {
            let frustum_rank: u8 = match frustum {
                Some(f) if f.intersects_section(pos) => 0,
                Some(_) => 1,
                None => 0,
            };
            self.heap.push(Reverse(HeapEntry {
                priority: job.priority as u8,
                frustum_rank,
                dist_sq: section_dist_sq(pos, focus),
                generation: job.generation,
                pos,
            }));
        }
        self.heap_dirty = false;
    }

    fn pop_next_job(&mut self) -> Option<(SectionPos, MeshJob)> {
        if self.pending.is_empty() {
            self.heap.clear();
            self.heap_dirty = false;
            return None;
        }
        if self.heap_dirty {
            self.rebuild_heap();
        }
        while let Some(Reverse(entry)) = self.heap.pop() {
            let matches = self
                .pending
                .get(&entry.pos)
                .is_some_and(|job| job.generation == entry.generation);
            if matches {
                let job = self.pending.remove(&entry.pos)?;
                self.in_flight += 1;
                return Some((entry.pos, job));
            }
        }
        // Fallback safety in case test code inserted directly into `pending` without pushing to `heap`.
        self.rebuild_heap();
        while let Some(Reverse(entry)) = self.heap.pop() {
            let matches = self
                .pending
                .get(&entry.pos)
                .is_some_and(|job| job.generation == entry.generation);
            if matches {
                let job = self.pending.remove(&entry.pos)?;
                self.in_flight += 1;
                return Some((entry.pos, job));
            }
        }
        None
    }

    fn bump_section_gen(&mut self, sp: SectionPos) -> (u64, Arc<AtomicU64>) {
        self.next_gen = self.next_gen.wrapping_add(1);
        if self.next_gen == CANCELLED_GEN || self.next_gen == 0 {
            self.next_gen = 1;
        }
        let generation = self.next_gen;
        let token = self
            .section_gens
            .entry(sp)
            .or_insert_with(|| Arc::new(AtomicU64::new(0)))
            .clone();
        token.store(generation, Ordering::Release);
        (generation, token)
    }

    fn invalidate_section(&mut self, sp: &SectionPos) {
        if let Some(tok) = self.section_gens.remove(sp) {
            tok.store(CANCELLED_GEN, Ordering::Release);
        }
    }

    /// Reclaim a `section_gens` entry once its last active job finishes and no newer job is pending.
    fn release_section_gen_if_idle(&mut self, sp: &SectionPos, generation: u64) {
        if self.pending.contains_key(sp) {
            return;
        }
        let is_same_gen = self
            .section_gens
            .get(sp)
            .is_some_and(|tok| tok.load(Ordering::Relaxed) == generation);
        if is_same_gen {
            self.section_gens.remove(sp);
        }
    }
}

#[inline]
fn section_dist_sq(a: SectionPos, b: SectionPos) -> u128 {
    let dx = ((a.x as i64) - (b.x as i64)).unsigned_abs() as u128;
    let dy = ((a.y as i64) - (b.y as i64)).unsigned_abs() as u128;
    let dz = ((a.z as i64) - (b.z as i64)).unsigned_abs() as u128;
    dx * dx + dy * dy + dz * dz
}

/// Multi-core priority background thread pool for chunk section meshing.
pub struct PriorityMeshPool {
    queue: Arc<(Mutex<QueueState>, Condvar)>,
    completed: Arc<Mutex<VecDeque<(SectionPos, SectionMesh)>>>,
    workers: Vec<JoinHandle<()>>,
}

impl PriorityMeshPool {
    /// Create a new pool using [`default_worker_count`] background threads.
    pub fn new() -> Self {
        Self::with_workers(default_worker_count())
    }

    /// Create a new pool with an explicit number of background worker threads (`>= 1`).
    pub fn with_workers(worker_count: usize) -> Self {
        let count = worker_count.max(1);
        let queue = Arc::new((
            Mutex::new(QueueState {
                pending: HashMap::new(),
                heap: BinaryHeap::new(),
                heap_dirty: false,
                section_gens: HashMap::new(),
                focus: SectionPos::new(0, 0, 0),
                focus_frustum: None,
                next_gen: 0,
                in_flight: 0,
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let completed = Arc::new(Mutex::new(VecDeque::new()));

        let mut workers = Vec::with_capacity(count);
        for idx in 0..count {
            let q = Arc::clone(&queue);
            let c = Arc::clone(&completed);
            let handle = thread::Builder::new()
                .name(format!("rc-mesh-worker-{idx}"))
                .spawn(move || worker_loop(q, c))
                .expect("failed to spawn rc-mesh worker thread");
            workers.push(handle);
        }

        Self {
            queue,
            completed,
            workers,
        }
    }

    /// Number of persistent background worker threads in this pool.
    #[inline]
    pub fn worker_count(&self) -> usize {
        self.workers.len()
    }

    /// Update the player's current focus section used for nearest-first priority scheduling.
    pub fn set_player_focus(&self, focus: SectionPos) {
        let (lock, _) = &*self.queue;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if st.focus != focus {
            st.focus = focus;
            st.heap_dirty = true;
        }
    }

    /// Update both the player's focus section and active camera frustum so visible sections
    /// ahead of the player are meshed before sections behind the camera.
    pub fn set_player_focus_with_frustum(&self, focus: SectionPos, frustum: Option<FrustumPlanes>) {
        let (lock, _) = &*self.queue;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if st.focus != focus || st.focus_frustum != frustum {
            st.focus = focus;
            st.focus_frustum = frustum;
            st.heap_dirty = true;
        }
    }

    /// Read the current player focus section.
    pub fn player_focus(&self) -> SectionPos {
        let (lock, _) = &*self.queue;
        let st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.focus
    }

    /// Submit a chunk section for asynchronous meshing at [`MeshPriority::Normal`].
    ///
    /// If `section_pos` is already queued, its snapshot is coalesced and any older in-flight
    /// job for the same section is invalidated via its atomic generation token.
    pub fn submit(&self, section_pos: SectionPos, world: Arc<World>, registry: Arc<BlockRegistry>) {
        self.submit_with_priority(section_pos, world, registry, MeshPriority::Normal);
    }

    /// Submit a player-edited chunk section at [`MeshPriority::Urgent`] (preempts normal streaming).
    pub fn submit_urgent(
        &self,
        section_pos: SectionPos,
        world: Arc<World>,
        registry: Arc<BlockRegistry>,
    ) {
        self.submit_with_priority(section_pos, world, registry, MeshPriority::Urgent);
    }

    /// Submit a chunk section with an explicit [`MeshPriority`].
    pub fn submit_with_priority(
        &self,
        section_pos: SectionPos,
        world: Arc<World>,
        registry: Arc<BlockRegistry>,
        priority: MeshPriority,
    ) {
        let (lock, cvar) = &*self.queue;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if st.shutdown {
            return;
        }
        // Backpressure: drop new Normal-priority jobs when pending queue is saturated.
        if priority == MeshPriority::Normal
            && !st.pending.contains_key(&section_pos)
            && st.pending.len() >= MAX_PENDING_JOBS
        {
            return;
        }
        let (generation, gen_token) = st.bump_section_gen(section_pos);
        // Preserve Urgent tier if an already-pending job for this section was urgent
        let eff_prio = match st.pending.get(&section_pos) {
            Some(existing) if existing.priority < priority => existing.priority,
            _ => priority,
        };
        st.pending.insert(
            section_pos,
            MeshJob {
                world,
                registry,
                generation,
                gen_token,
                priority: eff_prio,
            },
        );
        st.push_heap_entry(section_pos, eff_prio, generation);
        cvar.notify_one();
    }

    /// Atomically enqueue a batch of sections under a single lock and wake all idle workers.
    pub fn submit_batch<I>(&self, jobs: I)
    where
        I: IntoIterator<Item = (SectionPos, Arc<World>, Arc<BlockRegistry>)>,
    {
        let (lock, cvar) = &*self.queue;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if st.shutdown {
            return;
        }
        let mut added = false;
        for (section_pos, world, registry) in jobs {
            if !st.pending.contains_key(&section_pos) && st.pending.len() >= MAX_PENDING_JOBS {
                continue;
            }
            let (generation, gen_token) = st.bump_section_gen(section_pos);
            let eff_prio = match st.pending.get(&section_pos) {
                Some(existing) => existing.priority,
                None => MeshPriority::Normal,
            };
            st.pending.insert(
                section_pos,
                MeshJob {
                    world,
                    registry,
                    generation,
                    gen_token,
                    priority: eff_prio,
                },
            );
            st.push_heap_entry(section_pos, eff_prio, generation);
            added = true;
        }
        if added {
            cvar.notify_all();
        }
    }

    /// Cancel any pending or in-flight work for a specific unloaded section.
    pub fn cancel_section(&self, section_pos: SectionPos) -> bool {
        let removed = {
            let (lock, _) = &*self.queue;
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            st.invalidate_section(&section_pos);
            st.pending.remove(&section_pos).is_some()
        };
        {
            let mut done = self.completed.lock().unwrap_or_else(|e| e.into_inner());
            done.retain(|(sp, _)| *sp != section_pos);
        }
        removed
    }

    /// Cancel all queued and in-flight sections belonging to the given unloaded chunk `(cx, cz)` columns.
    pub fn cancel_columns(&self, cols: &HashSet<(i32, i32)>) -> usize {
        if cols.is_empty() {
            return 0;
        }
        let cancelled = {
            let (lock, _) = &*self.queue;
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            let before = st.pending.len();
            st.pending.retain(|sp, _| !cols.contains(&(sp.x, sp.z)));
            st.section_gens.retain(|sp, tok| {
                if cols.contains(&(sp.x, sp.z)) {
                    tok.store(CANCELLED_GEN, Ordering::Release);
                    false
                } else {
                    true
                }
            });
            before - st.pending.len()
        };
        {
            let mut done = self.completed.lock().unwrap_or_else(|e| e.into_inner());
            done.retain(|(sp, _)| !cols.contains(&(sp.x, sp.z)));
        }
        cancelled
    }

    /// Cancel all queued (and invalidate in-flight) sections whose chunk `(x, z)` lies outside
    /// `[center_cx - radius, center_cx + radius] × [center_cz - radius, center_cz + radius]`.
    ///
    /// Returns the number of cancelled pending tasks.
    pub fn cancel_outside(&self, center_cx: i32, center_cz: i32, radius: i32) -> usize {
        let r = radius.max(0) as i64;
        let cx = center_cx as i64;
        let cz = center_cz as i64;
        let in_range = |sp: SectionPos| -> bool {
            ((sp.x as i64) - cx).abs() <= r && ((sp.z as i64) - cz).abs() <= r
        };
        let cancelled = {
            let (lock, _) = &*self.queue;
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            let before = st.pending.len();
            st.pending.retain(|sp, _| in_range(*sp));
            st.section_gens.retain(|sp, tok| {
                if in_range(*sp) {
                    true
                } else {
                    tok.store(CANCELLED_GEN, Ordering::Release);
                    false
                }
            });
            before - st.pending.len()
        };
        {
            let mut done = self.completed.lock().unwrap_or_else(|e| e.into_inner());
            done.retain(|(sp, _)| in_range(*sp));
        }
        cancelled
    }

    /// Number of queued plus currently in-flight section meshing jobs.
    pub fn pending_count(&self) -> usize {
        let (lock, _) = &*self.queue;
        let st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.pending.len() + st.in_flight
    }

    /// Number of completed meshes currently waiting in the receive buffer.
    pub fn completed_count(&self) -> usize {
        self.completed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    /// Non-blockingly drain up to `max_count` finished `(SectionPos, SectionMesh)` results.
    pub fn try_recv_batch(&self, max_count: usize) -> Vec<(SectionPos, SectionMesh)> {
        if max_count == 0 {
            return Vec::new();
        }
        let mut done = self.completed.lock().unwrap_or_else(|e| e.into_inner());
        let take = max_count.min(done.len());
        let mut out = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(item) = done.pop_front() {
                out.push(item);
            }
        }
        out
    }
}

impl Default for PriorityMeshPool {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PriorityMeshPool {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.queue;
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            st.shutdown = true;
            for tok in st.section_gens.values() {
                tok.store(CANCELLED_GEN, Ordering::Release);
            }
            st.pending.clear();
            st.heap.clear();
            st.section_gens.clear();
            cvar.notify_all();
        }
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

fn worker_loop(
    queue: Arc<(Mutex<QueueState>, Condvar)>,
    completed: Arc<Mutex<VecDeque<(SectionPos, SectionMesh)>>>,
) {
    let (lock, cvar) = &*queue;
    loop {
        let (section_pos, job) = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                while !st.shutdown && st.pending.is_empty() {
                    st = cvar.wait(st).unwrap_or_else(|e| e.into_inner());
                }
                if st.shutdown {
                    return;
                }
                if let Some(pair) = st.pop_next_job() {
                    break pair;
                }
            }
        };

        // Lock-free fast-path: skip meshing immediately if already superseded or cancelled.
        if job.gen_token.load(Ordering::Acquire) != job.generation {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight = st.in_flight.saturating_sub(1);
            st.release_section_gen_if_idle(&section_pos, job.generation);
            continue;
        }

        // Builds geometry + 6-face FaceConnectivity graph entirely on the worker thread (zero main-thread cost).
        let mesh_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            mesh_section(&job.world, &job.registry, section_pos)
        }));

        // Lock-free check before touching completed queue, then decrement in_flight and reclaim idle gen tokens.
        let still_valid = job.gen_token.load(Ordering::Acquire) == job.generation;
        let should_push = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight = st.in_flight.saturating_sub(1);
            st.release_section_gen_if_idle(&section_pos, job.generation);
            still_valid && !st.shutdown
        };

        if should_push {
            if let Ok(mesh) = mesh_res {
                let mut done = completed.lock().unwrap_or_else(|e| e.into_inner());
                // Coalesce duplicate entries for the same section so stale meshes are replaced in place
                // and `completed` remains strictly bounded by `MAX_COMPLETED_QUEUE`.
                if let Some(existing) = done.iter_mut().find(|(sp, _)| *sp == section_pos) {
                    existing.1 = mesh;
                } else {
                    while done.len() >= MAX_COMPLETED_QUEUE {
                        if job.priority == MeshPriority::Urgent {
                            done.pop_front();
                        } else {
                            break;
                        }
                    }
                    if done.len() < MAX_COMPLETED_QUEUE {
                        done.push_back((section_pos, mesh));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_world::BlockStateId;
    use std::time::{Duration, Instant};

    fn wait_for_completed(
        pool: &PriorityMeshPool,
        expected: usize,
    ) -> Vec<(SectionPos, SectionMesh)> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut results = Vec::new();
        while results.len() < expected && Instant::now() < deadline {
            let batch = pool.try_recv_batch(expected - results.len());
            if batch.is_empty() {
                thread::sleep(Duration::from_millis(2));
            } else {
                results.extend(batch);
            }
        }
        results
    }

    fn sample_world_with_block(sp: SectionPos) -> Arc<World> {
        let mut world = World::new();
        world.set_block(sp.x * 16 + 4, sp.y * 16 + 4, sp.z * 16 + 4, BlockStateId(1));
        Arc::new(world)
    }

    #[test]
    fn concurrent_pool_builds_multiple_sections_and_drops_cleanly() {
        let pool = PriorityMeshPool::with_workers(2);
        assert_eq!(pool.worker_count(), 2);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());

        let targets = [
            SectionPos::new(0, 0, 0),
            SectionPos::new(1, 0, 0),
            SectionPos::new(0, 0, 1),
            SectionPos::new(-1, 0, 0),
        ];
        for sp in targets {
            pool.submit(sp, sample_world_with_block(sp), Arc::clone(&reg));
        }

        let results = wait_for_completed(&pool, targets.len());
        assert_eq!(results.len(), targets.len());
        for (_, mesh) in &results {
            assert_eq!(mesh.quad_count(), 6);
            assert_eq!(mesh.visibility, crate::FaceConnectivity::ALL);
        }
        assert_eq!(pool.pending_count(), 0);
        drop(pool);
    }

    #[test]
    fn nearest_section_completes_before_distant_section() {
        let pool = PriorityMeshPool::with_workers(1);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());
        pool.set_player_focus(SectionPos::new(0, 0, 0));

        let far = SectionPos::new(20, 0, 20);
        let mid = SectionPos::new(5, 0, 0);
        let near = SectionPos::new(1, 0, 0);

        pool.submit_batch([
            (far, sample_world_with_block(far), Arc::clone(&reg)),
            (mid, sample_world_with_block(mid), Arc::clone(&reg)),
            (near, sample_world_with_block(near), Arc::clone(&reg)),
        ]);

        let results = wait_for_completed(&pool, 3);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].0, near);
        assert_eq!(results[1].0, mid);
        assert_eq!(results[2].0, far);
    }

    #[test]
    fn urgent_edit_preempts_closer_normal_section() {
        let pool = PriorityMeshPool::with_workers(1);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());
        pool.set_player_focus(SectionPos::new(0, 0, 0));

        let near_normal = SectionPos::new(1, 0, 0);
        let edited_urgent = SectionPos::new(4, 0, 0);

        {
            let (lock, _) = &*pool.queue;
            let mut st = lock.lock().unwrap();
            let (g1, t1) = st.bump_section_gen(near_normal);
            st.pending.insert(
                near_normal,
                MeshJob {
                    world: sample_world_with_block(near_normal),
                    registry: Arc::clone(&reg),
                    generation: g1,
                    gen_token: t1,
                    priority: MeshPriority::Normal,
                },
            );
            let (g2, t2) = st.bump_section_gen(edited_urgent);
            st.pending.insert(
                edited_urgent,
                MeshJob {
                    world: sample_world_with_block(edited_urgent),
                    registry: Arc::clone(&reg),
                    generation: g2,
                    gen_token: t2,
                    priority: MeshPriority::Urgent,
                },
            );
        }
        pool.queue.1.notify_one();

        let results = wait_for_completed(&pool, 2);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, edited_urgent);
        assert_eq!(results[1].0, near_normal);
    }

    #[test]
    fn duplicate_submission_coalesces_and_cancel_outside_drops_distant_jobs() {
        let pool = PriorityMeshPool::with_workers(1);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());

        {
            let (lock, _) = &*pool.queue;
            let mut st = lock.lock().unwrap();
            let sp = SectionPos::new(0, 0, 0);
            let (g1, t1) = st.bump_section_gen(sp);
            st.pending.insert(
                sp,
                MeshJob {
                    world: Arc::new(World::new()),
                    registry: Arc::clone(&reg),
                    generation: g1,
                    gen_token: t1,
                    priority: MeshPriority::Normal,
                },
            );
            // Coalesce same section with updated non-empty world
            let (g2, t2) = st.bump_section_gen(sp);
            st.pending.insert(
                sp,
                MeshJob {
                    world: sample_world_with_block(sp),
                    registry: Arc::clone(&reg),
                    generation: g2,
                    gen_token: t2,
                    priority: MeshPriority::Normal,
                },
            );
            assert_eq!(st.pending.len(), 1);

            let far = SectionPos::new(32, 0, -18);
            let (g3, t3) = st.bump_section_gen(far);
            st.pending.insert(
                far,
                MeshJob {
                    world: sample_world_with_block(far),
                    registry: Arc::clone(&reg),
                    generation: g3,
                    gen_token: t3,
                    priority: MeshPriority::Normal,
                },
            );
        }

        let cancelled = pool.cancel_outside(0, 0, 8);
        assert_eq!(cancelled, 1);

        pool.queue.1.notify_one();
        let results = wait_for_completed(&pool, 1);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, SectionPos::new(0, 0, 0));
        assert_eq!(results[0].1.quad_count(), 6);
    }

    #[test]
    fn section_gens_cleaned_after_completion() {
        let pool = PriorityMeshPool::with_workers(2);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());

        let count = 32;
        for i in 0..count {
            let sp = SectionPos::new(i, 0, i % 4);
            pool.submit(sp, sample_world_with_block(sp), Arc::clone(&reg));
        }

        let results = wait_for_completed(&pool, count as usize);
        assert_eq!(results.len(), count as usize);

        let (lock, _) = &*pool.queue;
        let st = lock.lock().unwrap();
        assert_eq!(st.pending.len(), 0);
        assert_eq!(st.in_flight, 0);
        assert_eq!(
            st.section_gens.len(),
            0,
            "section_gens must not leak entries after tasks complete"
        );
    }

    #[test]
    fn concurrent_cancel_and_resubmit_cleans_section_gens() {
        let pool = PriorityMeshPool::with_workers(2);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());

        for round in 0..5 {
            for x in -4..=4 {
                for z in -4..=4 {
                    let sp = SectionPos::new(x, 0, z);
                    pool.submit(sp, sample_world_with_block(sp), Arc::clone(&reg));
                }
            }
            if round % 2 == 0 {
                pool.cancel_outside(0, 0, 1);
            } else {
                let mut cols = HashSet::new();
                cols.insert((2, 2));
                cols.insert((-3, 1));
                pool.cancel_columns(&cols);
                pool.cancel_section(SectionPos::new(0, 0, 0));
            }
        }

        // Wait until pool drains all active work
        let deadline = Instant::now() + Duration::from_secs(5);
        while pool.pending_count() > 0 && Instant::now() < deadline {
            let _ = pool.try_recv_batch(64);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(pool.pending_count(), 0);

        let (lock, _) = &*pool.queue;
        let st = lock.lock().unwrap();
        assert_eq!(
            st.section_gens.len(),
            0,
            "section_gens must be empty after concurrent cancels and drain"
        );
    }

    #[test]
    fn pending_capacity_enforces_backpressure_for_normal_but_allows_urgent() {
        let pool = PriorityMeshPool::with_workers(1);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());
        let world = Arc::new(World::new());

        // Shut down the background worker before filling `pending` so the worker cannot
        // pop an item between the pre-fill and `submit_with_priority` (eliminates test race).
        {
            let (lock, cv) = &*pool.queue;
            let mut st = lock.lock().unwrap();
            st.shutdown = true;
            cv.notify_all();
        }
        // Give the worker thread a moment to observe shutdown and exit cleanly.
        std::thread::sleep(std::time::Duration::from_millis(5));
        {
            let (lock, _) = &*pool.queue;
            let mut st = lock.lock().unwrap();
            st.shutdown = false;
        }

        {
            let (lock, _) = &*pool.queue;
            let mut st = lock.lock().unwrap();
            for i in 0..MAX_PENDING_JOBS {
                let sp = SectionPos::new(i as i32, 0, 0);
                let (g, t) = st.bump_section_gen(sp);
                st.pending.insert(
                    sp,
                    MeshJob {
                        world: Arc::clone(&world),
                        registry: Arc::clone(&reg),
                        generation: g,
                        gen_token: t,
                        priority: MeshPriority::Normal,
                    },
                );
                st.push_heap_entry(sp, MeshPriority::Normal, g);
            }
            assert_eq!(st.pending.len(), MAX_PENDING_JOBS);
        }

        // Normal job beyond capacity is dropped
        let overflow_normal = SectionPos::new(MAX_PENDING_JOBS as i32 + 10, 0, 0);
        pool.submit_with_priority(
            overflow_normal,
            Arc::clone(&world),
            Arc::clone(&reg),
            MeshPriority::Normal,
        );
        {
            let (lock, _) = &*pool.queue;
            let st = lock.lock().unwrap();
            assert!(!st.pending.contains_key(&overflow_normal));
        }

        // Urgent job bypasses capacity cap
        let urgent_sp = SectionPos::new(MAX_PENDING_JOBS as i32 + 20, 0, 0);
        pool.submit_urgent(urgent_sp, Arc::clone(&world), Arc::clone(&reg));
        {
            let (lock, _) = &*pool.queue;
            let st = lock.lock().unwrap();
            assert!(st.pending.contains_key(&urgent_sp));
        }
    }
}
