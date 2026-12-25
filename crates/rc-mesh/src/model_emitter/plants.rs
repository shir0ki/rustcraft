//! Cross-quad plant, flower, crop, coral, and XZ-jitter emitters.

use rc_world::{BiomeTintSource, BlockTint};

use super::emit_uv_cropped_box;
use crate::biome_tint::SectionBiomeGrid;
use crate::non_cube;
use crate::vertex::{DEFAULT_VERTEX_BIOME_RGB, PackedVertex};

/// W09: Deterministic Mojang Vanilla horizontal XZ jitter (`[-0.25, +0.25]` block) for natural
/// foliage, flowers, tall grass, bamboo, mangrove propagules, and pale hanging moss.
#[inline]
pub fn mojang_plant_xz_offset(wx: i32, wz: i32) -> (f32, f32) {
    let mut h = (wx as i64).wrapping_mul(3_129_871) ^ (wz as i64).wrapping_mul(116_129_781);
    h = h
        .wrapping_mul(h)
        .wrapping_mul(42_317_861)
        .wrapping_add(h.wrapping_mul(11));
    let u = ((h >> 16) & 0xF) as f32 / 15.0; // 0.0..=1.0
    let v = ((h >> 24) & 0xF) as f32 / 15.0;
    ((u - 0.5) * 0.5, (v - 0.5) * 0.5)
}

#[inline]
fn plant_uses_xz_jitter(short: &str) -> bool {
    matches!(
        short,
        "short_grass"
            | "tall_grass"
            | "short_dry_grass"
            | "tall_dry_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "bush"
            | "firefly_bush"
            | "dandelion"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "red_tulip"
            | "orange_tulip"
            | "white_tulip"
            | "pink_tulip"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "wither_rose"
            | "torchflower"
            | "sunflower"
            | "lilac"
            | "rose_bush"
            | "peony"
            | "open_eyeblossom"
            | "closed_eyeblossom"
            | "mangrove_propagule"
            | "pale_hanging_moss"
            | "hanging_roots"
            | "bamboo"
    )
}

/// W09: Emit Vanilla `#`-hash crops, potted plants, 6-facing amethyst clusters, thickness-scaled
/// pointed dripstone, coral fans, attached melon/pumpkin stems, or Mojang XZ-jittered foliage crosses.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_cross_quads_for_block(
    verts: &mut Vec<PackedVertex>,
    indices: &mut Vec<u32>,
    x: u32,
    y: u32,
    z: u32,
    wx: i32,
    wz: i32,
    props: &rc_world::BlockProps,
    sky_light: u8,
    block_light: u8,
    biome_grid: &SectionBiomeGrid,
) {
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
    let (tex_id, direct) = props.tile_for_face(0);

    let push_double_quad = |verts: &mut Vec<PackedVertex>,
                            indices: &mut Vec<u32>,
                            corners: [[f32; 3]; 4],
                            uvs: [[f32; 2]; 4],
                            tile: u16,
                            dir_atlas: bool,
                            tint: BlockTint,
                            emissive: bool,
                            extra: u8| {
        for rev in [false, true] {
            let base = verts.len() as u32;
            let order = if rev { [1usize, 0, 3, 2] } else { [0, 1, 2, 3] };
            for i in order {
                let vpos = [
                    x as f32 + corners[i][0],
                    y as f32 + corners[i][1],
                    z as f32 + corners[i][2],
                ];
                let c_src = if tint == BlockTint::None {
                    BiomeTintSource::None
                } else {
                    props.tint_source
                };
                let c_biome_rgb = biome_grid.sample_word3(c_src, vpos[0], vpos[1], vpos[2]);
                let mut v = PackedVertex::from_model_vertex(
                    vpos,
                    [0.0, 1.0, 0.0],
                    uvs[i],
                    3,
                    tile,
                    dir_atlas,
                    tint,
                    sky_light,
                    block_light,
                    c_biome_rgb,
                    extra,
                )
                .with_raw_mat_flags(emissive, true, false, true);
                v = v.with_wind_anchor(props.wind_sway, corners[i][1]);
                verts.push(v);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    };

    // 1. Potted Plants (`potted_*`): 6×6×6 terracotta pot + interior dirt + scaled inner plant.
    if let Some(rest) = short.strip_prefix("potted_") {
        emit_uv_cropped_box(
            verts,
            indices,
            x,
            y,
            z,
            props,
            [5.0 / 16.0, 0.0, 5.0 / 16.0],
            [11.0 / 16.0, 6.0 / 16.0, 11.0 / 16.0],
            0,
            sky_light,
            block_light,
        );
        let (dirt_tile, dirt_dir) = props.tile_for_face(3);
        let dbase = verts.len() as u32;
        for (c, uv) in [
            ([6.0 / 16.0, 4.5 / 16.0, 6.0 / 16.0], [0.25, 0.25]),
            ([6.0 / 16.0, 4.5 / 16.0, 10.0 / 16.0], [0.25, 0.75]),
            ([10.0 / 16.0, 4.5 / 16.0, 10.0 / 16.0], [0.75, 0.75]),
            ([10.0 / 16.0, 4.5 / 16.0, 6.0 / 16.0], [0.75, 0.25]),
        ] {
            verts.push(
                PackedVertex::from_model_vertex(
                    [x as f32 + c[0], y as f32 + c[1], z as f32 + c[2]],
                    [0.0, 1.0, 0.0],
                    uv,
                    3,
                    dirt_tile,
                    dirt_dir,
                    BlockTint::None,
                    sky_light,
                    block_light,
                    DEFAULT_VERTEX_BIOME_RGB,
                    0,
                )
                .with_props_flags(props),
            );
        }
        indices.extend_from_slice(&[dbase, dbase + 1, dbase + 2, dbase, dbase + 2, dbase + 3]);

        let (plant_tile, plant_dir) = props.tile_for_face(2);
        if rest == "cactus" || rest == "bamboo" {
            let (p0, p1) = if rest == "bamboo" {
                (7.0 / 16.0, 9.0 / 16.0)
            } else {
                (6.0 / 16.0, 10.0 / 16.0)
            };
            let mini = non_cube::build_transformed_box_quads(
                [p0, 4.5 / 16.0, p0],
                [p1, 1.0, p1],
                [0.5; 3],
                'y',
                0.0,
                [0.0; 3],
                None,
            );
            for q in &mini {
                let b = verts.len() as u32;
                for i in 0..4 {
                    verts.push(
                        PackedVertex::from_model_vertex(
                            [
                                x as f32 + q.corners[i][0],
                                y as f32 + q.corners[i][1],
                                z as f32 + q.corners[i][2],
                            ],
                            q.normal,
                            q.uvs[i],
                            3,
                            plant_tile,
                            plant_dir,
                            BlockTint::None,
                            sky_light,
                            block_light,
                            DEFAULT_VERTEX_BIOME_RGB,
                            0,
                        )
                        .with_props_flags(props),
                    );
                }
                indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
            }
        } else {
            let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
            let p1 = [
                [4.0 / 16.0, 4.0 / 16.0, 4.0 / 16.0],
                [12.0 / 16.0, 4.0 / 16.0, 12.0 / 16.0],
                [12.0 / 16.0, 1.0, 12.0 / 16.0],
                [4.0 / 16.0, 1.0, 4.0 / 16.0],
            ];
            let p2 = [
                [12.0 / 16.0, 4.0 / 16.0, 4.0 / 16.0],
                [4.0 / 16.0, 4.0 / 16.0, 12.0 / 16.0],
                [4.0 / 16.0, 1.0, 12.0 / 16.0],
                [12.0 / 16.0, 1.0, 4.0 / 16.0],
            ];
            push_double_quad(
                verts, indices, p1, uvs, plant_tile, plant_dir, props.tint, false, 0,
            );
            push_double_quad(
                verts, indices, p2, uvs, plant_tile, plant_dir, props.tint, false, 0,
            );
        }
        return;
    }

    // 2. `#`-Hash 4-Plane Crops (`wheat`, `carrots`, `potatoes`, `beetroots`, `torchflower_crop`, `nether_wart`)
    if matches!(
        short,
        "wheat" | "carrots" | "potatoes" | "beetroots" | "torchflower_crop" | "nether_wart"
    ) {
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let q1 = [
            [4.0 / 16.0, -1.0 / 16.0, 0.0],
            [4.0 / 16.0, -1.0 / 16.0, 1.0],
            [4.0 / 16.0, 15.0 / 16.0, 1.0],
            [4.0 / 16.0, 15.0 / 16.0, 0.0],
        ];
        let q2 = [
            [12.0 / 16.0, -1.0 / 16.0, 0.0],
            [12.0 / 16.0, -1.0 / 16.0, 1.0],
            [12.0 / 16.0, 15.0 / 16.0, 1.0],
            [12.0 / 16.0, 15.0 / 16.0, 0.0],
        ];
        let q3 = [
            [0.0, -1.0 / 16.0, 4.0 / 16.0],
            [1.0, -1.0 / 16.0, 4.0 / 16.0],
            [1.0, 15.0 / 16.0, 4.0 / 16.0],
            [0.0, 15.0 / 16.0, 4.0 / 16.0],
        ];
        let q4 = [
            [0.0, -1.0 / 16.0, 12.0 / 16.0],
            [1.0, -1.0 / 16.0, 12.0 / 16.0],
            [1.0, 15.0 / 16.0, 12.0 / 16.0],
            [0.0, 15.0 / 16.0, 12.0 / 16.0],
        ];
        for q in [q1, q2, q3, q4] {
            push_double_quad(verts, indices, q, uvs, tex_id, direct, props.tint, false, 0);
        }
        return;
    }

    // 3. Attached Pumpkin/Melon Stems: bent stem quad connecting horizontally toward adjacent gourd
    if matches!(short, "attached_pumpkin_stem" | "attached_melon_stem") {
        let facing = props.state_prop("facing").unwrap_or("north");
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let q = match facing {
            "east" => [
                [0.5, 0.0, 0.5],
                [1.0, 0.0, 0.5],
                [1.0, 10.0 / 16.0, 0.5],
                [0.5, 10.0 / 16.0, 0.5],
            ],
            "west" => [
                [0.5, 0.0, 0.5],
                [0.0, 0.0, 0.5],
                [0.0, 10.0 / 16.0, 0.5],
                [0.5, 10.0 / 16.0, 0.5],
            ],
            "south" => [
                [0.5, 0.0, 0.5],
                [0.5, 0.0, 1.0],
                [0.5, 10.0 / 16.0, 1.0],
                [0.5, 10.0 / 16.0, 0.5],
            ],
            _ => [
                [0.5, 0.0, 0.5],
                [0.5, 0.0, 0.0],
                [0.5, 10.0 / 16.0, 0.0],
                [0.5, 10.0 / 16.0, 0.5],
            ],
        };
        push_double_quad(
            verts,
            indices,
            q,
            uvs,
            tex_id,
            direct,
            BlockTint::Foliage,
            false,
            0,
        );
        return;
    }

    // 4. Amethyst Cluster & Buds: 6-way facing crystal cross + soft crystal shimmer bloom (0x10)
    if short == "amethyst_cluster" || short.ends_with("_amethyst_bud") {
        let facing = props.state_prop("facing").unwrap_or("up");
        let (h, inset) = match short {
            "small_amethyst_bud" => (4.0 / 16.0, 4.0 / 16.0),
            "medium_amethyst_bud" => (6.0 / 16.0, 3.0 / 16.0),
            "large_amethyst_bud" => (8.0 / 16.0, 2.0 / 16.0),
            _ => (12.0 / 16.0, 1.0 / 16.0),
        };
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let map_pt = |p: [f32; 3]| -> [f32; 3] {
            match facing {
                "down" => [p[0], 1.0 - p[1], p[2]],
                "north" => [p[0], p[2], 1.0 - p[1]],
                "south" => [p[0], p[2], p[1]],
                "east" => [p[1], p[0], p[2]],
                "west" => [1.0 - p[1], p[0], p[2]],
                _ => p,
            }
        };
        let a = [
            [inset, 0.0, inset],
            [1.0 - inset, 0.0, 1.0 - inset],
            [1.0 - inset, h, 1.0 - inset],
            [inset, h, inset],
        ];
        let b = [
            [1.0 - inset, 0.0, inset],
            [inset, 0.0, 1.0 - inset],
            [inset, h, 1.0 - inset],
            [1.0 - inset, h, inset],
        ];
        let ma = [map_pt(a[0]), map_pt(a[1]), map_pt(a[2]), map_pt(a[3])];
        let mb = [map_pt(b[0]), map_pt(b[1]), map_pt(b[2]), map_pt(b[3])];
        push_double_quad(
            verts,
            indices,
            ma,
            uvs,
            tex_id,
            direct,
            BlockTint::None,
            true,
            0x10,
        );
        push_double_quad(
            verts,
            indices,
            mb,
            uvs,
            tex_id,
            direct,
            BlockTint::None,
            true,
            0x10,
        );
        return;
    }

    // 5. Pointed Dripstone: thickness-scaled cross + vertical_direction=down flip
    if short == "pointed_dripstone" {
        let down = props.state_prop("vertical_direction") == Some("down");
        let pad = match props.state_prop("thickness") {
            Some("tip") | Some("tip_merge") => 5.0 / 16.0,
            Some("frustum") => 3.0 / 16.0,
            Some("middle") => 2.0 / 16.0,
            _ => 0.0,
        };
        let uvs = if down {
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]
        } else {
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]
        };
        let p1 = [
            [pad, 0.0, pad],
            [1.0 - pad, 0.0, 1.0 - pad],
            [1.0 - pad, 1.0, 1.0 - pad],
            [pad, 1.0, pad],
        ];
        let p2 = [
            [1.0 - pad, 0.0, pad],
            [pad, 0.0, 1.0 - pad],
            [pad, 1.0, 1.0 - pad],
            [1.0 - pad, 1.0, pad],
        ];
        push_double_quad(
            verts,
            indices,
            p1,
            uvs,
            tex_id,
            direct,
            BlockTint::None,
            false,
            0,
        );
        push_double_quad(
            verts,
            indices,
            p2,
            uvs,
            tex_id,
            direct,
            BlockTint::None,
            false,
            0,
        );
        return;
    }

    // 6. Coral Fans (wall-tilted 22.5° or floor radial fan)
    if short.ends_with("_coral_wall_fan") || short.ends_with("_coral_fan") {
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        if short.ends_with("_coral_wall_fan") {
            let facing = props.state_prop("facing").unwrap_or("north");
            let q = match facing {
                "east" => [
                    [0.0, 6.0 / 16.0, 0.0],
                    [0.0, 6.0 / 16.0, 1.0],
                    [14.0 / 16.0, 10.0 / 16.0, 1.0],
                    [14.0 / 16.0, 10.0 / 16.0, 0.0],
                ],
                "west" => [
                    [1.0, 6.0 / 16.0, 1.0],
                    [1.0, 6.0 / 16.0, 0.0],
                    [2.0 / 16.0, 10.0 / 16.0, 0.0],
                    [2.0 / 16.0, 10.0 / 16.0, 1.0],
                ],
                "south" => [
                    [0.0, 6.0 / 16.0, 0.0],
                    [1.0, 6.0 / 16.0, 0.0],
                    [1.0, 10.0 / 16.0, 14.0 / 16.0],
                    [0.0, 10.0 / 16.0, 14.0 / 16.0],
                ],
                _ => [
                    [1.0, 6.0 / 16.0, 1.0],
                    [0.0, 6.0 / 16.0, 1.0],
                    [0.0, 10.0 / 16.0, 2.0 / 16.0],
                    [1.0, 10.0 / 16.0, 2.0 / 16.0],
                ],
            };
            push_double_quad(
                verts,
                indices,
                q,
                uvs,
                tex_id,
                direct,
                BlockTint::None,
                false,
                0,
            );
        } else {
            let f1 = [
                [0.0, 1.0 / 16.0, 0.0],
                [1.0, 1.0 / 16.0, 0.0],
                [1.0, 6.0 / 16.0, 1.0],
                [0.0, 6.0 / 16.0, 1.0],
            ];
            let f2 = [
                [0.0, 6.0 / 16.0, 0.0],
                [1.0, 6.0 / 16.0, 0.0],
                [1.0, 1.0 / 16.0, 1.0],
                [0.0, 1.0 / 16.0, 1.0],
            ];
            push_double_quad(
                verts,
                indices,
                f1,
                uvs,
                tex_id,
                direct,
                BlockTint::None,
                false,
                0,
            );
            push_double_quad(
                verts,
                indices,
                f2,
                uvs,
                tex_id,
                direct,
                BlockTint::None,
                false,
                0,
            );
        }
        return;
    }

    // 7. Standard Diagonal Cross Plant with Mojang deterministic XZ jitter (`±0.25` block)
    let (ox, oz) = if plant_uses_xz_jitter(short) {
        mojang_plant_xz_offset(wx, wz)
    } else {
        (0.0, 0.0)
    };
    let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let p1 = [
        [ox, 0.0, oz],
        [1.0 + ox, 0.0, 1.0 + oz],
        [1.0 + ox, 1.0, 1.0 + oz],
        [ox, 1.0, oz],
    ];
    let p2 = [
        [1.0 + ox, 0.0, oz],
        [ox, 0.0, 1.0 + oz],
        [ox, 1.0, 1.0 + oz],
        [1.0 + ox, 1.0, oz],
    ];
    push_double_quad(
        verts,
        indices,
        p1,
        uvs,
        tex_id,
        direct,
        props.tint,
        props.light_emission > 0,
        0,
    );
    push_double_quad(
        verts,
        indices,
        p2,
        uvs,
        tex_id,
        direct,
        props.tint,
        props.light_emission > 0,
        0,
    );
}

