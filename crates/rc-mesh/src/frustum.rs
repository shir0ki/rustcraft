//! Zero-dependency Gribb-Hartmann view-frustum culling (`FrustumPlanes`) for `wgpu` `[0, 1]`
//! NDC depth and section front-to-back / back-to-front draw batch sorting.

use std::collections::VecDeque;

use rc_world::{SECTION_SIZE, SECTION_VOLUME, SectionPos};

/// Small AABB expansion (in blocks) applied to 16×16×16 section frustum checks
/// to prevent boundary popping on grazing camera angles.
pub const SECTION_FRUSTUM_PADDING: f32 = 0.25;

/// Normalized 6-plane camera view frustum (`Left, Right, Bottom, Top, Near, Far`)
/// extracted from a column-major `[[f32; 4]; 4]` `view_proj` matrix in `wgpu` `[0, 1]` Z-NDC.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FrustumPlanes {
    /// Plane equations `[a, b, c, d]` where `a*x + b*y + c*z + d >= 0` is inside.
    pub planes: [[f32; 4]; 6],
    /// False if the input matrix contained `NaN`/infinity or degenerate planes (never culls).
    pub valid: bool,
}

impl FrustumPlanes {
    /// Extract and normalize the 6 frustum planes from a column-major `view_proj` matrix
    /// (`m[col][row]`) using the Gribb-Hartmann method for `wgpu` NDC (`x,y ∈ [-1,1]`, `z ∈ [0,1]`).
    pub fn from_view_proj(m: [[f32; 4]; 4]) -> Self {
        for col in &m {
            if !col.iter().all(|v| v.is_finite()) {
                return Self::always_visible();
            }
        }

        let row0 = [m[0][0], m[1][0], m[2][0], m[3][0]];
        let row1 = [m[0][1], m[1][1], m[2][1], m[3][1]];
        let row2 = [m[0][2], m[1][2], m[2][2], m[3][2]];
        let row3 = [m[0][3], m[1][3], m[2][3], m[3][3]];

        let raw = [
            // Left:   row3 + row0 >= 0
            add4(row3, row0),
            // Right:  row3 - row0 >= 0
            sub4(row3, row0),
            // Bottom: row3 + row1 >= 0
            add4(row3, row1),
            // Top:    row3 - row1 >= 0
            sub4(row3, row1),
            // Near:   row2 >= 0  (wgpu NDC z in [0, 1])
            row2,
            // Far:    row3 - row2 >= 0
            sub4(row3, row2),
        ];

        let mut planes = [[0.0f32; 4]; 6];
        for (i, p) in raw.iter().enumerate() {
            let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            if !len.is_finite() || len <= 1e-6 {
                return Self::always_visible();
            }
            let inv = len.recip();
            planes[i] = [p[0] * inv, p[1] * inv, p[2] * inv, p[3] * inv];
        }

        Self {
            planes,
            valid: true,
        }
    }

    /// Fallback frustum that conservatively treats every AABB as visible.
    #[inline]
    pub const fn always_visible() -> Self {
        Self {
            planes: [[0.0; 4]; 6],
            valid: false,
        }
    }

    /// Fast p-vertex test for whether an axis-aligned bounding box `[min, max]` intersects
    /// or lies inside the view frustum.
    ///
    /// Conservatively returns `true` when the frustum is degenerate or `min`/`max` is non-finite.
    #[inline]
    pub fn intersects_aabb(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        if !self.valid {
            return true;
        }
        if !min.iter().all(|v| v.is_finite()) || !max.iter().all(|v| v.is_finite()) {
            return true;
        }

        let lo = [min[0].min(max[0]), min[1].min(max[1]), min[2].min(max[2])];
        let hi = [min[0].max(max[0]), min[1].max(max[1]), min[2].max(max[2])];

        for &[a, b, c, d] in &self.planes {
            let px = if a >= 0.0 { hi[0] } else { lo[0] };
            let py = if b >= 0.0 { hi[1] } else { lo[1] };
            let pz = if c >= 0.0 { hi[2] } else { lo[2] };
            if a * px + b * py + c * pz + d < 0.0 {
                return false;
            }
        }
        true
    }

    /// Test whether a 16×16×16 chunk section intersects the frustum (with default boundary padding).
    #[inline]
    pub fn intersects_section(&self, sp: SectionPos) -> bool {
        self.intersects_section_padded(sp, SECTION_FRUSTUM_PADDING)
    }

    /// Test whether a 16×16×16 chunk section intersects the frustum with custom AABB `padding`.
    #[inline]
    pub fn intersects_section_padded(&self, sp: SectionPos, padding: f32) -> bool {
        let pad = if padding.is_finite() {
            padding.max(0.0)
        } else {
            SECTION_FRUSTUM_PADDING
        };
        let s = SECTION_SIZE as f64;
        let pad64 = pad as f64;
        let min = [
            (sp.x as f64 * s - pad64) as f32,
            (sp.y as f64 * s - pad64) as f32,
            (sp.z as f64 * s - pad64) as f32,
        ];
        let max = [
            ((sp.x as f64 + 1.0) * s + pad64) as f32,
            ((sp.y as f64 + 1.0) * s + pad64) as f32,
            ((sp.z as f64 + 1.0) * s + pad64) as f32,
        ];
        self.intersects_aabb(min, max)
    }

    /// Test whether a bounding sphere `(center, radius)` intersects or lies inside the view frustum.
    ///
    /// Conservatively returns `true` when the frustum is degenerate or inputs are non-finite.
    #[inline]
    pub fn intersects_sphere(&self, center: [f32; 3], radius: f32) -> bool {
        if !self.valid || !radius.is_finite() || !center.iter().all(|v| v.is_finite()) {
            return true;
        }
        let [cx, cy, cz] = center;
        let r = radius.max(0.0);
        for &[a, b, c, d] in &self.planes {
            if a * cx + b * cy + c * cz + d < -r {
                return false;
            }
        }
        true
    }
}

#[inline]
fn add4(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}

#[inline]
fn sub4(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]]
}

#[inline]
fn section_center_dist_sq(sp: SectionPos, cam_pos: [f32; 3]) -> f64 {
    let s = SECTION_SIZE as f64;
    let half = s * 0.5;
    let cx = sp.x as f64 * s + half;
    let cy = sp.y as f64 * s + half;
    let cz = sp.z as f64 * s + half;
    let dx = cx - cam_pos[0] as f64;
    let dy = cy - cam_pos[1] as f64;
    let dz = cz - cam_pos[2] as f64;
    dx * dx + dy * dy + dz * dz
}

/// Sort opaque chunk sections **front-to-back** (nearest first) to maximize early-Z rejection
/// and minimize GPU fragment overdraw.
pub fn sort_opaque_front_to_back(sections: &mut [SectionPos], cam_pos: [f32; 3]) {
    if sections.len() <= 1 || !cam_pos.iter().all(|v| v.is_finite()) {
        return;
    }
    sections.sort_unstable_by(|a, b| {
        let da = section_center_dist_sq(*a, cam_pos);
        let db = section_center_dist_sq(*b, cam_pos);
        da.total_cmp(&db)
    });
}

/// Sort translucent/water chunk sections **back-to-front** (farthest first) for correct
/// alpha blending order.
pub fn sort_translucent_back_to_front(sections: &mut [SectionPos], cam_pos: [f32; 3]) {
    if sections.len() <= 1 || !cam_pos.iter().all(|v| v.is_finite()) {
        return;
    }
    sections.sort_unstable_by(|a, b| {
        let da = section_center_dist_sq(*a, cam_pos);
        let db = section_center_dist_sq(*b, cam_pos);
        db.total_cmp(&da)
    });
}

/// Six cardinal face indices matching `rc_mesh::FACES`:
/// `0 = +X`, `1 = -X`, `2 = +Y`, `3 = -Y`, `4 = +Z`, `5 = -Z`.
pub const FACE_POS_X: u8 = 0;
pub const FACE_NEG_X: u8 = 1;
pub const FACE_POS_Y: u8 = 2;
pub const FACE_NEG_Y: u8 = 3;
pub const FACE_POS_Z: u8 = 4;
pub const FACE_NEG_Z: u8 = 5;

/// Section-grid neighbor offsets corresponding to face indices `0..=5`.
pub const FACE_OFFSETS: [(i32, i32, i32); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, 1),
    (0, 0, -1),
];

/// Return the opposite face index (`+X <-> -X`, `+Y <-> -Y`, `+Z <-> -Z`).
#[inline]
pub const fn opposite_face(face: u8) -> u8 {
    face ^ 1
}

/// Bitmask lookup for the 15 unordered face pairs `(a, b)` with `0 <= a < b < 6`.
const PAIR_BIT_MASK: [[u16; 6]; 6] = [
    [0, 1 << 0, 1 << 1, 1 << 2, 1 << 3, 1 << 4],
    [1 << 0, 0, 1 << 5, 1 << 6, 1 << 7, 1 << 8],
    [1 << 1, 1 << 5, 0, 1 << 9, 1 << 10, 1 << 11],
    [1 << 2, 1 << 6, 1 << 9, 0, 1 << 12, 1 << 13],
    [1 << 3, 1 << 7, 1 << 10, 1 << 12, 0, 1 << 14],
    [1 << 4, 1 << 8, 1 << 11, 1 << 13, 1 << 14, 0],
];

/// Compact 6-face light/visibility connectivity graph for a 16×16×16 chunk section.
///
/// Packs all 15 unordered face pairs `(face_a, face_b)` (`0..=5` = `+X, -X, +Y, -Y, +Z, -Z`)
/// into the low 15 bits of a `u16`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct FaceConnectivity(pub u16);

impl Default for FaceConnectivity {
    #[inline]
    fn default() -> Self {
        Self::ALL
    }
}

impl FaceConnectivity {
    /// All 15 face pairs are mutually visible (empty/air section).
    pub const ALL: Self = Self(0x7FFF);
    /// No two distinct faces can see each other (solid/sealed section).
    pub const NONE: Self = Self(0x0000);

    /// True if light/vision entering through `face_a` can exit through `face_b`.
    #[inline]
    pub const fn is_connected(self, face_a: u8, face_b: u8) -> bool {
        if face_a == face_b {
            return true;
        }
        if face_a >= 6 || face_b >= 6 {
            return false;
        }
        (self.0 & PAIR_BIT_MASK[face_a as usize][face_b as usize]) != 0
    }

    /// Mark unordered face pair `(face_a, face_b)` as connected.
    #[inline]
    pub fn set_connected(&mut self, face_a: u8, face_b: u8) {
        if face_a < 6 && face_b < 6 && face_a != face_b {
            self.0 |= PAIR_BIT_MASK[face_a as usize][face_b as usize];
        }
    }

    /// Connect every distinct pair of faces whose bit is set in `face_mask` (bits `0..6`).
    #[inline]
    pub fn connect_face_mask(&mut self, face_mask: u8) {
        let mut m = face_mask & 0x3F;
        while m != 0 {
            let a = m.trailing_zeros() as u8;
            m &= m - 1;
            let mut rest = m;
            while rest != 0 {
                let b = rest.trailing_zeros() as u8;
                rest &= rest - 1;
                self.0 |= PAIR_BIT_MASK[a as usize][b as usize];
            }
        }
    }

    /// Compute 6-face connectivity from a flat 16×16×16 opacity grid indexed `(y << 8) | (z << 4) | x`.
    ///
    /// Uses O(1) fast paths for all-transparent and fully-opaque/sealed sections, and a
    /// zero-heap-allocation 512-byte stack bitset (`[u64; 64]`) flood-fill for mixed sections.
    pub fn compute_from_opaque_grid(opaque: &[bool; SECTION_VOLUME]) -> Self {
        let mut opaque_count = 0usize;
        for &is_op in opaque.iter() {
            opaque_count += is_op as usize;
        }
        if opaque_count == 0 {
            return Self::ALL;
        }
        if opaque_count == SECTION_VOLUME {
            return Self::NONE;
        }

        // Fast boundary check: if fewer than 2 outer faces contain any non-opaque cell,
        // no two distinct outer faces can be connected.
        let mut open_faces = 0u8;
        for a in 0..SECTION_SIZE {
            for b in 0..SECTION_SIZE {
                // +X (x=15), -X (x=0)
                if !opaque[(a << 8) | (b << 4) | 15] {
                    open_faces |= 1 << FACE_POS_X;
                }
                if !opaque[(a << 8) | (b << 4)] {
                    open_faces |= 1 << FACE_NEG_X;
                }
                // +Y (y=15), -Y (y=0)
                if !opaque[(15 << 8) | (a << 4) | b] {
                    open_faces |= 1 << FACE_POS_Y;
                }
                if !opaque[(a << 4) | b] {
                    open_faces |= 1 << FACE_NEG_Y;
                }
                // +Z (z=15), -Z (z=0)
                if !opaque[(a << 8) | (15 << 4) | b] {
                    open_faces |= 1 << FACE_POS_Z;
                }
                if !opaque[(a << 8) | b] {
                    open_faces |= 1 << FACE_NEG_Z;
                }
            }
        }
        if open_faces.count_ones() < 2 {
            return Self::NONE;
        }

        // 4096-bit stack visited bitset (512 bytes) + stack BFS queue (zero heap allocations).
        let mut visited = [0u64; 64];
        let mut queue = [0u16; SECTION_VOLUME];
        let mut conn = Self::NONE;

        for idx in 0..SECTION_VOLUME {
            let x = idx & 15;
            let z = (idx >> 4) & 15;
            let y = idx >> 8;
            // Only seed from outer boundary cells; any cavity bridging two faces touches a boundary.
            if x != 0 && x != 15 && y != 0 && y != 15 && z != 0 && z != 15 {
                continue;
            }
            if opaque[idx] {
                continue;
            }
            let word = idx >> 6;
            let bit = 1u64 << (idx & 63);
            if (visited[word] & bit) != 0 {
                continue;
            }
            visited[word] |= bit;

            let mut head = 0usize;
            let mut tail = 0usize;
            queue[tail] = idx as u16;
            tail += 1;
            let mut touched_faces = 0u8;

            while head < tail {
                let cur = queue[head] as usize;
                head += 1;
                let cx = cur & 15;
                let cz = (cur >> 4) & 15;
                let cy = cur >> 8;

                if cx == 15 {
                    touched_faces |= 1 << FACE_POS_X;
                } else {
                    let n = cur + 1;
                    if !opaque[n] && (visited[n >> 6] & (1u64 << (n & 63))) == 0 {
                        visited[n >> 6] |= 1u64 << (n & 63);
                        queue[tail] = n as u16;
                        tail += 1;
                    }
                }
                if cx == 0 {
                    touched_faces |= 1 << FACE_NEG_X;
                } else {
                    let n = cur - 1;
                    if !opaque[n] && (visited[n >> 6] & (1u64 << (n & 63))) == 0 {
                        visited[n >> 6] |= 1u64 << (n & 63);
                        queue[tail] = n as u16;
                        tail += 1;
                    }
                }
                if cy == 15 {
                    touched_faces |= 1 << FACE_POS_Y;
                } else {
                    let n = cur + 256;
                    if !opaque[n] && (visited[n >> 6] & (1u64 << (n & 63))) == 0 {
                        visited[n >> 6] |= 1u64 << (n & 63);
                        queue[tail] = n as u16;
                        tail += 1;
                    }
                }
                if cy == 0 {
                    touched_faces |= 1 << FACE_NEG_Y;
                } else {
                    let n = cur - 256;
                    if !opaque[n] && (visited[n >> 6] & (1u64 << (n & 63))) == 0 {
                        visited[n >> 6] |= 1u64 << (n & 63);
                        queue[tail] = n as u16;
                        tail += 1;
                    }
                }
                if cz == 15 {
                    touched_faces |= 1 << FACE_POS_Z;
                } else {
                    let n = cur + 16;
                    if !opaque[n] && (visited[n >> 6] & (1u64 << (n & 63))) == 0 {
                        visited[n >> 6] |= 1u64 << (n & 63);
                        queue[tail] = n as u16;
                        tail += 1;
                    }
                }
                if cz == 0 {
                    touched_faces |= 1 << FACE_NEG_Z;
                } else {
                    let n = cur - 16;
                    if !opaque[n] && (visited[n >> 6] & (1u64 << (n & 63))) == 0 {
                        visited[n >> 6] |= 1u64 << (n & 63);
                        queue[tail] = n as u16;
                        tail += 1;
                    }
                }
            }

            conn.connect_face_mask(touched_faces);
            if conn == Self::ALL {
                return Self::ALL;
            }
        }

        conn
    }

    /// Extract the inner 16×16×16 opacity grid from an 18×18×18 padded neighborhood array
    /// (`py * 324 + pz * 18 + px`) and compute its [`FaceConnectivity`].
    pub fn compute_from_padded_opaque(padded_opaque: &[bool; 18 * 18 * 18]) -> Self {
        let mut grid = [false; SECTION_VOLUME];
        for y in 0..SECTION_SIZE {
            let py = y + 1;
            for z in 0..SECTION_SIZE {
                let pz = z + 1;
                let src = py * 324 + pz * 18 + 1;
                let dst = (y << 8) | (z << 4);
                grid[dst..dst + SECTION_SIZE]
                    .copy_from_slice(&padded_opaque[src..src + SECTION_SIZE]);
            }
        }
        Self::compute_from_opaque_grid(&grid)
    }
}

/// Real-time section occlusion statistics surfaced on the F3 debug overlay.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OcclusionStats {
    /// Sections drawn after both frustum and directional occlusion graph culling.
    pub drawn: usize,
    /// Sections that intersected the view frustum before occlusion culling.
    pub frustum: usize,
    /// Total loaded GPU sections.
    pub total: usize,
}

impl OcclusionStats {
    /// Percentage of frustum-visible sections culled by directional cave/terrain occlusion.
    #[inline]
    pub fn occluded_pct(&self) -> f32 {
        if self.frustum == 0 {
            0.0
        } else {
            (self.frustum.saturating_sub(self.drawn) as f32 / self.frustum as f32) * 100.0
        }
    }
}

#[derive(Copy, Clone, Debug)]
struct TraversalNode {
    pos: SectionPos,
    /// Face through which this section was entered (`None` for the camera's origin section).
    entry_face: Option<u8>,
    /// 6-bit mask of step directions already taken along this branch (forbids backtracking).
    used_dirs: u8,
}

/// Pre-allocated camera-origin directed BFS section occlusion traverser.
///
/// Uses flat dense 3D arrays (`expanded_exits`, `queued_entries`, `visible_grid`) instead of
/// hash tables and strictly deduplicates `(pos, entry_face)` states so traversal runs in O(V)
/// sub-millisecond time without exponential duplicate queue growth.
#[derive(Clone, Debug)]
pub struct OcclusionGraphTraverser {
    queue: VecDeque<TraversalNode>,
    expanded_exits: Vec<u8>,
    queued_entries: Vec<u8>,
    visible_grid: Vec<u8>,
    grid_origin: (i32, i32, i32),
    grid_dims: (usize, usize, usize),
    last_cam_sec: Option<SectionPos>,
    last_frustum: Option<FrustumPlanes>,
    last_render_distance: i32,
    last_y_bounds: (i32, i32),
    last_generation: u64,
    has_result: bool,
}

impl Default for OcclusionGraphTraverser {
    fn default() -> Self {
        Self::new()
    }
}

impl OcclusionGraphTraverser {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::with_capacity(4096),
            expanded_exits: Vec::new(),
            queued_entries: Vec::new(),
            visible_grid: Vec::new(),
            grid_origin: (0, 0, 0),
            grid_dims: (0, 0, 0),
            last_cam_sec: None,
            last_frustum: None,
            last_render_distance: -1,
            last_y_bounds: (0, 0),
            last_generation: u64::MAX,
            has_result: false,
        }
    }

    #[inline]
    fn grid_index(&self, pos: SectionPos) -> Option<usize> {
        let rx = pos.x - self.grid_origin.0;
        let ry = pos.y - self.grid_origin.1;
        let rz = pos.z - self.grid_origin.2;
        let (dx, dy, dz) = self.grid_dims;
        if rx < 0 || ry < 0 || rz < 0 {
            return None;
        }
        let (ux, uy, uz) = (rx as usize, ry as usize, rz as usize);
        if ux >= dx || uy >= dy || uz >= dz {
            return None;
        }
        Some((uy * dz + uz) * dx + ux)
    }

    /// Run (or reuse cached) directed BFS from `cam_sec`.
    ///
    /// `connectivity_of` returns the [`FaceConnectivity`] of a section; unloaded or empty air
    /// sections should return [`FaceConnectivity::ALL`] so distant terrain is never falsely occluded.
    #[allow(clippy::too_many_arguments)]
    pub fn traverse<F>(
        &mut self,
        cam_sec: SectionPos,
        frustum: FrustumPlanes,
        render_distance: i32,
        min_sec_y: i32,
        max_sec_y: i32,
        generation: u64,
        mut connectivity_of: F,
    ) where
        F: FnMut(SectionPos) -> FaceConnectivity,
    {
        let rd = render_distance.max(1);
        let y_lo = min_sec_y.min(cam_sec.y) - 1;
        let y_hi = max_sec_y.max(cam_sec.y) + 1;

        if self.has_result
            && self.last_cam_sec == Some(cam_sec)
            && self.last_frustum == Some(frustum)
            && self.last_render_distance == rd
            && self.last_y_bounds == (y_lo, y_hi)
            && self.last_generation == generation
        {
            return;
        }

        self.last_cam_sec = Some(cam_sec);
        self.last_frustum = Some(frustum);
        self.last_render_distance = rd;
        self.last_y_bounds = (y_lo, y_hi);
        self.last_generation = generation;
        self.has_result = true;

        let span_xz = (rd as usize) * 2 + 1;
        let span_y = (y_hi - y_lo + 1).max(1) as usize;
        let total_cells = span_xz * span_xz * span_y;
        self.grid_origin = (cam_sec.x - rd, y_lo, cam_sec.z - rd);
        self.grid_dims = (span_xz, span_y, span_xz);

        self.expanded_exits.clear();
        self.expanded_exits.resize(total_cells, 0);
        self.queued_entries.clear();
        self.queued_entries.resize(total_cells, 0);
        self.visible_grid.clear();
        self.visible_grid.resize(total_cells, 0);
        self.queue.clear();

        if let Some(cam_idx) = self.grid_index(cam_sec) {
            self.visible_grid[cam_idx] = 1;
            self.queued_entries[cam_idx] = 0x3F;
            self.queue.push_back(TraversalNode {
                pos: cam_sec,
                entry_face: None,
                used_dirs: 0,
            });
        }

        while let Some(node) = self.queue.pop_front() {
            let Some(cur_idx) = self.grid_index(node.pos) else {
                continue;
            };
            let already_exited = self.expanded_exits[cur_idx];
            if already_exited == 0x3F {
                continue;
            }
            let conn = connectivity_of(node.pos);

            for exit_dir in 0..6u8 {
                let exit_bit = 1u8 << exit_dir;
                if (already_exited & exit_bit) != 0 {
                    continue;
                }
                // Strict no-backtrack rule: never step opposite to any direction already used on this branch.
                let opp_dir = opposite_face(exit_dir);
                if (node.used_dirs & (1u8 << opp_dir)) != 0 {
                    continue;
                }
                // Face connectivity check (camera's own section allows exiting all 6 faces).
                if let Some(entry) = node.entry_face {
                    if !conn.is_connected(entry, exit_dir) {
                        continue;
                    }
                }

                let (dx, dy, dz) = FACE_OFFSETS[exit_dir as usize];
                let next_pos = SectionPos::new(node.pos.x + dx, node.pos.y + dy, node.pos.z + dz);

                let Some(next_idx) = self.grid_index(next_pos) else {
                    continue;
                };

                // Frustum intersection check (skip redundant plane test if already marked visible).
                if self.visible_grid[next_idx] == 0 && !frustum.intersects_section(next_pos) {
                    continue;
                }

                self.expanded_exits[cur_idx] |= exit_bit;
                self.visible_grid[next_idx] = 1;

                let entry_bit = 1u8 << opp_dir;
                if (self.queued_entries[next_idx] & entry_bit) == 0 {
                    self.queued_entries[next_idx] |= entry_bit;
                    self.queue.push_back(TraversalNode {
                        pos: next_pos,
                        entry_face: Some(opp_dir),
                        used_dirs: node.used_dirs | exit_bit,
                    });
                }
            }
        }
    }

    /// True if `pos` was reached by the latest directed occlusion traversal.
    #[inline]
    pub fn is_visible(&self, pos: SectionPos) -> bool {
        if !self.has_result {
            return true;
        }
        self.grid_index(pos)
            .is_some_and(|idx| self.visible_grid[idx] != 0)
    }

    /// Invalidate cached traversal state.
    pub fn invalidate(&mut self) {
        self.has_result = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Right-handed perspective projection matrix for `wgpu` (`z in [0, 1]`), camera at origin looking along `-Z`.
    fn perspective_rh_zo(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
        let f = (fov_y_rad * 0.5).tan().recip();
        let inv_nf = 1.0 / (near - far);
        [
            [f / aspect, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, far * inv_nf, -1.0],
            [0.0, 0.0, near * far * inv_nf, 0.0],
        ]
    }

    /// Right-handed orthographic projection matrix for `wgpu` (`z in [0, 1]`), looking along `-Z`.
    fn ortho_rh_zo(l: f32, r: f32, b: f32, t: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
        let rml = 1.0 / (r - l);
        let tmb = 1.0 / (t - b);
        let nmf = 1.0 / (near - far);
        [
            [2.0 * rml, 0.0, 0.0, 0.0],
            [0.0, 2.0 * tmb, 0.0, 0.0],
            [0.0, 0.0, nmf, 0.0],
            [-(r + l) * rml, -(t + b) * tmb, near * nmf, 1.0],
        ]
    }

    #[test]
    fn perspective_and_ortho_frustums_cull_outside_and_keep_inside_and_straddling() {
        let persp = FrustumPlanes::from_view_proj(perspective_rh_zo(
            std::f32::consts::FRAC_PI_2,
            1.0,
            0.1,
            100.0,
        ));
        assert!(persp.valid);

        // Directly ahead at z = -20
        assert!(persp.intersects_aabb([-1.0, -1.0, -21.0], [1.0, 1.0, -19.0]));
        // Behind camera at z = +10
        assert!(!persp.intersects_aabb([-1.0, -1.0, 9.0], [1.0, 1.0, 11.0]));
        // Beyond far plane at z = -150
        assert!(!persp.intersects_aabb([-1.0, -1.0, -155.0], [1.0, 1.0, -145.0]));
        // Far to the right outside 90-deg frustum at z = -10 (visible x is [-10, 10])
        assert!(!persp.intersects_aabb([20.0, -1.0, -11.0], [25.0, 1.0, -9.0]));
        // Straddling the right frustum boundary (x in [5, 20] at z = -10) -> visible
        assert!(persp.intersects_aabb([5.0, -1.0, -11.0], [20.0, 1.0, -9.0]));

        // Section directly ahead (z in [-16, 0]) is visible; section far behind (z in [32, 48]) is culled
        assert!(persp.intersects_section(SectionPos::new(0, 0, -1)));
        assert!(!persp.intersects_section(SectionPos::new(0, 0, 2)));

        // Orthographic box [-10..10, -10..10, -50..-1]
        let ortho = FrustumPlanes::from_view_proj(ortho_rh_zo(-10.0, 10.0, -10.0, 10.0, 1.0, 50.0));
        assert!(ortho.valid);
        assert!(ortho.intersects_aabb([-5.0, -5.0, -25.0], [5.0, 5.0, -20.0]));
        assert!(!ortho.intersects_aabb([12.0, -5.0, -25.0], [15.0, 5.0, -20.0]));
        assert!(!ortho.intersects_aabb([-5.0, -5.0, -60.0], [5.0, 5.0, -55.0]));
    }

    #[test]
    fn degenerate_or_nan_matrix_never_falsely_culls() {
        let zero = FrustumPlanes::from_view_proj([[0.0; 4]; 4]);
        assert!(!zero.valid);
        assert!(zero.intersects_aabb([1000.0, 1000.0, 1000.0], [1010.0, 1010.0, 1010.0]));
        assert!(zero.intersects_section(SectionPos::new(99, 0, 99)));

        let mut nan_mat = ortho_rh_zo(-10.0, 10.0, -10.0, 10.0, 1.0, 50.0);
        nan_mat[2][2] = f32::NAN;
        let nan_frustum = FrustumPlanes::from_view_proj(nan_mat);
        assert!(!nan_frustum.valid);
        assert!(nan_frustum.intersects_section(SectionPos::new(-50, 0, 50)));
    }

    #[test]
    fn sphere_culling_handles_inside_behind_straddling_and_degenerate() {
        let persp = FrustumPlanes::from_view_proj(perspective_rh_zo(
            std::f32::consts::FRAC_PI_2,
            1.0,
            0.1,
            100.0,
        ));
        assert!(persp.intersects_sphere([0.0, 0.0, -20.0], 2.2));
        assert!(!persp.intersects_sphere([0.0, 0.0, 25.0], 2.2));
        assert!(persp.intersects_sphere([0.0, 0.0, 5.0], 11.5));
        assert!(!persp.intersects_sphere([0.0, 0.0, -110.0], 2.0));
        assert!(persp.intersects_sphere([f32::NAN, 0.0, 0.0], 1.0));

        let deg = FrustumPlanes::always_visible();
        assert!(deg.intersects_sphere([0.0, 0.0, 500.0], 1.0));
    }

    #[test]
    fn opaque_and_translucent_sorting_orders_sections_correctly() {
        let cam = [8.0, 8.0, 8.0];
        let near = SectionPos::new(0, 0, 0);
        let mid = SectionPos::new(2, 0, 0);
        let far = SectionPos::new(5, 0, 3);

        let mut opaque = [far, near, mid];
        sort_opaque_front_to_back(&mut opaque, cam);
        assert_eq!(opaque, [near, mid, far]);

        let mut translucent = [near, far, mid];
        sort_translucent_back_to_front(&mut translucent, cam);
        assert_eq!(translucent, [far, mid, near]);
    }

    #[test]
    fn face_connectivity_blocks_solid_layer_connects_shaft_and_l_tunnel() {
        // 1. Empty section -> ALL
        let empty = [false; SECTION_VOLUME];
        assert_eq!(
            FaceConnectivity::compute_from_opaque_grid(&empty),
            FaceConnectivity::ALL
        );

        // 2. Full solid section -> NONE
        let full = [true; SECTION_VOLUME];
        assert_eq!(
            FaceConnectivity::compute_from_opaque_grid(&full),
            FaceConnectivity::NONE
        );

        // 3. Solid horizontal stone slab at y = 7 blocks +Y <-> -Y
        let mut slab = [false; SECTION_VOLUME];
        for z in 0..SECTION_SIZE {
            for x in 0..SECTION_SIZE {
                slab[(7 << 8) | (z << 4) | x] = true;
            }
        }
        let slab_conn = FaceConnectivity::compute_from_opaque_grid(&slab);
        assert!(!slab_conn.is_connected(FACE_POS_Y, FACE_NEG_Y));
        assert!(slab_conn.is_connected(FACE_POS_X, FACE_NEG_X));
        assert!(slab_conn.is_connected(FACE_POS_Y, FACE_POS_X));
        assert!(slab_conn.is_connected(FACE_NEG_Y, FACE_NEG_Z));

        // 4. Punching a 1-block vertical shaft at (8, 7, 8) restores +Y <-> -Y connectivity
        slab[(7 << 8) | (8 << 4) | 8] = false;
        let shaft_conn = FaceConnectivity::compute_from_opaque_grid(&slab);
        assert!(shaft_conn.is_connected(FACE_POS_Y, FACE_NEG_Y));

        // 5. L-shaped mine tunnel inside solid rock connecting ONLY -X and +Z
        let mut tunnel = [true; SECTION_VOLUME];
        for x in 0..=8 {
            tunnel[(8 << 8) | (8 << 4) | x] = false;
        }
        for z in 8..16 {
            tunnel[(8 << 8) | (z << 4) | 8] = false;
        }
        let tunnel_conn = FaceConnectivity::compute_from_opaque_grid(&tunnel);
        assert!(tunnel_conn.is_connected(FACE_NEG_X, FACE_POS_Z));
        assert!(tunnel_conn.is_connected(FACE_POS_Z, FACE_NEG_X));
        for a in 0..6u8 {
            for b in (a + 1)..6u8 {
                let expected =
                    (a == FACE_NEG_X && b == FACE_POS_Z) || (a == FACE_POS_Z && b == FACE_NEG_X);
                assert_eq!(tunnel_conn.is_connected(a, b), expected, "pair ({a}, {b})");
            }
        }
    }

    #[test]
    fn occlusion_graph_traverser_culls_behind_opaque_wall_and_reveals_through_opening() {
        let mut traverser = OcclusionGraphTraverser::new();
        let cam = SectionPos::new(0, 0, 0);
        // Tight frustum looking along -Z so only z <= 0 is visible; wall at z = -1 blocks z = -2
        let persp = FrustumPlanes::from_view_proj(perspective_rh_zo(
            std::f32::consts::FRAC_PI_2,
            1.0,
            0.1,
            128.0,
        ));
        let behind = SectionPos::new(0, 0, -2);

        // Entire z = -1 plane is solid opaque (NONE) -> section at (0, 0, -2) is occluded
        traverser.traverse(cam, persp, 4, -2, 2, 1, |sp| {
            if sp.z == -1 {
                FaceConnectivity::NONE
            } else {
                FaceConnectivity::ALL
            }
        });
        assert!(traverser.is_visible(cam));
        assert!(traverser.is_visible(SectionPos::new(0, 0, -1)));
        assert!(!traverser.is_visible(behind));

        // Open a doorway at (0, 0, -1) -> (0, 0, -2) becomes visible
        traverser.traverse(cam, persp, 4, -2, 2, 2, |sp| {
            if sp.z == -1 && sp != SectionPos::new(0, 0, -1) {
                FaceConnectivity::NONE
            } else {
                FaceConnectivity::ALL
            }
        });
        assert!(traverser.is_visible(behind));
    }

    #[test]
    fn occlusion_traverser_never_false_culls_at_section_boundaries() {
        let mut trav = OcclusionGraphTraverser::new();
        let all_open = |_sp: SectionPos| FaceConnectivity::ALL;
        // Camera at x = 15.999 looking +X into section (1, 0, 0)
        let frustum_pos_x = FrustumPlanes::from_view_proj(glam_look_proj(
            [15.999, 8.0, 8.0],
            [32.0, 8.0, 8.0],
            [0.0, 1.0, 0.0],
        ));
        trav.traverse(
            SectionPos::new(0, 0, 0),
            frustum_pos_x,
            4,
            -4,
            16,
            1,
            all_open,
        );
        assert!(trav.is_visible(SectionPos::new(0, 0, 0)));
        assert!(
            trav.is_visible(SectionPos::new(1, 0, 0)),
            "x=15.999 must not cull +X neighbor"
        );

        // Camera at x = 0.001 looking -X into section (-1, 0, 0)
        let frustum_neg_x = FrustumPlanes::from_view_proj(glam_look_proj(
            [0.001, 8.0, 8.0],
            [-16.0, 8.0, 8.0],
            [0.0, 1.0, 0.0],
        ));
        trav.traverse(
            SectionPos::new(0, 0, 0),
            frustum_neg_x,
            4,
            -4,
            16,
            2,
            all_open,
        );
        assert!(
            trav.is_visible(SectionPos::new(-1, 0, 0)),
            "x=0.001 must not cull -X neighbor"
        );
    }

    #[test]
    fn occlusion_traverser_looking_up_sky_and_down_through_glass_floor() {
        let mut trav = OcclusionGraphTraverser::new();
        // 1) Looking straight up at sky: overhead section (0, 2, 0) must stay visible
        let frustum_up = FrustumPlanes::from_view_proj(glam_look_proj(
            [8.0, 8.0, 8.0],
            [8.0, 48.0, 8.5],
            [0.0, 0.0, 1.0],
        ));
        trav.traverse(SectionPos::new(0, 0, 0), frustum_up, 6, -4, 16, 10, |_| {
            FaceConnectivity::ALL
        });
        assert!(trav.is_visible(SectionPos::new(0, 1, 0)));
        assert!(trav.is_visible(SectionPos::new(0, 2, 0)));

        // 2) Standing on glass floor (non-opaque -> FaceConnectivity::ALL) looking down into cave (0, -2, 0)
        let frustum_down = FrustumPlanes::from_view_proj(glam_look_proj(
            [8.0, 17.5, 8.0],
            [8.0, -24.0, 8.5],
            [0.0, 0.0, 1.0],
        ));
        trav.traverse(
            SectionPos::new(0, 1, 0),
            frustum_down,
            6,
            -4,
            16,
            11,
            |sp| {
                if sp == SectionPos::new(0, 0, 0) {
                    // Glass floor has zero opaque occluders -> ALL faces connected
                    FaceConnectivity::ALL
                } else {
                    FaceConnectivity::ALL
                }
            },
        );
        assert!(
            trav.is_visible(SectionPos::new(0, -1, 0)),
            "cave below glass floor must be visible"
        );
        assert!(
            trav.is_visible(SectionPos::new(0, -2, 0)),
            "deep cave below glass floor must be visible"
        );
    }

    fn glam_look_proj(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
        let f = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
        let fl = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt().max(1e-6);
        let f = [f[0] / fl, f[1] / fl, f[2] / fl];
        let s = [
            f[1] * up[2] - f[2] * up[1],
            f[2] * up[0] - f[0] * up[2],
            f[0] * up[1] - f[1] * up[0],
        ];
        let sl = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt().max(1e-6);
        let s = [s[0] / sl, s[1] / sl, s[2] / sl];
        let u = [
            s[1] * f[2] - s[2] * f[1],
            s[2] * f[0] - s[0] * f[2],
            s[0] * f[1] - s[1] * f[0],
        ];
        let view = [
            [s[0], u[0], -f[0], 0.0],
            [s[1], u[1], -f[1], 0.0],
            [s[2], u[2], -f[2], 0.0],
            [
                -(s[0] * eye[0] + s[1] * eye[1] + s[2] * eye[2]),
                -(u[0] * eye[0] + u[1] * eye[1] + u[2] * eye[2]),
                f[0] * eye[0] + f[1] * eye[1] + f[2] * eye[2],
                1.0,
            ],
        ];
        let fov = 70.0_f32.to_radians();
        let aspect = 16.0 / 9.0;
        let near = 0.1_f32;
        let far = 512.0_f32;
        let t = 1.0 / (fov * 0.5).tan();
        let proj = [
            [t / aspect, 0.0, 0.0, 0.0],
            [0.0, t, 0.0, 0.0],
            [0.0, 0.0, far / (near - far), -1.0],
            [0.0, 0.0, (near * far) / (near - far), 0.0],
        ];
        // Multiply proj * view (column-major)
        let mut out = [[0.0f32; 4]; 4];
        for c in 0..4 {
            for r in 0..4 {
                out[c][r] = proj[0][r] * view[c][0]
                    + proj[1][r] * view[c][1]
                    + proj[2][r] * view[c][2]
                    + proj[3][r] * view[c][3];
            }
        }
        out
    }
}
