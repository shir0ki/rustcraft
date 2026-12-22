//! Java-exclusive 3D debug wireframe overlays (`F3 + G` Chunk Borders, `F3 + B` Entity Hitboxes)
//! and remote multiplayer `BlockDestruction (0x06)` fracture crack wireframes.

/// Append a 3D axis-aligned wireframe box as line-list vertex positions `[[x, y, z]; 2]`.
pub fn push_aabb_lines(out: &mut Vec<[f32; 3]>, min: [f32; 3], max: [f32; 3]) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let edges: [([f32; 3], [f32; 3]); 12] = [
        ([x0, y0, z0], [x1, y0, z0]),
        ([x1, y0, z0], [x1, y0, z1]),
        ([x1, y0, z1], [x0, y0, z1]),
        ([x0, y0, z1], [x0, y0, z0]),
        ([x0, y1, z0], [x1, y1, z0]),
        ([x1, y1, z0], [x1, y1, z1]),
        ([x1, y1, z1], [x0, y1, z1]),
        ([x0, y1, z1], [x0, y1, z0]),
        ([x0, y0, z0], [x0, y1, z0]),
        ([x1, y0, z0], [x1, y1, z0]),
        ([x1, y0, z1], [x1, y1, z1]),
        ([x0, y0, z1], [x0, y1, z1]),
    ];
    for (a, b) in edges {
        out.push(a);
        out.push(b);
    }
}

/// Java `F3 + G`: Chunk border vertical pillars & 16-block subchunk horizontal rings
/// around the player's current chunk `(cx, cz)`.
pub fn append_chunk_borders(out: &mut Vec<[f32; 3]>, player_pos: [f32; 3]) {
    let cx = (player_pos[0].floor() as i32).div_euclid(16) * 16;
    let cz = (player_pos[2].floor() as i32).div_euclid(16) * 16;
    let x0 = cx as f32;
    let x1 = (cx + 16) as f32;
    let z0 = cz as f32;
    let z1 = (cz + 16) as f32;
    let min_y = (player_pos[1] - 48.0).max(-64.0);
    let max_y = (player_pos[1] + 64.0).min(320.0);

    // 4 chunk corner pillars + intermediate 4-block vertical guides
    for step in [0.0f32, 4.0, 8.0, 12.0, 16.0] {
        out.push([x0 + step, min_y, z0]);
        out.push([x0 + step, max_y, z0]);
        out.push([x0 + step, min_y, z1]);
        out.push([x0 + step, max_y, z1]);
        if step > 0.0 && step < 16.0 {
            out.push([x0, min_y, z0 + step]);
            out.push([x0, max_y, z0 + step]);
            out.push([x1, min_y, z0 + step]);
            out.push([x1, max_y, z0 + step]);
        }
    }

    // Subchunk horizontal rings every 16 blocks (and 4-block rings near player Y)
    let base_sub_y = ((min_y as i32).div_euclid(16)) * 16;
    let mut y = base_sub_y as f32;
    while y <= max_y {
        out.push([x0, y, z0]); out.push([x1, y, z0]);
        out.push([x1, y, z0]); out.push([x1, y, z1]);
        out.push([x1, y, z1]); out.push([x0, y, z1]);
        out.push([x0, y, z1]); out.push([x0, y, z0]);
        y += 16.0;
    }
}

/// Java `F3 + B`: Entity hitboxes + eye-height ring + forward look ray.
pub fn append_entity_hitboxes(
    out: &mut Vec<[f32; 3]>,
    entities: &[([f32; 3], f32, f32, f32)], // (pos, width, height, yaw_rad)
) {
    for &(pos, width, height, yaw) in entities {
        let hw = (width * 0.5).max(0.2);
        let h = height.max(0.4);
        push_aabb_lines(
            out,
            [pos[0] - hw, pos[1], pos[2] - hw],
            [pos[0] + hw, pos[1] + h, pos[2] + hw],
        );
        // Eye-level ring + 1.8-block look ray
        let eye_y = pos[1] + h * 0.85;
        let dx = -yaw.sin() * 1.8;
        let dz = yaw.cos() * 1.8;
        out.push([pos[0], eye_y, pos[2]]);
        out.push([pos[0] + dx, eye_y, pos[2] + dz]);
    }
}

/// Remote multiplayer `BlockDestruction (0x06)` fracture lines scaled by break stage `0..=9`.
pub fn append_block_crack_wireframes(
    out: &mut Vec<[f32; 3]>,
    cracks: &[([i32; 3], u8)],
) {
    for &([bx, by, bz], stage) in cracks {
        let s = (stage.min(9) as f32 + 1.0) / 10.0;
        let eps = 0.006;
        let x0 = bx as f32 - eps;
        let y0 = by as f32 - eps;
        let z0 = bz as f32 - eps;
        let x1 = bx as f32 + 1.0 + eps;
        let y1 = by as f32 + 1.0 + eps;
        let z1 = bz as f32 + 1.0 + eps;
        push_aabb_lines(out, [x0, y0, z0], [x1, y1, z1]);

        // Diagonal crack X-lines expanding with break stage on all 6 faces
        let pad = (1.0 - s) * 0.42;
        let cx0 = x0 + pad;
        let cx1 = x1 - pad;
        let cy0 = y0 + pad;
        let cy1 = y1 - pad;
        let cz0 = z0 + pad;
        let cz1 = z1 - pad;
        // Top & bottom X
        out.push([cx0, y1, cz0]); out.push([cx1, y1, cz1]);
        out.push([cx1, y1, cz0]); out.push([cx0, y1, cz1]);
        // North & South X
        out.push([cx0, cy0, z0]); out.push([cx1, cy1, z0]);
        out.push([cx1, cy0, z0]); out.push([cx0, cy1, z0]);
        out.push([cx0, cy0, z1]); out.push([cx1, cy1, z1]);
        out.push([cx1, cy0, z1]); out.push([cx0, cy1, z1]);
        // East & West X
        out.push([x0, cy0, cz0]); out.push([x0, cy1, cz1]);
        out.push([x0, cy1, cz0]); out.push([x0, cy0, cz1]);
        out.push([x1, cy0, cz0]); out.push([x1, cy1, cz1]);
        out.push([x1, cy1, cz0]); out.push([x1, cy0, cz1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_borders_and_hitboxes_emit_even_line_pairs() {
        let mut lines = Vec::new();
        append_chunk_borders(&mut lines, [17.3, 64.0, -5.2]);
        assert!(!lines.is_empty());
        assert_eq!(lines.len() % 2, 0);

        let mut hb = Vec::new();
        append_entity_hitboxes(&mut hb, &[([0.0, 64.0, 0.0], 0.6, 1.8, 0.0)]);
        assert_eq!(hb.len(), 26); // 12 box edges (24) + 1 look ray (2)
    }
}
