//! Container, inventory slot, recipe book & cooldown packet decoders.

pub(super) use super::item_components_codec::{
    decode_slot_components_26_4_1, decode_slot_components_26_4_1_with_registry,
};
use crate::chunk::{read_f32_be, read_i64_be};
use crate::conn::{VanillaClientConn, unpack_block_pos};
use crate::nbt::read_i16_be;
use crate::text_component::decode_text_component_lossy;
use crate::{ProtoError, WorldEvent, read_string, read_varint};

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
    fn parse_merchant_offers_packet(
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<WorldEvent, ProtoError> {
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
                let (_, ok) = decode_slot_components_26_4_1_with_registry(body, &mut c, 0, registry);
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

    /// Decode a Java 26.4.1 (protocol 779) inventory packet (stateless fallback).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn parse_inventory_event_779(
        packet_id: i32,
        body: &[u8],
    ) -> Result<Option<WorldEvent>, ProtoError> {
        Self::parse_inventory_event_779_with_registry(packet_id, body, None)
    }

    /// Decode a Java 26.4.1 (protocol 779) inventory packet with dynamic `VanillaRegistryStore`.
    pub(super) fn parse_inventory_event_779_with_registry(
        packet_id: i32,
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        if let Some(ev) =
            Self::decode_common_inventory_packet(packet_id, body, &mut c, registry)?
        {
            return Ok(Some(ev));
        }
        match packet_id {
            0x36 => {
                // merchant_offers (26.4.1 official)
                Ok(Some(Self::parse_merchant_offers_packet(body, registry)?))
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
                Ok(Some(Self::parse_set_cursor_item_packet(body, registry)?))
            }
            0x6C => {
                // set_held_slot (26.4.1): slot (VarInt)
                let slot = read_varint(body, &mut c)?.clamp(0, 8) as u8;
                Ok(Some(WorldEvent::HeldSlotUpdate { slot }))
            }
            0x6F => {
                // set_player_inventory (26.4.1 official): slot (VarInt 0..=40), Slot
                Ok(Some(Self::parse_set_player_inventory_packet(body, registry)?))
            }
            _ => Ok(None),
        }
    }

    /// Shared decoder for inventory packets whose wire format is identical across Java 1.21.4+ and 26.4.1.
    fn decode_common_inventory_packet(
        packet_id: i32,
        body: &[u8],
        c: &mut usize,
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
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
                        let (comps, ok) =
                            decode_slot_components_26_4_1_with_registry(body, c, 0, registry);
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
                                let (comps, _) = decode_slot_components_26_4_1_with_registry(
                                    body, c, 0, registry,
                                );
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
                        decode_slot_components_26_4_1_with_registry(body, c, 0, registry).0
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

    pub(super) fn parse_inventory_event_with_registry(
        packet_id: i32,
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<Option<WorldEvent>, ProtoError> {
        let mut c = 0usize;
        if let Some(ev) =
            Self::decode_common_inventory_packet(packet_id, body, &mut c, registry)?
        {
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
                Ok(Some(Self::parse_merchant_offers_packet(body, registry)?))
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
                Ok(Some(Self::parse_set_cursor_item_packet(body, registry)?))
            }
            0x63 => {
                // SetHeldSlot (1.21.4): slot (VarInt 0..=8)
                let slot = read_varint(body, &mut c)?.clamp(0, 8) as u8;
                Ok(Some(WorldEvent::HeldSlotUpdate { slot }))
            }
            0x66 => {
                // SetPlayerInventory (1.21.4): slot (VarInt 0..=40), Slot
                Ok(Some(Self::parse_set_player_inventory_packet(body, registry)?))
            }
            _ => Ok(None),
        }
    }

    fn parse_set_cursor_item_packet(
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let item_count = read_varint(body, &mut c)?;
        let (item_id, components) = if item_count > 0 {
            let id = read_varint(body, &mut c)?;
            let comps = if c < body.len() {
                decode_slot_components_26_4_1_with_registry(body, &mut c, 0, registry).0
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

    fn parse_set_player_inventory_packet(
        body: &[u8],
        registry: Option<&crate::java_registry::VanillaRegistryStore>,
    ) -> Result<WorldEvent, ProtoError> {
        let mut c = 0usize;
        let slot = read_varint(body, &mut c)?;
        let item_count = read_varint(body, &mut c)?;
        let (item_id, components) = if item_count > 0 {
            let id = read_varint(body, &mut c)?;
            let comps = if c < body.len() {
                decode_slot_components_26_4_1_with_registry(body, &mut c, 0, registry).0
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
