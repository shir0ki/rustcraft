//! Container, inventory slot, item component, recipe book & cooldown packet decoders.

use crate::chunk::{read_f32_be, read_f64_be, read_i32_be, read_i64_be};
use crate::conn::{VanillaClientConn, unpack_block_pos};
use crate::item_components::{
    ArmorTrimDisplay, BannerPatternLayer, ItemDisplayComponents, ItemRarity,
};
use crate::nbt::{read_i16_be, skip_anonymous_nbt};
use crate::text_component::{decode_network_text_component, decode_text_component_lossy};
use crate::{ProtoError, WorldEvent, read_string, read_varint};

/// Authoritative Java `SynchronizePlayerPosition` payload including velocity and relative bitmask flags.
fn vanilla_enchantment_id(network_id: i32) -> String {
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

fn vanilla_potion_info(potion_id: i32) -> (&'static str, u32) {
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

fn vanilla_trim_material(holder_id: i32) -> (&'static str, [u8; 3]) {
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

fn vanilla_trim_pattern(holder_id: i32) -> &'static str {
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

fn vanilla_banner_pattern(holder_id: i32) -> &'static str {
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

/// Skip a Java 1.21.4+/26.4.1 `MobEffectInstance` (`effect_id` + recursive `Details`).
fn skip_mob_effect_details(body: &[u8], c: &mut usize, depth: u8) -> bool {
    if depth > 4 {
        return false;
    }
    if read_varint(body, c).is_err() || read_varint(body, c).is_err() {
        return false;
    }
    // ambient, show_particles, show_icon, has_hidden_effect (4 booleans)
    if *c + 4 > body.len() {
        return false;
    }
    let has_hidden = body[*c + 3] != 0;
    *c += 4;
    if has_hidden {
        skip_mob_effect_details(body, c, depth + 1)
    } else {
        true
    }
}

fn skip_mob_effect_instance(body: &[u8], c: &mut usize) -> bool {
    if read_varint(body, c).is_err() {
        return false;
    }
    skip_mob_effect_details(body, c, 0)
}

fn skip_holder_sound_event(body: &[u8], c: &mut usize) -> bool {
    let Ok(id) = read_varint(body, c) else {
        return false;
    };
    if id == 0 {
        if read_string(body, c, 256).is_err() || *c >= body.len() {
            return false;
        }
        let has_fixed_range = body[*c] != 0;
        *c += 1;
        if has_fixed_range && read_f32_be(body, c).is_err() {
            return false;
        }
    }
    true
}

fn skip_holder_set(body: &[u8], c: &mut usize) -> bool {
    let Ok(kind) = read_varint(body, c) else {
        return false;
    };
    if kind == 0 {
        read_string(body, c, 256).is_ok()
    } else if kind > 0 {
        let count = (kind - 1) as usize;
        if count > 4096 {
            return false;
        }
        for _ in 0..count {
            if read_varint(body, c).is_err() {
                return false;
            }
        }
        true
    } else {
        false
    }
}

fn skip_consume_effect(body: &[u8], c: &mut usize) -> bool {
    let Ok(kind) = read_varint(body, c) else {
        return false;
    };
    match kind {
        0 => {
            // apply_effects: VarInt count + [MobEffectInstance] + f32 probability
            let Ok(cnt) = read_varint(body, c) else {
                return false;
            };
            if !(0..=64).contains(&cnt) {
                return false;
            }
            for _ in 0..cnt {
                if !skip_mob_effect_instance(body, c) {
                    return false;
                }
            }
            read_f32_be(body, c).is_ok()
        }
        1 => {
            // remove_effects: HolderSet<MobEffect>
            skip_holder_set(body, c)
        }
        2 => true,                             // clear_all_effects: 0 bytes
        3 => read_f32_be(body, c).is_ok(),     // teleport_randomly: f32 diameter
        4 => skip_holder_sound_event(body, c), // play_sound: Holder<SoundEvent>
        _ => false,
    }
}

fn skip_firework_explosion(body: &[u8], c: &mut usize) -> bool {
    if read_varint(body, c).is_err() {
        return false;
    }
    let Ok(cc) = read_varint(body, c) else {
        return false;
    };
    if !(0..=256).contains(&cc) {
        return false;
    }
    for _ in 0..cc {
        if read_i32_be(body, c).is_err() {
            return false;
        }
    }
    let Ok(fc) = read_varint(body, c) else {
        return false;
    };
    if !(0..=256).contains(&fc) {
        return false;
    }
    for _ in 0..fc {
        if read_i32_be(body, c).is_err() {
            return false;
        }
    }
    if (*c).checked_add(2).is_none_or(|e| e > body.len()) {
        return false;
    }
    *c += 2; // has_trail, has_twinkle
    true
}

/// Skip a Java 1.21.4+/26.4.1 `BlockPredicate` inside `can_place_on` (11) / `can_break` (14).
fn skip_block_predicate(body: &[u8], c: &mut usize) -> bool {
    if *c >= body.len() {
        return false;
    }
    let has_blocks = body[*c] != 0;
    *c += 1;
    if has_blocks && !skip_holder_set(body, c) {
        return false;
    }
    if *c >= body.len() {
        return false;
    }
    let has_props = body[*c] != 0;
    *c += 1;
    if has_props {
        let Ok(pcnt) = read_varint(body, c) else {
            return false;
        };
        if !(0..=64).contains(&pcnt) {
            return false;
        }
        for _ in 0..pcnt {
            if read_string(body, c, 128).is_err() || *c >= body.len() {
                return false;
            }
            let is_exact = body[*c] != 0;
            *c += 1;
            if is_exact {
                if read_string(body, c, 128).is_err() {
                    return false;
                }
            } else {
                // Ranged property matcher: Opt<String> min + Opt<String> max
                for _ in 0..2 {
                    if *c >= body.len() {
                        return false;
                    }
                    let has_bound = body[*c] != 0;
                    *c += 1;
                    if has_bound && read_string(body, c, 128).is_err() {
                        return false;
                    }
                }
            }
        }
    }
    if *c >= body.len() {
        return false;
    }
    let has_nbt = body[*c] != 0;
    *c += 1;
    !(has_nbt && skip_anonymous_nbt(body, c).is_err())
}

/// Decode Java 26.4.1 / 1.21.4+ Slot Data Components (`added` + `removed` patch) into
/// [`ItemDisplayComponents`]. Returns `(Some(components), parse_ok)` when any display component
/// was decoded; `parse_ok == false` signals an unsupported trailing component so callers can
/// stop scanning further slots safely without corrupting the cursor.
/// Castagnoli CRC32C (polynomial `0x82F63B78`) used by Java 1.21.5+ / 26.4.1 `HashedStack`.
fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0x82F6_3B78u32 & mask);
        }
    }
    !crc
}

pub(super) fn decode_slot_components_26_4_1(
    body: &[u8],
    c: &mut usize,
    depth: u8,
) -> (Option<ItemDisplayComponents>, bool) {
    let Ok(added) = read_varint(body, c) else {
        return (None, false);
    };
    let Ok(removed) = read_varint(body, c) else {
        return (None, false);
    };
    if !(0..=256).contains(&added) || !(0..=256).contains(&removed) {
        return (None, false);
    }
    if added == 0 && removed == 0 {
        return (None, true);
    }
    let mut comp = ItemDisplayComponents {
        component_count: added as usize,
        ..Default::default()
    };
    let mut has_any_display = false;
    let mut parse_ok = true;

    for _ in 0..added {
        let Ok(comp_id) = read_varint(body, c) else {
            parse_ok = false;
            break;
        };
        let comp_val_start = *c;
        match comp_id {
            0 => {
                // custom_data -> anonymous NBT compound/tag
                if skip_anonymous_nbt(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            1 | 19 => {
                // max_stack_size / repair_cost -> VarInt
                if read_varint(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            2 => {
                // max_damage -> VarInt
                let Ok(v) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                comp.max_damage = Some(v);
                has_any_display = true;
            }
            3 => {
                // damage -> VarInt
                let Ok(v) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                comp.damage = Some(v);
                has_any_display = true;
            }
            4 => {
                // unbreakable -> 0 bytes
                comp.unbreakable = true;
                has_any_display = true;
            }
            5 => {
                // custom_name -> Network NBT text component (italicized in tooltip)
                let (tc, _) = decode_network_text_component(body, c);
                comp.custom_name = Some(tc);
                has_any_display = true;
            }
            8 => {
                // item_name -> Network NBT text component
                let (tc, _) = decode_network_text_component(body, c);
                comp.item_name = Some(tc);
                has_any_display = true;
            }
            9 => {
                // lore -> VarInt count of Network NBT text components
                let Ok(lcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&lcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..(lcnt as usize) {
                    let (tc, _) = decode_network_text_component(body, c);
                    comp.lore.push(tc);
                }
                if !comp.lore.is_empty() {
                    has_any_display = true;
                }
            }
            12 => {
                // rarity -> VarInt (0=Common, 1=Uncommon, 2=Rare, 3=Epic)
                let Ok(r) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                comp.rarity = match r {
                    1 => ItemRarity::Uncommon,
                    2 => ItemRarity::Rare,
                    3 => ItemRarity::Epic,
                    _ => ItemRarity::Common,
                };
                has_any_display = true;
            }
            13 | 46 => {
                // enchantments / stored_enchantments -> VarInt count, [VarInt id, VarInt level]
                let Ok(ecnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&ecnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..(ecnt as usize) {
                    let Ok(eid) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    let Ok(lvl) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    comp.enchantments.push((vanilla_enchantment_id(eid), lvl));
                }
                if !parse_ok {
                    break;
                }
                if !comp.enchantments.is_empty() {
                    has_any_display = true;
                }
            }
            15 => {
                // attribute_modifiers -> VarInt count, [VarInt attr_id, Identifier id, f64 amount, VarInt op, VarInt slot_group]
                let Ok(acnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&acnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..acnt {
                    let (Ok(attr_id), Ok(_mod_id), Ok(amount), Ok(op), Ok(slot_grp)) = (
                        read_varint(body, c),
                        read_string(body, c, 256),
                        read_f64_be(body, c),
                        read_varint(body, c),
                        read_varint(body, c),
                    ) else {
                        parse_ok = false;
                        break;
                    };
                    let attr_name = match attr_id {
                        0 => "armor",
                        1 => "armor_toughness",
                        2 => "attack_damage",
                        3 => "attack_knockback",
                        4 => "attack_speed",
                        5 => "block_break_speed",
                        6 => "block_interaction_range",
                        7 => "burning_time",
                        9 => "entity_interaction_range",
                        10 => "fall_damage_multiplier",
                        12 => "flying_speed",
                        14 => "gravity",
                        15 => "jump_strength",
                        16 => "knockback_resistance",
                        17 => "luck",
                        18 => "max_absorption",
                        19 => "max_health",
                        20 => "mining_efficiency",
                        21 => "movement_efficiency",
                        22 => "movement_speed",
                        23 => "oxygen_bonus",
                        24 => "safe_fall_distance",
                        25 => "scale",
                        27 => "step_height",
                        28 => "submerged_mining_speed",
                        29 => "sweeping_damage_ratio",
                        30 => "water_movement_efficiency",
                        _ => "attribute",
                    };
                    comp.attribute_modifiers
                        .push(crate::item_components::AttributeModifierDisplay {
                            attribute: attr_name.to_owned(),
                            amount,
                            operation: op.clamp(0, 2) as u8,
                            slot_group: slot_grp.clamp(0, 10) as u8,
                        });
                    has_any_display = true;
                }
                if !parse_ok {
                    break;
                }
            }
            21 => {
                // enchantment_glint_override -> bool
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                comp.enchantment_glint_override = Some(body[*c] != 0);
                *c += 1;
                has_any_display = true;
            }
            36 => {
                // potion_contents -> opt VarInt potion, opt i32 custom_color, VarInt custom_effects, opt string custom_name
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_potion = body[*c] != 0;
                *c += 1;
                if has_potion {
                    let Ok(pid) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    let (pname, pcol) = vanilla_potion_info(pid);
                    comp.potion_name = Some(pname.to_owned());
                    comp.potion_color = Some(pcol);
                    has_any_display = true;
                }
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_color = body[*c] != 0;
                *c += 1;
                if has_color {
                    let Ok(rgb) = read_i32_be(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    comp.potion_color = Some((rgb as u32) & 0x00FF_FFFF);
                    has_any_display = true;
                }
                let Ok(eff_cnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&eff_cnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..(eff_cnt as usize) {
                    if !skip_mob_effect_instance(body, c) {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_name = body[*c] != 0;
                *c += 1;
                if has_name {
                    let Ok(cname) = read_string(body, c, 256) else {
                        parse_ok = false;
                        break;
                    };
                    comp.potion_name = Some(cname);
                    has_any_display = true;
                }
            }
            40 => {
                // dyed_color -> i32 RGB
                let Ok(rgb) = read_i32_be(body, c) else {
                    parse_ok = false;
                    break;
                };
                comp.dyed_color = Some((rgb as u32) & 0x00FF_FFFF);
                has_any_display = true;
            }
            45 | 58 => {
                // 45: bundle_contents, 58: container (shulker box contents) -> VarInt count + nested Slots
                if depth >= 2 {
                    parse_ok = false;
                    break;
                }
                let Ok(scnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&scnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..(scnt as usize) {
                    let Ok(sub_count) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    if sub_count <= 0 {
                        continue;
                    }
                    let Ok(sub_id) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    comp.container
                        .push((format!("#id:{sub_id}"), sub_count.clamp(1, 64) as u8));
                    let (_, sub_ok) = decode_slot_components_26_4_1(body, c, depth + 1);
                    if !sub_ok {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
                if !comp.container.is_empty() {
                    has_any_display = true;
                }
            }
            59 => {
                // minecraft:trim (26.4.1): Holder<TrimMaterial> + Holder<TrimPattern> (supports inline Holder == 0)
                let Ok(mat) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                let (mat_id, mat_rgb) = if mat == 0 {
                    let Ok(suffix) = read_string(body, c, 256) else {
                        parse_ok = false;
                        break;
                    };
                    let Ok(ov_cnt) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    if !(0..=64).contains(&ov_cnt) {
                        parse_ok = false;
                        break;
                    }
                    for _ in 0..ov_cnt {
                        if read_string(body, c, 256).is_err() || read_string(body, c, 256).is_err()
                        {
                            parse_ok = false;
                            break;
                        }
                    }
                    if !parse_ok {
                        break;
                    }
                    let _ = decode_network_text_component(body, c);
                    (suffix, [0xCC, 0xCC, 0xCC])
                } else {
                    let (id, rgb) = vanilla_trim_material(mat);
                    (id.to_owned(), rgb)
                };
                let Ok(pat) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                let pat_id = if pat == 0 {
                    let Ok(asset_id) = read_string(body, c, 256) else {
                        parse_ok = false;
                        break;
                    };
                    let _ = decode_network_text_component(body, c);
                    if *c >= body.len() {
                        parse_ok = false;
                        break;
                    }
                    *c += 1; // decal bool
                    asset_id
                } else {
                    vanilla_trim_pattern(pat).to_owned()
                };
                comp.armor_trim = Some(ArmorTrimDisplay {
                    pattern: pat_id,
                    material: mat_id,
                    color_rgb: Some(mat_rgb),
                });
                has_any_display = true;
            }
            6 | 29 | 57 => {
                // item_model / damage_resistant -> Identifier string
                if read_string(body, c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            16 => {
                // custom_model_data (1.21.4+ / 26.4.1): floats[], flags[], strings[], colors[]
                let Ok(fc) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&fc) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..fc {
                    if read_f32_be(body, c).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
                let Ok(bc) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&bc) || *c + (bc as usize) > body.len() {
                    parse_ok = false;
                    break;
                }
                *c += bc as usize;
                let Ok(sc) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&sc) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..sc {
                    if read_string(body, c, 256).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
                let Ok(cc) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&cc) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..cc {
                    if read_i32_be(body, c).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            17 | 20 | 32 => {
                // hide_additional_tooltip / creative_slot_lock / intangible_projectile -> 0 bytes
            }
            18 => {
                // hide_tooltip -> 0 bytes
                comp.hide_tooltip = true;
                has_any_display = true;
            }
            22 | 43 | 60 | 61 | 62 | 63 | 64 | 65 | 66 | 67 | 74 | 75 => {
                // NBT-backed components (entity_data, block_entity_data, map_decorations, lock, container_loot, etc.)
                if skip_anonymous_nbt(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            23 => {
                // food -> VarInt nutrition, f32 saturation, bool can_always_eat
                if read_varint(body, c).is_err()
                    || read_f32_be(body, c).is_err()
                    || *c >= body.len()
                {
                    parse_ok = false;
                    break;
                }
                *c += 1;
            }
            34 | 42 | 44 | 69 => {
                // enchantable / map_id / map_post_processing / base_color -> VarInt
                if read_varint(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            52 => {
                // ominous_bottle_amplifier -> VarInt (0..=4)
                let Ok(amp) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                comp.ominous_bottle_amplifier = Some(amp);
                has_any_display = true;
            }
            41 => {
                // map_color -> i32 RGB
                if read_i32_be(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            47 => {
                // charged_projectiles -> VarInt count + nested Slots
                if depth >= 2 {
                    parse_ok = false;
                    break;
                }
                let Ok(scnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&scnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..scnt {
                    let Ok(sub_count) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    if sub_count <= 0 {
                        continue;
                    }
                    let Ok(sub_id) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    comp.charged_projectiles.push(format!("#id:{sub_id}"));
                    has_any_display = true;
                    let (_, sub_ok) = decode_slot_components_26_4_1(body, c, depth + 1);
                    if !sub_ok {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            68 => {
                // banner_patterns (26.4.1): VarInt count + [Holder<BannerPattern>, VarInt dye_color]
                let Ok(lcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&lcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..(lcnt as usize) {
                    let Ok(holder) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    let pattern = if holder == 0 {
                        let Ok(asset_id) = read_string(body, c, 256) else {
                            parse_ok = false;
                            break;
                        };
                        let Ok(_translation_key) = read_string(body, c, 256) else {
                            parse_ok = false;
                            break;
                        };
                        asset_id
                    } else {
                        vanilla_banner_pattern(holder).to_owned()
                    };
                    let Ok(dye) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    comp.banner_patterns.push(BannerPatternLayer {
                        pattern,
                        color: dye.clamp(0, 15) as u8,
                    });
                }
                if !parse_ok {
                    break;
                }
                if !comp.banner_patterns.is_empty() {
                    has_any_display = true;
                }
            }
            70 => {
                // pot_decorations -> VarInt count + VarInt item IDs
                let Ok(pcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=16).contains(&pcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..pcnt {
                    if read_varint(body, c).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            72 => {
                // block_state -> VarInt count + (String key, String value)
                let Ok(bcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&bcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..bcnt {
                    if read_string(body, c, 128).is_err() || read_string(body, c, 128).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            7 => {
                // tooltip_style -> Identifier string
                if read_string(body, c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            10 => {
                // tooltip_display -> bool hide_tooltip + VarInt hidden_count + [VarInt comp_id]
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                comp.hide_tooltip = body[*c] != 0;
                *c += 1;
                let Ok(hcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&hcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..hcnt {
                    let Ok(hid) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    comp.hidden_components.push(hid);
                }
                if !parse_ok {
                    break;
                }
                if comp.hide_tooltip || !comp.hidden_components.is_empty() {
                    has_any_display = true;
                }
            }
            24 => {
                // consumable -> f32 consume_seconds, VarInt animation, Holder<SoundEvent>, bool particles, VarInt effects + [ConsumeEffect]
                if read_f32_be(body, c).is_err()
                    || read_varint(body, c).is_err()
                    || !skip_holder_sound_event(body, c)
                    || *c >= body.len()
                {
                    parse_ok = false;
                    break;
                }
                *c += 1;
                let Ok(ecnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&ecnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..ecnt {
                    if !skip_consume_effect(body, c) {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            25 => {
                // use_remainder -> nested Slot
                if depth >= 2 {
                    parse_ok = false;
                    break;
                }
                let Ok(sub_count) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if sub_count > 0 {
                    if read_varint(body, c).is_err() {
                        parse_ok = false;
                        break;
                    }
                    let (_, sub_ok) = decode_slot_components_26_4_1(body, c, depth + 1);
                    if !sub_ok {
                        parse_ok = false;
                        break;
                    }
                }
            }
            26 => {
                // use_cooldown -> f32 seconds, Opt<Identifier> cooldown_group
                if read_f32_be(body, c).is_err() || *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_group = body[*c] != 0;
                *c += 1;
                if has_group && read_string(body, c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            28 => {
                // tool -> VarInt rules + [HolderSet, Opt<f32>, Opt<bool>], f32 default_mining_speed, VarInt damage_per_block, bool can_destroy_in_creative
                let Ok(rcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=128).contains(&rcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..rcnt {
                    if !skip_holder_set(body, c) || *c >= body.len() {
                        parse_ok = false;
                        break;
                    }
                    let has_speed = body[*c] != 0;
                    *c += 1;
                    if has_speed && read_f32_be(body, c).is_err() {
                        parse_ok = false;
                        break;
                    }
                    if *c >= body.len() {
                        parse_ok = false;
                        break;
                    }
                    let has_correct = body[*c] != 0;
                    *c += 1;
                    if has_correct {
                        if *c >= body.len() {
                            parse_ok = false;
                            break;
                        }
                        *c += 1;
                    }
                }
                if !parse_ok
                    || read_f32_be(body, c).is_err()
                    || read_varint(body, c).is_err()
                    || *c >= body.len()
                {
                    parse_ok = false;
                    break;
                }
                *c += 1; // can_destroy_blocks_in_creative
            }
            30 => {
                // weapon -> VarInt item_damage_per_attack, f32 disable_blocking_for_seconds
                if read_varint(body, c).is_err() || read_f32_be(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            31 => {
                // equippable -> VarInt slot, Holder<SoundEvent>, Opt<Identifier> asset_id, Opt<Identifier> camera_overlay, Opt<HolderSet> allowed_entities, 4 bools
                if read_varint(body, c).is_err() || !skip_holder_sound_event(body, c) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..2 {
                    if *c >= body.len() {
                        parse_ok = false;
                        break;
                    }
                    let has = body[*c] != 0;
                    *c += 1;
                    if has && read_string(body, c, 256).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok || *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_entities = body[*c] != 0;
                *c += 1;
                if has_entities && !skip_holder_set(body, c) {
                    parse_ok = false;
                    break;
                }
                if (*c).checked_add(4).is_none_or(|e| e > body.len()) {
                    parse_ok = false;
                    break;
                }
                *c += 4; // dispensable, swappable, damage_on_hurt, equip_on_interact
            }
            33 => {
                // glider -> 0 bytes
            }
            35 => {
                // death_protection -> VarInt count + [ConsumeEffect]
                let Ok(ecnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&ecnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..ecnt {
                    if !skip_consume_effect(body, c) {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            37 => {
                // blocks_attacks -> f32 delay, f32 disable_scale, VarInt reductions, item_damage(3*f32), Opt<Id> bypassed_by, Opt<Sound>, Opt<Sound>
                if read_f32_be(body, c).is_err() || read_f32_be(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
                let Ok(rcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&rcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..rcnt {
                    if read_f32_be(body, c).is_err() || *c >= body.len() {
                        parse_ok = false;
                        break;
                    }
                    let has_type = body[*c] != 0;
                    *c += 1;
                    if has_type && !skip_holder_set(body, c) {
                        parse_ok = false;
                        break;
                    }
                    if read_f32_be(body, c).is_err() || read_f32_be(body, c).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok
                    || read_f32_be(body, c).is_err()
                    || read_f32_be(body, c).is_err()
                    || read_f32_be(body, c).is_err()
                    || *c >= body.len()
                {
                    parse_ok = false;
                    break;
                }
                let has_bypass = body[*c] != 0;
                *c += 1;
                if has_bypass && read_string(body, c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
                for _ in 0..2 {
                    if *c >= body.len() {
                        parse_ok = false;
                        break;
                    }
                    let has_snd = body[*c] != 0;
                    *c += 1;
                    if has_snd && !skip_holder_sound_event(body, c) {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            48 => {
                // writable_book_content -> VarInt pages + [raw: String, Opt<String> filtered]
                let Ok(pcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&pcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..pcnt {
                    if read_string(body, c, 4096).is_err() || *c >= body.len() {
                        parse_ok = false;
                        break;
                    }
                    let has_filt = body[*c] != 0;
                    *c += 1;
                    if has_filt && read_string(body, c, 4096).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            49 => {
                // written_book_content -> title(raw, Opt<filtered>), author, VarInt generation, pages(TextComp, Opt<TextComp>), bool resolved
                if read_string(body, c, 256).is_err() || *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_filt_title = body[*c] != 0;
                *c += 1;
                if has_filt_title && read_string(body, c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
                if read_string(body, c, 256).is_err() || read_varint(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
                let Ok(pcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&pcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..pcnt {
                    let _ = decode_network_text_component(body, c);
                    if *c >= body.len() {
                        parse_ok = false;
                        break;
                    }
                    let has_filt = body[*c] != 0;
                    *c += 1;
                    if has_filt {
                        let _ = decode_network_text_component(body, c);
                    }
                }
                if !parse_ok || *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                *c += 1; // resolved bool
            }
            51 => {
                // instrument -> Holder<Instrument>
                let Ok(holder) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if holder == 0 {
                    if !skip_holder_sound_event(body, c)
                        || read_f32_be(body, c).is_err()
                        || read_f32_be(body, c).is_err()
                    {
                        parse_ok = false;
                        break;
                    }
                    let _ = decode_network_text_component(body, c);
                }
            }
            53 => {
                // jukebox_playable -> bool direct_mode, if true Holder<JukeboxSong> else Identifier
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let direct_mode = body[*c] != 0;
                *c += 1;
                if direct_mode {
                    let Ok(holder) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    if holder == 0 {
                        if !skip_holder_sound_event(body, c) {
                            parse_ok = false;
                            break;
                        }
                        let _ = decode_network_text_component(body, c);
                        if read_f32_be(body, c).is_err() || read_varint(body, c).is_err() {
                            parse_ok = false;
                            break;
                        }
                    }
                } else if read_string(body, c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            54 => {
                // firework_explosion
                if !skip_firework_explosion(body, c) {
                    parse_ok = false;
                    break;
                }
            }
            55 => {
                // fireworks -> VarInt flight_duration, VarInt count + [FireworkExplosion]
                if read_varint(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
                let Ok(ecnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&ecnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..ecnt {
                    if !skip_firework_explosion(body, c) {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            56 => {
                // minecraft:profile -> Opt<String> name, Opt<UUID(16)>, VarInt props + [name, value, Opt<signature>]
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_name = body[*c] != 0;
                *c += 1;
                if has_name {
                    let Ok(pname) = read_string(body, c, 64) else {
                        parse_ok = false;
                        break;
                    };
                    if comp.item_name.is_none() && !pname.is_empty() {
                        comp.item_name = Some(crate::text_component::TextComponent::literal(
                            format!("{pname}'s Head"),
                        ));
                        has_any_display = true;
                    }
                }
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_uuid = body[*c] != 0;
                *c += 1;
                if has_uuid {
                    if (*c).checked_add(16).is_none_or(|e| e > body.len()) {
                        parse_ok = false;
                        break;
                    }
                    *c += 16;
                }
                let Ok(pcnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&pcnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..pcnt {
                    if read_string(body, c, 256).is_err()
                        || read_string(body, c, 32767).is_err()
                        || *c >= body.len()
                    {
                        parse_ok = false;
                        break;
                    }
                    let has_sig = body[*c] != 0;
                    *c += 1;
                    if has_sig && read_string(body, c, 32767).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            11 | 14 => {
                // can_place_on (11) / can_break (14): AdventureModePredicate (VarInt count + [BlockPredicate])
                let Ok(cnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=256).contains(&cnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..cnt {
                    if !skip_block_predicate(body, c) {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            27 => {
                // repairable -> HolderSet<Item>
                if !skip_holder_set(body, c) {
                    parse_ok = false;
                    break;
                }
            }
            38 => {
                // potion_duration_scale -> f32
                if read_f32_be(body, c).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            39 => {
                // suspicious_stew_effects -> VarInt count + [VarInt effect_id, VarInt duration]
                let Ok(cnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&cnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..cnt {
                    if read_varint(body, c).is_err() || read_varint(body, c).is_err() {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            50 => {
                // provides_trim_material -> EitherHolder (bool direct_mode; true => Holder<TrimMaterial>, false => Identifier)
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let direct = body[*c] != 0;
                *c += 1;
                if direct {
                    let Ok(holder) = read_varint(body, c) else {
                        parse_ok = false;
                        break;
                    };
                    if holder == 0 {
                        // Inline TrimMaterial: asset_name, VarInt item_id, f32 model_index, overrides, description
                        if read_string(body, c, 256).is_err()
                            || read_varint(body, c).is_err()
                            || read_f32_be(body, c).is_err()
                        {
                            parse_ok = false;
                            break;
                        }
                        let Ok(ov) = read_varint(body, c) else {
                            parse_ok = false;
                            break;
                        };
                        if !(0..=64).contains(&ov) {
                            parse_ok = false;
                            break;
                        }
                        for _ in 0..ov {
                            if read_string(body, c, 256).is_err()
                                || read_string(body, c, 256).is_err()
                            {
                                parse_ok = false;
                                break;
                            }
                        }
                        if !parse_ok || skip_anonymous_nbt(body, c).is_err() {
                            parse_ok = false;
                            break;
                        }
                    }
                } else if read_string(body, c, 256).is_err() {
                    parse_ok = false;
                    break;
                }
            }
            71 => {
                // lodestone_tracker -> Opt<(Identifier dimension, i64 packed_pos)> + bool tracked
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                let has_pos = body[*c] != 0;
                *c += 1;
                if has_pos
                    && (read_string(body, c, 256).is_err() || read_i64_be(body, c).is_err())
                {
                    parse_ok = false;
                    break;
                }
                if *c >= body.len() {
                    parse_ok = false;
                    break;
                }
                *c += 1; // tracked
            }
            73 => {
                // bees -> VarInt count + [Anonymous NBT entity_data, VarInt ticks_in_hive, VarInt min_ticks_in_hive]
                let Ok(cnt) = read_varint(body, c) else {
                    parse_ok = false;
                    break;
                };
                if !(0..=64).contains(&cnt) {
                    parse_ok = false;
                    break;
                }
                for _ in 0..cnt {
                    if skip_anonymous_nbt(body, c).is_err()
                        || read_varint(body, c).is_err()
                        || read_varint(body, c).is_err()
                    {
                        parse_ok = false;
                        break;
                    }
                }
                if !parse_ok {
                    break;
                }
            }
            other => {
                // Unimplemented/exotic component ID: stop scanning trailing bytes safely without disconnecting.
                log::debug!("[rc-proto] skipping unsupported item data component id={other}");
                parse_ok = false;
                break;
            }
        }
        if parse_ok && *c >= comp_val_start && *c <= body.len() {
            let hash = crc32c(&body[comp_val_start..*c]) as i32;
            comp.added_component_hashes.push((comp_id, hash));
        }
    }

    if parse_ok {
        for _ in 0..removed.clamp(0, 256) {
            let Ok(rem_id) = read_varint(body, c) else {
                parse_ok = false;
                break;
            };
            comp.removed_component_ids.push(rem_id);
        }
    }

    let has_any = has_any_display
        || !comp.added_component_hashes.is_empty()
        || !comp.removed_component_ids.is_empty();
    (if has_any { Some(comp) } else { None }, parse_ok)
}

impl VanillaClientConn {
    fn decode_slot_display_item_id(
        body: &[u8],
        c: &mut usize,
        depth: u8,
    ) -> Result<Option<i32>, ProtoError> {
        if depth > 6 {
            return Err(ProtoError::UnexpectedEof);
        }
        let kind = read_varint(body, c)?;
        match kind {
            0 | 1 => Ok(None), // empty, any_fuel
            2 => {
                let item_id = read_varint(body, c)?;
                Ok(Some(item_id))
            }
            3 => {
                let cnt = read_varint(body, c)?;
                if cnt <= 0 {
                    Ok(None)
                } else {
                    let item_id = read_varint(body, c)?;
                    let (_, ok) = decode_slot_components_26_4_1(body, c, 0);
                    if !ok {
                        return Err(ProtoError::UnexpectedEof);
                    }
                    Ok(Some(item_id))
                }
            }
            4 => {
                let _ = read_string(body, c, 32767)?;
                Ok(None)
            }
            5 => {
                let base = Self::decode_slot_display_item_id(body, c, depth + 1)?;
                let _ = Self::decode_slot_display_item_id(body, c, depth + 1)?;
                let _ = Self::decode_slot_display_item_id(body, c, depth + 1)?;
                Ok(base)
            }
            6 => {
                let input = Self::decode_slot_display_item_id(body, c, depth + 1)?;
                let _ = Self::decode_slot_display_item_id(body, c, depth + 1)?;
                Ok(input)
            }
            7 => {
                let n = read_varint(body, c)?.clamp(0, 64) as usize;
                let mut first = None;
                for _ in 0..n {
                    let item = Self::decode_slot_display_item_id(body, c, depth + 1)?;
                    if first.is_none() {
                        first = item;
                    }
                }
                Ok(first)
            }
            _ => Err(ProtoError::UnexpectedEof),
        }
    }

    /// Decode a Java 1.21.2+ / 26.4.1 `RecipeDisplay` and return its result item ID if any.
    fn decode_recipe_display_result(body: &[u8], c: &mut usize) -> Result<Option<i32>, ProtoError> {
        let kind = read_varint(body, c)?;
        match kind {
            0 => {
                let n = read_varint(body, c)?.clamp(0, 32) as usize;
                for _ in 0..n {
                    let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                }
                let res = Self::decode_slot_display_item_id(body, c, 0)?;
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                Ok(res)
            }
            1 => {
                let _w = read_varint(body, c)?;
                let _h = read_varint(body, c)?;
                let n = read_varint(body, c)?.clamp(0, 32) as usize;
                for _ in 0..n {
                    let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                }
                let res = Self::decode_slot_display_item_id(body, c, 0)?;
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                Ok(res)
            }
            2 => {
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                let res = Self::decode_slot_display_item_id(body, c, 0)?;
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                let _dur = read_varint(body, c)?;
                let _exp = read_f32_be(body, c)?;
                Ok(res)
            }
            3 => {
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                let res = Self::decode_slot_display_item_id(body, c, 0)?;
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                Ok(res)
            }
            4 => {
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                let res = Self::decode_slot_display_item_id(body, c, 0)?;
                let _ = Self::decode_slot_display_item_id(body, c, 0)?;
                Ok(res)
            }
            _ => Err(ProtoError::UnexpectedEof),
        }
    }

    /// N24 (v193): Decode `RecipeBookAdd` (`0x4C` on protocol 779).
    pub fn parse_recipe_book_add_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let count = read_varint(body, &mut c)?.clamp(0, 4096) as usize;
        let mut entries = Vec::with_capacity(count.min(256));
        for _ in 0..count {
            let Ok(display_id) = read_varint(body, &mut c) else {
                break;
            };
            let result_item_id = match Self::decode_recipe_display_result(body, &mut c) {
                Ok(id) => id,
                Err(_) => {
                    entries.push(crate::RecipeBookEntry {
                        display_id,
                        category_id: 0,
                        group_id: None,
                        result_item_id: None,
                        show_notification: false,
                        highlight: false,
                    });
                    break;
                }
            };
            let raw_group = match read_varint(body, &mut c) {
                Ok(v) => v,
                Err(_) => break,
            };
            let group_id = if raw_group > 0 {
                Some(raw_group - 1)
            } else {
                None
            };
            let category_id = match read_varint(body, &mut c) {
                Ok(v) => v,
                Err(_) => break,
            };
            if c >= body.len() {
                break;
            }
            let has_ingredients = body[c] != 0;
            c += 1;
            if has_ingredients {
                let ing_count = match read_varint(body, &mut c) {
                    Ok(v) => v.clamp(0, 32) as usize,
                    Err(_) => break,
                };
                let mut ing_ok = true;
                for _ in 0..ing_count {
                    let Ok(holder_type) = read_varint(body, &mut c) else {
                        ing_ok = false;
                        break;
                    };
                    if holder_type == 0 {
                        if read_string(body, &mut c, 32767).is_err() {
                            ing_ok = false;
                            break;
                        }
                    } else {
                        let id_count = (holder_type - 1).clamp(0, 256) as usize;
                        for _ in 0..id_count {
                            if read_varint(body, &mut c).is_err() {
                                ing_ok = false;
                                break;
                            }
                        }
                        if !ing_ok {
                            break;
                        }
                    }
                }
                if !ing_ok {
                    break;
                }
            }
            let flags = body.get(c).copied().unwrap_or(0);
            if c < body.len() {
                c += 1;
            }
            entries.push(crate::RecipeBookEntry {
                display_id,
                category_id,
                group_id,
                result_item_id,
                show_notification: (flags & 0x01) != 0,
                highlight: (flags & 0x02) != 0,
            });
        }
        let replace = c < body.len() && body[c] != 0;
        Ok(WorldEvent::RecipeBookAdd { entries, replace })
    }

    /// N24 (v193): Decode `RecipeBookRemove` (`0x4D` on protocol 779).
    pub fn parse_recipe_book_remove_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let count = read_varint(body, &mut c)?.clamp(0, 4096) as usize;
        let mut display_ids = Vec::with_capacity(count.min(256));
        for _ in 0..count {
            let Ok(id) = read_varint(body, &mut c) else {
                break;
            };
            display_ids.push(id);
        }
        Ok(WorldEvent::RecipeBookRemove { display_ids })
    }

    /// N24 (v193): Decode `RecipeBookSettings` (`0x4E` on protocol 779).
    pub fn parse_recipe_book_settings_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        if body.len() < 8 {
            return Err(ProtoError::UnexpectedEof);
        }
        Ok(WorldEvent::RecipeBookSettings {
            crafting_open: body[0] != 0,
            crafting_filtered: body[1] != 0,
            furnace_open: body[2] != 0,
            furnace_filtered: body[3] != 0,
            blast_furnace_open: body[4] != 0,
            blast_furnace_filtered: body[5] != 0,
            smoker_open: body[6] != 0,
            smoker_filtered: body[7] != 0,
        })
    }

    /// Decode `ClientboundMerchantOffersPacket` (`0x32` on 769, `0x36` on 779).
    fn parse_merchant_offers_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let window_id = read_varint(body, &mut c)?;
        let mut offers = Vec::new();
        let Ok(raw_count) = read_varint(body, &mut c) else {
            return Ok(WorldEvent::MerchantOffers { window_id, offers });
        };
        let count = raw_count.clamp(0, 64) as usize;
        for _ in 0..count {
            let Ok(cost_a_id) = read_varint(body, &mut c) else { break };
            let Ok(cost_a_count) = read_varint(body, &mut c) else { break };
            // DataComponentPredicate on ItemCost: count of exact component matchers
            let Ok(cost_a_preds) = read_varint(body, &mut c) else { break };
            if cost_a_preds != 0 {
                // Non-empty predicate components have variable wire format; stop cleanly without corrupting prior offers.
                break;
            }
            let Ok(result_count) = read_varint(body, &mut c) else { break };
            let result_id = if result_count > 0 {
                let Ok(id) = read_varint(body, &mut c) else { break };
                let (_, ok) = decode_slot_components_26_4_1(body, &mut c, 0);
                if !ok {
                    break;
                }
                id
            } else {
                0
            };
            if c >= body.len() {
                break;
            }
            let has_cost_b = body[c] != 0;
            c += 1;
            if has_cost_b {
                if read_varint(body, &mut c).is_err() || read_varint(body, &mut c).is_err() {
                    break;
                }
                let Ok(cost_b_preds) = read_varint(body, &mut c) else { break };
                if cost_b_preds != 0 {
                    break;
                }
            }
            // out_of_stock(1B) + uses(4B) + max_uses(4B) + xp(4B) + special_price_diff(4B) + price_mult(4B) + demand(4B) = 25B
            if c + 25 > body.len() {
                break;
            }
            c += 1; // out_of_stock
            let uses = i32::from_be_bytes([body[c], body[c + 1], body[c + 2], body[c + 3]]);
            c += 4;
            let max_uses = i32::from_be_bytes([body[c], body[c + 1], body[c + 2], body[c + 3]]);
            c += 20; // max_uses(4) + xp(4) + special_price_diff(4) + price_multiplier(4) + demand(4)
            offers.push((cost_a_id, cost_a_count, result_id, result_count, uses, max_uses));
        }
        Ok(WorldEvent::MerchantOffers { window_id, offers })
    }

    /// Decode a common Play packet into our version-agnostic `WorldEvent`.
    pub(super) fn parse_inventory_event_779(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        if let Some(ev) = Self::decode_common_inventory_packet(packet_id, body, &mut c)? {
            return Ok(Some(ev));
        }
        match packet_id {
            0x36 => {
                // merchant_offers (26.4.1 official)
                Ok(Some(Self::parse_merchant_offers_packet(body)?))
            }
            0x3C => {
                // open_book (26.4.1 official): hand (VarInt)
                let hand = read_varint(body, &mut c)?;
                Ok(Some(WorldEvent::OpenBook { hand }))
            }
            0x3D => {
                // open_screen (26.4.1): window_id (VarInt), window_type (VarInt), title (NBT text)
                let window_id = read_varint(body, &mut c)?;
                let window_type = read_varint(body, &mut c)?;
                let title = crate::text_component::read_nbt_text_component(body, &mut c)
                    .unwrap_or_default();
                Ok(Some(WorldEvent::ContainerOpen {
                    window_id,
                    window_type,
                    title,
                }))
            }
            0x3E => {
                // open_sign_editor (26.4.1 official): pos (i64 packed), is_front (bool)
                let (x, y, z) = unpack_block_pos(read_i64_be(body, &mut c)?);
                let is_front = body.get(c).copied().unwrap_or(1) != 0;
                Ok(Some(WorldEvent::OpenSignEditor { x, y, z, is_front }))
            }
            0x63 => {
                // set_cursor_item (26.4.1 official): Slot
                Ok(Some(Self::parse_set_cursor_item_packet(body)?))
            }
            0x6C => {
                // set_held_slot (26.4.1): slot (VarInt)
                let slot = read_varint(body, &mut c)?.clamp(0, 8) as u8;
                Ok(Some(WorldEvent::HeldSlotUpdate { slot }))
            }
            0x6F => {
                // set_player_inventory (26.4.1 official): slot (VarInt 0..=40), Slot
                Ok(Some(Self::parse_set_player_inventory_packet(body)?))
            }
            _ => Ok(None),
        }
    }

    /// Shared decoder for inventory packets whose wire format is identical across Java 1.21.4+ and 26.4.1.
    fn decode_common_inventory_packet(
        packet_id: i32,
        body: &[u8],
        c: &mut usize,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        match packet_id {
            0x12 => {
                let window_id = read_varint(body, c)?;
                Ok(Some(WorldEvent::ContainerClose { window_id }))
            }
            0x13 => {
                let window_id = read_varint(body, c)?;
                let state_id = read_varint(body, c)?;
                let raw_count = read_varint(body, c)?;
                if raw_count < 0 {
                    return Err(ProtoError::UnexpectedEof);
                }
                let count = raw_count.min(128) as usize;
                let mut slots = Vec::with_capacity(count);
                let mut slot_components = Vec::with_capacity(count);
                let mut slots_ok = true;
                for _ in 0..count {
                    let Ok(item_count) = read_varint(body, c) else {
                        slots_ok = false;
                        break;
                    };
                    if item_count <= 0 {
                        slots.push((0, 0));
                        slot_components.push(None);
                    } else {
                        let Ok(item_id) = read_varint(body, c) else {
                            slots_ok = false;
                            break;
                        };
                        let (comps, ok) = decode_slot_components_26_4_1(body, c, 0);
                        slots.push((item_count, item_id));
                        slot_components.push(comps);
                        if !ok {
                            slots_ok = false;
                            break;
                        }
                    }
                }
                // Only decode `carried` when all preceding slots decoded cleanly; otherwise
                // `c` is desynced inside an unknown component and would yield garbage.
                let (carried, carried_components) = if slots_ok && *c < body.len() {
                    match read_varint(body, c) {
                        Ok(cnt) if cnt > 0 => match read_varint(body, c) {
                            Ok(id) => {
                                let (comps, _) = decode_slot_components_26_4_1(body, c, 0);
                                ((cnt, id), comps)
                            }
                            Err(_) => ((0, 0), None),
                        },
                        _ => ((0, 0), None),
                    }
                } else {
                    ((0, 0), None)
                };
                Ok(Some(WorldEvent::ContainerSetContent {
                    window_id,
                    state_id,
                    slots,
                    slot_components,
                    carried,
                    carried_components,
                }))
            }
            0x14 => {
                let window_id = read_varint(body, c)?;
                let property = read_i16_be(body, c)?;
                let value = read_i16_be(body, c)?;
                Ok(Some(WorldEvent::ContainerSetData {
                    window_id,
                    property,
                    value,
                }))
            }
            0x15 => {
                let window_id = read_varint(body, c)?;
                let state_id = read_varint(body, c)?;
                let slot = read_i16_be(body, c)?;
                let item_count = read_varint(body, c)?;
                let (item_id, components) = if item_count > 0 {
                    let id = read_varint(body, c)?;
                    let comps = if *c < body.len() {
                        decode_slot_components_26_4_1(body, c, 0).0
                    } else {
                        None
                    };
                    (id, comps)
                } else {
                    (0, None)
                };
                Ok(Some(WorldEvent::ContainerSetSlot {
                    window_id,
                    state_id,
                    slot,
                    item_count,
                    item_id,
                    components,
                }))
            }
            0x17 => {
                let cooldown_group = read_string(body, c, 32767)?;
                let ticks = read_varint(body, c)?;
                Ok(Some(WorldEvent::SetCooldown {
                    cooldown_group,
                    ticks,
                }))
            }
            _ => Ok(None),
        }
    }

    pub(super) fn parse_inventory_event(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        if let Some(ev) = Self::decode_common_inventory_packet(packet_id, body, &mut c)? {
            return Ok(Some(ev));
        }
        match packet_id {
            0x34 => {
                // OpenScreen (Java): window_id (VarInt), window_type (VarInt), title (Network NBT)
                let window_id = read_varint(body, &mut c)?;
                let window_type = read_varint(body, &mut c)?;
                let title = decode_text_component_lossy(body, &mut c);
                Ok(Some(WorldEvent::ContainerOpen {
                    window_id,
                    window_type,
                    title,
                }))
            }
            0x32 => {
                // MerchantOffers (1.21.4): window_id, offers[]
                Ok(Some(Self::parse_merchant_offers_packet(body)?))
            }
            0x33 => {
                // OpenBook (Java Play S2C): hand (VarInt)
                let hand = read_varint(body, &mut c).unwrap_or(0);
                Ok(Some(WorldEvent::OpenBook { hand }))
            }
            0x35 => {
                // OpenSignEditor (Java Play S2C): pos (i64 packed), is_front (bool)
                let packed = read_i64_be(body, &mut c)?;
                let (x, y, z) = unpack_block_pos(packed);
                let is_front = c < body.len() && body[c] != 0;
                Ok(Some(WorldEvent::OpenSignEditor { x, y, z, is_front }))
            }
            0x5A => {
                // SetCursorItem (1.21.4): Slot
                Ok(Some(Self::parse_set_cursor_item_packet(body)?))
            }
            0x63 => {
                // SetHeldSlot (1.21.4): slot (VarInt 0..=8)
                let slot = read_varint(body, &mut c)?.clamp(0, 8) as u8;
                Ok(Some(WorldEvent::HeldSlotUpdate { slot }))
            }
            0x66 => {
                // SetPlayerInventory (1.21.4): slot (VarInt 0..=40), Slot
                Ok(Some(Self::parse_set_player_inventory_packet(body)?))
            }
            _ => Ok(None),
        }
    }

    fn parse_set_cursor_item_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let item_count = read_varint(body, &mut c)?;
        let (item_id, components) = if item_count > 0 {
            let id = read_varint(body, &mut c)?;
            let comps = if c < body.len() {
                decode_slot_components_26_4_1(body, &mut c, 0).0
            } else {
                None
            };
            (id, comps)
        } else {
            (0, None)
        };
        Ok(WorldEvent::ContainerSetSlot {
            window_id: -1,
            state_id: 0,
            slot: -1,
            item_count,
            item_id,
            components,
        })
    }

    fn parse_set_player_inventory_packet(body: &[u8]) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let slot = read_varint(body, &mut c)?;
        let item_count = read_varint(body, &mut c)?;
        let (item_id, components) = if item_count > 0 {
            let id = read_varint(body, &mut c)?;
            let comps = if c < body.len() {
                decode_slot_components_26_4_1(body, &mut c, 0).0
            } else {
                None
            };
            (id, comps)
        } else {
            (0, None)
        };
        Ok(WorldEvent::ContainerSetSlot {
            window_id: -2,
            state_id: 0,
            slot: slot.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            item_count,
            item_id,
            components,
        })
    }
}

#[cfg(test)]
mod item_component_decode_tests {
    use super::*;
    use crate::{write_string, write_varint};

    fn push_nbt_string_component(out: &mut Vec<u8>, text: &str) {
        out.push(8); // TAG_String (anonymous network NBT)
        let bytes = text.as_bytes();
        out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        out.extend_from_slice(bytes);
    }

    #[test]
    fn decodes_26_4_1_high_frequency_components_including_banner_potion_trim_and_bundle() {
        let mut buf = Vec::new();
        // added = 12 components, removed = 1
        write_varint(&mut buf, 12);
        write_varint(&mut buf, 1);

        // 1. max_damage (2)
        write_varint(&mut buf, 2);
        write_varint(&mut buf, 1561);
        // 2. damage (3)
        write_varint(&mut buf, 3);
        write_varint(&mut buf, 100);
        // 3. custom_name (5)
        write_varint(&mut buf, 5);
        push_nbt_string_component(&mut buf, "Royal Blade");
        // 4. item_name (8)
        write_varint(&mut buf, 8);
        push_nbt_string_component(&mut buf, "Blade");
        // 5. lore (9)
        write_varint(&mut buf, 9);
        write_varint(&mut buf, 1);
        push_nbt_string_component(&mut buf, "Line 1");
        // 6. enchantments (13)
        write_varint(&mut buf, 13);
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 13); // sharpness
        write_varint(&mut buf, 5);
        // 7. potion_contents (36) with 1 custom_effect
        write_varint(&mut buf, 36);
        buf.push(1); // has_potion
        write_varint(&mut buf, 11); // Fire Resistance
        buf.push(1); // has_color
        buf.extend_from_slice(&0x00FF8800_i32.to_be_bytes());
        write_varint(&mut buf, 1); // 1 custom effect
        write_varint(&mut buf, 12); // effect_id
        write_varint(&mut buf, 0); // amplifier
        write_varint(&mut buf, 600); // duration
        buf.extend_from_slice(&[0, 1, 1, 0]); // ambient, particles, icon, no hidden
        buf.push(0); // no custom_name
        // 8. dyed_color (40)
        write_varint(&mut buf, 40);
        buf.extend_from_slice(&0x00112233_i32.to_be_bytes());
        // 9. bundle_contents (45) with 1 nested item (no components)
        write_varint(&mut buf, 45);
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 16); // count
        write_varint(&mut buf, 42); // item_id
        write_varint(&mut buf, 0); // nested added
        write_varint(&mut buf, 0); // nested removed
        // 10. armor_trim (59)
        write_varint(&mut buf, 59);
        write_varint(&mut buf, 8); // diamond (holder_id 8 -> idx 7)
        write_varint(&mut buf, 14); // silence (holder_id 14 -> idx 13)
        // 11. banner_patterns (68) with 1 registry + 1 inline pattern
        write_varint(&mut buf, 68);
        write_varint(&mut buf, 2);
        write_varint(&mut buf, 37); // creeper (idx 36)
        write_varint(&mut buf, 14); // red
        write_varint(&mut buf, 0); // inline
        write_string(&mut buf, "custom:dragon");
        write_string(&mut buf, "block.custom.banner.dragon");
        write_varint(&mut buf, 11); // blue
        // 12. block_state (72) - skipped cleanly
        write_varint(&mut buf, 72);
        write_varint(&mut buf, 1);
        write_string(&mut buf, "lit");
        write_string(&mut buf, "true");

        // 1 removed component id
        write_varint(&mut buf, 19);

        let mut c = 0usize;
        let (comps_opt, ok) = decode_slot_components_26_4_1(&buf, &mut c, 0);
        assert!(ok, "all 12 components should parse cleanly");
        assert_eq!(c, buf.len());
        let comps = comps_opt.expect("display components present");
        assert_eq!(comps.max_damage, Some(1561));
        assert_eq!(comps.damage, Some(100));
        assert_eq!(comps.lore.len(), 1);
        assert_eq!(
            comps.enchantments,
            vec![("minecraft:sharpness".to_owned(), 5)]
        );
        assert_eq!(comps.potion_color, Some(0xFF8800));
        assert_eq!(comps.dyed_color, Some(0x112233));
        assert_eq!(comps.container, vec![("#id:42".to_owned(), 16)]);
        let trim = comps.armor_trim.expect("armor trim");
        assert_eq!(trim.material, "minecraft:diamond");
        assert_eq!(trim.pattern, "minecraft:silence");
        assert_eq!(comps.banner_patterns.len(), 2);
        assert_eq!(comps.banner_patterns[0].pattern, "minecraft:creeper");
        assert_eq!(comps.banner_patterns[0].color, 14);
        assert_eq!(comps.banner_patterns[1].pattern, "custom:dragon");
        assert_eq!(comps.banner_patterns[1].color, 11);
    }

    #[test]
    fn unknown_component_preserves_prior_components_without_crashing_slot_packet() {
        let mut pkt = Vec::new();
        write_varint(&mut pkt, 0); // window_id
        write_varint(&mut pkt, 1); // state_id
        pkt.extend_from_slice(&0_i16.to_be_bytes()); // slot 0
        write_varint(&mut pkt, 1); // item_count
        write_varint(&mut pkt, 777); // item_id
        // components: added=2 (damage=3, unknown=999), removed=0
        write_varint(&mut pkt, 2);
        write_varint(&mut pkt, 0);
        write_varint(&mut pkt, 3); // damage
        write_varint(&mut pkt, 42);
        write_varint(&mut pkt, 999); // unknown exotic component
        pkt.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);

        let ev = VanillaClientConn::parse_inventory_event_779(0x15, &pkt)
            .expect("must not return protocol error")
            .expect("must decode ContainerSetSlot");
        match ev {
            WorldEvent::ContainerSetSlot {
                item_id,
                components,
                ..
            } => {
                assert_eq!(item_id, 777);
                assert_eq!(
                    components.expect("partial components preserved").damage,
                    Some(42)
                );
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn decodes_26_4_1_extended_components_inline_trim_and_strict_potion_eof() {
        let mut buf = Vec::new();
        // added = 19 components, removed = 0
        write_varint(&mut buf, 19);
        write_varint(&mut buf, 0);

        // 7: tooltip_style
        write_varint(&mut buf, 7);
        write_string(&mut buf, "minecraft:custom_tooltip");
        // 10: tooltip_display
        write_varint(&mut buf, 10);
        buf.push(0); // hide_tooltip = false
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 13);
        // 24: consumable
        write_varint(&mut buf, 24);
        buf.extend_from_slice(&1.6_f32.to_be_bytes());
        write_varint(&mut buf, 1); // eat
        write_varint(&mut buf, 5); // sound holder
        buf.push(1); // particles
        write_varint(&mut buf, 1); // 1 consume effect
        write_varint(&mut buf, 2); // clear_all_effects
        // 25: use_remainder (empty slot)
        write_varint(&mut buf, 25);
        write_varint(&mut buf, 0);
        // 26: use_cooldown
        write_varint(&mut buf, 26);
        buf.extend_from_slice(&2.5_f32.to_be_bytes());
        buf.push(1);
        write_string(&mut buf, "minecraft:ender_pearl");
        // 28: tool
        write_varint(&mut buf, 28);
        write_varint(&mut buf, 1); // 1 rule
        write_varint(&mut buf, 0); // tag holder set
        write_string(&mut buf, "minecraft:mineable/pickaxe");
        buf.push(1);
        buf.extend_from_slice(&8.0_f32.to_be_bytes());
        buf.push(1);
        buf.push(1);
        buf.extend_from_slice(&1.0_f32.to_be_bytes());
        write_varint(&mut buf, 1);
        buf.push(1);
        // 30: weapon
        write_varint(&mut buf, 30);
        write_varint(&mut buf, 1);
        buf.extend_from_slice(&5.0_f32.to_be_bytes());
        // 31: equippable
        write_varint(&mut buf, 31);
        write_varint(&mut buf, 2); // chest
        write_varint(&mut buf, 1); // sound
        buf.push(0); // asset_id
        buf.push(0); // camera_overlay
        buf.push(0); // allowed_entities
        buf.extend_from_slice(&[1, 1, 1, 0]);
        // 33: glider
        write_varint(&mut buf, 33);
        // 35: death_protection
        write_varint(&mut buf, 35);
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 2); // clear_all_effects
        // 37: blocks_attacks
        write_varint(&mut buf, 37);
        buf.extend_from_slice(&0.25_f32.to_be_bytes());
        buf.extend_from_slice(&1.0_f32.to_be_bytes());
        write_varint(&mut buf, 0); // reductions
        buf.extend_from_slice(&3.0_f32.to_be_bytes());
        buf.extend_from_slice(&1.0_f32.to_be_bytes());
        buf.extend_from_slice(&1.0_f32.to_be_bytes());
        buf.push(0); // bypassed_by
        buf.push(0); // block_sound
        buf.push(0); // disabled_sound
        // 48: writable_book_content
        write_varint(&mut buf, 48);
        write_varint(&mut buf, 1);
        write_string(&mut buf, "Page 1");
        buf.push(0);
        // 49: written_book_content
        write_varint(&mut buf, 49);
        write_string(&mut buf, "Chronicle");
        buf.push(0);
        write_string(&mut buf, "Steve");
        write_varint(&mut buf, 0);
        write_varint(&mut buf, 1);
        push_nbt_string_component(&mut buf, "Hello");
        buf.push(0);
        buf.push(1);
        // 51: instrument (registry holder)
        write_varint(&mut buf, 51);
        write_varint(&mut buf, 3);
        // 53: jukebox_playable (resource key mode)
        write_varint(&mut buf, 53);
        buf.push(0);
        write_string(&mut buf, "minecraft:pigstep");
        // 54: firework_explosion
        write_varint(&mut buf, 54);
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 1);
        buf.extend_from_slice(&0xFF0000_i32.to_be_bytes());
        write_varint(&mut buf, 0);
        buf.extend_from_slice(&[1, 1]);
        // 55: fireworks
        write_varint(&mut buf, 55);
        write_varint(&mut buf, 2);
        write_varint(&mut buf, 0);
        // 56: profile
        write_varint(&mut buf, 56);
        buf.push(1);
        write_string(&mut buf, "Notch");
        buf.push(1);
        buf.extend_from_slice(&[0x11; 16]);
        write_varint(&mut buf, 1);
        write_string(&mut buf, "textures");
        write_string(&mut buf, "e30=");
        buf.push(0);
        // 59: inline trim
        write_varint(&mut buf, 59);
        write_varint(&mut buf, 0); // inline material
        write_string(&mut buf, "custom_gold");
        write_varint(&mut buf, 0); // overrides
        push_nbt_string_component(&mut buf, "Custom Gold");
        write_varint(&mut buf, 0); // inline pattern
        write_string(&mut buf, "custom:spiral");
        push_nbt_string_component(&mut buf, "Spiral");
        buf.push(0); // decal

        let mut c = 0usize;
        let (comps_opt, ok) = decode_slot_components_26_4_1(&buf, &mut c, 0);
        assert!(ok, "all 19 extended 26.4.1 components should parse cleanly");
        assert_eq!(c, buf.len());
        let comps = comps_opt.expect("display components present");
        let trim = comps.armor_trim.expect("inline armor trim");
        assert_eq!(trim.material, "custom_gold");
        assert_eq!(trim.pattern, "custom:spiral");
        assert!(comps.item_name.as_ref().is_some_and(|t| {
            crate::text_component::spans_plain_text(&crate::text_component::flatten_text_component(
                t,
                &|_| None,
            ))
            .contains("Notch")
        }));

        // Truncated potion_contents (missing trailing has_name byte) must return parse_ok = false
        let mut trunc = Vec::new();
        write_varint(&mut trunc, 1);
        write_varint(&mut trunc, 0);
        write_varint(&mut trunc, 36);
        trunc.push(0); // has_potion
        trunc.push(0); // has_color
        write_varint(&mut trunc, 0); // 0 effects (missing has_name byte!)
        let mut tc = 0usize;
        let (_, trunc_ok) = decode_slot_components_26_4_1(&trunc, &mut tc, 0);
        assert!(!trunc_ok, "truncated potion_contents must fail parse_ok");
    }

    #[test]
    fn container_set_content_skips_carried_when_slot_component_unknown() {
        let mut body = Vec::new();
        write_varint(&mut body, 0); // window_id
        write_varint(&mut body, 1); // state_id
        write_varint(&mut body, 2); // slot_count = 2
        // Slot 0: count=1, item_id=10, added=1, removed=0, unknown component id=9999
        write_varint(&mut body, 1);
        write_varint(&mut body, 10);
        write_varint(&mut body, 1);
        write_varint(&mut body, 0);
        write_varint(&mut body, 9999);
        // Trailing bytes that would be misread as carried=(5, 42) if cursor desync wasn't guarded
        write_varint(&mut body, 5);
        write_varint(&mut body, 42);

        let ev = VanillaClientConn::parse_inventory_event_779(0x13, &body)
            .expect("decode should not error")
            .expect("should produce ContainerSetContent");
        match ev {
            WorldEvent::ContainerSetContent {
                slots, carried, ..
            } => {
                assert_eq!(slots.len(), 1);
                assert_eq!(slots[0], (1, 10));
                assert_eq!(carried, (0, 0), "must not decode garbage carried after desync");
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn decode_slot_components_handles_all_p0_protocol_779_ids_and_glint_override() {
        // 10 added components, 0 removed; starts with 11 (can_place_on: 1 BlockPredicate, tag mode)
        let mut buf = vec![10u8, 0, 11, 1, 1, 0];
        let tag = b"minecraft:stone";
        buf.push(tag.len() as u8);
        buf.extend_from_slice(tag);
        buf.push(0); // has_props = false
        buf.push(0); // has_nbt = false

        // 21: enchantment_glint_override = true
        buf.push(21);
        buf.push(1);

        // 27: repairable (HolderSet: 1 item id = 42 => kind = 2, item_id = 42)
        buf.push(27);
        buf.push(2);
        buf.push(42);

        // 32: intangible_projectile (0 bytes)
        buf.push(32);

        // 38: potion_duration_scale = 0.5f32
        buf.push(38);
        buf.extend_from_slice(&0.5f32.to_be_bytes());

        // 39: suspicious_stew_effects (1 entry: effect=1, duration=200)
        buf.push(39);
        buf.push(1);
        buf.push(1);
        buf.extend_from_slice(&[0xC8, 0x01]); // VarInt 200

        // 50: provides_trim_material (direct=false, identifier="minecraft:gold")
        buf.push(50);
        buf.push(0);
        let mat = b"minecraft:gold";
        buf.push(mat.len() as u8);
        buf.extend_from_slice(mat);

        // 57: note_block_sound ("minecraft:entity.zombie.ambient")
        buf.push(57);
        let snd = b"minecraft:entity.zombie.ambient";
        buf.push(snd.len() as u8);
        buf.extend_from_slice(snd);

        // 71: lodestone_tracker (has_pos=true, dim="minecraft:overworld", pos=0, tracked=true)
        buf.push(71);
        buf.push(1);
        let dim = b"minecraft:overworld";
        buf.push(dim.len() as u8);
        buf.extend_from_slice(dim);
        buf.extend_from_slice(&0i64.to_be_bytes());
        buf.push(1);

        // 73: bees (1 bee: empty compound TAG_Compound(10)+TAG_End(0), ticks=10, min_ticks=60)
        buf.push(73);
        buf.push(1);
        buf.push(10);
        buf.push(0);
        buf.push(10);
        buf.push(60);

        let mut c = 0usize;
        let (comp_opt, ok) = decode_slot_components_26_4_1(&buf, &mut c, 0);
        assert!(ok, "all 10 Protocol 779 components must decode cleanly without skipping");
        assert_eq!(c, buf.len(), "cursor must consume exact wire length");
        let comp = comp_opt.expect("glint override must yield ItemDisplayComponents");
        assert_eq!(comp.enchantment_glint_override, Some(true));
        assert!(comp.has_glint());
    }
}
