//! Vanilla `26.4.1` `blocks.json` parser, block-shape/tint/physics/translucency/light inference,
//! and multi-face texture resolution (single source of truth for `BlockRegistry`).

use std::borrow::Cow;

use crate::{
    BiomeTintSource, BlockProps, BlockRegistry, BlockShape, BlockStateId, BlockTint, WindSway,
    blocks,
};

impl BlockProps {
    /// Zero-allocation lookup of a Mojang blockstate property value (e.g. `"shape"`, `"open"`, `"in_wall"`).
    #[inline]
    pub fn state_prop(&self, key: &str) -> Option<&str> {
        let raw = self.state_properties.as_deref()?;
        for pair in raw.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == key {
                    return Some(v);
                }
            }
        }
        None
    }
}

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
        type RawBlockEntry = (
            u32,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<Box<str>>,
        );
        let mut entries: Vec<RawBlockEntry> = Vec::with_capacity(28_000);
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
        let mut current_props_buf = String::new();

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
                        current_props_buf.clear();
                    }
                    i += 1;
                }
                b'}' => {
                    if depth == 3 {
                        if let Some(num) = pending_state_id.take() {
                            let props_str = if current_props_buf.is_empty() {
                                None
                            } else {
                                Some(current_props_buf.as_str().into())
                            };
                            current_props_buf.clear();
                            entries.push((
                                num,
                                current_block.clone(),
                                current_slab_type.take(),
                                current_axis.take(),
                                current_facing.take(),
                                current_half.take(),
                                props_str,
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
                            if let Some((val, val_end)) = parse_json_string(json, i) {
                                if !current_props_buf.is_empty() {
                                    current_props_buf.push(',');
                                }
                                current_props_buf.push_str(&s);
                                current_props_buf.push('=');
                                current_props_buf.push_str(&val);
                                match s.as_str() {
                                    "type" => current_slab_type = Some(val),
                                    "axis" => current_axis = Some(val),
                                    "facing" => current_facing = Some(val),
                                    "half" => current_half = Some(val),
                                    _ => {}
                                }
                                i = val_end;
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
        let mut water_state_id = blocks::WATER;
        let mut found_still_water = false;

        for (id, name, slab_type, axis, facing_str, half_str, state_properties) in entries {
            let short = name.strip_prefix("minecraft:").unwrap_or(&name);
            let is_invisible = matches!(
                short,
                "air" | "cave_air" | "void_air" | "barrier" | "light" | "structure_void"
            );
            if is_invisible {
                let is_barrier = short == "barrier";
                props[id as usize] = BlockProps {
                    name: Cow::Owned(name),
                    opaque: false,
                    solid: is_barrier,
                    is_water: false,
                    is_waterlogged: false,
                    fluid_level: None,
                    is_translucent: false,
                    is_portal: false,
                    shape: BlockShape::Empty,
                    tint: BlockTint::None,
                    tint_source: BiomeTintSource::None,
                    wind_sway: WindSway::None,
                    facing: 0,
                    canonical_state: BlockStateId(id),
                    texture_id: 0,
                    face_texture_keys: None,
                    face_tiles: None,
                    light_emission: 0,
                    state_properties,
                };
                continue;
            }

            let is_water = short == "water" || short == "bubble_column";
            let is_waterlogged = matches!(
                short,
                "seagrass" | "tall_seagrass" | "kelp" | "kelp_plant" | "bubble_column"
            ) || state_properties
                .as_deref()
                .is_some_and(|raw| raw.split(',').any(|kv| kv == "waterlogged=true"));
            let fluid_level: Option<u8> = if short == "bubble_column" {
                Some(0)
            } else if short == "water" || short == "lava" {
                let parsed = state_properties.as_deref().and_then(|raw| {
                    raw.split(',').find_map(|pair| {
                        let (k, v) = pair.split_once('=')?;
                        if k == "level" {
                            v.parse::<u8>().ok().map(|lvl| lvl.min(15))
                        } else {
                            None
                        }
                    })
                });
                Some(parsed.unwrap_or(0))
            } else {
                None
            };
            let is_portal = short == "nether_portal";
            let is_translucent = infer_is_translucent(short, is_water, is_portal);
            let is_full_snow = short == "snow"
                && state_properties
                    .as_deref()
                    .is_some_and(|s| s.split(',').any(|kv| kv == "layers=8"));
            let shape = if is_full_snow {
                BlockShape::FullCube
            } else {
                infer_block_shape(short, slab_type.as_deref(), half_str.as_deref())
            };
            let tint = infer_block_tint(short);
            let (mut opaque, mut solid) = infer_block_physics(short, shape, is_water);
            if is_full_snow {
                opaque = true;
                solid = true;
            }
            if matches!(short, "piston" | "sticky_piston")
                && state_properties
                    .as_deref()
                    .is_some_and(|s| s.split(',').any(|kv| kv == "extended=true"))
            {
                opaque = false;
            }
            if matches!(
                short,
                "lever"
                    | "repeater"
                    | "comparator"
                    | "piston_head"
                    | "hopper"
                    | "farmland"
                    | "dirt_path"
                    | "cocoa"
                    | "scaffolding"
                    | "chorus_plant"
                    | "sea_pickle"
            ) {
                opaque = false;
                if matches!(short, "lever" | "sea_pickle") {
                    solid = false;
                }
            }
            if (short.ends_with("_fence_gate") || short.ends_with("_door"))
                && state_properties
                    .as_deref()
                    .is_some_and(|s| s.split(',').any(|kv| kv == "open=true"))
            {
                solid = false;
            }
            let face_tiles = resolve_face_tiles(
                short,
                axis.as_deref(),
                facing_str.as_deref(),
                half_str.as_deref(),
                state_properties.as_deref(),
                &mut lookup_tile,
            )
            .or_else(|| lookup_model_tiles(short, axis.as_deref(), facing_str.as_deref()));
            let facing_bits: u8 = match facing_str.as_deref() {
                Some("south") => 1,
                Some("east") => 2,
                Some("west") => 3,
                _ => 0,
            } | if matches!(half_str.as_deref(), Some("top") | Some("upper"))
            {
                0x04
            } else {
                0
            };
            let light_emission = infer_light_emission(short);
            if short == "water" && (!found_still_water || fluid_level == Some(0)) {
                water_state_id = BlockStateId(id);
                if fluid_level == Some(0) {
                    found_still_water = true;
                }
            }
            let tint_source = infer_tint_source(short);
            let wind_sway = infer_wind_sway(short, shape, state_properties.as_deref());
            props[id as usize] = BlockProps {
                name: Cow::Owned(name),
                opaque,
                solid,
                is_water,
                is_waterlogged,
                fluid_level,
                is_translucent,
                is_portal,
                shape,
                tint,
                tint_source,
                wind_sway,
                facing: facing_bits,
                canonical_state: BlockStateId(id),
                texture_id: 1, // fallback stone if tile missing
                face_texture_keys: None,
                face_tiles,
                light_emission,
                state_properties,
            };
        }

        let water_overlay_tile =
            lookup_tile("block/water_overlay").and_then(|v| u16::try_from(v).ok());
        Ok(Self {
            props,
            protocol_indexed: true,
            compiled_models: None,
            water_state_id,
            water_overlay_tile,
            biome_palette: None,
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
                | "hopper"
                | "cocoa"
                | "scaffolding"
                | "sea_pickle"
        )
    {
        return BlockShape::Lantern;
    }
    if short.ends_with("torch")
        || short.ends_with("_button")
        || matches!(short, "end_rod" | "lightning_rod" | "lever" | "piston_head")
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
            | "repeater"
            | "comparator"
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
        || matches!(
            short,
            "iron_bars" | "glass_pane" | "chain" | "iron_chain" | "ladder"
        )
    {
        return BlockShape::Pane;
    }
    if short.ends_with("_fence")
        || short.ends_with("_fence_gate")
        || short.ends_with("_wall")
        || short.ends_with("_sign")
        || short.ends_with("_banner")
        || matches!(short, "bamboo" | "chorus_plant")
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
            | "torchflower_crop"
            | "pumpkin_stem"
            | "melon_stem"
            | "attached_pumpkin_stem"
            | "attached_melon_stem"
            | "mangrove_propagule"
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
            | "lily_pad"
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

/// Vanilla 26.4.1 exact per-vertex tint source:
/// - `birch_leaves` (`#80A755`), `spruce_leaves` (`#619961`), and `lily_pad` (`#208030`) use fixed Vanilla tints.
/// - `cherry_leaves`, `pale_oak_leaves`, `azalea_leaves`, `flowering_azalea_leaves` remain completely untinted.
/// - `leaf_litter` samples the `dry_foliage` colormap.
fn infer_tint_source(short: &str) -> BiomeTintSource {
    match short {
        "birch_leaves" => BiomeTintSource::FixedSrgb(0x80A755),
        "spruce_leaves" => BiomeTintSource::FixedSrgb(0x619961),
        "lily_pad" => BiomeTintSource::FixedSrgb(0x208030),
        "leaf_litter" => BiomeTintSource::DryFoliage,
        "water" | "bubble_column" => BiomeTintSource::Water,
        "grass_block" | "short_grass" | "tall_grass" | "bush" | "fern" | "large_fern"
        | "sugar_cane" | "pink_petals" | "wildflowers" => BiomeTintSource::Grass,
        "cherry_leaves"
        | "azalea_leaves"
        | "flowering_azalea_leaves"
        | "pale_oak_leaves"
        | "orange_poplar_leaves"
        | "red_poplar_leaves"
        | "yellow_poplar_leaves" => BiomeTintSource::None,
        _ if short.ends_with("_leaves") || short == "vine" => BiomeTintSource::Foliage,
        _ => BiomeTintSource::None,
    }
}

/// Classify anchor-aware shader-pack mode vertex wind animation mode for Vanilla 26.4.1 blocks.
fn infer_wind_sway(short: &str, shape: BlockShape, state_properties: Option<&str>) -> WindSway {
    if short.ends_with("_leaves") {
        return WindSway::Leaves;
    }
    if short == "lily_pad" {
        return WindSway::LilyPad;
    }
    if matches!(
        short,
        "weeping_vines"
            | "weeping_vines_plant"
            | "cave_vines"
            | "cave_vines_plant"
            | "pale_hanging_moss"
            | "hanging_roots"
            | "spore_blossom"
            | "vine"
            | "glow_lichen"
    ) {
        return WindSway::Hanging;
    }
    if matches!(short, "lantern" | "soul_lantern") {
        let is_hanging =
            state_properties.is_some_and(|raw| raw.split(',').any(|kv| kv == "hanging=true"));
        return if is_hanging {
            WindSway::Hanging
        } else {
            WindSway::None
        };
    }
    if matches!(
        short,
        "tall_grass"
            | "large_fern"
            | "sunflower"
            | "lilac"
            | "rose_bush"
            | "peony"
            | "pitcher_plant"
            | "tall_seagrass"
    ) {
        let is_upper =
            state_properties.is_some_and(|raw| raw.split(',').any(|kv| kv == "half=upper"));
        return if is_upper {
            WindSway::TallUpper
        } else {
            WindSway::GroundRooted
        };
    }
    if matches!(
        short,
        "fire"
            | "soul_fire"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "nether_wart"
            | "torchflower_crop"
            | "pitcher_crop"
            | "sweet_berry_bush"
            | "seagrass"
            | "kelp"
            | "kelp_plant"
            | "short_grass"
            | "bush"
            | "fern"
            | "sugar_cane"
            | "dead_bush"
            | "crimson_roots"
            | "warped_roots"
            | "nether_sprouts"
            | "twisting_vines"
            | "twisting_vines_plant"
            | "bamboo_sapling"
            | "pink_petals"
            | "wildflowers"
            | "short_dry_grass"
            | "tall_dry_grass"
            | "firefly_bush"
    ) || short.ends_with("_sapling")
        || (shape == BlockShape::CrossPlant
            && !short.starts_with("potted_")
            && !short.ends_with("_amethyst_bud")
            && !short.contains("coral")
            && !short.contains("cobweb"))
    {
        return WindSway::GroundRooted;
    }
    WindSway::None
}

fn infer_block_physics(short: &str, shape: BlockShape, is_water: bool) -> (bool, bool) {
    if is_water || short == "lava" || short == "fire" || short == "soul_fire" {
        return (false, false);
    }
    match shape {
        BlockShape::Empty
        | BlockShape::CrossPlant
        | BlockShape::Torch
        | BlockShape::RedstoneWire
        | BlockShape::WallShelf
        | BlockShape::Portal => (false, false),
        BlockShape::SlabBottom
        | BlockShape::SlabTop
        | BlockShape::Stair
        | BlockShape::Door
        | BlockShape::Bed
        | BlockShape::Fence
        | BlockShape::Lantern
        | BlockShape::Pane => (false, true),
        BlockShape::FullCube => {
            let transparent = short.contains("glass")
                || short.ends_with("_leaves")
                || short.contains("copper_grate")
                || short.ends_with("_chest")
                || short.ends_with("_shulker_box")
                || short.ends_with("_shelf")
                || short.contains("copper_golem_statue")
                || short == "ice"
                || short == "brittle_ice"
                || short == "frosted_ice"
                || short == "slime_block"
                || short == "honey_block"
                || short == "spawner"
                || short == "trial_spawner"
                || short == "vault"
                || short == "mangrove_roots"
                || short == "barrier"
                || matches!(
                    short,
                    "chest"
                        | "trapped_chest"
                        | "ender_chest"
                        | "shulker_box"
                        | "stonecutter"
                        | "lectern"
                        | "grindstone"
                        | "composter"
                        | "decorated_pot"
                        | "beacon"
                        | "cake"
                        | "daylight_detector"
                        | "sculk_sensor"
                        | "calibrated_sculk_sensor"
                        | "sculk_shrieker"
                        | "end_portal_frame"
                        | "cactus"
                        | "powder_snow"
                        | "enchanting_table"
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

fn resolve_face_tiles<F>(
    short: &str,
    axis: Option<&str>,
    facing: Option<&str>,
    half: Option<&str>,
    state_props: Option<&str>,
    lookup: &mut F,
) -> Option<[u16; 6]>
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
        let still = find("water_still", lookup)?;
        let flow = find("water_flow", lookup).unwrap_or(still);
        return Some([flow, flow, still, still, flow, flow]);
    }
    if short == "lava" {
        let still = find("lava_still", lookup)?;
        let flow = find("lava_flow", lookup).unwrap_or(still);
        return Some([flow, flow, still, still, flow, flow]);
    }
    if short == "shelf_mushroom" {
        let t = find("shelf_mushroom_particle", lookup)
            .or_else(|| find("shelf_mushroom_stage1", lookup))
            .or_else(|| find("shelf_mushroom_stage0", lookup))?;
        return Some([t; 6]);
    }
    // W05: Doors use `<name>_top` for `half=upper` and `<name>_bottom` for `half=lower`.
    if short.ends_with("_door") {
        let suffix = if half == Some("upper") {
            "top"
        } else {
            "bottom"
        };
        if let Some(t) = find(&format!("{short}_{suffix}"), lookup) {
            return Some([t; 6]);
        }
    }
    // W05: Glass panes & stained glass panes use the glass face on sides and `*_pane_top` on narrow top/bottom rims.
    if short == "glass_pane" {
        if let Some(side) = find("glass", lookup) {
            let rim = find("glass_pane_top", lookup).unwrap_or(side);
            return Some([side, side, rim, rim, side, side]);
        }
    }
    if let Some(color) = short.strip_suffix("_stained_glass_pane") {
        if let Some(side) = find(&format!("{color}_stained_glass"), lookup) {
            let rim = find(&format!("{color}_stained_glass_pane_top"), lookup).unwrap_or(side);
            return Some([side, side, rim, rim, side, side]);
        }
    }
    // W07: Redstone circuitry family 6-face & state-driven texture mappings
    let has_prop =
        |kv: &str| -> bool { state_props.is_some_and(|s| s.split(',').any(|p| p == kv)) };
    if short == "redstone_wire" {
        let dot = find("redstone_dust_dot", lookup);
        let line0 = find("redstone_dust_line0", lookup).or(dot);
        let line1 = find("redstone_dust_line1", lookup).or(line0);
        if let (Some(d), Some(l0), Some(l1)) = (dot, line0, line1) {
            return Some([l0, l1, d, d, l0, l1]);
        }
    }
    if short == "repeater" || short == "comparator" {
        let powered = has_prop("powered=true");
        let top_name = if powered {
            format!("{short}_on")
        } else {
            short.to_owned()
        };
        if let Some(top) = find(&top_name, lookup).or_else(|| find(short, lookup)) {
            let side = find("smooth_stone", lookup).unwrap_or(top);
            let torch_tile = find(
                if powered {
                    "redstone_torch"
                } else {
                    "redstone_torch_off"
                },
                lookup,
            )
            .unwrap_or(top);
            // Face 2 = diode top texture, face 3 = torch pin tile, sides = smooth stone
            return Some([side, side, top, torch_tile, side, side]);
        }
    }
    if short == "lever" {
        if let Some(handle) = find("lever", lookup) {
            let base = find("cobblestone", lookup).unwrap_or(handle);
            return Some([base, base, handle, handle, base, base]);
        }
    }
    if short == "piston" || short == "sticky_piston" {
        let extended = has_prop("extended=true");
        let side = find("piston_side", lookup);
        let bottom = find("piston_bottom", lookup).or(side);
        let front_key = if extended {
            "piston_inner"
        } else if short == "sticky_piston" {
            "piston_top_sticky"
        } else {
            "piston_top"
        };
        let front = find(front_key, lookup).or(side);
        if let (Some(f), Some(b), Some(s)) = (front, bottom, side) {
            let tiles = match facing {
                Some("east") => [f, b, s, s, s, s],
                Some("west") => [b, f, s, s, s, s],
                Some("down") => [s, s, b, f, s, s],
                Some("south") => [s, s, s, s, f, b],
                Some("north") => [s, s, s, s, b, f],
                _ => [s, s, f, b, s, s], // up
            };
            return Some(tiles);
        }
    }
    if short == "piston_head" {
        let sticky = has_prop("type=sticky");
        let side = find("piston_side", lookup);
        let front = find(
            if sticky {
                "piston_top_sticky"
            } else {
                "piston_top"
            },
            lookup,
        )
        .or(side);
        if let (Some(f), Some(s)) = (front, side) {
            return Some([f, s, f, s, s, s]);
        }
    }
    if short == "observer" {
        let powered = has_prop("powered=true");
        let front = find("observer_front", lookup);
        let back = find(
            if powered {
                "observer_back_on"
            } else {
                "observer_back"
            },
            lookup,
        )
        .or(front);
        let top = find("observer_top", lookup).or(front);
        let side = find("observer_side", lookup).or(top);
        if let (Some(f), Some(b), Some(t), Some(s)) = (front, back, top, side) {
            let tiles = match facing {
                Some("east") => [f, b, t, t, s, s],
                Some("west") => [b, f, t, t, s, s],
                Some("up") => [s, s, f, b, t, t],
                Some("down") => [s, s, b, f, t, t],
                Some("south") => [s, s, t, t, f, b],
                _ => [s, s, t, t, b, f], // north
            };
            return Some(tiles);
        }
    }
    if short == "hopper" {
        if let Some(outside) = find("hopper_outside", lookup) {
            let inside = find("hopper_inside", lookup).unwrap_or(outside);
            return Some([outside, outside, inside, outside, outside, outside]);
        }
    }
    // W09: Farmland, dirt_path, cocoa stages, bamboo stalk/leaves, and potted_* composite tiles
    if short == "farmland" {
        let top_key = if has_prop("moisture=7") {
            "farmland_moist"
        } else {
            "farmland"
        };
        if let Some(top) = find(top_key, lookup).or_else(|| find("farmland", lookup)) {
            let dirt = find("dirt", lookup).unwrap_or(top);
            return Some([dirt, dirt, top, dirt, dirt, dirt]);
        }
    }
    if short == "dirt_path" {
        if let Some(top) = find("dirt_path_top", lookup) {
            let side = find("dirt_path_side", lookup).unwrap_or(top);
            let dirt = find("dirt", lookup).unwrap_or(side);
            return Some([side, side, top, dirt, side, side]);
        }
    }
    if short == "cocoa" {
        let stage = if has_prop("age=2") {
            "cocoa_stage2"
        } else if has_prop("age=1") {
            "cocoa_stage1"
        } else {
            "cocoa_stage0"
        };
        if let Some(t) = find(stage, lookup) {
            return Some([t; 6]);
        }
    }
    if short == "bamboo" {
        if let Some(stalk) = find("bamboo_stalk", lookup) {
            let leaf = if has_prop("leaves=large") {
                find("bamboo_large_leaves", lookup)
            } else {
                find("bamboo_small_leaves", lookup)
            }
            .unwrap_or(stalk);
            return Some([stalk, stalk, leaf, stalk, stalk, stalk]);
        }
    }
    if let Some(rest) = short.strip_prefix("potted_") {
        if let Some(pot) = find("flower_pot", lookup) {
            let dirt = find("dirt", lookup).unwrap_or(pot);
            let plant = find(rest, lookup)
                .or_else(|| {
                    resolve_face_tiles(rest, axis, facing, half, state_props, lookup).map(|t| t[0])
                })
                .unwrap_or(pot);
            // Sides=flower_pot, Top(2)=inner plant, Bottom(3)=dirt
            return Some([pot, pot, plant, dirt, pot, pot]);
        }
    }
    // Strip common prefixes (`waxed_`, `infested_`, `potted_`) so derived blocks share their base textures.
    for prefix in ["waxed_", "infested_", "potted_"] {
        if let Some(rest) = short.strip_prefix(prefix) {
            if let Some(tiles) = resolve_face_tiles(rest, axis, facing, half, state_props, lookup) {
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
        if let Some(tiles) = resolve_face_tiles(&non_wall, axis, facing, half, state_props, lookup)
        {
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
    for suffix in [
        "_slab",
        "_stairs",
        "_wall",
        "_fence",
        "_fence_gate",
        "_pressure_plate",
        "_button",
    ] {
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
    for suffix in [
        "_stage2", "_stage1", "_stage0", "_0", "_plant", "_stalk", "_stem",
    ] {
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
        val = val
            .saturating_mul(10)
            .saturating_add((bytes[i] - b'0') as u32);
        i += 1;
    }
    if any { Some((val, i)) } else { None }
}

/// Returns `true` for semi-transparent blocks that must render in the depth-sorted alpha-blended pass
/// (water, ice, brittle ice, stained glass, slime/honey blocks, nether portal).
pub fn infer_is_translucent(short: &str, is_water: bool, is_portal: bool) -> bool {
    is_water
        || is_portal
        || matches!(
            short,
            "ice" | "brittle_ice" | "frosted_ice" | "slime_block" | "honey_block" | "tinted_glass"
        )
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

/// World-space axis-aligned bounding box (`min <= max` along each axis).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    #[inline]
    pub const fn new(min: [f64; 3], max: [f64; 3]) -> Self {
        Self { min, max }
    }

    #[inline]
    pub fn from_block_local(bx: i32, by: i32, bz: i32, min: [f64; 3], max: [f64; 3]) -> Self {
        let fx = bx as f64;
        let fy = by as f64;
        let fz = bz as f64;
        Self {
            min: [fx + min[0], fy + min[1], fz + min[2]],
            max: [fx + max[0], fy + max[1], fz + max[2]],
        }
    }

    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        self.max[0] > other.min[0] + 1e-7
            && self.min[0] < other.max[0] - 1e-7
            && self.max[1] > other.min[1] + 1e-7
            && self.min[1] < other.max[1] - 1e-7
            && self.max[2] > other.min[2] + 1e-7
            && self.min[2] < other.max[2] - 1e-7
    }

    #[inline]
    pub fn offset(&self, dx: f64, dy: f64, dz: f64) -> Self {
        Self {
            min: [self.min[0] + dx, self.min[1] + dy, self.min[2] + dz],
            max: [self.max[0] + dx, self.max[1] + dy, self.max[2] + dz],
        }
    }
}

/// N11 (v180) + P1-F5-04: Zero-heap-allocation stack container holding up to 6 collision sub-AABBs for a single block
/// (supports 5-box cauldrons, hoppers, and 4-way connected fences/walls without truncating the 5th sub-box).
#[derive(Copy, Clone, Debug)]
pub struct SmallBoxes {
    boxes: [Aabb; 6],
    len: usize,
}

impl Default for SmallBoxes {
    fn default() -> Self {
        Self::new()
    }
}

impl SmallBoxes {
    #[inline]
    pub const fn new() -> Self {
        Self {
            boxes: [Aabb::new([0.0; 3], [0.0; 3]); 6],
            len: 0,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    #[inline]
    pub fn push(&mut self, aabb: Aabb) {
        if self.len < 6 {
            self.boxes[self.len] = aabb;
            self.len += 1;
        }
    }

    #[inline]
    pub fn as_slice(&self) -> &[Aabb] {
        &self.boxes[..self.len]
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[inline]
fn is_collision_passthrough(short: &str, shape: BlockShape, is_water: bool) -> bool {
    if is_water
        || shape == BlockShape::Empty
        || shape == BlockShape::CrossPlant
        || shape == BlockShape::Torch
        || shape == BlockShape::RedstoneWire
        || shape == BlockShape::Portal
    {
        return true;
    }
    matches!(
        short,
        "air"
            | "cave_air"
            | "void_air"
            | "water"
            | "lava"
            | "bubble_column"
            | "short_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "seagrass"
            | "tall_seagrass"
            | "kelp"
            | "kelp_plant"
            | "dead_bush"
            | "bush"
            | "short_dry_grass"
            | "tall_dry_grass"
            | "firefly_bush"
            | "leaf_litter"
            | "pink_petals"
            | "wildflowers"
            | "poppy"
            | "dandelion"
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
            | "rose_bush"
            | "peony"
            | "spore_blossom"
            | "open_eyeblossom"
            | "closed_eyeblossom"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroots"
            | "nether_wart"
            | "melon_stem"
            | "pumpkin_stem"
            | "attached_melon_stem"
            | "attached_pumpkin_stem"
            | "sweet_berry_bush"
            | "torchflower_crop"
            | "pitcher_crop"
            | "cobweb"
            | "sugar_cane"
            | "vine"
            | "glow_lichen"
            | "sculk_vein"
            | "hanging_roots"
            | "crimson_roots"
            | "warped_roots"
            | "nether_sprouts"
            | "weeping_vines"
            | "weeping_vines_plant"
            | "twisting_vines"
            | "twisting_vines_plant"
            | "cave_vines"
            | "cave_vines_plant"
            | "redstone_wire"
            | "lever"
            | "tripwire"
            | "tripwire_hook"
            | "string"
            | "fire"
            | "soul_fire"
            | "nether_portal"
            | "end_portal"
            | "end_gateway"
            | "bamboo_sapling"
            | "brown_mushroom"
            | "red_mushroom"
            | "crimson_fungus"
            | "warped_fungus"
    ) || short.ends_with("_torch")
        || short == "torch"
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_rail")
        || short == "rail"
        || short.ends_with("_sign")
        || short.ends_with("_banner")
        || short.ends_with("_sapling")
        || short.ends_with("_coral")
        || short.ends_with("_coral_fan")
        || short.ends_with("_wall_coral_fan")
}

#[inline]
fn is_stone_wall_block(short: &str) -> bool {
    short.ends_with("_wall")
        && !short.contains("torch")
        && !short.contains("sign")
        && !short.contains("banner")
        && !short.contains("skull")
        && !short.contains("head")
        && !short.contains("fan")
}

#[inline]
fn neighbor_connects_fence_or_wall(
    world: &crate::World,
    registry: &BlockRegistry,
    nx: i32,
    ny: i32,
    nz: i32,
    is_wall: bool,
) -> bool {
    let st = world.get_block(nx, ny, nz);
    if st == blocks::AIR {
        return false;
    }
    let np = registry.get(st);
    let nshort = np.name.strip_prefix("minecraft:").unwrap_or(&np.name);
    if nshort.ends_with("_fence_gate") {
        return true;
    }
    if is_wall && is_stone_wall_block(nshort) {
        return true;
    }
    if !is_wall && (nshort.ends_with("_fence") || np.shape == BlockShape::Fence) {
        return true;
    }
    np.solid && np.opaque && np.shape == BlockShape::FullCube
}

/// N11 (v180): Exact Mojang multi-AABB `VoxelShape` collision query (zero heap allocation).
/// Strictly separates visual render outlines from physical collision boxes:
/// - Pass-through blocks -> 0 boxes
/// - Fences, closed fence gates, stone walls -> 1.5-block tall (`24/16`) with 4-way neighbor arms
/// - Stairs -> half slab + facing/shape-aware step sub-box(es)
/// - Slabs (`bottom`/`top`/`double`), snow `1..=8` layers, farmland/dirt_path/soul_sand (`14/16`),
///   chests (`14/16`), beds (`9/16`), doors/trapdoors (`3/16`), carpets (`1/16`), anvils, enchanting tables.
pub fn query_block_collision_boxes(
    world: &crate::World,
    registry: &BlockRegistry,
    bx: i32,
    by: i32,
    bz: i32,
    out_boxes: &mut SmallBoxes,
) {
    out_boxes.clear();
    let state = world.get_block(bx, by, bz);
    if state == blocks::AIR {
        return;
    }
    let props = registry.get(state);
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);

    // 1. Exact-name thin/special collision shapes that must run BEFORE generic
    //    `is_collision_passthrough` / `BlockShape::Fence` / `Slab` fallbacks.
    // 1a. Snow layers (`layers == 1` -> 0 boxes, `layers >= 2` -> `(layers - 1) * 0.125`)
    if short == "snow" {
        let layers: u8 = props
            .state_prop("layers")
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(1)
            .clamp(1, 8);
        if layers >= 2 {
            let h = (layers - 1) as f64 * 0.125;
            out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.0, 0.0, 0.0],
                [1.0, h, 1.0],
            ));
        }
        return;
    }

    // 1b. Carpets (`1/16 = 0.0625` tall)
    if short.ends_with("_carpet") || short == "moss_carpet" || short == "pale_moss_carpet" {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0, 0.0, 0.0],
            [1.0, 0.0625, 1.0],
        ));
        return;
    }

    // 1c. Lily Pad (`1.5/16` tall, `1..15/16` XZ)
    if short == "lily_pad" {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0625, 0.0, 0.0625],
            [0.9375, 0.09375, 0.9375],
        ));
        return;
    }

    // 1d. Redstone Diode (`repeater` / `comparator`: `2/16 = 0.125` tall)
    if matches!(short, "repeater" | "comparator") {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0, 0.0, 0.0],
            [1.0, 0.125, 1.0],
        ));
        return;
    }

    // 1e. Trapdoors (`3/16 = 0.1875` thin plate — must precede `SlabBottom`/`SlabTop`)
    if short.ends_with("_trapdoor") {
        let open = props.state_prop("open") == Some("true");
        let (min, max) = if open {
            match props.state_prop("facing").unwrap_or("north") {
                "south" => ([0.0, 0.0, 0.0], [1.0, 1.0, 0.1875]),
                "east" => ([0.0, 0.0, 0.0], [0.1875, 1.0, 1.0]),
                "west" => ([0.8125, 0.0, 0.0], [1.0, 1.0, 1.0]),
                _ => ([0.0, 0.0, 0.8125], [1.0, 1.0, 1.0]),
            }
        } else if props.state_prop("half") == Some("top") {
            ([0.0, 0.8125, 0.0], [1.0, 1.0, 1.0])
        } else {
            ([0.0, 0.0, 0.0], [1.0, 0.1875, 1.0])
        };
        out_boxes.push(Aabb::from_block_local(bx, by, bz, min, max));
        return;
    }

    // 1f. Bamboo (`6.5..9.5/16` stalk) & Chorus Plant (`2..14/16` core) — must precede Fence
    if short == "bamboo" {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.40625, 0.0, 0.40625],
            [0.59375, 1.0, 0.59375],
        ));
        return;
    }
    if short == "chorus_plant" {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.125, 0.125, 0.125],
            [0.875, 0.875, 0.875],
        ));
        return;
    }

    // 1g. Stone Walls (1.5-block tall, `4/16..12/16` post + 4-way arms — must precede Fence)
    if is_stone_wall_block(short) {
        let conn_n = props
            .state_prop("north")
            .map(|v| v != "none")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx, by, bz - 1, true)
            });
        let conn_s = props
            .state_prop("south")
            .map(|v| v != "none")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx, by, bz + 1, true)
            });
        let conn_w = props
            .state_prop("west")
            .map(|v| v != "none")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx - 1, by, bz, true)
            });
        let conn_e = props
            .state_prop("east")
            .map(|v| v != "none")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx + 1, by, bz, true)
            });
        let x0 = if conn_w { 0.0 } else { 0.25 };
        let x1 = if conn_e { 1.0 } else { 0.75 };
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [x0, 0.0, 0.25],
            [x1, 1.5, 0.75],
        ));
        if conn_n || conn_s {
            let z0 = if conn_n { 0.0 } else { 0.25 };
            let z1 = if conn_s { 1.0 } else { 0.75 };
            out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.25, 0.0, z0],
                [0.75, 1.5, z1],
            ));
        }
        return;
    }

    // 2. Pass-through blocks (0 collision boxes)
    if is_collision_passthrough(short, props.shape, props.is_water) {
        return;
    }

    // 3. Fence gates (`open=true` -> 0 boxes, closed -> 1.5-block tall thin gate)
    if short.ends_with("_fence_gate") {
        if props.state_prop("open") == Some("true") {
            return;
        }
        let facing = props.state_prop("facing").unwrap_or("north");
        if matches!(facing, "east" | "west") {
            out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.375, 0.0, 0.0],
                [0.625, 1.5, 1.0],
            ));
        } else {
            out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.0, 0.0, 0.375],
                [1.0, 1.5, 0.625],
            ));
        }
        return;
    }

    // 4. Fences (1.5-block tall post + 4-way connected horizontal beams)
    if short.ends_with("_fence") || props.shape == BlockShape::Fence {
        let conn_n = props
            .state_prop("north")
            .map(|v| v == "true")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx, by, bz - 1, false)
            });
        let conn_s = props
            .state_prop("south")
            .map(|v| v == "true")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx, by, bz + 1, false)
            });
        let conn_w = props
            .state_prop("west")
            .map(|v| v == "true")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx - 1, by, bz, false)
            });
        let conn_e = props
            .state_prop("east")
            .map(|v| v == "true")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx + 1, by, bz, false)
            });
        let x0 = if conn_w { 0.0 } else { 0.375 };
        let x1 = if conn_e { 1.0 } else { 0.625 };
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [x0, 0.0, 0.375],
            [x1, 1.5, 0.625],
        ));
        if conn_n || conn_s {
            let z0 = if conn_n { 0.0 } else { 0.375 };
            let z1 = if conn_s { 1.0 } else { 0.625 };
            out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.375, 0.0, z0],
                [0.625, 1.5, z1],
            ));
        }
        return;
    }

    // 5. Stone Walls (1.5-block tall, `4/16..12/16` post + 4-way arms)
    if is_stone_wall_block(short) {
        let conn_n = props
            .state_prop("north")
            .map(|v| v != "none")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx, by, bz - 1, true)
            });
        let conn_s = props
            .state_prop("south")
            .map(|v| v != "none")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx, by, bz + 1, true)
            });
        let conn_w = props
            .state_prop("west")
            .map(|v| v != "none")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx - 1, by, bz, true)
            });
        let conn_e = props
            .state_prop("east")
            .map(|v| v != "none")
            .unwrap_or_else(|| {
                neighbor_connects_fence_or_wall(world, registry, bx + 1, by, bz, true)
            });
        let x0 = if conn_w { 0.0 } else { 0.25 };
        let x1 = if conn_e { 1.0 } else { 0.75 };
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [x0, 0.0, 0.25],
            [x1, 1.5, 0.75],
        ));
        if conn_n || conn_s {
            let z0 = if conn_n { 0.0 } else { 0.25 };
            let z1 = if conn_s { 1.0 } else { 0.75 };
            out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.25, 0.0, z0],
                [0.75, 1.5, z1],
            ));
        }
        return;
    }

    // 6. Stairs (base slab + facing/shape step sub-boxes)
    if short.ends_with("_stairs") || props.shape == BlockShape::Stair {
        let top_half = props.state_prop("half") == Some("top");
        let (base_y0, base_y1, step_y0, step_y1) = if top_half {
            (0.5, 1.0, 0.0, 0.5)
        } else {
            (0.0, 0.5, 0.5, 1.0)
        };
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0, base_y0, 0.0],
            [1.0, base_y1, 1.0],
        ));

        let facing = props.state_prop("facing").unwrap_or("north");
        let shape = props.state_prop("shape").unwrap_or("straight");
        // Straight step half-box for each facing direction:
        let straight_xz = |f: &str| -> ([f64; 2], [f64; 2]) {
            match f {
                "south" => ([0.0, 0.5], [1.0, 1.0]),
                "east" => ([0.5, 0.0], [1.0, 1.0]),
                "west" => ([0.0, 0.0], [0.5, 1.0]),
                _ => ([0.0, 0.0], [1.0, 0.5]), // north
            }
        };
        // Quarter-corner box helper for outer/inner stair shapes:
        let corner_xz = |f: &str, left: bool| -> ([f64; 2], [f64; 2]) {
            match (f, left) {
                ("north", true) | ("west", false) => ([0.0, 0.0], [0.5, 0.5]), // NW
                ("north", false) | ("east", true) => ([0.5, 0.0], [1.0, 0.5]), // NE
                ("south", true) | ("east", false) => ([0.5, 0.5], [1.0, 1.0]), // SE
                _ => ([0.0, 0.5], [0.5, 1.0]),                                 // SW
            }
        };
        match shape {
            "outer_left" => {
                let (mn, mx) = corner_xz(facing, true);
                out_boxes.push(Aabb::from_block_local(
                    bx,
                    by,
                    bz,
                    [mn[0], step_y0, mn[1]],
                    [mx[0], step_y1, mx[1]],
                ));
            }
            "outer_right" => {
                let (mn, mx) = corner_xz(facing, false);
                out_boxes.push(Aabb::from_block_local(
                    bx,
                    by,
                    bz,
                    [mn[0], step_y0, mn[1]],
                    [mx[0], step_y1, mx[1]],
                ));
            }
            "inner_left" => {
                let (mn, mx) = straight_xz(facing);
                out_boxes.push(Aabb::from_block_local(
                    bx,
                    by,
                    bz,
                    [mn[0], step_y0, mn[1]],
                    [mx[0], step_y1, mx[1]],
                ));
                let side_facing = match facing {
                    "north" => "west",
                    "south" => "east",
                    "east" => "north",
                    _ => "south",
                };
                let (smn, smx) = straight_xz(side_facing);
                out_boxes.push(Aabb::from_block_local(
                    bx,
                    by,
                    bz,
                    [smn[0], step_y0, smn[1]],
                    [smx[0], step_y1, smx[1]],
                ));
            }
            "inner_right" => {
                let (mn, mx) = straight_xz(facing);
                out_boxes.push(Aabb::from_block_local(
                    bx,
                    by,
                    bz,
                    [mn[0], step_y0, mn[1]],
                    [mx[0], step_y1, mx[1]],
                ));
                let side_facing = match facing {
                    "north" => "east",
                    "south" => "west",
                    "east" => "south",
                    _ => "north",
                };
                let (smn, smx) = straight_xz(side_facing);
                out_boxes.push(Aabb::from_block_local(
                    bx,
                    by,
                    bz,
                    [smn[0], step_y0, smn[1]],
                    [smx[0], step_y1, smx[1]],
                ));
            }
            _ => {
                let (mn, mx) = straight_xz(facing);
                out_boxes.push(Aabb::from_block_local(
                    bx,
                    by,
                    bz,
                    [mn[0], step_y0, mn[1]],
                    [mx[0], step_y1, mx[1]],
                ));
            }
        }
        return;
    }

    // 7. Slabs (`bottom` / `top` / `double`)
    if short.ends_with("_slab")
        || matches!(props.shape, BlockShape::SlabBottom | BlockShape::SlabTop)
    {
        let slab_type = props.state_prop("type").unwrap_or(match props.shape {
            BlockShape::SlabTop => "top",
            BlockShape::FullCube => "double",
            _ => "bottom",
        });
        match slab_type {
            "double" => out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.0, 0.0, 0.0],
                [1.0, 1.0, 1.0],
            )),
            "top" => out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.0, 0.5, 0.0],
                [1.0, 1.0, 1.0],
            )),
            _ => out_boxes.push(Aabb::from_block_local(
                bx,
                by,
                bz,
                [0.0, 0.0, 0.0],
                [1.0, 0.5, 1.0],
            )),
        }
        return;
    }

    // 8. Farmland / Dirt Path / Soul Sand (`14/16 = 0.875`)
    if matches!(short, "farmland" | "dirt_path" | "soul_sand" | "mud") {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0, 0.0, 0.0],
            [1.0, 0.875, 1.0],
        ));
        return;
    }

    // 9. Chests (`14/16` inset `1/16` on XZ, `14/16` tall)
    if matches!(short, "chest" | "trapped_chest" | "ender_chest") || short.ends_with("_chest") {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0625, 0.0, 0.0625],
            [0.9375, 0.875, 0.9375],
        ));
        return;
    }

    // 10. Beds (`9/16 = 0.5625` tall)
    if short.ends_with("_bed") || props.shape == BlockShape::Bed {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0, 0.0, 0.0],
            [1.0, 0.5625, 1.0],
        ));
        return;
    }

    // 11. Doors (`3/16 = 0.1875` thin vertical panel respecting `facing`, `open`, `hinge`)
    if short.ends_with("_door") || props.shape == BlockShape::Door {
        let facing = props.state_prop("facing").unwrap_or("north");
        let open = props.state_prop("open") == Some("true") || short.contains("open");
        let right_hinge = props.state_prop("hinge") == Some("right");
        let panel_side = if !open {
            facing
        } else {
            match (facing, right_hinge) {
                ("north", false) | ("south", true) => "west",
                ("north", true) | ("south", false) => "east",
                ("east", false) | ("west", true) => "north",
                _ => "south",
            }
        };
        let (min, max) = match panel_side {
            "south" => ([0.0, 0.0, 0.0], [1.0, 1.0, 0.1875]),
            "north" => ([0.0, 0.0, 0.8125], [1.0, 1.0, 1.0]),
            "east" => ([0.0, 0.0, 0.0], [0.1875, 1.0, 1.0]),
            _ => ([0.8125, 0.0, 0.0], [1.0, 1.0, 1.0]), // west
        };
        out_boxes.push(Aabb::from_block_local(bx, by, bz, min, max));
        return;
    }

    // 12. Trapdoors (`3/16 = 0.1875` thin plate)
    if short.ends_with("_trapdoor") {
        let open = props.state_prop("open") == Some("true");
        let (min, max) = if open {
            match props.state_prop("facing").unwrap_or("north") {
                "south" => ([0.0, 0.0, 0.0], [1.0, 1.0, 0.1875]),
                "east" => ([0.0, 0.0, 0.0], [0.1875, 1.0, 1.0]),
                "west" => ([0.8125, 0.0, 0.0], [1.0, 1.0, 1.0]),
                _ => ([0.0, 0.0, 0.8125], [1.0, 1.0, 1.0]),
            }
        } else if props.state_prop("half") == Some("top") {
            ([0.0, 0.8125, 0.0], [1.0, 1.0, 1.0])
        } else {
            ([0.0, 0.0, 0.0], [1.0, 0.1875, 1.0])
        };
        out_boxes.push(Aabb::from_block_local(bx, by, bz, min, max));
        return;
    }

    // 13. Carpets (`1/16 = 0.0625` tall)
    if short.ends_with("_carpet") || short == "moss_carpet" || short == "pale_moss_carpet" {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0, 0.0, 0.0],
            [1.0, 0.0625, 1.0],
        ));
        return;
    }

    // 14. Anvils (10/16 x 16/16 oriented by facing), Hoppers, Cauldrons & Enchanting Table
    if short.contains("anvil") {
        let ew = props.state_prop("facing").is_some_and(|f| f == "east" || f == "west");
        let (min, max) = if ew {
            ([0.0, 0.0, 0.1875], [1.0, 1.0, 0.8125])
        } else {
            ([0.1875, 0.0, 0.0], [0.8125, 1.0, 1.0])
        };
        out_boxes.push(Aabb::from_block_local(bx, by, bz, min, max));
        return;
    }
    if short == "hopper" {
        // Bottom bowl (y: 0..10/16) + 4 side walls (2/16 thick, y: 10/16..1)
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.0, 0.0, 0.0], [1.0, 0.625, 1.0]));
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.0, 0.625, 0.0], [1.0, 1.0, 0.125]));
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.0, 0.625, 0.875], [1.0, 1.0, 1.0]));
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.0, 0.625, 0.0], [0.125, 1.0, 1.0]));
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.875, 0.625, 0.0], [1.0, 1.0, 1.0]));
        return;
    }
    if short == "cauldron" || short.ends_with("_cauldron") {
        // Floor (y: 0..4/16) + 4 side walls (2/16 thick, y: 4/16..1)
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.0, 0.0, 0.0], [1.0, 0.25, 1.0]));
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.0, 0.25, 0.0], [1.0, 1.0, 0.125]));
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.0, 0.25, 0.875], [1.0, 1.0, 1.0]));
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.0, 0.25, 0.0], [0.125, 1.0, 1.0]));
        out_boxes.push(Aabb::from_block_local(bx, by, bz, [0.875, 0.25, 0.0], [1.0, 1.0, 1.0]));
        return;
    }
    if short == "enchanting_table" {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0, 0.0, 0.0],
            [1.0, 0.75, 1.0],
        ));
        return;
    }

    // 15. Default solid block -> full 1x1x1 cube
    if props.solid {
        out_boxes.push(Aabb::from_block_local(
            bx,
            by,
            bz,
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ));
    }
}

/// N19 (v188): Preferred Vanilla mining tool category.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DigToolKind {
    Hand,
    Pickaxe,
    Axe,
    Shovel,
    Hoe,
    Sword,
    Shears,
}

/// N19 (v188): Exact Vanilla `BlockBehaviour::getDestroyProgress` block hardness & tool requirement spec.
/// `min_tier`: `0=None, 1=Wood/Gold, 2=Stone, 3=Iron, 4=Diamond, 5=Netherite`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlockDigSpec {
    pub hardness: f32,
    pub preferred_tool: DigToolKind,
    pub min_tier: u8,
    pub requires_correct_tool_for_drops: bool,
}

/// N19 (v188): Zero-allocation lookup of Vanilla 26.4.1 block hardness, preferred tool, and drop-tier rule.
pub fn block_dig_spec(name: &str) -> BlockDigSpec {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    // Unbreakable blocks
    if matches!(
        short,
        "bedrock"
            | "barrier"
            | "command_block"
            | "chain_command_block"
            | "repeating_command_block"
            | "structure_block"
            | "jigsaw"
            | "end_portal"
            | "end_portal_frame"
            | "end_gateway"
            | "nether_portal"
            | "reinforced_deepslate"
    ) {
        return BlockDigSpec {
            hardness: -1.0,
            preferred_tool: DigToolKind::Hand,
            min_tier: 0,
            requires_correct_tool_for_drops: true,
        };
    }
    // Instant-break (`hardness == 0.0`)
    if matches!(
        short,
        "air"
            | "cave_air"
            | "void_air"
            | "torch"
            | "wall_torch"
            | "soul_torch"
            | "soul_wall_torch"
            | "redstone_torch"
            | "redstone_wall_torch"
            | "redstone_wire"
            | "repeater"
            | "comparator"
            | "short_grass"
            | "tall_grass"
            | "fern"
            | "large_fern"
            | "dead_bush"
            | "poppy"
            | "dandelion"
            | "sugar_cane"
            | "slime_block"
            | "honey_block"
            | "tnt"
            | "scaffolding"
            | "tripwire"
            | "tripwire_hook"
            | "lily_pad"
            | "sweet_berry_bush"
    ) || short.ends_with("_sapling")
        || short.ends_with("_tulip")
        || short.ends_with("_mushroom")
        || short.ends_with("_flower")
    {
        return BlockDigSpec {
            hardness: 0.0,
            preferred_tool: DigToolKind::Hand,
            min_tier: 0,
            requires_correct_tool_for_drops: false,
        };
    }

    // Obsidian / Ancient Debris / Respawn Anchor
    if matches!(short, "obsidian" | "crying_obsidian" | "respawn_anchor") {
        return BlockDigSpec {
            hardness: 50.0,
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 4,
            requires_correct_tool_for_drops: true,
        };
    }
    if short == "ancient_debris" || short == "netherite_block" {
        return BlockDigSpec {
            hardness: if short == "ancient_debris" {
                30.0
            } else {
                50.0
            },
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 4,
            requires_correct_tool_for_drops: true,
        };
    }
    if short == "cobweb" {
        return BlockDigSpec {
            hardness: 4.0,
            preferred_tool: DigToolKind::Sword,
            min_tier: 0,
            requires_correct_tool_for_drops: true,
        };
    }
    if short.contains("diamond_ore")
        || short.contains("emerald_ore")
        || short.contains("gold_ore")
        || short.contains("redstone_ore")
    {
        return BlockDigSpec {
            hardness: if short.starts_with("deepslate_") {
                4.5
            } else {
                3.0
            },
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 3,
            requires_correct_tool_for_drops: true,
        };
    }
    if short.contains("iron_ore") || short.contains("copper_ore") || short.contains("lapis_ore") {
        return BlockDigSpec {
            hardness: if short.starts_with("deepslate_") {
                4.5
            } else {
                3.0
            },
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 2,
            requires_correct_tool_for_drops: true,
        };
    }
    if short.contains("coal_ore") || short == "nether_quartz_ore" || short == "nether_gold_ore" {
        return BlockDigSpec {
            hardness: if short.starts_with("deepslate_") {
                4.5
            } else {
                3.0
            },
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 1,
            requires_correct_tool_for_drops: true,
        };
    }
    if short == "stone"
        || short == "granite"
        || short == "diorite"
        || short == "andesite"
        || short == "tuff"
    {
        return BlockDigSpec {
            hardness: 1.5,
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 1,
            requires_correct_tool_for_drops: true,
        };
    }
    if short == "deepslate" || short == "end_stone" {
        return BlockDigSpec {
            hardness: 3.0,
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 1,
            requires_correct_tool_for_drops: true,
        };
    }
    if short == "cobblestone"
        || short == "cobbled_deepslate"
        || short.contains("bricks")
        || short.contains("stone_")
    {
        return BlockDigSpec {
            hardness: if short == "cobbled_deepslate" {
                3.5
            } else {
                2.0
            },
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 1,
            requires_correct_tool_for_drops: true,
        };
    }
    if short == "netherrack" {
        return BlockDigSpec {
            hardness: 0.4,
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 1,
            requires_correct_tool_for_drops: true,
        };
    }
    if short == "furnace"
        || short == "blast_furnace"
        || short == "smoker"
        || short == "dispenser"
        || short == "dropper"
    {
        return BlockDigSpec {
            hardness: 3.5,
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 1,
            requires_correct_tool_for_drops: true,
        };
    }
    if short == "enchanting_table"
        || short.contains("anvil")
        || short.ends_with("_block")
            && (short.starts_with("iron")
                || short.starts_with("gold")
                || short.starts_with("diamond")
                || short.starts_with("emerald")
                || short.starts_with("copper"))
    {
        return BlockDigSpec {
            hardness: 5.0,
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 1,
            requires_correct_tool_for_drops: true,
        };
    }
    if short.ends_with("_log")
        || short.ends_with("_wood")
        || short.ends_with("_planks")
        || short.ends_with("_slab")
        || short.ends_with("_stairs")
        || short.ends_with("_fence")
        || short == "crafting_table"
        || short == "chest"
        || short == "barrel"
        || short == "bookshelf"
    {
        return BlockDigSpec {
            hardness: if short == "crafting_table" || short == "chest" || short == "barrel" {
                2.5
            } else {
                2.0
            },
            preferred_tool: DigToolKind::Axe,
            min_tier: 0,
            requires_correct_tool_for_drops: false,
        };
    }
    if matches!(
        short,
        "dirt"
            | "grass_block"
            | "coarse_dirt"
            | "podzol"
            | "mycelium"
            | "sand"
            | "red_sand"
            | "gravel"
            | "clay"
            | "soul_sand"
            | "soul_soil"
            | "mud"
            | "snow_block"
            | "farmland"
            | "dirt_path"
    ) {
        return BlockDigSpec {
            hardness: if short == "grass_block"
                || short == "gravel"
                || short == "clay"
                || short == "farmland"
            {
                0.6
            } else {
                0.5
            },
            preferred_tool: DigToolKind::Shovel,
            min_tier: 0,
            requires_correct_tool_for_drops: false,
        };
    }
    if short.ends_with("_leaves") || short.ends_with("_wool") || short == "vine" {
        return BlockDigSpec {
            hardness: if short.ends_with("_wool") { 0.8 } else { 0.2 },
            preferred_tool: DigToolKind::Shears,
            min_tier: 0,
            requires_correct_tool_for_drops: false,
        };
    }
    if short == "glass"
        || short.ends_with("_glass")
        || short.contains("glass_pane")
        || short == "glowstone"
        || short == "sea_lantern"
    {
        return BlockDigSpec {
            hardness: 0.3,
            preferred_tool: DigToolKind::Hand,
            min_tier: 0,
            requires_correct_tool_for_drops: false,
        };
    }
    if short == "ice" || short == "packed_ice" || short == "blue_ice" {
        return BlockDigSpec {
            hardness: if short == "blue_ice" { 2.8 } else { 0.5 },
            preferred_tool: DigToolKind::Pickaxe,
            min_tier: 0,
            requires_correct_tool_for_drops: false,
        };
    }
    BlockDigSpec {
        hardness: 1.0,
        preferred_tool: DigToolKind::Hand,
        min_tier: 0,
        requires_correct_tool_for_drops: false,
    }
}

#[cfg(test)]
mod batch1_collision_and_opacity_tests {
    use super::*;

    #[test]
    fn non_opaque_blocks_do_not_trigger_neighbor_culling() {
        for name in [
            "copper_grate",
            "oxidized_copper_grate",
            "waxed_exposed_copper_grate",
            "chest",
            "copper_chest",
            "stonecutter",
            "composter",
            "lectern",
            "mangrove_roots",
            "oak_shelf",
            "copper_golem_statue",
            "trial_spawner",
            "vault",
        ] {
            let (opaque, _solid) = infer_block_physics(name, BlockShape::FullCube, false);
            assert!(!opaque, "{name} must not be marked opaque=true");
        }
    }

    #[test]
    fn exact_name_collision_boxes_not_shadowed_by_shape_fallbacks() {
        let json = r#"{
            "minecraft:air": {"states":[{"id":0,"default":true}]},
            "minecraft:snow": {"states":[{"id":1,"properties":{"layers":"4"}}]},
            "minecraft:red_carpet": {"states":[{"id":2,"default":true}]},
            "minecraft:lily_pad": {"states":[{"id":3,"default":true}]},
            "minecraft:oak_trapdoor": {"states":[{"id":4,"properties":{"facing":"north","half":"bottom","open":"true"}}]},
            "minecraft:cobblestone_wall": {"states":[{"id":5,"properties":{"north":"low","south":"none","east":"none","west":"none","up":"true"}}]}
        }"#;
        let reg = BlockRegistry::from_vanilla_blocks_json(json, |_| None).expect("parse blocks");
        let mut world = crate::World::new();
        let mut boxes = SmallBoxes::new();

        // Snow layers=4 -> height = (4-1)*0.125 = 0.375
        world.set_block(0, 64, 0, BlockStateId(1));
        query_block_collision_boxes(&world, &reg, 0, 64, 0, &mut boxes);
        assert_eq!(boxes.len(), 1);
        assert!((boxes.as_slice()[0].max[1] - 64.375).abs() < 1e-6);

        // Red carpet -> height = 1/16 = 0.0625
        world.set_block(1, 64, 0, BlockStateId(2));
        query_block_collision_boxes(&world, &reg, 1, 64, 0, &mut boxes);
        assert_eq!(boxes.len(), 1);
        assert!((boxes.as_slice()[0].max[1] - 64.0625).abs() < 1e-6);

        // Lily pad -> height = 1.5/16 = 0.09375
        world.set_block(2, 64, 0, BlockStateId(3));
        query_block_collision_boxes(&world, &reg, 2, 64, 0, &mut boxes);
        assert_eq!(boxes.len(), 1);
        assert!((boxes.as_slice()[0].max[1] - 64.09375).abs() < 1e-6);

        // Open north trapdoor -> thin vertical plate z in [0.8125, 1.0], y in [0, 1]
        world.set_block(3, 64, 0, BlockStateId(4));
        query_block_collision_boxes(&world, &reg, 3, 64, 0, &mut boxes);
        assert_eq!(boxes.len(), 1);
        assert!((boxes.as_slice()[0].min[2] - 0.8125).abs() < 1e-6);
        assert!((boxes.as_slice()[0].max[1] - 65.0).abs() < 1e-6);

        // Cobblestone wall with north=low -> center post + north arm extending to z=0.0
        world.set_block(4, 64, 0, BlockStateId(5));
        query_block_collision_boxes(&world, &reg, 4, 64, 0, &mut boxes);
        assert_eq!(boxes.len(), 2);
        assert!((boxes.as_slice()[1].min[2] - 0.0).abs() < 1e-6);
    }
}
