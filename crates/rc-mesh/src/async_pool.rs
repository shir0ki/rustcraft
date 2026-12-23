//! Multi-core priority asynchronous chunk section meshing thread pool (`PriorityMeshPool`).
//!
//! Features:
//! - Persistent background worker threads (`(available_parallelism - 1).clamp(2, 4)` by default)
//! - Player-distance priority scheduling (`set_player_focus`) so nearby sections mesh first
//! - Automatic task coalescing (re-submitting a pending `SectionPos` replaces the stale snapshot)
//! - Out-of-range cancellation (`cancel_outside`) to drop obsolete work during fast movement
//! - Frame-budgeted batch draining (`try_recv_batch`) and clean `Drop` shutdown with zero orphan threads

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use rc_world::{BlockRegistry, SectionPos, World};

use crate::{SectionMesh, mesh_section};

/// Recommended default worker thread count: `(available_parallelism - 1).clamp(2, 4)`.
pub fn default_worker_count() -> usize {
    thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1))
        .unwrap_or(2)
        .clamp(2, 4)
}

struct MeshJob {
    world: Arc<World>,
    registry: Arc<BlockRegistry>,
    seq: u64,
}

struct QueueState {
    pending: HashMap<SectionPos, MeshJob>,
    latest_seq: HashMap<SectionPos, u64>,
    focus: SectionPos,
    next_seq: u64,
    in_flight: usize,
    shutdown: bool,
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
                latest_seq: HashMap::new(),
                focus: SectionPos::new(0, 0, 0),
                next_seq: 0,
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
        st.focus = focus;
    }

    /// Read the current player focus section.
    pub fn player_focus(&self) -> SectionPos {
        let (lock, _) = &*self.queue;
        let st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.focus
    }

    /// Submit a chunk section for asynchronous meshing.
    ///
    /// If `section_pos` is already queued and not yet picked up by a worker, its snapshot
    /// is atomically replaced (coalesced) without duplicating work.
    pub fn submit(
        &self,
        section_pos: SectionPos,
        world: Arc<World>,
        registry: Arc<BlockRegistry>,
    ) {
        let (lock, cvar) = &*self.queue;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if st.shutdown {
            return;
        }
        let seq = st.next_seq;
        st.next_seq = st.next_seq.wrapping_add(1);
        st.latest_seq.insert(section_pos, seq);
        st.pending.insert(
            section_pos,
            MeshJob {
                world,
                registry,
                seq,
            },
        );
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
            let seq = st.next_seq;
            st.next_seq = st.next_seq.wrapping_add(1);
            st.latest_seq.insert(section_pos, seq);
            st.pending.insert(
                section_pos,
                MeshJob {
                    world,
                    registry,
                    seq,
                },
            );
            added = true;
        }
        if added {
            cvar.notify_all();
        }
    }

    /// Cancel all queued (not-yet-started) sections whose chunk `(x, z)` lies outside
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
            st.latest_seq.retain(|sp, _| in_range(*sp));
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
            st.pending.clear();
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
            while !st.shutdown && st.pending.is_empty() {
                st = cvar.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            if st.shutdown {
                return;
            }
            let focus = st.focus;
            let best_pos = *st
                .pending
                .iter()
                .min_by_key(|(sp, job)| (section_dist_sq(**sp, focus), job.seq))
                .expect("non-empty pending map")
                .0;
            let job = st.pending.remove(&best_pos).expect("selected key exists");
            st.in_flight += 1;
            (best_pos, job)
        };

        let mesh_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            mesh_section(&job.world, &job.registry, section_pos)
        }));

        let is_current = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight = st.in_flight.saturating_sub(1);
            !st.shutdown && st.latest_seq.get(&section_pos) == Some(&job.seq)
        };

        if is_current {
            if let Ok(mesh) = mesh_res {
                let mut done = completed.lock().unwrap_or_else(|e| e.into_inner());
                done.push_back((section_pos, mesh));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_world::BlockStateId;
    use std::time::{Duration, Instant};

    fn wait_for_completed(pool: &PriorityMeshPool, expected: usize) -> Vec<(SectionPos, SectionMesh)> {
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
        }
        assert_eq!(pool.pending_count(), 0);
        drop(pool);
    }

    #[test]
    fn nearest_section_completes_before_distant_section() {
        // Single worker ensures strictly deterministic pop order from atomic submit_batch
        let pool = PriorityMeshPool::with_workers(1);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());
        pool.set_player_focus(SectionPos::new(0, 0, 0));

        let far = SectionPos::new(20, 0, 20);
        let mid = SectionPos::new(5, 0, 0);
        let near = SectionPos::new(1, 0, 0);

        // Enqueue far first, near last — priority queue must still pop near -> mid -> far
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
    fn duplicate_submission_coalesces_and_cancel_outside_drops_distant_jobs() {
        let pool = PriorityMeshPool::with_workers(1);
        let reg = Arc::new(BlockRegistry::bootstrap_vanilla_subset());

        // Lock queue directly to verify coalescing + cancel_outside deterministically before worker pops
        {
            let (lock, _) = &*pool.queue;
            let mut st = lock.lock().unwrap();
            let sp = SectionPos::new(0, 0, 0);
            st.pending.insert(
                sp,
                MeshJob {
                    world: Arc::new(World::new()),
                    registry: Arc::clone(&reg),
                    seq: 1,
                },
            );
            // Coalesce same section with updated non-empty world
            st.latest_seq.insert(sp, 2);
            st.pending.insert(
                sp,
                MeshJob {
                    world: sample_world_with_block(sp),
                    registry: Arc::clone(&reg),
                    seq: 2,
                },
            );
            assert_eq!(st.pending.len(), 1);

            let far = SectionPos::new(32, 0, -18);
            st.pending.insert(
                far,
                MeshJob {
                    world: sample_world_with_block(far),
                    registry: Arc::clone(&reg),
                    seq: 3,
                },
            );
        }

        let cancelled = pool.cancel_outside(0, 0, 8);
        assert_eq!(cancelled, 1);

        // Wake worker to process the single remaining coalesced section
        pool.queue.1.notify_one();
        let results = wait_for_completed(&pool, 1);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, SectionPos::new(0, 0, 0));
        // Must reflect the second (coalesced) non-empty world snapshot
        assert_eq!(results[0].1.quad_count(), 6);
    }
}
