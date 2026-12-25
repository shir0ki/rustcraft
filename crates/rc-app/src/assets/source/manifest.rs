//! Integrity manifest serialization and Mojang version/asset-index JSON parsing.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn rel_slash(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

pub(super) fn write_manifest(
    path: &Path,
    entries: &BTreeMap<String, (u64, String)>,
) -> Result<(), String> {
    let mut out = String::from("{\n  \"version\": 1,\n  \"files\": {\n");
    let len = entries.len();
    for (i, (rel, (size, sha))) in entries.iter().enumerate() {
        let comma = if i + 1 < len { "," } else { "" };
        out.push_str(&format!(
            "    \"{rel}\": {{ \"size\": {size}, \"sha256\": \"{sha}\" }}{comma}\n"
        ));
    }
    out.push_str("  }\n}\n");
    fs::write(path, out).map_err(|e| e.to_string())
}

pub(super) fn parse_manifest(raw: &str) -> BTreeMap<String, (u64, String)> {
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        let line = line.trim();
        if !line.starts_with('"') || !line.contains("\"sha256\"") || !line.contains("\"size\"") {
            continue;
        }
        let Some(end_key) = line[1..].find('"') else {
            continue;
        };
        let rel = &line[1..1 + end_key];

        let size = line.find("\"size\"").and_then(|p| {
            let rest = &line[p + 6..];
            let colon = rest.find(':')?;
            let digits: String = rest[colon + 1..]
                .chars()
                .skip_while(|c| c.is_whitespace())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse::<u64>().ok()
        });
        let sha = line.find("\"sha256\"").and_then(|p| {
            let rest = &line[p + 8..];
            let q1 = rest.find('"')?;
            let after = &rest[q1 + 1..];
            let q2 = after.find('"')?;
            Some(after[..q2].to_owned())
        });
        if let (Some(sz), Some(h)) = (size, sha) {
            map.insert(rel.to_owned(), (sz, h));
        }
    }
    map
}

/// N52 (v221): Resolve `(version_id, version_json_url)` from Mojang's `version_manifest_v2.json`.
/// When `requested` is `"26.4.1"`, tries exact `"26.4.1"`, then latest `"26.4.x"` release, then `latest.release`.
pub fn resolve_manifest_version(
    manifest_json: &str,
    requested: &str,
) -> Result<(String, String), String> {
    let find_exact = |target: &str| -> Option<(String, String)> {
        let needle = "\"id\"";
        let mut pos = 0usize;
        while let Some(rel) = manifest_json[pos..].find(needle) {
            let at = pos + rel;
            let slice = &manifest_json[at..];
            if let Some(id_val) = extract_json_string_field(slice, "id") {
                if id_val == target {
                    let end_obj = slice.find('}').unwrap_or(slice.len());
                    if let Some(url) = extract_json_string_field(&slice[..end_obj], "url") {
                        return Some((id_val, url));
                    }
                }
            }
            pos = at + needle.len();
        }
        None
    };

    if requested.eq_ignore_ascii_case("latest") {
        let latest_pos = manifest_json
            .find("\"latest\"")
            .ok_or_else(|| "清单缺少 latest 字段".to_owned())?;
        let target_id = extract_json_string_field(&manifest_json[latest_pos..], "release")
            .ok_or_else(|| "清单缺少 latest.release 字段".to_owned())?;
        return find_exact(&target_id)
            .ok_or_else(|| format!("官方版本清单中未找到版本 {target_id}"));
    }

    if let Some(found) = find_exact(requested) {
        return Ok(found);
    }

    if requested.starts_with("26.4") {
        let needle = "\"id\"";
        let mut pos = 0usize;
        while let Some(rel) = manifest_json[pos..].find(needle) {
            let at = pos + rel;
            let slice = &manifest_json[at..];
            if let Some(id_val) = extract_json_string_field(slice, "id") {
                if id_val.starts_with("26.4") {
                    let end_obj = slice.find('}').unwrap_or(slice.len());
                    if let Some(url) = extract_json_string_field(&slice[..end_obj], "url") {
                        return Ok((id_val, url));
                    }
                }
            }
            pos = at + needle.len();
        }
        if let Some(latest_pos) = manifest_json.find("\"latest\"") {
            if let Some(rel_id) = extract_json_string_field(&manifest_json[latest_pos..], "release")
            {
                if let Some(found) = find_exact(&rel_id) {
                    return Ok(found);
                }
            }
        }
    }

    Err(format!("官方版本清单中未找到版本 {requested}"))
}

/// Extract `(url, sha1, size)` from `"downloads": { "<key>": { ... } }` inside a Mojang version JSON.
pub fn extract_download_entry(version_json: &str, key: &str) -> Option<(String, String, u64)> {
    let dl_pos = version_json.find("\"downloads\"")?;
    let sub = &version_json[dl_pos..];
    let key_pat = format!("\"{key}\"");
    let k_pos = sub.find(&key_pat)?;
    let obj_start = sub[k_pos..].find('{')? + k_pos;
    let obj_end = sub[obj_start..].find('}')? + obj_start;
    let obj = &sub[obj_start..=obj_end];

    let url = extract_json_string_field(obj, "url")?;
    let sha1 = extract_json_string_field(obj, "sha1")?;
    let size = extract_json_u64_field(obj, "size").unwrap_or(0);
    Some((url, sha1, size))
}

/// Extract `(id, url, sha1)` from `"assetIndex": { ... }` inside a Mojang version JSON.
pub fn extract_asset_index(version_json: &str) -> Option<(String, String, String)> {
    let pos = version_json.find("\"assetIndex\"")?;
    let sub = &version_json[pos..];
    let obj_start = sub.find('{')?;
    let obj_end = sub[obj_start..].find('}')? + obj_start;
    let obj = &sub[obj_start..=obj_end];

    let id = extract_json_string_field(obj, "id")?;
    let url = extract_json_string_field(obj, "url")?;
    let sha1 = extract_json_string_field(obj, "sha1")?;
    Some((id, url, sha1))
}

/// Map Mojang `assetIndex` JSON sound/music entries directly into our unified `assets/sounds/` layout.
/// Returns `Vec<(is_music, sha1_hash, dest_path)>`.
pub fn plan_unified_audio_downloads(index_json: &str, root: &Path) -> Vec<(bool, String, PathBuf)> {
    let mut sfx_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut music_count = 0usize;
    let mut plan: Vec<(bool, String, PathBuf)> = Vec::new();
    let sounds_dir = root.join("sounds");

    let mut pos = 0usize;
    while let Some(rel) = index_json[pos..].find("\"minecraft/sounds/") {
        let key_start = pos + rel + 1;
        let Some(key_end_rel) = index_json[key_start..].find('"') else {
            break;
        };
        let key = &index_json[key_start..key_start + key_end_rel];
        pos = key_start + key_end_rel + 1;

        let Some(hash_rel) = index_json[pos..].find("\"hash\"") else {
            break;
        };
        let after_hash = pos + hash_rel + 6;
        let Some(q1) = index_json[after_hash..].find('"') else {
            break;
        };
        let h_start = after_hash + q1 + 1;
        let Some(q2) = index_json[h_start..].find('"') else {
            break;
        };
        let hash = &index_json[h_start..h_start + q2];
        pos = h_start + q2 + 1;

        if hash.len() != 40 || !key.ends_with(".ogg") {
            continue;
        }

        if key.contains("/music/game/") {
            if music_count < 12 {
                let dest = sounds_dir
                    .join("music")
                    .join(format!("track_{music_count:02}.ogg"));
                plan.push((true, hash.to_owned(), dest));
                music_count += 1;
            }
            continue;
        }

        let folder: Option<&'static str> = if key.contains("/dig/stone") {
            Some("dig_stone")
        } else if key.contains("/dig/wood") {
            Some("dig_wood")
        } else if key.contains("/dig/grass") {
            Some("dig_grass")
        } else if key.contains("/dig/sand") {
            Some("dig_sand")
        } else if key.contains("/step/stone") {
            Some("step_stone")
        } else if key.contains("/step/wood") {
            Some("step_wood")
        } else if key.contains("/step/grass") {
            Some("step_grass")
        } else if key.contains("/step/sand") {
            Some("step_sand")
        } else if key.contains("/random/glass") {
            Some("dig_glass")
        } else if key.contains("/random/chestopen") {
            Some("chest_open")
        } else if key.contains("/random/chestclosed") {
            Some("chest_close")
        } else if key.contains("/random/levelup") {
            Some("levelup")
        } else if key.contains("/random/eat") {
            Some("eat")
        } else if key.contains("/random/drink") {
            Some("drink")
        } else if key.contains("/random/click") {
            Some("ui_click")
        } else if key.contains("/random/splash") || key.contains("/liquid/splash") {
            Some("splash")
        } else if key.contains("/damage/hit") {
            Some("hurt")
        } else {
            None
        };

        if let Some(sub) = folder {
            let cnt = sfx_counts.entry(sub).or_insert(0);
            if *cnt < 4 {
                let dest = sounds_dir.join(sub).join(format!("{cnt}.ogg"));
                plan.push((false, hash.to_owned(), dest));
                *cnt += 1;
            }
        }
    }

    plan
}

pub(super) fn extract_json_string_field(slice: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let pos = slice.find(&pat)?;
    let rest = &slice[pos + pat.len()..];
    let colon = rest.find(':')?;
    let after = &rest[colon + 1..];
    let q1 = after.find('"')?;
    let val = &after[q1 + 1..];
    let q2 = val.find('"')?;
    Some(val[..q2].to_owned())
}

fn extract_json_u64_field(slice: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\"");
    let pos = slice.find(&pat)?;
    let rest = &slice[pos + pat.len()..];
    let colon = rest.find(':')?;
    let digits: String = rest[colon + 1..]
        .chars()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u64>().ok()
}
