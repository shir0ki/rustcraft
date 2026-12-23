//! Zero-dependency Gribb-Hartmann view-frustum culling (`FrustumPlanes`) for `wgpu` `[0, 1]`
//! NDC depth and section front-to-back / back-to-front draw batch sorting.

use rc_world::{SECTION_SIZE, SectionPos};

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
}
