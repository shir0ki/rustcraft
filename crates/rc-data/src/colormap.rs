//! Vanilla Java Edition `26.4.1` 256×256 Biome Triangle Colormap Sampler
//! (`grass.png`, `foliage.png`, `dry_foliage.png`) with zero-asset analytic fallback
//! and exact Vanilla hard-coded biome tint overrides.

/// Colormap width & height in pixels (`256×256`).
pub const COLORMAP_DIM: usize = 256;

/// Expected byte length of a 256×256 RGBA8 colormap buffer (`262_144` bytes).
pub const COLORMAP_RGBA_BYTES: usize = COLORMAP_DIM * COLORMAP_DIM * 4;

/// Which Vanilla biome colormap texture is being sampled.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ColormapKind {
    Grass,
    Foliage,
    DryFoliage,
}

/// 256×256 Vanilla biome triangle colormap sampler.
#[derive(Clone, Debug)]
pub struct BiomeColormap {
    kind: ColormapKind,
    /// Optional exact 256×256 packed `0xRRGGBB` pixel table loaded from resource pack RGBA bytes.
    pixels_rgb: Option<Box<[u32; COLORMAP_DIM * COLORMAP_DIM]>>,
}

impl BiomeColormap {
    /// Create a zero-asset analytic fallback colormap matching Vanilla's triangle climate gradient.
    pub fn analytic_fallback(kind: ColormapKind) -> Self {
        Self {
            kind,
            pixels_rgb: None,
        }
    }

    /// Build a colormap from a raw 256×256 RGBA8 byte buffer (`262_144` bytes).
    pub fn from_rgba_256(kind: ColormapKind, rgba: &[u8]) -> Result<Self, String> {
        if rgba.len() != COLORMAP_RGBA_BYTES {
            return Err(format!(
                "expected {COLORMAP_RGBA_BYTES} RGBA bytes for 256x256 colormap, got {}",
                rgba.len()
            ));
        }
        let mut pixels = Box::new([0u32; COLORMAP_DIM * COLORMAP_DIM]);
        for (i, chunk) in rgba.chunks_exact(4).enumerate() {
            pixels[i] = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        }
        Ok(Self {
            kind,
            pixels_rgb: Some(pixels),
        })
    }

    #[inline]
    pub fn kind(&self) -> ColormapKind {
        self.kind
    }

    /// Map `(temperature, downfall)` to Vanilla 256×256 colormap pixel coordinates `(x, y)`.
    ///
    /// Exact Vanilla formula:
    /// - `temp = clamp(temperature, 0.0, 1.0)`
    /// - `adj_downfall = clamp(downfall, 0.0, 1.0) * temp`
    /// - `x = floor((1.0 - temp) * 255.0)`
    /// - `y = floor((1.0 - adj_downfall) * 255.0)`
    #[inline]
    pub fn climate_to_pixel(temperature: f32, downfall: f32) -> (usize, usize) {
        let temp = if temperature.is_finite() {
            (temperature as f64).clamp(0.0, 1.0)
        } else {
            0.5
        };
        let down = if downfall.is_finite() {
            (downfall as f64).clamp(0.0, 1.0)
        } else {
            0.5
        };
        let adj_down = down * temp;
        let x = (((1.0 - temp) * 255.0) as usize).min(255);
        let y = (((1.0 - adj_down) * 255.0) as usize).min(255);
        (x, y)
    }

    /// Sample raw packed `0xRRGGBB` sRGB color from the 256×256 colormap without biome overrides.
    #[inline]
    pub fn sample_raw_srgb(&self, temperature: f32, downfall: f32) -> u32 {
        let (x, y) = Self::climate_to_pixel(temperature, downfall);
        if let Some(ref pixels) = self.pixels_rgb {
            pixels[y * COLORMAP_DIM + x]
        } else {
            analytic_triangle_srgb(self.kind, x, y)
        }
    }

    /// Sample final `0xRRGGBB` sRGB tint for `biome_id`, applying Vanilla `26.4.1` hard-coded
    /// biome overrides (`dark_forest`, `swamp`, `mangrove_swamp`, `badlands`, `cherry_grove`,
    /// `pale_garden`).
    pub fn sample_biome_srgb(
        &self,
        biome_id: &str,
        temperature: f32,
        downfall: f32,
        world_x: i32,
        world_z: i32,
    ) -> u32 {
        let key = biome_id
            .trim()
            .strip_prefix("minecraft:")
            .unwrap_or(biome_id.trim());
        let base = self.sample_raw_srgb(temperature, downfall);

        match key {
            "dark_forest" => match self.kind {
                ColormapKind::Grass => ((base & 0xFEFEFE) + 0x28340A) >> 1,
                ColormapKind::Foliage | ColormapKind::DryFoliage => base,
            },
            "swamp" => match self.kind {
                ColormapKind::Grass => {
                    if swamp_warm_patch(world_x, world_z) {
                        0x6A7039
                    } else {
                        0x4C763C
                    }
                }
                ColormapKind::Foliage => 0x6A7039,
                ColormapKind::DryFoliage => 0x7B5334,
            },
            "mangrove_swamp" => match self.kind {
                ColormapKind::Grass => {
                    if swamp_warm_patch(world_x, world_z) {
                        0x6A7039
                    } else {
                        0x4C763C
                    }
                }
                ColormapKind::Foliage => 0x8DB127,
                ColormapKind::DryFoliage => 0x7B5334,
            },
            "badlands" | "eroded_badlands" | "wooded_badlands" => match self.kind {
                ColormapKind::Grass => 0x90814D,
                ColormapKind::Foliage | ColormapKind::DryFoliage => 0x9E814D,
            },
            "cherry_grove" => match self.kind {
                ColormapKind::Grass | ColormapKind::Foliage => 0xB6DB61,
                ColormapKind::DryFoliage => base,
            },
            "pale_garden" => match self.kind {
                ColormapKind::Grass => 0x778272,
                ColormapKind::Foliage => 0x878D76,
                ColormapKind::DryFoliage => 0xA0A69C,
            },
            _ => base,
        }
    }

    /// Sample final linear RGB `[f32; 3]` tint for direct GPU / shader consumption.
    #[inline]
    pub fn sample_biome_linear(
        &self,
        biome_id: &str,
        temperature: f32,
        downfall: f32,
        world_x: i32,
        world_z: i32,
    ) -> [f32; 3] {
        srgb_u32_to_linear(self.sample_biome_srgb(
            biome_id,
            temperature,
            downfall,
            world_x,
            world_z,
        ))
    }
}

#[inline]
fn srgb_channel_to_linear(c: u32) -> f32 {
    let s = (c & 0xFF) as f32 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Convert packed 24-bit sRGB (`0xRRGGBB`) to linear RGB `[f32; 3]` using the exact IEC 61966-2-1 sRGB EOTF.
#[inline]
pub fn srgb_u32_to_linear(rgb: u32) -> [f32; 3] {
    [
        srgb_channel_to_linear(rgb >> 16),
        srgb_channel_to_linear(rgb >> 8),
        srgb_channel_to_linear(rgb),
    ]
}

/// Returns true for Vanilla swamp biomes that apply per-coordinate two-tone grass noise.
#[inline]
pub fn is_swamp_biome_id(biome_id: &str) -> bool {
    let key = biome_id
        .trim()
        .strip_prefix("minecraft:")
        .unwrap_or(biome_id.trim());
    matches!(key, "swamp" | "mangrove_swamp")
}

/// Deterministic smooth low-frequency swamp two-tone selector (`0x4C763C` vs `0x6A7039`).
#[inline]
pub fn swamp_warm_patch(world_x: i32, world_z: i32) -> bool {
    let fx = world_x as f32 * 0.0225;
    let fz = world_z as f32 * 0.0225;
    let n = (fx.sin() * fz.cos()) + 0.5 * ((fx * 2.1 + 0.7).cos() * (fz * 1.9 - 0.4).sin());
    n < -0.1
}

/// Built-in zero-asset analytic triangle gradient matching Vanilla's 3-corner climate corners:
/// - Hot + Wet `(x=0, y=0)`: vibrant jungle green
/// - Hot + Dry `(x=0, y=255)`: dry savanna/desert olive-gold
/// - Cold `(x=255, y=255)`: cool snowy/taiga teal-green
fn analytic_triangle_srgb(kind: ColormapKind, x: usize, y: usize) -> u32 {
    let u = (x as f32) / 255.0; // 1.0 - temp
    let v = (y as f32) / 255.0; // 1.0 - adj_downfall

    // Barycentric weights on the lower-left Vanilla triangle (v >= u):
    // w_cold = u, w_wet = (1 - v), w_dry = (v - u).max(0)
    let w_cold = u.clamp(0.0, 1.0);
    let w_wet = (1.0 - v).clamp(0.0, 1.0);
    let w_dry = (v - u).max(0.0);
    let sum = (w_cold + w_wet + w_dry).max(1e-5);
    let (wc, ww, wd) = (w_cold / sum, w_wet / sum, w_dry / sum);

    let (wet_rgb, dry_rgb, cold_rgb): ([f32; 3], [f32; 3], [f32; 3]) = match kind {
        ColormapKind::Grass => (
            [0x59 as f32, 0xC9 as f32, 0x3C as f32], // Jungle vibrant green
            [0xBF as f32, 0xB7 as f32, 0x55 as f32], // Desert/Savanna dry grass
            [0x80 as f32, 0xB4 as f32, 0x97 as f32], // Snowy/Taiga cool grass
        ),
        ColormapKind::Foliage => (
            [0x30 as f32, 0xBB as f32, 0x0B as f32], // Jungle foliage
            [0xAE as f32, 0xA4 as f32, 0x2A as f32], // Dry savanna foliage
            [0x60 as f32, 0xA1 as f32, 0x7B as f32], // Cold spruce/taiga foliage
        ),
        ColormapKind::DryFoliage => (
            [0x7B as f32, 0x53 as f32, 0x34 as f32], // Warm wet leaf litter
            [0xA3 as f32, 0x7B as f32, 0x46 as f32], // Dry arid leaf litter
            [0x88 as f32, 0x79 as f32, 0x62 as f32], // Cold desaturated leaf litter
        ),
    };

    let r = (wet_rgb[0] * ww + dry_rgb[0] * wd + cold_rgb[0] * wc)
        .round()
        .clamp(0.0, 255.0) as u32;
    let g = (wet_rgb[1] * ww + dry_rgb[1] * wd + cold_rgb[1] * wc)
        .round()
        .clamp(0.0, 255.0) as u32;
    let b = (wet_rgb[2] * ww + dry_rgb[2] * wd + cold_rgb[2] * wc)
        .round()
        .clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climate_coordinates_clamp_and_map_exactly_to_vanilla_formula() {
        // Hot + wet (temp >= 1.0, down >= 1.0) -> (0, 0)
        assert_eq!(BiomeColormap::climate_to_pixel(2.0, 1.5), (0, 0));
        // Cold (temp <= 0.0) -> adj_downfall = 0 -> (255, 255)
        assert_eq!(BiomeColormap::climate_to_pixel(-0.5, 0.9), (255, 255));
        // Plains (temp=0.8, down=0.4): exact Vanilla Java IEEE-754 truncation -> (50, 173)
        assert_eq!(BiomeColormap::climate_to_pixel(0.8, 0.4), (50, 173));
        // NaN guarded safely
        assert_eq!(
            BiomeColormap::climate_to_pixel(f32::NAN, f32::INFINITY),
            (127, 191)
        );
    }

    #[test]
    fn rgba_256_buffer_samples_exact_pixel_and_rejects_wrong_size() {
        assert!(BiomeColormap::from_rgba_256(ColormapKind::Grass, &[0u8; 100]).is_err());

        let mut rgba = vec![0u8; COLORMAP_RGBA_BYTES];
        // Write exact color 0x91BD59 at Plains pixel (50, 173)
        let idx = (173 * COLORMAP_DIM + 50) * 4;
        rgba[idx] = 0x91;
        rgba[idx + 1] = 0xBD;
        rgba[idx + 2] = 0x59;
        rgba[idx + 3] = 0xFF;

        let map = BiomeColormap::from_rgba_256(ColormapKind::Grass, &rgba).expect("valid 256x256");
        assert_eq!(
            map.sample_biome_srgb("minecraft:plains", 0.8, 0.4, 0, 0),
            0x91BD59
        );

        // Dark forest formula: ((0x91BD59 & 0xFEFEFE) + 0x28340A) >> 1
        let expected_dark = ((0x91BD59u32 & 0xFEFEFE) + 0x28340A) >> 1;
        assert_eq!(
            map.sample_biome_srgb("minecraft:dark_forest", 0.8, 0.4, 0, 0),
            expected_dark
        );
    }

    #[test]
    fn special_biome_overrides_and_linear_conversion_match_26_4_1() {
        let grass = BiomeColormap::analytic_fallback(ColormapKind::Grass);
        let foliage = BiomeColormap::analytic_fallback(ColormapKind::Foliage);
        let dry = BiomeColormap::analytic_fallback(ColormapKind::DryFoliage);

        // Badlands fixed colors
        assert_eq!(
            grass.sample_biome_srgb("badlands", 2.0, 0.0, 0, 0),
            0x90814D
        );
        assert_eq!(
            foliage.sample_biome_srgb("minecraft:wooded_badlands", 2.0, 0.0, 0, 0),
            0x9E814D
        );

        // Cherry grove & Pale garden 26.4.1 fixed colors
        assert_eq!(
            grass.sample_biome_srgb("cherry_grove", 0.5, 0.8, 0, 0),
            0xB6DB61
        );
        assert_eq!(
            foliage.sample_biome_srgb("minecraft:cherry_grove", 0.5, 0.8, 0, 0),
            0xB6DB61
        );
        assert_eq!(
            grass.sample_biome_srgb("pale_garden", 0.7, 0.8, 0, 0),
            0x778272
        );
        assert_eq!(
            foliage.sample_biome_srgb("pale_garden", 0.7, 0.8, 0, 0),
            0x878D76
        );
        assert_eq!(
            dry.sample_biome_srgb("minecraft:pale_garden", 0.7, 0.8, 0, 0),
            0xA0A69C
        );

        // Swamp produces both vanilla tones across coordinates
        let mut saw_warm = false;
        let mut saw_cool = false;
        for x in (0..200).step_by(5) {
            for z in (0..200).step_by(5) {
                match grass.sample_biome_srgb("minecraft:swamp", 0.8, 0.9, x, z) {
                    0x6A7039 => saw_warm = true,
                    0x4C763C => saw_cool = true,
                    other => panic!("unexpected swamp color: {other:#x}"),
                }
            }
        }
        assert!(
            saw_warm && saw_cool,
            "swamp must produce both vanilla tones"
        );
        assert_eq!(
            foliage.sample_biome_srgb("mangrove_swamp", 0.8, 0.9, 0, 0),
            0x8DB127
        );

        let lin = grass.sample_biome_linear("pale_garden", 0.7, 0.8, 0, 0);
        assert!(
            lin.iter()
                .all(|&c| c.is_finite() && (0.0..=1.0).contains(&c))
        );
    }
}
