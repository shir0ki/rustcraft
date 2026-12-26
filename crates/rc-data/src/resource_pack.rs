//! Official Minecraft Java Edition `26.4.1` `pack.mcmeta` parser and multi-pack
//! priority resource stack resolver (`Server` > `User` > `Vanilla`), supporting
//! `supported_formats` (all 3 Mojang syntaxes), version-gated `overlays.entries`,
//! and `filter.block` masking rules with zero external dependencies.

use rc_world::json::{JsonVal, parse_json};
use std::collections::BTreeSet;

const MAX_JSON_DEPTH: usize = 32;

/// Inclusive `pack_format` compatibility range.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct FormatRange {
    pub min_inclusive: u32,
    pub max_inclusive: u32,
}

impl FormatRange {
    #[inline]
    pub const fn single(v: u32) -> Self {
        Self {
            min_inclusive: v,
            max_inclusive: v,
        }
    }

    #[inline]
    pub const fn contains(self, pack_format: u32) -> bool {
        pack_format >= self.min_inclusive && pack_format <= self.max_inclusive
    }
}

/// Single version-gated overlay directory entry inside `pack.mcmeta` `overlays.entries`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackOverlayEntry {
    pub directory: String,
    pub formats: FormatRange,
}

/// Resource filter block rule inside `pack.mcmeta` `filter.block`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackFilterRule {
    pub namespace_pattern: Option<String>,
    pub path_pattern: Option<String>,
}

impl PackFilterRule {
    /// Returns true if this filter rule blocks `(namespace, path)` from falling through
    /// to lower-priority resource packs.
    pub fn matches_resource(&self, namespace: &str, path: &str) -> bool {
        let ns_ok = match &self.namespace_pattern {
            Some(pat) => wildcard_match(pat, namespace),
            None => true,
        };
        let path_ok = match &self.path_pattern {
            Some(pat) => wildcard_match(pat, path),
            None => true,
        };
        ns_ok && path_ok
    }
}

/// Parsed official `pack.mcmeta` manifest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackMcmeta {
    pub pack_format: u32,
    pub supported_formats: FormatRange,
    pub description: String,
    pub overlays: Vec<PackOverlayEntry>,
    pub filter_blocks: Vec<PackFilterRule>,
}

impl PackMcmeta {
    /// Returns true if this pack is compatible with `target_pack_format`.
    #[inline]
    pub fn is_compatible(&self, target_pack_format: u32) -> bool {
        self.supported_formats.contains(target_pack_format)
    }

    /// Return all overlay directories active for `target_pack_format` in manifest order.
    pub fn active_overlays(&self, target_pack_format: u32) -> Vec<&str> {
        self.overlays
            .iter()
            .filter(|e| e.formats.contains(target_pack_format))
            .map(|e| e.directory.as_str())
            .collect()
    }
}

/// Priority tier for a loaded resource pack.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum PackTier {
    /// Highest priority: server-pushed resource pack.
    Server = 0,
    /// User-enabled resource packs (ordered highest to lowest within tier).
    User = 1,
    /// Lowest priority: built-in Vanilla default assets.
    Vanilla = 2,
}

/// Single resource pack registered in a [`ResourcePackStack`].
#[derive(Clone, Debug)]
pub struct ResourcePackEntry {
    pub id: String,
    pub tier: PackTier,
    pub meta: PackMcmeta,
    /// Normalized forward-slash relative file paths present in this pack
    /// (e.g. `"assets/minecraft/textures/block/stone.png"` or `"overlay_dir/assets/minecraft/..."`).
    pub files: BTreeSet<String>,
}

/// Result of resolving an asset path through a [`ResourcePackStack`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedResourceHit {
    pub pack_id: String,
    pub tier: PackTier,
    /// Active overlay directory that matched, or `None` if matched at the pack root.
    pub overlay: Option<String>,
    /// Concrete relative path inside the matched pack.
    pub resolved_path: String,
}

/// Multi-pack priority stack (`Server` > `User` > `Vanilla`) with overlay & filter resolution.
#[derive(Clone, Debug, Default)]
pub struct ResourcePackStack {
    packs: Vec<ResourcePackEntry>,
}

impl ResourcePackStack {
    pub fn new() -> Self {
        Self { packs: Vec::new() }
    }

    /// Add a pack to the stack. Within each [`PackTier`], earlier-added packs take higher priority.
    pub fn push_pack(&mut self, pack: ResourcePackEntry) {
        self.packs.push(pack);
        self.packs.sort_by_key(|p| p.tier);
    }

    /// Resolve a relative asset path (e.g. `"assets/minecraft/textures/block/stone.png"`)
    /// for `target_pack_format`, honoring pack tier priority, version-gated overlays
    /// (later overlays override earlier overlays and pack root), and `filter.block` masking.
    pub fn resolve(
        &self,
        target_pack_format: u32,
        relative_asset_path: &str,
    ) -> Option<ResolvedResourceHit> {
        let norm = normalize_rel_path(relative_asset_path);
        if norm.is_empty() {
            return None;
        }
        let (ns, sub_path) = split_asset_namespace_path(&norm);

        for pack in &self.packs {
            // 1. Check active overlays from highest priority (last) to lowest (first)
            for overlay in pack
                .meta
                .active_overlays(target_pack_format)
                .into_iter()
                .rev()
            {
                let candidate = format!("{overlay}/{norm}");
                if pack.files.contains(&candidate) {
                    return Some(ResolvedResourceHit {
                        pack_id: pack.id.clone(),
                        tier: pack.tier,
                        overlay: Some(overlay.to_owned()),
                        resolved_path: candidate,
                    });
                }
            }

            // 2. Check pack root
            if pack.files.contains(&norm) {
                return Some(ResolvedResourceHit {
                    pack_id: pack.id.clone(),
                    tier: pack.tier,
                    overlay: None,
                    resolved_path: norm,
                });
            }

            // 3. Apply `filter.block`: if this pack blocks `(ns, sub_path)`, stop fallback to lower packs
            if let (Some(n), Some(p)) = (ns, sub_path) {
                if pack
                    .meta
                    .filter_blocks
                    .iter()
                    .any(|rule| rule.matches_resource(n, p))
                {
                    return None;
                }
            }
        }
        None
    }
}

fn normalize_rel_path(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_owned()
}

fn split_asset_namespace_path(norm: &str) -> (Option<&str>, Option<&str>) {
    let Some(rest) = norm.strip_prefix("assets/") else {
        return (None, None);
    };
    match rest.split_once('/') {
        Some((ns, path)) if !ns.is_empty() && !path.is_empty() => (Some(ns), Some(path)),
        _ => (None, None),
    }
}

/// Simple wildcard matcher supporting `*` (0+ chars), `?` (1 char), and optional `^`/`$`/`.*`
/// patterns commonly used in Vanilla `pack.mcmeta` `filter.block`.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let mut pat = pattern.trim();
    if let Some(stripped) = pat.strip_prefix('^') {
        pat = stripped;
    }
    if let Some(stripped) = pat.strip_suffix('$') {
        pat = stripped;
    }
    // Convert basic regex `.*` and `\.` into glob tokens for practical pack.mcmeta compatibility
    let glob = pat.replace(".*", "*").replace("\\.", ".");
    let p: Vec<char> = glob.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Parse an official Minecraft `pack.mcmeta` JSON document.
pub fn parse_pack_mcmeta(json: &str) -> Result<PackMcmeta, String> {
    let root = parse_json(json)?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| "pack.mcmeta root must be a JSON object".to_owned())?;

    let pack_obj = root_obj
        .get("pack")
        .and_then(JsonVal::as_object)
        .ok_or_else(|| "pack.mcmeta missing 'pack' object".to_owned())?;

    let pack_format = parse_u32_val(
        pack_obj
            .get("pack_format")
            .ok_or_else(|| "pack.mcmeta missing 'pack.pack_format'".to_owned())?,
        "pack.pack_format",
    )?;

    let supported_formats = match pack_obj.get("supported_formats") {
        Some(val) => parse_format_range(val, "pack.supported_formats")?,
        None => FormatRange::single(pack_format),
    };

    let description = match pack_obj.get("description") {
        Some(val) => flatten_text_component(val, 0),
        None => String::new(),
    };

    let mut overlays = Vec::new();
    if let Some(ov_val) = root_obj.get("overlays") {
        let ov_obj = ov_val
            .as_object()
            .ok_or_else(|| "'overlays' must be a JSON object".to_owned())?;
        if let Some(entries_val) = ov_obj.get("entries") {
            let entries = entries_val
                .as_array()
                .ok_or_else(|| "'overlays.entries' must be a JSON array".to_owned())?;
            for entry in entries {
                let eobj = entry
                    .as_object()
                    .ok_or_else(|| "overlay entry must be a JSON object".to_owned())?;
                let dir_raw = eobj
                    .get("directory")
                    .and_then(JsonVal::as_str)
                    .ok_or_else(|| "overlay entry missing 'directory'".to_owned())?;
                let dir = dir_raw.trim();
                let valid_dir = !dir.is_empty()
                    && !dir.starts_with('/')
                    && !dir.ends_with('/')
                    && !dir.contains('\\')
                    && !dir.contains('\0')
                    && !dir.contains(':')
                    && dir
                        .split('/')
                        .all(|seg| !seg.is_empty() && seg != "." && seg != "..");
                if !valid_dir {
                    return Err(format!("invalid overlay directory '{dir_raw}'"));
                }
                let formats = parse_format_range(
                    eobj.get("formats")
                        .ok_or_else(|| format!("overlay '{dir}' missing 'formats'"))?,
                    "overlays.entries[].formats",
                )?;
                overlays.push(PackOverlayEntry {
                    directory: dir.to_owned(),
                    formats,
                });
            }
        }
    }

    let mut filter_blocks = Vec::new();
    if let Some(f_val) = root_obj.get("filter") {
        let f_obj = f_val
            .as_object()
            .ok_or_else(|| "'filter' must be a JSON object".to_owned())?;
        if let Some(block_val) = f_obj.get("block") {
            let arr = block_val
                .as_array()
                .ok_or_else(|| "'filter.block' must be a JSON array".to_owned())?;
            for item in arr {
                let bobj = item
                    .as_object()
                    .ok_or_else(|| "filter.block entry must be a JSON object".to_owned())?;
                let namespace_pattern = bobj
                    .get("namespace")
                    .and_then(JsonVal::as_str)
                    .map(ToOwned::to_owned);
                let path_pattern = bobj
                    .get("path")
                    .and_then(JsonVal::as_str)
                    .map(ToOwned::to_owned);
                filter_blocks.push(PackFilterRule {
                    namespace_pattern,
                    path_pattern,
                });
            }
        }
    }

    Ok(PackMcmeta {
        pack_format,
        supported_formats,
        description,
        overlays,
        filter_blocks,
    })
}

fn parse_u32_val(val: &JsonVal, field: &str) -> Result<u32, String> {
    let n = val
        .as_f64()
        .ok_or_else(|| format!("'{field}' must be an integer"))?;
    if !n.is_finite() || n < 0.0 || n.fract() != 0.0 || n > u32::MAX as f64 {
        return Err(format!("invalid unsigned integer for '{field}'"));
    }
    Ok(n as u32)
}

fn parse_format_range(val: &JsonVal, field: &str) -> Result<FormatRange, String> {
    match val {
        JsonVal::Num(_) => Ok(FormatRange::single(parse_u32_val(val, field)?)),
        JsonVal::Array(arr) => {
            if arr.len() != 2 {
                return Err(format!("'{field}' array must have exactly 2 elements"));
            }
            let min = parse_u32_val(&arr[0], field)?;
            let max = parse_u32_val(&arr[1], field)?;
            if min > max {
                return Err(format!("'{field}' min ({min}) > max ({max})"));
            }
            Ok(FormatRange {
                min_inclusive: min,
                max_inclusive: max,
            })
        }
        JsonVal::Object(obj) => {
            let min = parse_u32_val(
                obj.get("min_inclusive")
                    .ok_or_else(|| format!("'{field}' missing 'min_inclusive'"))?,
                "min_inclusive",
            )?;
            let max = parse_u32_val(
                obj.get("max_inclusive")
                    .ok_or_else(|| format!("'{field}' missing 'max_inclusive'"))?,
                "max_inclusive",
            )?;
            if min > max {
                return Err(format!(
                    "'{field}' min_inclusive ({min}) > max_inclusive ({max})"
                ));
            }
            Ok(FormatRange {
                min_inclusive: min,
                max_inclusive: max,
            })
        }
        _ => Err(format!(
            "'{field}' must be an integer, [min, max] array, or {{min_inclusive, max_inclusive}} object"
        )),
    }
}

fn flatten_text_component(val: &JsonVal, depth: usize) -> String {
    if depth > MAX_JSON_DEPTH {
        return String::new();
    }
    match val {
        JsonVal::Str(s) => s.clone(),
        JsonVal::Array(arr) => {
            let mut out = String::new();
            for item in arr {
                out.push_str(&flatten_text_component(item, depth + 1));
            }
            out
        }
        JsonVal::Object(obj) => {
            let mut out = String::new();
            if let Some(t) = obj.get("text").and_then(JsonVal::as_str) {
                out.push_str(t);
            } else if let Some(t) = obj.get("translate").and_then(JsonVal::as_str) {
                out.push_str(t);
            }
            if let Some(extra) = obj.get("extra") {
                out.push_str(&flatten_text_component(extra, depth + 1));
            }
            out
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_three_supported_formats_syntaxes_and_text_components() {
        let single = r#"{"pack":{"pack_format":64,"supported_formats":64,"description":"Simple"}}"#;
        let m1 = parse_pack_mcmeta(single).unwrap();
        assert_eq!(m1.supported_formats, FormatRange::single(64));
        assert_eq!(m1.description, "Simple");

        let arr = r#"{"pack":{"pack_format":64,"supported_formats":[34,64],"description":{"text":"Fancy ","extra":[{"text":"Pack"}]}}}"#;
        let m2 = parse_pack_mcmeta(arr).unwrap();
        assert_eq!(
            m2.supported_formats,
            FormatRange {
                min_inclusive: 34,
                max_inclusive: 64
            }
        );
        assert_eq!(m2.description, "Fancy Pack");

        let obj = r#"{"pack":{"pack_format":64,"supported_formats":{"min_inclusive":46,"max_inclusive":70},"description":["A","B"]}}"#;
        let m3 = parse_pack_mcmeta(obj).unwrap();
        assert!(m3.is_compatible(64));
        assert!(!m3.is_compatible(45));
        assert_eq!(m3.description, "AB");
    }

    #[test]
    fn filters_overlays_by_pack_format_and_resolves_multi_pack_stack_with_filters() {
        let user_mcmeta = r#"{
            "pack": { "pack_format": 64, "supported_formats": [34, 64], "description": "User Pack" },
            "overlays": {
                "entries": [
                    { "directory": "overlay_old", "formats": [34, 45] },
                    { "directory": "overlay_26", "formats": {"min_inclusive": 46, "max_inclusive": 64} }
                ]
            },
            "filter": {
                "block": [
                    { "namespace": "minecraft", "path": "textures/gui/hidden_*" }
                ]
            }
        }"#;
        let user_meta = parse_pack_mcmeta(user_mcmeta).unwrap();
        assert_eq!(user_meta.active_overlays(64), vec!["overlay_26"]);
        assert_eq!(user_meta.active_overlays(40), vec!["overlay_old"]);

        let vanilla_meta =
            parse_pack_mcmeta(r#"{"pack":{"pack_format":64,"description":"Vanilla"}}"#).unwrap();
        let server_meta =
            parse_pack_mcmeta(r#"{"pack":{"pack_format":64,"description":"Server"}}"#).unwrap();

        let mut stack = ResourcePackStack::new();
        // Push in arbitrary order; stack sorts Server > User > Vanilla
        stack.push_pack(ResourcePackEntry {
            id: "vanilla".to_owned(),
            tier: PackTier::Vanilla,
            meta: vanilla_meta,
            files: BTreeSet::from([
                "assets/minecraft/textures/block/stone.png".to_owned(),
                "assets/minecraft/textures/block/dirt.png".to_owned(),
                "assets/minecraft/textures/gui/hidden_banner.png".to_owned(),
            ]),
        });
        stack.push_pack(ResourcePackEntry {
            id: "user_hd".to_owned(),
            tier: PackTier::User,
            meta: user_meta,
            files: BTreeSet::from([
                "assets/minecraft/textures/block/stone.png".to_owned(),
                "overlay_26/assets/minecraft/textures/block/stone.png".to_owned(),
            ]),
        });
        stack.push_pack(ResourcePackEntry {
            id: "server_pack".to_owned(),
            tier: PackTier::Server,
            meta: server_meta,
            files: BTreeSet::from(["assets/minecraft/textures/block/dirt.png".to_owned()]),
        });

        // Server tier beats Vanilla
        let dirt = stack
            .resolve(64, "assets/minecraft/textures/block/dirt.png")
            .unwrap();
        assert_eq!(dirt.pack_id, "server_pack");
        assert_eq!(dirt.tier, PackTier::Server);
        assert_eq!(dirt.overlay, None);

        // User active overlay beats User root and Vanilla
        let stone = stack
            .resolve(64, "assets/minecraft/textures/block/stone.png")
            .unwrap();
        assert_eq!(stone.pack_id, "user_hd");
        assert_eq!(stone.overlay.as_deref(), Some("overlay_26"));
        assert_eq!(
            stone.resolved_path,
            "overlay_26/assets/minecraft/textures/block/stone.png"
        );

        // Filter rule in User pack blocks fallback to Vanilla for hidden_banner.png
        assert!(
            stack
                .resolve(64, "assets/minecraft/textures/gui/hidden_banner.png")
                .is_none()
        );
    }
}
