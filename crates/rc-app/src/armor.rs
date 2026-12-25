//! 1:1 Vanilla Armor Equipment Slots & Enchanting Bonus System.
//!
//! Implements:
//! - 4 Armor slots (Helmet, Chestplate, Leggings, Boots) across Leather, Iron, Gold, Diamond
//! - Exact Mojang Vanilla damage reduction formula with Armor Defense & Toughness
//! - Vanilla Enchantments (`Sharpness`, `Power`, `Efficiency`, `Protection`, `Feather Falling`, `Unbreaking`)
//!   with real gameplay bonuses and XP-cost enchanting via Enchanting Table.

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ArmorSlot {
    Helmet = 0,
    Chestplate = 1,
    Leggings = 2,
    Boots = 3,
}

/// Bit flag on `EntityRenderInfo.equipment[slot]` indicating an enchanted glint overlay.
pub const ARMOR_ENCHANT_FLAG: i32 = 0x100;
/// Equipment slot code for Elytra in chestplate slot (`equipment[3]`).
pub const EQUIP_ELYTRA_CODE: i32 = 7;
/// Equipment slot code for Shield in offhand slot (`equipment[1]`).
pub const EQUIP_SHIELD_CODE: i32 = 10;

/// Candidate `EntityTextureAtlas` keys for Elytra (26.4.1 `equipment/wings/elytra` + legacy `entity/elytra`).
pub const ELYTRA_TEXTURE_KEYS: &[&str] = &["entity/equipment/wings/elytra", "entity/elytra"];

/// Candidate `EntityTextureAtlas` keys for Shield.
pub const SHIELD_TEXTURE_KEYS: &[&str] = &["entity/shield_base_nopattern", "entity/shield_base"];

/// Complete Vanilla + 26.4.1 armor material set for 3D entity & armor-stand rendering.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ArmorMaterial {
    Leather,
    Chainmail,
    Iron,
    Gold,
    Diamond,
    Netherite,
    Turtle,
    Copper,
}

impl ArmorMaterial {
    /// Decode `(material, is_enchanted)` from an `EntityRenderInfo.equipment[slot]` integer.
    #[inline]
    pub fn from_equip_code(code: i32) -> Option<(Self, bool)> {
        let enchanted = (code & ARMOR_ENCHANT_FLAG) != 0;
        let mat = match code & 0xFF {
            1 => Self::Leather,
            2 => Self::Iron,
            3 => Self::Gold,
            4 => Self::Diamond,
            5 => Self::Copper,
            6 => Self::Netherite,
            8 => Self::Chainmail,
            9 => Self::Turtle,
            _ => return None,
        };
        Some((mat, enchanted))
    }

    /// Default Vanilla saddle-brown RGB tint for undyed leather armor (`#A06540`).
    #[inline]
    pub const fn default_leather_dye_rgb() -> [f32; 3] {
        [0.627, 0.396, 0.251]
    }

    /// Fallback solid RGB color when running headless without `minecraft.jar`.
    #[inline]
    pub const fn fallback_rgb(self) -> [f32; 3] {
        match self {
            Self::Leather => Self::default_leather_dye_rgb(),
            Self::Chainmail => [0.64, 0.66, 0.70],
            Self::Iron => [0.82, 0.83, 0.85],
            Self::Gold => [0.96, 0.80, 0.22],
            Self::Diamond => [0.28, 0.86, 0.84],
            Self::Netherite => [0.26, 0.24, 0.27],
            Self::Turtle => [0.24, 0.68, 0.28],
            Self::Copper => [0.78, 0.44, 0.28],
        }
    }

    /// Ordered `EntityTextureAtlas` key candidates (26.4.1 `entity/equipment/humanoid*` first,
    /// falling back cleanly to legacy `models/armor/*_layer_1`/`_layer_2`).
    pub const fn texture_keys(self, is_leggings: bool, overlay: bool) -> &'static [&'static str] {
        match (self, is_leggings, overlay) {
            (Self::Leather, false, false) => &[
                "entity/equipment/humanoid/leather",
                "models/armor/leather_layer_1",
            ],
            (Self::Leather, false, true) => &[
                "entity/equipment/humanoid/leather_overlay",
                "models/armor/leather_layer_1_overlay",
            ],
            (Self::Leather, true, false) => &[
                "entity/equipment/humanoid_leggings/leather",
                "models/armor/leather_layer_2",
            ],
            (Self::Leather, true, true) => &[
                "entity/equipment/humanoid_leggings/leather_overlay",
                "models/armor/leather_layer_2_overlay",
            ],
            (Self::Chainmail, false, _) => &[
                "entity/equipment/humanoid/chainmail",
                "models/armor/chainmail_layer_1",
            ],
            (Self::Chainmail, true, _) => &[
                "entity/equipment/humanoid_leggings/chainmail",
                "models/armor/chainmail_layer_2",
            ],
            (Self::Iron, false, _) => &[
                "entity/equipment/humanoid/iron",
                "models/armor/iron_layer_1",
            ],
            (Self::Iron, true, _) => &[
                "entity/equipment/humanoid_leggings/iron",
                "models/armor/iron_layer_2",
            ],
            (Self::Gold, false, _) => &[
                "entity/equipment/humanoid/gold",
                "models/armor/gold_layer_1",
            ],
            (Self::Gold, true, _) => &[
                "entity/equipment/humanoid_leggings/gold",
                "models/armor/gold_layer_2",
            ],
            (Self::Diamond, false, _) => &[
                "entity/equipment/humanoid/diamond",
                "models/armor/diamond_layer_1",
            ],
            (Self::Diamond, true, _) => &[
                "entity/equipment/humanoid_leggings/diamond",
                "models/armor/diamond_layer_2",
            ],
            (Self::Netherite, false, _) => &[
                "entity/equipment/humanoid/netherite",
                "models/armor/netherite_layer_1",
            ],
            (Self::Netherite, true, _) => &[
                "entity/equipment/humanoid_leggings/netherite",
                "models/armor/netherite_layer_2",
            ],
            (Self::Turtle, false, _) => &[
                "entity/equipment/humanoid/turtle_scute",
                "models/armor/turtle_layer_1",
            ],
            (Self::Turtle, true, _) => &[
                "entity/equipment/humanoid_leggings/turtle_scute",
                "models/armor/turtle_layer_2",
            ],
            (Self::Copper, false, _) => &[
                "entity/equipment/humanoid/copper",
                "models/armor/copper_layer_1",
            ],
            (Self::Copper, true, _) => &[
                "entity/equipment/humanoid_leggings/copper",
                "models/armor/copper_layer_2",
            ],
        }
    }

    #[inline]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Leather => "leather",
            Self::Chainmail => "chainmail",
            Self::Iron => "iron",
            Self::Gold => "gold",
            Self::Diamond => "diamond",
            Self::Netherite => "netherite",
            Self::Turtle => "turtle",
            Self::Copper => "copper",
        }
    }
}

/// F23 (v103): All 18 Vanilla 1.20–26.4.1 Smithing Armor Trim templates.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ArmorTrimPattern {
    Bolt,
    Coast,
    Dune,
    Eye,
    Flow,
    Host,
    Raiser,
    Rib,
    Sentry,
    Shaper,
    Silence,
    Snout,
    Spire,
    Tide,
    Vex,
    Ward,
    Wayfinder,
    Wild,
}

impl ArmorTrimPattern {
    pub fn from_id(raw: &str) -> Option<Self> {
        let stem = raw.trim().strip_prefix("minecraft:").unwrap_or(raw.trim());
        match stem.to_ascii_lowercase().as_str() {
            "bolt" => Some(Self::Bolt),
            "coast" => Some(Self::Coast),
            "dune" => Some(Self::Dune),
            "eye" => Some(Self::Eye),
            "flow" => Some(Self::Flow),
            "host" => Some(Self::Host),
            "raiser" => Some(Self::Raiser),
            "rib" => Some(Self::Rib),
            "sentry" => Some(Self::Sentry),
            "shaper" => Some(Self::Shaper),
            "silence" => Some(Self::Silence),
            "snout" => Some(Self::Snout),
            "spire" => Some(Self::Spire),
            "tide" => Some(Self::Tide),
            "vex" => Some(Self::Vex),
            "ward" => Some(Self::Ward),
            "wayfinder" => Some(Self::Wayfinder),
            "wild" => Some(Self::Wild),
            _ => None,
        }
    }

    #[inline]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Bolt => "bolt",
            Self::Coast => "coast",
            Self::Dune => "dune",
            Self::Eye => "eye",
            Self::Flow => "flow",
            Self::Host => "host",
            Self::Raiser => "raiser",
            Self::Rib => "rib",
            Self::Sentry => "sentry",
            Self::Shaper => "shaper",
            Self::Silence => "silence",
            Self::Snout => "snout",
            Self::Spire => "spire",
            Self::Tide => "tide",
            Self::Vex => "vex",
            Self::Ward => "ward",
            Self::Wayfinder => "wayfinder",
            Self::Wild => "wild",
        }
    }

    /// Ordered `EntityTextureAtlas` mask key candidates (26.4.1 `trims/entity/humanoid*` first,
    /// falling back to 1.20–1.21.1 `trims/models/armor/*`).
    pub fn texture_keys(self, is_leggings: bool) -> [String; 2] {
        let id = self.id();
        if is_leggings {
            [
                format!("trims/entity/humanoid_leggings/{id}"),
                format!("trims/models/armor/{id}_leggings"),
            ]
        } else {
            [
                format!("trims/entity/humanoid/{id}"),
                format!("trims/models/armor/{id}"),
            ]
        }
    }
}

/// F23 (v103): All 11 Vanilla 1.20–26.4.1 Smithing Armor Trim materials.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ArmorTrimMaterial {
    Quartz,
    Iron,
    Netherite,
    Redstone,
    Copper,
    Gold,
    Emerald,
    Diamond,
    Lapis,
    Amethyst,
    Resin,
}

impl ArmorTrimMaterial {
    pub fn from_id(raw: &str) -> Option<Self> {
        let stem = raw.trim().strip_prefix("minecraft:").unwrap_or(raw.trim());
        match stem.to_ascii_lowercase().as_str() {
            "quartz" => Some(Self::Quartz),
            "iron" => Some(Self::Iron),
            "netherite" => Some(Self::Netherite),
            "redstone" => Some(Self::Redstone),
            "copper" => Some(Self::Copper),
            "gold" => Some(Self::Gold),
            "emerald" => Some(Self::Emerald),
            "diamond" => Some(Self::Diamond),
            "lapis" => Some(Self::Lapis),
            "amethyst" => Some(Self::Amethyst),
            "resin" => Some(Self::Resin),
            _ => None,
        }
    }

    #[inline]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Quartz => "quartz",
            Self::Iron => "iron",
            Self::Netherite => "netherite",
            Self::Redstone => "redstone",
            Self::Copper => "copper",
            Self::Gold => "gold",
            Self::Emerald => "emerald",
            Self::Diamond => "diamond",
            Self::Lapis => "lapis",
            Self::Amethyst => "amethyst",
            Self::Resin => "resin",
        }
    }

    /// True when the trim material matches the base armor material (Vanilla selects `*_darker`).
    #[inline]
    pub const fn uses_darker_palette(self, armor: ArmorMaterial) -> bool {
        matches!(
            (self, armor),
            (Self::Iron, ArmorMaterial::Iron)
                | (Self::Gold, ArmorMaterial::Gold)
                | (Self::Diamond, ArmorMaterial::Diamond)
                | (Self::Netherite, ArmorMaterial::Netherite)
                | (Self::Copper, ArmorMaterial::Copper)
        )
    }

    /// `EntityTextureAtlas` key for this material's 8-shade `trims/color_palettes/*.png` strip.
    pub fn palette_key(self, armor: ArmorMaterial) -> String {
        if self.uses_darker_palette(armor) {
            format!("trims/color_palettes/{}_darker", self.id())
        } else {
            format!("trims/color_palettes/{}", self.id())
        }
    }

    /// Canonical 8-shade highlight-to-shadow RGBA fallback palette when JAR palette PNGs are absent.
    pub fn fallback_palette_rgba(self, darker: bool) -> [[u8; 4]; 8] {
        let base: [f32; 3] = match self {
            Self::Quartz => [0.92, 0.89, 0.84],
            Self::Iron => [0.85, 0.86, 0.88],
            Self::Netherite => [0.36, 0.33, 0.35],
            Self::Redstone => [0.86, 0.16, 0.12],
            Self::Copper => [0.80, 0.45, 0.30],
            Self::Gold => [0.98, 0.84, 0.24],
            Self::Emerald => [0.18, 0.82, 0.38],
            Self::Diamond => [0.34, 0.92, 0.88],
            Self::Lapis => [0.22, 0.36, 0.82],
            Self::Amethyst => [0.68, 0.36, 0.86],
            Self::Resin => [0.96, 0.52, 0.14],
        };
        let scale_bias = if darker { 0.72 } else { 1.0 };
        const SHADES: [f32; 8] = [1.08, 0.96, 0.84, 0.72, 0.60, 0.48, 0.36, 0.24];
        let mut out = [[0u8; 4]; 8];
        for (i, &s) in SHADES.iter().enumerate() {
            let f = s * scale_bias;
            out[i] = [
                (base[0] * f * 255.0).clamp(0.0, 255.0).round() as u8,
                (base[1] * f * 255.0).clamp(0.0, 255.0).round() as u8,
                (base[2] * f * 255.0).clamp(0.0, 255.0).round() as u8,
                255,
            ];
        }
        out
    }
}

/// F23 (v103): Decoded `minecraft:trim` component (`pattern` + `material`).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct ArmorTrimSpec {
    pub pattern: ArmorTrimPattern,
    pub material: ArmorTrimMaterial,
}

impl ArmorTrimSpec {
    #[inline]
    pub const fn new(pattern: ArmorTrimPattern, material: ArmorTrimMaterial) -> Self {
        Self { pattern, material }
    }

    pub fn parse(pattern_id: &str, material_id: &str) -> Option<Self> {
        Some(Self {
            pattern: ArmorTrimPattern::from_id(pattern_id)?,
            material: ArmorTrimMaterial::from_id(material_id)?,
        })
    }
}

/// F23 (v103): Cache key uniquely identifying a composited `(armor_material, layer, trim)` sheet.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct TrimmedArmorKey {
    pub armor_material: ArmorMaterial,
    pub is_leggings: bool,
    pub trim: ArmorTrimSpec,
}

impl TrimmedArmorKey {
    #[inline]
    pub const fn new(
        armor_material: ArmorMaterial,
        is_leggings: bool,
        trim: ArmorTrimSpec,
    ) -> Self {
        Self {
            armor_material,
            is_leggings,
            trim,
        }
    }

    pub fn atlas_key(self) -> String {
        let layer = if self.is_leggings { "layer2" } else { "layer1" };
        let darker = if self.trim.material.uses_darker_palette(self.armor_material) {
            "_darker"
        } else {
            ""
        };
        format!(
            "dynamic/armor_trim/{}_{}_{}_{}{}",
            self.armor_material.id(),
            layer,
            self.trim.pattern.id(),
            self.trim.material.id(),
            darker
        )
    }
}

/// Canonical 8-level grayscale key palette matching Vanilla `trims/color_palettes/trim_palette.png`.
pub const VANILLA_TRIM_KEY_PALETTE: [[u8; 4]; 8] = [
    [255, 255, 255, 255],
    [224, 224, 224, 255],
    [192, 192, 192, 255],
    [160, 160, 160, 255],
    [128, 128, 128, 255],
    [96, 96, 96, 255],
    [64, 64, 64, 255],
    [32, 32, 32, 255],
];

/// Remap a single trim mask pixel through the 8-entry `(key_palette -> mat_palette)` LUT
/// (matching Vanilla `PalettedPermutations` sprite source).
#[inline]
pub fn remap_trim_pixel_with_palette(
    px: [u8; 4],
    key_palette: &[[u8; 4]; 8],
    mat_palette: &[[u8; 4]; 8],
) -> [u8; 4] {
    if px[3] == 0 {
        return [0, 0, 0, 0];
    }
    let mut best_idx = 0usize;
    let mut best_dist = u32::MAX;
    for (i, k) in key_palette.iter().enumerate() {
        let dr = px[0].abs_diff(k[0]) as u32;
        let dg = px[1].abs_diff(k[1]) as u32;
        let db = px[2].abs_diff(k[2]) as u32;
        let d = dr * dr + dg * dg + db * db;
        if d < best_dist {
            best_dist = d;
            best_idx = i;
            if d == 0 {
                break;
            }
        }
    }
    let m = mat_palette[best_idx];
    [m[0], m[1], m[2], px[3]]
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[allow(dead_code)]
pub enum ArmorTier {
    Leather,
    Chainmail,
    Iron,
    Gold,
    Diamond,
    Netherite,
    Copper,
    Turtle,
}

impl ArmorTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::Leather => "LEATHER",
            Self::Chainmail => "CHAINMAIL",
            Self::Iron => "IRON",
            Self::Gold => "GOLD",
            Self::Diamond => "DIAMOND",
            Self::Netherite => "NETHERITE",
            Self::Copper => "COPPER",
            Self::Turtle => "TURTLE",
        }
    }

    /// Encode this armor tier into the `EntityRenderInfo.equipment[slot]` code.
    #[inline]
    pub const fn equip_code(self, enchanted: bool) -> i32 {
        let base = match self {
            Self::Leather => 1,
            Self::Iron => 2,
            Self::Gold => 3,
            Self::Diamond => 4,
            Self::Copper => 5,
            Self::Netherite => 6,
            Self::Chainmail => 8,
            Self::Turtle => 9,
        };
        if enchanted {
            base | ARMOR_ENCHANT_FLAG
        } else {
            base
        }
    }

    /// Exact Mojang Vanilla defense points per slot.
    pub fn defense(self, slot: ArmorSlot) -> u8 {
        match (self, slot) {
            (Self::Leather, ArmorSlot::Helmet) => 1,
            (Self::Leather, ArmorSlot::Chestplate) => 3,
            (Self::Leather, ArmorSlot::Leggings) => 2,
            (Self::Leather, ArmorSlot::Boots) => 1,
            (Self::Chainmail, ArmorSlot::Helmet) => 2,
            (Self::Chainmail, ArmorSlot::Chestplate) => 5,
            (Self::Chainmail, ArmorSlot::Leggings) => 4,
            (Self::Chainmail, ArmorSlot::Boots) => 1,
            (Self::Gold, ArmorSlot::Helmet) => 2,
            (Self::Gold, ArmorSlot::Chestplate) => 5,
            (Self::Gold, ArmorSlot::Leggings) => 3,
            (Self::Gold, ArmorSlot::Boots) => 1,
            (Self::Iron | Self::Copper, ArmorSlot::Helmet) => 2,
            (Self::Iron | Self::Copper, ArmorSlot::Chestplate) => 6,
            (Self::Iron | Self::Copper, ArmorSlot::Leggings) => 5,
            (Self::Iron | Self::Copper, ArmorSlot::Boots) => 2,
            (Self::Diamond | Self::Netherite, ArmorSlot::Helmet) => 3,
            (Self::Diamond | Self::Netherite, ArmorSlot::Chestplate) => 8,
            (Self::Diamond | Self::Netherite, ArmorSlot::Leggings) => 6,
            (Self::Diamond | Self::Netherite, ArmorSlot::Boots) => 3,
            (Self::Turtle, ArmorSlot::Helmet) => 2,
            (Self::Turtle, _) => 1,
        }
    }

    /// Exact Mojang Vanilla armor toughness per piece (Diamond = 2.0, Netherite = 3.0).
    pub fn toughness(self) -> f32 {
        match self {
            Self::Diamond => 2.0,
            Self::Netherite => 3.0,
            _ => 0.0,
        }
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[allow(dead_code)]
pub enum EnchantmentKind {
    Protection,
    FeatherFalling,
    Sharpness,
    Efficiency,
    Unbreaking,
    Mending,
    Power,
    Looting,
}

impl EnchantmentKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sharpness => "SHARPNESS",
            Self::Power => "POWER",
            Self::Efficiency => "EFFICIENCY",
            Self::Protection => "PROTECTION",
            Self::FeatherFalling => "FEATHER FALLING",
            Self::Unbreaking => "UNBREAKING",
            Self::Mending => "MENDING",
            Self::Looting => "LOOTING",
        }
    }

    pub fn max_level(self) -> u8 {
        match self {
            Self::Sharpness | Self::Power | Self::Efficiency => 5,
            Self::Protection | Self::FeatherFalling => 4,
            Self::Unbreaking | Self::Looting => 3,
            Self::Mending => 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ArmorLoadout {
    pub slots: [Option<ArmorTier>; 4],
    pub sharpness: u8,
    pub power: u8,
    pub efficiency: u8,
    pub protection: u8,
    pub feather_falling: u8,
    pub unbreaking: u8,
    pub mending: u8,
    pub looting: u8,
    rng: u64,
}

impl Default for ArmorLoadout {
    fn default() -> Self {
        Self::new()
    }
}

impl ArmorLoadout {
    pub fn new() -> Self {
        // Start unarmored, matching Vanilla Survival.
        Self {
            slots: [None, None, None, None],
            sharpness: 0,
            power: 0,
            efficiency: 0,
            protection: 0,
            feather_falling: 0,
            unbreaking: 0,
            mending: 0,
            looting: 0,
            rng: 0xE4C4_A471_5EED_CAFEu64,
        }
    }

    /// Empty armor loadout for a genuine from-scratch Vanilla Survival start (0 defense).
    pub fn empty() -> Self {
        Self {
            slots: [None; 4],
            sharpness: 0,
            power: 0,
            efficiency: 0,
            protection: 0,
            feather_falling: 0,
            unbreaking: 0,
            mending: 0,
            looting: 0,
            rng: 0xE4C4_A471_5EED_CAFEu64,
        }
    }

    /// Parse a vanilla armor item ID into its `(ArmorSlot, ArmorTier)`.
    pub fn parse_item_id(id: &str) -> Option<(ArmorSlot, ArmorTier)> {
        let (tier_str, slot_str) = id.split_once('_')?;
        let tier = match tier_str {
            "leather" => ArmorTier::Leather,
            "chainmail" => ArmorTier::Chainmail,
            "iron" => ArmorTier::Iron,
            "golden" => ArmorTier::Gold,
            "diamond" => ArmorTier::Diamond,
            "netherite" => ArmorTier::Netherite,
            "copper" => ArmorTier::Copper,
            "turtle" => ArmorTier::Turtle,
            _ => return None,
        };
        let slot = match slot_str {
            "helmet" => ArmorSlot::Helmet,
            "chestplate" => ArmorSlot::Chestplate,
            "leggings" => ArmorSlot::Leggings,
            "boots" => ArmorSlot::Boots,
            _ => return None,
        };
        Some((slot, tier))
    }

    pub fn equip(&mut self, slot: ArmorSlot, tier: ArmorTier) {
        self.slots[slot as usize] = Some(tier);
    }

    /// Total Vanilla armor defense points (`0..=20`).
    pub fn total_defense(&self) -> u8 {
        let slots = [
            ArmorSlot::Helmet,
            ArmorSlot::Chestplate,
            ArmorSlot::Leggings,
            ArmorSlot::Boots,
        ];
        slots
            .iter()
            .enumerate()
            .filter_map(|(i, &s)| self.slots[i].map(|t| t.defense(s)))
            .sum::<u8>()
            .min(20)
    }

    /// True when the player's armor loadout carries any armor enchantment (enables purple glint).
    #[inline]
    pub fn has_armor_enchant(&self) -> bool {
        self.protection > 0 || self.feather_falling > 0 || self.unbreaking > 0 || self.mending > 0
    }

    /// Total Vanilla armor toughness (`0.0..=8.0`).
    pub fn total_toughness(&self) -> f32 {
        self.slots
            .iter()
            .filter_map(|s| s.map(|t| t.toughness()))
            .sum()
    }

    /// Exact Mojang Vanilla damage mitigation formula + Protection / Feather Falling EPF.
    pub fn mitigate_damage(&self, raw_damage: f32, is_fall: bool) -> f32 {
        if raw_damage <= 0.0 {
            return 0.0;
        }
        let mut dmg = raw_damage;
        if !is_fall {
            let def = self.total_defense() as f32;
            let tough = self.total_toughness();
            let eff_def = (def * 0.2).max(def - (4.0 * dmg) / (tough + 8.0)).min(20.0);
            dmg *= 1.0 - eff_def / 25.0;
        }
        // Enchantment Protection Factor (EPF): capped at 20 -> up to 80% extra reduction
        let mut epf = self.protection as u16 * 4;
        if is_fall {
            epf += self.feather_falling as u16 * 3;
        }
        epf_damage_reduction(dmg, epf.min(20) as u8)
    }

    pub fn melee_bonus(&self) -> f32 {
        if self.sharpness == 0 {
            0.0
        } else {
            0.5 + self.sharpness as f32 * 0.5
        }
    }

    pub fn bow_bonus(&self) -> f32 {
        if self.power == 0 {
            0.0
        } else {
            1.5 + self.power as f32 * 1.25
        }
    }

    pub fn mining_speed_mult(&self) -> f32 {
        if self.efficiency == 0 {
            1.0
        } else {
            // Vanilla Efficiency adds (level^2 + 1) mining speed bonus.
            let lvl = self.efficiency as f32;
            1.0 + (lvl * lvl + 1.0) * 0.25
        }
    }

    /// Roll a Vanilla enchantment at an Enchanting Table (costs 1 XP level).
    pub fn roll_enchant(&mut self, xp_level: &mut u32) -> Option<(EnchantmentKind, u8)> {
        if *xp_level == 0 {
            return None;
        }
        let pool = [
            EnchantmentKind::Sharpness,
            EnchantmentKind::Power,
            EnchantmentKind::Efficiency,
            EnchantmentKind::Protection,
            EnchantmentKind::FeatherFalling,
            EnchantmentKind::Unbreaking,
            EnchantmentKind::Looting,
        ];
        let available: Vec<EnchantmentKind> = pool
            .into_iter()
            .filter(|&k| {
                let cur = match k {
                    EnchantmentKind::Sharpness => self.sharpness,
                    EnchantmentKind::Power => self.power,
                    EnchantmentKind::Efficiency => self.efficiency,
                    EnchantmentKind::Protection => self.protection,
                    EnchantmentKind::FeatherFalling => self.feather_falling,
                    EnchantmentKind::Unbreaking => self.unbreaking,
                    EnchantmentKind::Looting => self.looting,
                    EnchantmentKind::Mending => return false,
                };
                cur < k.max_level()
            })
            .collect();
        if available.is_empty() {
            return None;
        }
        *xp_level -= 1;
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let kind = available[((self.rng >> 32) as usize) % available.len()];
        let slot_ref = match kind {
            EnchantmentKind::Sharpness => &mut self.sharpness,
            EnchantmentKind::Power => &mut self.power,
            EnchantmentKind::Efficiency => &mut self.efficiency,
            EnchantmentKind::Protection => &mut self.protection,
            EnchantmentKind::FeatherFalling => &mut self.feather_falling,
            EnchantmentKind::Unbreaking => &mut self.unbreaking,
            EnchantmentKind::Looting => &mut self.looting,
            EnchantmentKind::Mending => return None,
        };
        let next = (*slot_ref + 1).min(kind.max_level());
        *slot_ref = next;
        Some((kind, next))
    }
}

/// Lapis lazuli costs for Enchanting Table slots 1, 2, and 3.
pub const ENCHANTING_LAPIS_COSTS: [u8; 3] = [1, 2, 3];

/// Vanilla Enchantment Protection Factor (EPF) damage reduction.
/// Caps `total_epf` at 20 for a maximum 80% reduction (`20 / 25.0`).
pub fn epf_damage_reduction(damage: f32, total_epf: u8) -> f32 {
    if !damage.is_finite() || damage <= 0.0 {
        return 0.0;
    }
    damage * (1.0 - total_epf.min(20) as f32 / 25.0)
}

/// Bookshelf-scaled Enchanting Table offered levels `[slot_1, slot_2, slot_3]`.
/// Caps `bookshelves` at 15 and the top slot at level 30.
pub fn enchanting_slot_levels(bookshelves: u8, base_roll: u8) -> [u8; 3] {
    let shelf = bookshelves.min(15) as u16;
    let roll = base_roll.clamp(1, 8) as u16;
    let base = roll + shelf / 2 + (shelf.saturating_mul(roll)) / 8;
    let slot1 = (base / 3).clamp(1, 30) as u8;
    let slot2 = ((base * 2) / 3 + 1).clamp(1, 30) as u8;
    let slot3 = base.max(shelf * 2).min(30) as u8;
    [slot1, slot2, slot3]
}

/// Vanilla Anvil repair/combine XP level cost calculator.
/// Uses overflow-safe prior work penalty `(1u32 << n).saturating_sub(1)`.
pub fn anvil_combine_cost(
    prior_work_left: u32,
    prior_work_right: u32,
    base_cost: u32,
    renamed: bool,
    creative: bool,
) -> Result<(u32, u32), &'static str> {
    if base_cost == 0 && !renamed {
        return Err("No operation");
    }
    let penalty = |n: u32| -> u32 {
        if n >= 32 {
            u32::MAX
        } else {
            (1u32 << n).saturating_sub(1)
        }
    };
    let total = base_cost
        .saturating_add(u32::from(renamed))
        .saturating_add(penalty(prior_work_left))
        .saturating_add(penalty(prior_work_right));
    let rename_only = base_cost == 0 && renamed && prior_work_right == 0;
    if total >= 40 && !creative {
        if rename_only {
            return Ok((39, prior_work_left));
        }
        return Err("Too Expensive!");
    }
    let next_work = if rename_only {
        prior_work_left
    } else {
        prior_work_left.max(prior_work_right).saturating_add(1)
    };
    Ok((total, next_work))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_diamond_armor_reduces_damage_matching_vanilla() {
        let mut loadout = ArmorLoadout::new();
        loadout.equip(ArmorSlot::Helmet, ArmorTier::Diamond);
        loadout.equip(ArmorSlot::Chestplate, ArmorTier::Diamond);
        loadout.equip(ArmorSlot::Leggings, ArmorTier::Diamond);
        loadout.equip(ArmorSlot::Boots, ArmorTier::Diamond);

        assert_eq!(loadout.total_defense(), 20);
        assert!((loadout.total_toughness() - 8.0).abs() < 1e-4);
        let reduced = loadout.mitigate_damage(10.0, false);
        assert!(reduced < 3.2 && reduced > 2.0);
    }

    #[test]
    fn enchanting_table_consumes_xp_and_upgrades_bonus() {
        let mut loadout = ArmorLoadout::new();
        let mut xp = 3u32;
        let res = loadout.roll_enchant(&mut xp);
        assert!(res.is_some());
        assert_eq!(xp, 2);
    }

    #[test]
    fn epf_caps_at_80_percent_and_enchantment_kinds_have_vanilla_max_levels() {
        assert_eq!(EnchantmentKind::Mending.max_level(), 1);
        assert_eq!(EnchantmentKind::Looting.max_level(), 3);
        assert!((epf_damage_reduction(10.0, 20) - 2.0).abs() < 1e-4);
        assert!((epf_damage_reduction(10.0, 25) - 2.0).abs() < 1e-4);
        assert!((epf_damage_reduction(0.0, 20) - 0.0).abs() < 1e-4);
    }

    #[test]
    fn enchanting_slot_levels_cap_bookshelves_and_top_slot() {
        assert_eq!(ENCHANTING_LAPIS_COSTS, [1, 2, 3]);
        assert_eq!(enchanting_slot_levels(0, 1), [1, 1, 1]);
        let at_15 = enchanting_slot_levels(15, 8);
        let at_25 = enchanting_slot_levels(25, 8);
        assert_eq!(at_15, at_25);
        assert_eq!(at_15[2], 30);
        assert!(at_15[0] <= at_15[1] && at_15[1] <= at_15[2]);
    }

    #[test]
    fn anvil_combine_cost_handles_prior_work_too_expensive_and_overflow() {
        assert_eq!(anvil_combine_cost(0, 0, 5, true, false), Ok((6, 1)));
        assert_eq!(anvil_combine_cost(2, 1, 4, false, false), Ok((8, 3)));
        assert_eq!(
            anvil_combine_cost(5, 3, 2, false, false),
            Err("Too Expensive!")
        );
        assert_eq!(anvil_combine_cost(5, 3, 2, false, true), Ok((40, 6)));
        assert_eq!(
            anvil_combine_cost(40, 0, 1, false, false),
            Err("Too Expensive!")
        );
    }

    #[test]
    fn armor_trim_spec_darker_palette_and_lut_remap() {
        let spec =
            ArmorTrimSpec::parse("minecraft:silence", "minecraft:diamond").expect("valid trim");
        assert!(spec.material.uses_darker_palette(ArmorMaterial::Diamond));
        assert!(!spec.material.uses_darker_palette(ArmorMaterial::Netherite));
        assert_eq!(
            spec.material.palette_key(ArmorMaterial::Diamond),
            "trims/color_palettes/diamond_darker"
        );
        let key = TrimmedArmorKey::new(ArmorMaterial::Diamond, false, spec);
        assert_eq!(
            key.atlas_key(),
            "dynamic/armor_trim/diamond_layer1_silence_diamond_darker"
        );

        let mat_pal = spec.material.fallback_palette_rgba(false);
        let remapped_bright = remap_trim_pixel_with_palette(
            VANILLA_TRIM_KEY_PALETTE[0],
            &VANILLA_TRIM_KEY_PALETTE,
            &mat_pal,
        );
        let remapped_dark = remap_trim_pixel_with_palette(
            VANILLA_TRIM_KEY_PALETTE[7],
            &VANILLA_TRIM_KEY_PALETTE,
            &mat_pal,
        );
        assert_eq!(remapped_bright, mat_pal[0]);
        assert_eq!(remapped_dark, mat_pal[7]);
        assert!(remapped_bright[2] > remapped_dark[2]);
    }
}
