//! 3D voxel wireframe and chunk draw-batch helpers for `rc-renderer`.

use rc_mesh::PackedVertex;
use rc_world::SectionPos;

use super::types::{DrawIndexedIndirect, GpuPackedVertex, GpuSectionInstance, LineVertex};

pub fn append_voxel_outline_lines(
    out: &mut Vec<LineVertex>,
    blk: [i32; 3],
    boxes: &[[f32; 6]],
) {
    let eps = 0.0025;
    let start_idx = out.len();
    for aabb in boxes {
        let segs = build_box_lines(
            blk[0] as f32 + aabb[0] - eps,
            blk[1] as f32 + aabb[1] - eps,
            blk[2] as f32 + aabb[2] - eps,
            blk[0] as f32 + aabb[3] + eps,
            blk[1] as f32 + aabb[4] + eps,
            blk[2] as f32 + aabb[5] + eps,
        );
        for pair in segs.chunks_exact(2) {
            let a = pair[0].pos;
            let b = pair[1].pos;
            // Deduplicate identical edges shared by adjacent sub-boxes in multi-box VoxelShapes
            let dup = out[start_idx..].chunks_exact(2).any(|prev| {
                let p0 = prev[0].pos;
                let p1 = prev[1].pos;
                let eq = |u: [f32; 3], v: [f32; 3]| {
                    (u[0] - v[0]).abs() < 1e-4
                        && (u[1] - v[1]).abs() < 1e-4
                        && (u[2] - v[2]).abs() < 1e-4
                };
                (eq(p0, a) && eq(p1, b)) || (eq(p0, b) && eq(p1, a))
            });
            if !dup {
                out.push(pair[0]);
                out.push(pair[1]);
            }
        }
    }
}

pub fn build_box_lines(
    x0: f32,
    y0: f32,
    z0: f32,
    x1: f32,
    y1: f32,
    z1: f32,
) -> [LineVertex; 24] {
    let v = |x, y, z| LineVertex {
        pos: [x, y, z],
        color: [0.0, 0.0, 0.0, 0.58],
    };
    [
        v(x0, y0, z0),
        v(x1, y0, z0),
        v(x1, y0, z0),
        v(x1, y0, z1),
        v(x1, y0, z1),
        v(x0, y0, z1),
        v(x0, y0, z1),
        v(x0, y0, z0),
        v(x0, y1, z0),
        v(x1, y1, z0),
        v(x1, y1, z0),
        v(x1, y1, z1),
        v(x1, y1, z1),
        v(x0, y1, z1),
        v(x0, y1, z1),
        v(x0, y1, z0),
        v(x0, y0, z0),
        v(x0, y1, z0),
        v(x1, y0, z0),
        v(x1, y1, z0),
        v(x1, y0, z1),
        v(x1, y1, z1),
        v(x0, y0, z1),
        v(x0, y1, z1),
    ]
}


#[allow(dead_code)]
pub fn append_batch(
    pos: SectionPos,
    inst: GpuSectionInstance,
    verts: Vec<PackedVertex>,
    indices: Vec<u32>,
    out_verts: &mut Vec<GpuPackedVertex>,
    out_indices: &mut Vec<u32>,
    out_instances: &mut Vec<GpuSectionInstance>,
    out_draws: &mut Vec<DrawIndexedIndirect>,
    out_positions: &mut Vec<SectionPos>,
) {
    if indices.is_empty() || verts.is_empty() {
        return;
    }
    let base_vertex = out_verts.len() as i32;
    let first_index = out_indices.len() as u32;
    let first_instance = out_instances.len() as u32;
    let index_count = indices.len() as u32;

    out_verts.extend(verts.into_iter().map(|v| GpuPackedVertex {
        word0: v.word0,
        word1: v.word1,
        word2: v.word2,
        word3: v.word3,
    }));
    out_indices.extend(indices);
    out_instances.push(inst);
    out_draws.push(DrawIndexedIndirect {
        index_count,
        instance_count: 1,
        first_index,
        base_vertex,
        first_instance,
    });
    out_positions.push(pos);
}

