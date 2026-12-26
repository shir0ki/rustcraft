//! 3D isometric GUI inventory block/item icon baking and 64x64 software rasterization.

use std::collections::HashMap;

use super::{TILE_SIZE, VanillaAtlas};

pub const GUI_ICON_ATLAS_SIZE: u32 = 1024;
pub const GUI_ICON_CELL_SIZE: u32 = 32;
pub const GUI_ICON_GRID_DIM: u32 = GUI_ICON_ATLAS_SIZE / GUI_ICON_CELL_SIZE; // 32x32 = 1024 icons

/// Pre-rasterized 1024x1024 `Rgba8UnormSrgb` atlas of 3D orthographic isometric block icons
/// (`30°` X pitch, `225°` Y yaw, `0.625` scale, `gui_light: "side"` 1.0/0.8/0.6 directional shading,
/// 2x2 supersampled from 64x64 to crisp anti-aliased 32x32 cells).
#[derive(Clone)]
pub struct GuiBlockIconAtlas {
    pub width: u32,
    pub height: u32,
    pub cell_size: u32,
    pub rgba: Vec<u8>,
    /// Block short ID -> normalized `[u0, v0, u1, v1]` UV rect inside this atlas.
    pub rects: HashMap<String, [f32; 4]>,
}

impl GuiBlockIconAtlas {
    /// Procedural 1x1 transparent fallback used in unit tests (`VanillaAtlas::empty_for_tests()`).
    pub fn empty_for_tests() -> Self {
        Self {
            width: 1,
            height: 1,
            cell_size: 1,
            rgba: vec![0, 0, 0, 0],
            rects: HashMap::new(),
        }
    }

    pub fn get_uv(&self, block_short_id: &str) -> Option<[f32; 4]> {
        let key = block_short_id
            .strip_prefix("minecraft:")
            .unwrap_or(block_short_id);
        self.rects.get(key).copied()
    }

    /// Rasterizes up to 1024 3D block icons from the loaded `VanillaAtlas` models & textures.
    pub fn build_from_atlas(atlas: &VanillaAtlas) -> Self {
        if atlas.raw_block_models.is_empty() && atlas.block_models.is_empty() {
            return Self::empty_for_tests();
        }
        let max_slots = (GUI_ICON_GRID_DIM * GUI_ICON_GRID_DIM) as usize;
        let mut candidates: Vec<String> = Vec::with_capacity(512);
        let mut seen: std::collections::HashSet<String> =
            std::collections::HashSet::with_capacity(1024);

        let push_unique =
            |id: &str, out: &mut Vec<String>, seen: &mut std::collections::HashSet<String>| {
                if out.len() < max_slots && !id.is_empty() && seen.insert(id.to_owned()) {
                    out.push(id.to_owned());
                }
            };

        // Prioritize iconic blocks & block entities first so they are guaranteed slots in the 32x32 atlas.
        for pri in [
            "grass_block",
            "dirt",
            "stone",
            "cobblestone",
            "oak_planks",
            "oak_log",
            "oak_leaves",
            "crafting_table",
            "furnace",
            "blast_furnace",
            "smoker",
            "chest",
            "trapped_chest",
            "ender_chest",
            "barrel",
            "anvil",
            "chipped_anvil",
            "damaged_anvil",
            "enchanting_table",
            "bookshelf",
            "lantern",
            "soul_lantern",
            "shulker_box",
            "red_bed",
            "glass",
            "oak_stairs",
            "cobblestone_stairs",
            "stone_brick_stairs",
            "brick_stairs",
            "spruce_stairs",
            "oak_slab",
            "cobblestone_slab",
            "stone_brick_slab",
            "brick_slab",
            "smooth_stone_slab",
            "oak_fence",
            "cobblestone_wall",
            "stone_brick_wall",
            "brick_wall",
            "sand",
            "gravel",
            "bricks",
            "stone_bricks",
            "iron_ore",
            "coal_ore",
            "gold_ore",
            "diamond_ore",
            "emerald_ore",
            "obsidian",
            "glowstone",
            "netherrack",
            "tnt",
            "piston",
            "sticky_piston",
            "observer",
            "dispenser",
            "dropper",
            "hopper",
            "bell",
            "grindstone",
            "smithing_table",
            "cartography_table",
            "fletching_table",
            "loom",
            "lectern",
            "stonecutter",
            "composter",
            "beehive",
            "bee_nest",
            "cyan_wool",
            "white_wool",
            "red_wool",
            "spruce_planks",
            "birch_planks",
            "jungle_planks",
            "acacia_planks",
            "dark_oak_planks",
            "cherry_planks",
            "mangrove_planks",
            "bamboo_planks",
            "deepslate",
            "deepslate_bricks",
            "quartz_block",
            "iron_block",
            "gold_block",
            "diamond_block",
            "emerald_block",
            "netherite_block",
            "copper_block",
            "amethyst_block",
            "moss_block",
        ] {
            push_unique(pri, &mut candidates, &mut seen);
        }

        // Fill remaining slots with all 3D blockstates from `minecraft.jar`, excluding flat 2D items.
        let mut all_keys: Vec<&String> = atlas.blockstate_defs.keys().collect();
        all_keys.sort();
        for key in all_keys {
            if is_flat_2d_item_block(key) {
                continue;
            }
            push_unique(key, &mut candidates, &mut seen);
            if candidates.len() >= max_slots {
                break;
            }
        }

        let mut rgba = vec![0u8; (GUI_ICON_ATLAS_SIZE * GUI_ICON_ATLAS_SIZE * 4) as usize];
        let mut rects = HashMap::with_capacity(candidates.len());
        let mut ss_rgba = vec![0u8; 64 * 64 * 4];
        let mut ss_depth = vec![f32::INFINITY; 64 * 64];
        let inv_size = 1.0 / GUI_ICON_ATLAS_SIZE as f32;

        for (slot_idx, id) in candidates.iter().enumerate() {
            let quads = build_gui_icon_quads(atlas, id);
            if quads.is_empty() {
                continue;
            }
            let biome_tint = gui_icon_biome_tint(id);
            rasterize_gui_icon_64(atlas, &quads, biome_tint, &mut ss_rgba, &mut ss_depth);

            let gx = (slot_idx as u32) % GUI_ICON_GRID_DIM;
            let gy = (slot_idx as u32) / GUI_ICON_GRID_DIM;
            let dst_x0 = gx * GUI_ICON_CELL_SIZE;
            let dst_y0 = gy * GUI_ICON_CELL_SIZE;

            // 2x2 box-filter downsample from 64x64 supersampled buffer to crisp 32x32 RGBA8 cell.
            for py in 0..GUI_ICON_CELL_SIZE {
                for px in 0..GUI_ICON_CELL_SIZE {
                    let mut acc_r = 0u32;
                    let mut acc_g = 0u32;
                    let mut acc_b = 0u32;
                    let mut acc_a = 0u32;
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let sx = px * 2 + dx;
                            let sy = py * 2 + dy;
                            let sidx = ((sy * 64 + sx) * 4) as usize;
                            let a = ss_rgba[sidx + 3] as u32;
                            if a > 0 {
                                acc_r += ss_rgba[sidx] as u32 * a;
                                acc_g += ss_rgba[sidx + 1] as u32 * a;
                                acc_b += ss_rgba[sidx + 2] as u32 * a;
                                acc_a += a;
                            }
                        }
                    }
                    let didx = (((dst_y0 + py) * GUI_ICON_ATLAS_SIZE + (dst_x0 + px)) * 4) as usize;
                    #[allow(clippy::manual_checked_ops)]
                    if acc_a > 0 {
                        rgba[didx] = (acc_r / acc_a).min(255) as u8;
                        rgba[didx + 1] = (acc_g / acc_a).min(255) as u8;
                        rgba[didx + 2] = (acc_b / acc_a).min(255) as u8;
                        rgba[didx + 3] = (acc_a / 4).min(255) as u8;
                    }
                }
            }

            let u0 = dst_x0 as f32 * inv_size;
            let v0 = dst_y0 as f32 * inv_size;
            let u1 = (dst_x0 + GUI_ICON_CELL_SIZE) as f32 * inv_size;
            let v1 = (dst_y0 + GUI_ICON_CELL_SIZE) as f32 * inv_size;
            rects.insert(id.clone(), [u0, v0, u1, v1]);
        }

        log::info!(
            "[assets] rasterized {} 3D isometric GUI block icons into {}x{} GuiBlockIconAtlas",
            rects.len(),
            GUI_ICON_ATLAS_SIZE,
            GUI_ICON_ATLAS_SIZE
        );
        Self {
            width: GUI_ICON_ATLAS_SIZE,
            height: GUI_ICON_ATLAS_SIZE,
            cell_size: GUI_ICON_CELL_SIZE,
            rgba,
            rects,
        }
    }
}

fn is_flat_2d_item_block(id: &str) -> bool {
    matches!(
        id,
        "air"
            | "cave_air"
            | "void_air"
            | "water"
            | "lava"
            | "fire"
            | "soul_fire"
            | "nether_portal"
            | "end_portal"
            | "torch"
            | "wall_torch"
            | "soul_torch"
            | "soul_wall_torch"
            | "redstone_torch"
            | "redstone_wall_torch"
            | "redstone_wire"
            | "lever"
            | "tripwire"
            | "tripwire_hook"
            | "ladder"
            | "vine"
            | "scaffolding"
            | "lily_pad"
            | "seagrass"
            | "tall_seagrass"
            | "kelp"
            | "kelp_plant"
            | "sugar_cane"
            | "bamboo"
            | "cactus"
            | "cobweb"
            | "rail"
            | "powered_rail"
            | "detector_rail"
            | "activator_rail"
            | "short_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "poppy"
            | "dandelion"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "oxeye_daisy"
            | "cornflower"
            | "lily_of_the_valley"
            | "wither_rose"
            | "sunflower"
            | "lilac"
            | "rose_bush"
            | "peony"
            | "brown_mushroom"
            | "red_mushroom"
            | "crimson_fungus"
            | "warped_fungus"
            | "crimson_roots"
            | "warped_roots"
            | "nether_sprouts"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "sweet_berry_bush"
            | "pink_petals"
            | "spore_blossom"
            | "hanging_roots"
            | "glow_lichen"
            | "sculk_vein"
            | "iron_bars"
            | "chain"
            | "end_rod"
            | "repeater"
            | "comparator"
            | "string"
            | "barrier"
            | "structure_void"
            | "light"
    ) || id.ends_with("_sapling")
        || id.ends_with("_tulip")
        || id.ends_with("_pane")
        || id.ends_with("_door")
        || id.ends_with("_sign")
        || id.ends_with("_banner")
        || id.ends_with("_carpet")
        || id.ends_with("_coral_fan")
        || id.ends_with("_candle")
        || id.starts_with("potted_")
}

fn gui_icon_biome_tint(id: &str) -> [f32; 3] {
    if id == "grass_block" {
        [0.49, 0.78, 0.30]
    } else if id.ends_with("_leaves")
        && !id.contains("cherry")
        && !id.contains("azalea")
        && !id.contains("spruce")
        && !id.contains("birch")
    {
        [0.42, 0.74, 0.28]
    } else if id.contains("spruce_leaves") {
        [0.38, 0.60, 0.38]
    } else if id.contains("birch_leaves") {
        [0.50, 0.68, 0.34]
    } else {
        [1.0, 1.0, 1.0]
    }
}

struct GuiIconQuad {
    corners: [[f32; 3]; 4],
    normal: [f32; 3],
    uvs: [[f32; 2]; 4],
    tile_idx: u32,
    tint_index: Option<i32>,
    solid_color: Option<[u8; 4]>,
}

fn push_solid_box_quads(out: &mut Vec<GuiIconQuad>, mn: [f32; 3], mx: [f32; 3], col: [u8; 4]) {
    let (x0, y0, z0) = (mn[0], mn[1], mn[2]);
    let (x1, y1, z1) = (mx[0], mx[1], mx[2]);
    let uv0 = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        (
            [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
            [0.0, 1.0, 0.0],
        ), // +Y top
        (
            [[x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [x0, y0, z0]],
            [0.0, -1.0, 0.0],
        ), // -Y bottom
        (
            [[x0, y1, z1], [x1, y1, z1], [x1, y0, z1], [x0, y0, z1]],
            [0.0, 0.0, 1.0],
        ), // +Z
        (
            [[x1, y1, z0], [x0, y1, z0], [x0, y0, z0], [x1, y0, z0]],
            [0.0, 0.0, -1.0],
        ), // -Z
        (
            [[x1, y1, z1], [x1, y1, z0], [x1, y0, z0], [x1, y0, z1]],
            [1.0, 0.0, 0.0],
        ), // +X
        (
            [[x0, y1, z0], [x0, y1, z1], [x0, y0, z1], [x0, y0, z0]],
            [-1.0, 0.0, 0.0],
        ), // -X
    ];
    for (corners, normal) in faces {
        out.push(GuiIconQuad {
            corners,
            normal,
            uvs: uv0,
            tile_idx: 0,
            tint_index: None,
            solid_color: Some(col),
        });
    }
}

fn build_gui_icon_quads(atlas: &VanillaAtlas, id: &str) -> Vec<GuiIconQuad> {
    use rc_mesh::block_model::resolve_block_model_chain;
    use rc_mesh::blockstate::{AppliedModelRef, bake_applied_model_quads};

    // Special block-entity 3D models matching Vanilla Chest / Ender Chest / Trapped Chest / Shulker Box.
    if id == "chest" || id == "trapped_chest" || id == "ender_chest" {
        let mut q = Vec::with_capacity(18);
        let body = if id == "ender_chest" {
            [32, 46, 48, 255]
        } else if id == "trapped_chest" {
            [176, 122, 62, 255]
        } else {
            [178, 128, 60, 255]
        };
        let trim = if id == "ender_chest" {
            [18, 28, 30, 255]
        } else {
            [110, 78, 36, 255]
        };
        let latch = if id == "trapped_chest" {
            [218, 118, 92, 255]
        } else {
            [210, 212, 216, 255]
        };
        // Main chest body (1..15, 0..14, 1..15)
        push_solid_box_quads(
            &mut q,
            [1.0 / 16.0, 0.0, 1.0 / 16.0],
            [15.0 / 16.0, 14.0 / 16.0, 15.0 / 16.0],
            body,
        );
        // Recessed lid seam stripe
        push_solid_box_quads(
            &mut q,
            [0.9 / 16.0, 9.0 / 16.0, 0.9 / 16.0],
            [15.1 / 16.0, 9.9 / 16.0, 15.1 / 16.0],
            trim,
        );
        // Front silver/iron latch
        push_solid_box_quads(
            &mut q,
            [7.0 / 16.0, 7.0 / 16.0, 0.0],
            [9.0 / 16.0, 11.0 / 16.0, 1.2 / 16.0],
            latch,
        );
        return q;
    }
    if id == "shulker_box" || id.ends_with("_shulker_box") {
        let mut q = Vec::with_capacity(12);
        push_solid_box_quads(
            &mut q,
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [148, 102, 148, 255],
        );
        push_solid_box_quads(
            &mut q,
            [-0.01, 0.44, -0.01],
            [1.01, 0.50, 1.01],
            [108, 70, 110, 255],
        );
        return q;
    }

    // Prefer exact Mojang block model JSON chain via `rc_mesh::block_model::resolve_block_model_chain`!
    let resolve_model = |stem: &str| {
        resolve_block_model_chain(stem, |mid| {
            let k = mid.strip_prefix("minecraft:").unwrap_or(mid);
            let k = k.strip_prefix("block/").unwrap_or(k);
            atlas.raw_block_models.get(k).cloned()
        })
    };
    let mut resolved = atlas
        .item_model_defs
        .get(id)
        .and_then(|def| def.primary_model.as_deref())
        .and_then(|m| {
            let norm = m.strip_prefix("minecraft:").unwrap_or(m);
            norm.strip_prefix("block/").and_then(resolve_model)
        });
    if resolved.is_none() {
        resolved = resolve_model(id);
    }
    if resolved.is_none() {
        if let Some(stem) = atlas.blockstate_models.get(id) {
            resolved = resolve_model(stem);
        }
    }
    if let Some(model) = resolved {
        if !model.elements.is_empty() {
            let mut raw = Vec::new();
            let mut lookup_tile = |tex: &str| -> u32 {
                let norm = tex.strip_prefix("minecraft:").unwrap_or(tex);
                atlas
                    .tile_index
                    .get(norm)
                    .or_else(|| atlas.tile_index.get(&format!("block/{norm}")))
                    .copied()
                    .unwrap_or(atlas.core.stone)
            };
            let mref = AppliedModelRef {
                model: id.to_owned(),
                rot_x: 0,
                rot_y: 0,
                uvlock: false,
            };
            bake_applied_model_quads(&model, &mref, &mut lookup_tile, &mut raw);
            if !raw.is_empty() {
                return raw
                    .into_iter()
                    .map(|q| GuiIconQuad {
                        corners: q.quad.corners,
                        normal: q.quad.normal,
                        uvs: q.uvs,
                        tile_idx: q.quad.tile_idx,
                        tint_index: q.tint_index,
                        solid_color: None,
                    })
                    .collect();
            }
        }
    }

    // Fallback: simple unit cube from parsed block_models top/side/front tiles
    if let Some(m) = atlas.block_models.get(id) {
        let side_k = m.side.as_deref().or(m.top.as_deref());
        if let Some(side_t) = side_k.and_then(|k| atlas.tile_index.get(k).copied()) {
            let top_t = m
                .top
                .as_deref()
                .and_then(|k| atlas.tile_index.get(k).copied())
                .unwrap_or(side_t);
            let front_t = m
                .front
                .as_deref()
                .and_then(|k| atlas.tile_index.get(k).copied())
                .unwrap_or(side_t);
            let hr = m.height_ratio.clamp(0.15, 1.0);
            let uv0 = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            let is_grass = id == "grass_block";
            return vec![
                GuiIconQuad {
                    corners: [
                        [0.0, hr, 0.0],
                        [1.0, hr, 0.0],
                        [1.0, hr, 1.0],
                        [0.0, hr, 1.0],
                    ],
                    normal: [0.0, 1.0, 0.0],
                    uvs: uv0,
                    tile_idx: top_t,
                    tint_index: if is_grass { Some(0) } else { None },
                    solid_color: None,
                },
                GuiIconQuad {
                    corners: [
                        [1.0, hr, 0.0],
                        [0.0, hr, 0.0],
                        [0.0, 0.0, 0.0],
                        [1.0, 0.0, 0.0],
                    ],
                    normal: [0.0, 0.0, -1.0],
                    uvs: uv0,
                    tile_idx: front_t,
                    tint_index: None,
                    solid_color: None,
                },
                GuiIconQuad {
                    corners: [
                        [0.0, hr, 0.0],
                        [0.0, hr, 1.0],
                        [0.0, 0.0, 1.0],
                        [0.0, 0.0, 0.0],
                    ],
                    normal: [-1.0, 0.0, 0.0],
                    uvs: uv0,
                    tile_idx: side_t,
                    tint_index: None,
                    solid_color: None,
                },
                GuiIconQuad {
                    corners: [
                        [0.0, hr, 1.0],
                        [1.0, hr, 1.0],
                        [1.0, 0.0, 1.0],
                        [0.0, 0.0, 1.0],
                    ],
                    normal: [0.0, 0.0, 1.0],
                    uvs: uv0,
                    tile_idx: front_t,
                    tint_index: None,
                    solid_color: None,
                },
                GuiIconQuad {
                    corners: [
                        [1.0, hr, 1.0],
                        [1.0, hr, 0.0],
                        [1.0, 0.0, 0.0],
                        [1.0, 0.0, 1.0],
                    ],
                    normal: [1.0, 0.0, 0.0],
                    uvs: uv0,
                    tile_idx: side_t,
                    tint_index: None,
                    solid_color: None,
                },
            ];
        }
    }
    Vec::new()
}

/// Software Z-buffer rasterizer at 64x64 with exact Mojang `gui` orthographic matrix
/// (`rot_x = 30°`, `rot_y = 225°`, `scale = 0.625`) and `gui_light: "side"` directional shading.
fn rasterize_gui_icon_64(
    atlas: &VanillaAtlas,
    quads: &[GuiIconQuad],
    biome_tint: [f32; 3],
    out_rgba: &mut [u8],
    depth_buf: &mut [f32],
) {
    out_rgba.fill(0);
    depth_buf.fill(f32::INFINITY);

    let (sin_y, cos_y) = 225.0_f32.to_radians().sin_cos();
    let (sin_x, cos_x) = 30.0_f32.to_radians().sin_cos();
    let scale = 0.625_f32;
    let xform = |p: [f32; 3]| -> [f32; 3] {
        let cx = p[0] - 0.5;
        let cy = p[1] - 0.5;
        let cz = p[2] - 0.5;
        let rx = cx * cos_y + cz * sin_y;
        let rz = -cx * sin_y + cz * cos_y;
        let ry = cy * cos_x - rz * sin_x;
        let rz2 = cy * sin_x + rz * cos_x;
        [rx * scale, ry * scale, rz2 * scale]
    };
    let xform_dir = |n: [f32; 3]| -> [f32; 3] {
        let rx = n[0] * cos_y + n[2] * sin_y;
        let rz = -n[0] * sin_y + n[2] * cos_y;
        let ry = n[1] * cos_x - rz * sin_x;
        let rz2 = n[1] * sin_x + rz * cos_x;
        [rx, ry, rz2]
    };

    let atlas_cols = (atlas.width / TILE_SIZE).max(1);
    let view_half = 0.54_f32;
    let to_screen = |p: [f32; 3]| -> [f32; 3] {
        let sx = (p[0] / view_half * 0.5 + 0.5) * 64.0;
        let sy = (0.5 - p[1] / view_half * 0.5) * 64.0;
        [sx, sy, -p[2]]
    };

    for q in quads {
        let rn = xform_dir(q.normal);
        // Backface cull quads facing strictly away from the orthographic camera
        if rn[2] < -0.05 {
            continue;
        }
        // Mojang `gui_light: "side"` authentic 3-face shading (top 1.0, left 0.8, right 0.6, bottom 0.5)
        let shade = if q.normal[1] > 0.5 {
            1.0
        } else if q.normal[1] < -0.5 {
            0.50
        } else if rn[0] < 0.0 {
            0.80
        } else {
            0.60
        };
        let tint = if q.tint_index.is_some() {
            [
                biome_tint[0] * shade,
                biome_tint[1] * shade,
                biome_tint[2] * shade,
            ]
        } else {
            [shade, shade, shade]
        };

        let p = [
            to_screen(xform(q.corners[0])),
            to_screen(xform(q.corners[1])),
            to_screen(xform(q.corners[2])),
            to_screen(xform(q.corners[3])),
        ];
        let tris = [(0, 1, 2), (0, 2, 3)];
        let t_col = q.tile_idx % atlas_cols;
        let t_row = q.tile_idx / atlas_cols;

        for (i0, i1, i2) in tris {
            let (a, b, c) = (p[i0], p[i1], p[i2]);
            let (uva, uvb, uvc) = (q.uvs[i0], q.uvs[i1], q.uvs[i2]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area.abs() < 1e-4 {
                continue;
            }
            let inv_area = 1.0 / area;
            let min_x = a[0].min(b[0]).min(c[0]).floor().max(0.0) as i32;
            let max_x = a[0].max(b[0]).max(c[0]).ceil().min(63.0) as i32;
            let min_y = a[1].min(b[1]).min(c[1]).floor().max(0.0) as i32;
            let max_y = a[1].max(b[1]).max(c[1]).ceil().min(63.0) as i32;

            for py in min_y..=max_y {
                let fy = py as f32 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = ((b[0] - fx) * (c[1] - fy) - (b[1] - fy) * (c[0] - fx)) * inv_area;
                    let w1 = ((c[0] - fx) * (a[1] - fy) - (c[1] - fy) * (a[0] - fx)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -0.001 || w1 < -0.001 || w2 < -0.001 {
                        continue;
                    }
                    let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                    let pidx = (py as u32 * 64 + px as u32) as usize;
                    if z >= depth_buf[pidx] {
                        continue;
                    }
                    let (sr, sg, sb, sa) = if let Some(sc) = q.solid_color {
                        (sc[0], sc[1], sc[2], sc[3])
                    } else {
                        let u = (w0 * uva[0] + w1 * uvb[0] + w2 * uvc[0]).clamp(0.0, 0.999);
                        let v = (w0 * uva[1] + w1 * uvb[1] + w2 * uvc[1]).clamp(0.0, 0.999);
                        let tx =
                            t_col * TILE_SIZE + ((u * TILE_SIZE as f32) as u32).min(TILE_SIZE - 1);
                        let ty =
                            t_row * TILE_SIZE + ((v * TILE_SIZE as f32) as u32).min(TILE_SIZE - 1);
                        if tx >= atlas.width || ty >= atlas.height {
                            continue;
                        }
                        let tidx = ((ty * atlas.width + tx) * 4) as usize;
                        if tidx + 3 >= atlas.rgba.len() {
                            continue;
                        }
                        (
                            atlas.rgba[tidx],
                            atlas.rgba[tidx + 1],
                            atlas.rgba[tidx + 2],
                            atlas.rgba[tidx + 3],
                        )
                    };
                    if sa < 16 {
                        continue;
                    }
                    depth_buf[pidx] = z;
                    let oidx = pidx * 4;
                    out_rgba[oidx] = (sr as f32 * tint[0]).clamp(0.0, 255.0) as u8;
                    out_rgba[oidx + 1] = (sg as f32 * tint[1]).clamp(0.0, 255.0) as u8;
                    out_rgba[oidx + 2] = (sb as f32 * tint[2]).clamp(0.0, 255.0) as u8;
                    out_rgba[oidx + 3] = sa;
                }
            }
        }
    }
}

// ============================================================================
// Item State Model & Texture Evaluation Sync for Isometric Icons (F19)
// ============================================================================

/// Shared runtime item state snapshot evaluated against F18 `ItemDefinition`
/// (`minecraft:model` / `condition` / `select` / `composite`) for both
/// isometric GUI icons and first-person held item rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemRenderState {
    pub item_id: String,
    pub using_item: bool,
    pub broken: bool,
    pub damaged: bool,
    pub fishing_rod_cast: bool,
    pub display_context: &'static str,
    pub charge_type: Option<&'static str>,
    pub custom_model_data_str: Option<String>,
    pub custom_model_data_flag: Option<bool>,
    pub dye_rgb: Option<u32>,
    pub potion_rgb: Option<u32>,
    pub pull_progress: f32,
    pub bundle_selected_item: Option<String>,
    pub bundle_fullness: f32,
    pub compass_angle: f32,
    pub clock_time: f32,
}

impl Default for ItemRenderState {
    fn default() -> Self {
        Self {
            item_id: String::new(),
            using_item: false,
            broken: false,
            damaged: false,
            fishing_rod_cast: false,
            display_context: "gui",
            charge_type: None,
            custom_model_data_str: None,
            custom_model_data_flag: None,
            dye_rgb: None,
            potion_rgb: None,
            pull_progress: 0.0,
            bundle_selected_item: None,
            bundle_fullness: 0.0,
            compass_angle: 0.0,
            clock_time: 0.0,
        }
    }
}

impl ItemRenderState {
    pub fn for_gui(item_id: impl Into<String>) -> Self {
        Self {
            item_id: item_id.into(),
            display_context: "gui",
            ..Self::default()
        }
    }

    /// Build an `rc_mesh::item_model::ItemEvalContext` matching vanilla 1.21.4+ / 26.4.1 properties.
    pub fn to_eval_context(&self) -> rc_mesh::item_model::ItemEvalContext {
        let mut ctx = rc_mesh::item_model::ItemEvalContext::default()
            .with_bool("minecraft:using_item", self.using_item)
            .with_bool("minecraft:broken", self.broken)
            .with_bool("minecraft:damaged", self.damaged)
            .with_bool("minecraft:fishing_rod/cast", self.fishing_rod_cast)
            .with_select("minecraft:display_context", self.display_context)
            .with_numeric("minecraft:use_duration", self.pull_progress)
            .with_numeric("minecraft:crossbow/pull", self.pull_progress)
            .with_numeric("minecraft:damage", if self.damaged { 1.0 } else { 0.0 });

        if let Some(charge) = self.charge_type {
            ctx = ctx.with_select("minecraft:charge_type", charge);
        } else {
            ctx = ctx.with_select("minecraft:charge_type", "none");
        }
        if let Some(ref s) = self.custom_model_data_str {
            ctx = ctx.with_select("minecraft:custom_model_data", s.clone());
        }
        if let Some(flag) = self.custom_model_data_flag {
            ctx = ctx.with_bool("minecraft:custom_model_data", flag);
        }
        if let Some(sel) = self.bundle_selected_item.as_deref() {
            if !sel.is_empty() {
                ctx = ctx.with_select("minecraft:bundle/selected_item", sel);
            }
        }
        ctx = ctx
            .with_numeric(
                "minecraft:bundle/fullness",
                self.bundle_fullness.clamp(0.0, 1.0),
            )
            .with_numeric("minecraft:compass", self.compass_angle.rem_euclid(1.0))
            .with_numeric("minecraft:time", self.clock_time.rem_euclid(1.0))
            .with_numeric("minecraft:clock", self.clock_time.rem_euclid(1.0));
        ctx
    }
}

/// Single evaluated render layer (from `minecraft:model` or flattened `minecraft:composite`).
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatedItemLayer {
    pub model_id: String,
    pub texture_key: String,
    pub tile_idx: Option<u32>,
    pub tint_rgb: [f32; 3],
}

/// Complete evaluated item appearance synchronized between isometric icons & first-person hand.
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatedItemAppearance {
    pub layers: Vec<EvaluatedItemLayer>,
    pub primary_model: String,
    pub primary_tile: Option<u32>,
    pub primary_tint: [f32; 3],
    pub hand_animation_on_swap: bool,
    pub oversized_in_gui: bool,
    pub primary_special: Option<rc_mesh::item_model::SpecialModelMeta>,
}

#[inline]
fn rgb_u32_to_linear_f32(rgb: u32) -> [f32; 3] {
    [
        (((rgb >> 16) & 0xFF) as f32) / 255.0,
        (((rgb >> 8) & 0xFF) as f32) / 255.0,
        ((rgb & 0xFF) as f32) / 255.0,
    ]
}

fn evaluate_tint_source(
    tint: &rc_mesh::item_model::ItemTintSource,
    state: &ItemRenderState,
    item_short_id: &str,
) -> [f32; 3] {
    use rc_mesh::item_model::ItemTintSource;
    match tint {
        ItemTintSource::Constant { value } => rgb_u32_to_linear_f32(*value),
        ItemTintSource::Dye { default } => rgb_u32_to_linear_f32(state.dye_rgb.unwrap_or(*default)),
        ItemTintSource::Potion { default } => {
            rgb_u32_to_linear_f32(state.potion_rgb.unwrap_or(*default))
        }
        ItemTintSource::Grass { .. } => gui_icon_biome_tint(item_short_id),
        ItemTintSource::Firework { default }
        | ItemTintSource::MapColor { default }
        | ItemTintSource::Team { default }
        | ItemTintSource::CustomModelData { default, .. }
        | ItemTintSource::Unknown { default, .. } => rgb_u32_to_linear_f32(*default),
    }
}

fn resolve_model_texture_tile(atlas: &VanillaAtlas, model_id: &str) -> (String, Option<u32>) {
    let norm = model_id.strip_prefix("minecraft:").unwrap_or(model_id);
    if let Some(&idx) = atlas.tile_index.get(norm) {
        return (norm.to_string(), Some(idx));
    }
    let item_key = format!("item/{}", norm.strip_prefix("item/").unwrap_or(norm));
    if let Some(&idx) = atlas.tile_index.get(&item_key) {
        return (item_key, Some(idx));
    }
    let block_key = format!("block/{}", norm.strip_prefix("block/").unwrap_or(norm));
    if let Some(&idx) = atlas.tile_index.get(&block_key) {
        return (block_key, Some(idx));
    }
    if let Some(short) = norm.strip_prefix("block/") {
        if let Some(bm) = atlas.block_models.get(short) {
            for cand in [bm.front.as_deref(), bm.side.as_deref(), bm.top.as_deref()]
                .into_iter()
                .flatten()
            {
                if let Some(&idx) = atlas.tile_index.get(cand) {
                    return (cand.to_string(), Some(idx));
                }
            }
        }
    }
    (norm.to_string(), None)
}

fn fallback_state_model_id(short_id: &str, state: &ItemRenderState) -> String {
    match short_id {
        "bow" if state.using_item && state.pull_progress > 0.001 => {
            let stage = if state.pull_progress >= 0.90 {
                2
            } else if state.pull_progress >= 0.65 {
                1
            } else {
                0
            };
            format!("minecraft:item/bow_pulling_{stage}")
        }
        "crossbow" => match state.charge_type {
            Some("arrow") => "minecraft:item/crossbow_arrow".to_string(),
            Some("rocket") | Some("firework") => "minecraft:item/crossbow_firework".to_string(),
            _ if state.using_item && state.pull_progress > 0.001 => {
                let stage = if state.pull_progress >= 0.99 {
                    2
                } else if state.pull_progress >= 0.58 {
                    1
                } else {
                    0
                };
                format!("minecraft:item/crossbow_pulling_{stage}")
            }
            _ => "minecraft:item/crossbow_standby".to_string(),
        },
        "fishing_rod" if state.fishing_rod_cast => "minecraft:item/fishing_rod_cast".to_string(),
        "elytra" if state.broken => "minecraft:item/broken_elytra".to_string(),
        other => format!("minecraft:item/{other}"),
    }
}

/// Evaluate an item's active model layers, atlas tile indices, and tint colors for `state`.
///
/// Prefers the parsed F18 `ItemDefinition` (`minecraft:model`/`condition`/`select`/`composite`)
/// when supplied, and falls back to `VanillaAtlas::item_model_defs` + vanilla item state rules.
pub fn evaluate_item_appearance(
    atlas: &VanillaAtlas,
    definition: Option<&rc_mesh::item_model::ItemDefinition>,
    state: &ItemRenderState,
) -> Result<EvaluatedItemAppearance, String> {
    let short_id = state
        .item_id
        .strip_prefix("minecraft:")
        .unwrap_or(&state.item_id);
    if short_id.is_empty() && definition.is_none() {
        return Err(
            "cannot evaluate item appearance: empty item_id and no ItemDefinition".to_string(),
        );
    }

    if let Some(def) = definition {
        let ctx = state.to_eval_context();
        let resolved = def.model.resolve(&ctx);
        let primary_special = resolved.iter().find_map(|r| r.special.clone());
        let mut layers = Vec::with_capacity(resolved.len());
        for leaf in resolved {
            let (texture_key, tile_idx) = resolve_model_texture_tile(atlas, &leaf.model);
            let tint_rgb = leaf
                .tints
                .first()
                .map(|t| evaluate_tint_source(t, state, short_id))
                .unwrap_or([1.0, 1.0, 1.0]);
            layers.push(EvaluatedItemLayer {
                model_id: leaf.model,
                texture_key,
                tile_idx,
                tint_rgb,
            });
        }
        let primary_model = layers
            .first()
            .map(|l| l.model_id.clone())
            .unwrap_or_else(|| format!("minecraft:item/{short_id}"));
        let primary_tile = layers.iter().find_map(|l| l.tile_idx);
        let primary_tint = layers
            .first()
            .map(|l| l.tint_rgb)
            .unwrap_or([1.0, 1.0, 1.0]);
        return Ok(EvaluatedItemAppearance {
            layers,
            primary_model,
            primary_tile,
            primary_tint,
            hand_animation_on_swap: def.hand_animation_on_swap,
            oversized_in_gui: def.oversized_in_gui,
            primary_special,
        });
    }

    let meta = atlas.item_model_defs.get(short_id);
    let model_id = if state.using_item
        || state.fishing_rod_cast
        || state.broken
        || matches!(state.charge_type, Some("arrow" | "rocket" | "firework"))
    {
        fallback_state_model_id(short_id, state)
    } else if let Some(primary) = meta.and_then(|m| m.primary_model.clone()) {
        primary
    } else {
        fallback_state_model_id(short_id, state)
    };

    let (texture_key, tile_idx) = resolve_model_texture_tile(atlas, &model_id);
    let tint_rgb = if let Some(rgb) = state.dye_rgb.or(state.potion_rgb) {
        rgb_u32_to_linear_f32(rgb)
    } else {
        gui_icon_biome_tint(short_id)
    };
    let layer = EvaluatedItemLayer {
        model_id: model_id.clone(),
        texture_key,
        tile_idx,
        tint_rgb,
    };

    Ok(EvaluatedItemAppearance {
        layers: vec![layer],
        primary_model: model_id,
        primary_tile: tile_idx,
        primary_tint: tint_rgb,
        hand_animation_on_swap: meta.map(|m| m.hand_animation_on_swap).unwrap_or(true),
        oversized_in_gui: meta.map(|m| m.oversized_in_gui).unwrap_or(false),
        primary_special: None,
    })
}

/// Unified GUI icon appearance evaluator (Track F2):
/// injects bundle selection/fullness, compass angle, and clock time into `ItemRenderState`
/// so `hud.rs` and `inventory.rs` share identical 26.4.1 item model evaluation.
pub fn evaluate_item_icon_appearance(
    atlas: &VanillaAtlas,
    definition: Option<&rc_mesh::item_model::ItemDefinition>,
    item_id: &str,
    bundle: Option<&crate::BundleContents>,
    compass_angle: f32,
    clock_time: f32,
) -> Result<EvaluatedItemAppearance, String> {
    let mut state = ItemRenderState::for_gui(item_id);
    state.compass_angle = compass_angle;
    state.clock_time = clock_time;
    if let Some(b) = bundle {
        if crate::is_bundle_item_id(item_id) {
            state.bundle_fullness = (b.weight() as f32 / 64.0).clamp(0.0, 1.0);
            if let Some((sel_id, _)) = b.items.get(b.selected_idx) {
                state.bundle_selected_item = Some(sel_id.clone());
            }
        }
    }
    evaluate_item_appearance(atlas, definition, &state)
}

impl GuiBlockIconAtlas {
    /// Resolve the pre-baked isometric icon UV for an item evaluated under `state`
    /// (forces `display_context = "gui"` so GUI-specific `select` branches match).
    pub fn get_or_eval_uv(
        &self,
        atlas: &VanillaAtlas,
        definition: Option<&rc_mesh::item_model::ItemDefinition>,
        state: &ItemRenderState,
    ) -> Option<[f32; 4]> {
        let mut gui_state = state.clone();
        gui_state.display_context = "gui";
        if let Ok(appearance) = evaluate_item_appearance(atlas, definition, &gui_state) {
            let norm = appearance
                .primary_model
                .strip_prefix("minecraft:")
                .unwrap_or(&appearance.primary_model);
            let stem = norm
                .strip_prefix("block/")
                .or_else(|| norm.strip_prefix("item/"))
                .unwrap_or(norm);
            if let Some(uv) = self.get_uv(stem) {
                return Some(uv);
            }
        }
        self.get_uv(&state.item_id)
    }

    /// Dynamically rasterize a 32x32 RGBA8 icon for an [`EvaluatedItemAppearance`],
    /// using 3D isometric block rasterization when a block model exists or compositing
    /// evaluated 2D item tile layers with per-layer tints otherwise.
    pub fn rasterize_evaluated_icon_32(
        atlas: &VanillaAtlas,
        appearance: &EvaluatedItemAppearance,
    ) -> Result<Vec<u8>, String> {
        let norm = appearance
            .primary_model
            .strip_prefix("minecraft:")
            .unwrap_or(&appearance.primary_model);
        let stem = norm
            .strip_prefix("block/")
            .or_else(|| norm.strip_prefix("item/"))
            .unwrap_or(norm);

        let quads = build_gui_icon_quads(atlas, stem);
        if !quads.is_empty() {
            let mut ss_rgba = vec![0u8; 64 * 64 * 4];
            let mut ss_depth = vec![f32::INFINITY; 64 * 64];
            rasterize_gui_icon_64(
                atlas,
                &quads,
                appearance.primary_tint,
                &mut ss_rgba,
                &mut ss_depth,
            );
            let mut out = vec![0u8; (GUI_ICON_CELL_SIZE * GUI_ICON_CELL_SIZE * 4) as usize];
            for py in 0..GUI_ICON_CELL_SIZE {
                for px in 0..GUI_ICON_CELL_SIZE {
                    let mut acc = [0u32; 4];
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let sidx = (((py * 2 + dy) * 64 + (px * 2 + dx)) * 4) as usize;
                            let a = ss_rgba[sidx + 3] as u32;
                            if a > 0 {
                                acc[0] += ss_rgba[sidx] as u32 * a;
                                acc[1] += ss_rgba[sidx + 1] as u32 * a;
                                acc[2] += ss_rgba[sidx + 2] as u32 * a;
                                acc[3] += a;
                            }
                        }
                    }
                    #[allow(clippy::manual_checked_ops)]
                    if acc[3] > 0 {
                        let didx = ((py * GUI_ICON_CELL_SIZE + px) * 4) as usize;
                        out[didx] = (acc[0] / acc[3]).min(255) as u8;
                        out[didx + 1] = (acc[1] / acc[3]).min(255) as u8;
                        out[didx + 2] = (acc[2] / acc[3]).min(255) as u8;
                        out[didx + 3] = (acc[3] / 4).min(255) as u8;
                    }
                }
            }
            return Ok(out);
        }

        // Composite 2D item layers (nearest-upscaled 16x16 -> 32x32) with per-layer tint.
        let mut out = vec![0u8; (GUI_ICON_CELL_SIZE * GUI_ICON_CELL_SIZE * 4) as usize];
        let atlas_cols = (atlas.width / TILE_SIZE).max(1);
        let mut drew_any = false;
        for layer in &appearance.layers {
            let Some(tile_idx) = layer.tile_idx else {
                continue;
            };
            let t_col = tile_idx % atlas_cols;
            let t_row = tile_idx / atlas_cols;
            for py in 0..GUI_ICON_CELL_SIZE {
                let sy = (py * TILE_SIZE) / GUI_ICON_CELL_SIZE;
                for px in 0..GUI_ICON_CELL_SIZE {
                    let sx = (px * TILE_SIZE) / GUI_ICON_CELL_SIZE;
                    let tx = t_col * TILE_SIZE + sx;
                    let ty = t_row * TILE_SIZE + sy;
                    if tx >= atlas.width || ty >= atlas.height {
                        continue;
                    }
                    let sidx = ((ty * atlas.width + tx) * 4) as usize;
                    if sidx + 3 >= atlas.rgba.len() {
                        continue;
                    }
                    let sa = atlas.rgba[sidx + 3] as f32 / 255.0;
                    if sa <= 0.01 {
                        continue;
                    }
                    drew_any = true;
                    let sr = atlas.rgba[sidx] as f32 * layer.tint_rgb[0];
                    let sg = atlas.rgba[sidx + 1] as f32 * layer.tint_rgb[1];
                    let sb = atlas.rgba[sidx + 2] as f32 * layer.tint_rgb[2];
                    let didx = ((py * GUI_ICON_CELL_SIZE + px) * 4) as usize;
                    let da = out[didx + 3] as f32 / 255.0;
                    let out_a = sa + da * (1.0 - sa);
                    if out_a > 0.0 {
                        out[didx] = ((sr * sa + out[didx] as f32 * da * (1.0 - sa)) / out_a)
                            .clamp(0.0, 255.0) as u8;
                        out[didx + 1] = ((sg * sa + out[didx + 1] as f32 * da * (1.0 - sa)) / out_a)
                            .clamp(0.0, 255.0) as u8;
                        out[didx + 2] = ((sb * sa + out[didx + 2] as f32 * da * (1.0 - sa)) / out_a)
                            .clamp(0.0, 255.0) as u8;
                        out[didx + 3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        if !drew_any {
            return Err(format!(
                "no rasterizable block model or item tile found for `{}`",
                appearance.primary_model
            ));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluate_item_appearance_syncs_condition_select_and_gui_uv() {
        let mut atlas = VanillaAtlas::empty_for_tests();
        atlas.tile_index.insert("item/shield".to_string(), 11);
        atlas
            .tile_index
            .insert("item/shield_blocking".to_string(), 12);
        atlas
            .tile_index
            .insert("item/shield_gui_badge".to_string(), 13);

        let def = rc_mesh::item_model::parse_item_definition_json(
            r#"{
                "hand_animation_on_swap": false,
                "model": {
                    "type": "minecraft:composite",
                    "models": [
                        {
                            "type": "minecraft:condition",
                            "property": "minecraft:using_item",
                            "on_true": { "type": "minecraft:model", "model": "minecraft:item/shield_blocking" },
                            "on_false": { "type": "minecraft:model", "model": "minecraft:item/shield" }
                        },
                        {
                            "type": "minecraft:select",
                            "property": "minecraft:display_context",
                            "cases": [
                                {
                                    "when": "gui",
                                    "model": {
                                        "type": "minecraft:model",
                                        "model": "minecraft:item/shield_gui_badge",
                                        "tints": [{ "type": "minecraft:dye", "default": 16711680 }]
                                    }
                                }
                            ],
                            "fallback": { "type": "minecraft:empty" }
                        }
                    ]
                }
            }"#,
        )
        .unwrap();

        let mut state = ItemRenderState::for_gui("shield");
        state.using_item = true;
        state.dye_rgb = Some(0x00FF00);

        let app = evaluate_item_appearance(&atlas, Some(&def), &state).unwrap();
        assert!(!app.hand_animation_on_swap);
        assert_eq!(app.layers.len(), 2);
        assert_eq!(app.primary_tile, Some(12));
        assert_eq!(app.layers[1].tile_idx, Some(13));
        assert!((app.layers[1].tint_rgb[1] - 1.0).abs() < 1e-4);

        let mut icon_atlas = GuiBlockIconAtlas::empty_for_tests();
        icon_atlas
            .rects
            .insert("shield_blocking".to_string(), [0.0, 0.0, 0.03125, 0.03125]);
        let uv = icon_atlas.get_or_eval_uv(&atlas, Some(&def), &state);
        assert_eq!(uv, Some([0.0, 0.0, 0.03125, 0.03125]));
    }

    #[test]
    fn evaluate_item_icon_appearance_injects_bundle_compass_and_clock() {
        let atlas = VanillaAtlas::placeholder_atlas();
        let bundle_def = rc_mesh::item_model::parse_item_definition_json(
            r#"{
                "model": {
                    "type": "minecraft:composite",
                    "models": [
                        { "type": "minecraft:model", "model": "minecraft:item/bundle" },
                        { "type": "minecraft:bundle/selected_item" }
                    ]
                }
            }"#,
        )
        .expect("bundle def");
        let bundle = crate::BundleContents {
            items: vec![("minecraft:diamond".to_owned(), 16)],
            selected_idx: 0,
        };
        let app = evaluate_item_icon_appearance(
            &atlas,
            Some(&bundle_def),
            "minecraft:bundle",
            Some(&bundle),
            0.25,
            0.75,
        )
        .expect("eval bundle");
        assert_eq!(app.layers.len(), 2);
        assert!(app.layers[1].model_id.contains("diamond"));

        let clock_def = rc_mesh::item_model::parse_item_definition_json(
            r#"{
                "model": {
                    "type": "minecraft:range_dispatch",
                    "property": "minecraft:clock",
                    "entries": [
                        { "threshold": 0.0, "model": { "type": "minecraft:model", "model": "minecraft:item/clock_00" } },
                        { "threshold": 0.5, "model": { "type": "minecraft:model", "model": "minecraft:item/clock_32" } }
                    ]
                }
            }"#,
        )
        .expect("clock def");
        let clock_app = evaluate_item_icon_appearance(
            &atlas,
            Some(&clock_def),
            "minecraft:clock",
            None,
            0.0,
            0.75,
        )
        .expect("eval clock");
        assert_eq!(clock_app.primary_model, "minecraft:item/clock_32");
    }
}
