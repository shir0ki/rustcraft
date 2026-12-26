//! Compact 16-byte high-precision packed vertex encoding (`[u32; 4]`) and octahedral normal codec.

use rc_world::{BlockShape, BlockTint, WindSway};

/// Compact 16-byte high-precision vertex ready for GPU upload and WGSL bit-unpacking.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PackedVertex {
    pub word0: u32,
    pub word1: u32,
    pub word2: u32,
    pub word3: u32,
}

const _: () = assert!(std::mem::size_of::<PackedVertex>() == 16);

/// Default per-vertex biome RGB8 multiplier (`0xFFFFFF` -> `(1.0, 1.0, 1.0)`).
pub const DEFAULT_VERTEX_BIOME_RGB: u32 = 0x00FF_FFFF;

/// Pack sRGB 8-bit `(r, g, b)` into `PackedVertex.word3` lower 24 bits (LSB-first `R | (G << 8) | (B << 16)`
/// matching `wgsl/terrain.wgsl` `vs_main` unpacking).
#[inline]
pub const fn pack_vertex_biome_rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// Convert a standard `0xRRGGBB` sRGB hex constant (e.g. birch `#80A755`) into `PackedVertex.word3` layout.
#[inline]
pub const fn pack_srgb_hex_to_word3(srgb_rrggbb: u32) -> u32 {
    let r = ((srgb_rrggbb >> 16) & 0xFF) as u8;
    let g = ((srgb_rrggbb >> 8) & 0xFF) as u8;
    let b = (srgb_rrggbb & 0xFF) as u8;
    pack_vertex_biome_rgb(r, g, b)
}

/// Convert a linear RGB `[f32; 3]` color into `PackedVertex.word3` sRGB8 layout (`pow(c, 1/2.2)`).
#[inline]
pub fn pack_linear_rgb_to_word3(rgb: [f32; 3]) -> u32 {
    #[inline]
    fn to_u8(c: f32) -> u8 {
        (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8
    }
    let packed = pack_vertex_biome_rgb(to_u8(rgb[0]), to_u8(rgb[1]), to_u8(rgb[2]));
    // Avoid colliding with the `0x00FFFFFF` unbaked sentinel when a valid biome tint is nearly white.
    if packed == DEFAULT_VERTEX_BIOME_RGB {
        0x00FE_FFFF
    } else {
        packed
    }
}

/// Encode a 3D unit normal into 14 bits (7-bit oct.x + 7-bit oct.y in `0..=126`, center `63`).
/// Exact for all 6 cardinal axes and < 0.5 deg error for arbitrary rotated faces.
pub fn encode_oct_normal(n: [f32; 3]) -> u32 {
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    let (nx, ny, nz) = if len > 1e-6 {
        (n[0] / len, n[1] / len, n[2] / len)
    } else {
        (0.0, 1.0, 0.0)
    };
    let inv_l1 = 1.0 / (nx.abs() + ny.abs() + nz.abs()).max(1e-6);
    let mut ox = nx * inv_l1;
    let mut oy = ny * inv_l1;
    if nz < 0.0 {
        let sx = if ox >= 0.0 { 1.0 } else { -1.0 };
        let sy = if oy >= 0.0 { 1.0 } else { -1.0 };
        let fx = (1.0 - oy.abs()) * sx;
        let fy = (1.0 - ox.abs()) * sy;
        ox = fx;
        oy = fy;
    }
    let qx = ((ox * 0.5 + 0.5) * 126.0).round().clamp(0.0, 126.0) as u32;
    let qy = ((oy * 0.5 + 0.5) * 126.0).round().clamp(0.0, 126.0) as u32;
    (qx & 0x7F) | ((qy & 0x7F) << 7)
}

/// Fast exact 14-bit octahedral encoding for the 6 cardinal face normal indices (`0..=5`).
#[inline]
pub const fn encode_cardinal_normal_idx(normal_idx: u32) -> u32 {
    match normal_idx & 0x07 {
        0 => 126 | (63 << 7),  // +X
        1 => 63 << 7,          // -X
        2 => 63 | (126 << 7),  // +Y
        3 => 63,               // -Y
        4 => 63 | (63 << 7),   // +Z
        _ => 126 | (126 << 7), // -Z
    }
}

/// Decode a 14-bit octahedral normal back into a normalized 3D vector.
#[inline]
pub fn decode_oct_normal(bits: u32) -> [f32; 3] {
    let qx = (bits & 0x7F).min(126) as f32;
    let qy = ((bits >> 7) & 0x7F).min(126) as f32;
    let ox = (qx / 126.0) * 2.0 - 1.0;
    let oy = (qy / 126.0) * 2.0 - 1.0;
    let oz = 1.0 - ox.abs() - oy.abs();
    let (nx, ny) = if oz < 0.0 {
        let sx = if ox >= 0.0 { 1.0 } else { -1.0 };
        let sy = if oy >= 0.0 { 1.0 } else { -1.0 };
        ((1.0 - oy.abs()) * sx, (1.0 - ox.abs()) * sy)
    } else {
        (ox, oy)
    };
    let len = (nx * nx + ny * ny + oz * oz).sqrt().max(1e-6);
    [nx / len, ny / len, oz / len]
}

#[inline]
fn encode_local_coord_10(v: f32) -> u32 {
    ((v + 1.0) * 32.0).round().clamp(0.0, 1023.0) as u32
}

#[inline]
fn encode_uv_9(v: f32) -> u32 {
    (v.clamp(0.0, 1.0) * 256.0).round().clamp(0.0, 256.0) as u32
}

#[inline]
const fn corner_uv_default(uv_corner: u32) -> [f32; 2] {
    match uv_corner & 0x03 {
        0 => [0.0, 1.0],
        1 => [1.0, 1.0],
        2 => [1.0, 0.0],
        _ => [0.0, 0.0],
    }
}

impl PackedVertex {
    /// Construct a 16-byte vertex directly from arbitrary model-space geometry
    /// (supports `-1.0..+17.0` sub-voxel coords, arbitrary 3D normals, sub-texel UVs, and per-vertex biome RGB8).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn from_model_vertex(
        pos: [f32; 3],
        normal: [f32; 3],
        uv: [f32; 2],
        ao: u32,
        texture_id: u16,
        direct_atlas: bool,
        tint: BlockTint,
        sky_light: u8,
        block_light: u8,
        biome_rgb: u32,
        extra_flags: u8,
    ) -> Self {
        let qx = encode_local_coord_10(pos[0]);
        let qy = encode_local_coord_10(pos[1]);
        let qz = encode_local_coord_10(pos[2]);
        let word0 =
            (qx & 0x3FF) | ((qy & 0x3FF) << 10) | ((qz & 0x3FF) << 20) | ((ao & 0x03) << 30);

        let qu = encode_uv_9(uv[0]);
        let qv = encode_uv_9(uv[1]);
        let oct_n = encode_oct_normal(normal);
        let word1 = (qu & 0x1FF) | ((qv & 0x1FF) << 9) | ((oct_n & 0x3FFF) << 18);

        let word2 = (texture_id as u32)
            | ((direct_atlas as u32) << 16)
            | (((tint as u32) & 0x03) << 17)
            | (((block_light as u32) & 0x0F) << 19)
            | (((sky_light as u32) & 0x0F) << 23);

        let word3 = (biome_rgb & 0x00FF_FFFF) | ((extra_flags as u32) << 24);
        Self {
            word0,
            word1,
            word2,
            word3,
        }
    }

    #[inline]
    pub fn pack(
        x: u32,
        y: u32,
        z: u32,
        normal_idx: u32,
        ao: u32,
        uv_corner: u32,
        texture_id: u16,
    ) -> Self {
        Self::pack_ex(
            x,
            y,
            z,
            normal_idx,
            ao,
            uv_corner,
            texture_id,
            false,
            BlockTint::None,
            false,
        )
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn pack_ex(
        x: u32,
        y: u32,
        z: u32,
        normal_idx: u32,
        ao: u32,
        uv_corner: u32,
        texture_id: u16,
        direct_atlas: bool,
        tint: BlockTint,
        half_y: bool,
    ) -> Self {
        Self::pack_lit(
            x,
            y,
            z,
            normal_idx,
            ao,
            uv_corner,
            texture_id,
            direct_atlas,
            tint,
            half_y,
            15,
            0,
        )
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn pack_lit(
        x: u32,
        y: u32,
        z: u32,
        normal_idx: u32,
        ao: u32,
        uv_corner: u32,
        texture_id: u16,
        direct_atlas: bool,
        tint: BlockTint,
        half_y: bool,
        sky_light: u8,
        block_light: u8,
    ) -> Self {
        Self::pack_sub(
            x,
            y,
            z,
            normal_idx,
            ao,
            uv_corner,
            texture_id,
            direct_atlas,
            tint,
            false,
            half_y,
            false,
            0,
            sky_light,
            block_light,
        )
    }

    /// Backwards-compatible sub-voxel packer that maps `half_x/y/z` and legacy `sub_mode` (`0..=15`)
    /// directly into 10-bit fixed-point local coordinates and 9-bit sub-texel UVs (no WGSL sub_mode branching).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn pack_sub(
        x: u32,
        y: u32,
        z: u32,
        normal_idx: u32,
        ao: u32,
        uv_corner: u32,
        texture_id: u16,
        direct_atlas: bool,
        tint: BlockTint,
        half_x: bool,
        half_y: bool,
        half_z: bool,
        sub_mode: u32,
        sky_light: u8,
        block_light: u8,
    ) -> Self {
        let rx = (x & 0x1F) as f32;
        let ry = (y & 0x1F) as f32;
        let rz = (z & 0x1F) as f32;
        let mut px = rx + if half_x { 0.5 } else { 0.0 };
        let mut py = ry + if half_y { 0.5 } else { 0.0 };
        let mut pz = rz + if half_z { 0.5 } else { 0.0 };
        let mut uv = corner_uv_default(uv_corner);

        match sub_mode & 0x0F {
            1 => py += 0.0625,
            2 => pz = rz + if half_z { 0.8125 } else { 0.1875 },
            3 => {
                px = rx + if half_x { 0.625 } else { 0.375 };
                pz = rz + if half_z { 0.625 } else { 0.375 };
            }
            4 => {
                px = rx + if half_x { 0.5625 } else { 0.4375 };
                py = ry + if half_y { 0.625 } else { 0.0 };
                pz = rz + if half_z { 0.5625 } else { 0.4375 };
                // Exact Mojang block/torch.png UVs: flame top (7..9, 6..8), stick+flame sides (7..9, 6..16)
                if (normal_idx & 0x07) == 2 {
                    uv = [0.4375 + uv[0] * 0.125, 0.375 + uv[1] * 0.125];
                } else {
                    uv = [0.4375 + uv[0] * 0.125, 0.375 + uv[1] * 0.625];
                }
            }
            5 => py += 0.1875,
            6 => {
                px = rx + if half_x { 0.6875 } else { 0.3125 };
                py = ry + if half_y { 0.5625 } else { 0.0 };
                pz = rz + if half_z { 0.6875 } else { 0.3125 };
            }
            7 => pz = rz + if half_z { 0.5625 } else { 0.4375 },
            8 => px = rx + if half_x { 0.5625 } else { 0.4375 },
            9 => {
                px = rx + if half_x { 0.5625 } else { 0.4375 };
                pz = rz + if half_z { 0.5625 } else { 0.4375 };
            }
            10 => px = rx + if half_x { 0.8125 } else { 0.1875 },
            11 => py += 0.25,
            12 => {
                px = rx + if half_x { 0.625 } else { 0.375 };
                py += 0.4375;
            }
            13 => {
                pz = rz + if half_z { 0.625 } else { 0.375 };
                py += 0.4375;
            }
            14 => {
                px = rx + if half_x { 0.625 } else { 0.375 };
                py += 0.25;
            }
            15 => {
                pz = rz + if half_z { 0.625 } else { 0.375 };
                py += 0.25;
            }
            _ => {}
        }

        let qx = encode_local_coord_10(px);
        let qy = encode_local_coord_10(py);
        let qz = encode_local_coord_10(pz);
        let word0 =
            (qx & 0x3FF) | ((qy & 0x3FF) << 10) | ((qz & 0x3FF) << 20) | ((ao & 0x03) << 30);

        let qu = encode_uv_9(uv[0]);
        let qv = encode_uv_9(uv[1]);
        let oct_n = encode_cardinal_normal_idx(normal_idx);
        let word1 = (qu & 0x1FF) | ((qv & 0x1FF) << 9) | ((oct_n & 0x3FFF) << 18);

        let word2 = (texture_id as u32)
            | ((direct_atlas as u32) << 16)
            | (((tint as u32) & 0x03) << 17)
            | (((block_light as u32) & 0x0F) << 19)
            | (((sky_light as u32) & 0x0F) << 23);

        Self {
            word0,
            word1,
            word2,
            word3: DEFAULT_VERTEX_BIOME_RGB,
        }
    }

    /// Stamp block-ID-agnostic material flags from `BlockProps` into `word2` bits 27..=31:
    /// - bit 27: `is_emissive` (`props.light_emission > 0`)
    /// - bit 28: `is_cross_plant` (`props.shape == BlockShape::CrossPlant`)
    /// - bit 29: `is_portal` (`props.is_portal`)
    /// - bit 30: `is_cutout` (`!props.opaque && !props.is_translucent`)
    /// - bit 31: `is_foliage_wind` (`props.tint == BlockTint::Foliage || props.shape == BlockShape::CrossPlant`)
    #[inline]
    pub fn with_props_flags(mut self, props: &rc_world::BlockProps) -> Self {
        let mut flags = 0u32;
        if props.light_emission > 0 {
            flags |= 1 << 27;
        }
        if props.shape == BlockShape::CrossPlant {
            flags |= 1 << 28;
        }
        if props.is_portal {
            flags |= 1 << 29;
        }
        if !props.opaque && !props.is_translucent {
            flags |= 1 << 30;
        }
        self.word2 |= flags;
        self
    }

    /// Force cutout alpha-discard (`word2` bit 30) on coplanar overlay quads (e.g. `grass_block_side_overlay`).
    #[inline]
    pub fn with_cutout(mut self, cutout: bool) -> Self {
        if cutout {
            self.word2 |= 1 << 30;
        }
        self
    }

    /// W19: Stamp anchor-aware shader-pack mode vertex wind animation flags (`word2` bit 31 + `word3` bits 29..=30)
    /// based on exact block-local height `rel_y` (`0.0..=1.0`):
    /// - `GroundRooted`: roots (`rel_y <= 0.15`) stay strictly static (`bit 31 = 0`); top sways (`mode 0`).
    /// - `TallUpper`: bottom (`rel_y <= 0.15`) matches lower-half top (`mode 0`); top bends further (`mode 1`, `0x20`).
    /// - `Hanging`: ceiling anchor (`rel_y >= 0.85`) stays strictly static; lower tip sways (`mode 2`, `0x40`).
    /// - `LilyPad`: gentle water bob (`mode 2`, `0x40`, distinguished by `tint_mode == Grass`).
    /// - `Leaves`: high-frequency small-amplitude branch flutter (`mode 3`, `0x60`).
    #[inline]
    pub fn with_wind_anchor(mut self, sway: WindSway, rel_y: f32) -> Self {
        let extra_mode: Option<u8> = match sway {
            WindSway::None => None,
            WindSway::GroundRooted => {
                if rel_y > 0.15 {
                    Some(0x00)
                } else {
                    None
                }
            }
            WindSway::TallUpper => {
                if rel_y > 0.15 {
                    Some(0x20)
                } else {
                    Some(0x00)
                }
            }
            WindSway::Hanging => {
                if rel_y < 0.85 {
                    Some(0x40)
                } else {
                    None
                }
            }
            WindSway::LilyPad => Some(0x40),
            WindSway::Leaves => Some(0x60),
        };
        if let Some(mode_bits) = extra_mode {
            self.word2 |= 1 << 31;
            let cur_extra = ((self.word3 >> 24) & 0xFF) as u8;
            // Preserve lower 5 bits (emissive/soul/redstone/amethyst) and only write bits 5..=6 when not a fluid.
            if (cur_extra & 0x80) == 0 {
                let merged = (cur_extra & 0x9F) | (mode_bits & 0x60);
                self.word3 = (self.word3 & 0x00FF_FFFF) | ((merged as u32) << 24);
            }
        } else {
            self.word2 &= !(1 << 31);
        }
        self
    }

    #[inline]
    pub fn with_raw_mat_flags(
        mut self,
        emissive: bool,
        cross_plant: bool,
        portal: bool,
        cutout: bool,
    ) -> Self {
        if emissive {
            self.word2 |= 1 << 27;
        }
        if cross_plant {
            self.word2 |= 1 << 28;
        }
        if portal {
            self.word2 |= 1 << 29;
        }
        if cutout {
            self.word2 |= 1 << 30;
        }
        self
    }

    #[inline]
    pub fn with_biome_rgb(mut self, rgb: u32) -> Self {
        self.word3 = (self.word3 & 0xFF00_0000) | (rgb & 0x00FF_FFFF);
        self
    }

    #[inline]
    pub fn with_extra_flags(mut self, extra: u8) -> Self {
        self.word3 = (self.word3 & 0x00FF_FFFF) | ((extra as u32) << 24);
        self
    }

    #[inline]
    pub fn position_f32(&self) -> [f32; 3] {
        let qx = (self.word0 & 0x3FF) as f32;
        let qy = ((self.word0 >> 10) & 0x3FF) as f32;
        let qz = ((self.word0 >> 20) & 0x3FF) as f32;
        [(qx - 32.0) / 32.0, (qy - 32.0) / 32.0, (qz - 32.0) / 32.0]
    }

    #[inline]
    pub fn position(&self) -> (u32, u32, u32) {
        let qx = self.word0 & 0x3FF;
        let qy = (self.word0 >> 10) & 0x3FF;
        let qz = (self.word0 >> 20) & 0x3FF;
        (
            qx.saturating_sub(32) / 32,
            qy.saturating_sub(32) / 32,
            qz.saturating_sub(32) / 32,
        )
    }

    #[inline]
    pub fn normal_f32(&self) -> [f32; 3] {
        decode_oct_normal((self.word1 >> 18) & 0x3FFF)
    }

    #[inline]
    pub fn normal_idx(&self) -> u32 {
        let n = self.normal_f32();
        let ax = n[0].abs();
        let ay = n[1].abs();
        let az = n[2].abs();
        if ax >= ay && ax >= az {
            if n[0] >= 0.0 { 0 } else { 1 }
        } else if ay >= ax && ay >= az {
            if n[1] >= 0.0 { 2 } else { 3 }
        } else if n[2] >= 0.0 {
            4
        } else {
            5
        }
    }

    #[inline]
    pub fn uv_f32(&self) -> [f32; 2] {
        let qu = (self.word1 & 0x1FF) as f32;
        let qv = ((self.word1 >> 9) & 0x1FF) as f32;
        [qu / 256.0, qv / 256.0]
    }

    #[inline]
    pub fn ao(&self) -> u32 {
        (self.word0 >> 30) & 0x03
    }

    #[inline]
    pub fn texture_id(&self) -> u16 {
        (self.word2 & 0xFFFF) as u16
    }

    #[inline]
    pub fn is_direct_atlas(&self) -> bool {
        ((self.word2 >> 16) & 1) != 0
    }

    #[inline]
    pub fn tint_bits(&self) -> u32 {
        (self.word2 >> 17) & 0x03
    }

    #[inline]
    pub fn block_light(&self) -> u8 {
        ((self.word2 >> 19) & 0x0F) as u8
    }

    #[inline]
    pub fn sky_light(&self) -> u8 {
        ((self.word2 >> 23) & 0x0F) as u8
    }

    #[inline]
    pub fn biome_rgb(&self) -> u32 {
        self.word3 & 0x00FF_FFFF
    }

    #[inline]
    pub fn extra_flags(&self) -> u8 {
        (self.word3 >> 24) as u8
    }
}

/// Generated geometry buffers for a single chunk section.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_vertex_roundtrip_is_16_bytes() {
        assert_eq!(std::mem::size_of::<PackedVertex>(), 16);
        let v = PackedVertex::pack(16, 12, 3, 2, 1, 3, 42);
        assert_eq!(v.position(), (16, 12, 3));
        assert_eq!(v.normal_idx(), 2);
        assert_eq!(v.ao(), 1);
        assert_eq!(v.texture_id(), 42);
        assert!(!v.is_direct_atlas());
        assert_eq!(v.biome_rgb(), DEFAULT_VERTEX_BIOME_RGB);

        let v2 = PackedVertex::pack_ex(4, 5, 6, 2, 3, 1, 1200, true, BlockTint::Grass, true);
        assert_eq!(v2.texture_id(), 1200);
        assert!(v2.is_direct_atlas());
        assert_eq!(v2.tint_bits(), BlockTint::Grass as u32);
        assert!((v2.position_f32()[1] - 5.5).abs() < 1e-4);

        let v3 = PackedVertex::from_model_vertex(
            [-0.5, 16.75, 8.125],
            [0.70710677, 0.0, 0.70710677],
            [0.4375, 0.625],
            2,
            777,
            true,
            BlockTint::Foliage,
            14,
            9,
            0x79C05A,
            0x3A,
        );
        let p = v3.position_f32();
        assert!((p[0] + 0.5).abs() < 1e-4);
        assert!((p[1] - 16.75).abs() < 1e-4);
        assert!((p[2] - 8.125).abs() < 1e-4);
        let n = v3.normal_f32();
        assert!((n[0] - 0.70710677).abs() < 0.03);
        assert!(n[1].abs() < 0.03);
        assert!((n[2] - 0.70710677).abs() < 0.03);
        let uv = v3.uv_f32();
        assert!((uv[0] - 0.4375).abs() < 1e-4);
        assert!((uv[1] - 0.625).abs() < 1e-4);
        assert_eq!(v3.sky_light(), 14);
        assert_eq!(v3.block_light(), 9);
        assert_eq!(v3.biome_rgb(), 0x79C05A);
        assert_eq!(v3.extra_flags(), 0x3A);
    }
}
