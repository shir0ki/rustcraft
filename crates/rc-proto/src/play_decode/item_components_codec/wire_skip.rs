//! Wire-format skip helpers and Castagnoli CRC32C for Java 26.4.1 (protocol 779)
//! item stack data components.

use crate::chunk::{read_f32_be, read_i32_be};
use crate::nbt::skip_anonymous_nbt;
use crate::{read_string, read_varint};

/// Skip a Java 1.21.4+/26.4.1 `MobEffectInstance` (`effect_id` + recursive `Details`).
pub(super) fn skip_mob_effect_details(body: &[u8], c: &mut usize, depth: u8) -> bool {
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

pub(super) fn skip_mob_effect_instance(body: &[u8], c: &mut usize) -> bool {
    if read_varint(body, c).is_err() {
        return false;
    }
    skip_mob_effect_details(body, c, 0)
}

pub(super) fn skip_holder_sound_event(body: &[u8], c: &mut usize) -> bool {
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

pub(super) fn skip_holder_set(body: &[u8], c: &mut usize) -> bool {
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

pub(super) fn skip_consume_effect(body: &[u8], c: &mut usize) -> bool {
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

pub(super) fn skip_firework_explosion(body: &[u8], c: &mut usize) -> bool {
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
pub(super) fn skip_block_predicate(body: &[u8], c: &mut usize) -> bool {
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

/// Castagnoli CRC32C (polynomial `0x82F63B78`) used by Java 1.21.5+ / 26.4.1 `HashedStack`.
pub(super) fn crc32c(bytes: &[u8]) -> u32 {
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
