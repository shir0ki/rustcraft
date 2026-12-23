//! LabPBR 1.3 modern shader material channel decoder (`*_n.png` normal/AO/height
//! and `*_s.png` smoothness/F0/metal/porosity/SSS/emission) plus default block PBR presets.
//!
//! Zero external dependencies; designed for direct consumption by `wgpu` / WGSL PBR pipelines.

/// Hardcoded LabPBR 1.3 metallic presets encoded in the `G` channel (`230..=255`) of `*_s.png`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum HardcodedMetal {
    Iron,
    Gold,
    Aluminum,
    Chrome,
    Copper,
    Lead,
    Platinum,
    Silver,
    /// Reserved / custom metal code (`238..=255`).
    Custom(u8),
}

impl HardcodedMetal {
    /// Decode a LabPBR 1.3 `G` channel byte (`230..=255`) into its [`HardcodedMetal`] preset.
    #[inline]
    pub fn from_labpbr_g(g: u8) -> Option<Self> {
        match g {
            230 => Some(Self::Iron),
            231 => Some(Self::Gold),
            232 => Some(Self::Aluminum),
            233 => Some(Self::Chrome),
            234 => Some(Self::Copper),
            235 => Some(Self::Lead),
            236 => Some(Self::Platinum),
            237 => Some(Self::Silver),
            238..=255 => Some(Self::Custom(g)),
            _ => None,
        }
    }

    /// Physically-based linear RGB F0 reflectance for this metal.
    #[inline]
    pub fn f0_rgb(self) -> [f32; 3] {
        match self {
            Self::Iron => [0.56, 0.57, 0.58],
            Self::Gold => [1.00, 0.78, 0.34],
            Self::Aluminum => [0.91, 0.92, 0.92],
            Self::Chrome => [0.55, 0.56, 0.56],
            Self::Copper => [0.95, 0.64, 0.54],
            Self::Lead => [0.63, 0.62, 0.64],
            Self::Platinum => [0.67, 0.64, 0.58],
            Self::Silver => [0.97, 0.96, 0.91],
            Self::Custom(_) => [0.80, 0.80, 0.80],
        }
    }
}

/// Decoded LabPBR 1.3 `G` channel reflectance (dielectric scalar F0 vs hardcoded metal).
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum LabPbrReflectance {
    /// Dielectric surface (`g` in `0..=229`, `f0 = g / 255.0`).
    Dielectric { f0: f32 },
    /// Metallic conductor (`g` in `230..=255`).
    Metal(HardcodedMetal),
}

/// Decoded texel from a LabPBR 1.3 `*_n.png` normal/AO/height map.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LabPbrNormalTexel {
    /// Reconstructed unit tangent-space normal `[nx, ny, nz]` (`nz >= 0.0`).
    pub normal: [f32; 3],
    /// Pre-baked ambient occlusion (`0.0..=1.0`, from `B` channel).
    pub ao: f32,
    /// Parallax occlusion height (`0.0..=1.0`, from `A` channel; `0` maps to `1.0` per LabPBR 1.3).
    pub height: f32,
}

impl LabPbrNormalTexel {
    /// Decode a single RGBA8 texel from a LabPBR 1.3 `*_n.png` texture.
    #[inline]
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        let mut nx = (r as f32 / 255.0) * 2.0 - 1.0;
        let mut ny = (g as f32 / 255.0) * 2.0 - 1.0;
        let xy_sq = nx * nx + ny * ny;
        let nz = if xy_sq >= 1.0 {
            let inv = xy_sq.sqrt().recip();
            nx *= inv;
            ny *= inv;
            0.0
        } else {
            (1.0 - xy_sq).sqrt()
        };
        let ao = b as f32 / 255.0;
        let height = if a == 0 { 1.0 } else { a as f32 / 255.0 };
        Self {
            normal: [nx, ny, nz],
            ao,
            height,
        }
    }
}

/// Decoded texel from a LabPBR 1.3 `*_s.png` specular/material map.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LabPbrSpecularTexel {
    /// Linear smoothness in `[0.0, 1.0]` (from `R` channel).
    pub smoothness: f32,
    /// Perceptual roughness `(1.0 - smoothness)^2` per LabPBR 1.3.
    pub perceptual_roughness: f32,
    /// Dielectric F0 (`0..=229`) or hardcoded metal (`230..=255`) from `G` channel.
    pub reflectance: LabPbrReflectance,
    /// Surface porosity in `[0.0, 1.0]` (`B` in `0..=64`; `0.0` when `B >= 65`).
    pub porosity: f32,
    /// Subsurface scattering intensity in `[0.0, 1.0]` (`B` in `65..=255`; `0.0` when `B <= 64`).
    pub sss: f32,
    /// Self-emission in `[0.0, 1.0]` (`A` in `0..=254` maps linearly; `A == 255` is `0.0` per LabPBR 1.3).
    pub emission: f32,
}

impl LabPbrSpecularTexel {
    /// Decode a single RGBA8 texel from a LabPBR 1.3 `*_s.png` texture.
    #[inline]
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        let smoothness = r as f32 / 255.0;
        let one_minus = 1.0 - smoothness;
        let perceptual_roughness = one_minus * one_minus;

        let reflectance = if let Some(metal) = HardcodedMetal::from_labpbr_g(g) {
            LabPbrReflectance::Metal(metal)
        } else {
            LabPbrReflectance::Dielectric {
                f0: g as f32 / 255.0,
            }
        };

        let (porosity, sss) = if b <= 64 {
            (b as f32 / 64.0, 0.0)
        } else {
            (0.0, (b - 65) as f32 / 190.0)
        };

        let emission = if a == 255 { 0.0 } else { a as f32 / 254.0 };

        Self {
            smoothness,
            perceptual_roughness,
            reflectance,
            porosity,
            sss,
            emission,
        }
    }

    /// True if this texel encodes a metallic conductor (`G >= 230`).
    #[inline]
    pub fn is_metal(&self) -> bool {
        matches!(self.reflectance, LabPbrReflectance::Metal(_))
    }

    /// Linear RGB F0 reflectance for shading.
    #[inline]
    pub fn f0_rgb(&self) -> [f32; 3] {
        match self.reflectance {
            LabPbrReflectance::Dielectric { f0 } => [f0, f0, f0],
            LabPbrReflectance::Metal(m) => m.f0_rgb(),
        }
    }
}

/// Batch-decode a packed RGBA8 `*_n.png` buffer into [`LabPbrNormalTexel`]s.
///
/// Returns an error if `rgba.len()` is not a multiple of 4.
pub fn decode_labpbr_normal_buffer(rgba: &[u8]) -> Result<Vec<LabPbrNormalTexel>, String> {
    if rgba.len() % 4 != 0 {
        return Err(format!(
            "LabPBR normal RGBA8 buffer length {} is not a multiple of 4",
            rgba.len()
        ));
    }
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.chunks_exact(4) {
        out.push(LabPbrNormalTexel::from_rgba8(px[0], px[1], px[2], px[3]));
    }
    Ok(out)
}

/// Batch-decode a packed RGBA8 `*_s.png` buffer into [`LabPbrSpecularTexel`]s.
///
/// Returns an error if `rgba.len()` is not a multiple of 4.
pub fn decode_labpbr_specular_buffer(rgba: &[u8]) -> Result<Vec<LabPbrSpecularTexel>, String> {
    if rgba.len() % 4 != 0 {
        return Err(format!(
            "LabPBR specular RGBA8 buffer length {} is not a multiple of 4",
            rgba.len()
        ));
    }
    let mut out = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.chunks_exact(4) {
        out.push(LabPbrSpecularTexel::from_rgba8(px[0], px[1], px[2], px[3]));
    }
    Ok(out)
}

/// Default procedural PBR material preset when a resource pack lacks `*_s.png` / `*_n.png`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlockPbrPreset {
    pub smoothness: f32,
    pub perceptual_roughness: f32,
    pub reflectance: LabPbrReflectance,
    pub porosity: f32,
    pub sss: f32,
    pub emission: f32,
}

impl BlockPbrPreset {
    #[inline]
    const fn new(
        smoothness: f32,
        reflectance: LabPbrReflectance,
        porosity: f32,
        sss: f32,
        emission: f32,
    ) -> Self {
        let r = 1.0 - smoothness;
        Self {
            smoothness,
            perceptual_roughness: r * r,
            reflectance,
            porosity,
            sss,
            emission,
        }
    }
}

/// Look up a default Vanilla PBR preset for a block ID (accepts with or without `"minecraft:"`).
pub fn default_block_pbr_preset(block_id: &str) -> BlockPbrPreset {
    let key = block_id
        .trim()
        .strip_prefix("minecraft:")
        .unwrap_or(block_id.trim());

    // Emissive blocks
    if matches!(
        key,
        "glowstone" | "sea_lantern" | "shroomlight" | "lantern" | "soul_lantern" | "beacon" | "end_rod"
    ) {
        return BlockPbrPreset::new(0.45, LabPbrReflectance::Dielectric { f0: 0.04 }, 0.0, 0.25, 0.95);
    }
    if matches!(
        key,
        "lava" | "magma_block" | "torch" | "soul_torch" | "redstone_torch" | "redstone_wall_torch" | "redstone_lamp"
    ) {
        return BlockPbrPreset::new(0.25, LabPbrReflectance::Dielectric { f0: 0.04 }, 0.0, 0.0, 0.85);
    }
    if key == "crying_obsidian" {
        return BlockPbrPreset::new(0.60, LabPbrReflectance::Dielectric { f0: 0.05 }, 0.0, 0.0, 0.45);
    }
    if key == "obsidian" {
        return BlockPbrPreset::new(0.65, LabPbrReflectance::Dielectric { f0: 0.05 }, 0.0, 0.0, 0.0);
    }
    if key == "redstone_block" {
        return BlockPbrPreset::new(0.55, LabPbrReflectance::Dielectric { f0: 0.08 }, 0.0, 0.15, 0.35);
    }

    // Water & ice
    if key == "water" {
        return BlockPbrPreset::new(0.98, LabPbrReflectance::Dielectric { f0: 0.02 }, 0.0, 0.2, 0.0);
    }
    if matches!(key, "ice" | "packed_ice" | "blue_ice" | "frosted_ice") {
        return BlockPbrPreset::new(0.88, LabPbrReflectance::Dielectric { f0: 0.02 }, 0.0, 0.45, 0.0);
    }
    if key.contains("glass") {
        return BlockPbrPreset::new(0.95, LabPbrReflectance::Dielectric { f0: 0.04 }, 0.0, 0.0, 0.0);
    }

    // Metallic blocks
    if matches!(key, "iron_block" | "raw_iron_block" | "anvil" | "iron_bars" | "chain") {
        return BlockPbrPreset::new(0.75, LabPbrReflectance::Metal(HardcodedMetal::Iron), 0.0, 0.0, 0.0);
    }
    if matches!(key, "gold_block" | "raw_gold_block") {
        return BlockPbrPreset::new(0.82, LabPbrReflectance::Metal(HardcodedMetal::Gold), 0.0, 0.0, 0.0);
    }
    if key.contains("copper_block")
        || key.contains("cut_copper")
        || key == "raw_copper_block"
        || matches!(key, "exposed_copper" | "weathered_copper" | "oxidized_copper")
    {
        return BlockPbrPreset::new(0.70, LabPbrReflectance::Metal(HardcodedMetal::Copper), 0.0, 0.0, 0.0);
    }
    if key == "netherite_block" {
        return BlockPbrPreset::new(0.65, LabPbrReflectance::Metal(HardcodedMetal::Iron), 0.0, 0.0, 0.0);
    }
    if matches!(key, "diamond_block" | "emerald_block" | "amethyst_block") {
        return BlockPbrPreset::new(0.90, LabPbrReflectance::Dielectric { f0: 0.17 }, 0.0, 0.15, 0.0);
    }

    // Ores
    if key.ends_with("_ore") {
        return BlockPbrPreset::new(0.32, LabPbrReflectance::Dielectric { f0: 0.06 }, 0.25, 0.0, 0.0);
    }

    // Foliage / grass / vegetation (SSS enabled)
    if key.ends_with("_leaves")
        || matches!(key, "grass_block" | "short_grass" | "tall_grass" | "fern" | "moss_block" | "vine")
    {
        return BlockPbrPreset::new(0.18, LabPbrReflectance::Dielectric { f0: 0.03 }, 0.0, 0.65, 0.0);
    }

    // Stone / rock / porous terrain
    if key.contains("stone") || key.contains("deepslate") || key.contains("andesite") || key.contains("granite") || key.contains("diorite") {
        return BlockPbrPreset::new(0.18, LabPbrReflectance::Dielectric { f0: 0.04 }, 0.55, 0.0, 0.0);
    }
    if matches!(key, "dirt" | "coarse_dirt" | "sand" | "red_sand" | "gravel" | "clay" | "mud") {
        return BlockPbrPreset::new(0.10, LabPbrReflectance::Dielectric { f0: 0.03 }, 0.85, 0.0, 0.0);
    }

    // Default matte dielectric
    BlockPbrPreset::new(0.15, LabPbrReflectance::Dielectric { f0: 0.04 }, 0.40, 0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_texel_reconstructs_unit_nz_and_handles_zero_alpha_height() {
        // Flat normal (128, 128) -> near (0, 0, 1), AO=255 -> 1.0, height=0 -> 1.0 per LabPBR 1.3
        let flat = LabPbrNormalTexel::from_rgba8(128, 128, 255, 0);
        assert!(flat.normal[2] > 0.999);
        assert!((flat.ao - 1.0).abs() < 1e-6);
        assert!((flat.height - 1.0).abs() < 1e-6);

        // Extreme corner (255, 255) -> xy_sq = 2.0 > 1.0, clamped & normalized with nz == 0.0
        let extreme = LabPbrNormalTexel::from_rgba8(255, 255, 128, 64);
        let len = (extreme.normal[0].powi(2) + extreme.normal[1].powi(2) + extreme.normal[2].powi(2)).sqrt();
        assert!((len - 1.0).abs() < 1e-5);
        assert_eq!(extreme.normal[2], 0.0);
        assert!((extreme.height - 64.0 / 255.0).abs() < 1e-5);
    }

    #[test]
    fn specular_texel_respects_all_labpbr_1_3_thresholds() {
        // Dielectric boundary g=229, porosity boundary b=64, emission a=255 -> 0.0
        let d = LabPbrSpecularTexel::from_rgba8(128, 229, 64, 255);
        assert!(!d.is_metal());
        match d.reflectance {
            LabPbrReflectance::Dielectric { f0 } => assert!((f0 - 229.0 / 255.0).abs() < 1e-5),
            _ => panic!("expected dielectric at g=229"),
        }
        assert!((d.porosity - 1.0).abs() < 1e-6);
        assert_eq!(d.sss, 0.0);
        assert_eq!(d.emission, 0.0);

        // Metal boundary g=230 (Iron), SSS boundary b=65 (sss=0.0, porosity=0.0), max emission a=254 -> 1.0
        let m_iron = LabPbrSpecularTexel::from_rgba8(255, 230, 65, 254);
        assert!(m_iron.is_metal());
        assert_eq!(m_iron.reflectance, LabPbrReflectance::Metal(HardcodedMetal::Iron));
        assert_eq!(m_iron.perceptual_roughness, 0.0);
        assert_eq!(m_iron.porosity, 0.0);
        assert_eq!(m_iron.sss, 0.0);
        assert!((m_iron.emission - 1.0).abs() < 1e-6);

        // Gold g=231, full SSS b=255 -> 1.0, roughness at smoothness=0 -> 1.0
        let m_gold = LabPbrSpecularTexel::from_rgba8(0, 231, 255, 127);
        assert_eq!(m_gold.reflectance, LabPbrReflectance::Metal(HardcodedMetal::Gold));
        assert!((m_gold.perceptual_roughness - 1.0).abs() < 1e-6);
        assert!((m_gold.sss - 1.0).abs() < 1e-6);
        assert!((m_gold.emission - 127.0 / 254.0).abs() < 1e-6);
    }

    #[test]
    fn batch_decoders_validate_length_and_presets_cover_common_blocks() {
        assert!(decode_labpbr_normal_buffer(&[0u8; 5]).is_err());
        assert!(decode_labpbr_specular_buffer(&[0u8; 3]).is_err());

        let normals = decode_labpbr_normal_buffer(&[128, 128, 255, 0, 255, 128, 200, 128]).unwrap();
        assert_eq!(normals.len(), 2);
        let specs = decode_labpbr_specular_buffer(&[200, 231, 0, 255, 50, 10, 128, 254]).unwrap();
        assert_eq!(specs.len(), 2);
        assert!(specs[0].is_metal());
        assert_eq!(specs[0].emission, 0.0);
        assert!((specs[1].emission - 1.0).abs() < 1e-6);

        assert_eq!(
            default_block_pbr_preset("minecraft:gold_block").reflectance,
            LabPbrReflectance::Metal(HardcodedMetal::Gold)
        );
        assert!(default_block_pbr_preset("glowstone").emission > 0.9);
        assert!(default_block_pbr_preset("oak_leaves").sss > 0.5);
        assert!(default_block_pbr_preset("water").smoothness > 0.9);
        assert!(default_block_pbr_preset("redstone_torch").emission > 0.8);
        assert!(default_block_pbr_preset("redstone_block").emission > 0.3);
        assert!(default_block_pbr_preset("obsidian").smoothness > 0.6);
        assert_eq!(
            default_block_pbr_preset("exposed_copper").reflectance,
            LabPbrReflectance::Metal(HardcodedMetal::Copper)
        );
    }
}
