//! Zero-bleed 4-level per-tile mipmap pyramid generation (albedo, normal, and specular).

use super::TILE_SIZE;

/// Total mip levels for the 16x16-tiled GPU atlas (Level 0: 16x16 .. Level 4: 1x1).
pub const ATLAS_MIP_LEVELS: u32 = 5;

/// Zero-bleed per-tile mipmap pyramid (Levels 1..=4) generated in linear premultiplied-alpha space
/// with cutout alpha-coverage preservation so distant foliage/grass/bars never vanish.
#[derive(Clone, Debug)]
pub struct TileMipPyramid {
    pub level1: [u8; 8 * 8 * 4],
    pub level2: [u8; 4 * 4 * 4],
    pub level3: [u8; 2 * 2 * 4],
    pub level4: [u8; 4],
}

impl TileMipPyramid {
    #[inline]
    pub fn level_slice(&self, mip_level: u32) -> (&[u8], u32) {
        match mip_level {
            1 => (&self.level1, 8),
            2 => (&self.level2, 4),
            3 => (&self.level3, 2),
            _ => (&self.level4, 1),
        }
    }
}

#[inline]
fn srgb_u8_to_linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb_u8(l: f32) -> u8 {
    let c = l.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Downsample one tile level (`src_dim` -> `src_dim / 2`) strictly inside the tile boundary
/// using gamma-correct linear premultiplied-alpha averaging and optional cutout alpha-coverage preservation.
fn downsample_tile_level(
    src: &[u8],
    src_dim: usize,
    raw_dst: &mut [u8],
    dst: &mut [u8],
    is_cutout: bool,
    base_coverage: f32,
) {
    let dst_dim = src_dim / 2;
    let count = dst_dim * dst_dim;
    let mut raw_alphas = [0.0f32; 64]; // max 8x8 = 64

    for y in 0..dst_dim {
        for x in 0..dst_dim {
            let sx = x * 2;
            let sy = y * 2;
            let coords = [
                (sy * src_dim + sx) * 4,
                (sy * src_dim + sx + 1) * 4,
                ((sy + 1) * src_dim + sx) * 4,
                ((sy + 1) * src_dim + sx + 1) * 4,
            ];
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;
            let mut fallback_r = 0.0f32;
            let mut fallback_g = 0.0f32;
            let mut fallback_b = 0.0f32;

            for idx in coords {
                let lr = srgb_u8_to_linear(src[idx]);
                let lg = srgb_u8_to_linear(src[idx + 1]);
                let lb = srgb_u8_to_linear(src[idx + 2]);
                let a = src[idx + 3] as f32 / 255.0;
                sum_r += lr * a;
                sum_g += lg * a;
                sum_b += lb * a;
                sum_a += a;
                fallback_r += lr;
                fallback_g += lg;
                fallback_b += lb;
            }

            let (out_r, out_g, out_b) = if sum_a > 1e-5 {
                (sum_r / sum_a, sum_g / sum_a, sum_b / sum_a)
            } else {
                (fallback_r * 0.25, fallback_g * 0.25, fallback_b * 0.25)
            };

            let avg_a = (sum_a * 0.25).clamp(0.0, 1.0);
            let di = (y * dst_dim + x) * 4;
            let r_u8 = linear_to_srgb_u8(out_r);
            let g_u8 = linear_to_srgb_u8(out_g);
            let b_u8 = linear_to_srgb_u8(out_b);
            let a_u8 = (avg_a * 255.0).round().clamp(0.0, 255.0) as u8;
            raw_dst[di] = r_u8;
            raw_dst[di + 1] = g_u8;
            raw_dst[di + 2] = b_u8;
            raw_dst[di + 3] = a_u8;
            dst[di] = r_u8;
            dst[di + 1] = g_u8;
            dst[di + 2] = b_u8;
            dst[di + 3] = a_u8;
            raw_alphas[y * dst_dim + x] = avg_a;
        }
    }

    if is_cutout {
        if dst_dim == 1 {
            // Level 4 (1x1): preserve alpha above cutout cutoff for dense foliage/cutout tiles
            // while scaling sparse cutout tiles proportionally to their mip-0 coverage.
            let a = raw_alphas[0];
            if a > 1e-4 {
                let boosted = if base_coverage >= 0.35 {
                    a.max((base_coverage * 1.15).clamp(0.56, 1.0))
                } else {
                    (a * (base_coverage / a.max(0.05)).clamp(1.0, 1.8)).clamp(0.0, 1.0)
                };
                dst[3] = (boosted * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        } else {
            // Binary-search an alpha scale in [1.0, 3.0] so the fraction of texels passing
            // the 0.5 cutout threshold matches Level 0 coverage (`base_coverage`).
            let cov_at = |scale: f32| -> f32 {
                let mut pass = 0usize;
                for &a in &raw_alphas[..count] {
                    if (a * scale).min(1.0) >= 0.5 {
                        pass += 1;
                    }
                }
                pass as f32 / count as f32
            };
            let mut lo = 1.0f32;
            let mut hi = 3.0f32;
            if cov_at(1.0) < base_coverage {
                for _ in 0..8 {
                    let mid = 0.5 * (lo + hi);
                    if cov_at(mid) < base_coverage {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let scale = hi;
                for i in 0..count {
                    let boosted = (raw_alphas[i] * scale).clamp(0.0, 1.0);
                    dst[i * 4 + 3] = (boosted * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// Build Levels 1..=4 for a single 16x16 RGBA8 tile without ever touching neighboring atlas tiles.
pub fn generate_tile_mip_pyramid(
    tile16: &[u8; (TILE_SIZE * TILE_SIZE * 4) as usize],
) -> TileMipPyramid {
    let mut opaque = 0usize;
    let mut transparent = 0usize;
    for px in tile16.chunks_exact(4) {
        if px[3] >= 128 {
            opaque += 1;
        } else {
            transparent += 1;
        }
    }
    let is_cutout = opaque > 0 && transparent > 0;
    let base_coverage = opaque as f32 / ((TILE_SIZE * TILE_SIZE) as f32);

    let mut raw1 = [0u8; 8 * 8 * 4];
    let mut raw2 = [0u8; 4 * 4 * 4];
    let mut raw3 = [0u8; 2 * 2 * 4];
    let mut raw4 = [0u8; 4];
    let mut level1 = [0u8; 8 * 8 * 4];
    let mut level2 = [0u8; 4 * 4 * 4];
    let mut level3 = [0u8; 2 * 2 * 4];
    let mut level4 = [0u8; 4];

    downsample_tile_level(tile16, 16, &mut raw1, &mut level1, is_cutout, base_coverage);
    downsample_tile_level(&raw1, 8, &mut raw2, &mut level2, is_cutout, base_coverage);
    downsample_tile_level(&raw2, 4, &mut raw3, &mut level3, is_cutout, base_coverage);
    downsample_tile_level(&raw3, 2, &mut raw4, &mut level4, is_cutout, base_coverage);

    TileMipPyramid {
        level1,
        level2,
        level3,
        level4,
    }
}

/// Zero-bleed per-tile LabPBR 1.3 normal/AO/height mipmap pyramid (Levels 1..=4).
/// Averages reconstructed tangent normals and re-normalizes XY; linearly averages AO & Height.
pub fn generate_normal_tile_mip_pyramid(
    tile16: &[u8; (TILE_SIZE * TILE_SIZE * 4) as usize],
) -> TileMipPyramid {
    let downsample = |src: &[u8], src_dim: usize, dst: &mut [u8]| {
        let dst_dim = src_dim / 2;
        for y in 0..dst_dim {
            for x in 0..dst_dim {
                let mut nx_sum = 0.0f32;
                let mut ny_sum = 0.0f32;
                let mut nz_sum = 0.0f32;
                let mut ao_sum = 0.0f32;
                let mut h_sum = 0.0f32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let idx = ((y * 2 + dy) * src_dim + (x * 2 + dx)) * 4;
                        let t = rc_data::pbr::LabPbrNormalTexel::from_rgba8(
                            src[idx],
                            src[idx + 1],
                            src[idx + 2],
                            src[idx + 3],
                        );
                        nx_sum += t.normal[0];
                        ny_sum += t.normal[1];
                        nz_sum += t.normal[2];
                        ao_sum += t.ao;
                        h_sum += t.height;
                    }
                }
                let len = (nx_sum * nx_sum + ny_sum * ny_sum + nz_sum * nz_sum)
                    .sqrt()
                    .max(1e-5);
                let nx = (nx_sum / len).clamp(-1.0, 1.0);
                let ny = (ny_sum / len).clamp(-1.0, 1.0);
                let ao = (ao_sum * 0.25).clamp(0.0, 1.0);
                let h = (h_sum * 0.25).clamp(1.0 / 255.0, 1.0);
                let di = (y * dst_dim + x) * 4;
                dst[di] = ((nx * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[di + 1] = ((ny * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[di + 2] = (ao * 255.0).round().clamp(0.0, 255.0) as u8;
                dst[di + 3] = (h * 255.0).round().clamp(1.0, 255.0) as u8;
            }
        }
    };

    let mut level1 = [0u8; 8 * 8 * 4];
    let mut level2 = [0u8; 4 * 4 * 4];
    let mut level3 = [0u8; 2 * 2 * 4];
    let mut level4 = [0u8; 4];
    downsample(tile16, 16, &mut level1);
    downsample(&level1, 8, &mut level2);
    downsample(&level2, 4, &mut level3);
    downsample(&level3, 2, &mut level4);
    TileMipPyramid {
        level1,
        level2,
        level3,
        level4,
    }
}

/// Zero-bleed per-tile LabPBR 1.3 specular/material mipmap pyramid (Levels 1..=4).
/// Preserves metallic vs dielectric G-channel semantics and LabPBR `a==255 => emission=0` encoding.
pub fn generate_specular_tile_mip_pyramid(
    tile16: &[u8; (TILE_SIZE * TILE_SIZE * 4) as usize],
) -> TileMipPyramid {
    let downsample = |src: &[u8], src_dim: usize, dst: &mut [u8]| {
        let dst_dim = src_dim / 2;
        for y in 0..dst_dim {
            for x in 0..dst_dim {
                let mut smooth_sum = 0.0f32;
                let mut dielectric_g_sum = 0.0f32;
                let mut metal_count = 0u32;
                let mut last_metal_g = 230u8;
                let mut porosity_sum = 0.0f32;
                let mut sss_sum = 0.0f32;
                let mut emit_sum = 0.0f32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let idx = ((y * 2 + dy) * src_dim + (x * 2 + dx)) * 4;
                        let r = src[idx];
                        let g = src[idx + 1];
                        let b = src[idx + 2];
                        let a = src[idx + 3];
                        let t = rc_data::pbr::LabPbrSpecularTexel::from_rgba8(r, g, b, a);
                        smooth_sum += t.smoothness;
                        if g >= 230 {
                            metal_count += 1;
                            last_metal_g = g;
                        } else {
                            dielectric_g_sum += g as f32;
                        }
                        porosity_sum += t.porosity;
                        sss_sum += t.sss;
                        emit_sum += t.emission;
                    }
                }
                let out_r = ((smooth_sum * 0.25).clamp(0.0, 1.0) * 255.0).round() as u8;
                let out_g = if metal_count >= 2 {
                    last_metal_g
                } else {
                    let dc = (4 - metal_count).max(1) as f32;
                    (dielectric_g_sum / dc).round().clamp(0.0, 229.0) as u8
                };
                let avg_sss = (sss_sum * 0.25).clamp(0.0, 1.0);
                let avg_por = (porosity_sum * 0.25).clamp(0.0, 1.0);
                let out_b = if avg_sss > 0.004 {
                    65u8.saturating_add((avg_sss * 190.0).round() as u8)
                } else {
                    (avg_por * 64.0).round() as u8
                };
                let avg_emit = (emit_sum * 0.25).clamp(0.0, 1.0);
                let out_a = if avg_emit <= 0.004 {
                    255u8
                } else {
                    (avg_emit * 254.0).round().clamp(1.0, 254.0) as u8
                };
                let di = (y * dst_dim + x) * 4;
                dst[di] = out_r;
                dst[di + 1] = out_g;
                dst[di + 2] = out_b;
                dst[di + 3] = out_a;
            }
        }
    };

    let mut level1 = [0u8; 8 * 8 * 4];
    let mut level2 = [0u8; 4 * 4 * 4];
    let mut level3 = [0u8; 2 * 2 * 4];
    let mut level4 = [0u8; 4];
    downsample(tile16, 16, &mut level1);
    downsample(&level1, 8, &mut level2);
    downsample(&level2, 4, &mut level3);
    downsample(&level3, 2, &mut level4);
    TileMipPyramid {
        level1,
        level2,
        level3,
        level4,
    }
}
