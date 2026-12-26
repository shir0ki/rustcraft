//! Block selection wireframe outline boxes and connection helpers.

use super::*;

/// Deterministic Mojang XZ jitter (`[-0.25, +0.25]`) matching `rc-mesh` for grass, flowers, bamboo, etc.
fn outline_plant_xz_offset(wx: i32, wz: i32) -> (f32, f32) {
    let mut h = (wx.wrapping_mul(3_129_871) as i64) ^ ((wz as i64).wrapping_mul(116_129_781));
    h = h
        .wrapping_mul(h)
        .wrapping_mul(42_317_861)
        .wrapping_add(h.wrapping_mul(11));
    let seed = (h >> 16) as u64;
    let dx = ((((seed & 0xF) as f32) / 15.0) - 0.5) * 0.5;
    let dz = (((((seed >> 8) & 0xF) as f32) / 15.0) - 0.5) * 0.5;
    (dx.clamp(-0.25, 0.25), dz.clamp(-0.25, 0.25))
}

fn outline_bare_name(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn is_wall_connectable(world: &World, registry: &BlockRegistry, x: i32, y: i32, z: i32) -> bool {
    let bid = world.get_block(x, y, z);
    let props = registry.get(bid);
    if props.opaque && props.solid {
        return true;
    }
    let b = outline_bare_name(&props.name);
    b.ends_with("_wall")
        || b.ends_with("_fence_gate")
        || b.ends_with("_bars")
        || b.contains("glass_pane")
}

fn is_fence_connectable(
    world: &World,
    registry: &BlockRegistry,
    x: i32,
    y: i32,
    z: i32,
    nether: bool,
) -> bool {
    let bid = world.get_block(x, y, z);
    let props = registry.get(bid);
    if props.opaque && props.solid {
        return true;
    }
    let b = outline_bare_name(&props.name);
    if b.ends_with("_fence_gate") {
        return true;
    }
    if b.ends_with("_fence") {
        let nb_nether = b.contains("nether_brick");
        return nb_nether == nether;
    }
    false
}

fn is_pane_connectable(world: &World, registry: &BlockRegistry, x: i32, y: i32, z: i32) -> bool {
    let bid = world.get_block(x, y, z);
    let props = registry.get(bid);
    if props.opaque && props.solid {
        return true;
    }
    let b = outline_bare_name(&props.name);
    b.ends_with("_bars") || b.contains("glass_pane") || b.ends_with("_wall")
}

/// Computes exact 1:1 Vanilla VoxelShape multi-box outline coordinates (local `[x0, y0, z0, x1, y1, z1]`
/// in `0..1` block space) for the block at `pos`, matching all Phase 1 non-cube models.
pub fn block_outline_boxes(
    world: &World,
    registry: &BlockRegistry,
    pos: [i32; 3],
) -> Vec<[f32; 6]> {
    let [bx, by, bz] = pos;
    let bid = world.get_block(bx, by, bz);
    let props = registry.get(bid);
    if props.shape == rc_world::BlockShape::Empty {
        return Vec::new();
    }
    let bare = outline_bare_name(&props.name);
    let prop = |k: &str| props.state_prop(k);

    // Chests
    if bare == "chest"
        || bare == "trapped_chest"
        || bare == "ender_chest"
        || bare.contains("copper_chest")
    {
        return vec![[
            1.0 / 16.0,
            0.0,
            1.0 / 16.0,
            15.0 / 16.0,
            14.0 / 16.0,
            15.0 / 16.0,
        ]];
    }

    // 1. Stairs: 2-box L-shape (straight/outer) or 3-box corner (inner_left/inner_right)
    if props.shape == rc_world::BlockShape::Stair || bare.ends_with("_stairs") {
        let top = prop("half") == Some("top");
        let (base_y0, base_y1, step_y0, step_y1) = if top {
            (0.5, 1.0, 0.0, 0.5)
        } else {
            (0.0, 0.5, 0.5, 1.0)
        };
        let facing = prop("facing").unwrap_or("north");
        let shape = prop("shape").unwrap_or("straight");
        let mut boxes = vec![[0.0, base_y0, 0.0, 1.0, base_y1, 1.0]];
        let (x0, z0, x1, z1) = match facing {
            "south" => (0.0, 0.5, 1.0, 1.0),
            "east" => (0.5, 0.0, 1.0, 1.0),
            "west" => (0.0, 0.0, 0.5, 1.0),
            _ => (0.0, 0.0, 1.0, 0.5), // north
        };
        match shape {
            "outer_left" => {
                let q = match facing {
                    "south" => [0.5, step_y0, 0.5, 1.0, step_y1, 1.0],
                    "east" => [0.5, step_y0, 0.0, 1.0, step_y1, 0.5],
                    "west" => [0.0, step_y0, 0.5, 0.5, step_y1, 1.0],
                    _ => [0.0, step_y0, 0.0, 0.5, step_y1, 0.5],
                };
                boxes.push(q);
            }
            "outer_right" => {
                let q = match facing {
                    "south" => [0.0, step_y0, 0.5, 0.5, step_y1, 1.0],
                    "east" => [0.5, step_y0, 0.5, 1.0, step_y1, 1.0],
                    "west" => [0.0, step_y0, 0.0, 0.5, step_y1, 0.5],
                    _ => [0.5, step_y0, 0.0, 1.0, step_y1, 0.5],
                };
                boxes.push(q);
            }
            "inner_left" => {
                boxes.push([x0, step_y0, z0, x1, step_y1, z1]);
                let q = match facing {
                    "south" => [0.5, step_y0, 0.0, 1.0, step_y1, 0.5],
                    "east" => [0.0, step_y0, 0.0, 0.5, step_y1, 0.5],
                    "west" => [0.5, step_y0, 0.5, 1.0, step_y1, 1.0],
                    _ => [0.0, step_y0, 0.5, 0.5, step_y1, 1.0],
                };
                boxes.push(q);
            }
            "inner_right" => {
                boxes.push([x0, step_y0, z0, x1, step_y1, z1]);
                let q = match facing {
                    "south" => [0.0, step_y0, 0.0, 0.5, step_y1, 0.5],
                    "east" => [0.0, step_y0, 0.5, 0.5, step_y1, 1.0],
                    "west" => [0.5, step_y0, 0.0, 1.0, step_y1, 0.5],
                    _ => [0.5, step_y0, 0.5, 1.0, step_y1, 1.0],
                };
                boxes.push(q);
            }
            _ => {
                boxes.push([x0, step_y0, z0, x1, step_y1, z1]);
            }
        }
        return boxes;
    }

    // 2. Slabs (exclude trapdoors & campfires which have dedicated thin outlines below)
    if !bare.ends_with("_trapdoor") && !bare.ends_with("campfire") {
        if props.shape == rc_world::BlockShape::SlabBottom {
            return vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]];
        }
        if props.shape == rc_world::BlockShape::SlabTop {
            return vec![[0.0, 0.5, 0.0, 1.0, 1.0, 1.0]];
        }
    }

    // 3. Fences, Walls, Fence Gates, Bamboo, Chorus Plant
    if props.shape == rc_world::BlockShape::Fence {
        if bare == "bamboo" {
            let (ox, oz) = outline_plant_xz_offset(bx, bz);
            let half = if prop("leaves").is_some_and(|l| l != "none") {
                3.0 / 16.0
            } else {
                1.5 / 16.0
            };
            return vec![[
                0.5 + ox - half,
                0.0,
                0.5 + oz - half,
                0.5 + ox + half,
                1.0,
                0.5 + oz + half,
            ]];
        }
        if bare == "chorus_plant" {
            let mut boxes = vec![[
                4.0 / 16.0,
                4.0 / 16.0,
                4.0 / 16.0,
                12.0 / 16.0,
                12.0 / 16.0,
                12.0 / 16.0,
            ]];
            let check = |k: &str, dx: i32, dy: i32, dz: i32| {
                prop(k) == Some("true") || {
                    let nb = outline_bare_name(
                        &registry
                            .get(world.get_block(bx + dx, by + dy, bz + dz))
                            .name,
                    );
                    nb == "chorus_plant" || nb == "chorus_flower" || (dy == -1 && nb == "end_stone")
                }
            };
            if check("north", 0, 0, -1) {
                boxes.push([
                    4.0 / 16.0,
                    4.0 / 16.0,
                    0.0,
                    12.0 / 16.0,
                    12.0 / 16.0,
                    4.0 / 16.0,
                ]);
            }
            if check("south", 0, 0, 1) {
                boxes.push([
                    4.0 / 16.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    12.0 / 16.0,
                    12.0 / 16.0,
                    1.0,
                ]);
            }
            if check("west", -1, 0, 0) {
                boxes.push([
                    0.0,
                    4.0 / 16.0,
                    4.0 / 16.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    12.0 / 16.0,
                ]);
            }
            if check("east", 1, 0, 0) {
                boxes.push([
                    12.0 / 16.0,
                    4.0 / 16.0,
                    4.0 / 16.0,
                    1.0,
                    12.0 / 16.0,
                    12.0 / 16.0,
                ]);
            }
            if check("up", 0, 1, 0) {
                boxes.push([
                    4.0 / 16.0,
                    12.0 / 16.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    1.0,
                    12.0 / 16.0,
                ]);
            }
            if check("down", 0, -1, 0) {
                boxes.push([
                    4.0 / 16.0,
                    0.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                ]);
            }
            return boxes;
        }
        if bare.ends_with("_fence_gate") {
            let facing = prop("facing").unwrap_or("north");
            let open = prop("open") == Some("true");
            let y_drop: f32 = if prop("in_wall") == Some("true") {
                3.0 / 16.0
            } else {
                0.0
            };
            let y0 = (5.0 / 16.0 - y_drop).max(0.0);
            let y1 = (1.0 - y_drop).max(y0 + 0.25);
            let ew = matches!(facing, "east" | "west");
            if !open {
                return if ew {
                    vec![[6.0 / 16.0, y0, 0.0, 10.0 / 16.0, y1, 1.0]]
                } else {
                    vec![[0.0, y0, 6.0 / 16.0, 1.0, y1, 10.0 / 16.0]]
                };
            }
            return if ew {
                vec![
                    [6.0 / 16.0, y0, 0.0, 10.0 / 16.0, y1, 2.0 / 16.0],
                    [6.0 / 16.0, y0, 14.0 / 16.0, 10.0 / 16.0, y1, 1.0],
                ]
            } else {
                vec![
                    [0.0, y0, 6.0 / 16.0, 2.0 / 16.0, y1, 10.0 / 16.0],
                    [14.0 / 16.0, y0, 6.0 / 16.0, 1.0, y1, 10.0 / 16.0],
                ]
            };
        }
        if bare.ends_with("_wall") {
            let mut boxes = Vec::new();
            let arm_h = |k: &str, dx: i32, dz: i32| -> Option<f32> {
                match prop(k) {
                    Some("tall") => Some(1.0),
                    Some("low") => Some(14.0 / 16.0),
                    Some("none") => None,
                    _ => is_wall_connectable(world, registry, bx + dx, by, bz + dz)
                        .then_some(14.0 / 16.0),
                }
            };
            let hn = arm_h("north", 0, -1);
            let hs = arm_h("south", 0, 1);
            let hw = arm_h("west", -1, 0);
            let he = arm_h("east", 1, 0);
            let has_post = prop("up").map(|v| v == "true").unwrap_or_else(|| {
                !((hn.is_some() && hs.is_some() && hw.is_none() && he.is_none())
                    || (hw.is_some() && he.is_some() && hn.is_none() && hs.is_none()))
            });
            if has_post {
                boxes.push([4.0 / 16.0, 0.0, 4.0 / 16.0, 12.0 / 16.0, 1.0, 12.0 / 16.0]);
            }
            if let Some(h) = hn {
                boxes.push([5.0 / 16.0, 0.0, 0.0, 11.0 / 16.0, h, 5.0 / 16.0]);
            }
            if let Some(h) = hs {
                boxes.push([5.0 / 16.0, 0.0, 11.0 / 16.0, 11.0 / 16.0, h, 1.0]);
            }
            if let Some(h) = hw {
                boxes.push([0.0, 0.0, 5.0 / 16.0, 5.0 / 16.0, h, 11.0 / 16.0]);
            }
            if let Some(h) = he {
                boxes.push([11.0 / 16.0, 0.0, 5.0 / 16.0, 1.0, h, 11.0 / 16.0]);
            }
            if boxes.is_empty() {
                boxes.push([4.0 / 16.0, 0.0, 4.0 / 16.0, 12.0 / 16.0, 1.0, 12.0 / 16.0]);
            }
            return boxes;
        }
        // Standard fence: center post + connected horizontal rails
        let nether = bare.contains("nether_brick");
        let mut boxes = vec![[6.0 / 16.0, 0.0, 6.0 / 16.0, 10.0 / 16.0, 1.0, 10.0 / 16.0]];
        let conn = |k: &str, dx: i32, dz: i32| {
            prop(k).map(|v| v == "true").unwrap_or_else(|| {
                is_fence_connectable(world, registry, bx + dx, by, bz + dz, nether)
            })
        };
        if conn("north", 0, -1) {
            boxes.push([
                7.0 / 16.0,
                6.0 / 16.0,
                0.0,
                9.0 / 16.0,
                15.0 / 16.0,
                6.0 / 16.0,
            ]);
        }
        if conn("south", 0, 1) {
            boxes.push([
                7.0 / 16.0,
                6.0 / 16.0,
                10.0 / 16.0,
                9.0 / 16.0,
                15.0 / 16.0,
                1.0,
            ]);
        }
        if conn("west", -1, 0) {
            boxes.push([
                0.0,
                6.0 / 16.0,
                7.0 / 16.0,
                6.0 / 16.0,
                15.0 / 16.0,
                9.0 / 16.0,
            ]);
        }
        if conn("east", 1, 0) {
            boxes.push([
                10.0 / 16.0,
                6.0 / 16.0,
                7.0 / 16.0,
                1.0,
                15.0 / 16.0,
                9.0 / 16.0,
            ]);
        }
        return boxes;
    }

    // 4. Doors (3/16 leaf on exact facing/hinge/open edge)
    if props.shape == rc_world::BlockShape::Door {
        let facing = prop("facing").unwrap_or("north");
        let open = prop("open") == Some("true") || (bare == "oak_door_open");
        let hinge_right = prop("hinge") == Some("right");
        let edge = if !open {
            facing
        } else {
            match (facing, hinge_right) {
                ("north", false) | ("south", true) => "west",
                ("north", true) | ("south", false) => "east",
                ("east", false) | ("west", true) => "north",
                _ => "south",
            }
        };
        let t = 3.0 / 16.0;
        return vec![match edge {
            "north" => [0.0, 0.0, 1.0 - t, 1.0, 1.0, 1.0],
            "south" => [0.0, 0.0, 0.0, 1.0, 1.0, t],
            "east" => [0.0, 0.0, 0.0, t, 1.0, 1.0],
            _ => [1.0 - t, 0.0, 0.0, 1.0, 1.0, 1.0],
        }];
    }

    // 5. Panes, Iron Bars, Ladders, Chains
    if props.shape == rc_world::BlockShape::Pane {
        if bare == "ladder" {
            let t = 3.0 / 16.0;
            return vec![match prop("facing").unwrap_or("north") {
                "south" => [0.0, 0.0, 0.0, 1.0, 1.0, t],
                "east" => [0.0, 0.0, 0.0, t, 1.0, 1.0],
                "west" => [1.0 - t, 0.0, 0.0, 1.0, 1.0, 1.0],
                _ => [0.0, 0.0, 1.0 - t, 1.0, 1.0, 1.0],
            }];
        }
        if bare == "chain" || bare.ends_with("_chain") {
            return vec![match prop("axis").unwrap_or("y") {
                "x" => [0.0, 6.5 / 16.0, 6.5 / 16.0, 1.0, 9.5 / 16.0, 9.5 / 16.0],
                "z" => [6.5 / 16.0, 6.5 / 16.0, 0.0, 9.5 / 16.0, 9.5 / 16.0, 1.0],
                _ => [6.5 / 16.0, 0.0, 6.5 / 16.0, 9.5 / 16.0, 1.0, 9.5 / 16.0],
            }];
        }
        let mut boxes = vec![[7.0 / 16.0, 0.0, 7.0 / 16.0, 9.0 / 16.0, 1.0, 9.0 / 16.0]];
        let conn = |k: &str, dx: i32, dz: i32| {
            prop(k)
                .map(|v| v == "true")
                .unwrap_or_else(|| is_pane_connectable(world, registry, bx + dx, by, bz + dz))
        };
        if conn("north", 0, -1) {
            boxes.push([7.0 / 16.0, 0.0, 0.0, 9.0 / 16.0, 1.0, 7.0 / 16.0]);
        }
        if conn("south", 0, 1) {
            boxes.push([7.0 / 16.0, 0.0, 9.0 / 16.0, 9.0 / 16.0, 1.0, 1.0]);
        }
        if conn("west", -1, 0) {
            boxes.push([0.0, 0.0, 7.0 / 16.0, 7.0 / 16.0, 1.0, 9.0 / 16.0]);
        }
        if conn("east", 1, 0) {
            boxes.push([9.0 / 16.0, 0.0, 7.0 / 16.0, 1.0, 1.0, 9.0 / 16.0]);
        }
        return boxes;
    }

    // 6. Torches, Wall Torches, End Rods, Lightning Rods
    // (exclude buttons, levers, and piston_head which have dedicated boxes below)
    if props.shape == rc_world::BlockShape::Torch
        && !bare.ends_with("_button")
        && bare != "lever"
        && bare != "piston_head"
    {
        if bare.contains("wall_torch") {
            return vec![match prop("facing").unwrap_or("north") {
                "east" => [
                    0.0,
                    3.0 / 16.0,
                    5.5 / 16.0,
                    5.0 / 16.0,
                    13.0 / 16.0,
                    10.5 / 16.0,
                ],
                "west" => [
                    11.0 / 16.0,
                    3.0 / 16.0,
                    5.5 / 16.0,
                    1.0,
                    13.0 / 16.0,
                    10.5 / 16.0,
                ],
                "south" => [
                    5.5 / 16.0,
                    3.0 / 16.0,
                    0.0,
                    10.5 / 16.0,
                    13.0 / 16.0,
                    5.0 / 16.0,
                ],
                _ => [
                    5.5 / 16.0,
                    3.0 / 16.0,
                    11.0 / 16.0,
                    10.5 / 16.0,
                    13.0 / 16.0,
                    1.0,
                ],
            }];
        }
        if bare == "end_rod" || bare.ends_with("lightning_rod") {
            return vec![match prop("facing").unwrap_or("up") {
                "east" | "west" => [0.0, 6.0 / 16.0, 6.0 / 16.0, 1.0, 10.0 / 16.0, 10.0 / 16.0],
                "north" | "south" => [6.0 / 16.0, 6.0 / 16.0, 0.0, 10.0 / 16.0, 10.0 / 16.0, 1.0],
                _ => [6.0 / 16.0, 0.0, 6.0 / 16.0, 10.0 / 16.0, 1.0, 10.0 / 16.0],
            }];
        }
        return vec![[
            6.0 / 16.0,
            0.0,
            6.0 / 16.0,
            10.0 / 16.0,
            10.0 / 16.0,
            10.0 / 16.0,
        ]];
    }

    // 7. Lanterns, Candles, Sea Pickles, Empty Flower Pot
    if bare == "flower_pot" {
        return vec![[
            5.0 / 16.0,
            0.0,
            5.0 / 16.0,
            11.0 / 16.0,
            6.0 / 16.0,
            11.0 / 16.0,
        ]];
    }
    if props.shape == rc_world::BlockShape::Lantern
        && (bare.contains("lantern") || bare.ends_with("candle") || bare == "sea_pickle")
    {
        if bare == "sea_pickle" {
            let n = prop("pickles")
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(1);
            return vec![match n {
                1 => [
                    6.0 / 16.0,
                    0.0,
                    6.0 / 16.0,
                    10.0 / 16.0,
                    6.0 / 16.0,
                    10.0 / 16.0,
                ],
                2 => [
                    3.0 / 16.0,
                    0.0,
                    3.0 / 16.0,
                    13.0 / 16.0,
                    6.0 / 16.0,
                    13.0 / 16.0,
                ],
                _ => [
                    2.0 / 16.0,
                    0.0,
                    2.0 / 16.0,
                    14.0 / 16.0,
                    7.0 / 16.0,
                    14.0 / 16.0,
                ],
            }];
        }
        if bare.ends_with("candle") {
            let n = prop("candles")
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(1);
            return vec![match n {
                1 => [
                    7.0 / 16.0,
                    0.0,
                    7.0 / 16.0,
                    9.0 / 16.0,
                    6.0 / 16.0,
                    9.0 / 16.0,
                ],
                2 => [
                    5.0 / 16.0,
                    0.0,
                    6.0 / 16.0,
                    11.0 / 16.0,
                    6.0 / 16.0,
                    9.0 / 16.0,
                ],
                _ => [
                    5.0 / 16.0,
                    0.0,
                    5.0 / 16.0,
                    11.0 / 16.0,
                    6.0 / 16.0,
                    10.0 / 16.0,
                ],
            }];
        }
        let hanging = prop("hanging") == Some("true");
        return if hanging {
            vec![
                [
                    5.0 / 16.0,
                    1.0 / 16.0,
                    5.0 / 16.0,
                    11.0 / 16.0,
                    8.0 / 16.0,
                    11.0 / 16.0,
                ],
                [
                    6.0 / 16.0,
                    8.0 / 16.0,
                    6.0 / 16.0,
                    10.0 / 16.0,
                    10.0 / 16.0,
                    10.0 / 16.0,
                ],
            ]
        } else {
            vec![
                [
                    5.0 / 16.0,
                    0.0,
                    5.0 / 16.0,
                    11.0 / 16.0,
                    7.0 / 16.0,
                    11.0 / 16.0,
                ],
                [
                    6.0 / 16.0,
                    7.0 / 16.0,
                    6.0 / 16.0,
                    10.0 / 16.0,
                    9.0 / 16.0,
                    10.0 / 16.0,
                ],
            ]
        };
    }

    // 8. Flat Layers, Snow Layers, Carpets, Rails, Redstone Diodes/Buttons/Plates, Vines, Lily Pad
    if props.shape == rc_world::BlockShape::RedstoneWire {
        if bare == "snow" {
            let layers = prop("layers")
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(1)
                .clamp(1, 8);
            return vec![[0.0, 0.0, 0.0, 1.0, (layers as f32 * 2.0) / 16.0, 1.0]];
        }
        if bare.ends_with("_carpet") || bare == "moss_carpet" || bare == "pale_moss_carpet" {
            return vec![[0.0, 0.0, 0.0, 1.0, 1.0 / 16.0, 1.0]];
        }
        if bare == "lily_pad" {
            return vec![[
                1.0 / 16.0,
                0.0,
                1.0 / 16.0,
                15.0 / 16.0,
                1.5 / 16.0,
                15.0 / 16.0,
            ]];
        }
        if bare.ends_with("rail") {
            let asc = prop("shape").is_some_and(|s| s.starts_with("ascending_"));
            return vec![[
                0.0,
                0.0,
                0.0,
                1.0,
                if asc { 8.0 / 16.0 } else { 2.0 / 16.0 },
                1.0,
            ]];
        }
        if bare == "repeater" || bare == "comparator" {
            return vec![[0.0, 0.0, 0.0, 1.0, 2.0 / 16.0, 1.0]];
        }
        if bare.ends_with("_pressure_plate") {
            let pressed =
                prop("powered") == Some("true") || prop("power").is_some_and(|p| p != "0");
            return vec![[
                1.0 / 16.0,
                0.0,
                1.0 / 16.0,
                15.0 / 16.0,
                if pressed { 0.5 / 16.0 } else { 1.0 / 16.0 },
                15.0 / 16.0,
            ]];
        }
        if bare.ends_with("_button") {
            let powered = prop("powered") == Some("true");
            let d = if powered { 1.0 / 16.0 } else { 2.0 / 16.0 };
            let face = prop("face").unwrap_or("wall");
            let facing = prop("facing").unwrap_or("north");
            return vec![match face {
                "floor" => match facing {
                    "east" | "west" => [6.0 / 16.0, 0.0, 5.0 / 16.0, 10.0 / 16.0, d, 11.0 / 16.0],
                    _ => [5.0 / 16.0, 0.0, 6.0 / 16.0, 11.0 / 16.0, d, 10.0 / 16.0],
                },
                "ceiling" => match facing {
                    "east" | "west" => [
                        6.0 / 16.0,
                        1.0 - d,
                        5.0 / 16.0,
                        10.0 / 16.0,
                        1.0,
                        11.0 / 16.0,
                    ],
                    _ => [
                        5.0 / 16.0,
                        1.0 - d,
                        6.0 / 16.0,
                        11.0 / 16.0,
                        1.0,
                        10.0 / 16.0,
                    ],
                },
                _ => match facing {
                    "south" => [5.0 / 16.0, 6.0 / 16.0, 0.0, 11.0 / 16.0, 10.0 / 16.0, d],
                    "east" => [0.0, 6.0 / 16.0, 5.0 / 16.0, d, 10.0 / 16.0, 11.0 / 16.0],
                    "west" => [
                        1.0 - d,
                        6.0 / 16.0,
                        5.0 / 16.0,
                        1.0,
                        10.0 / 16.0,
                        11.0 / 16.0,
                    ],
                    _ => [
                        5.0 / 16.0,
                        6.0 / 16.0,
                        1.0 - d,
                        11.0 / 16.0,
                        10.0 / 16.0,
                        1.0,
                    ],
                },
            }];
        }
        if bare == "vine" || bare == "glow_lichen" || bare == "sculk_vein" || bare == "resin_clump"
        {
            let mut boxes = Vec::new();
            let t = 1.0 / 16.0;
            if prop("north") == Some("true") {
                boxes.push([0.0, 0.0, 0.0, 1.0, 1.0, t]);
            }
            if prop("south") == Some("true") {
                boxes.push([0.0, 0.0, 1.0 - t, 1.0, 1.0, 1.0]);
            }
            if prop("west") == Some("true") {
                boxes.push([0.0, 0.0, 0.0, t, 1.0, 1.0]);
            }
            if prop("east") == Some("true") {
                boxes.push([1.0 - t, 0.0, 0.0, 1.0, 1.0, 1.0]);
            }
            if prop("up") == Some("true") {
                boxes.push([0.0, 1.0 - t, 0.0, 1.0, 1.0, 1.0]);
            }
            if prop("down") == Some("true") {
                boxes.push([0.0, 0.0, 0.0, 1.0, t, 1.0]);
            }
            if boxes.is_empty() {
                boxes.push([0.0, 0.0, 0.0, 1.0, t, 1.0]);
            }
            return boxes;
        }
        return vec![[0.0, 0.0, 0.0, 1.0, 1.0 / 16.0, 1.0]];
    }

    // 9. Workstations, Farmland/Dirt Path, Trapdoors, Levers, Pistons, Cocoa, Utility Blocks
    let is_named_utility = bare == "farmland"
        || bare == "dirt_path"
        || bare.ends_with("_trapdoor")
        || bare.ends_with("anvil")
        || bare == "hopper"
        || bare == "lectern"
        || bare.ends_with("cauldron")
        || bare == "brewing_stand"
        || bare == "stonecutter"
        || bare == "grindstone"
        || bare == "campfire"
        || bare == "soul_campfire"
        || bare == "enchanting_table"
        || bare == "lever"
        || bare == "lever_off"
        || bare == "lever_on"
        || bare == "cocoa"
        || bare == "piston_head"
        || bare == "piston"
        || bare == "sticky_piston"
        || bare == "scaffolding";
    if props.shape == rc_world::BlockShape::WallShelf || is_named_utility {
        if bare == "farmland" || bare == "dirt_path" {
            return vec![[0.0, 0.0, 0.0, 1.0, 15.0 / 16.0, 1.0]];
        }
        if bare.ends_with("_trapdoor") {
            let open = prop("open") == Some("true");
            let t = 3.0 / 16.0;
            if !open {
                return if prop("half") == Some("top") {
                    vec![[0.0, 1.0 - t, 0.0, 1.0, 1.0, 1.0]]
                } else {
                    vec![[0.0, 0.0, 0.0, 1.0, t, 1.0]]
                };
            }
            return vec![match prop("facing").unwrap_or("north") {
                "south" => [0.0, 0.0, 0.0, 1.0, 1.0, t],
                "east" => [0.0, 0.0, 0.0, t, 1.0, 1.0],
                "west" => [1.0 - t, 0.0, 0.0, 1.0, 1.0, 1.0],
                _ => [0.0, 0.0, 1.0 - t, 1.0, 1.0, 1.0],
            }];
        }
        if bare.ends_with("anvil") {
            let ew = matches!(prop("facing").unwrap_or("north"), "east" | "west");
            return if ew {
                vec![
                    [
                        2.0 / 16.0,
                        0.0,
                        2.0 / 16.0,
                        14.0 / 16.0,
                        4.0 / 16.0,
                        14.0 / 16.0,
                    ],
                    [
                        4.0 / 16.0,
                        4.0 / 16.0,
                        6.0 / 16.0,
                        12.0 / 16.0,
                        10.0 / 16.0,
                        10.0 / 16.0,
                    ],
                    [0.0, 10.0 / 16.0, 3.0 / 16.0, 1.0, 1.0, 13.0 / 16.0],
                ]
            } else {
                vec![
                    [
                        2.0 / 16.0,
                        0.0,
                        2.0 / 16.0,
                        14.0 / 16.0,
                        4.0 / 16.0,
                        14.0 / 16.0,
                    ],
                    [
                        6.0 / 16.0,
                        4.0 / 16.0,
                        4.0 / 16.0,
                        10.0 / 16.0,
                        10.0 / 16.0,
                        12.0 / 16.0,
                    ],
                    [3.0 / 16.0, 10.0 / 16.0, 0.0, 13.0 / 16.0, 1.0, 1.0],
                ]
            };
        }
        if bare == "hopper" {
            let spout = match prop("facing").unwrap_or("down") {
                "north" => [
                    6.0 / 16.0,
                    4.0 / 16.0,
                    0.0,
                    10.0 / 16.0,
                    8.0 / 16.0,
                    4.0 / 16.0,
                ],
                "south" => [
                    6.0 / 16.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    10.0 / 16.0,
                    8.0 / 16.0,
                    1.0,
                ],
                "west" => [
                    0.0,
                    4.0 / 16.0,
                    6.0 / 16.0,
                    4.0 / 16.0,
                    8.0 / 16.0,
                    10.0 / 16.0,
                ],
                "east" => [
                    12.0 / 16.0,
                    4.0 / 16.0,
                    6.0 / 16.0,
                    1.0,
                    8.0 / 16.0,
                    10.0 / 16.0,
                ],
                _ => [
                    6.0 / 16.0,
                    0.0,
                    6.0 / 16.0,
                    10.0 / 16.0,
                    4.0 / 16.0,
                    10.0 / 16.0,
                ],
            };
            return vec![
                [0.0, 10.0 / 16.0, 0.0, 1.0, 1.0, 1.0],
                [
                    4.0 / 16.0,
                    4.0 / 16.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    10.0 / 16.0,
                    12.0 / 16.0,
                ],
                spout,
            ];
        }
        if bare == "lectern" {
            return vec![
                [0.0, 0.0, 0.0, 1.0, 2.0 / 16.0, 1.0],
                [
                    4.0 / 16.0,
                    2.0 / 16.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    14.0 / 16.0,
                    12.0 / 16.0,
                ],
                [
                    1.0 / 16.0,
                    10.0 / 16.0,
                    1.0 / 16.0,
                    15.0 / 16.0,
                    1.0,
                    15.0 / 16.0,
                ],
            ];
        }
        if bare.ends_with("cauldron") {
            return vec![
                [0.0, 3.0 / 16.0, 0.0, 1.0, 1.0, 2.0 / 16.0],
                [0.0, 3.0 / 16.0, 14.0 / 16.0, 1.0, 1.0, 1.0],
                [0.0, 3.0 / 16.0, 2.0 / 16.0, 2.0 / 16.0, 1.0, 14.0 / 16.0],
                [14.0 / 16.0, 3.0 / 16.0, 2.0 / 16.0, 1.0, 1.0, 14.0 / 16.0],
                [0.0, 0.0, 0.0, 1.0, 4.0 / 16.0, 1.0],
            ];
        }
        if bare == "brewing_stand" {
            return vec![
                [
                    1.0 / 16.0,
                    0.0,
                    1.0 / 16.0,
                    15.0 / 16.0,
                    2.0 / 16.0,
                    15.0 / 16.0,
                ],
                [
                    7.0 / 16.0,
                    0.0,
                    7.0 / 16.0,
                    9.0 / 16.0,
                    14.0 / 16.0,
                    9.0 / 16.0,
                ],
            ];
        }
        if bare == "stonecutter" {
            return vec![[0.0, 0.0, 0.0, 1.0, 9.0 / 16.0, 1.0]];
        }
        if bare == "grindstone" {
            return vec![[
                2.0 / 16.0,
                0.0,
                2.0 / 16.0,
                14.0 / 16.0,
                14.0 / 16.0,
                14.0 / 16.0,
            ]];
        }
        if bare == "campfire" || bare == "soul_campfire" {
            return vec![[0.0, 0.0, 0.0, 1.0, 7.0 / 16.0, 1.0]];
        }
        if bare == "enchanting_table" {
            return vec![[0.0, 0.0, 0.0, 1.0, 12.0 / 16.0, 1.0]];
        }
        if bare == "lever" || bare == "lever_off" || bare == "lever_on" {
            let face = prop("face").unwrap_or("floor");
            let facing = prop("facing").unwrap_or("north");
            return vec![match face {
                "ceiling" => [
                    4.0 / 16.0,
                    10.0 / 16.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    1.0,
                    12.0 / 16.0,
                ],
                "wall" => match facing {
                    "south" => [
                        5.0 / 16.0,
                        4.0 / 16.0,
                        0.0,
                        11.0 / 16.0,
                        12.0 / 16.0,
                        6.0 / 16.0,
                    ],
                    "east" => [
                        0.0,
                        4.0 / 16.0,
                        5.0 / 16.0,
                        6.0 / 16.0,
                        12.0 / 16.0,
                        11.0 / 16.0,
                    ],
                    "west" => [
                        10.0 / 16.0,
                        4.0 / 16.0,
                        5.0 / 16.0,
                        1.0,
                        12.0 / 16.0,
                        11.0 / 16.0,
                    ],
                    _ => [
                        5.0 / 16.0,
                        4.0 / 16.0,
                        10.0 / 16.0,
                        11.0 / 16.0,
                        12.0 / 16.0,
                        1.0,
                    ],
                },
                _ => [
                    4.0 / 16.0,
                    0.0,
                    4.0 / 16.0,
                    12.0 / 16.0,
                    6.0 / 16.0,
                    12.0 / 16.0,
                ],
            }];
        }
        if bare == "cocoa" {
            let age = prop("age")
                .and_then(|v| v.parse::<u8>().ok())
                .unwrap_or(0)
                .min(2);
            let (w, h, y1) = match age {
                0 => (4.0 / 16.0, 5.0 / 16.0, 12.0 / 16.0),
                1 => (6.0 / 16.0, 7.0 / 16.0, 12.0 / 16.0),
                _ => (8.0 / 16.0, 9.0 / 16.0, 12.0 / 16.0),
            };
            let half = w * 0.5;
            let y0 = y1 - h;
            let gap = 1.0 / 16.0;
            return vec![match prop("facing").unwrap_or("north") {
                "south" => [0.5 - half, y0, 1.0 - gap - w, 0.5 + half, y1, 1.0 - gap],
                "west" => [gap, y0, 0.5 - half, gap + w, y1, 0.5 + half],
                "east" => [1.0 - gap - w, y0, 0.5 - half, 1.0 - gap, y1, 0.5 + half],
                _ => [0.5 - half, y0, gap, 0.5 + half, y1, gap + w],
            }];
        }
        if bare == "piston_head" {
            return match prop("facing").unwrap_or("up") {
                "down" => vec![
                    [0.0, 0.0, 0.0, 1.0, 4.0 / 16.0, 1.0],
                    [
                        6.0 / 16.0,
                        4.0 / 16.0,
                        6.0 / 16.0,
                        10.0 / 16.0,
                        1.0,
                        10.0 / 16.0,
                    ],
                ],
                "north" => vec![
                    [0.0, 0.0, 0.0, 1.0, 1.0, 4.0 / 16.0],
                    [
                        6.0 / 16.0,
                        6.0 / 16.0,
                        4.0 / 16.0,
                        10.0 / 16.0,
                        10.0 / 16.0,
                        1.0,
                    ],
                ],
                "south" => vec![
                    [0.0, 0.0, 12.0 / 16.0, 1.0, 1.0, 1.0],
                    [
                        6.0 / 16.0,
                        6.0 / 16.0,
                        0.0,
                        10.0 / 16.0,
                        10.0 / 16.0,
                        12.0 / 16.0,
                    ],
                ],
                "west" => vec![
                    [0.0, 0.0, 0.0, 4.0 / 16.0, 1.0, 1.0],
                    [
                        4.0 / 16.0,
                        6.0 / 16.0,
                        6.0 / 16.0,
                        1.0,
                        10.0 / 16.0,
                        10.0 / 16.0,
                    ],
                ],
                "east" => vec![
                    [12.0 / 16.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                    [
                        0.0,
                        6.0 / 16.0,
                        6.0 / 16.0,
                        12.0 / 16.0,
                        10.0 / 16.0,
                        10.0 / 16.0,
                    ],
                ],
                _ => vec![
                    [0.0, 12.0 / 16.0, 0.0, 1.0, 1.0, 1.0],
                    [
                        6.0 / 16.0,
                        0.0,
                        6.0 / 16.0,
                        10.0 / 16.0,
                        12.0 / 16.0,
                        10.0 / 16.0,
                    ],
                ],
            };
        }
        if (bare == "piston" || bare == "sticky_piston") && prop("extended") == Some("true") {
            return vec![match prop("facing").unwrap_or("up") {
                "down" => [0.0, 4.0 / 16.0, 0.0, 1.0, 1.0, 1.0],
                "north" => [0.0, 0.0, 4.0 / 16.0, 1.0, 1.0, 1.0],
                "south" => [0.0, 0.0, 0.0, 1.0, 1.0, 12.0 / 16.0],
                "west" => [4.0 / 16.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                "east" => [0.0, 0.0, 0.0, 12.0 / 16.0, 1.0, 1.0],
                _ => [0.0, 0.0, 0.0, 1.0, 12.0 / 16.0, 1.0],
            }];
        }
        if bare == "scaffolding" {
            return vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
        }
        return vec![[0.0, 0.5, 0.0, 1.0, 11.0 / 16.0, 1.0]];
    }

    // 10. Cross Plants, Crops, Potted Plants, Amethyst, Dripstone, Coral Fans
    if props.shape == rc_world::BlockShape::CrossPlant {
        if bare.starts_with("potted_") || bare == "flower_pot" {
            return vec![[
                5.0 / 16.0,
                0.0,
                5.0 / 16.0,
                11.0 / 16.0,
                6.0 / 16.0,
                11.0 / 16.0,
            ]];
        }
        if matches!(
            bare,
            "wheat" | "carrots" | "potatoes" | "beetroots" | "nether_wart" | "torchflower_crop"
        ) {
            let age = prop("age").and_then(|v| v.parse::<u8>().ok()).unwrap_or(7);
            let max_age = match bare {
                "beetroots" | "nether_wart" => 3.0,
                "torchflower_crop" => 1.0,
                _ => 7.0,
            };
            let h = (2.0 / 16.0 + (age as f32 / max_age).clamp(0.0, 1.0) * (14.0 / 16.0)).min(1.0);
            return vec![[0.0, 0.0, 0.0, 1.0, h, 1.0]];
        }
        if bare == "amethyst_cluster" || bare.ends_with("_amethyst_bud") {
            let (pad, h) = match bare {
                "small_amethyst_bud" => (4.0 / 16.0, 3.0 / 16.0),
                "medium_amethyst_bud" => (3.0 / 16.0, 4.0 / 16.0),
                "large_amethyst_bud" => (3.0 / 16.0, 5.0 / 16.0),
                _ => (3.0 / 16.0, 7.0 / 16.0),
            };
            return vec![match prop("facing").unwrap_or("up") {
                "down" => [pad, 1.0 - h, pad, 1.0 - pad, 1.0, 1.0 - pad],
                "north" => [pad, pad, 1.0 - h, 1.0 - pad, 1.0 - pad, 1.0],
                "south" => [pad, pad, 0.0, 1.0 - pad, 1.0 - pad, h],
                "west" => [1.0 - h, pad, pad, 1.0, 1.0 - pad, 1.0 - pad],
                "east" => [0.0, pad, pad, h, 1.0 - pad, 1.0 - pad],
                _ => [pad, 0.0, pad, 1.0 - pad, h, 1.0 - pad],
            }];
        }
        if bare == "pointed_dripstone" {
            return vec![[4.0 / 16.0, 0.0, 4.0 / 16.0, 12.0 / 16.0, 1.0, 12.0 / 16.0]];
        }
        if bare.ends_with("_coral_fan") || bare.ends_with("_coral_wall_fan") {
            return vec![[
                2.0 / 16.0,
                0.0,
                2.0 / 16.0,
                14.0 / 16.0,
                4.0 / 16.0,
                14.0 / 16.0,
            ]];
        }
        // Flowers, grass, ferns, saplings, pale hanging moss with Vanilla shrunk box + XZ jitter
        let (ox, oz) = outline_plant_xz_offset(bx, bz);
        let is_small_flower = matches!(
            bare,
            "poppy"
                | "dandelion"
                | "blue_orchid"
                | "allium"
                | "azure_bluet"
                | "oxeye_daisy"
                | "cornflower"
                | "lily_of_the_valley"
                | "wither_rose"
                | "torchflower"
                | "open_eyeblossom"
                | "closed_eyeblossom"
        ) || bare.ends_with("_tulip");
        let (half, h) = if is_small_flower {
            (3.0 / 16.0, 10.0 / 16.0)
        } else {
            (6.0 / 16.0, 13.0 / 16.0)
        };
        return vec![[
            0.5 + ox - half,
            0.0,
            0.5 + oz - half,
            0.5 + ox + half,
            h,
            0.5 + oz + half,
        ]];
    }

    // 11. Beds, Portals, Full Cubes
    match props.shape {
        rc_world::BlockShape::Bed => vec![[0.0, 0.0, 0.0, 1.0, 9.0 / 16.0, 1.0]],
        rc_world::BlockShape::Portal => vec![[0.0, 0.0, 0.375, 1.0, 1.0, 0.625]],
        _ => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
    }
}
