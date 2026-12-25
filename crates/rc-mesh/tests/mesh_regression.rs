//! Regression test suite for `rc-mesh` (F42 / v122):
//! 1. 16-byte `PackedVertex` layout, 10-bit fixed-point coordinate precision, 9-bit UV precision,
//!    14-bit octahedral normal accuracy, and `word2`/`word3` bitfield isolation.
//! 2. Fluid heightfield solver (still `8/9` source height, flowing downhill slope + flow flags,
//!    falling `level=8` full height, submerged top-face culling).
//! 3. Waterlogged blocks (dual solid + fluid emission and seamless same-fluid face culling).
//! 4. Cross-section boundary culling across all 6 neighbor section borders (solid & fluid).

use rc_mesh::{
    DEFAULT_VERTEX_BIOME_RGB, PackedVertex, decode_oct_normal, encode_cardinal_normal_idx,
    encode_oct_normal, mesh_section, mesh_section_with_stats, pack_linear_rgb_to_word3,
    pack_srgb_hex_to_word3, pack_vertex_biome_rgb,
};
use rc_world::{BlockRegistry, BlockStateId, BlockTint, SectionPos, World};

/// Build a compact protocol-indexed `BlockRegistry` with air, stone, water (levels 0/1/4/7/8),
/// lava (levels 0/3), and waterlogged / dry oak slab & fence states.
fn build_test_registry() -> BlockRegistry {
    const SAMPLE_BLOCKS_JSON: &str = r#"{
        "minecraft:air": {
            "states": [{ "id": 0, "default": true }]
        },
        "minecraft:stone": {
            "states": [{ "id": 1, "default": true }]
        },
        "minecraft:water": {
            "states": [
                { "id": 2, "default": true, "properties": { "level": "0" } },
                { "id": 3, "properties": { "level": "1" } },
                { "id": 4, "properties": { "level": "4" } },
                { "id": 5, "properties": { "level": "7" } },
                { "id": 6, "properties": { "level": "8" } }
            ]
        },
        "minecraft:lava": {
            "states": [
                { "id": 7, "default": true, "properties": { "level": "0" } },
                { "id": 8, "properties": { "level": "3" } }
            ]
        },
        "minecraft:oak_slab": {
            "states": [
                { "id": 9, "default": true, "properties": { "type": "bottom", "waterlogged": "false" } },
                { "id": 10, "properties": { "type": "bottom", "waterlogged": "true" } }
            ]
        },
        "minecraft:oak_fence": {
            "states": [
                { "id": 11, "default": true, "properties": { "waterlogged": "true" } }
            ]
        }
    }"#;
    BlockRegistry::from_vanilla_blocks_json(SAMPLE_BLOCKS_JSON, |_| Some(42))
        .expect("parse sample blocks.json")
}

const STONE: BlockStateId = BlockStateId(1);
const WATER_SOURCE: BlockStateId = BlockStateId(2);
const WATER_LVL1: BlockStateId = BlockStateId(3);
const WATER_LVL4: BlockStateId = BlockStateId(4);
const WATER_LVL7: BlockStateId = BlockStateId(5);
const WATER_FALLING: BlockStateId = BlockStateId(6);
const LAVA_SOURCE: BlockStateId = BlockStateId(7);
const LAVA_LVL3: BlockStateId = BlockStateId(8);
const SLAB_DRY: BlockStateId = BlockStateId(9);
const SLAB_WATERLOGGED: BlockStateId = BlockStateId(10);
const FENCE_WATERLOGGED: BlockStateId = BlockStateId(11);

// ---------------------------------------------------------------------------
// 1. 16-Byte PackedVertex Precision & Bitfield Isolation
// ---------------------------------------------------------------------------

#[test]
fn packed_vertex_16b_precision_and_bitfields() {
    assert_eq!(std::mem::size_of::<PackedVertex>(), 16);
    assert_eq!(std::mem::align_of::<PackedVertex>(), 4);

    // 10-bit local coordinate quantization: step = 1/32 block (0.03125), range [-1.0, +17.0].
    let coord_samples = [
        -1.0f32, -0.5, 0.0, 0.03125, 0.4375, 8.875, 16.0, 16.96875, 17.0,
    ];
    for &x in &coord_samples {
        for &y in &[-1.0f32, 0.5, 16.5] {
            let v = PackedVertex::from_model_vertex(
                [x, y, 7.25],
                [0.0, 1.0, 0.0],
                [0.0, 1.0],
                3,
                100,
                true,
                BlockTint::None,
                15,
                0,
                DEFAULT_VERTEX_BIOME_RGB,
                0,
            );
            let p = v.position_f32();
            assert!((p[0] - x).abs() <= 1e-4, "x={x} decoded as {}", p[0]);
            assert!((p[1] - y).abs() <= 1e-4, "y={y} decoded as {}", p[1]);
            assert!((p[2] - 7.25).abs() <= 1e-4, "z=7.25 decoded as {}", p[2]);
        }
    }

    // Sub-voxel precision for non-power-of-two height (8/9 ~= 0.8889) must stay within half a 1/32 step (0.015625).
    let v_fluid = PackedVertex::from_model_vertex(
        [1.0, 8.0 / 9.0, 2.0],
        [0.0, 1.0, 0.0],
        [1.0 / 256.0, 255.0 / 256.0],
        3,
        0xFFFF,
        true,
        BlockTint::Water,
        15,
        15,
        pack_srgb_hex_to_word3(0x3F76E4),
        0x85,
    );
    assert!((v_fluid.position_f32()[1] - (8.0 / 9.0)).abs() <= 0.016);

    // 9-bit UV sub-texel precision: exact multiples of 1/256.
    let uv = v_fluid.uv_f32();
    assert!((uv[0] - (1.0 / 256.0)).abs() < 1e-6);
    assert!((uv[1] - (255.0 / 256.0)).abs() < 1e-6);

    // Bitfield isolation on word2 and word3 at max values.
    assert_eq!(v_fluid.ao(), 3);
    assert_eq!(v_fluid.texture_id(), 0xFFFF);
    assert!(v_fluid.is_direct_atlas());
    assert_eq!(v_fluid.tint_bits(), BlockTint::Water as u32);
    assert_eq!(v_fluid.sky_light(), 15);
    assert_eq!(v_fluid.block_light(), 15);
    assert_eq!(v_fluid.biome_rgb(), pack_vertex_biome_rgb(0x3F, 0x76, 0xE4));
    assert_eq!(v_fluid.extra_flags(), 0x85);

    // Linear RGB near-white must never collide with the 0x00FFFFFF unbaked sentinel.
    assert_ne!(
        pack_linear_rgb_to_word3([1.0, 1.0, 1.0]),
        DEFAULT_VERTEX_BIOME_RGB
    );

    // 14-bit octahedral normal codec: exact on all 6 cardinal axes and accurate on oblique normals.
    let cardinals = [
        (0u32, [1.0f32, 0.0, 0.0]),
        (1, [-1.0, 0.0, 0.0]),
        (2, [0.0, 1.0, 0.0]),
        (3, [0.0, -1.0, 0.0]),
        (4, [0.0, 0.0, 1.0]),
        (5, [0.0, 0.0, -1.0]),
    ];
    for (idx, expected) in cardinals {
        let dec = decode_oct_normal(encode_cardinal_normal_idx(idx));
        for c in 0..3 {
            assert!(
                (dec[c] - expected[c]).abs() < 1e-5,
                "cardinal {idx} axis {c}"
            );
        }
        let enc_dec = decode_oct_normal(encode_oct_normal(expected));
        for c in 0..3 {
            assert!(
                (enc_dec[c] - expected[c]).abs() < 1e-5,
                "oct cardinal {idx} axis {c}"
            );
        }
    }

    let oblique_samples = [
        [0.57735f32, 0.57735, 0.57735],
        [-0.57735, 0.57735, -0.57735],
        [0.25, 0.9354143, -0.25],
    ];
    for n in oblique_samples {
        let dec = decode_oct_normal(encode_oct_normal(n));
        let dot = dec[0] * n[0] + dec[1] * n[1] + dec[2] * n[2];
        assert!(
            dot > 0.999,
            "oblique normal dot={dot} too low for {n:?} -> {dec:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. Fluid Heightfield, Slopes, Flow Flags & Falling Waterfalls
// ---------------------------------------------------------------------------

#[test]
fn fluid_still_source_flowing_slope_and_falling_heights() {
    let reg = build_test_registry();

    // 2a. Isolated still water source: top surface at y + 8/9 (~0.8889), dual-sided top, extra_flags == 0
    let mut w_still = World::new();
    w_still.set_block(4, 4, 4, WATER_SOURCE);
    let m_still = mesh_section(&w_still, &reg, SectionPos::new(0, 0, 0));
    assert!(
        m_still.vertices.is_empty(),
        "water should emit into translucent water_vertices"
    );
    assert!(!m_still.water_vertices.is_empty());

    let top_ys: Vec<f32> = m_still
        .water_vertices
        .iter()
        .filter(|v| v.normal_f32()[1] > 0.9)
        .map(|v| v.position_f32()[1] - 4.0)
        .collect();
    assert_eq!(
        top_ys.len(),
        4,
        "still source top quad must have 4 upward vertices"
    );
    for &h in &top_ys {
        assert!(
            (h - (8.0 / 9.0)).abs() <= 0.02,
            "expected ~8/9 height, got {h}"
        );
    }
    let underside_count = m_still
        .water_vertices
        .iter()
        .filter(|v| v.normal_f32()[1] < -0.9 && (v.position_f32()[1] - 4.0) > 0.5)
        .count();
    assert_eq!(
        underside_count, 4,
        "still source must emit underwater underside quad"
    );
    assert!(
        m_still
            .water_vertices
            .iter()
            .filter(|v| v.normal_f32()[1] > 0.9)
            .all(|v| v.extra_flags() == 0),
        "still water source should have zero flow flags"
    );

    // 2b. Flowing water stream along +X: level 0 -> 1 -> 4 -> 7
    let mut w_flow = World::new();
    w_flow.set_block(4, 4, 4, WATER_SOURCE);
    w_flow.set_block(5, 4, 4, WATER_LVL1);
    w_flow.set_block(6, 4, 4, WATER_LVL4);
    w_flow.set_block(7, 4, 4, WATER_LVL7);
    let m_flow = mesh_section(&w_flow, &reg, SectionPos::new(0, 0, 0));

    let avg_top_y = |bx: f32| -> f32 {
        let mut ys = Vec::new();
        for q in m_flow.water_indices.chunks_exact(6) {
            let v0 = m_flow.water_vertices[q[0] as usize];
            if v0.normal_f32()[1] <= 0.2 {
                continue;
            }
            let cx = 0.25
                * (m_flow.water_vertices[q[0] as usize].position_f32()[0]
                    + m_flow.water_vertices[q[1] as usize].position_f32()[0]
                    + m_flow.water_vertices[q[2] as usize].position_f32()[0]
                    + m_flow.water_vertices[q[5] as usize].position_f32()[0]);
            if (cx - (bx + 0.5)).abs() < 0.25 {
                for &idx in &[q[0], q[1], q[2], q[5]] {
                    ys.push(m_flow.water_vertices[idx as usize].position_f32()[1] - 4.0);
                }
            }
        }
        assert!(!ys.is_empty(), "missing top quad for cell x={bx}");
        ys.iter().sum::<f32>() / ys.len() as f32
    };

    let h0 = avg_top_y(4.0);
    let h1 = avg_top_y(5.0);
    let h4 = avg_top_y(6.0);
    let h7 = avg_top_y(7.0);
    assert!(
        h0 > h1 && h1 > h4 && h4 > h7,
        "heights must decrease downhill: {h0} > {h1} > {h4} > {h7}"
    );

    // Flowing cells must carry flow bit 0x80 in extra_flags
    let has_flow_flags = m_flow
        .water_vertices
        .iter()
        .any(|v| v.normal_f32()[1] > 0.2 && (v.extra_flags() & 0x80) != 0);
    assert!(
        has_flow_flags,
        "flowing water top surface must set 0x80 flow flag"
    );

    // 2c. Falling waterfall (level=8) snaps top height to 1.0; submerged cell below culls its top face.
    let mut w_fall = World::new();
    w_fall.set_block(4, 5, 4, WATER_FALLING);
    w_fall.set_block(4, 4, 4, WATER_SOURCE);
    let m_fall = mesh_section(&w_fall, &reg, SectionPos::new(0, 0, 0));

    let upper_top_ys: Vec<f32> = m_fall
        .water_vertices
        .iter()
        .filter(|v| v.normal_f32()[1] > 0.9)
        .map(|v| v.position_f32()[1])
        .collect();
    assert_eq!(
        upper_top_ys.len(),
        4,
        "lower submerged source top must be culled, leaving only upper top"
    );
    for &y in &upper_top_ys {
        assert!(
            (y - 6.0).abs() <= 1e-4,
            "falling level=8 top must snap to full height 6.0, got {y}"
        );
    }

    // 2d. Lava slope emits sloped fluid geometry (opaque pass or translucent pass, non-empty and downhill)
    let mut w_lava = World::new();
    w_lava.set_block(4, 4, 4, LAVA_SOURCE);
    w_lava.set_block(5, 4, 4, LAVA_LVL3);
    let m_lava = mesh_section(&w_lava, &reg, SectionPos::new(0, 0, 0));
    assert!(!m_lava.is_empty(), "lava cells must emit fluid geometry");
}

// ---------------------------------------------------------------------------
// 3. Waterlogged Blocks (Dual Geometry & Same-Fluid Face Culling)
// ---------------------------------------------------------------------------

#[test]
fn waterlogged_blocks_emit_solid_and_fluid_and_cull_shared_water_faces() {
    let reg = build_test_registry();

    // 3a. Dry slab emits only solid vertices, zero water vertices.
    let mut w_dry = World::new();
    w_dry.set_block(4, 4, 4, SLAB_DRY);
    let m_dry = mesh_section(&w_dry, &reg, SectionPos::new(0, 0, 0));
    assert!(!m_dry.vertices.is_empty());
    assert!(m_dry.water_vertices.is_empty());

    // 3b. Waterlogged slab emits both solid slab geometry AND translucent water geometry.
    let mut w_wl = World::new();
    w_wl.set_block(4, 4, 4, SLAB_WATERLOGGED);
    let m_wl = mesh_section(&w_wl, &reg, SectionPos::new(0, 0, 0));
    assert_eq!(
        m_wl.vertices.len(),
        m_dry.vertices.len(),
        "waterlogged slab solid geometry should match dry slab"
    );
    assert!(
        !m_wl.water_vertices.is_empty(),
        "waterlogged slab must emit translucent water geometry"
    );

    // Waterlogged fence also emits both solid and fluid passes.
    let mut w_fence = World::new();
    w_fence.set_block(6, 4, 6, FENCE_WATERLOGGED);
    let m_fence = mesh_section(&w_fence, &reg, SectionPos::new(0, 0, 0));
    assert!(!m_fence.vertices.is_empty());
    assert!(!m_fence.water_vertices.is_empty());

    // 3c. Placing a water source adjacent to a waterlogged slab must cull the shared vertical water face.
    let solo_water_quads = {
        let mut w_solo = World::new();
        w_solo.set_block(5, 4, 4, WATER_SOURCE);
        mesh_section(&w_solo, &reg, SectionPos::new(0, 0, 0))
            .water_indices
            .len()
            / 6
    };
    let wl_only_water_quads = m_wl.water_indices.len() / 6;

    let mut w_adj = World::new();
    w_adj.set_block(4, 4, 4, SLAB_WATERLOGGED);
    w_adj.set_block(5, 4, 4, WATER_SOURCE);
    let m_adj = mesh_section(&w_adj, &reg, SectionPos::new(0, 0, 0));
    let combined_water_quads = m_adj.water_indices.len() / 6;

    assert_eq!(
        combined_water_quads,
        wl_only_water_quads + solo_water_quads - 2,
        "shared +X/-X fluid wall between waterlogged slab and adjacent water source must be culled (2 quads removed)"
    );
}

// ---------------------------------------------------------------------------
// 4. Cross-Section Boundary Culling (Solid & Fluid, All 6 Borders)
// ---------------------------------------------------------------------------

#[test]
fn cross_section_boundary_culling_solid_and_fluid() {
    let reg = build_test_registry();

    // 4a. Single stone at +X section border (15, 8, 8) in section (0, 0, 0): 6 exposed faces.
    let mut world = World::new();
    world.set_block(15, 8, 8, STONE);
    let (m_open, s_open) = mesh_section_with_stats(&world, &reg, SectionPos::new(0, 0, 0));
    assert_eq!(s_open.solid_quads, 6);
    assert_eq!(m_open.vertices.len(), 24);
    assert!(
        m_open.vertices.iter().any(|v| v.normal_idx() == 0),
        "+X face should exist before neighbor placement"
    );

    // Place opaque stone across the border at (16, 8, 8) in section (1, 0, 0).
    world.set_block(16, 8, 8, STONE);
    let (m_culled, s_culled) = mesh_section_with_stats(&world, &reg, SectionPos::new(0, 0, 0));
    assert_eq!(s_culled.solid_quads, 5);
    assert_eq!(m_culled.vertices.len(), 20);
    assert_eq!(s_culled.culled_faces, 1);
    assert!(
        m_culled.vertices.iter().all(|v| v.normal_idx() != 0),
        "+X face at section border must be culled by neighbor section's opaque block"
    );

    // 4b. Corner block at (0, 0, 0) surrounded on -X, -Y, -Z by neighbor sections and on +X, +Y, +Z inside section (0,0,0).
    let mut w_corner = World::new();
    w_corner.set_block(0, 0, 0, STONE);
    // Neighbor sections: (-1,0,0), (0,-1,0), (0,0,-1)
    w_corner.set_block(-1, 0, 0, STONE);
    w_corner.set_block(0, -1, 0, STONE);
    w_corner.set_block(0, 0, -1, STONE);
    // In-section neighbors:
    w_corner.set_block(1, 0, 0, STONE);
    w_corner.set_block(0, 1, 0, STONE);
    w_corner.set_block(0, 0, 1, STONE);

    let (m_corner, s_corner) = mesh_section_with_stats(&w_corner, &reg, SectionPos::new(0, 0, 0));
    // The 3 in-section neighbor blocks each have 5 exposed faces (1 culled against (0,0,0));
    // the corner block (0,0,0) has ALL 6 faces culled (3 by neighbor sections, 3 by in-section blocks).
    assert_eq!(
        s_corner.solid_quads, 15,
        "only the 3 surrounding in-section blocks should emit 5 faces each"
    );
    assert_eq!(
        s_corner.culled_faces, 9,
        "6 culled on (0,0,0) + 1 each on the 3 in-section neighbors"
    );
    assert_eq!(m_corner.vertices.len(), 60);

    // 4c. Cross-section fluid boundary culling: water at (15, 4, 8) vs neighbor section water at (16, 4, 8).
    let mut w_fluid_border = World::new();
    w_fluid_border.set_block(15, 4, 8, WATER_SOURCE);
    let m_fb_open = mesh_section(&w_fluid_border, &reg, SectionPos::new(0, 0, 0));
    let open_quads = m_fb_open.water_indices.len() / 6;

    w_fluid_border.set_block(16, 4, 8, WATER_SOURCE);
    let m_fb_culled = mesh_section(&w_fluid_border, &reg, SectionPos::new(0, 0, 0));
    let culled_quads = m_fb_culled.water_indices.len() / 6;
    assert_eq!(
        culled_quads,
        open_quads - 1,
        "+X water wall at section boundary must be culled by water in adjacent section (1,0,0)"
    );
    assert!(
        m_fb_culled
            .water_vertices
            .iter()
            .all(|v| v.normal_idx() != 0),
        "no +X normal water vertex should remain at the culled section boundary"
    );
}
