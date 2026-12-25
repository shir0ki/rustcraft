//! Per-vertex Vanilla Smooth Lighting and 4-level Ambient Occlusion (AO) sampler.
//!
//! Provides:
//! - [`LightSampler`] trait so `rc-mesh` can sample lighting from [`World`], a snapshotted
//!   [`rc_world::light::LightMap`], or custom server-backed light caches.
//! - [`PaddedLightCache`]: an `18×18×18` packed `[u8; 5832]` neighborhood cache built once per
//!   section so per-vertex smooth lighting performs zero `HashMap` lookups in the hot loop.
//! - [`compute_vertex_ao`], [`sample_smooth_vertex_light`], and [`QuadLightSamples::flip_diagonal`]
//!   for artifact-free Vanilla smooth lighting & anisotropic AO quad triangulation.

use rc_world::light::{MAX_LIGHT_LEVEL, PackedLight};
use rc_world::{SectionPos, World};

const PADDED_DIM: usize = 18;
const PADDED_SLICE: usize = PADDED_DIM * PADDED_DIM;
const PADDED_VOL: usize = PADDED_DIM * PADDED_DIM * PADDED_DIM;

#[inline]
const fn padded_idx(px: usize, py: usize, pz: usize) -> usize {
    py * PADDED_SLICE + pz * PADDED_DIM + px
}

/// Abstract light source queried during chunk meshing (`(sky_light, block_light)` in `0..=15`).
pub trait LightSampler {
    fn sample_light(&self, x: i32, y: i32, z: i32) -> (u8, u8);
}

impl LightSampler for World {
    #[inline]
    fn sample_light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.get_light(x, y, z)
    }
}

impl LightSampler for rc_world::light::LightMap {
    #[inline]
    fn sample_light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.get(x, y, z)
    }
}

/// Constant light sampler useful for fallback rendering, previews, and deterministic tests.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct UniformLightSampler {
    pub sky: u8,
    pub block: u8,
}

impl LightSampler for UniformLightSampler {
    #[inline]
    fn sample_light(&self, _x: i32, _y: i32, _z: i32) -> (u8, u8) {
        (
            self.sky.min(MAX_LIGHT_LEVEL),
            self.block.min(MAX_LIGHT_LEVEL),
        )
    }
}

/// Packed `18×18×18` light neighborhood for one `16×16×16` section + 1-block border.
/// High nibble = sky light (`0..=15`), low nibble = block light (`0..=15`).
pub struct PaddedLightCache {
    cells: Box<[u8; PADDED_VOL]>,
}

impl PaddedLightCache {
    /// Sample the `18×18×18` neighborhood around `sp` once into a contiguous flat buffer.
    pub fn from_sampler<L: LightSampler>(sp: SectionPos, sampler: &L) -> Self {
        let mut cells = Box::new([0u8; PADDED_VOL]);
        let base_x = sp.x * 16 - 1;
        let base_y = sp.y * 16 - 1;
        let base_z = sp.z * 16 - 1;
        let buf: &mut [u8; PADDED_VOL] = &mut cells;
        for py in 0..PADDED_DIM {
            let wy = base_y + py as i32;
            for pz in 0..PADDED_DIM {
                let wz = base_z + pz as i32;
                let row_base = py * PADDED_SLICE + pz * PADDED_DIM;
                for px in 0..PADDED_DIM {
                    let (sky, blk) = sampler.sample_light(base_x + px as i32, wy, wz);
                    buf[row_base + px] = PackedLight::new(sky, blk).0;
                }
            }
        }
        Self { cells }
    }

    /// Read `(sky_light, block_light)` at padded coordinates `px, py, pz` in `0..18`.
    #[inline]
    pub fn get(&self, px: usize, py: usize, pz: usize) -> (u8, u8) {
        PackedLight(self.cells[padded_idx(px, py, pz)]).to_pair()
    }
}

/// Computed per-vertex AO (`0..=3`) and smooth `(sky_light, block_light)` (`0..=15`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VertexLightSample {
    pub ao: u32,
    pub sky_light: u8,
    pub block_light: u8,
}

impl VertexLightSample {
    /// Dominant light level (`max(sky, block)`) used for quad diagonal flip heuristics.
    #[inline]
    pub fn luma(self) -> u32 {
        self.sky_light.max(self.block_light) as u32
    }
}

/// Light and AO samples for all 4 corners of a block face quad.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct QuadLightSamples {
    pub corners: [VertexLightSample; 4],
}

impl QuadLightSamples {
    /// Returns `true` when the quad should be split along diagonal `(1, 3)` instead of `(0, 2)`
    /// to prevent anisotropic AO / smooth-lighting shading artifacts.
    #[inline]
    pub fn flip_diagonal(&self) -> bool {
        let diag_a = (self.corners[0].ao + self.corners[2].ao) * 4
            + self.corners[0].luma()
            + self.corners[2].luma();
        let diag_b = (self.corners[1].ao + self.corners[3].ao) * 4
            + self.corners[1].luma()
            + self.corners[3].luma();
        diag_a < diag_b
    }
}

/// Standard 4-level Vanilla Ambient Occlusion (`0` = darkest corner, `3` = fully open).
#[inline]
pub fn compute_vertex_ao(side1_opaque: bool, side2_opaque: bool, corner_opaque: bool) -> u32 {
    if side1_opaque && side2_opaque {
        0
    } else {
        3 - (side1_opaque as u32 + side2_opaque as u32 + corner_opaque as u32)
    }
}

/// 1:1 Vanilla Smooth Lighting + AO for one face vertex.
///
/// Averages `(sky, block)` across the face-adjacent `center` cell and whichever of `side1`,
/// `side2`, and `corner` are non-opaque (strictly blocking diagonal light leak through `corner`
/// whenever both `side1` and `side2` are opaque).
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn sample_smooth_vertex_light(
    center_light: (u8, u8),
    side1_opaque: bool,
    side1_light: (u8, u8),
    side2_opaque: bool,
    side2_light: (u8, u8),
    corner_opaque: bool,
    corner_light: (u8, u8),
    min_block_emission: u8,
) -> VertexLightSample {
    let ao = compute_vertex_ao(side1_opaque, side2_opaque, corner_opaque);
    let mut sky_sum = (center_light.0.min(MAX_LIGHT_LEVEL)) as u32;
    let mut blk_sum = (center_light.1.min(MAX_LIGHT_LEVEL)) as u32;
    let mut count = 1u32;

    if !side1_opaque {
        sky_sum += (side1_light.0.min(MAX_LIGHT_LEVEL)) as u32;
        blk_sum += (side1_light.1.min(MAX_LIGHT_LEVEL)) as u32;
        count += 1;
    }
    if !side2_opaque {
        sky_sum += (side2_light.0.min(MAX_LIGHT_LEVEL)) as u32;
        blk_sum += (side2_light.1.min(MAX_LIGHT_LEVEL)) as u32;
        count += 1;
    }
    if !(side1_opaque && side2_opaque) && !corner_opaque {
        sky_sum += (corner_light.0.min(MAX_LIGHT_LEVEL)) as u32;
        blk_sum += (corner_light.1.min(MAX_LIGHT_LEVEL)) as u32;
        count += 1;
    }

    let sky_light = ((sky_sum + count / 2) / count).min(MAX_LIGHT_LEVEL as u32) as u8;
    let block_light = (((blk_sum + count / 2) / count).min(MAX_LIGHT_LEVEL as u32) as u8)
        .max(min_block_emission.min(MAX_LIGHT_LEVEL));
    VertexLightSample {
        ao,
        sky_light,
        block_light,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh_section_with_light_sampler;
    use rc_world::{BlockRegistry, BlockStateId};

    #[test]
    fn vertex_ao_blocks_corner_leak_when_both_sides_opaque() {
        assert_eq!(compute_vertex_ao(false, false, false), 3);
        assert_eq!(compute_vertex_ao(true, false, false), 2);
        assert_eq!(compute_vertex_ao(false, true, true), 1);
        // Both sides opaque -> AO is 0 even when corner is open
        assert_eq!(compute_vertex_ao(true, true, false), 0);
        assert_eq!(compute_vertex_ao(true, true, true), 0);
    }

    #[test]
    fn smooth_lighting_averages_open_neighbors_and_blocks_diagonal_leak() {
        // Open quad corner: average of (12, 0), (12, 4), (8, 4), (8, 8) -> sky=10, blk=4
        let open =
            sample_smooth_vertex_light((12, 0), false, (12, 4), false, (8, 4), false, (8, 8), 0);
        assert_eq!(open.ao, 3);
        assert_eq!(open.sky_light, 10);
        assert_eq!(open.block_light, 4);

        // Diagonal leak blocked: both side1 and side2 opaque -> bright corner (15, 15) MUST NOT bleed in
        let blocked =
            sample_smooth_vertex_light((2, 1), true, (15, 15), true, (15, 15), false, (15, 15), 0);
        assert_eq!(blocked.ao, 0);
        assert_eq!(blocked.sky_light, 2);
        assert_eq!(blocked.block_light, 1);

        // Emissive block floor respected
        let emissive =
            sample_smooth_vertex_light((0, 0), true, (0, 0), true, (0, 0), true, (0, 0), 14);
        assert_eq!(emissive.block_light, 14);
    }

    #[test]
    fn anisotropic_ao_flips_quad_diagonal_consistently() {
        let normal = QuadLightSamples {
            corners: [
                VertexLightSample {
                    ao: 3,
                    sky_light: 15,
                    block_light: 0,
                },
                VertexLightSample {
                    ao: 1,
                    sky_light: 15,
                    block_light: 0,
                },
                VertexLightSample {
                    ao: 3,
                    sky_light: 15,
                    block_light: 0,
                },
                VertexLightSample {
                    ao: 3,
                    sky_light: 15,
                    block_light: 0,
                },
            ],
        };
        assert!(!normal.flip_diagonal());

        let flipped = QuadLightSamples {
            corners: [
                VertexLightSample {
                    ao: 0,
                    sky_light: 8,
                    block_light: 0,
                },
                VertexLightSample {
                    ao: 3,
                    sky_light: 15,
                    block_light: 0,
                },
                VertexLightSample {
                    ao: 3,
                    sky_light: 15,
                    block_light: 0,
                },
                VertexLightSample {
                    ao: 3,
                    sky_light: 15,
                    block_light: 0,
                },
            ],
        };
        assert!(flipped.flip_diagonal());
    }

    #[test]
    fn mesh_section_with_custom_light_sampler_packs_smooth_sky_block_and_ao() {
        let reg = BlockRegistry::bootstrap_vanilla_subset();
        let mut world = World::new();
        let sp = SectionPos::new(0, 0, 0);
        world.set_block(8, 8, 8, BlockStateId(1)); // stone

        let sampler = UniformLightSampler { sky: 9, block: 12 };
        let (mesh, stats) = mesh_section_with_light_sampler(&world, &reg, sp, &sampler);
        assert_eq!(stats.solid_quads, 6);
        assert_eq!(mesh.vertices.len(), 24);
        for v in &mesh.vertices {
            let blk = v.block_light() as u32;
            let sky = v.sky_light() as u32;
            let ao = v.ao();
            assert_eq!(sky, 9);
            assert_eq!(blk, 12);
            assert_eq!(ao, 3);
        }
    }
}
