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
    pub show_advanced_id: bool,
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
pub fn build_item_tooltip(
    item: &ItemDisplayComponents,
    translate_fn: &dyn Fn(&str) -> Option<String>,
) -> RenderedTooltip {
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

    // 2. Enchantments
    for (ench_id, level) in &item.enchantments {
        let canon = canonical_item_id(ench_id);
        let (ns, path) = canon.split_once(':').unwrap_or(("minecraft", &canon));
        let key = format!("enchantment.{ns}.{path}");
        let name = translate_fn(&key).unwrap_or_else(|| prettify_id(ench_id));
        let text = if *level == 1 && is_single_level_enchantment(ench_id) {
            name
        } else {
            format!("{name} {}", roman_numeral(*level))
        };
        let color = if is_curse_enchantment(ench_id) {
            [0xFF, 0x55, 0x55] // Red
        } else {
            [0xAA, 0xAA, 0xAA] // Gray
        };
        lines.push(plain_line(text, color, false));
    }

    // 3. Armor trim / Potion / Dyed color
    if let Some(ref trim) = item.armor_trim {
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

    if let Some(rgb24) = item.dyed_color {
        let hex = format!("Color: #{:06X}", rgb24 & 0x00FF_FFFF);
        lines.push(plain_line(hex, [0x55, 0x55, 0x55], false));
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

    if !item.container.is_empty() {
        for (entry_id, count) in item.container.iter().take(4) {
            lines.push(plain_line(
                format!("{} x{count}", prettify_id(entry_id)),
                [0xAA, 0xAA, 0xAA],
                false,
            ));
        }
        if item.container.len() > 4 {
            let extra = item.container.len() - 4;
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
    if item.unbreakable {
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
            show_advanced_id: true,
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
}
