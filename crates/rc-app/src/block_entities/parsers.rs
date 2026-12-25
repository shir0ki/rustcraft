//! Block-entity blockstate parsers, variants, dye/wood palettes, and beacon formulas.

/// Chest visual texture family matching `textures/entity/chest/*.png`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum ChestVariant {
    #[default]
    Normal,
    Trapped,
    Ender,
    Christmas,
    Copper,
}

/// Vanilla chest connection half from `BlockState` property `type={single,left,right}`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum ChestJoin {
    #[default]
    Single,
    Left,
    Right,
}

impl ChestVariant {
    /// Ordered candidate keys in `EntityTextureAtlas` for this chest variant & join half.
    #[inline]
    pub fn atlas_keys(self, join: ChestJoin) -> &'static [&'static str] {
        match (self, join) {
            (Self::Normal, ChestJoin::Single) => &["entity/chest/normal"],
            (Self::Normal, ChestJoin::Left) => &["entity/chest/normal_left", "entity/chest/normal"],
            (Self::Normal, ChestJoin::Right) => {
                &["entity/chest/normal_right", "entity/chest/normal"]
            }
            (Self::Trapped, ChestJoin::Single) => &["entity/chest/trapped", "entity/chest/normal"],
            (Self::Trapped, ChestJoin::Left) => &[
                "entity/chest/trapped_left",
                "entity/chest/normal_left",
                "entity/chest/trapped",
                "entity/chest/normal",
            ],
            (Self::Trapped, ChestJoin::Right) => &[
                "entity/chest/trapped_right",
                "entity/chest/normal_right",
                "entity/chest/trapped",
                "entity/chest/normal",
            ],
            (Self::Ender, _) => &["entity/chest/ender", "entity/chest/normal"],
            (Self::Christmas, ChestJoin::Single) => {
                &["entity/chest/christmas", "entity/chest/normal"]
            }
            (Self::Christmas, ChestJoin::Left) => &[
                "entity/chest/christmas_left",
                "entity/chest/christmas",
                "entity/chest/normal_left",
            ],
            (Self::Christmas, ChestJoin::Right) => &[
                "entity/chest/christmas_right",
                "entity/chest/christmas",
                "entity/chest/normal_right",
            ],
            (Self::Copper, ChestJoin::Single) => &["entity/chest/copper", "entity/chest/normal"],
            (Self::Copper, ChestJoin::Left) => &[
                "entity/chest/copper_left",
                "entity/chest/copper",
                "entity/chest/normal_left",
            ],
            (Self::Copper, ChestJoin::Right) => &[
                "entity/chest/copper_right",
                "entity/chest/copper",
                "entity/chest/normal_right",
            ],
        }
    }

    /// Infer [`ChestVariant`] from a block identifier (`"minecraft:chest"`, `"trapped_chest"`, etc.).
    #[inline]
    pub fn from_block_name(name: &str) -> Option<Self> {
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        match short {
            "chest" => Some(Self::Normal),
            "trapped_chest" => Some(Self::Trapped),
            "ender_chest" => Some(Self::Ender),
            s if s.contains("copper") && s.ends_with("_chest") => Some(Self::Copper),
            _ => None,
        }
    }
}

impl ChestJoin {
    #[inline]
    pub fn from_type_str(s: &str) -> Self {
        match s.trim() {
            "left" => Self::Left,
            "right" => Self::Right,
            _ => Self::Single,
        }
    }

    #[inline]
    pub fn to_mesh_kind(self, variant: ChestVariant) -> rc_mesh::ChestKind {
        match (self, variant) {
            (Self::Left, _) => rc_mesh::ChestKind::DoubleLeft,
            (Self::Right, _) => rc_mesh::ChestKind::DoubleRight,
            (Self::Single, ChestVariant::Ender) => rc_mesh::ChestKind::Ender,
            (Self::Single, ChestVariant::Copper) => rc_mesh::ChestKind::Copper,
            (Self::Single, _) => rc_mesh::ChestKind::Single,
        }
    }
}

/// Parse Vanilla chest `BlockProps` (`facing` + `type={single,left,right}` + block variant).
pub fn parse_chest_blockstate(
    props: &rc_world::BlockProps,
) -> Option<(ChestVariant, ChestJoin, rc_mesh::BlockFacing)> {
    let variant = ChestVariant::from_block_name(&props.name)?;
    let mut facing = rc_mesh::BlockFacing::from_props_bits(props.facing);
    let mut join = ChestJoin::Single;
    if let Some(state_str) = props.state_properties.as_deref() {
        for pair in state_str.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                match k.trim() {
                    "facing" => {
                        if let Some(f) = rc_mesh::BlockFacing::from_name(v) {
                            facing = f;
                        }
                    }
                    "type" => {
                        join = ChestJoin::from_type_str(v);
                    }
                    _ => {}
                }
            }
        }
    }
    if variant == ChestVariant::Ender {
        join = ChestJoin::Single;
    }
    Some((variant, join, facing))
}

/// W34: Mob head & player skull species for 16-angle floor / 4-way wall rendering.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum HeadKind {
    #[default]
    Skeleton,
    WitherSkeleton,
    Zombie,
    Creeper,
    Player,
    Piglin,
    Dragon,
}

impl HeadKind {
    pub fn from_block_name(short: &str) -> Option<(Self, bool)> {
        let (base, is_wall) = if let Some(p) = short.strip_suffix("_wall_head") {
            (p, true)
        } else if let Some(p) = short.strip_suffix("_wall_skull") {
            (p, true)
        } else if let Some(p) = short.strip_suffix("_head") {
            (p, false)
        } else {
            let p = short.strip_suffix("_skull")?;
            (p, false)
        };
        let kind = match base {
            "skeleton" => Self::Skeleton,
            "wither_skeleton" => Self::WitherSkeleton,
            "zombie" => Self::Zombie,
            "creeper" => Self::Creeper,
            "player" => Self::Player,
            "piglin" => Self::Piglin,
            "dragon" => Self::Dragon,
            _ => return None,
        };
        Some((kind, is_wall))
    }

    #[inline]
    pub fn atlas_keys(self) -> &'static [&'static str] {
        match self {
            Self::Skeleton => &["entity/skeleton/skeleton"],
            Self::WitherSkeleton => &["entity/skeleton/wither_skeleton"],
            Self::Zombie => &["entity/zombie/zombie"],
            Self::Creeper => &["entity/creeper/creeper"],
            Self::Player => &["entity/player/wide/steve", "entity/steve"],
            Self::Piglin => &["entity/piglin/piglin"],
            Self::Dragon => &["entity/enderdragon/dragon"],
        }
    }

    #[inline]
    pub fn fallback_rgb(self) -> [f32; 3] {
        match self {
            Self::Skeleton => [0.80, 0.80, 0.78],
            Self::WitherSkeleton => [0.22, 0.22, 0.24],
            Self::Zombie => [0.34, 0.56, 0.28],
            Self::Creeper => [0.28, 0.68, 0.24],
            Self::Player => [0.82, 0.62, 0.48],
            Self::Piglin => [0.84, 0.58, 0.46],
            Self::Dragon => [0.14, 0.12, 0.16],
        }
    }
}

/// Parse Vanilla Banner (`*_banner`, `*_wall_banner`) blockstate (`color`, `is_wall`, `yaw`).
pub fn parse_banner_blockstate(props: &rc_world::BlockProps) -> Option<([f32; 3], bool, f32)> {
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
    let (color_opt, is_wall) = if let Some(c) = DyeColor::from_block_prefix(short, "_wall_banner") {
        (Some(c), true)
    } else {
        let c = DyeColor::from_block_prefix(short, "_banner")?;
        (Some(c), false)
    };
    let color = color_opt.unwrap_or(DyeColor::White).fallback_rgb();
    let mut yaw = rc_mesh::BlockFacing::from_props_bits(props.facing).yaw_from_south_rad();
    if let Some(state_str) = props.state_properties.as_deref() {
        for pair in state_str.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                match k.trim() {
                    "rotation" => {
                        if let Ok(rot) = v.trim().parse::<u8>() {
                            yaw = -((rot & 0x0F) as f32) * (std::f32::consts::TAU / 16.0);
                        }
                    }
                    "facing" => {
                        if let Some(f) = rc_mesh::BlockFacing::from_name(v) {
                            yaw = f.yaw_from_south_rad();
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Some((color, is_wall, yaw))
}

/// Parse Mob Head / Player Skull (`*_head`, `*_wall_head`, `*_skull`, `*_wall_skull`) blockstate.
pub fn parse_head_blockstate(props: &rc_world::BlockProps) -> Option<(HeadKind, bool, f32)> {
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
    let (kind, is_wall) = HeadKind::from_block_name(short)?;
    let mut yaw = rc_mesh::BlockFacing::from_props_bits(props.facing).yaw_from_south_rad();
    if let Some(state_str) = props.state_properties.as_deref() {
        for pair in state_str.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                match k.trim() {
                    "rotation" => {
                        if let Ok(rot) = v.trim().parse::<u8>() {
                            yaw = -((rot & 0x0F) as f32) * (std::f32::consts::TAU / 16.0);
                        }
                    }
                    "facing" => {
                        if let Some(f) = rc_mesh::BlockFacing::from_name(v) {
                            yaw = f.yaw_from_south_rad();
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Some((kind, is_wall, yaw))
}

/// All 16 official Minecraft dye colors for Beds (`entity/bed/{color}`) and Shulker Boxes
/// (`entity/shulker/shulker_{color}`).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum DyeColor {
    White,
    Orange,
    Magenta,
    LightBlue,
    Yellow,
    Lime,
    Pink,
    Gray,
    LightGray,
    Cyan,
    Purple,
    Blue,
    Brown,
    Green,
    #[default]
    Red,
    Black,
}

impl DyeColor {
    /// Parse a color prefix from a block short name (e.g. `"light_blue_bed"` -> `LightBlue`).
    pub fn from_block_prefix(short: &str, suffix: &str) -> Option<Self> {
        let prefix = short.strip_suffix(suffix)?;
        match prefix {
            "white" => Some(Self::White),
            "orange" => Some(Self::Orange),
            "magenta" => Some(Self::Magenta),
            "light_blue" => Some(Self::LightBlue),
            "yellow" => Some(Self::Yellow),
            "lime" => Some(Self::Lime),
            "pink" => Some(Self::Pink),
            "gray" => Some(Self::Gray),
            "light_gray" => Some(Self::LightGray),
            "cyan" => Some(Self::Cyan),
            "purple" => Some(Self::Purple),
            "blue" => Some(Self::Blue),
            "brown" => Some(Self::Brown),
            "green" => Some(Self::Green),
            "red" => Some(Self::Red),
            "black" => Some(Self::Black),
            _ => None,
        }
    }

    #[inline]
    pub fn bed_atlas_key(self) -> &'static str {
        match self {
            Self::White => "entity/bed/white",
            Self::Orange => "entity/bed/orange",
            Self::Magenta => "entity/bed/magenta",
            Self::LightBlue => "entity/bed/light_blue",
            Self::Yellow => "entity/bed/yellow",
            Self::Lime => "entity/bed/lime",
            Self::Pink => "entity/bed/pink",
            Self::Gray => "entity/bed/gray",
            Self::LightGray => "entity/bed/light_gray",
            Self::Cyan => "entity/bed/cyan",
            Self::Purple => "entity/bed/purple",
            Self::Blue => "entity/bed/blue",
            Self::Brown => "entity/bed/brown",
            Self::Green => "entity/bed/green",
            Self::Red => "entity/bed/red",
            Self::Black => "entity/bed/black",
        }
    }

    #[inline]
    pub fn shulker_atlas_key(color: Option<Self>) -> &'static str {
        match color {
            None => "entity/shulker/shulker",
            Some(Self::White) => "entity/shulker/shulker_white",
            Some(Self::Orange) => "entity/shulker/shulker_orange",
            Some(Self::Magenta) => "entity/shulker/shulker_magenta",
            Some(Self::LightBlue) => "entity/shulker/shulker_light_blue",
            Some(Self::Yellow) => "entity/shulker/shulker_yellow",
            Some(Self::Lime) => "entity/shulker/shulker_lime",
            Some(Self::Pink) => "entity/shulker/shulker_pink",
            Some(Self::Gray) => "entity/shulker/shulker_gray",
            Some(Self::LightGray) => "entity/shulker/shulker_light_gray",
            Some(Self::Cyan) => "entity/shulker/shulker_cyan",
            Some(Self::Purple) => "entity/shulker/shulker_purple",
            Some(Self::Blue) => "entity/shulker/shulker_blue",
            Some(Self::Brown) => "entity/shulker/shulker_brown",
            Some(Self::Green) => "entity/shulker/shulker_green",
            Some(Self::Red) => "entity/shulker/shulker_red",
            Some(Self::Black) => "entity/shulker/shulker_black",
        }
    }

    #[inline]
    pub fn fallback_rgb(self) -> [f32; 3] {
        match self {
            Self::White => [0.93, 0.93, 0.93],
            Self::Orange => [0.92, 0.48, 0.14],
            Self::Magenta => [0.76, 0.28, 0.72],
            Self::LightBlue => [0.36, 0.68, 0.88],
            Self::Yellow => [0.96, 0.82, 0.20],
            Self::Lime => [0.46, 0.78, 0.18],
            Self::Pink => [0.94, 0.56, 0.68],
            Self::Gray => [0.32, 0.34, 0.36],
            Self::LightGray => [0.64, 0.64, 0.62],
            Self::Cyan => [0.14, 0.58, 0.62],
            Self::Purple => [0.54, 0.22, 0.72],
            Self::Blue => [0.22, 0.32, 0.72],
            Self::Brown => [0.48, 0.30, 0.18],
            Self::Green => [0.34, 0.50, 0.18],
            Self::Red => [0.72, 0.18, 0.18],
            Self::Black => [0.12, 0.12, 0.14],
        }
    }
}

/// Parse Vanilla 16-color Bed `BlockProps` (`facing`, `part={head,foot}`, color).
pub fn parse_bed_blockstate(
    props: &rc_world::BlockProps,
) -> Option<(DyeColor, rc_mesh::BedPart, rc_mesh::BlockFacing)> {
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
    if !rc_mesh::is_bed_block_entity_name(short) {
        return None;
    }
    let color = DyeColor::from_block_prefix(short, "_bed").unwrap_or(DyeColor::Red);
    let mut facing = rc_mesh::BlockFacing::from_props_bits(props.facing);
    let mut part = rc_mesh::BedPart::Head;
    if let Some(state_str) = props.state_properties.as_deref() {
        for pair in state_str.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                match k.trim() {
                    "facing" => {
                        if let Some(f) = rc_mesh::BlockFacing::from_name(v) {
                            facing = f;
                        }
                    }
                    "part" => part = rc_mesh::BedPart::from_name(v),
                    _ => {}
                }
            }
        }
    }
    Some((color, part, facing))
}

/// Parse Vanilla undyed & 16-color Shulker Box `BlockProps` (`facing={up..west}`, optional dye color).
pub fn parse_shulker_box_blockstate(
    props: &rc_world::BlockProps,
) -> Option<(Option<DyeColor>, rc_mesh::BlockFace6)> {
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
    if !rc_mesh::is_shulker_box_block_entity_name(short) {
        return None;
    }
    let color = DyeColor::from_block_prefix(short, "_shulker_box");
    let mut facing = rc_mesh::BlockFace6::Up;
    if let Some(state_str) = props.state_properties.as_deref() {
        for pair in state_str.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                if k.trim() == "facing" {
                    if let Some(f) = rc_mesh::BlockFace6::from_name(v) {
                        facing = f;
                    }
                }
            }
        }
    }
    Some((color, facing))
}

/// All 12 official Minecraft sign wood species (`oak` through `pale_oak`).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum WoodType {
    #[default]
    Oak,
    Spruce,
    Birch,
    Jungle,
    Acacia,
    DarkOak,
    Mangrove,
    Cherry,
    Bamboo,
    Crimson,
    Warped,
    PaleOak,
}

impl WoodType {
    pub fn from_prefix(prefix: &str) -> Option<Self> {
        match prefix {
            "oak" => Some(Self::Oak),
            "spruce" => Some(Self::Spruce),
            "birch" => Some(Self::Birch),
            "jungle" => Some(Self::Jungle),
            "acacia" => Some(Self::Acacia),
            "dark_oak" => Some(Self::DarkOak),
            "mangrove" => Some(Self::Mangrove),
            "cherry" => Some(Self::Cherry),
            "bamboo" => Some(Self::Bamboo),
            "crimson" => Some(Self::Crimson),
            "warped" => Some(Self::Warped),
            "pale_oak" => Some(Self::PaleOak),
            _ => None,
        }
    }

    #[inline]
    pub fn sign_atlas_key(self, is_hanging: bool) -> &'static str {
        if is_hanging {
            match self {
                Self::Oak => "entity/signs/hanging/oak",
                Self::Spruce => "entity/signs/hanging/spruce",
                Self::Birch => "entity/signs/hanging/birch",
                Self::Jungle => "entity/signs/hanging/jungle",
                Self::Acacia => "entity/signs/hanging/acacia",
                Self::DarkOak => "entity/signs/hanging/dark_oak",
                Self::Mangrove => "entity/signs/hanging/mangrove",
                Self::Cherry => "entity/signs/hanging/cherry",
                Self::Bamboo => "entity/signs/hanging/bamboo",
                Self::Crimson => "entity/signs/hanging/crimson",
                Self::Warped => "entity/signs/hanging/warped",
                Self::PaleOak => "entity/signs/hanging/pale_oak",
            }
        } else {
            match self {
                Self::Oak => "entity/signs/oak",
                Self::Spruce => "entity/signs/spruce",
                Self::Birch => "entity/signs/birch",
                Self::Jungle => "entity/signs/jungle",
                Self::Acacia => "entity/signs/acacia",
                Self::DarkOak => "entity/signs/dark_oak",
                Self::Mangrove => "entity/signs/mangrove",
                Self::Cherry => "entity/signs/cherry",
                Self::Bamboo => "entity/signs/bamboo",
                Self::Crimson => "entity/signs/crimson",
                Self::Warped => "entity/signs/warped",
                Self::PaleOak => "entity/signs/pale_oak",
            }
        }
    }

    #[inline]
    pub fn fallback_rgb(self) -> [f32; 3] {
        match self {
            Self::Oak => [0.66, 0.52, 0.30],
            Self::Spruce => [0.44, 0.32, 0.18],
            Self::Birch => [0.80, 0.74, 0.52],
            Self::Jungle => [0.64, 0.45, 0.32],
            Self::Acacia => [0.68, 0.36, 0.20],
            Self::DarkOak => [0.28, 0.18, 0.10],
            Self::Mangrove => [0.48, 0.20, 0.20],
            Self::Cherry => [0.88, 0.68, 0.68],
            Self::Bamboo => [0.78, 0.68, 0.30],
            Self::Crimson => [0.46, 0.20, 0.30],
            Self::Warped => [0.18, 0.44, 0.44],
            Self::PaleOak => [0.82, 0.80, 0.78],
        }
    }
}

/// Parse Vanilla sign ink dye color name into linear RGB for 3D sign text rendering.
pub fn sign_ink_rgb(color_name: &str) -> [f32; 3] {
    match color_name.trim().to_ascii_lowercase().as_str() {
        "white" => [0.98, 0.98, 0.98],
        "orange" => [0.98, 0.52, 0.14],
        "magenta" => [0.86, 0.32, 0.84],
        "light_blue" => [0.38, 0.76, 0.98],
        "yellow" => [0.98, 0.90, 0.22],
        "lime" => [0.50, 0.88, 0.20],
        "pink" => [0.98, 0.60, 0.74],
        "gray" => [0.38, 0.40, 0.42],
        "light_gray" | "silver" => [0.70, 0.70, 0.68],
        "cyan" => [0.16, 0.72, 0.76],
        "purple" => [0.64, 0.26, 0.88],
        "blue" => [0.28, 0.42, 0.92],
        "brown" => [0.52, 0.34, 0.20],
        "green" => [0.32, 0.62, 0.20],
        "red" => [0.86, 0.22, 0.20],
        _ => [0.06, 0.06, 0.06], // Vanilla default black ink
    }
}

/// Parse Vanilla sign `BlockProps` (`wood`, `SignKind`, 16-angle `rotation` or `facing`, `attached`).
pub fn parse_sign_blockstate(
    props: &rc_world::BlockProps,
) -> Option<(WoodType, rc_mesh::SignKind, f32)> {
    let short = props.name.strip_prefix("minecraft:").unwrap_or(&props.name);
    let (wood_prefix, base_kind) = if let Some(p) = short.strip_suffix("_wall_hanging_sign") {
        (p, rc_mesh::SignKind::WallHanging)
    } else if let Some(p) = short.strip_suffix("_hanging_sign") {
        (p, rc_mesh::SignKind::CeilingHanging)
    } else if let Some(p) = short.strip_suffix("_wall_sign") {
        (p, rc_mesh::SignKind::Wall)
    } else {
        let p = short.strip_suffix("_sign")?;
        (p, rc_mesh::SignKind::Standing)
    };
    let wood = WoodType::from_prefix(wood_prefix).unwrap_or(WoodType::Oak);
    let mut kind = base_kind;
    let mut yaw = rc_mesh::BlockFacing::from_props_bits(props.facing).yaw_from_south_rad();
    if let Some(state_str) = props.state_properties.as_deref() {
        for pair in state_str.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                match k.trim() {
                    "rotation" => {
                        if let Ok(rot) = v.trim().parse::<u8>() {
                            yaw = -((rot & 0x0F) as f32) * (std::f32::consts::TAU / 16.0);
                        }
                    }
                    "facing" => {
                        if let Some(f) = rc_mesh::BlockFacing::from_name(v) {
                            yaw = f.yaw_from_south_rad();
                        }
                    }
                    "attached"
                        if base_kind == rc_mesh::SignKind::CeilingHanging && v.trim() == "true" =>
                    {
                        kind = rc_mesh::SignKind::CeilingHangingV;
                    }
                    _ => {}
                }
            }
        }
    }
    Some((wood, kind, yaw))
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum FurnaceVariant {
    #[default]
    Furnace,
    BlastFurnace,
    Smoker,
}

impl FurnaceVariant {
    pub fn smelt_duration_secs(self) -> f32 {
        match self {
            Self::Furnace => 10.0,
            Self::BlastFurnace | Self::Smoker => 5.0,
        }
    }

    /// Vanilla recipe filtering: Blast Furnace accepts only ores/metals; Smoker accepts only foods.
    pub fn accepts_input(self, input_id: &str) -> bool {
        match self {
            Self::Furnace => rc_data::recipes::find_smelt_recipe(input_id).is_some(),
            Self::BlastFurnace => rc_data::recipes::is_blast_furnace_input(input_id),
            Self::Smoker => rc_data::recipes::is_smoker_input(input_id),
        }
    }
}

pub fn beacon_pyramid_level(mineral_blocks: u32) -> u8 {
    match mineral_blocks {
        0..=8 => 0,
        9..=33 => 1,
        34..=82 => 2,
        83..=163 => 3,
        _ => 4,
    }
}

pub fn beacon_effect_radius(level: u8) -> f32 {
    match level {
        0 => 0.0,
        1 => 20.0,
        2 => 30.0,
        3 => 40.0,
        _ => 50.0,
    }
}
