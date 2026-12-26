//! Minecraft Java Edition `26.4.1` Item Data Component tooltip builder and
//! Vanilla HSV durability bar color calculator.
//!
//! Pure frontend presentation logic: assembles exact Vanilla-ordered styled tooltip lines
//! (`StyledTextSpan`) from item display components with zero server gameplay logic.

use crate::text_component::{
    StyledTextSpan, TextComponent, TextStyle, flatten_text_component_with_base_style,
};

/// Vanilla item rarity tier controlling the default title line color.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum ItemRarity {
    #[default]
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl ItemRarity {
    /// Vanilla sRGB RGBA8 color associated with this rarity tier.
    #[inline]
    pub const fn color_srgb(self) -> [u8; 4] {
        match self {
            Self::Common => [0xFF, 0xFF, 0xFF, 255],   // White
            Self::Uncommon => [0xFF, 0xFF, 0x55, 255], // Yellow
            Self::Rare => [0x55, 0xFF, 0xFF, 255],     // Aqua
            Self::Epic => [0xFF, 0x55, 0xFF, 255],     // Light Purple
        }
    }
}

/// Optional armor trim metadata for tooltip rendering.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArmorTrimDisplay {
    pub pattern: String,
    pub material: String,
    pub color_rgb: Option<[u8; 3]>,
}

/// Single banner pattern layer decoded from `minecraft:banner_patterns`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BannerPatternLayer {
    pub pattern: String,
    pub color: u8,
}

/// Single item attribute modifier decoded from `minecraft:attribute_modifiers` (comp 15).
#[derive(Clone, Debug, PartialEq)]
pub struct AttributeModifierDisplay {
    pub attribute: String,
    pub amount: f64,
    /// Vanilla Operation: 0=add_value, 1=add_multiplied_base, 2=add_multiplied_total
    pub operation: u8,
    /// Vanilla EquipmentSlotGroup: 0=any, 1=mainhand, 2=offhand, 3=hand, 4=feet, 5=legs, 6=chest, 7=head, 8=armor, 9=body
    pub slot_group: u8,
}

/// Vanilla dye color display name for banner patterns (`0..=15`).
#[inline]
pub const fn dye_color_name(color: u8) -> &'static str {
    match color {
        0 => "White",
        1 => "Orange",
        2 => "Magenta",
        3 => "Light Blue",
        4 => "Yellow",
        5 => "Lime",
        6 => "Pink",
        7 => "Gray",
        8 => "Light Gray",
        9 => "Cyan",
        10 => "Purple",
        11 => "Blue",
        12 => "Brown",
        13 => "Green",
        14 => "Red",
        15 => "Black",
        _ => "White",
    }
}

/// Pure-frontend display subset of Minecraft `26.4.1` Item Data Components.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemDisplayComponents {
    pub item_id: String,
    pub custom_name: Option<TextComponent>,
    pub item_name: Option<TextComponent>,
    pub lore: Vec<TextComponent>,
    pub enchantments: Vec<(String, i32)>,
    /// Separate `minecraft:stored_enchantments` (comp 46, e.g. Enchanted Books) so hiding comp 13 vs 46 is independent.
    pub stored_enchantments: Vec<(String, i32)>,
    /// Loaded crossbow projectiles from `minecraft:charged_projectiles` (comp 47).
    pub charged_projectiles: Vec<String>,
    /// Ominous Bottle amplifier (`0..=4`) from `minecraft:ominous_bottle_amplifier` (comp 52).
    pub ominous_bottle_amplifier: Option<i32>,
    /// Goat Horn instrument ID from `minecraft:instrument` (comp 51).
    pub instrument: Option<String>,
    /// Music disc song ID from `minecraft:jukebox_playable` (comp 53).
    pub jukebox_playable: Option<String>,
    /// Total data component count for `F3+H` advanced tooltip (`"N component(s)"`).
    pub component_count: usize,
    pub damage: Option<i32>,
    pub max_damage: Option<i32>,
    pub unbreakable: bool,
    pub rarity: ItemRarity,
    pub dyed_color: Option<u32>,
    pub armor_trim: Option<ArmorTrimDisplay>,
    pub potion_name: Option<String>,
    /// Optional potion tint RGB (`0xRRGGBB`) from `minecraft:potion_contents`.
    pub potion_color: Option<u32>,
    /// Nested item summaries `(item_id_or_net_tag, count)` from `minecraft:container` (shulker boxes)
    /// or `minecraft:bundle_contents`.
    pub container: Vec<(String, u8)>,
    /// Banner pattern layers from `minecraft:banner_patterns`.
    pub banner_patterns: Vec<BannerPatternLayer>,
    /// Attribute modifiers decoded from `minecraft:attribute_modifiers` (comp 15).
    pub attribute_modifiers: Vec<AttributeModifierDisplay>,
    /// When true (`tooltip_display.hide_tooltip` or `hide_tooltip` comp 18), suppress entire tooltip.
    pub hide_tooltip: bool,
    /// Component IDs hidden by `minecraft:tooltip_display` (comp 10).
    pub hidden_components: Vec<i32>,
    /// Optional explicit glint override from `minecraft:enchantment_glint_override` (comp 21).
    pub enchantment_glint_override: Option<bool>,
    pub show_advanced_id: bool,
    /// Original server-authoritative item registry ID from `ContainerSetSlot`/`ContainerSetContent`.
    pub server_item_id: Option<i32>,
    /// Added/modified data component `(component_id, crc32c_hash)` pairs for `HashedStack` echo.
    pub added_component_hashes: Vec<(i32, i32)>,
    /// Removed data component IDs for `HashedStack` echo.
    pub removed_component_ids: Vec<i32>,
}

impl ItemDisplayComponents {
    /// Returns true if this item should render the vanilla purple enchantment glint shimmer
    /// (respecting `minecraft:enchantment_glint_override` over the default enchantment list).
    #[inline]
    pub fn has_glint(&self) -> bool {
        self.enchantment_glint_override
            .unwrap_or(!self.enchantments.is_empty())
    }

    #[inline]
    pub fn is_component_hidden(&self, comp_id: i32) -> bool {
        self.hidden_components.contains(&comp_id)
    }

    /// Returns true if two component sets are gameplay-equivalent for item stacking,
    /// ignoring transport/display-only metadata (`item_id`, `server_item_id`, `show_advanced_id`, `component_count`).
    pub fn stack_compatible(&self, other: &Self) -> bool {
        self.custom_name == other.custom_name
            && self.item_name == other.item_name
            && self.lore == other.lore
            && self.enchantments == other.enchantments
            && self.stored_enchantments == other.stored_enchantments
            && self.charged_projectiles == other.charged_projectiles
            && self.ominous_bottle_amplifier == other.ominous_bottle_amplifier
            && self.instrument == other.instrument
            && self.jukebox_playable == other.jukebox_playable
            && self.damage == other.damage
            && self.max_damage == other.max_damage
            && self.unbreakable == other.unbreakable
            && self.rarity == other.rarity
            && self.dyed_color == other.dyed_color
            && self.armor_trim == other.armor_trim
            && self.potion_name == other.potion_name
            && self.potion_color == other.potion_color
            && self.container == other.container
            && self.banner_patterns == other.banner_patterns
            && self.attribute_modifiers == other.attribute_modifiers
            && self.hide_tooltip == other.hide_tooltip
            && self.hidden_components == other.hidden_components
            && self.enchantment_glint_override == other.enchantment_glint_override
            && self.added_component_hashes == other.added_component_hashes
            && self.removed_component_ids == other.removed_component_ids
    }

    /// Returns true when no gameplay-affecting Data Components are set (only transport/UI metadata).
    pub fn is_gameplay_default(&self) -> bool {
        self.stack_compatible(&Self::default())
    }
}

/// Fully assembled item tooltip lines + optional Vanilla durability bar info.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderedTooltip {
    pub lines: Vec<Vec<StyledTextSpan>>,
    /// `(remaining_fraction_0_to_1, rgb8_color)` when the item is damaged (`damage > 0`).
    pub durability_bar: Option<(f32, [u8; 3])>,
}

/// Convert an enchantment level to Vanilla Roman numerals (`1..=10` -> `"I"`..`"X"`, up to 3999).
pub fn roman_numeral(level: i32) -> String {
    if level <= 0 || level > 3999 {
        return level.to_string();
    }
    const TABLE: &[(i32, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut rem = level;
    let mut out = String::new();
    for &(val, sym) in TABLE {
        while rem >= val {
            out.push_str(sym);
            rem -= val;
        }
    }
    out
}

/// Returns true if an enchantment ID represents a Vanilla curse (rendered in red).
#[inline]
pub fn is_curse_enchantment(ench_id: &str) -> bool {
    let key = ench_id
        .trim()
        .strip_prefix("minecraft:")
        .unwrap_or(ench_id.trim());
    matches!(key, "binding_curse" | "vanishing_curse")
}

#[inline]
fn is_single_level_enchantment(ench_id: &str) -> bool {
    let key = ench_id
        .trim()
        .strip_prefix("minecraft:")
        .unwrap_or(ench_id.trim());
    matches!(
        key,
        "aqua_affinity"
            | "binding_curse"
            | "channeling"
            | "flame"
            | "infinity"
            | "mending"
            | "multishot"
            | "silk_touch"
            | "vanishing_curse"
    )
}

/// Compute Vanilla durability bar fill (`0.0..=1.0`) and HSV→RGB smooth red-yellow-green color.
///
/// Returns `None` if `max_damage <= 0` or `damage <= 0` (undamaged items display no bar).
pub fn durability_bar_color(damage: i32, max_damage: i32) -> Option<(f32, [u8; 3])> {
    if max_damage <= 0 || damage <= 0 {
        return None;
    }
    let remaining = ((max_damage - damage) as f32 / max_damage as f32).clamp(0.0, 1.0);
    // Vanilla Item.getBarColor(): Mth.hsvToRgb(remaining / 3.0, 1.0, 1.0)
    let rgb = hsv_to_rgb(remaining / 3.0, 1.0, 1.0);
    Some((remaining, rgb))
}

fn hsv_to_rgb(hue: f32, sat: f32, val: f32) -> [u8; 3] {
    let h = (hue.clamp(0.0, 1.0) * 6.0) % 6.0;
    let sector = h.floor() as i32;
    let f = h - sector as f32;
    let p = val * (1.0 - sat);
    let q = val * (1.0 - f * sat);
    let t = val * (1.0 - (1.0 - f) * sat);
    let (r, g, b) = match sector {
        0 => (val, t, p),
        1 => (q, val, p),
        2 => (p, val, t),
        3 => (p, q, val),
        4 => (t, p, val),
        _ => (val, p, q),
    };
    [
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

fn prettify_id(raw: &str) -> String {
    let stripped = raw
        .trim()
        .split_once(':')
        .map(|(_, p)| p)
        .unwrap_or(raw.trim());
    stripped
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn canonical_item_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains(':') {
        trimmed.to_owned()
    } else {
        format!("minecraft:{trimmed}")
    }
}

fn plain_line(text: String, rgb: [u8; 3], italic: bool) -> Vec<StyledTextSpan> {
    let style = TextStyle {
        color: Some([rgb[0], rgb[1], rgb[2], 255]),
        italic: Some(italic),
        ..TextStyle::default()
    };
    vec![StyledTextSpan::from_resolved(text, &style)]
}

/// Assemble a Vanilla `26.4.1` item tooltip in exact official line order:
/// 1. Title line (rarity color; italic if `custom_name` is set)
/// 2. Enchantments (Roman numerals `I`..`X`, curses in red)
/// 3. Armor trim / Potion effect / Dyed hex color
/// 4. Lore lines (default dark purple + italic)
/// 5. `Unbreakable` (blue)
/// 6. Advanced tooltip (`Durability: X / Y` + dark gray `minecraft:<id>`)
fn slot_group_header(slot_group: u8) -> &'static str {
    match slot_group {
        1 => "When in Main Hand:",
        2 => "When in Off Hand:",
        3 => "When in Hand:",
        4 => "When on Feet:",
        5 => "When on Legs:",
        6 => "When on Body:",
        7 => "When on Head:",
        8 | 9 => "When Equipped:",
        _ => "When Equipped:",
    }
}

pub fn build_item_tooltip(
    item: &ItemDisplayComponents,
    translate_fn: &dyn Fn(&str) -> Option<String>,
) -> RenderedTooltip {
    if item.hide_tooltip {
        return RenderedTooltip {
            lines: Vec::new(),
            durability_bar: item
                .damage
                .zip(item.max_damage)
                .and_then(|(d, m)| durability_bar_color(d, m)),
        };
    }
    let mut lines: Vec<Vec<StyledTextSpan>> = Vec::new();

    // 1. Title line
    let title_base = TextStyle {
        color: Some(item.rarity.color_srgb()),
        italic: Some(item.custom_name.is_some()),
        ..TextStyle::default()
    };
    if let Some(ref custom) = item.custom_name {
        let spans = flatten_text_component_with_base_style(custom, &title_base, translate_fn);
        if !spans.is_empty() {
            lines.push(spans);
        }
    } else if let Some(ref named) = item.item_name {
        let spans = flatten_text_component_with_base_style(named, &title_base, translate_fn);
        if !spans.is_empty() {
            lines.push(spans);
        }
    } else {
        let canon = canonical_item_id(&item.item_id);
        let (ns, path) = canon.split_once(':').unwrap_or(("minecraft", &canon));
        let key = format!("item.{ns}.{path}");
        let label = translate_fn(&key).unwrap_or_else(|| prettify_id(&item.item_id));
        lines.push(vec![StyledTextSpan::from_resolved(label, &title_base)]);
    }

    // 2. Enchantments (comp 13) & Stored Enchantments (comp 46) — independently hideable
    let mut push_ench = |ench_id: &str, level: i32| {
        let canon = canonical_item_id(ench_id);
        let (ns, path) = canon.split_once(':').unwrap_or(("minecraft", &canon));
        let key = format!("enchantment.{ns}.{path}");
        let name = translate_fn(&key).unwrap_or_else(|| prettify_id(ench_id));
        let text = if level == 1 && is_single_level_enchantment(ench_id) {
            name
        } else {
            format!("{name} {}", roman_numeral(level))
        };
        let color = if is_curse_enchantment(ench_id) {
            [0xFF, 0x55, 0x55] // Red
        } else {
            [0xAA, 0xAA, 0xAA] // Gray
        };
        lines.push(plain_line(text, color, false));
    };
    if !item.is_component_hidden(13) {
        for (ench_id, level) in &item.enchantments {
            push_ench(ench_id, *level);
        }
    }
    if !item.is_component_hidden(46) {
        for (ench_id, level) in &item.stored_enchantments {
            push_ench(ench_id, *level);
        }
    }
    if !item.is_component_hidden(47) && !item.charged_projectiles.is_empty() {
        let joined = item
            .charged_projectiles
            .iter()
            .map(|id| prettify_id(id))
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(plain_line(
            format!("Projectile: [{joined}]"),
            [0xAA, 0xAA, 0xAA],
            false,
        ));
    }
    if !item.is_component_hidden(52) && let Some(amp) = item.ominous_bottle_amplifier {
        let lvl = (amp + 1).clamp(1, 5);
        lines.push(plain_line(
            format!("Bad Omen {}", roman_numeral(lvl)),
            [0x55, 0x55, 0xFF],
            false,
        ));
    }
    if !item.is_component_hidden(51)
        && let Some(ref inst) = item.instrument
        && !inst.trim().is_empty()
    {
        lines.push(plain_line(prettify_id(inst), [0xAA, 0xAA, 0xAA], false));
    }
    if !item.is_component_hidden(53)
        && let Some(ref song) = item.jukebox_playable
        && !song.trim().is_empty()
    {
        lines.push(plain_line(prettify_id(song), [0xAA, 0xAA, 0xAA], false));
    }

    // 3. Armor trim / Potion / Dyed color
    if !item.is_component_hidden(59) && let Some(ref trim) = item.armor_trim {
        let header = translate_fn("item.minecraft.smithing_template.upgrade")
            .unwrap_or_else(|| "Upgrade:".to_owned());
        lines.push(plain_line(header, [0xAA, 0xAA, 0xAA], false));
        let trim_rgb = trim.color_rgb.unwrap_or([0xAA, 0xAA, 0xAA]);
        let pat_canon = canonical_item_id(&trim.pattern);
        let (pat_ns, pat_path) = pat_canon
            .split_once(':')
            .unwrap_or(("minecraft", &pat_canon));
        let pat_label = translate_fn(&format!("trim_pattern.{pat_ns}.{pat_path}"))
            .unwrap_or_else(|| prettify_id(&trim.pattern));
        let mat_canon = canonical_item_id(&trim.material);
        let (mat_ns, mat_path) = mat_canon
            .split_once(':')
            .unwrap_or(("minecraft", &mat_canon));
        let mat_label = translate_fn(&format!("trim_material.{mat_ns}.{mat_path}"))
            .unwrap_or_else(|| prettify_id(&trim.material));
        lines.push(plain_line(format!(" {pat_label}"), trim_rgb, false));
        lines.push(plain_line(format!(" {mat_label}"), trim_rgb, false));
    }

    if let Some(ref potion) = item.potion_name {
        if !potion.trim().is_empty() {
            lines.push(plain_line(potion.clone(), [0x55, 0x55, 0xFF], false));
        }
    }

    if !item.is_component_hidden(40) && let Some(rgb24) = item.dyed_color {
        if item.show_advanced_id {
            let hex = format!("Color: #{:06X}", rgb24 & 0x00FF_FFFF);
            lines.push(plain_line(hex, [0x55, 0x55, 0x55], false));
        } else {
            let label = translate_fn("item.dyed").unwrap_or_else(|| "Dyed".to_owned());
            lines.push(plain_line(label, [0xAA, 0xAA, 0xAA], true));
        }
    }

    for layer in item.banner_patterns.iter().take(6) {
        let pat_label = prettify_id(&layer.pattern);
        let col_label = dye_color_name(layer.color);
        lines.push(plain_line(
            format!("{col_label} {pat_label}"),
            [0xAA, 0xAA, 0xAA],
            false,
        ));
    }

    let is_bundle = item.item_id.ends_with("bundle");
    if !item.container.is_empty() && !is_bundle {
        for (entry_id, count) in item.container.iter().take(5) {
            lines.push(plain_line(
                format!("{} x{count}", prettify_id(entry_id)),
                [0xAA, 0xAA, 0xAA],
                false,
            ));
        }
        if item.container.len() > 5 {
            let extra = item.container.len() - 5;
            lines.push(plain_line(
                format!("and {extra} more..."),
                [0xAA, 0xAA, 0xAA],
                true,
            ));
        }
    }

    // 4. Lore lines (Vanilla default: dark_purple + italic)
    let lore_base = TextStyle {
        color: Some([0xAA, 0x00, 0xAA, 255]),
        italic: Some(true),
        ..TextStyle::default()
    };
    for lore_comp in &item.lore {
        let spans = flatten_text_component_with_base_style(lore_comp, &lore_base, translate_fn);
        if !spans.is_empty() {
            lines.push(spans);
        }
    }

    // 5. Unbreakable
    // 4b. Attribute Modifiers (comp 15, grouped by equipment slot)
    if !item.is_component_hidden(15) && !item.attribute_modifiers.is_empty() {
        let mut last_slot: Option<u8> = None;
        for m in &item.attribute_modifiers {
            if m.amount.abs() < 1e-9 {
                continue;
            }
            if last_slot != Some(m.slot_group) {
                lines.push(plain_line(String::new(), [0xAA, 0xAA, 0xAA], false));
                lines.push(plain_line(
                    slot_group_header(m.slot_group).to_owned(),
                    [0xAA, 0xAA, 0xAA],
                    false,
                ));
                last_slot = Some(m.slot_group);
            }
            let attr_label = prettify_id(&m.attribute);
            let sign = if m.amount > 0.0 { "+" } else { "" };
            let text = match m.operation {
                1 | 2 => format!("{sign}{:.0}% {attr_label}", m.amount * 100.0),
                _ => {
                    if (m.amount - m.amount.round()).abs() < 0.01 {
                        format!("{sign}{:.0} {attr_label}", m.amount)
                    } else {
                        format!("{sign}{:.1} {attr_label}", m.amount)
                    }
                }
            };
            let color = if m.amount > 0.0 {
                [0x55, 0x55, 0xFF] // Vanilla blue positive attribute
            } else {
                [0xFF, 0x55, 0x55] // Vanilla red negative attribute
            };
            lines.push(plain_line(text, color, false));
        }
    }

    if item.unbreakable && !item.is_component_hidden(4) {
        let label = translate_fn("item.unbreakable").unwrap_or_else(|| "Unbreakable".to_owned());
        lines.push(plain_line(label, [0x55, 0x55, 0xFF], false));
    }

    // 6. Advanced tooltip: Durability + dark gray canonical item ID
    let durability_bar = match (item.damage, item.max_damage) {
        (Some(dmg), Some(max)) => durability_bar_color(dmg, max),
        _ => None,
    };
    if item.show_advanced_id {
        if let (Some(dmg), Some(max)) = (item.damage, item.max_damage) {
            if max > 0 && dmg > 0 {
                let rem = (max - dmg).clamp(0, max);
                lines.push(plain_line(
                    format!("Durability: {rem} / {max}"),
                    [0xFF, 0xFF, 0xFF],
                    false,
                ));
            }
        }
        if !item.item_id.trim().is_empty() {
            lines.push(plain_line(
                canonical_item_id(&item.item_id),
                [0x55, 0x55, 0x55],
                false,
            ));
        }
        if item.component_count > 0 {
            lines.push(plain_line(
                format!("{} component(s)", item.component_count),
                [0x55, 0x55, 0x55],
                false,
            ));
        }
    }

    RenderedTooltip {
        lines,
        durability_bar,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roman_numerals_and_durability_bar_hsv_boundaries_match_vanilla() {
        assert_eq!(roman_numeral(1), "I");
        assert_eq!(roman_numeral(4), "IV");
        assert_eq!(roman_numeral(5), "V");
        assert_eq!(roman_numeral(9), "IX");
        assert_eq!(roman_numeral(10), "X");

        // Undamaged -> None
        assert!(durability_bar_color(0, 1561).is_none());
        assert!(durability_bar_color(10, 0).is_none());

        // Nearly full -> green (high G, low R)
        let (f_hi, rgb_hi) = durability_bar_color(1, 1000).unwrap();
        assert!(f_hi > 0.99);
        assert_eq!(rgb_hi[1], 255);
        assert!(rgb_hi[0] < 10);

        // Half durability -> yellow [255, 255, 0]
        let (f_mid, rgb_mid) = durability_bar_color(500, 1000).unwrap();
        assert!((f_mid - 0.5).abs() < 1e-5);
        assert_eq!(rgb_mid, [255, 255, 0]);

        // Broken / 0 remaining -> red [255, 0, 0]
        let (f_low, rgb_low) = durability_bar_color(1000, 1000).unwrap();
        assert_eq!(f_low, 0.0);
        assert_eq!(rgb_low, [255, 0, 0]);
    }

    #[test]
    fn build_item_tooltip_assembles_exact_vanilla_line_order_and_styles() {
        let item = ItemDisplayComponents {
            item_id: "netherite_sword".to_owned(),
            custom_name: Some(TextComponent::literal("Excalibur")),
            item_name: None,
            lore: vec![TextComponent::literal("Forged in fire")],
            enchantments: vec![
                ("minecraft:sharpness".to_owned(), 5),
                ("minecraft:vanishing_curse".to_owned(), 1),
            ],
            stored_enchantments: Vec::new(),
            charged_projectiles: Vec::new(),
            ominous_bottle_amplifier: None,
            instrument: None,
            jukebox_playable: None,
            component_count: 0,
            damage: Some(500),
            max_damage: Some(2031),
            unbreakable: true,
            rarity: ItemRarity::Epic,
            dyed_color: Some(0x1E90FF),
            armor_trim: None,
            potion_name: None,
            potion_color: None,
            container: Vec::new(),
            banner_patterns: Vec::new(),
            attribute_modifiers: Vec::new(),
            hide_tooltip: false,
            hidden_components: Vec::new(),
            enchantment_glint_override: None,
            show_advanced_id: true,
            ..Default::default()
        };

        let tip = build_item_tooltip(&item, &|_| None);
        let texts: Vec<String> = tip
            .lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect())
            .collect();

        assert_eq!(
            texts,
            vec![
                "Excalibur",
                "Sharpness V",
                "Vanishing Curse",
                "Color: #1E90FF",
                "Forged in fire",
                "Unbreakable",
                "Durability: 1531 / 2031",
                "minecraft:netherite_sword",
            ]
        );

        // Title: Epic light_purple + italic (custom_name)
        assert_eq!(tip.lines[0][0].color_srgb, ItemRarity::Epic.color_srgb());
        assert!(tip.lines[0][0].italic);
        // Normal enchantment gray; Curse red
        assert_eq!(tip.lines[1][0].color_srgb, [0xAA, 0xAA, 0xAA, 255]);
        assert_eq!(tip.lines[2][0].color_srgb, [0xFF, 0x55, 0x55, 255]);
        // Lore default dark_purple + italic
        assert_eq!(tip.lines[4][0].color_srgb, [0xAA, 0x00, 0xAA, 255]);
        assert!(tip.lines[4][0].italic);
        // Advanced ID dark_gray
        assert_eq!(tip.lines[7][0].color_srgb, [0x55, 0x55, 0x55, 255]);
        assert!(tip.durability_bar.is_some());
    }

    #[test]
    fn tooltip_renders_attribute_modifiers_and_respects_tooltip_display_hiding() {
        let mut item = ItemDisplayComponents {
            item_id: "diamond_sword".to_owned(),
            enchantments: vec![("minecraft:sharpness".to_owned(), 5)],
            attribute_modifiers: vec![
                AttributeModifierDisplay {
                    attribute: "attack_damage".to_owned(),
                    amount: 7.0,
                    operation: 0,
                    slot_group: 1,
                },
                AttributeModifierDisplay {
                    attribute: "movement_speed".to_owned(),
                    amount: 0.10,
                    operation: 1,
                    slot_group: 1,
                },
            ],
            ..Default::default()
        };
        let rendered = build_item_tooltip(&item, &|_| None);
        let texts: Vec<String> = rendered
            .lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect();
        assert!(texts.iter().any(|t| t == "When in Main Hand:"));
        assert!(texts.iter().any(|t| t == "+7 Attack Damage"));
        assert!(texts.iter().any(|t| t == "+10% Movement Speed"));
        assert!(texts.iter().any(|t| t.contains("Sharpness V")));

        // Hide enchantments (13) and attribute_modifiers (15) via tooltip_display
        item.hidden_components = vec![13, 15];
        let hidden = build_item_tooltip(&item, &|_| None);
        let htexts: Vec<String> = hidden
            .lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
            .collect();
        assert!(!htexts.iter().any(|t| t.contains("Sharpness")));
        assert!(!htexts.iter().any(|t| t.contains("Attack Damage")));

        // hide_tooltip suppresses entire tooltip
        item.hide_tooltip = true;
        let suppressed = build_item_tooltip(&item, &|_| None);
        assert!(suppressed.lines.is_empty());
    }

    #[test]
    fn batch2_tooltip_respects_advanced_dyed_stored_ench_and_component_count() {
        let mut item = ItemDisplayComponents {
            item_id: "crossbow".to_owned(),
            dyed_color: Some(0x112233),
            stored_enchantments: vec![("minecraft:mending".to_owned(), 1)],
            charged_projectiles: vec!["minecraft:firework_rocket".to_owned()],
            ominous_bottle_amplifier: Some(2),
            component_count: 5,
            hidden_components: vec![13],
            enchantments: vec![("minecraft:quick_charge".to_owned(), 3)],
            show_advanced_id: false,
            ..Default::default()
        };
        let tip_basic = build_item_tooltip(&item, &|_| None);
        let basic_texts: Vec<String> = tip_basic
            .lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert!(basic_texts.iter().any(|s| s == "Dyed"));
        assert!(!basic_texts.iter().any(|s| s.contains("#112233")));
        assert!(basic_texts.iter().any(|s| s == "Mending"));
        assert!(!basic_texts.iter().any(|s| s.contains("Quick Charge")));
        assert!(basic_texts.iter().any(|s| s.contains("Firework Rocket")));
        assert!(basic_texts.iter().any(|s| s == "Bad Omen III"));

        item.show_advanced_id = true;
        let tip_adv = build_item_tooltip(&item, &|_| None);
        let adv_texts: Vec<String> = tip_adv
            .lines
            .iter()
            .map(|l| l.iter().map(|s| s.text.as_str()).collect())
            .collect();
        assert!(adv_texts.iter().any(|s| s == "Color: #112233"));
        assert!(adv_texts.iter().any(|s| s == "5 component(s)"));
    }
}
