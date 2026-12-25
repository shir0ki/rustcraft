//! Zero-dependency Vanilla `26.4.1` `blockstates/*.json` parser, variant/multipart matcher,
//! deterministic weighted selection, and X/Y rotation + `uvlock` quad resolver.

use std::collections::BTreeMap;

use crate::block_model::{BlockFace, RawBlockModel, ResolvedBlockModel, resolve_block_model_chain};
use crate::non_cube::{MeshQuad, TexturedModelQuad};

const MAX_JSON_DEPTH: usize = 32;

/// Single applied model reference selected from a Vanilla `blockstates/*.json` entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppliedModelRef {
    pub model: String,
    /// X-axis rotation in degrees (`0`, `90`, `180`, `270`).
    pub rot_x: u16,
    /// Y-axis rotation in degrees (`0`, `90`, `180`, `270`).
    pub rot_y: u16,
    /// Keep texture UVs world-aligned across X/Y blockstate rotations.
    pub uvlock: bool,
}

/// Weighted model candidate inside a `variants` or `multipart.apply` entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeightedModelEntry {
    pub model_ref: AppliedModelRef,
    pub weight: u32,
}

/// Predicate tree inside a `multipart` case's `when` clause.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MultipartCondition {
    /// Every key in the map must match one of its `|`-separated candidate values.
    MatchAll(BTreeMap<String, Vec<String>>),
    /// All child conditions must hold.
    And(Vec<MultipartCondition>),
    /// At least one child condition must hold.
    Or(Vec<MultipartCondition>),
}

impl MultipartCondition {
    /// Evaluate this condition against the block's current state property map.
    pub fn matches(&self, props: &BTreeMap<String, String>) -> bool {
        match self {
            Self::MatchAll(req) => req.iter().all(|(k, allowed)| {
                props
                    .get(k)
                    .map(|actual| allowed.iter().any(|cand| cand == actual))
                    .unwrap_or(false)
            }),
            Self::And(list) => list.iter().all(|c| c.matches(props)),
            Self::Or(list) => list.iter().any(|c| c.matches(props)),
        }
    }
}

/// One `multipart` rule (`when` optional; `None` applies unconditionally).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultipartCase {
    pub when: Option<MultipartCondition>,
    pub apply: Vec<WeightedModelEntry>,
}

/// Parsed Vanilla `blockstates/*.json` definition (`variants` or `multipart`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BlockStateDefinition {
    Variants(Vec<(BTreeMap<String, String>, Vec<WeightedModelEntry>)>),
    Multipart(Vec<MultipartCase>),
}

impl BlockStateDefinition {
    /// Parse a comma-separated property string like `"facing=north,half=bottom,shape=straight"`
    /// into an order-independent `BTreeMap`.
    pub fn parse_property_pairs(state_str: &str) -> Result<BTreeMap<String, String>, String> {
        let mut map = BTreeMap::new();
        let trimmed = state_str.trim();
        if trimmed.is_empty() {
            return Ok(map);
        }
        for pair in trimmed.split(',') {
            let pair = pair.trim();
            if pair.is_empty() {
                return Err(format!("empty property pair in variant key: '{state_str}'"));
            }
            let (k, v) = pair
                .split_once('=')
                .ok_or_else(|| format!("missing '=' in variant property '{pair}'"))?;
            let k = k.trim();
            let v = v.trim();
            if k.is_empty() || v.is_empty() {
                return Err(format!("empty property key or value in '{pair}'"));
            }
            map.insert(k.to_owned(), v.to_owned());
        }
        Ok(map)
    }

    /// For `Variants`, return the matching slice of [`WeightedModelEntry`] candidates without collapsing weights.
    pub fn matching_variant_entries(
        &self,
        props: &BTreeMap<String, String>,
    ) -> Option<&[WeightedModelEntry]> {
        let Self::Variants(variants) = self else {
            return None;
        };
        let mut exact: Option<&[WeightedModelEntry]> = None;
        let mut best_subset: Option<(usize, &[WeightedModelEntry])> = None;
        let mut wildcard: Option<&[WeightedModelEntry]> = None;

        for (cond, entries) in variants {
            if cond.is_empty() {
                wildcard = Some(entries.as_slice());
            } else if cond == props {
                exact = Some(entries.as_slice());
                break;
            } else if cond.iter().all(|(k, v)| props.get(k) == Some(v)) {
                let specificity = cond.len();
                if best_subset.is_none_or(|(best_len, _)| specificity > best_len) {
                    best_subset = Some((specificity, entries.as_slice()));
                }
            }
        }
        exact.or_else(|| best_subset.map(|(_, e)| e)).or(wildcard)
    }

    /// Select all applicable [`AppliedModelRef`] entries for block properties `props` at world
    /// coordinate `pos = [x, y, z]`. Weighted variants are chosen deterministically from `pos`.
    pub fn select_models(
        &self,
        props: &BTreeMap<String, String>,
        pos: [i32; 3],
    ) -> Vec<AppliedModelRef> {
        match self {
            Self::Variants(variants) => {
                // Exact property match first (order-independent via BTreeMap equality),
                // then subset match where every required variant key matches `props`,
                // then empty `""` wildcard fallback.
                let mut exact: Option<&[WeightedModelEntry]> = None;
                let mut best_subset: Option<(usize, &[WeightedModelEntry])> = None;
                let mut wildcard: Option<&[WeightedModelEntry]> = None;

                for (cond, entries) in variants {
                    if cond.is_empty() {
                        wildcard = Some(entries.as_slice());
                    } else if cond == props {
                        exact = Some(entries.as_slice());
                        break;
                    } else if cond.iter().all(|(k, v)| props.get(k) == Some(v)) {
                        let specificity = cond.len();
                        if best_subset.is_none_or(|(best_len, _)| specificity > best_len) {
                            best_subset = Some((specificity, entries.as_slice()));
                        }
                    }
                }

                let chosen = exact.or_else(|| best_subset.map(|(_, e)| e)).or(wildcard);
                match chosen.and_then(|e| select_weighted_model(e, pos)) {
                    Some(m) => vec![m.clone()],
                    None => Vec::new(),
                }
            }
            Self::Multipart(cases) => {
                let mut out = Vec::new();
                for (case_idx, case) in cases.iter().enumerate() {
                    let matched = match &case.when {
                        Some(cond) => cond.matches(props),
                        None => true,
                    };
                    if matched {
                        let mixed_pos = [
                            pos[0].wrapping_add((case_idx as i32).wrapping_mul(31)),
                            pos[1],
                            pos[2],
                        ];
                        if let Some(m) = select_weighted_model(&case.apply, mixed_pos) {
                            out.push(m.clone());
                        }
                    }
                }
                out
            }
        }
    }
}

/// Deterministic coordinate hash matching Vanilla's flicker-free weighted variant selection.
#[inline]
pub fn hash_block_pos(x: i32, y: i32, z: i32) -> u64 {
    let mut h =
        (x as i64).wrapping_mul(3_129_871) ^ ((z as i64).wrapping_mul(116_129_781)) ^ (y as i64);
    h = h
        .wrapping_mul(h)
        .wrapping_mul(42_317_861)
        .wrapping_add(h.wrapping_mul(11));
    let mut u = (h as u64) >> 16;
    // SplitMix64 finalizer for uniform distribution across small coordinates
    u ^= u >> 30;
    u = u.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    u ^= u >> 27;
    u = u.wrapping_mul(0x94d0_49bb_1331_11eb);
    u ^ (u >> 31)
}

/// Deterministically pick one [`AppliedModelRef`] from weighted candidates using world position.
pub fn select_weighted_model(
    entries: &[WeightedModelEntry],
    pos: [i32; 3],
) -> Option<&AppliedModelRef> {
    if entries.is_empty() {
        return None;
    }
    if entries.len() == 1 {
        return Some(&entries[0].model_ref);
    }
    let total_weight: u64 = entries.iter().map(|e| e.weight.max(1) as u64).sum();
    let mut pick = hash_block_pos(pos[0], pos[1], pos[2]) % total_weight;
    for entry in entries {
        let w = entry.weight.max(1) as u64;
        if pick < w {
            return Some(&entry.model_ref);
        }
        pick -= w;
    }
    Some(&entries[0].model_ref)
}

/// Parse a Vanilla `26.4.1` `blockstates/*.json` string into a [`BlockStateDefinition`].
pub fn parse_blockstate_json(json: &str) -> Result<BlockStateDefinition, String> {
    let mut parser = JsonParser::new(json);
    let root = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err("trailing characters after JSON root".to_owned());
    }
    let obj = root
        .as_object()
        .ok_or_else(|| "blockstate root must be a JSON object".to_owned())?;

    if let Some(variants_val) = obj.get("variants") {
        let variants_obj = variants_val
            .as_object()
            .ok_or_else(|| "'variants' must be a JSON object".to_owned())?;
        let mut variants = Vec::with_capacity(variants_obj.len());
        for (key, val) in variants_obj {
            let cond = BlockStateDefinition::parse_property_pairs(key)?;
            let models = parse_weighted_model_list(val)?;
            variants.push((cond, models));
        }
        Ok(BlockStateDefinition::Variants(variants))
    } else if let Some(mp_val) = obj.get("multipart") {
        let mp_arr = mp_val
            .as_array()
            .ok_or_else(|| "'multipart' must be a JSON array".to_owned())?;
        let mut cases = Vec::with_capacity(mp_arr.len());
        for item in mp_arr {
            let cobj = item
                .as_object()
                .ok_or_else(|| "multipart case must be a JSON object".to_owned())?;
            let when = match cobj.get("when") {
                Some(w) => Some(parse_multipart_condition(w, 0)?),
                None => None,
            };
            let apply_val = cobj
                .get("apply")
                .ok_or_else(|| "multipart case missing 'apply'".to_owned())?;
            let apply = parse_weighted_model_list(apply_val)?;
            cases.push(MultipartCase { when, apply });
        }
        Ok(BlockStateDefinition::Multipart(cases))
    } else {
        Err("blockstate JSON must contain either 'variants' or 'multipart'".to_owned())
    }
}

fn snap_quarter_turn(deg: f64) -> Result<u16, String> {
    if !deg.is_finite() {
        return Err("non-finite blockstate rotation".to_owned());
    }
    let norm = deg.rem_euclid(360.0).round() as u16 % 360;
    match norm {
        0 | 90 | 180 | 270 => Ok(norm),
        _ => Err(format!(
            "blockstate rotation must be a multiple of 90°, got {deg}"
        )),
    }
}

fn parse_single_weighted_model(val: &JsonVal) -> Result<WeightedModelEntry, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "model entry must be a JSON object".to_owned())?;
    let model = obj
        .get("model")
        .and_then(JsonVal::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "model entry missing non-empty 'model' string".to_owned())?
        .to_owned();
    let rot_x = match obj.get("x") {
        Some(v) => snap_quarter_turn(
            v.as_f64()
                .ok_or_else(|| "'x' must be a number".to_owned())?,
        )?,
        None => 0,
    };
    let rot_y = match obj.get("y") {
        Some(v) => snap_quarter_turn(
            v.as_f64()
                .ok_or_else(|| "'y' must be a number".to_owned())?,
        )?,
        None => 0,
    };
    let uvlock = match obj.get("uvlock") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| "'uvlock' must be a boolean".to_owned())?,
        None => false,
    };
    let weight = match obj.get("weight") {
        Some(v) => {
            let f = v
                .as_f64()
                .ok_or_else(|| "'weight' must be a number".to_owned())?;
            if !f.is_finite() || f < 1.0 {
                return Err(format!("'weight' must be >= 1, got {f}"));
            }
            (f.round() as u64).clamp(1, u32::MAX as u64) as u32
        }
        None => 1,
    };
    Ok(WeightedModelEntry {
        model_ref: AppliedModelRef {
            model,
            rot_x,
            rot_y,
            uvlock,
        },
        weight,
    })
}

fn parse_weighted_model_list(val: &JsonVal) -> Result<Vec<WeightedModelEntry>, String> {
    match val {
        JsonVal::Object(_) => Ok(vec![parse_single_weighted_model(val)?]),
        JsonVal::Array(arr) => {
            if arr.is_empty() {
                return Err("weighted model array must not be empty".to_owned());
            }
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(parse_single_weighted_model(item)?);
            }
            Ok(out)
        }
        _ => Err("model entry must be an object or array of objects".to_owned()),
    }
}

fn parse_multipart_condition(val: &JsonVal, depth: usize) -> Result<MultipartCondition, String> {
    if depth > MAX_JSON_DEPTH {
        return Err("multipart condition nesting depth exceeded".to_owned());
    }
    let obj = val
        .as_object()
        .ok_or_else(|| "'when' condition must be a JSON object".to_owned())?;

    let mut clauses: Vec<MultipartCondition> = Vec::new();
    let mut map = BTreeMap::new();

    for (k, v) in obj {
        if k == "OR" {
            let arr = v
                .as_array()
                .ok_or_else(|| "'OR' must be a JSON array".to_owned())?;
            let mut children = Vec::with_capacity(arr.len());
            for item in arr {
                children.push(parse_multipart_condition(item, depth + 1)?);
            }
            clauses.push(MultipartCondition::Or(children));
            continue;
        }
        if k == "AND" {
            let arr = v
                .as_array()
                .ok_or_else(|| "'AND' must be a JSON array".to_owned())?;
            let mut children = Vec::with_capacity(arr.len());
            for item in arr {
                children.push(parse_multipart_condition(item, depth + 1)?);
            }
            clauses.push(MultipartCondition::And(children));
            continue;
        }
        let raw = match v {
            JsonVal::Str(s) => s.clone(),
            JsonVal::Bool(b) => b.to_string(),
            JsonVal::Num(n) => {
                if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n < 9_223_372_036_854_775_808.0 {
                    format!("{}", *n as i64)
                } else {
                    n.to_string()
                }
            }
            _ => return Err(format!("invalid multipart property value for '{k}'")),
        };
        let alts: Vec<String> = raw
            .split('|')
            .map(|part| part.trim().to_owned())
            .filter(|part| !part.is_empty())
            .collect();
        if alts.is_empty() {
            return Err(format!("empty multipart property alternatives for '{k}'"));
        }
        map.insert(k.clone(), alts);
    }

    if !map.is_empty() {
        clauses.push(MultipartCondition::MatchAll(map));
    }
    let mut iter = clauses.into_iter();
    match (iter.next(), iter.next()) {
        (None, _) => Ok(MultipartCondition::MatchAll(BTreeMap::new())),
        (Some(single), None) => Ok(single),
        (Some(first), Some(second)) => {
            let mut all = Vec::with_capacity(2 + iter.len());
            all.push(first);
            all.push(second);
            all.extend(iter);
            Ok(MultipartCondition::And(all))
        }
    }
}

// ---------------------------------------------------------------------------
// BlockState X/Y Rotation + uvlock Quad Resolution
// ---------------------------------------------------------------------------

fn rotate_point_x_norm(p: [f32; 3], rot_x_deg: u16) -> [f32; 3] {
    match rot_x_deg % 360 {
        90 => [p[0], p[2], 1.0 - p[1]],
        180 => [p[0], 1.0 - p[1], 1.0 - p[2]],
        270 => [p[0], 1.0 - p[2], p[1]],
        _ => p,
    }
}

fn rotate_normal_x(n: [f32; 3], rot_x_deg: u16) -> [f32; 3] {
    match rot_x_deg % 360 {
        90 => [n[0], n[2], -n[1]],
        180 => [n[0], -n[1], -n[2]],
        270 => [n[0], -n[2], n[1]],
        _ => n,
    }
}

fn rotate_face_x(face: BlockFace, rot_x_deg: u16) -> BlockFace {
    match (face, rot_x_deg % 360) {
        (BlockFace::Up, 90) => BlockFace::North,
        (BlockFace::North, 90) => BlockFace::Down,
        (BlockFace::Down, 90) => BlockFace::South,
        (BlockFace::South, 90) => BlockFace::Up,
        (BlockFace::Up, 180) => BlockFace::Down,
        (BlockFace::Down, 180) => BlockFace::Up,
        (BlockFace::North, 180) => BlockFace::South,
        (BlockFace::South, 180) => BlockFace::North,
        (BlockFace::Up, 270) => BlockFace::South,
        (BlockFace::South, 270) => BlockFace::Down,
        (BlockFace::Down, 270) => BlockFace::North,
        (BlockFace::North, 270) => BlockFace::Up,
        _ => face,
    }
}

fn rotate_point_y_norm(p: [f32; 3], rot_y_deg: u16) -> [f32; 3] {
    match rot_y_deg % 360 {
        90 => [1.0 - p[2], p[1], p[0]],
        180 => [1.0 - p[0], p[1], 1.0 - p[2]],
        270 => [p[2], p[1], 1.0 - p[0]],
        _ => p,
    }
}

fn rotate_normal_y(n: [f32; 3], rot_y_deg: u16) -> [f32; 3] {
    match rot_y_deg % 360 {
        90 => [-n[2], n[1], n[0]],
        180 => [-n[0], n[1], -n[2]],
        270 => [n[2], n[1], -n[0]],
        _ => n,
    }
}

fn face_corners_pixel(face: BlockFace, from: [f32; 3], to: [f32; 3]) -> [[f32; 3]; 4] {
    let [x0, y0, z0] = from;
    let [x1, y1, z1] = to;
    match face {
        BlockFace::Down => [[x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [x0, y0, z0]],
        BlockFace::Up => [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
        BlockFace::North => [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
        BlockFace::South => [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        BlockFace::West => [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        BlockFace::East => [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
    }
}

fn face_tangent_uv(face: BlockFace) -> ([f32; 3], [f32; 3]) {
    // Tangent (+U along corner 0->1, +V along corner 1->2) matching `face_corners_pixel`.
    match face {
        BlockFace::Down => ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        BlockFace::Up => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        BlockFace::North => ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        BlockFace::South => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        BlockFace::West => ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        BlockFace::East => ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
    }
}

fn uvlock_counter_rotation_steps(
    orig_dir: BlockFace,
    rotated_dir: BlockFace,
    rot_x: u16,
    rot_y: u16,
) -> usize {
    let (orig_u, _) = face_tangent_uv(orig_dir);
    let rot_u = rotate_normal_y(rotate_normal_x(orig_u, rot_x), rot_y);
    let (target_u, target_v) = face_tangent_uv(rotated_dir);
    let du = rot_u[0] * target_u[0] + rot_u[1] * target_u[1] + rot_u[2] * target_u[2];
    let dv = rot_u[0] * target_v[0] + rot_u[1] * target_v[1] + rot_u[2] * target_v[2];
    if du > 0.5 {
        0
    } else if dv > 0.5 {
        1
    } else if du < -0.5 {
        2
    } else {
        3
    }
}

fn build_model_quads_xy<F>(
    model: &ResolvedBlockModel,
    origin: [f32; 3],
    rot_x: u16,
    rot_y: u16,
    uvlock: bool,
    neighbor_opaque: [bool; 6],
    tile_lookup: &mut F,
    out: &mut Vec<TexturedModelQuad>,
) where
    F: FnMut(&str) -> u32,
{
    let [ox, oy, oz] = origin;
    for elem in &model.elements {
        for (&dir, face) in &elem.faces {
            let mapped_cull = face
                .cullface
                .map(|cf| rotate_face_x(cf, rot_x).rotate_y(rot_y));
            if let Some(cf) = mapped_cull {
                if neighbor_opaque[cf.index()] {
                    continue;
                }
            }

            let raw_corners = face_corners_pixel(dir, elem.from, elem.to);
            let mut corners = [[0.0f32; 3]; 4];
            for (i, pt) in raw_corners.into_iter().enumerate() {
                let rotated_px = match elem.rotation {
                    Some(rot) => rot.apply_point(pt),
                    None => pt,
                };
                let norm = [
                    rotated_px[0] / 16.0,
                    rotated_px[1] / 16.0,
                    rotated_px[2] / 16.0,
                ];
                let rx = rotate_point_x_norm(norm, rot_x);
                let ry = rotate_point_y_norm(rx, rot_y);
                corners[i] = [ox + ry[0], oy + ry[1], oz + ry[2]];
            }

            let base_normal = match elem.rotation {
                Some(rot) => rot.apply_normal(dir.normal()),
                None => dir.normal(),
            };
            let normal = rotate_normal_y(rotate_normal_x(base_normal, rot_x), rot_y);

            let mut uvs = face.uv_corners(dir, elem.from, elem.to);
            if uvlock {
                let rotated_dir = rotate_face_x(dir, rot_x).rotate_y(rot_y);
                let steps = uvlock_counter_rotation_steps(dir, rotated_dir, rot_x, rot_y);
                if steps > 0 {
                    uvs.rotate_left(steps % 4);
                }
            }

            let tile_idx = tile_lookup(&face.texture);
            out.push(TexturedModelQuad {
                quad: MeshQuad {
                    corners,
                    normal,
                    tile_idx,
                },
                uvs,
                cullface: mapped_cull,
                texture: face.texture.clone(),
                tint_index: face.tintindex,
                ambient_occlusion: model.ambient_occlusion,
            });
        }
    }
}

/// Bake a single already-resolved [`ResolvedBlockModel`] with blockstate `rot_x`/`rot_y`/`uvlock`
/// into local `[0..1]^3` [`TexturedModelQuad`]s (without pre-culling so `cullface` is preserved).
pub fn bake_applied_model_quads<T>(
    model: &ResolvedBlockModel,
    mref: &AppliedModelRef,
    tile_lookup: &mut T,
    out: &mut Vec<TexturedModelQuad>,
) where
    T: FnMut(&str) -> u32,
{
    build_model_quads_xy(
        model,
        [0.0, 0.0, 0.0],
        mref.rot_x,
        mref.rot_y,
        mref.uvlock,
        [false; 6],
        tile_lookup,
        out,
    );
}

/// Resolve a Vanilla `BlockStateDefinition` for `props` at `block_pos`, loading each selected
/// model's `parent` inheritance chain via `model_loader` and emitting final X/Y-rotated quads
/// (with `uvlock` and `cullface` neighbor culling).
#[allow(clippy::too_many_arguments)]
pub fn resolve_blockstate_quads<M, T>(
    def: &BlockStateDefinition,
    props: &BTreeMap<String, String>,
    block_pos: [i32; 3],
    origin: [f32; 3],
    neighbor_opaque: [bool; 6],
    mut model_loader: M,
    mut tile_lookup: T,
) -> Vec<TexturedModelQuad>
where
    M: FnMut(&str) -> Option<RawBlockModel>,
    T: FnMut(&str) -> u32,
{
    let applied = def.select_models(props, block_pos);
    let mut out = Vec::new();
    for mref in &applied {
        let Some(resolved) = resolve_block_model_chain(&mref.model, &mut model_loader) else {
            continue;
        };
        build_model_quads_xy(
            &resolved,
            origin,
            mref.rot_x,
            mref.rot_y,
            mref.uvlock,
            neighbor_opaque,
            &mut tile_lookup,
            &mut out,
        );
    }
    out
}

// ---------------------------------------------------------------------------
// Minimal Self-Contained Zero-Dependency JSON Parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Array(Vec<JsonVal>),
    Object(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_object(&self) -> Option<&BTreeMap<String, JsonVal>> {
        match self {
            Self::Object(m) => Some(m),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Num(n) => Some(*n),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > MAX_JSON_DEPTH {
            return Err("JSON nesting depth exceeded".to_owned());
        }
        self.skip_ws();
        let b = self
            .peek()
            .ok_or_else(|| "unexpected end of JSON".to_owned())?;
        match b {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => self.expect_literal(b"true", JsonVal::Bool(true)),
            b'f' => self.expect_literal(b"false", JsonVal::Bool(false)),
            b'n' => self.expect_literal(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            other => Err(format!("unexpected JSON token '{}'", other as char)),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], val: JsonVal) -> Result<JsonVal, String> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err("invalid JSON literal".to_owned())
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err("expected '\"'".to_owned());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err("unterminated JSON string escape".to_owned());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = self
                            .bytes
                            .get(self.pos..self.pos + 4)
                            .ok_or_else(|| "truncated \\u escape".to_owned())?;
                        let hex_str = std::str::from_utf8(hex)
                            .map_err(|_| "invalid UTF-8 in \\u escape".to_owned())?;
                        let code = u32::from_str_radix(hex_str, 16)
                            .map_err(|_| "invalid hex in \\u escape".to_owned())?;
                        self.pos += 4;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("unknown JSON escape '\\{}'", esc as char)),
                }
            } else if b < 0x20 {
                return Err(format!(
                    "unescaped control character 0x{b:02x} in JSON string"
                ));
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                // Multi-byte UTF-8 sequence
                let start = self.pos - 1;
                while self.pos < self.bytes.len()
                    && self.bytes[self.pos] != b'"'
                    && self.bytes[self.pos] != b'\\'
                {
                    self.pos += 1;
                }
                let chunk = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "invalid UTF-8 in JSON string".to_owned())?;
                out.push_str(chunk);
            }
        }
        Err("unterminated JSON string".to_owned())
    }

    fn parse_number(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-' => self.pos += 1,
                _ => break,
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid UTF-8 in JSON number".to_owned())?;
        let n = s
            .parse::<f64>()
            .map_err(|_| format!("invalid JSON number '{s}'"))?;
        if !n.is_finite() {
            return Err(format!("non-finite JSON number '{s}'"));
        }
        Ok(JsonVal::Num(n))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut out = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(out));
        }
        loop {
            out.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(out));
                }
                _ => return Err("expected ',' or ']' in JSON array".to_owned()),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("expected ':' after JSON object key".to_owned());
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(map));
                }
                _ => return Err("expected ',' or '}' in JSON object".to_owned()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_model::parse_raw_block_model_json;

    #[test]
    fn variants_order_independent_matching_and_weighted_selection() {
        let stairs_json = r#"{
            "variants": {
                "facing=north,half=bottom,shape=straight": {
                    "model": "minecraft:block/oak_stairs",
                    "y": 270,
                    "uvlock": true
                },
                "facing=east,half=top,shape=straight": {
                    "model": "minecraft:block/oak_stairs",
                    "x": 180,
                    "uvlock": true
                }
            }
        }"#;
        let def = parse_blockstate_json(stairs_json).expect("valid stairs blockstate");
        // Query with properties in completely different order
        let props =
            BlockStateDefinition::parse_property_pairs("shape=straight,half=bottom,facing=north")
                .expect("valid props");
        let models = def.select_models(&props, [10, 64, -5]);
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].model, "minecraft:block/oak_stairs");
        assert_eq!(models[0].rot_x, 0);
        assert_eq!(models[0].rot_y, 270);
        assert!(models[0].uvlock);

        // Weighted grass/stone rotation is deterministic per coordinate and explores all weights
        let grass_json = r#"{
            "variants": {
                "": [
                    { "model": "minecraft:block/grass_block", "weight": 3 },
                    { "model": "minecraft:block/grass_block", "y": 90, "weight": 1 },
                    { "model": "minecraft:block/grass_block", "y": 180, "weight": 1 },
                    { "model": "minecraft:block/grass_block", "y": 270, "weight": 1 }
                ]
            }
        }"#;
        let grass_def = parse_blockstate_json(grass_json).expect("valid grass blockstate");
        let empty = BTreeMap::new();
        let a = grass_def.select_models(&empty, [42, 64, -17]);
        let b = grass_def.select_models(&empty, [42, 64, -17]);
        assert_eq!(a, b);
        let mut seen_rots = std::collections::HashSet::new();
        for x in 0..64 {
            let m = grass_def.select_models(&empty, [x, 64, x * 3]);
            seen_rots.insert(m[0].rot_y);
        }
        assert!(
            seen_rots.len() >= 3,
            "expected weighted selection to vary across coordinates"
        );
    }

    #[test]
    fn multipart_supports_unconditional_pipe_or_and_conditions() {
        let wall_json = r#"{
            "multipart": [
                {
                    "apply": { "model": "minecraft:block/cobblestone_wall_post" }
                },
                {
                    "when": { "east": "low|tall" },
                    "apply": { "model": "minecraft:block/cobblestone_wall_side", "y": 90, "uvlock": true }
                },
                {
                    "when": {
                        "OR": [
                            { "north": "tall" },
                            { "AND": [ { "west": "low" }, { "up": true } ] }
                        ]
                    },
                    "apply": { "model": "minecraft:block/cobblestone_wall_side_tall", "y": 270 }
                }
            ]
        }"#;
        let def = parse_blockstate_json(wall_json).expect("valid multipart");
        let props =
            BlockStateDefinition::parse_property_pairs("east=tall,west=low,up=true,north=none")
                .expect("valid props");
        let models = def.select_models(&props, [0, 64, 0]);
        assert_eq!(models.len(), 3);
        assert_eq!(models[0].model, "minecraft:block/cobblestone_wall_post");
        assert_eq!(models[1].model, "minecraft:block/cobblestone_wall_side");
        assert_eq!(models[1].rot_y, 90);
        assert_eq!(
            models[2].model,
            "minecraft:block/cobblestone_wall_side_tall"
        );
        assert_eq!(models[2].rot_y, 270);

        // When up=false and north=none, the 3rd case must NOT match
        let props2 =
            BlockStateDefinition::parse_property_pairs("east=none,west=low,up=false,north=none")
                .expect("valid props");
        let models2 = def.select_models(&props2, [0, 64, 0]);
        assert_eq!(models2.len(), 1);
        assert_eq!(models2[0].model, "minecraft:block/cobblestone_wall_post");
    }

    #[test]
    fn resolve_blockstate_quads_applies_xy_rotation_and_uvlock() {
        let bs_json = r#"{
            "variants": {
                "axis=z": { "model": "minecraft:block/oak_log", "x": 90, "uvlock": true },
                "axis=x": { "model": "minecraft:block/oak_log", "x": 90, "y": 90, "uvlock": false }
            }
        }"#;
        let model_json = r##"{
            "textures": { "top": "minecraft:block/oak_log_top", "side": "minecraft:block/oak_log" },
            "elements": [
                {
                    "from": [0, 0, 0],
                    "to": [16, 16, 16],
                    "faces": {
                        "up": { "uv": [0, 0, 16, 16], "texture": "#top", "cullface": "up" },
                        "north": { "uv": [0, 0, 16, 16], "texture": "#side", "cullface": "north" }
                    }
                }
            ]
        }"##;
        let def = parse_blockstate_json(bs_json).expect("valid bs");
        let raw_model = parse_raw_block_model_json(model_json).expect("valid model");

        let props_z = BlockStateDefinition::parse_property_pairs("axis=z").unwrap();
        let quads_z = resolve_blockstate_quads(
            &def,
            &props_z,
            [1, 2, 3],
            [1.0, 2.0, 3.0],
            [false; 6],
            |id| (id == "minecraft:block/oak_log").then(|| raw_model.clone()),
            |_| 7,
        );
        assert_eq!(quads_z.len(), 2);
        // Up face rotated by x=90 becomes North (cullface = North, normal = [0, 0, -1])
        let top_q = quads_z
            .iter()
            .find(|q| q.texture == "minecraft:block/oak_log_top")
            .unwrap();
        assert_eq!(top_q.cullface, Some(BlockFace::North));
        assert!((top_q.quad.normal[2] + 1.0).abs() < 1e-5);

        let props_x = BlockStateDefinition::parse_property_pairs("axis=x").unwrap();
        let quads_x = resolve_blockstate_quads(
            &def,
            &props_x,
            [1, 2, 3],
            [1.0, 2.0, 3.0],
            [false; 6],
            |id| (id == "minecraft:block/oak_log").then(|| raw_model.clone()),
            |_| 7,
        );
        let top_x = quads_x
            .iter()
            .find(|q| q.texture == "minecraft:block/oak_log_top")
            .unwrap();
        // Up -> x=90 -> North -> y=90 -> East
        assert_eq!(top_x.cullface, Some(BlockFace::East));
        assert!((top_x.quad.normal[0] - 1.0).abs() < 1e-5);
        // uvlock=true on face rotated onto North with x=90 counter-rotates UVs vs uvlock=false
        assert_ne!(top_q.uvs, top_x.uvs);
    }

    #[test]
    fn malformed_blockstate_json_returns_err_cleanly() {
        assert!(parse_blockstate_json("").is_err());
        assert!(parse_blockstate_json("{\"unknown\": {}}").is_err());
        assert!(parse_blockstate_json("{\"variants\": {\"badkey\": {\"model\": \"a\"}}}").is_err());
        assert!(
            parse_blockstate_json("{\"variants\": {\"\": {\"model\": \"a\", \"y\": 45}}}").is_err()
        );
        assert!(parse_blockstate_json("{\"variants\": {\"\": []}}").is_err());
        assert!(
            parse_blockstate_json("{\"multipart\": [{\"when\": {\"east\": \"low\"}}]}").is_err()
        );
    }
}
