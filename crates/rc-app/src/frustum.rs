//! 6-Plane Gribb-Hartmann View Frustum Culling for 16x16x16 Chunk Sections.
//!
//! Extracts left, right, bottom, top, near, and far clip planes directly from
//! the column-major `view_proj` matrix (`wgpu` / `glam` `[0, 1]` NDC Z range)
//! and performs fast branch-minimal AABB intersection tests against every
//! chunk section in `MegaBatch`.

use glam::{Mat4, Vec3, Vec4};
use rc_world::SectionPos;

/// A single normalized half-space plane `ax + by + cz + d >= 0` (inside).
#[derive(Copy, Clone, Debug)]
pub struct Plane {
    pub normal: Vec3,
    pub d: f32,
}

impl Plane {
    #[inline]
    pub fn from_vec4(v: Vec4) -> Self {
        let len = v.truncate().length();
        if len < 1e-6 {
            return Self {
                normal: Vec3::ZERO,
                d: 1.0,
            };
        }
        Self {
            normal: v.truncate() / len,
            d: v.w / len,
        }
    }

    /// Signed distance from `point` to the plane (> 0 means inside).
    #[inline]
    pub fn distance(&self, point: Vec3) -> f32 {
        self.normal.dot(point) + self.d
    }
}

/// 6-plane camera view frustum for chunk section & entity visibility culling.
#[derive(Copy, Clone, Debug)]
pub struct Frustum {
    pub planes: [Plane; 6],
}

impl Frustum {
    /// Extract frustum planes from a `glam::Mat4` (`proj * view`) using the
    /// Gribb-Hartmann method adapted for WebGPU/Vulkan `[0, 1]` depth (`z >= 0`).
    pub fn from_view_proj(vp: Mat4) -> Self {
        // Glam matrices are column-major; rows give the clip-space inequalities.
        let r0 = vp.row(0);
        let r1 = vp.row(1);
        let r2 = vp.row(2);
        let r3 = vp.row(3);

        Self {
            planes: [
                Plane::from_vec4(r3 + r0), // Left:   x + w >= 0
                Plane::from_vec4(r3 - r0), // Right:  w - x >= 0
                Plane::from_vec4(r3 + r1), // Bottom: y + w >= 0
                Plane::from_vec4(r3 - r1), // Top:    w - y >= 0
                Plane::from_vec4(r2),      // Near:   z >= 0 (wgpu 0..1 Z)
                Plane::from_vec4(r3 - r2), // Far:    w - z >= 0
            ],
        }
    }

    /// Returns `true` if the axis-aligned bounding box `[min, max]` is at least
    /// partially inside all 6 frustum planes.
    #[inline]
    pub fn intersects_aabb(&self, min: Vec3, max: Vec3) -> bool {
        for plane in &self.planes {
            // Positive vertex (p-vertex) along the plane normal.
            let px = if plane.normal.x >= 0.0 { max.x } else { min.x };
            let py = if plane.normal.y >= 0.0 { max.y } else { min.y };
            let pz = if plane.normal.z >= 0.0 { max.z } else { min.z };
            if plane.distance(Vec3::new(px, py, pz)) < 0.0 {
                return false;
            }
        }
        true
    }

    /// Returns `true` if a 16x16x16 chunk section intersects the view frustum.
    /// Includes a small 0.5-block margin to prevent popping on animated leaves/water.
    #[inline]
    pub fn intersects_section(&self, pos: SectionPos) -> bool {
        let min = Vec3::new(
            (pos.x * 16) as f32 - 0.5,
            (pos.y * 16) as f32 - 0.5,
            (pos.z * 16) as f32 - 0.5,
        );
        let max = min + Vec3::splat(17.0);
        self.intersects_aabb(min, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frustum_culls_behind_and_keeps_in_front() {
        let proj = Mat4::perspective_rh(70_f32.to_radians(), 16.0 / 9.0, 0.1, 200.0);
        let view = Mat4::look_at_rh(Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0), Vec3::Y);
        let frustum = Frustum::from_view_proj(proj * view);

        // Directly in front at z = -32
        assert!(frustum.intersects_aabb(Vec3::new(-4.0, -4.0, -36.0), Vec3::new(4.0, 4.0, -28.0)));
        // Directly behind camera at z = +32
        assert!(!frustum.intersects_aabb(Vec3::new(-4.0, -4.0, 28.0), Vec3::new(4.0, 4.0, 36.0)));
        // Far off to the right at x = +200, z = -10
        assert!(!frustum.intersects_aabb(Vec3::new(190.0, -4.0, -12.0), Vec3::new(205.0, 4.0, -8.0)));
        // Beyond far plane at z = -260
        assert!(!frustum.intersects_aabb(Vec3::new(-4.0, -4.0, -270.0), Vec3::new(4.0, 4.0, -255.0)));
    }

    #[test]
    fn section_intersection_matches_camera_direction() {
        let proj = Mat4::perspective_rh(70_f32.to_radians(), 16.0 / 9.0, 0.1, 160.0);
        let view = Mat4::look_at_rh(Vec3::new(8.0, 70.0, 8.0), Vec3::new(8.0, 70.0, -40.0), Vec3::Y);
        let frustum = Frustum::from_view_proj(proj * view);

        assert!(frustum.intersects_section(SectionPos::new(0, 4, -2)));
        assert!(!frustum.intersects_section(SectionPos::new(0, 4, 4)));
    }
}
