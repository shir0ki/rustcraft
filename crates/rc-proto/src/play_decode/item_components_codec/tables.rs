//! Version-specific fallback lookup tables for Java 26.4.1 (protocol 779) item components:
//! enchantments, potions, armor trim materials/patterns, and banner patterns.
//!
//! Used only when dynamic registry synchronization (`RegistrySync`) does not provide a
//! server-authoritative entry; isolated here so future Minecraft version bumps only update
//! one table file.

pub(super) fn vanilla_enchantment_id(network_id: i32) -> String {
    match network_id {
        0 => "minecraft:protection".to_owned(),
        1 => "minecraft:fire_protection".to_owned(),
        2 => "minecraft:feather_falling".to_owned(),
        3 => "minecraft:blast_protection".to_owned(),
        4 => "minecraft:projectile_protection".to_owned(),
        5 => "minecraft:respiration".to_owned(),
        6 => "minecraft:aqua_affinity".to_owned(),
        7 => "minecraft:thorns".to_owned(),
        8 => "minecraft:depth_strider".to_owned(),
        9 => "minecraft:frost_walker".to_owned(),
        10 => "minecraft:binding_curse".to_owned(),
        11 => "minecraft:soul_speed".to_owned(),
        12 => "minecraft:swift_sneak".to_owned(),
        13 => "minecraft:sharpness".to_owned(),
        14 => "minecraft:smite".to_owned(),
        15 => "minecraft:bane_of_arthropods".to_owned(),
        16 => "minecraft:knockback".to_owned(),
        17 => "minecraft:fire_aspect".to_owned(),
        18 => "minecraft:looting".to_owned(),
        19 => "minecraft:sweeping_edge".to_owned(),
        20 => "minecraft:efficiency".to_owned(),
        21 => "minecraft:silk_touch".to_owned(),
        22 => "minecraft:unbreaking".to_owned(),
        23 => "minecraft:fortune".to_owned(),
        24 => "minecraft:power".to_owned(),
        25 => "minecraft:punch".to_owned(),
        26 => "minecraft:flame".to_owned(),
        27 => "minecraft:infinity".to_owned(),
        28 => "minecraft:luck_of_the_sea".to_owned(),
        29 => "minecraft:lure".to_owned(),
        30 => "minecraft:loyalty".to_owned(),
        31 => "minecraft:impaling".to_owned(),
        32 => "minecraft:riptide".to_owned(),
        33 => "minecraft:channeling".to_owned(),
        34 => "minecraft:multishot".to_owned(),
        35 => "minecraft:quick_charge".to_owned(),
        36 => "minecraft:piercing".to_owned(),
        37 => "minecraft:density".to_owned(),
        38 => "minecraft:breach".to_owned(),
        39 => "minecraft:wind_burst".to_owned(),
        40 => "minecraft:mending".to_owned(),
        41 => "minecraft:vanishing_curse".to_owned(),
        other => format!("minecraft:enchantment_{other}"),
    }
}

pub(super) fn vanilla_potion_info(potion_id: i32) -> (&'static str, u32) {
    match potion_id {
        0 => ("Water Bottle", 0x385DC6),
        1 => ("Mundane Potion", 0x385DC6),
        2 => ("Thick Potion", 0x385DC6),
        3 => ("Awkward Potion", 0x385DC6),
        4 | 5 => ("Night Vision", 0xC2FF66),
        6 | 7 => ("Invisibility", 0xF6F6F6),
        8..=10 => ("Leaping", 0xFDFF84),
        11 | 12 => ("Fire Resistance", 0xFF9900),
        13..=15 => ("Swiftness", 0x33EBFF),
        16..=18 => ("Slowness", 0x8BAFE0),
        19..=21 => ("Turtle Master", 0x8B5A2B),
        22 | 23 => ("Water Breathing", 0x98DAC0),
        24 | 25 => ("Healing", 0xF82423),
        26 | 27 => ("Harming", 0xA9656A),
        28..=30 => ("Poison", 0x87A363),
        31..=33 => ("Regeneration", 0xCD5CAB),
        34..=36 => ("Strength", 0xFFC700),
        37 | 38 => ("Weakness", 0x484D48),
        39 => ("Luck", 0x59C106),
        40 => ("Slow Falling", 0xF3CFB9),
        41 => ("Wind Charged", 0xBDC9FF),
        42 => ("Weaving", 0x78695A),
        43 => ("Oozing", 0x99FFA3),
        44 => ("Infested", 0x8C9B8C),
        _ => ("Potion", 0x385DC6),
    }
}

pub(super) fn trim_material_color_from_name(name: &str) -> [u8; 3] {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "quartz" => [0xE3, 0xD4, 0xC4],
        "iron" => [0xEC, 0xEC, 0xEC],
        "netherite" => [0x62, 0x58, 0x59],
        "redstone" => [0x97, 0x16, 0x07],
        "copper" => [0xB4, 0x68, 0x4D],
        "gold" => [0xDE, 0xB1, 0x2D],
        "emerald" => [0x11, 0xA0, 0x36],
        "diamond" => [0x6E, 0xEC, 0xD2],
        "lapis" => [0x41, 0x6E, 0x97],
        "amethyst" => [0x9A, 0x5C, 0xC6],
        "resin" => [0xFC, 0x78, 0x12],
        _ => [0xAA, 0xAA, 0xAA],
    }
}

pub(super) fn potion_info_from_name(name: &str) -> (String, u32) {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let base = short
        .strip_prefix("long_")
        .or_else(|| short.strip_prefix("strong_"))
        .unwrap_or(short);
    match base {
        "water" => ("Water Bottle".to_owned(), 0x385DC6),
        "mundane" => ("Mundane Potion".to_owned(), 0x385DC6),
        "thick" => ("Thick Potion".to_owned(), 0x385DC6),
        "awkward" => ("Awkward Potion".to_owned(), 0x385DC6),
        "night_vision" => ("Night Vision".to_owned(), 0xC2FF66),
        "invisibility" => ("Invisibility".to_owned(), 0xF6F6F6),
        "leaping" => ("Leaping".to_owned(), 0xFDFF84),
        "fire_resistance" => ("Fire Resistance".to_owned(), 0xFF9900),
        "swiftness" => ("Swiftness".to_owned(), 0x33EBFF),
        "slowness" => ("Slowness".to_owned(), 0x8BAFE0),
        "turtle_master" => ("Turtle Master".to_owned(), 0x8B5A2B),
        "water_breathing" => ("Water Breathing".to_owned(), 0x98DAC0),
        "healing" => ("Healing".to_owned(), 0xF82423),
        "harming" => ("Harming".to_owned(), 0xA9656A),
        "poison" => ("Poison".to_owned(), 0x87A363),
        "regeneration" => ("Regeneration".to_owned(), 0xCD5CAB),
        "strength" => ("Strength".to_owned(), 0xFFC700),
        "weakness" => ("Weakness".to_owned(), 0x484D48),
        "luck" => ("Luck".to_owned(), 0x59C106),
        "slow_falling" => ("Slow Falling".to_owned(), 0xF3CFB9),
        "wind_charged" => ("Wind Charged".to_owned(), 0xBDC9FF),
        "weaving" => ("Weaving".to_owned(), 0x78695A),
        "oozing" => ("Oozing".to_owned(), 0x99FFA3),
        "infested" => ("Infested".to_owned(), 0x8C9B8C),
        other => (other.replace('_', " "), 0x385DC6),
    }
}

pub(super) fn vanilla_trim_material(holder_id: i32) -> (&'static str, [u8; 3]) {
    match holder_id.saturating_sub(1) {
        0 => ("minecraft:quartz", [0xE3, 0xD4, 0xC4]),
        1 => ("minecraft:iron", [0xEC, 0xEC, 0xEC]),
        2 => ("minecraft:netherite", [0x62, 0x58, 0x59]),
        3 => ("minecraft:redstone", [0x97, 0x16, 0x07]),
        4 => ("minecraft:copper", [0xB4, 0x68, 0x4D]),
        5 => ("minecraft:gold", [0xDE, 0xB1, 0x2D]),
        6 => ("minecraft:emerald", [0x11, 0xA0, 0x36]),
        7 => ("minecraft:diamond", [0x6E, 0xEC, 0xD2]),
        8 => ("minecraft:lapis", [0x41, 0x6E, 0x97]),
        9 => ("minecraft:amethyst", [0x9A, 0x5C, 0xC6]),
        10 => ("minecraft:resin", [0xFC, 0x78, 0x12]),
        _ => ("minecraft:iron", [0xAA, 0xAA, 0xAA]),
    }
}

pub(super) fn vanilla_trim_pattern(holder_id: i32) -> &'static str {
    match holder_id.saturating_sub(1) {
        0 => "minecraft:sentry",
        1 => "minecraft:dune",
        2 => "minecraft:coast",
        3 => "minecraft:wild",
        4 => "minecraft:ward",
        5 => "minecraft:eye",
        6 => "minecraft:vex",
        7 => "minecraft:tide",
        8 => "minecraft:snout",
        9 => "minecraft:rib",
        10 => "minecraft:spire",
        11 => "minecraft:wayfinder",
        12 => "minecraft:shaper",
        13 => "minecraft:silence",
        14 => "minecraft:raiser",
        15 => "minecraft:host",
        16 => "minecraft:flow",
        17 => "minecraft:bolt",
        _ => "minecraft:sentry",
    }
}

pub(super) fn vanilla_banner_pattern(holder_id: i32) -> &'static str {
    match holder_id.saturating_sub(1) {
        0 => "minecraft:base",
        1 => "minecraft:square_bottom_left",
        2 => "minecraft:square_bottom_right",
        3 => "minecraft:square_top_left",
        4 => "minecraft:square_top_right",
        5 => "minecraft:stripe_bottom",
        6 => "minecraft:stripe_top",
        7 => "minecraft:stripe_left",
        8 => "minecraft:stripe_right",
        9 => "minecraft:stripe_center",
        10 => "minecraft:stripe_middle",
        11 => "minecraft:stripe_downright",
        12 => "minecraft:stripe_downleft",
        13 => "minecraft:small_stripes",
        14 => "minecraft:cross",
        15 => "minecraft:straight_cross",
        16 => "minecraft:triangle_bottom",
        17 => "minecraft:triangle_top",
        18 => "minecraft:triangles_bottom",
        19 => "minecraft:triangles_top",
        20 => "minecraft:diagonal_left",
        21 => "minecraft:diagonal_up_right",
        22 => "minecraft:diagonal_up_left",
        23 => "minecraft:diagonal_right",
        24 => "minecraft:circle",
        25 => "minecraft:rhombus",
        26 => "minecraft:half_vertical",
        27 => "minecraft:half_horizontal",
        28 => "minecraft:half_vertical_right",
        29 => "minecraft:half_horizontal_bottom",
        30 => "minecraft:border",
        31 => "minecraft:curly_border",
        32 => "minecraft:gradient",
        33 => "minecraft:gradient_up",
        34 => "minecraft:bricks",
        35 => "minecraft:globe",
        36 => "minecraft:creeper",
        37 => "minecraft:skull",
        38 => "minecraft:flower",
        39 => "minecraft:mojang",
        40 => "minecraft:piglin",
        41 => "minecraft:flow",
        42 => "minecraft:guster",
        _ => "minecraft:base",
    }
}
