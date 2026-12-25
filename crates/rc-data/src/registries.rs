//! Static default fallback registries for Minecraft Java Edition `26.4.1` (Protocol 779).
//!
//! Used by the pure-Rust frontend when offline or when a server negotiates KnownPacks
//! without sending per-entry NBT overrides during Configuration `RegistryData (0x07)`.

/// Default `minecraft:worldgen/biome` fallback specification (`0xRRGGBB` sRGB integers).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DefaultBiomeSpec {
    pub id: &'static str,
    pub sky_color: u32,
    pub fog_color: u32,
    pub water_color: u32,
    pub water_fog_color: u32,
    pub foliage_color: Option<u32>,
    pub grass_color: Option<u32>,
    pub has_precipitation: bool,
    pub temperature: f32,
}

/// Default `minecraft:dimension_type` fallback specification.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DefaultDimensionTypeSpec {
    pub id: &'static str,
    pub min_y: i32,
    pub height: i32,
    pub has_skylight: bool,
    pub has_ceiling: bool,
    pub coordinate_scale: f64,
    pub ambient_light: f32,
}

/// Default `minecraft:enchantment` fallback specification.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct DefaultEnchantmentSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub max_level: i32,
    pub weight: i32,
    pub anvil_cost: i32,
}

/// Default `minecraft:damage_type` fallback specification.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DefaultDamageTypeSpec {
    pub id: &'static str,
    pub message_id: &'static str,
    pub exhaustion: f32,
    pub scaling: &'static str,
    pub effects: Option<&'static str>,
    pub death_message_type: Option<&'static str>,
}

/// Official `26.4.1` vanilla biome atmosphere defaults.
pub const DEFAULT_BIOMES: &[DefaultBiomeSpec] = &[
    DefaultBiomeSpec {
        id: "minecraft:plains",
        sky_color: 0x78A7FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.8,
    },
    DefaultBiomeSpec {
        id: "minecraft:sunflower_plains",
        sky_color: 0x78A7FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.8,
    },
    DefaultBiomeSpec {
        id: "minecraft:forest",
        sky_color: 0x79A6FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.7,
    },
    DefaultBiomeSpec {
        id: "minecraft:birch_forest",
        sky_color: 0x7AA5FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.6,
    },
    DefaultBiomeSpec {
        id: "minecraft:dark_forest",
        sky_color: 0x79A6FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: Some(0x507A32),
        has_precipitation: true,
        temperature: 0.7,
    },
    DefaultBiomeSpec {
        id: "minecraft:pale_garden",
        sky_color: 0xB9C4CE,
        fog_color: 0x817770,
        water_color: 0x76889D,
        water_fog_color: 0x556980,
        foliage_color: Some(0x878D76),
        grass_color: Some(0x778272),
        has_precipitation: true,
        temperature: 0.7,
    },
    DefaultBiomeSpec {
        id: "minecraft:cherry_grove",
        sky_color: 0x7BA4FF,
        fog_color: 0xC0D8FF,
        water_color: 0x5DB7EF,
        water_fog_color: 0x5DB7EF,
        foliage_color: Some(0xB6DB61),
        grass_color: Some(0xB6DB61),
        has_precipitation: true,
        temperature: 0.5,
    },
    DefaultBiomeSpec {
        id: "minecraft:desert",
        sky_color: 0x6EB1FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: false,
        temperature: 2.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:badlands",
        sky_color: 0x6EB1FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: Some(0x9E814D),
        grass_color: Some(0x90814D),
        has_precipitation: false,
        temperature: 2.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:savanna",
        sky_color: 0x6EB1FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: false,
        temperature: 2.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:jungle",
        sky_color: 0x77A8FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.95,
    },
    DefaultBiomeSpec {
        id: "minecraft:swamp",
        sky_color: 0x78A7FF,
        fog_color: 0xC0D8FF,
        water_color: 0x617B64,
        water_fog_color: 0x232317,
        foliage_color: Some(0x6A7039),
        grass_color: Some(0x6A7039),
        has_precipitation: true,
        temperature: 0.8,
    },
    DefaultBiomeSpec {
        id: "minecraft:mangrove_swamp",
        sky_color: 0x78A7FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3A7A6A,
        water_fog_color: 0x4D7A60,
        foliage_color: Some(0x8DB127),
        grass_color: Some(0x6A7039),
        has_precipitation: true,
        temperature: 0.8,
    },
    DefaultBiomeSpec {
        id: "minecraft:taiga",
        sky_color: 0x7DA3FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.25,
    },
    DefaultBiomeSpec {
        id: "minecraft:snowy_taiga",
        sky_color: 0x839EFF,
        fog_color: 0xC0D8FF,
        water_color: 0x3D57D6,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: -0.5,
    },
    DefaultBiomeSpec {
        id: "minecraft:snowy_plains",
        sky_color: 0x80A0FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:ocean",
        sky_color: 0x7BA4FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.5,
    },
    DefaultBiomeSpec {
        id: "minecraft:deep_ocean",
        sky_color: 0x7BA4FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.5,
    },
    DefaultBiomeSpec {
        id: "minecraft:warm_ocean",
        sky_color: 0x7BA4FF,
        fog_color: 0xC0D8FF,
        water_color: 0x43D5EE,
        water_fog_color: 0x041F33,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.5,
    },
    DefaultBiomeSpec {
        id: "minecraft:frozen_ocean",
        sky_color: 0x80A0FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3938C9,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:river",
        sky_color: 0x7BA4FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.5,
    },
    DefaultBiomeSpec {
        id: "minecraft:meadow",
        sky_color: 0x7BA4FF,
        fog_color: 0xC0D8FF,
        water_color: 0x0E4ECF,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.5,
    },
    DefaultBiomeSpec {
        id: "minecraft:deep_dark",
        sky_color: 0x78A7FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.8,
    },
    DefaultBiomeSpec {
        id: "minecraft:lush_caves",
        sky_color: 0x7BA4FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.5,
    },
    DefaultBiomeSpec {
        id: "minecraft:dripstone_caves",
        sky_color: 0x78A7FF,
        fog_color: 0xC0D8FF,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: true,
        temperature: 0.8,
    },
    DefaultBiomeSpec {
        id: "minecraft:nether_wastes",
        sky_color: 0x6EB1FF,
        fog_color: 0x330808,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: false,
        temperature: 2.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:crimson_forest",
        sky_color: 0x6EB1FF,
        fog_color: 0x330303,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: false,
        temperature: 2.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:warped_forest",
        sky_color: 0x6EB1FF,
        fog_color: 0x1A051A,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: false,
        temperature: 2.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:soul_sand_valley",
        sky_color: 0x6EB1FF,
        fog_color: 0x1B4745,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: false,
        temperature: 2.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:basalt_deltas",
        sky_color: 0x6EB1FF,
        fog_color: 0x685F70,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: false,
        temperature: 2.0,
    },
    DefaultBiomeSpec {
        id: "minecraft:the_end",
        sky_color: 0x000000,
        fog_color: 0xA080A0,
        water_color: 0x3F76E4,
        water_fog_color: 0x050533,
        foliage_color: None,
        grass_color: None,
        has_precipitation: false,
        temperature: 0.5,
    },
];

/// Official `26.4.1` vanilla dimension type defaults.
pub const DEFAULT_DIMENSION_TYPES: &[DefaultDimensionTypeSpec] = &[
    DefaultDimensionTypeSpec {
        id: "minecraft:overworld",
        min_y: -64,
        height: 384,
        has_skylight: true,
        has_ceiling: false,
        coordinate_scale: 1.0,
        ambient_light: 0.0,
    },
    DefaultDimensionTypeSpec {
        id: "minecraft:overworld_caves",
        min_y: -64,
        height: 384,
        has_skylight: true,
        has_ceiling: true,
        coordinate_scale: 1.0,
        ambient_light: 0.0,
    },
    DefaultDimensionTypeSpec {
        id: "minecraft:the_nether",
        min_y: 0,
        height: 256,
        has_skylight: false,
        has_ceiling: true,
        coordinate_scale: 8.0,
        ambient_light: 0.1,
    },
    DefaultDimensionTypeSpec {
        id: "minecraft:the_end",
        min_y: 0,
        height: 256,
        has_skylight: false,
        has_ceiling: false,
        coordinate_scale: 1.0,
        ambient_light: 0.0,
    },
];

/// Official `26.4.1` vanilla enchantment defaults (ordered canonically).
pub const DEFAULT_ENCHANTMENTS: &[DefaultEnchantmentSpec] = &[
    DefaultEnchantmentSpec {
        id: "minecraft:protection",
        display_name: "Protection",
        max_level: 4,
        weight: 10,
        anvil_cost: 1,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:fire_protection",
        display_name: "Fire Protection",
        max_level: 4,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:feather_falling",
        display_name: "Feather Falling",
        max_level: 4,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:blast_protection",
        display_name: "Blast Protection",
        max_level: 4,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:projectile_protection",
        display_name: "Projectile Protection",
        max_level: 4,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:respiration",
        display_name: "Respiration",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:aqua_affinity",
        display_name: "Aqua Affinity",
        max_level: 1,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:thorns",
        display_name: "Thorns",
        max_level: 3,
        weight: 1,
        anvil_cost: 8,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:depth_strider",
        display_name: "Depth Strider",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:frost_walker",
        display_name: "Frost Walker",
        max_level: 2,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:binding_curse",
        display_name: "Curse of Binding",
        max_level: 1,
        weight: 1,
        anvil_cost: 8,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:soul_speed",
        display_name: "Soul Speed",
        max_level: 3,
        weight: 1,
        anvil_cost: 8,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:swift_sneak",
        display_name: "Swift Sneak",
        max_level: 3,
        weight: 1,
        anvil_cost: 8,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:sharpness",
        display_name: "Sharpness",
        max_level: 5,
        weight: 10,
        anvil_cost: 1,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:smite",
        display_name: "Smite",
        max_level: 5,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:bane_of_arthropods",
        display_name: "Bane of Arthropods",
        max_level: 5,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:knockback",
        display_name: "Knockback",
        max_level: 2,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:fire_aspect",
        display_name: "Fire Aspect",
        max_level: 2,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:looting",
        display_name: "Looting",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:sweeping_edge",
        display_name: "Sweeping Edge",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:efficiency",
        display_name: "Efficiency",
        max_level: 5,
        weight: 10,
        anvil_cost: 1,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:silk_touch",
        display_name: "Silk Touch",
        max_level: 1,
        weight: 1,
        anvil_cost: 8,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:unbreaking",
        display_name: "Unbreaking",
        max_level: 3,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:fortune",
        display_name: "Fortune",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:power",
        display_name: "Power",
        max_level: 5,
        weight: 10,
        anvil_cost: 1,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:punch",
        display_name: "Punch",
        max_level: 2,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:flame",
        display_name: "Flame",
        max_level: 1,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:infinity",
        display_name: "Infinity",
        max_level: 1,
        weight: 1,
        anvil_cost: 8,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:luck_of_the_sea",
        display_name: "Luck of the Sea",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:lure",
        display_name: "Lure",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:loyalty",
        display_name: "Loyalty",
        max_level: 3,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:impaling",
        display_name: "Impaling",
        max_level: 5,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:riptide",
        display_name: "Riptide",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:channeling",
        display_name: "Channeling",
        max_level: 1,
        weight: 1,
        anvil_cost: 8,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:multishot",
        display_name: "Multishot",
        max_level: 1,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:quick_charge",
        display_name: "Quick Charge",
        max_level: 3,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:piercing",
        display_name: "Piercing",
        max_level: 4,
        weight: 10,
        anvil_cost: 1,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:density",
        display_name: "Density",
        max_level: 5,
        weight: 5,
        anvil_cost: 2,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:breach",
        display_name: "Breach",
        max_level: 4,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:wind_burst",
        display_name: "Wind Burst",
        max_level: 3,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:mending",
        display_name: "Mending",
        max_level: 1,
        weight: 2,
        anvil_cost: 4,
    },
    DefaultEnchantmentSpec {
        id: "minecraft:vanishing_curse",
        display_name: "Curse of Vanishing",
        max_level: 1,
        weight: 1,
        anvil_cost: 8,
    },
];

/// Official `26.4.1` vanilla damage type defaults.
pub const DEFAULT_DAMAGE_TYPES: &[DefaultDamageTypeSpec] = &[
    DefaultDamageTypeSpec {
        id: "minecraft:in_fire",
        message_id: "inFire",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: Some("burning"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:campfire",
        message_id: "inFire",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: Some("burning"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:lightning_bolt",
        message_id: "lightningBolt",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:on_fire",
        message_id: "onFire",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: Some("burning"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:lava",
        message_id: "lava",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: Some("burning"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:hot_floor",
        message_id: "hotFloor",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: Some("burning"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:in_wall",
        message_id: "inWall",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:cramming",
        message_id: "cramming",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:drown",
        message_id: "drown",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: Some("drowning"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:starve",
        message_id: "starve",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:cactus",
        message_id: "cactus",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:fall",
        message_id: "fall",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: Some("fall_variants"),
    },
    DefaultDamageTypeSpec {
        id: "minecraft:ender_pearl",
        message_id: "fall",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: Some("fall_variants"),
    },
    DefaultDamageTypeSpec {
        id: "minecraft:fly_into_wall",
        message_id: "flyIntoWall",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:out_of_world",
        message_id: "outOfWorld",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:generic",
        message_id: "generic",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:magic",
        message_id: "magic",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:wither",
        message_id: "wither",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:dragon_breath",
        message_id: "dragonBreath",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:dry_out",
        message_id: "dryout",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:sweet_berry_bush",
        message_id: "sweetBerryBush",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: Some("poking"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:freeze",
        message_id: "freeze",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: Some("freezing"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:stalagmite",
        message_id: "stalagmite",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:falling_block",
        message_id: "fallingBlock",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:falling_anvil",
        message_id: "anvil",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:falling_stalactite",
        message_id: "fallingStalactite",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:sting",
        message_id: "sting",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:mob_attack",
        message_id: "mob",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:mob_attack_no_aggro",
        message_id: "mob",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:player_attack",
        message_id: "player",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:arrow",
        message_id: "arrow",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:trident",
        message_id: "trident",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:mob_projectile",
        message_id: "mob",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:spit",
        message_id: "mob",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:wind_charge",
        message_id: "mob",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:fireworks",
        message_id: "fireworks",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:fireball",
        message_id: "fireball",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: Some("burning"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:unattributed_fireball",
        message_id: "onFire",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: Some("burning"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:wither_skull",
        message_id: "witherSkull",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:thrown",
        message_id: "thrown",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:indirect_magic",
        message_id: "indirectMagic",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:thorns",
        message_id: "thorns",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: Some("thorns"),
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:explosion",
        message_id: "explosion",
        exhaustion: 0.1,
        scaling: "always",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:player_explosion",
        message_id: "explosion.player",
        exhaustion: 0.1,
        scaling: "always",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:sonic_boom",
        message_id: "sonic_boom",
        exhaustion: 0.0,
        scaling: "always",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:bad_respawn_point",
        message_id: "badRespawnPoint",
        exhaustion: 0.1,
        scaling: "always",
        effects: None,
        death_message_type: Some("intentional_game_design"),
    },
    DefaultDamageTypeSpec {
        id: "minecraft:outside_border",
        message_id: "outsideBorder",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:generic_kill",
        message_id: "genericKill",
        exhaustion: 0.0,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
    DefaultDamageTypeSpec {
        id: "minecraft:mace_smash",
        message_id: "mace_smash",
        exhaustion: 0.1,
        scaling: "when_caused_by_living_non_player",
        effects: None,
        death_message_type: None,
    },
];

#[inline]
fn matches_resource_id(canonical: &str, query: &str) -> bool {
    let q = query.trim();
    if q.contains(':') {
        canonical == q
    } else {
        canonical.strip_prefix("minecraft:") == Some(q)
    }
}

/// Look up a `26.4.1` default biome fallback by identifier (with or without `minecraft:` prefix).
pub fn lookup_default_biome(id: &str) -> Option<&'static DefaultBiomeSpec> {
    DEFAULT_BIOMES
        .iter()
        .find(|spec| matches_resource_id(spec.id, id))
}

/// Look up a `26.4.1` default dimension type fallback by identifier (with or without `minecraft:` prefix).
pub fn lookup_default_dimension_type(id: &str) -> Option<&'static DefaultDimensionTypeSpec> {
    DEFAULT_DIMENSION_TYPES
        .iter()
        .find(|spec| matches_resource_id(spec.id, id))
}

/// Look up a `26.4.1` default enchantment fallback by identifier (with or without `minecraft:` prefix).
pub fn lookup_default_enchantment(id: &str) -> Option<&'static DefaultEnchantmentSpec> {
    DEFAULT_ENCHANTMENTS
        .iter()
        .find(|spec| matches_resource_id(spec.id, id))
}

/// Look up a `26.4.1` default enchantment fallback by zero-based table index.
pub fn lookup_default_enchantment_by_index(
    index: usize,
) -> Option<&'static DefaultEnchantmentSpec> {
    DEFAULT_ENCHANTMENTS.get(index)
}

/// Look up a `26.4.1` default damage type fallback by identifier (with or without `minecraft:` prefix).
pub fn lookup_default_damage_type(id: &str) -> Option<&'static DefaultDamageTypeSpec> {
    DEFAULT_DAMAGE_TYPES
        .iter()
        .find(|spec| matches_resource_id(spec.id, id))
}

/// Look up a `26.4.1` default damage type fallback by zero-based table index.
pub fn lookup_default_damage_type_by_index(index: usize) -> Option<&'static DefaultDamageTypeSpec> {
    DEFAULT_DAMAGE_TYPES.get(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn default_registry_tables_have_unique_ids_and_valid_ranges() {
        let mut biome_ids = HashSet::new();
        for b in DEFAULT_BIOMES {
            assert!(biome_ids.insert(b.id), "duplicate biome {}", b.id);
            assert!(b.temperature.is_finite());
        }
        let mut dim_ids = HashSet::new();
        for d in DEFAULT_DIMENSION_TYPES {
            assert!(dim_ids.insert(d.id), "duplicate dimension_type {}", d.id);
            assert!(d.height >= 16 && d.height % 16 == 0);
            assert!(d.coordinate_scale > 0.0);
            assert!((0.0..=1.0).contains(&d.ambient_light));
        }
        let mut ench_ids = HashSet::new();
        for e in DEFAULT_ENCHANTMENTS {
            assert!(ench_ids.insert(e.id), "duplicate enchantment {}", e.id);
            assert!(e.max_level >= 1);
            assert!(e.weight >= 1);
        }
        let mut dmg_ids = HashSet::new();
        for d in DEFAULT_DAMAGE_TYPES {
            assert!(dmg_ids.insert(d.id), "duplicate damage_type {}", d.id);
            assert!(!d.message_id.is_empty());
            assert!(d.exhaustion >= 0.0);
        }
    }

    #[test]
    fn prefix_agnostic_fallback_lookups_work() {
        let pale = lookup_default_biome("pale_garden").expect("pale_garden");
        assert_eq!(pale.sky_color, 0xB9C4CE);
        assert_eq!(pale.water_fog_color, 0x556980);
        assert_eq!(lookup_default_biome("minecraft:pale_garden"), Some(pale));

        let nether = lookup_default_dimension_type("the_nether").expect("nether");
        assert_eq!(nether.min_y, 0);
        assert_eq!(nether.height, 256);
        assert!((nether.coordinate_scale - 8.0).abs() < 1e-9);

        let density = lookup_default_enchantment("density").expect("density");
        assert_eq!(density.max_level, 5);
        assert!(lookup_default_enchantment_by_index(0).is_some());

        let mace = lookup_default_damage_type("mace_smash").expect("mace_smash");
        assert_eq!(mace.message_id, "mace_smash");
        assert!(lookup_default_damage_type_by_index(0).is_some());
    }
}
