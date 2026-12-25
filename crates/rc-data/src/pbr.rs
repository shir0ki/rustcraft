//! LabPBR 1.3 modern shader material channel decoder (`*_n.png` normal/AO/height
//! and `*_s.png` smoothness/F0/metal/porosity/SSS/emission), default block PBR presets,
//! and procedural per-texel LabPBR 1.3 tile synthesizer for Vanilla textures without PBR packs.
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

    /// Encode this [`HardcodedMetal`] back to its LabPBR 1.3 `G` channel byte (`230..=255`).
    #[inline]
    pub const fn to_labpbr_g(self) -> u8 {
        match self {
            Self::Iron => 230,
            Self::Gold => 231,
            Self::Aluminum => 232,
            Self::Chrome => 233,
            Self::Copper => 234,
            Self::Lead => 235,
            Self::Platinum => 236,
            Self::Silver => 237,
            Self::Custom(g) => {
                if g >= 230 {
                    g
                } else {
                    238
                }
            }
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

impl LabPbrReflectance {
    /// Encode reflectance to a LabPBR 1.3 `G` channel byte (`0..=229` dielectric, `230..=255` metal).
    #[inline]
    pub fn to_labpbr_g(self) -> u8 {
        match self {
            Self::Dielectric { f0 } => (f0.clamp(0.0, 229.0 / 255.0) * 255.0).round() as u8,
            Self::Metal(m) => m.to_labpbr_g(),
        }
    }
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

    /// Encode this preset to a single LabPBR 1.3 `*_s.png` RGBA8 texel.
    #[inline]
    pub fn to_labpbr_specular_rgba8(self) -> [u8; 4] {
        encode_labpbr_specular(
            self.smoothness,
            self.reflectance,
            self.porosity,
            self.sss,
            self.emission,
        )
    }
}

#[inline]
fn encode_labpbr_specular(
    smoothness: f32,
    reflectance: LabPbrReflectance,
    porosity: f32,
    sss: f32,
    emission: f32,
) -> [u8; 4] {
    let r = (smoothness.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = reflectance.to_labpbr_g();
    let b = if sss > 0.004 {
        65u8.saturating_add((sss.clamp(0.0, 1.0) * 190.0).round() as u8)
    } else {
        (porosity.clamp(0.0, 1.0) * 64.0).round() as u8
    };
    let a = if emission <= 0.004 {
        255u8
    } else {
        (emission.clamp(0.0, 1.0) * 254.0).round().clamp(1.0, 254.0) as u8
    };
    [r, g, b, a]
}

/// Normalize a texture or block key (e.g. `"block/oak_log_top"`, `"minecraft:gold_block"`)
/// into a canonical block stem for PBR rule lookup.
fn normalize_pbr_key(raw: &str) -> &str {
    let mut k = raw.trim();
    if let Some(rest) = k.strip_prefix("minecraft:") {
        k = rest;
    }
    if let Some(rest) = k.strip_prefix("block/") {
        k = rest;
    } else if let Some(rest) = k.strip_prefix("item/") {
        k = rest;
    }
    k
}

/// Strip directional/state texture suffixes (`_top`, `_side`, `_bottom`, `_front`, `_on`, etc.)
/// to resolve the base block name for PBR presets.
fn strip_face_suffix(k: &str) -> &str {
    for suffix in [
        "_top", "_bottom", "_side", "_front", "_back", "_end", "_inside", "_inner", "_outer",
        "_still", "_flow", "_overlay", "_on", "_lit",
    ] {
        if let Some(stem) = k.strip_suffix(suffix) {
            if !stem.is_empty() {
                return stem;
            }
        }
    }
    k
}

/// Look up a default Vanilla PBR preset for a block ID (accepts with or without `"minecraft:"` or `"block/"`).
pub fn default_block_pbr_preset(block_id: &str) -> BlockPbrPreset {
    let key = normalize_pbr_key(block_id);
    let base = strip_face_suffix(key);

    // Emissive blocks
    if matches!(
        base,
        "glowstone"
            | "sea_lantern"
            | "shroomlight"
            | "lantern"
            | "soul_lantern"
            | "beacon"
            | "end_rod"
    ) {
        return BlockPbrPreset::new(
            0.45,
            LabPbrReflectance::Dielectric { f0: 0.04 },
            0.0,
            0.25,
            0.95,
        );
    }
    if matches!(
        base,
        "lava"
            | "magma"
            | "magma_block"
            | "torch"
            | "soul_torch"
            | "redstone_torch"
            | "redstone_wall_torch"
            | "redstone_lamp"
            | "jack_o_lantern"
    ) {
        let emit = if key == "redstone_lamp" || key.ends_with("_off") {
            0.0
        } else {
            0.85
        };
        return BlockPbrPreset::new(
            0.25,
            LabPbrReflectance::Dielectric { f0: 0.04 },
            0.0,
            0.0,
            emit,
        );
    }
    if base == "crying_obsidian" {
        return BlockPbrPreset::new(
            0.60,
            LabPbrReflectance::Dielectric { f0: 0.05 },
            0.0,
            0.0,
            0.45,
        );
    }
    if base == "obsidian" {
        return BlockPbrPreset::new(
            0.65,
            LabPbrReflectance::Dielectric { f0: 0.05 },
            0.0,
            0.0,
            0.0,
        );
    }
    if base == "redstone_block" {
        return BlockPbrPreset::new(
            0.55,
            LabPbrReflectance::Dielectric { f0: 0.08 },
            0.0,
            0.15,
            0.35,
        );
    }

    // Water & ice
    if base == "water" {
        return BlockPbrPreset::new(
            0.98,
            LabPbrReflectance::Dielectric { f0: 0.02 },
            0.0,
            0.2,
            0.0,
        );
    }
    if matches!(base, "ice" | "packed_ice" | "blue_ice" | "frosted_ice") {
        return BlockPbrPreset::new(
            0.88,
            LabPbrReflectance::Dielectric { f0: 0.02 },
            0.0,
            0.45,
            0.0,
        );
    }
    if base.contains("glass") {
        return BlockPbrPreset::new(
            0.95,
            LabPbrReflectance::Dielectric { f0: 0.04 },
            0.0,
            0.0,
            0.0,
        );
    }

    // Metallic blocks
    if matches!(
        base,
        "iron_block"
            | "raw_iron_block"
            | "anvil"
            | "chipped_anvil"
            | "damaged_anvil"
            | "iron_bars"
            | "chain"
            | "iron_door"
            | "iron_trapdoor"
            | "cauldron"
            | "hopper"
    ) {
        return BlockPbrPreset::new(
            0.75,
            LabPbrReflectance::Metal(HardcodedMetal::Iron),
            0.0,
            0.0,
            0.0,
        );
    }
    if matches!(base, "gold_block" | "raw_gold_block") {
        return BlockPbrPreset::new(
            0.82,
            LabPbrReflectance::Metal(HardcodedMetal::Gold),
            0.0,
            0.0,
            0.0,
        );
    }
    if base.contains("copper_block")
        || base.contains("cut_copper")
        || base.contains("copper_grate")
        || base.contains("copper_bulb")
        || base.contains("chiseled_copper")
        || base == "raw_copper_block"
        || matches!(
            base,
            "exposed_copper" | "weathered_copper" | "oxidized_copper"
        )
    {
        let smooth = if base.contains("oxidized") {
            0.35
        } else if base.contains("weathered") {
            0.50
        } else if base.contains("exposed") {
            0.60
        } else {
            0.74
        };
        return BlockPbrPreset::new(
            smooth,
            LabPbrReflectance::Metal(HardcodedMetal::Copper),
            0.0,
            0.0,
            0.0,
        );
    }
    if base == "netherite_block" {
        return BlockPbrPreset::new(
            0.68,
            LabPbrReflectance::Metal(HardcodedMetal::Iron),
            0.0,
            0.0,
            0.0,
        );
    }
    if matches!(
        base,
        "diamond_block"
            | "emerald_block"
            | "amethyst_block"
            | "budding_amethyst"
            | "lapis_block"
            | "quartz_block"
    ) {
        return BlockPbrPreset::new(
            0.90,
            LabPbrReflectance::Dielectric { f0: 0.17 },
            0.0,
            0.15,
            0.0,
        );
    }

    // Ores
    if base.ends_with("_ore") || base == "ancient_debris" || base == "gilded_blackstone" {
        return BlockPbrPreset::new(
            0.32,
            LabPbrReflectance::Dielectric { f0: 0.06 },
            0.25,
            0.0,
            0.0,
        );
    }

    // Foliage / grass / vegetation (SSS enabled)
    if base.ends_with("_leaves")
        || matches!(
            base,
            "grass_block"
                | "short_grass"
                | "tall_grass"
                | "fern"
                | "moss_block"
                | "vine"
                | "azalea_leaves"
        )
    {
        return BlockPbrPreset::new(
            0.18,
            LabPbrReflectance::Dielectric { f0: 0.03 },
            0.0,
            0.65,
            0.0,
        );
    }

    // Stone / rock / bricks / porous terrain
    if base.contains("stone")
        || base.contains("deepslate")
        || base.contains("andesite")
        || base.contains("granite")
        || base.contains("diorite")
        || base.contains("brick")
        || base.contains("cobble")
        || base.contains("basalt")
        || base.contains("tuff")
        || base.contains("prismarine")
    {
        return BlockPbrPreset::new(
            0.18,
            LabPbrReflectance::Dielectric { f0: 0.04 },
            0.55,
            0.0,
            0.0,
        );
    }
    if matches!(
        base,
        "dirt"
            | "coarse_dirt"
            | "sand"
            | "red_sand"
            | "gravel"
            | "clay"
            | "mud"
            | "soul_sand"
            | "soul_soil"
    ) {
        return BlockPbrPreset::new(
            0.10,
            LabPbrReflectance::Dielectric { f0: 0.03 },
            0.85,
            0.0,
            0.0,
        );
    }

    // Default matte dielectric
    BlockPbrPreset::new(
        0.15,
        LabPbrReflectance::Dielectric { f0: 0.04 },
        0.40,
        0.0,
        0.0,
    )
}

/// Relief strength (0.0 = flat, 1.0 = deep cobblestone/brick crevices) for procedural height & normal synthesis.
fn relief_depth_for_key(base: &str) -> f32 {
    if base == "water"
        || base.contains("glass")
        || matches!(
            base,
            "ice" | "packed_ice" | "blue_ice" | "frosted_ice" | "barrier"
        )
    {
        return 0.06;
    }
    if base.contains("cobble")
        || base.contains("brick")
        || base.contains("chiseled")
        || base.contains("deepslate")
        || base.contains("blackstone")
        || base.ends_with("_ore")
        || base == "ancient_debris"
        || base == "gilded_blackstone"
        || base.contains("log")
        || base.contains("planks")
        || base.contains("prismarine")
    {
        return 0.82;
    }
    if base.contains("stone")
        || base.contains("granite")
        || base.contains("diorite")
        || base.contains("andesite")
        || base.contains("tuff")
        || base.contains("basalt")
        || base.contains("netherrack")
        || base.contains("gravel")
    {
        return 0.58;
    }
    if base.ends_with("_block") || base.contains("copper") || base.contains("obsidian") {
        return 0.36;
    }
    if base.ends_with("_leaves")
        || base.contains("grass")
        || base.contains("dirt")
        || base.contains("sand")
    {
        return 0.32;
    }
    0.26
}

/// Classify whether a texel `(r, g, b)` on an ore block belongs to the mineral crystal vein
/// rather than the matte stone/deepslate/netherrack host rock.
fn detect_ore_mineral_texel(
    base: &str,
    r: f32,
    g: f32,
    b: f32,
    luma: f32,
) -> Option<(f32, LabPbrReflectance, f32)> {
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let sat = if max_c > 1e-4 {
        (max_c - min_c) / max_c
    } else {
        0.0
    };

    if base.contains("gold_ore") || base == "gilded_blackstone" {
        if sat > 0.28 && r > b * 1.35 && g > b * 1.12 {
            return Some((0.86, LabPbrReflectance::Metal(HardcodedMetal::Gold), 0.0));
        }
    } else if base.contains("iron_ore") {
        if (sat > 0.14 && r > b * 1.15 && luma > 0.42) || (r > 0.62 && g > 0.52 && b < 0.50) {
            return Some((0.76, LabPbrReflectance::Metal(HardcodedMetal::Iron), 0.0));
        }
    } else if base.contains("copper_ore") {
        if sat > 0.24 && ((r > b * 1.25) || (g > r * 1.12 && b > r * 1.02)) {
            return Some((0.72, LabPbrReflectance::Metal(HardcodedMetal::Copper), 0.0));
        }
    } else if base.contains("diamond_ore") {
        if sat > 0.24 && b > r * 1.20 && g > r * 1.15 {
            return Some((0.94, LabPbrReflectance::Dielectric { f0: 0.17 }, 0.0));
        }
    } else if base.contains("emerald_ore") {
        if sat > 0.28 && g > r * 1.25 && g > b * 1.15 {
            return Some((0.92, LabPbrReflectance::Dielectric { f0: 0.16 }, 0.0));
        }
    } else if base.contains("redstone_ore") {
        if sat > 0.30 && r > g * 1.38 && r > b * 1.38 {
            return Some((0.72, LabPbrReflectance::Dielectric { f0: 0.10 }, 0.68));
        }
    } else if base.contains("lapis_ore") {
        if sat > 0.28 && b > r * 1.30 && b > g * 1.15 {
            return Some((0.78, LabPbrReflectance::Dielectric { f0: 0.10 }, 0.0));
        }
    } else if base.contains("quartz_ore") {
        if luma > 0.62 && sat < 0.22 {
            return Some((0.85, LabPbrReflectance::Dielectric { f0: 0.09 }, 0.0));
        }
    } else if base.contains("coal_ore") {
        if luma < 0.24 && sat < 0.18 {
            return Some((0.42, LabPbrReflectance::Dielectric { f0: 0.06 }, 0.0));
        }
    } else if base == "ancient_debris" && luma > 0.42 && r > b * 1.12 {
        return Some((0.68, LabPbrReflectance::Metal(HardcodedMetal::Iron), 0.0));
    }
    None
}

/// Synthesize high-detail LabPBR 1.3 normal/AO/height (`*_n`) and specular/material (`*_s`)
/// 16x16 RGBA8 tiles directly from a Vanilla block/item albedo tile and its resource key.
///
/// Used automatically when no external LabPBR resource pack supplies `*_n.png` / `*_s.png`.
pub fn synthesize_tile_pbr_maps(
    tile_key: &str,
    albedo_rgba16: &[u8],
) -> ([u8; 16 * 16 * 4], [u8; 16 * 16 * 4]) {
    let mut normal_out = [0u8; 16 * 16 * 4];
    let mut spec_out = [0u8; 16 * 16 * 4];

    if albedo_rgba16.len() < 16 * 16 * 4 {
        for i in 0..(16 * 16) {
            normal_out[i * 4..i * 4 + 4].copy_from_slice(&[128, 128, 255, 255]);
            spec_out[i * 4..i * 4 + 4].copy_from_slice(&[38, 10, 26, 255]);
        }
        return (normal_out, spec_out);
    }

    let key = normalize_pbr_key(tile_key);
    let base = strip_face_suffix(key);
    let preset = default_block_pbr_preset(key);
    let relief = relief_depth_for_key(base);
    let is_ore = base.ends_with("_ore") || base == "ancient_debris" || base == "gilded_blackstone";

    // Pass 1: Compute per-texel luminance, height field, and per-texel specular properties.
    let mut lumas = [0.5f32; 256];
    let mut alphas = [255u8; 256];
    let mut luma_sum = 0.0f32;
    let mut opaque_count = 0.0f32;

    for i in 0..256 {
        let r = albedo_rgba16[i * 4] as f32 / 255.0;
        let g = albedo_rgba16[i * 4 + 1] as f32 / 255.0;
        let b = albedo_rgba16[i * 4 + 2] as f32 / 255.0;
        let a = albedo_rgba16[i * 4 + 3];
        alphas[i] = a;
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        lumas[i] = luma;
        if a > 16 {
            luma_sum += luma;
            opaque_count += 1.0;
        }
    }
    let avg_luma = if opaque_count > 0.0 {
        luma_sum / opaque_count
    } else {
        0.5
    };

    let mut heights = [1.0f32; 256];

    for i in 0..256 {
        let r = albedo_rgba16[i * 4] as f32 / 255.0;
        let g = albedo_rgba16[i * 4 + 1] as f32 / 255.0;
        let b = albedo_rgba16[i * 4 + 2] as f32 / 255.0;
        let a = alphas[i];
        let luma = lumas[i];

        if a <= 16 {
            heights[i] = 1.0;
            spec_out[i * 4..i * 4 + 4].copy_from_slice(&[38, 10, 0, 255]);
            continue;
        }

        // Base height mapped from contrast around tile mean luminance
        let rel = ((luma - avg_luma) * 1.85 + 0.5).clamp(0.0, 1.0);
        let mut h = 1.0 - relief * (1.0 - rel);

        let mut smoothness = preset.smoothness;
        let mut reflectance = preset.reflectance;
        let mut porosity = preset.porosity;
        let mut sss = preset.sss;
        let mut emission = preset.emission;

        if is_ore {
            if let Some((ore_smooth, ore_refl, ore_emit)) =
                detect_ore_mineral_texel(base, r, g, b, luma)
            {
                smoothness = ore_smooth;
                reflectance = ore_refl;
                porosity = 0.0;
                emission = ore_emit;
                // Mineral crystals protrude slightly out of the host stone
                h = (h + 0.22 * relief).clamp(0.05, 1.0);
            } else {
                // Host rock stays rough matte stone
                smoothness = 0.14;
                reflectance = LabPbrReflectance::Dielectric { f0: 0.04 };
                porosity = 0.58;
                emission = 0.0;
            }
        } else if base == "crying_obsidian" {
            // Only glowing violet/magenta tears emit; dark obsidian body stays glossy & non-emissive
            let is_tear = b > r * 0.82 && b > g * 1.28 && (r + b) > 0.55;
            if is_tear {
                smoothness = 0.78;
                emission = ((b - g).clamp(0.0, 1.0) * 1.45).clamp(0.45, 0.96);
                h = (h - 0.18).clamp(0.08, 1.0);
            } else {
                smoothness = 0.68;
                emission = 0.0;
            }
        } else if matches!(
            base,
            "torch" | "soul_torch" | "redstone_torch" | "redstone_wall_torch"
        ) {
            // Only bright flame tip emits; wooden stick stays matte non-emissive
            let is_flame = if base == "soul_torch" {
                (b > 0.45 && g > 0.45) || luma > 0.62
            } else if base.contains("redstone") {
                r > 0.58 && r > g * 1.35
            } else {
                luma > 0.56 && r > 0.62
            };
            if is_flame {
                smoothness = 0.30;
                emission = ((luma - 0.35) * 1.6).clamp(0.55, 1.0);
            } else {
                smoothness = 0.14;
                porosity = 0.45;
                emission = 0.0;
            }
        } else if matches!(base, "lantern" | "soul_lantern") {
            let is_core = if base == "soul_lantern" {
                b > 0.48 && g > 0.48
            } else {
                luma > 0.48 && r > 0.55 && r > b * 1.25
            };
            if is_core {
                smoothness = 0.65;
                emission = (luma * 1.25).clamp(0.55, 0.98);
            } else {
                // Dark iron lantern frame
                smoothness = 0.68;
                reflectance = LabPbrReflectance::Metal(HardcodedMetal::Iron);
                emission = 0.0;
            }
        } else if matches!(
            base,
            "sea_lantern" | "glowstone" | "shroomlight" | "redstone_lamp" | "jack_o_lantern"
        ) {
            if emission > 0.0 {
                // Bright core texels emit strongly, darker frame borders attenuate naturally
                let glow_mask = ((luma - 0.32) * 1.65).clamp(0.0, 1.0);
                emission *= glow_mask;
            }
        } else if matches!(base, "magma" | "magma_block") {
            let is_crack = r > 0.48 && r > b * 1.6;
            if is_crack {
                emission = ((r - b) * 1.35).clamp(0.35, 0.95);
                h = (h - 0.25).clamp(0.05, 1.0);
            } else {
                emission = 0.0;
                smoothness = 0.14;
            }
        } else if base == "redstone_block" {
            let is_bright_crystal = r > 0.55 && r > g * 1.5;
            emission = if is_bright_crystal { 0.48 } else { 0.12 };
        } else if matches!(preset.reflectance, LabPbrReflectance::Metal(_)) {
            // Polished facets vs darker seams on metal blocks
            smoothness = (preset.smoothness + (luma - avg_luma) * 0.30).clamp(0.35, 0.94);
        } else if preset.smoothness > 0.80 {
            // Gems / ice / glass subtle facet variation
            smoothness = (preset.smoothness + (luma - avg_luma) * 0.14).clamp(0.70, 0.98);
        } else if preset.sss > 0.0 {
            sss = (preset.sss * (0.75 + 0.5 * luma)).clamp(0.0, 1.0);
        }

        heights[i] = h.clamp(0.02, 1.0);
        spec_out[i * 4..i * 4 + 4].copy_from_slice(&encode_labpbr_specular(
            smoothness,
            reflectance,
            porosity,
            sss,
            emission,
        ));
    }

    // Pass 2: Compute tangent-space Sobel normals & micro-AO strictly clamped inside the 16x16 tile.
    let slope_scale = 2.6 * relief.max(0.15);
    let sample_h = |x: i32, y: i32| -> f32 {
        let cx = x.clamp(0, 15) as usize;
        let cy = y.clamp(0, 15) as usize;
        heights[cy * 16 + cx]
    };

    for y in 0..16i32 {
        for x in 0..16i32 {
            let idx = (y as usize) * 16 + (x as usize);
            if alphas[idx] <= 16 {
                normal_out[idx * 4..idx * 4 + 4].copy_from_slice(&[128, 128, 255, 255]);
                continue;
            }
            let tl = sample_h(x - 1, y - 1);
            let tc = sample_h(x, y - 1);
            let tr = sample_h(x + 1, y - 1);
            let ml = sample_h(x - 1, y);
            let mc = sample_h(x, y);
            let mr = sample_h(x + 1, y);
            let bl = sample_h(x - 1, y + 1);
            let bc = sample_h(x, y + 1);
            let br = sample_h(x + 1, y + 1);

            let dx = ((tr + 2.0 * mr + br) - (tl + 2.0 * ml + bl)) * 0.25 * slope_scale;
            let dy = ((bl + 2.0 * bc + br) - (tl + 2.0 * tc + tr)) * 0.25 * slope_scale;
            let inv_len = (dx * dx + dy * dy + 1.0).sqrt().recip();
            let nx = (-dx * inv_len).clamp(-1.0, 1.0);
            let ny = (-dy * inv_len).clamp(-1.0, 1.0);

            // Micro-cavity AO: recessed texels lower than their 4-neighborhood get gentle baked AO
            let avg_nb = (tc + bc + ml + mr) * 0.25;
            let cavity = (avg_nb - mc).max(0.0);
            let ao = (1.0 - cavity * 1.4).clamp(0.68, 1.0);

            let r = ((nx * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
            let g = ((ny * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
            let b = (ao * 255.0).round().clamp(0.0, 255.0) as u8;
            // LabPBR 1.3: height 0 means 1.0, so clamp non-zero heights to 1..=255
            let a = (mc * 255.0).round().clamp(1.0, 255.0) as u8;
            normal_out[idx * 4..idx * 4 + 4].copy_from_slice(&[r, g, b, a]);
        }
    }

    (normal_out, spec_out)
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
        let len =
            (extreme.normal[0].powi(2) + extreme.normal[1].powi(2) + extreme.normal[2].powi(2))
                .sqrt();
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
        assert_eq!(
            m_iron.reflectance,
            LabPbrReflectance::Metal(HardcodedMetal::Iron)
        );
        assert_eq!(m_iron.perceptual_roughness, 0.0);
        assert_eq!(m_iron.porosity, 0.0);
        assert_eq!(m_iron.sss, 0.0);
        assert!((m_iron.emission - 1.0).abs() < 1e-6);

        // Gold g=231, full SSS b=255 -> 1.0, roughness at smoothness=0 -> 1.0
        let m_gold = LabPbrSpecularTexel::from_rgba8(0, 231, 255, 127);
        assert_eq!(
            m_gold.reflectance,
            LabPbrReflectance::Metal(HardcodedMetal::Gold)
        );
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

    #[test]
    fn synthesizer_separates_ore_crystals_from_matte_rock_and_emissive_obsidian_tears() {
        // Synthetic gold_ore tile: gray stone background (120,120,120) with bright gold vein at (4,4)
        let mut ore_tile = [0u8; 16 * 16 * 4];
        for i in 0..256 {
            ore_tile[i * 4..i * 4 + 4].copy_from_slice(&[120, 120, 120, 255]);
        }
        let vein_idx = 4 * 16 + 4;
        ore_tile[vein_idx * 4..vein_idx * 4 + 4].copy_from_slice(&[245, 205, 55, 255]);

        let (norm, spec) = synthesize_tile_pbr_maps("block/gold_ore", &ore_tile);
        let rock_s = LabPbrSpecularTexel::from_rgba8(spec[0], spec[1], spec[2], spec[3]);
        let gold_s = LabPbrSpecularTexel::from_rgba8(
            spec[vein_idx * 4],
            spec[vein_idx * 4 + 1],
            spec[vein_idx * 4 + 2],
            spec[vein_idx * 4 + 3],
        );
        assert!(!rock_s.is_metal(), "host stone must stay matte dielectric");
        assert_eq!(
            gold_s.reflectance,
            LabPbrReflectance::Metal(HardcodedMetal::Gold)
        );
        assert!(gold_s.smoothness > rock_s.smoothness + 0.5);
        assert!(
            norm[vein_idx * 4 + 3] > norm[3],
            "ore crystal should protrude higher than host rock"
        );

        // Crying obsidian: dark stone + purple tear at (8,8)
        let mut cry_tile = [0u8; 16 * 16 * 4];
        for i in 0..256 {
            cry_tile[i * 4..i * 4 + 4].copy_from_slice(&[20, 16, 28, 255]);
        }
        let tear_idx = 8 * 16 + 8;
        cry_tile[tear_idx * 4..tear_idx * 4 + 4].copy_from_slice(&[175, 45, 240, 255]);
        let (_, cry_spec) = synthesize_tile_pbr_maps("block/crying_obsidian", &cry_tile);
        let body_s =
            LabPbrSpecularTexel::from_rgba8(cry_spec[0], cry_spec[1], cry_spec[2], cry_spec[3]);
        let tear_s = LabPbrSpecularTexel::from_rgba8(
            cry_spec[tear_idx * 4],
            cry_spec[tear_idx * 4 + 1],
            cry_spec[tear_idx * 4 + 2],
            cry_spec[tear_idx * 4 + 3],
        );
        assert_eq!(body_s.emission, 0.0);
        assert!(tear_s.emission > 0.4);
    }
}
