//! Lightweight parsers for Minecraft blockstate, block model, and item model JSON.

use crate::{ParsedBlockModel, ParsedItemModelDef};
use std::collections::HashMap;

/// Parse 1.21.4+ Mojang `assets/minecraft/items/<id>.json` client item model definitions.
pub fn parse_item_model_def_json(json: &str) -> Option<ParsedItemModelDef> {
    let model_type = json
        .find(r#""type""#)
        .and_then(|pos| extract_next_json_string(&json[pos + 6..]))
        .map(|s| s.strip_prefix("minecraft:").unwrap_or(&s).to_owned())?;
    let primary_model = json
        .find(r#""model""#)
        .and_then(|pos| {
            let rest = &json[pos + 7..];
            if let Some(inner) = rest.find(r#""model""#) {
                extract_next_json_string(&rest[inner + 7..])
            } else {
                extract_next_json_string(rest)
            }
        })
        .map(|s| s.strip_prefix("minecraft:").unwrap_or(&s).to_owned());
    let hand_animation_on_swap = !json.contains(r#""hand_animation_on_swap": false"#)
        && !json.contains(r#""hand_animation_on_swap":false"#);
    let oversized_in_gui =
        json.contains(r#""oversized_in_gui": true"#) || json.contains(r#""oversized_in_gui":true"#);
    Some(ParsedItemModelDef {
        model_type,
        primary_model,
        hand_animation_on_swap,
        oversized_in_gui,
    })
}

/// Lightweight parser for Mojang `assets/minecraft/models/block/*.json` files.
/// Extracts canonical `top`, `side`, `front` texture keys (normalized to `"block/..."`) and
/// `height_ratio` for slabs/carpets/layers directly from official model definitions.
pub fn parse_blockstate_primary_model(json: &str) -> Option<String> {
    let pos = json.find(r#""model""#)?;
    let raw = extract_next_json_string(&json[pos + 7..])?;
    let norm = raw.strip_prefix("minecraft:").unwrap_or(&raw);
    let stem = norm.strip_prefix("block/").unwrap_or(norm);
    if stem.is_empty() {
        None
    } else {
        Some(stem.to_owned())
    }
}

pub fn parse_block_model_json(json: &str) -> Option<ParsedBlockModel> {
    let mut parent: Option<String> = None;
    if let Some(pos) = json.find(r#""parent""#) {
        if let Some(v) = extract_next_json_string(&json[pos + 8..]) {
            let norm = v.strip_prefix("minecraft:").unwrap_or(&v).to_owned();
            if !norm.is_empty() {
                parent = Some(norm);
            }
        }
    }
    let parent_str = parent.as_deref().unwrap_or("");
    let height_ratio = if parent_str.contains("slab") {
        0.5
    } else if parent_str.contains("carpet") || parent_str.contains("pressure_plate") {
        0.25
    } else {
        1.0
    };

    let mut pairs: HashMap<String, String> = HashMap::new();
    let mut refs: Vec<(String, String)> = Vec::new();
    if let Some(tex_pos) = json.find(r#""textures""#) {
        if let Some(rel_open) = json[tex_pos..].find('{') {
            let brace_start = tex_pos + rel_open + 1;
            let bytes = json.as_bytes();
            let mut depth = 1i32;
            let mut brace_end = brace_start;
            let mut in_str = false;
            while brace_end < bytes.len() && depth > 0 {
                let b = bytes[brace_end];
                if b == b'"' && (brace_end == 0 || bytes[brace_end - 1] != b'\\') {
                    in_str = !in_str;
                } else if !in_str {
                    if b == b'{' {
                        depth += 1;
                    } else if b == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                brace_end += 1;
            }
            let tex_block = &json[brace_start..brace_end];
            let tb = tex_block.as_bytes();
            let mut i = 0;
            while i < tb.len() {
                let Some((k, next_i)) = read_json_string_at(tex_block, i) else {
                    break;
                };
                i = next_i;
                while i < tb.len() && tb[i] != b':' {
                    i += 1;
                }
                if i >= tb.len() {
                    break;
                }
                i += 1;
                while i < tb.len() && tb[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i >= tb.len() {
                    break;
                }
                if tb[i] == b'{' {
                    let obj_start = i + 1;
                    let mut d = 1i32;
                    let mut obj_end = obj_start;
                    while obj_end < tb.len() && d > 0 {
                        if tb[obj_end] == b'{' {
                            d += 1;
                        } else if tb[obj_end] == b'}' {
                            d -= 1;
                            if d == 0 {
                                break;
                            }
                        }
                        obj_end += 1;
                    }
                    let obj = &tex_block[obj_start..obj_end];
                    if let Some(sp) = obj.find(r#""sprite""#).or_else(|| obj.find(r#""texture""#)) {
                        if let Some(v) = extract_next_json_string(&obj[sp + 8..]) {
                            let norm = v.strip_prefix("minecraft:").unwrap_or(&v).to_owned();
                            pairs.insert(k, norm);
                        }
                    }
                    i = (obj_end + 1).min(tb.len());
                } else {
                    let Some((v, next_i2)) = read_json_string_at(tex_block, i) else {
                        break;
                    };
                    i = next_i2;
                    if let Some(ref_key) = v.strip_prefix('#') {
                        refs.push((k, ref_key.to_owned()));
                    } else {
                        let norm = v.strip_prefix("minecraft:").unwrap_or(&v).to_owned();
                        pairs.insert(k, norm);
                    }
                }
            }
        }
    }
    for _ in 0..8 {
        let mut changed = false;
        for (k, ref_key) in &refs {
            if !pairs.contains_key(k) {
                if let Some(resolved) = pairs.get(ref_key).cloned() {
                    pairs.insert(k.clone(), resolved);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let (bounds_min, bounds_max) = match parse_elements_bounds(json) {
        Some((bmin, bmax)) => (Some(bmin), Some(bmax)),
        None => (None, None),
    };
    if pairs.is_empty() && parent.is_none() && bounds_min.is_none() {
        return None;
    }
    let pick = |keys: &[&str]| -> Option<String> {
        for &k in keys {
            if let Some(v) = pairs.get(k) {
                return Some(v.clone());
            }
        }
        None
    };
    let all = pick(&[
        "all",
        "texture",
        "wool",
        "wall",
        "plank",
        "planks",
        "stem",
        "cross",
        "plant",
        "crop",
        "fan",
        "fire",
        "rail",
        "pane",
        "bars",
        "torch",
        "flowerbed",
        "lantern",
        "candle",
        "log",
        "wood",
        "skin",
        "mat1",
        "large",
        "small",
    ]);
    let top = pick(&["top", "end", "up"]).or_else(|| all.clone());
    let bottom = pick(&["bottom", "down", "end"]).or_else(|| top.clone());
    let side = pick(&["side", "wall", "east", "south", "north"])
        .or_else(|| all.clone())
        .or_else(|| top.clone());
    let front = pick(&["front", "north"]).or_else(|| side.clone());
    let fallback = all
        .or_else(|| {
            pairs
                .iter()
                .find(|(k, _)| k.as_str() != "particle")
                .map(|(_, v)| v.clone())
        })
        .or_else(|| pairs.get("particle").cloned());
    let height_ratio = if let (Some(bmin), Some(bmax)) = (bounds_min, bounds_max) {
        (bmax[1] - bmin[1]).clamp(0.0625, 1.0)
    } else {
        height_ratio
    };
    let gui_light_front = json.find(r#""gui_light""#).and_then(|pos| {
        extract_next_json_string(&json[pos + 11..]).map(|v| v.eq_ignore_ascii_case("front"))
    });
    Some(ParsedBlockModel {
        parent,
        top,
        bottom,
        side,
        front,
        fallback,
        height_ratio,
        bounds_min,
        bounds_max,
        gui_light_front,
    })
}

/// Parse Mojang JSON `"elements": [ { "from": [x,y,z], "to": [x,y,z] }, ... ]`
/// into a normalized `[0.0..=1.0]` union AABB.
fn parse_elements_bounds(json: &str) -> Option<([f32; 3], [f32; 3])> {
    let elem_pos = json.find(r#""elements""#)?;
    let slice = &json[elem_pos..];
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    let mut found = false;
    let mut cursor = 0usize;
    while let Some(rel) = slice[cursor..].find(r#""from""#) {
        let from_pos = cursor + rel + 6;
        if let Some((f, after_from)) = parse_json_vec3(&slice[from_pos..]) {
            let search_to = from_pos + after_from;
            if let Some(rel_to) = slice[search_to..].find(r#""to""#) {
                let to_pos = search_to + rel_to + 4;
                if let Some((t, after_to)) = parse_json_vec3(&slice[to_pos..]) {
                    for k in 0..3 {
                        let lo = (f[k].min(t[k]) / 16.0).clamp(0.0, 1.0);
                        let hi = (f[k].max(t[k]) / 16.0).clamp(0.0, 1.0);
                        bmin[k] = bmin[k].min(lo);
                        bmax[k] = bmax[k].max(hi);
                    }
                    found = true;
                    cursor = to_pos + after_to;
                    continue;
                }
            }
        }
        cursor = from_pos;
    }
    if found && bmin.iter().all(|v| v.is_finite()) && bmax.iter().all(|v| v.is_finite()) {
        Some((bmin, bmax))
    } else {
        None
    }
}

fn parse_json_vec3(s: &str) -> Option<([f32; 3], usize)> {
    let open = s.find('[')?;
    let close = s[open + 1..].find(']')? + open + 1;
    let inner = &s[open + 1..close];
    let mut parts = inner.split(',');
    let x: f32 = parts.next()?.trim().parse().ok()?;
    let y: f32 = parts.next()?.trim().parse().ok()?;
    let z: f32 = parts.next()?.trim().parse().ok()?;
    Some(([x, y, z], close + 1))
}

fn extract_next_json_string(s: &str) -> Option<String> {
    let colon = s.find(':')?;
    read_json_string_at(s, colon + 1).map(|(v, _)| v)
}

fn read_json_string_at(s: &str, start: usize) -> Option<(String, usize)> {
    let rest = &s[start..];
    let q1 = rest.find('"')? + start + 1;
    let q2 = s[q1..].find('"')? + q1;
    Some((s[q1..q2].to_owned(), q2 + 1))
}
