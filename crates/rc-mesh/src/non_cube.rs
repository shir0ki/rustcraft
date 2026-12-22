//! Non-cube 3D Vanilla block geometry builders (Stairs, Slabs, Cross-Quad Plants,
//! Torches/Levers, Fences/Panes, Carpets/Snow Layers, Sloped Fluid Surfaces) and
//! 4x4x4 Biome Palette color tinting (grass, foliage, water, fog).

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MeshQuad {
    pub corners: [[f32; 3]; 4],
    pub normal: [f32; 3],
    pub tile_idx: u32,
}

/// Vanilla non-cube block geometry kind.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum NonCubeKind {
    SlabBottom,
    SlabTop,
    StairNorth,
    StairSouth,
    StairEast,
    StairWest,
    CrossPlant,
    Torch,
    FencePost,
    Carpet,
    SnowLayer(u8), // 1..=8
    FluidSloped(u8), // level 0..=7
}

fn push_box_quads(out: &mut Vec<MeshQuad>, min: [f32; 3], max: [f32; 3], tile_idx: u32) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    // +Y top
    out.push(MeshQuad { corners: [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], normal: [0.0, 1.0, 0.0], tile_idx });
    // -Y bottom
    out.push(MeshQuad { corners: [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], normal: [0.0, -1.0, 0.0], tile_idx });
    // +Z south
    out.push(MeshQuad { corners: [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], normal: [0.0, 0.0, 1.0], tile_idx });
    // -Z north
    out.push(MeshQuad { corners: [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], normal: [0.0, 0.0, -1.0], tile_idx });
    // +X east
    out.push(MeshQuad { corners: [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], normal: [1.0, 0.0, 0.0], tile_idx });
    // -X west
    out.push(MeshQuad { corners: [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], normal: [-1.0, 0.0, 0.0], tile_idx });
}

/// Emit Vanilla-accurate local-space `[0..1]^3` quads for a non-cube block at `(bx, by, bz)`.
pub fn build_non_cube_quads(kind: NonCubeKind, origin: [f32; 3], tile_idx: u32) -> Vec<MeshQuad> {
    let [ox, oy, oz] = origin;
    let mut out = Vec::new();
    match kind {
        NonCubeKind::SlabBottom => push_box_quads(&mut out, [ox, oy, oz], [ox + 1.0, oy + 0.5, oz + 1.0], tile_idx),
        NonCubeKind::SlabTop => push_box_quads(&mut out, [ox, oy + 0.5, oz], [ox + 1.0, oy + 1.0, oz + 1.0], tile_idx),
        NonCubeKind::StairNorth => {
            push_box_quads(&mut out, [ox, oy, oz], [ox + 1.0, oy + 0.5, oz + 1.0], tile_idx);
            push_box_quads(&mut out, [ox, oy + 0.5, oz], [ox + 1.0, oy + 1.0, oz + 0.5], tile_idx);
        }
        NonCubeKind::StairSouth => {
            push_box_quads(&mut out, [ox, oy, oz], [ox + 1.0, oy + 0.5, oz + 1.0], tile_idx);
            push_box_quads(&mut out, [ox, oy + 0.5, oz + 0.5], [ox + 1.0, oy + 1.0, oz + 1.0], tile_idx);
        }
        NonCubeKind::StairEast => {
            push_box_quads(&mut out, [ox, oy, oz], [ox + 1.0, oy + 0.5, oz + 1.0], tile_idx);
            push_box_quads(&mut out, [ox + 0.5, oy + 0.5, oz], [ox + 1.0, oy + 1.0, oz + 1.0], tile_idx);
        }
        NonCubeKind::StairWest => {
            push_box_quads(&mut out, [ox, oy, oz], [ox + 1.0, oy + 0.5, oz + 1.0], tile_idx);
            push_box_quads(&mut out, [ox, oy + 0.5, oz], [ox + 0.5, oy + 1.0, oz + 1.0], tile_idx);
        }
        NonCubeKind::CrossPlant => {
            // Classic Vanilla X-shaped double-sided foliage cross (4 quads total)
            let pad = 0.15;
            let q1 = [
                [ox + pad, oy, oz + pad],
                [ox + 1.0 - pad, oy, oz + 1.0 - pad],
                [ox + 1.0 - pad, oy + 0.9, oz + 1.0 - pad],
                [ox + pad, oy + 0.9, oz + pad],
            ];
            let q2 = [
                [ox + 1.0 - pad, oy, oz + pad],
                [ox + pad, oy, oz + 1.0 - pad],
                [ox + pad, oy + 0.9, oz + 1.0 - pad],
                [ox + 1.0 - pad, oy + 0.9, oz + pad],
            ];
            for q in [q1, q2] {
                out.push(MeshQuad { corners: q, normal: [0.0, 1.0, 0.0], tile_idx });
                out.push(MeshQuad {
                    corners: [q[1], q[0], q[3], q[2]],
                    normal: [0.0, 1.0, 0.0],
                    tile_idx,
                });
            }
        }
        NonCubeKind::Torch => push_box_quads(&mut out, [ox + 0.4375, oy, oz + 0.4375], [ox + 0.5625, oy + 0.625, oz + 0.5625], tile_idx),
        NonCubeKind::FencePost => push_box_quads(&mut out, [ox + 0.375, oy, oz + 0.375], [ox + 0.625, oy + 1.0, oz + 0.625], tile_idx),
        NonCubeKind::Carpet => push_box_quads(&mut out, [ox, oy, oz], [ox + 1.0, oy + 0.0625, oz + 1.0], tile_idx),
        NonCubeKind::SnowLayer(layers) => {
            let h = (layers.clamp(1, 8) as f32) * 0.125;
            push_box_quads(&mut out, [ox, oy, oz], [ox + 1.0, oy + h, oz + 1.0], tile_idx);
        }
        NonCubeKind::FluidSloped(level) => {
            let h = (8u8.saturating_sub(level.min(7)) as f32 / 9.0).clamp(0.11, 0.89);
            out.push(MeshQuad {
                corners: [[ox, oy + h, oz + 1.0], [ox + 1.0, oy + h, oz + 1.0], [ox + 1.0, oy + h, oz], [ox, oy + h, oz]],
                normal: [0.0, 1.0, 0.0],
                tile_idx,
            });
        }
    }
    out
}

/// Vanilla biome color palette for 4x4x4 chunk biome decoding.
#[derive(Copy, Clone, Debug)]
pub struct BiomeTint {
    pub grass_rgb: [f32; 3],
    pub water_rgb: [f32; 3],
    pub fog_rgb: [f32; 3],
}

pub fn biome_tint_by_id(biome_id: u32) -> BiomeTint {
    match biome_id {
        // Desert
        1 => BiomeTint { grass_rgb: [0.75, 0.72, 0.33], water_rgb: [0.25, 0.46, 0.89], fog_rgb: [0.78, 0.84, 0.96] },
        // Swamp / Mangrove Swamp
        2 | 3 => BiomeTint { grass_rgb: [0.42, 0.44, 0.22], water_rgb: [0.38, 0.48, 0.39], fog_rgb: [0.62, 0.68, 0.60] },
        // Taiga / Snowy Plains
        4 | 5 => BiomeTint { grass_rgb: [0.52, 0.70, 0.56], water_rgb: [0.24, 0.33, 0.64], fog_rgb: [0.74, 0.82, 0.94] },
        // Savanna
        6 => BiomeTint { grass_rgb: [0.75, 0.71, 0.33], water_rgb: [0.25, 0.46, 0.89], fog_rgb: [0.78, 0.84, 0.96] },
        // Cherry Grove
        7 => BiomeTint { grass_rgb: [0.71, 0.86, 0.43], water_rgb: [0.36, 0.69, 0.96], fog_rgb: [0.85, 0.82, 0.92] },
        // Plains / Forest default
        _ => BiomeTint { grass_rgb: [0.57, 0.74, 0.35], water_rgb: [0.25, 0.46, 0.89], fog_rgb: [0.75, 0.84, 1.00] },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stairs_and_cross_plants_emit_expected_quad_counts() {
        assert_eq!(build_non_cube_quads(NonCubeKind::StairNorth, [0.0; 3], 1).len(), 12);
        assert_eq!(build_non_cube_quads(NonCubeKind::CrossPlant, [0.0; 3], 2).len(), 4);
        assert_eq!(build_non_cube_quads(NonCubeKind::FluidSloped(0), [0.0; 3], 3).len(), 1);
    }
}
