//! Vanilla biome definitions, linear-space tint palettes, and cross-chunk Biome Blend sampling.
//! Kept in `rc-data` so future Minecraft biome additions only edit this file.

use rc_world::BlockStateId;

use crate::blocks::{DIRT, GRASS, SAND, STONE};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum BiomeKind {
    Plains,
    Forest,
    Desert,
    Taiga,
    Ocean,
    PaleGarden,
}

#[derive(Copy, Clone, Debug)]
pub struct BiomeDef {
    pub kind: BiomeKind,
    pub name: &'static str,
    pub surface_block: BlockStateId,
    pub subsurface_block: BlockStateId,
    pub tree_stride: i32,
    pub grass_threshold: u32,
    pub flower_chance: bool,
    /// Linear-space Vanilla grass tint multiplier (`#91BD59` Plains, `#79C05A` Forest, `#BFB755` Desert, `#86B783` Taiga, `#778272` Pale Garden).
    pub grass_tint: [f32; 3],
    /// Linear-space Vanilla foliage tint multiplier (`#878D76` Pale Garden).
    pub foliage_tint: [f32; 3],
    /// Linear-space Vanilla water tint multiplier (`#76889D` Pale Garden).
    pub water_tint: [f32; 3],
    /// Linear-space sky tint multiplier (`#B9C4CE` misty sky for Pale Garden).
    pub sky_tint: [f32; 3],
    /// Linear-space fog tint multiplier (`#817770` fog for Pale Garden).
    pub fog_tint: [f32; 3],
}

impl BiomeKind {
    pub fn def(self) -> BiomeDef {
        match self {
            Self::Plains => BiomeDef {
                kind: self,
                name: "PLAINS",
                surface_block: GRASS,
                subsurface_block: DIRT,
                tree_stride: 17,
                grass_threshold: 22,
                flower_chance: true,
                grass_tint: [0.34, 0.64, 0.19],
                foliage_tint: [0.24, 0.54, 0.14],
                water_tint: [0.10, 0.28, 0.78],
                sky_tint: [0.20, 0.39, 1.00],
                fog_tint: [0.54, 0.70, 1.00],
            },
            Self::Forest => BiomeDef {
                kind: self,
                name: "OAK FOREST",
                surface_block: GRASS,
                subsurface_block: DIRT,
                tree_stride: 8,
                grass_threshold: 14,
                flower_chance: true,
                grass_tint: [0.26, 0.58, 0.16],
                foliage_tint: [0.17, 0.45, 0.11],
                water_tint: [0.09, 0.27, 0.74],
                sky_tint: [0.20, 0.39, 1.00],
                fog_tint: [0.54, 0.70, 1.00],
            },
            Self::Desert => BiomeDef {
                kind: self,
                name: "DESERT",
                surface_block: SAND,
                subsurface_block: SAND,
                tree_stride: 0,
                grass_threshold: 0,
                flower_chance: false,
                grass_tint: [0.54, 0.56, 0.18],
                foliage_tint: [0.44, 0.48, 0.14],
                water_tint: [0.11, 0.34, 0.72],
                sky_tint: [0.19, 0.42, 1.00],
                fog_tint: [0.60, 0.72, 0.96],
            },
            Self::Taiga => BiomeDef {
                kind: self,
                name: "TAIGA",
                surface_block: GRASS,
                subsurface_block: DIRT,
                tree_stride: 10,
                grass_threshold: 10,
                flower_chance: false,
                grass_tint: [0.24, 0.50, 0.29],
                foliage_tint: [0.16, 0.38, 0.22],
                water_tint: [0.08, 0.21, 0.62],
                sky_tint: [0.21, 0.39, 1.00],
                fog_tint: [0.54, 0.70, 1.00],
            },
            Self::Ocean => BiomeDef {
                kind: self,
                name: "OCEAN",
                surface_block: SAND,
                subsurface_block: STONE,
                tree_stride: 0,
                grass_threshold: 0,
                flower_chance: false,
                grass_tint: [0.30, 0.56, 0.22],
                foliage_tint: [0.20, 0.46, 0.16],
                water_tint: [0.07, 0.25, 0.76],
                sky_tint: [0.20, 0.39, 1.00],
                fog_tint: [0.54, 0.70, 1.00],
            },
            Self::PaleGarden => BiomeDef {
                kind: self,
                name: "PALE GARDEN",
                surface_block: GRASS,
                subsurface_block: DIRT,
                tree_stride: 7,
                grass_threshold: 6,
                flower_chance: false,
                grass_tint: [0.1845, 0.2232, 0.1683],
                foliage_tint: [0.2423, 0.2664, 0.1812],
                water_tint: [0.1812, 0.2462, 0.3372],
                sky_tint: [0.4851, 0.5520, 0.6172],
                fog_tint: [0.2195, 0.1845, 0.1620],
            },
        }
    }
}

/// Deterministic smooth biome sampler keeping spawn `(0, 0)` in Plains.
pub fn sample_biome(x: i32, z: i32, surface_y: i32, sea_level: i32) -> BiomeKind {
    if surface_y < sea_level {
        return BiomeKind::Ocean;
    }
    sample_land_biome(x, z)
}

/// Land-only deterministic biome sampler (matches GPU `shader.wgsl` Biome Blend kernel).
pub fn sample_land_biome(x: i32, z: i32) -> BiomeKind {
    if x.abs() < 18 && z.abs() < 18 {
        return BiomeKind::Plains;
    }
    let fx = x as f32 * 0.022;
    let fz = z as f32 * 0.022;
    let temp = fx.sin() * 0.65 + (fz * 0.8 + 1.1).cos() * 0.35;
    let humid = (fx * 0.7 - 0.9).cos() * 0.55 + (fz * 1.1).sin() * 0.45;
    if temp > 0.42 && humid < 0.10 {
        BiomeKind::Desert
    } else if humid > 0.55 && temp > -0.10 && temp < 0.25 {
        BiomeKind::PaleGarden
    } else if humid > 0.25 {
        BiomeKind::Forest
    } else if temp < -0.35 {
        BiomeKind::Taiga
    } else {
        BiomeKind::Plains
    }
}

/// Vanilla `(2R+1) x (2R+1)` cross-chunk Biome Blend box-filter (`radius=2` -> 5x5 default).
pub fn sample_blended_grass_tint(x: i32, z: i32, radius: i32) -> [f32; 3] {
    let r = radius.clamp(0, 7);
    let mut sum = [0.0_f32; 3];
    let mut count = 0.0_f32;
    for dz in -r..=r {
        for dx in -r..=r {
            let t = sample_land_biome(x + dx, z + dz).def().grass_tint;
            sum[0] += t[0];
            sum[1] += t[1];
            sum[2] += t[2];
            count += 1.0;
        }
    }
    [sum[0] / count, sum[1] / count, sum[2] / count]
}

/// R46: Dynamic biome visual/climate entry populated from server `RegistryData` (`minecraft:worldgen/biome`),
/// overriding local `BiomeKind` defaults on multiplayer servers with custom datapacks.
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicBiomeVisual {
    pub id: String,
    pub sky_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub water_color: [f32; 3],
    pub water_fog_color: [f32; 3],
    pub grass_color: Option<[f32; 3]>,
    pub foliage_color: Option<[f32; 3]>,
    pub temperature: f32,
    pub has_precipitation: bool,
}

/// Server-driven dynamic biome override table with fallback to local `BiomeKind` defaults.
#[derive(Clone, Debug, Default)]
pub struct DynamicBiomeTable {
    by_name: std::collections::HashMap<String, DynamicBiomeVisual>,
}

impl DynamicBiomeTable {
    pub fn insert(&mut self, entry: DynamicBiomeVisual) {
        self.by_name.insert(entry.id.clone(), entry);
    }

    pub fn clear(&mut self) {
        self.by_name.clear();
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// Look up a server-synced biome by resource ID, falling back to `fallback` vanilla defaults.
    pub fn resolve_visual(&self, id: &str, fallback: BiomeKind) -> DynamicBiomeVisual {
        if let Some(found) = self.by_name.get(id) {
            return found.clone();
        }
        let def = fallback.def();
        DynamicBiomeVisual {
            id: id.to_owned(),
            sky_color: def.sky_tint,
            fog_color: def.fog_tint,
            water_color: def.water_tint,
            water_fog_color: [0.02, 0.02, 0.20],
            grass_color: Some(def.grass_tint),
            foliage_color: Some(def.foliage_tint),
            temperature: match fallback {
                BiomeKind::Desert => 2.0,
                BiomeKind::Taiga => 0.25,
                BiomeKind::PaleGarden => 0.7,
                _ => 0.8,
            },
            has_precipitation: fallback != BiomeKind::Desert,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biome_blend_produces_smooth_transition_across_boundary() {
        let plains = BiomeKind::Plains.def().grass_tint;
        let center = sample_blended_grass_tint(0, 0, 2);
        assert!((center[0] - plains[0]).abs() < 1e-4);
        assert!((center[1] - plains[1]).abs() < 1e-4);

        // Near x=18 boundary, a 5x5 blend should smoothly average Plains + adjacent biome
        let blended = sample_blended_grass_tint(18, 0, 2);
        assert!(blended[1] > 0.40 && blended[1] < 0.70);
    }

    #[test]
    fn pale_garden_has_vanilla_1_21_4_desaturated_tints() {
        let def = BiomeKind::PaleGarden.def();
        assert_eq!(def.name, "PALE GARDEN");
        assert!((def.grass_tint[0] - 0.1845).abs() < 1e-3);
        assert!((def.grass_tint[1] - 0.2232).abs() < 1e-3);
        assert!((def.grass_tint[2] - 0.1683).abs() < 1e-3);
        assert!((def.foliage_tint[0] - 0.2423).abs() < 1e-3);
        assert!((def.foliage_tint[1] - 0.2664).abs() < 1e-3);
        assert!((def.foliage_tint[2] - 0.1812).abs() < 1e-3);
        assert!((def.sky_tint[2] - 0.6172).abs() < 1e-3);
        assert!((def.fog_tint[0] - 0.2195).abs() < 1e-3);
        let found = (-200..200).step_by(4).any(|x| {
            (-200..200)
                .step_by(4)
                .any(|z| sample_land_biome(x, z) == BiomeKind::PaleGarden)
        });
        assert!(found, "expected sample_land_biome to generate PaleGarden");
    }

    #[test]
    fn dynamic_biome_table_overrides_vanilla_defaults_for_datapacks() {
        let mut table = DynamicBiomeTable::default();
        let custom = DynamicBiomeVisual {
            id: "custom_pack:crimson_oasis".to_owned(),
            sky_color: [0.85, 0.22, 0.30],
            fog_color: [0.65, 0.18, 0.24],
            water_color: [0.20, 0.75, 0.68],
            water_fog_color: [0.05, 0.25, 0.22],
            grass_color: Some([0.45, 0.15, 0.25]),
            foliage_color: None,
            temperature: 1.6,
            has_precipitation: false,
        };
        table.insert(custom.clone());
        assert_eq!(
            table.resolve_visual("custom_pack:crimson_oasis", BiomeKind::Plains),
            custom
        );
        let fallback = table.resolve_visual("minecraft:plains", BiomeKind::Plains);
        assert_eq!(fallback.sky_color, BiomeKind::Plains.def().sky_tint);
    }
}
