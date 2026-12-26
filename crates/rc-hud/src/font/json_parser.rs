//! Resource-pack Minecraft font JSON definition parser (`assets/minecraft/font/*.json`).

use rc_world::json::parse_json;
/// F24 (v104): Parsed provider entry from a resource-pack `font/default.json`.
#[derive(Clone, Debug, PartialEq)]
pub enum FontProviderDef {
    Space {
        advances: Vec<(char, f32)>,
    },
    Bitmap {
        file: String,
        ascent: f32,
        height: f32,
        chars: Vec<String>,
    },
}

/// F24 (v104): Parsed resource-pack font definition (`assets/minecraft/font/default.json`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedFontDefinition {
    pub providers: Vec<FontProviderDef>,
    pub skipped_providers: usize,
}

/// F24 (v104): Installation summary returned after applying `font/default.json` providers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FontInstallReport {
    pub bitmap_glyphs: usize,
    pub space_glyphs: usize,
    pub missing_textures: Vec<String>,
}

/// Convert a Minecraft font `bitmap.file` resource location (e.g. `"minecraft:font/icons.png"`,
/// `"custom:hud/badges.png"`, or `"font/icons.png"`) into a resource-pack archive relative path.
pub fn font_bitmap_resource_path(file_ref: &str) -> String {
    let trimmed = file_ref.trim();
    let (ns, raw_path) = match trimmed.split_once(':') {
        Some((ns, p)) if !ns.is_empty() => (ns, p),
        _ => ("minecraft", trimmed),
    };
    let clean = raw_path.trim_start_matches('/');
    if clean.ends_with(".png") {
        format!("assets/{ns}/textures/{clean}")
    } else {
        format!("assets/{ns}/textures/{clean}.png")
    }
}

/// F24 (v104): Parse resource-pack `font/default.json`, extracting `bitmap` and `space` providers
/// (including negative advances and Private Use Area U+E000..U+F8FF server icon font sheets).
pub fn parse_font_definition_json(json_str: &str) -> Result<ParsedFontDefinition, String> {
    let root =
        parse_json(json_str).map_err(|e| format!("failed to parse font JSON: {e}"))?;
    let providers_val = root
        .get("providers")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "font JSON missing top-level 'providers' array".to_owned())?;

    let mut out = ParsedFontDefinition::default();
    for (idx, item) in providers_val.iter().enumerate() {
        let Some(kind) = item.get("type").and_then(|v| v.as_str()) else {
            log::warn!("[font] provider[{idx}] missing string 'type'; skipping");
            out.skipped_providers += 1;
            continue;
        };
        match kind {
            "space" => {
                let Some(adv_map) = item.get("advances").and_then(|v| v.as_object()) else {
                    log::warn!("[font] space provider[{idx}] missing 'advances' object; skipping");
                    out.skipped_providers += 1;
                    continue;
                };
                let mut advances = Vec::with_capacity(adv_map.len());
                for (k, v) in adv_map {
                    let mut chars_it = k.chars();
                    let Some(ch) = chars_it.next() else {
                        continue;
                    };
                    if chars_it.next().is_some() {
                        log::warn!(
                            "[font] space provider[{idx}] key '{k}' is not a single codepoint; skipping"
                        );
                        continue;
                    }
                    let Some(adv) = v.as_f64().map(|x| x as f32).filter(|x| x.is_finite()) else {
                        log::warn!(
                            "[font] space provider[{idx}] key '{k}' has non-numeric advance; skipping"
                        );
                        continue;
                    };
                    advances.push((ch, adv));
                }
                if !advances.is_empty() {
                    out.providers.push(FontProviderDef::Space { advances });
                }
            }
            "bitmap" => {
                let Some(file) = item
                    .get("file")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    log::warn!("[font] bitmap provider[{idx}] missing non-empty 'file'; skipping");
                    out.skipped_providers += 1;
                    continue;
                };
                let height = item
                    .get("height")
                    .and_then(|v| v.as_f64())
                    .map(|x| x as f32)
                    .filter(|x| x.is_finite() && *x > 0.0)
                    .unwrap_or(8.0);
                let raw_ascent = item
                    .get("ascent")
                    .and_then(|v| v.as_f64())
                    .map(|x| x as f32)
                    .filter(|x| x.is_finite())
                    .unwrap_or(7.0);
                let ascent = if raw_ascent > height {
                    log::warn!(
                        "[font] bitmap provider[{idx}] '{file}' has ascent ({raw_ascent}) > height ({height}); clamping to height"
                    );
                    height
                } else {
                    raw_ascent
                };
                let Some(chars_arr) = item.get("chars").and_then(|v| v.as_array()) else {
                    log::warn!(
                        "[font] bitmap provider[{idx}] '{file}' missing 'chars' array; skipping"
                    );
                    out.skipped_providers += 1;
                    continue;
                };
                let mut rows = Vec::with_capacity(chars_arr.len());
                let mut expected_cols: Option<usize> = None;
                let mut valid = true;
                for row_v in chars_arr {
                    let Some(s) = row_v.as_str() else {
                        valid = false;
                        break;
                    };
                    let col_cnt = s.chars().count();
                    if col_cnt == 0 {
                        valid = false;
                        break;
                    }
                    if let Some(exp) = expected_cols {
                        if col_cnt != exp {
                            log::warn!(
                                "[font] bitmap provider[{idx}] '{file}' has ragged row width ({col_cnt} != {exp}); skipping"
                            );
                            valid = false;
                            break;
                        }
                    } else {
                        expected_cols = Some(col_cnt);
                    }
                    rows.push(s.to_owned());
                }
                if !valid || rows.is_empty() {
                    out.skipped_providers += 1;
                    continue;
                }
                out.providers.push(FontProviderDef::Bitmap {
                    file: file.to_owned(),
                    ascent,
                    height,
                    chars: rows,
                });
            }
            _ => {
                out.skipped_providers += 1;
            }
        }
    }
    Ok(out)
}
