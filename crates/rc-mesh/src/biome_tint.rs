//! Cross-chunk 5x5/7x7 biome tint blending and special fixed leaf color lookup.

use rc_world::{BiomeTintSource, BlockRegistry, SECTION_SIZE, SectionPos, World};

use crate::vertex::{DEFAULT_VERTEX_BIOME_RGB, pack_linear_rgb_to_word3, pack_srgb_hex_to_word3};

fn swamp_warm_patch_fast(world_x: i32, world_z: i32) -> bool {
    let fx = world_x as f32 * 0.0225;
    let fz = world_z as f32 * 0.0225;
    let n = (fx.sin() * fz.cos()) + 0.5 * ((fx * 2.1 + 0.7).cos() * (fz * 1.9 - 0.4).sin());
    n < -0.1
}

/// Precomputed per-section `17 x 5 x 17` smoothed biome linear-RGB grid (stride 1 in X/Z, stride 4 in Y)
/// built with a separable 2D box filter of radius `blend_radius` for seamless cross-chunk biome blending.
pub(crate) struct SectionBiomeGrid {
    /// When `None`, no `BiomeTintPalette` was mounted on `BlockRegistry` (fixed leaf tints still apply!).
    pub(crate) cells: Option<Box<[[[f32; 3]; 4]; 17 * 5 * 17]>>,
}

impl SectionBiomeGrid {
    pub(crate) fn build(world: &World, registry: &BlockRegistry, section_pos: SectionPos) -> Self {
        let Some(palette) = registry.biome_palette() else {
            return Self { cells: None };
        };
        if palette.entries.is_empty() {
            return Self { cells: None };
        }

        let r = (palette.blend_radius as i32).clamp(0, 7);
        let pad = r as usize;
        let span = 17 + 2 * pad;
        let win = (2 * r + 1) as f32;
        let inv_area = 1.0 / (win * win);

        let base_x = section_pos.x * SECTION_SIZE as i32;
        let base_y = section_pos.y * SECTION_SIZE as i32;
        let base_z = section_pos.z * SECTION_SIZE as i32;

        let mut cells = Box::new([[[0.0f32; 3]; 4]; 17 * 5 * 17]);
        let mut raw = vec![[[0.0f32; 3]; 4]; span * span];
        let mut horiz = vec![[[0.0f32; 3]; 4]; 17 * span];

        for qy in 0..5usize {
            let wy = base_y + (qy as i32) * 4;
            // 1. Sample raw linear RGB across `(17 + 2r) x (17 + 2r)` neighborhood
            for rz in 0..span {
                let wz = base_z + rz as i32 - r;
                let row_off = rz * span;
                for rx in 0..span {
                    let wx = base_x + rx as i32 - r;
                    let entry = world
                        .get_biome(wx, wy, wz)
                        .map(|bid| palette.get(bid))
                        .unwrap_or(&palette.default_entry);
                    let grass = if entry.is_swamp_grass {
                        if swamp_warm_patch_fast(wx, wz) {
                            palette.swamp_warm_grass
                        } else {
                            palette.swamp_cool_grass
                        }
                    } else {
                        entry.grass_rgb
                    };
                    raw[row_off + rx] = [
                        grass,
                        entry.foliage_rgb,
                        entry.dry_foliage_rgb,
                        entry.water_rgb,
                    ];
                }
            }

            // 2. Separable 1D box sum along X (`span -> 17`)
            let win_u = (2 * pad) + 1;
            for rz in 0..span {
                let r_off = rz * span;
                let h_off = rz * 17;
                let mut acc = [[0.0f32; 3]; 4];
                for kx in 0..win_u {
                    let c = raw[r_off + kx];
                    for ch in 0..4 {
                        acc[ch][0] += c[ch][0];
                        acc[ch][1] += c[ch][1];
                        acc[ch][2] += c[ch][2];
                    }
                }
                horiz[h_off] = acc;
                for lx in 1..17usize {
                    let sub = raw[r_off + lx - 1];
                    let add = raw[r_off + lx + win_u - 1];
                    for ch in 0..4 {
                        acc[ch][0] += add[ch][0] - sub[ch][0];
                        acc[ch][1] += add[ch][1] - sub[ch][1];
                        acc[ch][2] += add[ch][2] - sub[ch][2];
                    }
                    horiz[h_off + lx] = acc;
                }
            }

            // 3. Separable 1D box sum along Z (`span -> 17`) and normalize
            for lx in 0..17usize {
                let mut acc = [[0.0f32; 3]; 4];
                for kz in 0..win_u {
                    let c = horiz[kz * 17 + lx];
                    for ch in 0..4 {
                        acc[ch][0] += c[ch][0];
                        acc[ch][1] += c[ch][1];
                        acc[ch][2] += c[ch][2];
                    }
                }
                let out_idx0 = (qy * 17) * 17 + lx;
                for ch in 0..4 {
                    cells[out_idx0][ch] = [
                        acc[ch][0] * inv_area,
                        acc[ch][1] * inv_area,
                        acc[ch][2] * inv_area,
                    ];
                }
                for lz in 1..17usize {
                    let sub = horiz[(lz - 1) * 17 + lx];
                    let add = horiz[(lz + win_u - 1) * 17 + lx];
                    for ch in 0..4 {
                        acc[ch][0] += add[ch][0] - sub[ch][0];
                        acc[ch][1] += add[ch][1] - sub[ch][1];
                        acc[ch][2] += add[ch][2] - sub[ch][2];
                    }
                    let out_idx = (qy * 17 + lz) * 17 + lx;
                    for ch in 0..4 {
                        cells[out_idx][ch] = [
                            acc[ch][0] * inv_area,
                            acc[ch][1] * inv_area,
                            acc[ch][2] * inv_area,
                        ];
                    }
                }
            }
        }

        Self { cells: Some(cells) }
    }

    /// Sample the smoothed per-vertex `word3` biome RGB8 for `source` at local section coords `(lx, ly, lz)`.
    #[inline]
    pub(crate) fn sample_word3(&self, source: BiomeTintSource, lx: f32, ly: f32, lz: f32) -> u32 {
        let ch = match source {
            BiomeTintSource::None => return DEFAULT_VERTEX_BIOME_RGB,
            BiomeTintSource::FixedSrgb(hex) => return pack_srgb_hex_to_word3(hex),
            BiomeTintSource::Grass => 0,
            BiomeTintSource::Foliage => 1,
            BiomeTintSource::DryFoliage => 2,
            BiomeTintSource::Water => 3,
        };
        let Some(ref cells) = self.cells else {
            return DEFAULT_VERTEX_BIOME_RGB;
        };
        let ix = lx.round().clamp(0.0, 16.0) as usize;
        let iz = lz.round().clamp(0.0, 16.0) as usize;
        let y_scaled = (ly.clamp(0.0, 16.0)) * 0.25;
        let qy0 = (y_scaled.floor() as usize).min(4);
        let qy1 = (qy0 + 1).min(4);
        let ty = (y_scaled - qy0 as f32).clamp(0.0, 1.0);
        let c0 = cells[(qy0 * 17 + iz) * 17 + ix][ch];
        let c1 = cells[(qy1 * 17 + iz) * 17 + ix][ch];
        let rgb = [
            c0[0] + (c1[0] - c0[0]) * ty,
            c0[1] + (c1[1] - c0[1]) * ty,
            c0[2] + (c1[2] - c0[2]) * ty,
        ];
        pack_linear_rgb_to_word3(rgb)
    }
}
