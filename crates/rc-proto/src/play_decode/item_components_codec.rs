//! Java 26.4.1 (protocol 779) item stack data component codec (`decode_slot_components_26_4_1`)
//! and vanilla lookup tables (enchantments, armor trims, banner patterns, potions).

use crate::chunk::{read_f32_be, read_f64_be, read_i32_be, read_i64_be};
use crate::item_components::{
    ArmorTrimDisplay, BannerPatternLayer, ItemDisplayComponents, ItemRarity,
};
use crate::nbt::skip_anonymous_nbt;
use crate::text_component::decode_network_text_component;
use crate::{read_string, read_varint};

mod tables;
mod wire_skip;

use tables::*;
use wire_skip::*;

/// Decode Java 26.4.1 / 1.21.4+ Slot Data Components (`added` + `removed` patch) into
/// [`ItemDisplayComponents`]. Returns `(Some(components), parse_ok)` when any display component
/// was decoded; `parse_ok == false` signals an unsupported trailing component so callers can
/// stop scanning further slots safely without corrupting the cursor.
pub(super) fn decode_slot_components_26_4_1(
    body: &[u8],
    c: &mut usize,
    depth: u8,
) -> (Option<ItemDisplayComponents>, bool) {
    decode_slot_components_26_4_1_with_registry(body, c, depth, None)
}

pub(super) fn decode_slot_components_26_4_1_with_registry(
    body: &[u8],
    c: &mut usize,
    depth: u8,
    registry: Option<&crate::java_registry::VanillaRegistryStore>,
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
                    let ench_name = registry
                        .and_then(|r| r.registry_entry_by_id("minecraft:enchantment", eid))
                        .map(str::to_owned)
                        .unwrap_or_else(|| vanilla_enchantment_id(eid));
                    comp.enchantments.push((ench_name, lvl));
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
                    let attr_name = registry
                        .and_then(|r| r.resolve_attribute_name(attr_id))
                        .map(|n| n.strip_prefix("minecraft:").unwrap_or(n).to_owned())
                        .unwrap_or_else(|| {
                            match attr_id {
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
                                26 => "sneaking_speed",
                                27 => "step_height",
                                28 => "submerged_mining_speed",
                                29 => "sweeping_damage_ratio",
                                30 => "water_movement_efficiency",
                                _ => "attribute",
                            }
                            .to_owned()
                        });
                    comp.attribute_modifiers
                        .push(crate::item_components::AttributeModifierDisplay {
                            attribute: attr_name,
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
                    let (pname, pcol) = registry
                        .and_then(|r| r.registry_entry_by_id("minecraft:potion", pid))
                        .map(potion_info_from_name)
                        .unwrap_or_else(|| {
                            let (n, col) = vanilla_potion_info(pid);
                            (n.to_owned(), col)
                        });
                    comp.potion_name = Some(pname);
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
                    let (_, sub_ok) =
                        decode_slot_components_26_4_1_with_registry(body, c, depth + 1, registry);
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
                } else if let Some(dyn_mat) = registry
                    .and_then(|r| r.registry_entry_by_id("minecraft:trim_material", mat - 1))
                {
                    (dyn_mat.to_owned(), trim_material_color_from_name(dyn_mat))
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
                    registry
                        .and_then(|r| r.registry_entry_by_id("minecraft:trim_pattern", pat - 1))
                        .map(str::to_owned)
                        .unwrap_or_else(|| vanilla_trim_pattern(pat).to_owned())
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
                    let (_, sub_ok) =
                        decode_slot_components_26_4_1_with_registry(body, c, depth + 1, registry);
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
                        registry
                            .and_then(|r| {
                                r.registry_entry_by_id("minecraft:banner_pattern", holder - 1)
                            })
                            .map(str::to_owned)
                            .unwrap_or_else(|| vanilla_banner_pattern(holder).to_owned())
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
                    let (_, sub_ok) =
                        decode_slot_components_26_4_1_with_registry(body, c, depth + 1, registry);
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
                        // Inline TrimMaterial (1.21.5+ / 26.4.1): MaterialAssetGroup (base_suffix, overrides map) + description
                        if read_string(body, c, 256).is_err() {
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

#[cfg(test)]
mod item_component_decode_tests {
    use super::*;
    use crate::WorldEvent;
    use crate::conn::VanillaClientConn;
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

    #[test]
    fn dynamic_registry_overrides_hardcoded_enchantment_trim_and_banner_ids() {
        let mut reg = crate::java_registry::VanillaRegistryStore::default();
        reg.registry_entries.insert(
            "minecraft:enchantment".to_owned(),
            vec!["minecraft:aqua_affinity".to_owned()],
        );
        reg.registry_entries.insert(
            "minecraft:trim_material".to_owned(),
            vec!["minecraft:amethyst".to_owned()],
        );
        reg.registry_entries.insert(
            "minecraft:trim_pattern".to_owned(),
            vec!["minecraft:silence".to_owned()],
        );
        reg.registry_entries.insert(
            "minecraft:banner_pattern".to_owned(),
            vec!["minecraft:creeper".to_owned()],
        );

        let mut buf = Vec::new();
        write_varint(&mut buf, 3); // added = 3
        write_varint(&mut buf, 0); // removed = 0

        // 13: enchantments -> id 0 (hardcoded table would say protection; dynamic says aqua_affinity)
        write_varint(&mut buf, 13);
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 0);
        write_varint(&mut buf, 1);

        // 59: armor_trim -> holder 1 (idx 0) for both material and pattern
        write_varint(&mut buf, 59);
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 1);

        // 68: banner_patterns -> 1 layer, holder 1 (idx 0), red (14)
        write_varint(&mut buf, 68);
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 1);
        write_varint(&mut buf, 14);

        let mut c = 0usize;
        let (comp_opt, ok) = decode_slot_components_26_4_1_with_registry(&buf, &mut c, 0, Some(&reg));
        assert!(ok);
        assert_eq!(c, buf.len());
        let comp = comp_opt.expect("dynamic registry components must decode");
        assert_eq!(
            comp.enchantments,
            vec![("minecraft:aqua_affinity".to_owned(), 1)]
        );
        let trim = comp.armor_trim.expect("armor trim present");
        assert_eq!(trim.material, "minecraft:amethyst");
        assert_eq!(trim.pattern, "minecraft:silence");
        assert_eq!(trim.color_rgb, Some([0x9A, 0x5C, 0xC6]));
        assert_eq!(comp.banner_patterns.len(), 1);
        assert_eq!(comp.banner_patterns[0].pattern, "minecraft:creeper");
    }
}
