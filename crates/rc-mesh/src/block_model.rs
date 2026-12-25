//! Pure-Rust Vanilla `models/block/*.json` Parser (with `parent` inheritance, `#texture` variable
//! resolution, 22.5°/45° element rotation + rescale, UV rotation & `cullface` mapping),
//! Translucent Quad Depth Sorter, and Multi-Threaded Background Chunk Meshing Worker Pool (`AsyncMeshPool`).

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use rc_world::{BlockRegistry, SectionPos, World};

use crate::{SectionMesh, mesh_section};

/// Single axis-aligned cuboid element parsed from a Vanilla `models/block/*.json` file.
#[derive(Copy, Clone, Debug)]
pub struct ModelElement {
    /// Min corner in `[0.0..=16.0]` Vanilla block pixel space.
    pub from: [f32; 3],
    /// Max corner in `[0.0..=16.0]` Vanilla block pixel space.
    pub to: [f32; 3],
    /// Y-axis blockstate rotation in degrees (`0`, `90`, `180`, `270`).
    pub rot_y_deg: u16,
}

impl ModelElement {
    /// Convert `[0..16]` Vanilla pixel coordinates into normalized `[0..1]` block space, applying Y rotation.
    pub fn normalized_bounds(self) -> ([f32; 3], [f32; 3]) {
        let f = [
            self.from[0] / 16.0,
            self.from[1] / 16.0,
            self.from[2] / 16.0,
        ];
        let t = [self.to[0] / 16.0, self.to[1] / 16.0, self.to[2] / 16.0];
        match self.rot_y_deg % 360 {
            90 => ([1.0 - t[2], f[1], f[0]], [1.0 - f[2], t[1], t[0]]),
            180 => (
                [1.0 - t[0], f[1], 1.0 - t[2]],
                [1.0 - f[0], t[1], 1.0 - f[2]],
            ),
            270 => ([f[2], f[1], 1.0 - t[0]], [t[2], t[1], 1.0 - f[0]]),
            _ => (f, t),
        }
    }
}

/// Cardinal block face direction matching Vanilla JSON `faces` & `cullface` keys.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum BlockFace {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl BlockFace {
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "down" | "bottom" => Some(Self::Down),
            "up" | "top" => Some(Self::Up),
            "north" => Some(Self::North),
            "south" => Some(Self::South),
            "west" => Some(Self::West),
            "east" => Some(Self::East),
            _ => None,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn normal(self) -> [f32; 3] {
        match self {
            Self::Down => [0.0, -1.0, 0.0],
            Self::Up => [0.0, 1.0, 0.0],
            Self::North => [0.0, 0.0, -1.0],
            Self::South => [0.0, 0.0, 1.0],
            Self::West => [-1.0, 0.0, 0.0],
            Self::East => [1.0, 0.0, 0.0],
        }
    }

    /// Rotate face direction clockwise around +Y by `0`, `90`, `180`, or `270` degrees.
    pub fn rotate_y(self, rot_y_deg: u16) -> Self {
        match (self, rot_y_deg % 360) {
            (Self::Down, _) => Self::Down,
            (Self::Up, _) => Self::Up,
            (Self::North, 90) => Self::East,
            (Self::East, 90) => Self::South,
            (Self::South, 90) => Self::West,
            (Self::West, 90) => Self::North,
            (Self::North, 180) => Self::South,
            (Self::South, 180) => Self::North,
            (Self::East, 180) => Self::West,
            (Self::West, 180) => Self::East,
            (Self::North, 270) => Self::West,
            (Self::West, 270) => Self::South,
            (Self::South, 270) => Self::East,
            (Self::East, 270) => Self::North,
            _ => self,
        }
    }
}

/// Element rotation axis (`"x"`, `"y"`, `"z"`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RotationAxis {
    X,
    Y,
    Z,
}

impl RotationAxis {
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "x" | "X" => Some(Self::X),
            "y" | "Y" => Some(Self::Y),
            "z" | "Z" => Some(Self::Z),
            _ => None,
        }
    }
}

/// Vanilla element-level rotation (`origin` in `[0..16]`, `axis`, `angle` in `{-45, -22.5, 0, 22.5, 45}`, `rescale`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ElementRotation {
    pub origin: [f32; 3],
    pub axis: RotationAxis,
    pub angle: f32,
    pub rescale: bool,
}

impl ElementRotation {
    /// Apply Vanilla element rotation around `origin` (in `[0..16]` pixel space) with optional `rescale`.
    pub fn apply_point(&self, p: [f32; 3]) -> [f32; 3] {
        let angle = if self.angle.is_finite() {
            self.angle
        } else {
            0.0
        };
        let rad = angle.to_radians();
        let (sin_a, cos_a) = rad.sin_cos();
        let scale = if self.rescale && cos_a.abs() > 1e-4 {
            1.0 / cos_a.abs()
        } else {
            1.0
        };
        let dx = p[0] - self.origin[0];
        let dy = p[1] - self.origin[1];
        let dz = p[2] - self.origin[2];
        let (rx, ry, rz) = match self.axis {
            RotationAxis::X => (
                dx,
                (dy * cos_a - dz * sin_a) * scale,
                (dy * sin_a + dz * cos_a) * scale,
            ),
            RotationAxis::Y => (
                (dx * cos_a + dz * sin_a) * scale,
                dy,
                (-dx * sin_a + dz * cos_a) * scale,
            ),
            RotationAxis::Z => (
                (dx * cos_a - dy * sin_a) * scale,
                (dx * sin_a + dy * cos_a) * scale,
                dz,
            ),
        };
        [
            self.origin[0] + rx,
            self.origin[1] + ry,
            self.origin[2] + rz,
        ]
    }

    /// Rotate a unit normal vector around `self.axis` by `self.angle` (without `rescale`), re-normalized.
    pub fn apply_normal(&self, n: [f32; 3]) -> [f32; 3] {
        let angle = if self.angle.is_finite() {
            self.angle
        } else {
            0.0
        };
        let (sin_a, cos_a) = angle.to_radians().sin_cos();
        let [nx, ny, nz] = n;
        let (rx, ry, rz) = match self.axis {
            RotationAxis::X => (nx, ny * cos_a - nz * sin_a, ny * sin_a + nz * cos_a),
            RotationAxis::Y => (nx * cos_a + nz * sin_a, ny, -nx * sin_a + nz * cos_a),
            RotationAxis::Z => (nx * cos_a - ny * sin_a, nx * sin_a + ny * cos_a, nz),
        };
        let len = (rx * rx + ry * ry + rz * rz).sqrt();
        if len > 1e-6 {
            [rx / len, ry / len, rz / len]
        } else {
            n
        }
    }
}

/// Single face descriptor inside a Vanilla block model element.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelFace {
    /// Optional `[u1, v1, u2, v2]` in `[0..16]` pixel UV space.
    pub uv: Option<[f32; 4]>,
    /// Raw (`#side`) or resolved (`minecraft:block/oak_planks`) texture reference.
    pub texture: String,
    /// Optional neighbor face direction that culls this face when opaque.
    pub cullface: Option<BlockFace>,
    /// Clockwise UV texture rotation in degrees (`0`, `90`, `180`, `270`).
    pub rotation: u16,
    /// Optional biome tint index (`0` for grass/foliage).
    pub tintindex: Option<i32>,
}

impl ModelFace {
    /// Compute Vanilla default `[u1, v1, u2, v2]` pixel UVs from element `from`/`to` when `uv` is omitted.
    pub fn default_uv(face: BlockFace, from: [f32; 3], to: [f32; 3]) -> [f32; 4] {
        match face {
            BlockFace::Down => [from[0], 16.0 - to[2], to[0], 16.0 - from[2]],
            BlockFace::Up => [from[0], from[2], to[0], to[2]],
            BlockFace::North => [16.0 - to[0], 16.0 - to[1], 16.0 - from[0], 16.0 - from[1]],
            BlockFace::South => [from[0], 16.0 - to[1], to[0], 16.0 - from[1]],
            BlockFace::West => [from[2], 16.0 - to[1], to[2], 16.0 - from[1]],
            BlockFace::East => [16.0 - to[2], 16.0 - to[1], 16.0 - from[2], 16.0 - from[1]],
        }
    }

    /// Return 4 normalized `[u, v]` corners (`[0..1]`) after applying `rotation` (`0/90/180/270` deg CW).
    pub fn uv_corners(&self, face: BlockFace, from: [f32; 3], to: [f32; 3]) -> [[f32; 2]; 4] {
        let [u1, v1, u2, v2] = self.uv.unwrap_or_else(|| Self::default_uv(face, from, to));
        let base = [
            [u1 / 16.0, v2 / 16.0],
            [u2 / 16.0, v2 / 16.0],
            [u2 / 16.0, v1 / 16.0],
            [u1 / 16.0, v1 / 16.0],
        ];
        match self.rotation % 360 {
            90 => [base[3], base[0], base[1], base[2]],
            180 => [base[2], base[3], base[0], base[1]],
            270 => [base[1], base[2], base[3], base[0]],
            _ => base,
        }
    }
}

/// Full Vanilla block model cuboid element with optional rotation and per-face descriptors.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailedModelElement {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub rotation: Option<ElementRotation>,
    pub faces: BTreeMap<BlockFace, ModelFace>,
}

/// Unresolved single `models/block/*.json` file representation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawBlockModel {
    pub parent: Option<String>,
    pub textures: BTreeMap<String, String>,
    pub elements: Vec<DetailedModelElement>,
    /// Optional model-level `"ambientocclusion": true/false` override (inherits from parent when `None`).
    pub ambient_occlusion: Option<bool>,
}

/// Fully merged Vanilla block model after resolving `parent` chain and `#texture` variables.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedBlockModel {
    pub textures: BTreeMap<String, String>,
    pub elements: Vec<DetailedModelElement>,
    /// Final resolved `"ambientocclusion"` setting (defaults to `true` per Mojang specification).
    pub ambient_occlusion: bool,
}

impl Default for ResolvedBlockModel {
    fn default() -> Self {
        Self {
            textures: BTreeMap::new(),
            elements: Vec::new(),
            ambient_occlusion: true,
        }
    }
}

/// Resolve a Vanilla texture variable reference (`#top` -> `#side` -> `minecraft:block/oak_planks`) with cycle protection.
pub fn resolve_texture_var<'a>(
    textures: &'a BTreeMap<String, String>,
    value: &'a str,
) -> Option<&'a str> {
    let mut cur = value;
    for _ in 0..16 {
        if let Some(var_name) = cur.strip_prefix('#') {
            cur = textures.get(var_name)?.as_str();
        } else {
            return Some(cur);
        }
    }
    None
}

/// Resolve a Vanilla `parent` inheritance chain (child overrides parent `textures` and `elements`),
/// then resolve every element face's `#texture` reference against the merged texture table.
pub fn resolve_block_model_chain<F>(model_id: &str, mut loader: F) -> Option<ResolvedBlockModel>
where
    F: FnMut(&str) -> Option<RawBlockModel>,
{
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    let mut current_id = model_id.to_owned();
    for _ in 0..16 {
        if !visited.insert(current_id.clone()) {
            break;
        }
        let raw = loader(&current_id)?;
        let next_parent = raw.parent.clone();
        chain.push(raw);
        match next_parent {
            Some(p) if !p.is_empty() => current_id = p,
            _ => break,
        }
    }
    if chain.is_empty() {
        return None;
    }

    let mut merged_textures = BTreeMap::new();
    let mut merged_elements: Vec<DetailedModelElement> = Vec::new();
    let mut merged_ao = true;
    // Apply root ancestor first, then child overrides
    for model in chain.into_iter().rev() {
        for (k, v) in model.textures {
            merged_textures.insert(k, v);
        }
        if !model.elements.is_empty() {
            merged_elements = model.elements;
        }
        if let Some(ao) = model.ambient_occlusion {
            merged_ao = ao;
        }
    }

    // Resolve `#var` references on every face
    for elem in &mut merged_elements {
        for face in elem.faces.values_mut() {
            if let Some(resolved) = resolve_texture_var(&merged_textures, &face.texture) {
                face.texture = resolved.to_owned();
            }
        }
    }

    Some(ResolvedBlockModel {
        textures: merged_textures,
        elements: merged_elements,
        ambient_occlusion: merged_ao,
    })
}

/// Parse a Vanilla `models/block/*.json` document into a `RawBlockModel` (zero external dependencies).
pub fn parse_raw_block_model_json(json: &str) -> Option<RawBlockModel> {
    let mut parser = MiniJsonParser::new(json);
    let root = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return None;
    }
    let obj = root.as_object()?;

    let parent = obj
        .get("parent")
        .and_then(JsonVal::as_str)
        .map(str::to_owned);

    let mut textures = BTreeMap::new();
    if let Some(tex_obj) = obj.get("textures").and_then(JsonVal::as_object) {
        for (k, v) in tex_obj {
            if let Some(s) = v.as_str() {
                textures.insert(k.clone(), s.to_owned());
            }
        }
    }

    let mut elements = Vec::new();
    if let Some(elem_arr) = obj.get("elements").and_then(JsonVal::as_array) {
        for item in elem_arr {
            let Some(eobj) = item.as_object() else {
                continue;
            };
            let Some(from) = eobj.get("from").and_then(JsonVal::as_vec3) else {
                continue;
            };
            let Some(to) = eobj.get("to").and_then(JsonVal::as_vec3) else {
                continue;
            };

            let rotation = eobj
                .get("rotation")
                .and_then(JsonVal::as_object)
                .and_then(|robj| {
                    let origin = robj.get("origin").and_then(JsonVal::as_vec3)?;
                    let axis = robj
                        .get("axis")
                        .and_then(JsonVal::as_str)
                        .and_then(RotationAxis::from_name)?;
                    let angle = robj.get("angle").and_then(JsonVal::as_f32)?;
                    let rescale = robj
                        .get("rescale")
                        .and_then(JsonVal::as_bool)
                        .unwrap_or(false);
                    Some(ElementRotation {
                        origin,
                        axis,
                        angle,
                        rescale,
                    })
                });

            let mut faces = BTreeMap::new();
            if let Some(faces_obj) = eobj.get("faces").and_then(JsonVal::as_object) {
                for (fname, fval) in faces_obj {
                    let Some(dir) = BlockFace::from_name(fname) else {
                        continue;
                    };
                    let Some(fobj) = fval.as_object() else {
                        continue;
                    };
                    let Some(texture) = fobj.get("texture").and_then(JsonVal::as_str) else {
                        continue;
                    };
                    let uv = fobj.get("uv").and_then(JsonVal::as_vec4);
                    let cullface = fobj
                        .get("cullface")
                        .and_then(JsonVal::as_str)
                        .and_then(BlockFace::from_name);
                    let rotation = fobj
                        .get("rotation")
                        .and_then(JsonVal::as_f32)
                        .map(|r| (r.rem_euclid(360.0).round() as u16) % 360)
                        .unwrap_or(0);
                    let tintindex = fobj
                        .get("tintindex")
                        .and_then(JsonVal::as_f32)
                        .map(|v| v as i32);
                    faces.insert(
                        dir,
                        ModelFace {
                            uv,
                            texture: texture.to_owned(),
                            cullface,
                            rotation,
                            tintindex,
                        },
                    );
                }
            }

            elements.push(DetailedModelElement {
                from,
                to,
                rotation,
                faces,
            });
        }
    }

    let ambient_occlusion = obj.get("ambientocclusion").and_then(JsonVal::as_bool);

    Some(RawBlockModel {
        parent,
        textures,
        elements,
        ambient_occlusion,
    })
}

/// Zero-dep parser extracting all `"from": [x,y,z]` / `"to": [x,y,z]` cuboids from Vanilla block model JSON.
pub fn parse_vanilla_block_model_json(json: &str, rot_y_deg: u16) -> Vec<ModelElement> {
    if let Some(raw) = parse_raw_block_model_json(json) {
        if !raw.elements.is_empty() {
            return raw
                .elements
                .into_iter()
                .map(|e| ModelElement {
                    from: e.from,
                    to: e.to,
                    rot_y_deg,
                })
                .collect();
        }
    }
    let mut elements = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = json[cursor..].find("\"from\"") {
        let pos = cursor + rel + 6;
        let Some(from) = parse_vec3_bracket(&json[pos..]) else {
            cursor = pos;
            continue;
        };
        if let Some(to_rel) = json[pos..].find("\"to\"") {
            let to_pos = pos + to_rel + 4;
            if let Some(to) = parse_vec3_bracket(&json[to_pos..]) {
                elements.push(ModelElement {
                    from,
                    to,
                    rot_y_deg,
                });
                cursor = to_pos;
                continue;
            }
        }
        cursor = pos;
    }
    elements
}

fn parse_vec3_bracket(s: &str) -> Option<[f32; 3]> {
    let open = s.find('[')?;
    let close = s[open..].find(']')? + open;
    let inner = &s[open + 1..close];
    let nums: Vec<f32> = inner
        .split(',')
        .filter_map(|p| p.trim().parse::<f32>().ok())
        .collect();
    if nums.len() == 3 {
        Some([nums[0], nums[1], nums[2]])
    } else {
        None
    }
}

// ─────────────────────────── Minimal Zero-Dep JSON Parser ───────────────────────────

enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

impl JsonVal {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Num(n) if n.is_finite() => Some(*n as f32),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Arr(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    fn as_object(&self) -> Option<&BTreeMap<String, JsonVal>> {
        match self {
            Self::Obj(m) => Some(m),
            _ => None,
        }
    }

    fn as_vec3(&self) -> Option<[f32; 3]> {
        let a = self.as_array()?;
        if a.len() != 3 {
            return None;
        }
        Some([a[0].as_f32()?, a[1].as_f32()?, a[2].as_f32()?])
    }

    fn as_vec4(&self) -> Option<[f32; 4]> {
        let a = self.as_array()?;
        if a.len() != 4 {
            return None;
        }
        Some([
            a[0].as_f32()?,
            a[1].as_f32()?,
            a[2].as_f32()?,
            a[3].as_f32()?,
        ])
    }
}

struct MiniJsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MiniJsonParser<'a> {
    const MAX_DEPTH: usize = 32;

    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self, depth: usize) -> Option<JsonVal> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        self.skip_ws();
        let b = *self.bytes.get(self.pos)?;
        match b {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => self.consume_literal(b"true").map(|_| JsonVal::Bool(true)),
            b'f' => self.consume_literal(b"false").map(|_| JsonVal::Bool(false)),
            b'n' => self.consume_literal(b"null").map(|_| JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number().map(JsonVal::Num),
            _ => None,
        }
    }

    fn consume_literal(&mut self, lit: &[u8]) -> Option<()> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Some(())
        } else {
            None
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return None;
                            }
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return None;
                            }
                            let cp = 0x10000
                                + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                            out.push(char::from_u32(cp)?);
                        } else {
                            out.push(char::from_u32(u32::from(code))?);
                        }
                    }
                    _ => return None,
                }
            } else if b < 0x80 {
                out.push(b as char);
                self.pos += 1;
            } else {
                let end = (self.pos + 4).min(self.bytes.len());
                let slice = &self.bytes[self.pos..end];
                let ch = match std::str::from_utf8(slice) {
                    Ok(s) => s.chars().next()?,
                    Err(e) if e.valid_up_to() > 0 => std::str::from_utf8(&slice[..e.valid_up_to()])
                        .ok()?
                        .chars()
                        .next()?,
                    Err(_) => return None,
                };
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        let hex = self.bytes.get(self.pos..self.pos + 4)?;
        let s = std::str::from_utf8(hex).ok()?;
        let val = u16::from_str_radix(s, 16).ok()?;
        self.pos += 4;
        Some(val)
    }

    fn parse_number(&mut self) -> Option<f64> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len()
            && matches!(
                self.bytes[self.pos],
                b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'
            )
        {
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        s.parse::<f64>().ok()
    }

    fn parse_array(&mut self, depth: usize) -> Option<JsonVal> {
        self.pos += 1; // '['
        let mut arr = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Some(JsonVal::Arr(arr));
        }
        loop {
            arr.push(self.parse_value(depth)?);
            self.skip_ws();
            match *self.bytes.get(self.pos)? {
                b',' => {
                    self.pos += 1;
                }
                b']' => {
                    self.pos += 1;
                    return Some(JsonVal::Arr(arr));
                }
                _ => return None,
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Option<JsonVal> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Some(JsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match *self.bytes.get(self.pos)? {
                b',' => {
                    self.pos += 1;
                }
                b'}' => {
                    self.pos += 1;
                    return Some(JsonVal::Obj(map));
                }
                _ => return None,
            }
        }
    }
}

/// Sort translucent quads (water, stained glass, ice, portal) back-to-front by squared distance to `cam_pos`.
/// Each quad is represented by `(center_xyz, indices_or_payload)`.
pub fn sort_translucent_quads<T>(quads: &mut [([f32; 3], T)], cam_pos: [f32; 3]) {
    quads.sort_by(|a, b| {
        let da = dist_sq(a.0, cam_pos);
        let db = dist_sq(b.0, cam_pos);
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });
}

#[inline]
fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

/// Multi-threaded background chunk meshing worker pool eliminating main-thread hitching.
pub struct AsyncMeshPool {
    job_tx: Sender<(SectionPos, World, Arc<BlockRegistry>)>,
    result_rx: Receiver<(SectionPos, SectionMesh)>,
}

impl AsyncMeshPool {
    /// Spawn a dedicated background meshing thread (`rc-mesher`).
    pub fn spawn() -> Self {
        let (job_tx, job_rx) = mpsc::channel::<(SectionPos, World, Arc<BlockRegistry>)>();
        let (result_tx, result_rx) = mpsc::channel::<(SectionPos, SectionMesh)>();
        let _ = thread::Builder::new()
            .name("rc-mesher".to_owned())
            .spawn(move || {
                while let Ok((pos, world_slice, registry)) = job_rx.recv() {
                    let mesh = mesh_section(&world_slice, &registry, pos);
                    if result_tx.send((pos, mesh)).is_err() {
                        break;
                    }
                }
            });
        Self { job_tx, result_rx }
    }

    /// Snapshot only `pos` + its 26 neighbor sections (via `Arc` clone) and submit with a shared `Arc<BlockRegistry>`.
    pub fn submit(&self, pos: SectionPos, world: &World, registry: Arc<BlockRegistry>) {
        let window = world.section_window(pos);
        let _ = self.job_tx.send((pos, window, registry));
    }

    pub fn try_recv(&self) -> Option<(SectionPos, SectionMesh)> {
        self.result_rx.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vanilla_lantern_model_elements() {
        let json =
            r##"{"elements":[{"from":[5,0,5],"to":[11,7,11]},{"from":[6,7,6],"to":[10,9,10]}]}"##;
        let elems = parse_vanilla_block_model_json(json, 0);
        assert_eq!(elems.len(), 2);
        assert_eq!(elems[0].from, [5.0, 0.0, 5.0]);
        assert_eq!(elems[1].to, [10.0, 9.0, 10.0]);
    }

    #[test]
    fn resolves_parent_inheritance_chain_textures_and_elements() {
        let cube_column = r##"{
            "elements": [{
                "from": [0, 0, 0],
                "to": [16, 16, 16],
                "faces": {
                    "up": { "texture": "#end", "cullface": "up", "rotation": 90 },
                    "north": { "texture": "#side", "cullface": "north" }
                }
            }]
        }"##;
        let oak_log_parent = r##"{
            "parent": "minecraft:block/cube_column",
            "textures": {
                "end": "#top_ref",
                "side": "minecraft:block/oak_log"
            }
        }"##;
        let oak_log = r##"{
            "parent": "minecraft:block/oak_log_parent",
            "textures": {
                "top_ref": "minecraft:block/oak_log_top"
            }
        }"##;

        let resolved = resolve_block_model_chain("minecraft:block/oak_log", |id| match id {
            "minecraft:block/oak_log" => parse_raw_block_model_json(oak_log),
            "minecraft:block/oak_log_parent" => parse_raw_block_model_json(oak_log_parent),
            "minecraft:block/cube_column" => parse_raw_block_model_json(cube_column),
            _ => None,
        })
        .expect("model chain should resolve");

        assert_eq!(resolved.elements.len(), 1);
        let up = &resolved.elements[0].faces[&BlockFace::Up];
        assert_eq!(up.texture, "minecraft:block/oak_log_top");
        assert_eq!(up.cullface, Some(BlockFace::Up));
        assert_eq!(up.rotation, 90);
        let north = &resolved.elements[0].faces[&BlockFace::North];
        assert_eq!(north.texture, "minecraft:block/oak_log");
        assert_eq!(north.cullface, Some(BlockFace::North));
    }

    #[test]
    fn element_rotation_22_5_and_45_rescale_and_uv_rotation_match_vanilla() {
        let rot45 = ElementRotation {
            origin: [8.0, 8.0, 8.0],
            axis: RotationAxis::Y,
            angle: 45.0,
            rescale: true,
        };
        let p = rot45.apply_point([16.0, 8.0, 8.0]);
        // At 45 deg with rescale (1/cos(45)=sqrt(2)): dx=8 -> rx=8*cos(45)*sqrt(2)=8, rz=-8*sin(45)*sqrt(2)=-8
        assert!((p[0] - 16.0).abs() < 1e-4);
        assert!((p[1] - 8.0).abs() < 1e-4);
        assert!((p[2] - 0.0).abs() < 1e-4);

        let rot225 = ElementRotation {
            origin: [8.0, 0.0, 8.0],
            axis: RotationAxis::X,
            angle: 22.5,
            rescale: false,
        };
        let p2 = rot225.apply_point([8.0, 16.0, 8.0]);
        assert!((p2[0] - 8.0).abs() < 1e-4);
        assert!((p2[1] - 16.0 * 22.5f32.to_radians().cos()).abs() < 1e-4);
        assert!((p2[2] - (8.0 + 16.0 * 22.5f32.to_radians().sin())).abs() < 1e-4);

        let face = ModelFace {
            uv: Some([0.0, 0.0, 16.0, 16.0]),
            texture: "minecraft:block/stone".to_owned(),
            cullface: Some(BlockFace::North),
            rotation: 90,
            tintindex: None,
        };
        let uvs = face.uv_corners(BlockFace::North, [0.0; 3], [16.0; 3]);
        assert_eq!(uvs, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        assert_eq!(BlockFace::North.rotate_y(90), BlockFace::East);
        assert_eq!(BlockFace::North.rotate_y(180), BlockFace::South);
        assert_eq!(BlockFace::North.rotate_y(270), BlockFace::West);

        // ElementRotation::apply_normal rotates without rescale and preserves unit length
        let n_rot = rot45.apply_normal([1.0, 0.0, 0.0]);
        let inv_s2 = std::f32::consts::FRAC_1_SQRT_2;
        assert!((n_rot[0] - inv_s2).abs() < 1e-4);
        assert!(n_rot[1].abs() < 1e-4);
        assert!((n_rot[2] + inv_s2).abs() < 1e-4);

        // MiniJsonParser decodes \uXXXX escapes and rejects trailing garbage
        let escaped =
            parse_raw_block_model_json(r##"{"parent":"minecraft:block/\u0063ube"}"##).unwrap();
        assert_eq!(escaped.parent.as_deref(), Some("minecraft:block/cube"));
        assert!(parse_raw_block_model_json(r##"{"parent":"a"} trailing"##).is_none());
    }

    #[test]
    fn translucent_sort_orders_back_to_front() {
        let mut q = vec![([0.0, 0.0, 2.0], "near"), ([0.0, 0.0, 10.0], "far")];
        sort_translucent_quads(&mut q, [0.0, 0.0, 0.0]);
        assert_eq!(q[0].1, "far");
        assert_eq!(q[1].1, "near");
    }
}
