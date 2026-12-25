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
    SnowLayer(u8),   // 1..=8
    FluidSloped(u8), // level 0..=7
}

fn push_box_quads(out: &mut Vec<MeshQuad>, min: [f32; 3], max: [f32; 3], tile_idx: u32) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    // +Y top
    out.push(MeshQuad {
        corners: [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
        normal: [0.0, 1.0, 0.0],
        tile_idx,
    });
    // -Y bottom
    out.push(MeshQuad {
        corners: [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        normal: [0.0, -1.0, 0.0],
        tile_idx,
    });
    // +Z south
    out.push(MeshQuad {
        corners: [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        normal: [0.0, 0.0, 1.0],
        tile_idx,
    });
    // -Z north
    out.push(MeshQuad {
        corners: [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
        normal: [0.0, 0.0, -1.0],
        tile_idx,
    });
    // +X east
    out.push(MeshQuad {
        corners: [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
        normal: [1.0, 0.0, 0.0],
        tile_idx,
    });
    // -X west
    out.push(MeshQuad {
        corners: [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        normal: [-1.0, 0.0, 0.0],
        tile_idx,
    });
}

/// Emit Vanilla-accurate local-space `[0..1]^3` quads for a non-cube block at `(bx, by, bz)`.
pub fn build_non_cube_quads(kind: NonCubeKind, origin: [f32; 3], tile_idx: u32) -> Vec<MeshQuad> {
    let [ox, oy, oz] = origin;
    let mut out = Vec::new();
    match kind {
        NonCubeKind::SlabBottom => push_box_quads(
            &mut out,
            [ox, oy, oz],
            [ox + 1.0, oy + 0.5, oz + 1.0],
            tile_idx,
        ),
        NonCubeKind::SlabTop => push_box_quads(
            &mut out,
            [ox, oy + 0.5, oz],
            [ox + 1.0, oy + 1.0, oz + 1.0],
            tile_idx,
        ),
        NonCubeKind::StairNorth => {
            push_box_quads(
                &mut out,
                [ox, oy, oz],
                [ox + 1.0, oy + 0.5, oz + 1.0],
                tile_idx,
            );
            push_box_quads(
                &mut out,
                [ox, oy + 0.5, oz],
                [ox + 1.0, oy + 1.0, oz + 0.5],
                tile_idx,
            );
        }
        NonCubeKind::StairSouth => {
            push_box_quads(
                &mut out,
                [ox, oy, oz],
                [ox + 1.0, oy + 0.5, oz + 1.0],
                tile_idx,
            );
            push_box_quads(
                &mut out,
                [ox, oy + 0.5, oz + 0.5],
                [ox + 1.0, oy + 1.0, oz + 1.0],
                tile_idx,
            );
        }
        NonCubeKind::StairEast => {
            push_box_quads(
                &mut out,
                [ox, oy, oz],
                [ox + 1.0, oy + 0.5, oz + 1.0],
                tile_idx,
            );
            push_box_quads(
                &mut out,
                [ox + 0.5, oy + 0.5, oz],
                [ox + 1.0, oy + 1.0, oz + 1.0],
                tile_idx,
            );
        }
        NonCubeKind::StairWest => {
            push_box_quads(
                &mut out,
                [ox, oy, oz],
                [ox + 1.0, oy + 0.5, oz + 1.0],
                tile_idx,
            );
            push_box_quads(
                &mut out,
                [ox, oy + 0.5, oz],
                [ox + 0.5, oy + 1.0, oz + 1.0],
                tile_idx,
            );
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
                out.push(MeshQuad {
                    corners: q,
                    normal: [0.0, 1.0, 0.0],
                    tile_idx,
                });
                out.push(MeshQuad {
                    corners: [q[1], q[0], q[3], q[2]],
                    normal: [0.0, 1.0, 0.0],
                    tile_idx,
                });
            }
        }
        NonCubeKind::Torch => push_box_quads(
            &mut out,
            [ox + 0.4375, oy, oz + 0.4375],
            [ox + 0.5625, oy + 0.625, oz + 0.5625],
            tile_idx,
        ),
        NonCubeKind::FencePost => push_box_quads(
            &mut out,
            [ox + 0.375, oy, oz + 0.375],
            [ox + 0.625, oy + 1.0, oz + 0.625],
            tile_idx,
        ),
        NonCubeKind::Carpet => push_box_quads(
            &mut out,
            [ox, oy, oz],
            [ox + 1.0, oy + 0.0625, oz + 1.0],
            tile_idx,
        ),
        NonCubeKind::SnowLayer(layers) => {
            let h = (layers.clamp(1, 8) as f32) * 0.125;
            push_box_quads(
                &mut out,
                [ox, oy, oz],
                [ox + 1.0, oy + h, oz + 1.0],
                tile_idx,
            );
        }
        NonCubeKind::FluidSloped(level) => {
            let h = (8u8.saturating_sub(level.min(7)) as f32 / 9.0).clamp(0.11, 0.89);
            out.push(MeshQuad {
                corners: [
                    [ox, oy + h, oz + 1.0],
                    [ox + 1.0, oy + h, oz + 1.0],
                    [ox + 1.0, oy + h, oz],
                    [ox, oy + h, oz],
                ],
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
        1 => BiomeTint {
            grass_rgb: [0.75, 0.72, 0.33],
            water_rgb: [0.25, 0.46, 0.89],
            fog_rgb: [0.78, 0.84, 0.96],
        },
        // Swamp / Mangrove Swamp
        2 | 3 => BiomeTint {
            grass_rgb: [0.42, 0.44, 0.22],
            water_rgb: [0.38, 0.48, 0.39],
            fog_rgb: [0.62, 0.68, 0.60],
        },
        // Taiga / Snowy Plains
        4 | 5 => BiomeTint {
            grass_rgb: [0.52, 0.70, 0.56],
            water_rgb: [0.24, 0.33, 0.64],
            fog_rgb: [0.74, 0.82, 0.94],
        },
        // Savanna
        6 => BiomeTint {
            grass_rgb: [0.75, 0.71, 0.33],
            water_rgb: [0.25, 0.46, 0.89],
            fog_rgb: [0.78, 0.84, 0.96],
        },
        // Cherry Grove
        7 => BiomeTint {
            grass_rgb: [0.71, 0.86, 0.43],
            water_rgb: [0.36, 0.69, 0.96],
            fog_rgb: [0.85, 0.82, 0.92],
        },
        // Plains / Forest default
        _ => BiomeTint {
            grass_rgb: [0.57, 0.74, 0.35],
            water_rgb: [0.25, 0.46, 0.89],
            fog_rgb: [0.75, 0.84, 1.00],
        },
    }
}

use crate::block_model::{BlockFace, ResolvedBlockModel};

/// Rich textured quad emitted from a `ResolvedBlockModel` with UV coordinates and mapped `cullface`.
#[derive(Clone, Debug, PartialEq)]
pub struct TexturedModelQuad {
    pub quad: MeshQuad,
    pub uvs: [[f32; 2]; 4],
    pub cullface: Option<BlockFace>,
    pub texture: String,
    /// Optional Mojang `"tintindex"` from the model face (`None` = untinted, `Some(0)` = biome tinted).
    pub tint_index: Option<i32>,
    /// Model-level `"ambientocclusion"` setting (`false` disables corner AO darkening).
    pub ambient_occlusion: bool,
}

fn rotate_point_y_norm(p: [f32; 3], rot_y_deg: u16) -> [f32; 3] {
    match rot_y_deg % 360 {
        90 => [1.0 - p[2], p[1], p[0]],
        180 => [1.0 - p[0], p[1], 1.0 - p[2]],
        270 => [p[2], p[1], 1.0 - p[0]],
        _ => p,
    }
}

fn rotate_normal_y(n: [f32; 3], rot_y_deg: u16) -> [f32; 3] {
    match rot_y_deg % 360 {
        90 => [-n[2], n[1], n[0]],
        180 => [-n[0], n[1], -n[2]],
        270 => [n[2], n[1], -n[0]],
        _ => n,
    }
}

fn face_corners_pixel(face: BlockFace, from: [f32; 3], to: [f32; 3]) -> [[f32; 3]; 4] {
    let [x0, y0, z0] = from;
    let [x1, y1, z1] = to;
    match face {
        BlockFace::Up => [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
        BlockFace::Down => [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        BlockFace::South => [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        BlockFace::North => [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
        BlockFace::East => [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
        BlockFace::West => [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
    }
}

/// Build world-offset quads from a `ResolvedBlockModel`, applying element rotation (`±22.5°`/`±45°` + `rescale`),
/// blockstate Y rotation (`0/90/180/270`), UV rotation, and `cullface` culling against `neighbor_opaque`
/// (indexed by `BlockFace::index()`: 0=Down, 1=Up, 2=North, 3=South, 4=West, 5=East).
pub fn build_resolved_model_quads<F>(
    model: &ResolvedBlockModel,
    origin: [f32; 3],
    rot_y_deg: u16,
    neighbor_opaque: [bool; 6],
    mut tile_lookup: F,
) -> Vec<TexturedModelQuad>
where
    F: FnMut(&str) -> u32,
{
    let [ox, oy, oz] = origin;
    let mut out = Vec::new();
    for elem in &model.elements {
        for (&dir, face) in &elem.faces {
            let mapped_cull = face.cullface.map(|cf| cf.rotate_y(rot_y_deg));
            if let Some(cf) = mapped_cull {
                if neighbor_opaque[cf.index()] {
                    continue;
                }
            }
            let raw_corners = face_corners_pixel(dir, elem.from, elem.to);
            let mut corners = [[0.0f32; 3]; 4];
            for (i, pt) in raw_corners.into_iter().enumerate() {
                let rotated_px = match elem.rotation {
                    Some(rot) => rot.apply_point(pt),
                    None => pt,
                };
                let norm = [
                    rotated_px[0] / 16.0,
                    rotated_px[1] / 16.0,
                    rotated_px[2] / 16.0,
                ];
                let ry = rotate_point_y_norm(norm, rot_y_deg);
                corners[i] = [ox + ry[0], oy + ry[1], oz + ry[2]];
            }
            let elem_normal = match elem.rotation {
                Some(rot) => rot.apply_normal(dir.normal()),
                None => dir.normal(),
            };
            let mapped_normal = rotate_normal_y(elem_normal, rot_y_deg);
            let uvs = face.uv_corners(dir, elem.from, elem.to);
            let tile_idx = tile_lookup(&face.texture);
            out.push(TexturedModelQuad {
                quad: MeshQuad {
                    corners,
                    normal: mapped_normal,
                    tile_idx,
                },
                uvs,
                cullface: mapped_cull,
                texture: face.texture.clone(),
                tint_index: face.tintindex,
                ambient_occlusion: model.ambient_occlusion,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stairs_and_cross_plants_emit_expected_quad_counts() {
        assert_eq!(
            build_non_cube_quads(NonCubeKind::StairNorth, [0.0; 3], 1).len(),
            12
        );
        assert_eq!(
            build_non_cube_quads(NonCubeKind::CrossPlant, [0.0; 3], 2).len(),
            4
        );
        assert_eq!(
            build_non_cube_quads(NonCubeKind::FluidSloped(0), [0.0; 3], 3).len(),
            1
        );
    }

    #[test]
    fn resolved_model_quads_apply_cullface_rotation_and_uv_rotation() {
        let json = r##"{
            "textures": { "side": "minecraft:block/oak_planks" },
            "elements": [{
                "from": [0, 0, 0],
                "to": [16, 16, 16],
                "rotation": { "origin": [8, 8, 8], "axis": "y", "angle": 45, "rescale": true },
                "faces": {
                    "north": { "texture": "#side", "cullface": "north", "rotation": 180 },
                    "up": { "texture": "#side", "cullface": "up" }
                }
            }]
        }"##;
        let resolved = crate::block_model::resolve_block_model_chain("test:rot", |_| {
            crate::block_model::parse_raw_block_model_json(json)
        })
        .unwrap();

        // With rot_y_deg = 90, north cullface maps to East (index 5). Setting East opaque culls it!
        let mut neighbors = [false; 6];
        neighbors[BlockFace::East.index()] = true;
        let quads = build_resolved_model_quads(&resolved, [10.0, 20.0, 30.0], 90, neighbors, |_| 7);
        assert_eq!(
            quads.len(),
            1,
            "north face rotated to east must be culled by opaque east neighbor"
        );
        assert_eq!(quads[0].cullface, Some(BlockFace::Up));
        assert_eq!(quads[0].quad.tile_idx, 7);
        assert_eq!(quads[0].texture, "minecraft:block/oak_planks");
    }
}

mod fences;
mod flat_layers;
mod transformed;
mod utility;

#[cfg(test)]
pub(crate) use fences::emit_fence;
pub(crate) use fences::emit_fence_connected;
#[cfg(test)]
pub(crate) use flat_layers::emit_flat_layer;
pub(crate) use flat_layers::emit_flat_layer_at;
pub use transformed::{
    TransformedBoxQuad, build_chain_cross_quads, build_lectern_desk_quads, build_rail_quad,
    build_transformed_box_quads, build_wall_torch_quads,
};
pub(crate) use utility::emit_utility_block;
