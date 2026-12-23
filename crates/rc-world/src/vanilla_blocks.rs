//! Vanilla `26.4.1` `blocks.json` parser, block-shape/tint/physics/translucency/light inference,
//! and multi-face texture resolution (single source of truth for `BlockRegistry`).

use std::borrow::Cow;

use crate::{blocks, BlockProps, BlockRegistry, BlockShape, BlockStateId, BlockTint};

impl BlockRegistry {
    pub fn from_vanilla_blocks_json<F>(json: &str, lookup_tile: F) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<u32>,
    {
        Self::from_vanilla_blocks_json_with_models(json, lookup_tile, |_, _, _| None)
    }

    pub fn from_vanilla_blocks_json_with_models<F, M>(
        json: &str,
        mut lookup_tile: F,
        mut lookup_model_tiles: M,
    ) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<u32>,
        M: FnMut(&str, Option<&str>, Option<&str>) -> Option<[u16; 6]>,
    {
        type RawBlockEntry = (u32, String, Option<String>, Option<String>, Option<String>, Option<String>);
        let mut entries: Vec<RawBlockEntry> =
            Vec::with_capacity(28_000);
        let bytes = json.as_bytes();
        let len = bytes.len();
        let mut i = 0usize;
        let mut depth = 0i32;
        let mut current_block = String::new();
        let mut pending_state_id: Option<u32> = None;
        let mut current_slab_type: Option<String> = None;
        let mut current_axis: Option<String> = None;
        let mut current_facing: Option<String> = None;
        let mut current_half: Option<String> = None;

        while i < len {
            let b = bytes[i];
            match b {
                b'{' => {
                    depth += 1;
                    if depth == 3 {
                        pending_state_id = None;
                        current_slab_type = None;
                        current_axis = None;
                        current_facing = None;
                        current_half = None;
                    }
                    i += 1;
                }
                b'}' => {
                    if depth == 3 {
                        if let Some(num) = pending_state_id.take() {
                            entries.push((
                                num,
                                current_block.clone(),
                                current_slab_type.take(),
                                current_axis.take(),
                                current_facing.take(),
                                current_half.take(),
                            ));
                        }
                    }
                    depth -= 1;
                    i += 1;
                }
                b'"' => {
                    let Some((s, next_i)) = parse_json_string(json, i) else {
                        return Err("malformed JSON string in blocks.json".to_owned());
                    };
                    i = next_i;
                    let after_ws = skip_ws(bytes, i);
                    if after_ws < len && bytes[after_ws] == b':' {
                        i = skip_ws(bytes, after_ws + 1);
                        if depth == 1 {
                            current_block = s;
                        } else if depth == 3 && s == "id" {
                            if let Some((num, num_end)) = parse_json_u32(bytes, i) {
                                pending_state_id = Some(num);
                                i = num_end;
                            }
                        } else if depth >= 4 && i < len && bytes[i] == b'"' {
                            match s.as_str() {
                                "type" => {
                                    if let Some((val, val_end)) = parse_json_string(json, i) {
                                        current_slab_type = Some(val);
                                        i = val_end;
                                    }
                                }
                                "axis" => {
                                    if let Some((val, val_end)) = parse_json_string(json, i) {
                                        current_axis = Some(val);
                                        i = val_end;
                                    }
                                }
                                "facing" => {
                                    if let Some((val, val_end)) = parse_json_string(json, i) {
                                        current_facing = Some(val);
                                        i = val_end;
                                    }
                                }
                                "half" => {
                                    if let Some((val, val_end)) = parse_json_string(json, i) {
                                        current_half = Some(val);
                                        i = val_end;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                _ => i += 1,
            }
        }

        if entries.is_empty() {
            return Err("no block states found in blocks.json".to_owned());
        }

        let max_id = entries.iter().map(|(id, ..)| *id).max().unwrap_or(0) as usize;
        if max_id > (1 << 20) {
            return Err(format!("blocks.json max_id {max_id} exceeds safe cap"));
        }
        let air = BlockProps::bootstrap(blocks::AIR, "minecraft:air", false, false);
        let mut props = vec![air; max_id + 1];

        for (id, name, slab_type, axis, facing_str, half_str) in entries {
            let short = name.strip_prefix("minecraft:").unwrap_or(&name);
            let is_invisible = matches!(short, "air" | "cave_air" | "void_air" | "barrier" | "light" | "structure_void");
            if is_invisible {
                let is_barrier = short == "barrier";
                props[id as usize] = BlockProps {
                    name: Cow::Owned(name),
                    opaque: false,
                    solid: is_barrier,
                    is_water: false,
                    is_translucent: false,
                    is_portal: false,
                    shape: BlockShape::Empty,
                    tint: BlockTint::None,
                    facing: 0,
                    canonical_state: BlockStateId(id),
                    texture_id: 0,
                    face_texture_keys: None,
                    face_tiles: None,
                    light_emission: 0,
                };
                continue;
            }

            let is_water = short == "water" || short == "bubble_column";
            let is_portal = short == "nether_portal";
            let is_translucent = infer_is_translucent(short, is_water, is_portal);
            let shape = infer_block_shape(short, slab_type.as_deref(), half_str.as_deref());
            let tint = infer_block_tint(short);
            let (opaque, solid) = infer_block_physics(short, shape, is_water);
            let face_tiles = resolve_face_tiles(short, axis.as_deref(), facing_str.as_deref(), &mut lookup_tile)
                .or_else(|| lookup_model_tiles(short, axis.as_deref(), facing_str.as_deref()));
            let facing_bits: u8 = match facing_str.as_deref() {
                Some("south") => 1,
                Some("east") => 2,
                Some("west") => 3,
                _ => 0,
            } | if matches!(half_str.as_deref(), Some("top") | Some("upper")) {
                0x04
            } else {
                0
            };
            let light_emission = infer_light_emission(short);
            props[id as usize] = BlockProps {
                name: Cow::Owned(name),
                opaque,
                solid,
                is_water,
                is_translucent,
                is_portal,
                shape,
                tint,
                facing: facing_bits,
                canonical_state: BlockStateId(id),
                texture_id: 1, // fallback stone if tile missing
                face_texture_keys: None,
                face_tiles,
                light_emission,
            };
        }

        Ok(Self {
            props,
            protocol_indexed: true,
        })
    }
}

fn infer_block_shape(short: &str, slab_type: Option<&str>, half: Option<&str>) -> BlockShape {
    if short == "shelf_mushroom" {
        return BlockShape::WallShelf;
    }
    if short.ends_with("_trapdoor") {
        return match half {
            Some("top") => BlockShape::SlabTop,
            _ => BlockShape::SlabBottom,
        };
    }
    if short.ends_with("_slab") {
        return match slab_type {
            Some("top") => BlockShape::SlabTop,
            Some("double") => BlockShape::FullCube,
            _ => BlockShape::SlabBottom,
        };
    }
    if short.ends_with("_lantern")
        || short.ends_with("_candle")
        || short.ends_with("_head")
        || short.ends_with("_skull")
        || matches!(
            short,
            "lantern"
                | "soul_lantern"
                | "candle"
                | "flower_pot"
                | "heavy_core"
                | "conduit"
                | "dragon_egg"
                | "bell"
                | "brewing_stand"
        )
    {
        return BlockShape::Lantern;
    }
    if short.ends_with("torch")
        || short.ends_with("_button")
        || matches!(short, "end_rod" | "lightning_rod")
    {
        return BlockShape::Torch;
    }
    if short.ends_with("_stairs") {
        return BlockShape::Stair;
    }
    if short.ends_with("_door") {
        return BlockShape::Door;
    }
    if short.ends_with("_bed") {
        return BlockShape::Bed;
    }
    if matches!(short, "campfire" | "soul_campfire") {
        return BlockShape::SlabBottom;
    }
    if matches!(
        short,
        "redstone_wire"
            | "leaf_litter"
            | "pink_petals"
            | "wildflowers"
            | "snow"
            | "vine"
            | "glow_lichen"
            | "sculk_vein"
            | "resin_clump"
            | "lily_pad"
            | "end_portal"
    ) || short.ends_with("_carpet")
        || short.ends_with("_pressure_plate")
        || short.ends_with("rail")
    {
        return BlockShape::RedstoneWire;
    }
    if short.ends_with("_bars")
        || short.ends_with("_glass_pane")
        || short.ends_with("_chain")
        || matches!(short, "iron_bars" | "glass_pane" | "chain" | "iron_chain" | "ladder")
    {
        return BlockShape::Pane;
    }
    if short.ends_with("_fence")
        || short.ends_with("_fence_gate")
        || short.ends_with("_wall")
        || short.ends_with("_sign")
        || short.ends_with("_banner")
        || matches!(short, "bamboo")
    {
        return BlockShape::Fence;
    }
    if matches!(
        short,
        "short_grass"
            | "tall_grass"
            | "short_dry_grass"
            | "tall_dry_grass"
            | "bush"
            | "firefly_bush"
            | "sweet_berry_bush"
            | "rose_bush"
            | "closed_eyeblossom"
            | "open_eyeblossom"
            | "cactus_flower"
            | "pale_hanging_moss"
            | "hanging_roots"
            | "fern"
            | "large_fern"
            | "dead_bush"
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
            | "pitcher_plant"
            | "sunflower"
            | "lilac"
            | "peony"
            | "sugar_cane"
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
            | "nether_wart"
            | "seagrass"
            | "tall_seagrass"
            | "kelp"
            | "kelp_plant"
            | "cobweb"
            | "fire"
            | "soul_fire"
            | "pointed_dripstone"
            | "icicle"
            | "cave_vines"
            | "cave_vines_plant"
            | "sulfur_spike"
            | "amethyst_cluster"
            | "spore_blossom"
            | "big_dripleaf"
            | "big_dripleaf_stem"
            | "small_dripleaf"
            | "red_shrub"
            | "azalea"
            | "flowering_azalea"
    ) || short.ends_with("_sapling")
        || short.starts_with("potted_")
        || short.ends_with("_coral")
        || short.ends_with("_coral_fan")
        || short.ends_with("_coral_wall_fan")
        || short.ends_with("_amethyst_bud")
    {
        return BlockShape::CrossPlant;
    }
    BlockShape::FullCube
}

fn infer_block_tint(short: &str) -> BlockTint {
    if short == "water" || short == "bubble_column" {
        BlockTint::Water
    } else if matches!(
        short,
        "grass_block"
            | "short_grass"
            | "tall_grass"
            | "bush"
            | "fern"
            | "large_fern"
            | "sugar_cane"
    ) {
        BlockTint::Grass
    } else if (short.ends_with("_leaves")
        && !matches!(
            short,
            "cherry_leaves"
                | "azalea_leaves"
                | "flowering_azalea_leaves"
                | "pale_oak_leaves"
                | "orange_poplar_leaves"
                | "red_poplar_leaves"
                | "yellow_poplar_leaves"
        ))
        || short == "vine"
        || short == "leaf_litter"
    {
        BlockTint::Foliage
    } else {
        BlockTint::None
    }
}

fn infer_block_physics(short: &str, shape: BlockShape, is_water: bool) -> (bool, bool) {
    if is_water || short == "lava" || short == "fire" || short == "soul_fire" {
        return (false, false);
    }
    match shape {
        BlockShape::Empty | BlockShape::CrossPlant | BlockShape::Torch | BlockShape::RedstoneWire | BlockShape::WallShelf | BlockShape::Portal => (false, false),
        BlockShape::SlabBottom | BlockShape::SlabTop | BlockShape::Stair | BlockShape::Door | BlockShape::Bed | BlockShape::Fence | BlockShape::Lantern | BlockShape::Pane => (false, true),
        BlockShape::FullCube => {
            let transparent = short.contains("glass")
                || short.ends_with("_leaves")
                || short == "ice"
                || short == "brittle_ice"
                || short == "slime_block"
                || short == "honey_block"
                || short == "spawner"
                || short == "barrier"
                || matches!(
                    short,
                    "enchanting_table"
                        | "anvil"
                        | "chipped_anvil"
                        | "damaged_anvil"
                        | "cauldron"
                        | "water_cauldron"
                        | "lava_cauldron"
                        | "powder_snow_cauldron"
                );
            (!transparent, short != "snow")
        }
    }
}

fn resolve_face_tiles<F>(short: &str, axis: Option<&str>, facing: Option<&str>, lookup: &mut F) -> Option<[u16; 6]>
where
    F: FnMut(&str) -> Option<u32>,
{
    let find = |k: &str, lookup: &mut F| -> Option<u16> {
        lookup(&format!("block/{k}")).and_then(|v| u16::try_from(v).ok())
    };

    // Special multi-face vanilla blocks
    if short == "grass_block" {
        let top = find("grass_block_top", lookup)?;
        let side = find("grass_block_side", lookup).unwrap_or(top);
        let bot = find("dirt", lookup).unwrap_or(side);
        return Some([side, side, top, bot, side, side]);
    }
    if short == "podzol" || short == "mycelium" {
        let top = find(&format!("{short}_top"), lookup);
        let side = find(&format!("{short}_side"), lookup);
        let bot = find("dirt", lookup);
        if let (Some(t), Some(s)) = (top, side) {
            return Some([s, s, t, bot.unwrap_or(s), s, s]);
        }
    }
    if short == "water" || short == "bubble_column" {
        let t = find("water_still", lookup)?;
        return Some([t; 6]);
    }
    if short == "lava" {
        let t = find("lava_still", lookup)?;
        return Some([t; 6]);
    }
    if short == "shelf_mushroom" {
        let t = find("shelf_mushroom_particle", lookup)
            .or_else(|| find("shelf_mushroom_stage1", lookup))
            .or_else(|| find("shelf_mushroom_stage0", lookup))?;
        return Some([t; 6]);
    }
    // Strip common prefixes (`waxed_`, `infested_`, `potted_`) so derived blocks share their base textures.
    for prefix in ["waxed_", "infested_", "potted_"] {
        if let Some(rest) = short.strip_prefix(prefix) {
            if let Some(tiles) = resolve_face_tiles(rest, axis, facing, lookup) {
                return Some(tiles);
            }
        }
    }
    // All-bark wood/hyphae blocks use the corresponding log/stem bark texture on all 6 faces.
    if let Some(stem) = short.strip_suffix("_wood") {
        if let Some(t) = find(&format!("{stem}_log"), lookup) {
            return Some([t; 6]);
        }
    }
    if let Some(stem) = short.strip_suffix("_hyphae") {
        if let Some(t) = find(&format!("{stem}_stem"), lookup) {
            return Some([t; 6]);
        }
    }
    if let Some(stem) = short.strip_suffix("_carpet") {
        for cand in [format!("{stem}_wool"), format!("{stem}_block")] {
            if let Some(t) = find(&cand, lookup) {
                return Some([t; 6]);
            }
        }
    }
    if short.contains("wall_") {
        let non_wall = short.replace("wall_", "");
        if let Some(tiles) = resolve_face_tiles(&non_wall, axis, facing, lookup) {
            return Some(tiles);
        }
    }

    // Generic multi-face conventions: `<name>_top`, `<name>_bottom`, `<name>_side`, `<name>_front`
    let base = find(short, lookup);
    let top = find(&format!("{short}_top"), lookup).or(base);
    let bottom = find(&format!("{short}_bottom"), lookup).or(top).or(base);
    let side = find(&format!("{short}_side"), lookup).or(base).or(top);
    let front = find(&format!("{short}_front"), lookup).or(side);

    if let (Some(t), Some(b), Some(s)) = (top, bottom, side) {
        // Horizontal / fallen logs & pillars (`axis=x` or `axis=z`): orient end-caps onto ±X or ±Z faces!
        if let Some(ax) = axis {
            if ax == "x" {
                return Some([t, b, s, s, s, s]);
            } else if ax == "z" {
                return Some([s, s, s, s, t, b]);
            }
        }
        // Directional front-facing blocks (furnace, carved_pumpkin, dispenser, observer, etc.)
        // Face order: 0=+X (East), 1=-X (West), 2=+Y (Top), 3=-Y (Bottom), 4=+Z (South), 5=-Z (North)
        let f = front.unwrap_or(s);
        let tiles = match facing {
            Some("east") => [f, s, t, b, s, s],
            Some("west") => [s, f, t, b, s, s],
            Some("north") => [s, s, t, b, s, f],
            Some("south") => [s, s, t, b, f, s],
            _ => [s, s, t, b, f, s],
        };
        return Some(tiles);
    }

    // Slabs/stairs/walls often share texture with base material (`oak_slab` -> `oak_planks`, `stone_brick_slab` -> `stone_bricks`)
    for suffix in ["_slab", "_stairs", "_wall", "_fence", "_fence_gate", "_pressure_plate", "_button"] {
        if let Some(stem) = short.strip_suffix(suffix) {
            for candidate in [
                stem.to_owned(),
                format!("{stem}s"),
                format!("{stem}_planks"),
                format!("{stem}_block"),
            ] {
                if let Some(t) = find(&candidate, lookup) {
                    return Some([t; 6]);
                }
            }
        }
    }

    // Stage/growth/plant textures (`sweet_berry_bush_stage2`, `wheat_stage7`, `rose_bush_top`, `bamboo_stalk`)
    for suffix in ["_stage2", "_stage1", "_stage0", "_0", "_plant", "_stalk", "_stem"] {
        if let Some(t) = find(&format!("{short}{suffix}"), lookup) {
            return Some([t; 6]);
        }
    }

    None
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn parse_json_string(s: &str, start: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i += 1;
            if i >= bytes.len() {
                return None;
            }
            out.push(bytes[i] as char);
            i += 1;
        } else if b == b'"' {
            return Some((out, i + 1));
        } else {
            out.push(b as char);
            i += 1;
        }
    }
    None
}

fn parse_json_u32(bytes: &[u8], start: usize) -> Option<(u32, usize)> {
    let mut i = start;
    let mut val = 0u32;
    let mut any = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        any = true;
        val = val.saturating_mul(10).saturating_add((bytes[i] - b'0') as u32);
        i += 1;
    }
    if any { Some((val, i)) } else { None }
}


/// Returns `true` for semi-transparent blocks that must render in the depth-sorted alpha-blended pass
/// (water, ice, brittle ice, stained glass, slime/honey blocks, nether portal).
pub fn infer_is_translucent(short: &str, is_water: bool, is_portal: bool) -> bool {
    is_water
        || is_portal
        || matches!(short, "ice" | "brittle_ice" | "slime_block" | "honey_block")
        || short.ends_with("_stained_glass")
        || short.ends_with("_stained_glass_pane")
}

/// Canonical Mojang 26.4.1 block light emission levels (0..=15).
pub fn infer_light_emission(short: &str) -> u8 {
    if matches!(
        short,
        "glowstone"
            | "sea_lantern"
            | "lava"
            | "jack_o_lantern"
            | "beacon"
            | "shroomlight"
            | "campfire"
            | "end_portal"
            | "ochre_froglight"
            | "verdant_froglight"
            | "pearlescent_froglight"
    ) || short.ends_with("copper_bulb")
    {
        15
    } else if matches!(
        short,
        "torch"
            | "wall_torch"
            | "copper_torch"
            | "copper_wall_torch"
            | "lantern"
            | "soul_lantern"
            | "end_rod"
            | "cave_vines"
            | "cave_vines_plant"
    ) || short.ends_with("_lantern")
    {
        14
    } else if matches!(short, "furnace" | "blast_furnace" | "smoker") {
        13
    } else if matches!(
        short,
        "soul_campfire" | "soul_torch" | "soul_wall_torch" | "crying_obsidian"
    ) {
        10
    } else if matches!(
        short,
        "glow_lichen"
            | "amethyst_cluster"
            | "magma_block"
            | "open_eyeblossom"
            | "firefly_bush"
            | "potent_sulfur"
    ) {
        7
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translucent_classification_matches_vanilla_render_layer() {
        assert!(infer_is_translucent("water", true, false));
        assert!(infer_is_translucent("ice", false, false));
        assert!(infer_is_translucent("brittle_ice", false, false));
        assert!(infer_is_translucent("blue_stained_glass", false, false));
        assert!(infer_is_translucent("slime_block", false, false));
        assert!(infer_is_translucent("honey_block", false, false));
        assert!(infer_is_translucent("nether_portal", false, true));
        assert!(!infer_is_translucent("stone", false, false));
        assert!(!infer_is_translucent("oak_leaves", false, false));
        assert!(!infer_is_translucent("glass", false, false));
    }
}
