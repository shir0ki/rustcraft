//! Vanilla 1:1 3D extruded pixel item mesh generator (aligned with Mojang `ItemModelGenerator`)
//! and first-person / third-person display & animation transform helpers.
//!
//! Converts any power-of-two `W×H` RGBA8 item texture into a watertight 1-pixel-thick
//! 3D voxel mesh using greedy 2D face merging on front/back faces and 1D strip merging
//! on opaque-to-transparent boundary edges (zero internal faces, zero cracks).

use std::collections::BTreeMap;
use std::f32::consts::PI;

/// Minimum alpha value (`>= 128`) considered opaque during item extrusion.
pub const OPAQUE_ALPHA_THRESHOLD: u8 = 128;

/// Maximum supported texture dimension per axis for 3D item extrusion.
pub const MAX_ITEM_TEXTURE_DIM: u32 = 256;

/// Single textured quad in a 3D extruded item mesh (unit `[0.0, 1.0]` item space).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ItemMeshQuad {
    /// Four corners in counter-clockwise outward winding order.
    pub positions: [[f32; 3]; 4],
    /// Unit outward face normal.
    pub normal: [f32; 3],
    /// Normalized `[0.0, 1.0]` UV coordinates matching `positions`.
    pub uvs: [[f32; 2]; 4],
}

/// Vanilla item model display category.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ItemDisplayKind {
    /// Standard flat item (ingots, food, potions, dust).
    Generated,
    /// Diagonal tool/weapon grip (swords, pickaxes, axes, shovels, hoes, torches).
    Handheld,
    /// Full 3D block item held in hand.
    Block,
}

/// Rendering perspective for [`ItemDisplayTransform`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ItemViewContext {
    FirstPersonRight,
    FirstPersonLeft,
    ThirdPersonRight,
    ThirdPersonLeft,
    Gui,
    Ground,
}

/// Active first-person / third-person hand animation state.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ItemUseAction {
    None,
    /// Attack/interact swing progress in `[0.0, 1.0]`.
    Swing(f32),
    /// Shield/sword blocking blend in `[0.0, 1.0]`.
    Block(f32),
    /// Bow/crossbow pull charge in `[0.0, 1.0]`.
    BowDraw(f32),
    /// Eating/drinking oscillation progress in `[0.0, 1.0]`.
    Eat(f32),
}

/// Affine TRS display transform matching Vanilla `item/*.json` `display` blocks.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ItemDisplayTransform {
    /// Translation in block units.
    pub translation: [f32; 3],
    /// Euler XYZ rotation in degrees.
    pub rotation_deg: [f32; 3],
    /// Per-axis scale.
    pub scale: [f32; 3],
}

#[inline]
fn clean_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// Extrude a power-of-two `width × height` RGBA8 item texture into a greedy-merged
/// 3D voxel mesh of [`ItemMeshQuad`]s.
///
/// - Transparent textures produce an empty `Vec`.
/// - Non-power-of-two, zero, oversized (`> 256`), or mismatched-length buffers return `Err`.
pub fn extrude_item_texture_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<Vec<ItemMeshQuad>, String> {
    if width == 0 || height == 0 {
        return Err("item texture dimensions must be non-zero".to_owned());
    }
    if !width.is_power_of_two() || !height.is_power_of_two() {
        return Err(format!(
            "item texture dimensions {width}x{height} must be powers of two"
        ));
    }
    if width > MAX_ITEM_TEXTURE_DIM || height > MAX_ITEM_TEXTURE_DIM {
        return Err(format!(
            "item texture dimensions {width}x{height} exceed max {MAX_ITEM_TEXTURE_DIM}"
        ));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "item texture byte length overflow".to_owned())?;
    if rgba.len() != expected {
        return Err(format!(
            "expected {expected} RGBA bytes for {width}x{height} item texture, got {}",
            rgba.len()
        ));
    }

    let w = width as usize;
    let h = height as usize;
    let mut opaque = vec![false; w * h];
    let mut any_opaque = false;
    for i in 0..(w * h) {
        if rgba[i * 4 + 3] >= OPAQUE_ALPHA_THRESHOLD {
            opaque[i] = true;
            any_opaque = true;
        }
    }
    if !any_opaque {
        return Ok(Vec::new());
    }

    let wf = width as f32;
    let hf = height as f32;
    let thickness = 1.0 / (width.max(height) as f32);
    let z0 = 0.5 - thickness * 0.5;
    let z1 = 0.5 + thickness * 0.5;

    let is_opaque = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
            false
        } else {
            opaque[y as usize * w + x as usize]
        }
    };

    let mut quads = Vec::new();

    // 1. Greedy 2D rectangle merging for Front (+Z) and Back (-Z) faces
    let mut visited = vec![false; w * h];
    for py in 0..h {
        for px in 0..w {
            let idx = py * w + px;
            if !opaque[idx] || visited[idx] {
                continue;
            }
            // Extend maximally right
            let mut x_end = px + 1;
            while x_end < w && opaque[py * w + x_end] && !visited[py * w + x_end] {
                x_end += 1;
            }
            // Extend maximally down while entire span [px, x_end) is opaque & unvisited
            let mut y_end = py + 1;
            'rows: while y_end < h {
                for x in px..x_end {
                    let ridx = y_end * w + x;
                    if !opaque[ridx] || visited[ridx] {
                        break 'rows;
                    }
                }
                y_end += 1;
            }
            for y in py..y_end {
                for x in px..x_end {
                    visited[y * w + x] = true;
                }
            }

            let fx0 = px as f32 / wf;
            let fx1 = x_end as f32 / wf;
            // Image py=0 is top (y=1.0), py=h is bottom (y=0.0)
            let fy_top = 1.0 - (py as f32 / hf);
            let fy_bot = 1.0 - (y_end as f32 / hf);
            let u0 = fx0;
            let u1 = fx1;
            let v_top = py as f32 / hf;
            let v_bot = y_end as f32 / hf;

            // Front (+Z): CCW outward
            quads.push(ItemMeshQuad {
                positions: [
                    [fx0, fy_bot, z1],
                    [fx1, fy_bot, z1],
                    [fx1, fy_top, z1],
                    [fx0, fy_top, z1],
                ],
                normal: [0.0, 0.0, 1.0],
                uvs: [[u0, v_bot], [u1, v_bot], [u1, v_top], [u0, v_top]],
            });
            // Back (-Z): CCW outward
            quads.push(ItemMeshQuad {
                positions: [
                    [fx1, fy_bot, z0],
                    [fx0, fy_bot, z0],
                    [fx0, fy_top, z0],
                    [fx1, fy_top, z0],
                ],
                normal: [0.0, 0.0, -1.0],
                uvs: [[u1, v_bot], [u0, v_bot], [u0, v_top], [u1, v_top]],
            });
        }
    }

    // 2. Greedy 1D strip merging for Up (+Y) and Down (-Y) boundary faces
    for py in 0..h {
        let fy_top = 1.0 - (py as f32 / hf);
        let fy_bot = 1.0 - ((py + 1) as f32 / hf);
        let v0 = py as f32 / hf;
        let v1 = (py + 1) as f32 / hf;

        // Up (+Y) edges: opaque at (px, py) and transparent at (px, py - 1)
        let mut px = 0;
        while px < w {
            if is_opaque(px as isize, py as isize) && !is_opaque(px as isize, py as isize - 1) {
                let start = px;
                while px < w
                    && is_opaque(px as isize, py as isize)
                    && !is_opaque(px as isize, py as isize - 1)
                {
                    px += 1;
                }
                let fx0 = start as f32 / wf;
                let fx1 = px as f32 / wf;
                quads.push(ItemMeshQuad {
                    positions: [
                        [fx0, fy_top, z1],
                        [fx1, fy_top, z1],
                        [fx1, fy_top, z0],
                        [fx0, fy_top, z0],
                    ],
                    normal: [0.0, 1.0, 0.0],
                    uvs: [[fx0, v0], [fx1, v0], [fx1, v1], [fx0, v1]],
                });
            } else {
                px += 1;
            }
        }

        // Down (-Y) edges: opaque at (px, py) and transparent at (px, py + 1)
        let mut px = 0;
        while px < w {
            if is_opaque(px as isize, py as isize) && !is_opaque(px as isize, py as isize + 1) {
                let start = px;
                while px < w
                    && is_opaque(px as isize, py as isize)
                    && !is_opaque(px as isize, py as isize + 1)
                {
                    px += 1;
                }
                let fx0 = start as f32 / wf;
                let fx1 = px as f32 / wf;
                quads.push(ItemMeshQuad {
                    positions: [
                        [fx0, fy_bot, z0],
                        [fx1, fy_bot, z0],
                        [fx1, fy_bot, z1],
                        [fx0, fy_bot, z1],
                    ],
                    normal: [0.0, -1.0, 0.0],
                    uvs: [[fx0, v1], [fx1, v1], [fx1, v0], [fx0, v0]],
                });
            } else {
                px += 1;
            }
        }
    }

    // 3. Greedy 1D strip merging for Left (-X) and Right (+X) boundary faces
    for px in 0..w {
        let fx_left = px as f32 / wf;
        let fx_right = (px + 1) as f32 / wf;
        let u0 = fx_left;
        let u1 = fx_right;

        // Left (-X) edges: opaque at (px, py) and transparent at (px - 1, py)
        let mut py = 0;
        while py < h {
            if is_opaque(px as isize, py as isize) && !is_opaque(px as isize - 1, py as isize) {
                let start = py;
                while py < h
                    && is_opaque(px as isize, py as isize)
                    && !is_opaque(px as isize - 1, py as isize)
                {
                    py += 1;
                }
                let fy_top = 1.0 - (start as f32 / hf);
                let fy_bot = 1.0 - (py as f32 / hf);
                let v_top = start as f32 / hf;
                let v_bot = py as f32 / hf;
                quads.push(ItemMeshQuad {
                    positions: [
                        [fx_left, fy_bot, z0],
                        [fx_left, fy_bot, z1],
                        [fx_left, fy_top, z1],
                        [fx_left, fy_top, z0],
                    ],
                    normal: [-1.0, 0.0, 0.0],
                    uvs: [[u0, v_bot], [u1, v_bot], [u1, v_top], [u0, v_top]],
                });
            } else {
                py += 1;
            }
        }

        // Right (+X) edges: opaque at (px, py) and transparent at (px + 1, py)
        let mut py = 0;
        while py < h {
            if is_opaque(px as isize, py as isize) && !is_opaque(px as isize + 1, py as isize) {
                let start = py;
                while py < h
                    && is_opaque(px as isize, py as isize)
                    && !is_opaque(px as isize + 1, py as isize)
                {
                    py += 1;
                }
                let fy_top = 1.0 - (start as f32 / hf);
                let fy_bot = 1.0 - (py as f32 / hf);
                let v_top = start as f32 / hf;
                let v_bot = py as f32 / hf;
                quads.push(ItemMeshQuad {
                    positions: [
                        [fx_right, fy_bot, z1],
                        [fx_right, fy_bot, z0],
                        [fx_right, fy_top, z0],
                        [fx_right, fy_top, z1],
                    ],
                    normal: [1.0, 0.0, 0.0],
                    uvs: [[u0, v_bot], [u1, v_bot], [u1, v_top], [u0, v_top]],
                });
            } else {
                py += 1;
            }
        }
    }

    Ok(quads)
}

/// Compute the Vanilla display transform (TRS) for an item kind, view context, and use animation.
pub fn compute_item_display_transform(
    kind: ItemDisplayKind,
    view: ItemViewContext,
    action: ItemUseAction,
) -> ItemDisplayTransform {
    let mut t = match (kind, view) {
        (ItemDisplayKind::Generated, ItemViewContext::FirstPersonRight) => ItemDisplayTransform {
            translation: [0.085, 0.165, 0.065],
            rotation_deg: [-12.0, -68.0, 42.0],
            scale: [0.58, 0.58, 0.58],
        },
        (ItemDisplayKind::Generated, ItemViewContext::FirstPersonLeft) => ItemDisplayTransform {
            translation: [-0.085, 0.165, 0.065],
            rotation_deg: [-12.0, 68.0, -42.0],
            scale: [0.58, 0.58, 0.58],
        },
        (ItemDisplayKind::Generated, ItemViewContext::ThirdPersonRight) => ItemDisplayTransform {
            translation: [0.0, 0.1875, 0.0625],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [0.55, 0.55, 0.55],
        },
        (ItemDisplayKind::Generated, ItemViewContext::ThirdPersonLeft) => ItemDisplayTransform {
            translation: [0.0, 0.1875, 0.0625],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [0.55, 0.55, 0.55],
        },
        (ItemDisplayKind::Handheld, ItemViewContext::FirstPersonRight) => ItemDisplayTransform {
            translation: [0.0706, 0.200, 0.0706],
            rotation_deg: [0.0, -90.0, 25.0],
            scale: [0.68, 0.68, 0.68],
        },
        (ItemDisplayKind::Handheld, ItemViewContext::FirstPersonLeft) => ItemDisplayTransform {
            translation: [-0.0706, 0.200, 0.0706],
            rotation_deg: [0.0, 90.0, -25.0],
            scale: [0.68, 0.68, 0.68],
        },
        (ItemDisplayKind::Handheld, ItemViewContext::ThirdPersonRight) => ItemDisplayTransform {
            translation: [0.0, 0.25, 0.03125],
            rotation_deg: [0.0, -90.0, 55.0],
            scale: [0.85, 0.85, 0.85],
        },
        (ItemDisplayKind::Handheld, ItemViewContext::ThirdPersonLeft) => ItemDisplayTransform {
            translation: [0.0, 0.25, 0.03125],
            rotation_deg: [0.0, 90.0, -55.0],
            scale: [0.85, 0.85, 0.85],
        },
        (ItemDisplayKind::Block, ItemViewContext::FirstPersonRight) => ItemDisplayTransform {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 45.0, 0.0],
            scale: [0.40, 0.40, 0.40],
        },
        (ItemDisplayKind::Block, ItemViewContext::FirstPersonLeft) => ItemDisplayTransform {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 225.0, 0.0],
            scale: [0.40, 0.40, 0.40],
        },
        (
            ItemDisplayKind::Block,
            ItemViewContext::ThirdPersonRight | ItemViewContext::ThirdPersonLeft,
        ) => ItemDisplayTransform {
            translation: [0.0, 0.15625, 0.0],
            rotation_deg: [75.0, 45.0, 0.0],
            scale: [0.375, 0.375, 0.375],
        },
        (ItemDisplayKind::Block, ItemViewContext::Gui) => ItemDisplayTransform {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [30.0, 225.0, 0.0],
            scale: [0.625, 0.625, 0.625],
        },
        (_, ItemViewContext::Gui) => ItemDisplayTransform {
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
        },
        (_, ItemViewContext::Ground) => ItemDisplayTransform {
            translation: [0.0, 0.125, 0.0],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [0.5, 0.5, 0.5],
        },
    };

    let side_sign = match view {
        ItemViewContext::FirstPersonLeft | ItemViewContext::ThirdPersonLeft => -1.0,
        _ => 1.0,
    };

    match action {
        ItemUseAction::None => {}
        ItemUseAction::Swing(raw_p) => {
            let p = clean_f32(raw_p).clamp(0.0, 1.0);
            let s1 = (p * p * PI).sin();
            let s2 = (p.sqrt() * PI).sin();
            t.translation[0] -= side_sign * 0.4 * s2;
            t.translation[1] += 0.2 * (p.sqrt() * PI * 2.0).sin();
            t.translation[2] -= 0.2 * (p * PI).sin();
            t.rotation_deg[0] -= s2 * 80.0;
            t.rotation_deg[1] += side_sign * (-20.0 * s1);
            t.rotation_deg[2] += side_sign * (-20.0 * s2);
        }
        ItemUseAction::Block(raw_p) => {
            let p = clean_f32(raw_p).clamp(0.0, 1.0);
            t.translation[0] -= side_sign * 0.12 * p;
            t.translation[1] += 0.06 * p;
            t.rotation_deg[0] -= 35.0 * p;
            t.rotation_deg[1] += side_sign * 40.0 * p;
            t.rotation_deg[2] += side_sign * 20.0 * p;
        }
        ItemUseAction::BowDraw(raw_p) => {
            let p = clean_f32(raw_p).clamp(0.0, 1.0);
            t.translation[2] += 0.12 * p;
            t.rotation_deg[0] -= 12.0 * p;
            t.scale[2] *= 1.0 + 0.10 * p;
        }
        ItemUseAction::Eat(raw_p) => {
            let p = clean_f32(raw_p).clamp(0.0, 1.0);
            let bob = (p * PI * 6.0).sin().abs() * 0.06;
            t.translation[0] -= side_sign * 0.18;
            t.translation[1] += 0.10 + bob;
            t.rotation_deg[0] += 15.0 + bob * 120.0;
            t.rotation_deg[1] += side_sign * 30.0;
        }
    }

    t
}

// ============================================================================
// Modern Item Model Definitions (`assets/<ns>/items/<id>.json`, MC 1.21.4+ / 26.4.1)
// & Legacy `models/item/*.json` Fallback (F18)
// ============================================================================

const MAX_ITEM_JSON_DEPTH: usize = 64;

/// Source format from which an [`ItemDefinition`] was loaded.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ItemDefinitionSource {
    /// Modern `assets/<ns>/items/<id>.json` item definition.
    Modern,
    /// Fallback lifted from legacy `assets/<ns>/models/item/<id>.json`.
    LegacyFallback,
}

/// Tint source attached to a `minecraft:model` item node.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemTintSource {
    /// Fixed RGB color (`0xRRGGBB`).
    Constant { value: u32 },
    /// Dyed leather / wolf armor color with fallback RGB.
    Dye { default: u32 },
    /// Biome grass tint evaluated from temperature/downfall.
    Grass { temperature: f32, downfall: f32 },
    /// Firework star explosion color with fallback RGB.
    Firework { default: u32 },
    /// Potion / tipped arrow color with fallback RGB.
    Potion { default: u32 },
    /// Filled map marking color with fallback RGB.
    MapColor { default: u32 },
    /// Scoreboard team color with fallback RGB.
    Team { default: u32 },
    /// `minecraft:custom_model_data` color slot with fallback RGB.
    CustomModelData { index: usize, default: u32 },
    /// Unrecognized tint type preserved explicitly for observability.
    Unknown { kind: String, default: u32 },
}

/// Single `when` branch inside a `minecraft:select` item model node.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemSelectCase {
    /// One or more selector values matching this branch.
    pub when: Vec<String>,
    /// Model node selected when `property` matches any value in `when`.
    pub model: ItemModelNode,
}

/// Recursive AST node for `assets/<ns>/items/<id>.json` item definitions.
/// Single threshold entry inside a `minecraft:range_dispatch` item model node.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemRangeDispatchEntry {
    pub threshold: f32,
    pub model: ItemModelNode,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ItemModelNode {
    /// Leaf model reference (`minecraft:model`).
    Model {
        model: String,
        tints: Vec<ItemTintSource>,
    },
    /// Boolean dispatch node (`minecraft:condition`).
    Condition {
        property: String,
        component: Option<String>,
        predicate: Option<String>,
        index: Option<usize>,
        on_true: Box<ItemModelNode>,
        on_false: Box<ItemModelNode>,
    },
    /// Multi-way selector node (`minecraft:select`).
    Select {
        property: String,
        block_state_property: Option<String>,
        component: Option<String>,
        index: Option<usize>,
        cases: Vec<ItemSelectCase>,
        fallback: Option<Box<ItemModelNode>>,
    },
    /// Numeric threshold selector (`minecraft:range_dispatch`, used by bow/crossbow/compass/clock/bundle).
    RangeDispatch {
        property: String,
        scale: f32,
        entries: Vec<ItemRangeDispatchEntry>,
        fallback: Option<Box<ItemModelNode>>,
    },
    /// Special dynamic renderer reference (`minecraft:special`, used by shield/trident/chest/bed/banner/head).
    Special {
        base: String,
        model_type: String,
        meta: SpecialModelMeta,
    },
    /// Active selected item preview inside a bundle (`minecraft:bundle/selected_item`).
    BundleSelectedItem,
    /// Multi-layer composition node (`minecraft:composite`).
    Composite { models: Vec<ItemModelNode> },
    /// Explicit empty model (`minecraft:empty`).
    Empty,
}

/// Top-level parsed `assets/<ns>/items/<id>.json` item definition.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemDefinition {
    pub model: ItemModelNode,
    pub hand_animation_on_swap: bool,
    pub oversized_in_gui: bool,
}

/// Single predicate override from legacy `models/item/*.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyItemOverride {
    pub predicates: BTreeMap<String, f32>,
    pub model: String,
}

/// Parsed legacy `assets/<ns>/models/item/<id>.json` metadata for fallback rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyItemModel {
    pub parent: Option<String>,
    pub textures: BTreeMap<String, String>,
    pub overrides: Vec<LegacyItemOverride>,
}

/// Result of loading an item definition with modern-first, legacy-fallback resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedItemDefinition {
    pub definition: ItemDefinition,
    pub source: ItemDefinitionSource,
    pub legacy_model: Option<LegacyItemModel>,
}

/// Resolved leaf model reference produced by evaluating an [`ItemModelNode`].
/// Structured sub-parameters parsed from a `minecraft:special` item model's `model` object
/// (26.4.1 banner/bed/shield colors, skull/head kinds, chest/shulker textures, conduit/trident/decorated_pot).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpecialModelMeta {
    pub model_type: String,
    pub color: Option<String>,
    pub texture: Option<String>,
    pub kind: Option<String>,
    pub animation: Option<f32>,
    pub openness: Option<f32>,
    pub extra: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedItemModel {
    pub model: String,
    pub tints: Vec<ItemTintSource>,
    pub special: Option<SpecialModelMeta>,
}

/// Evaluation context for resolving `condition`, `select`, `range_dispatch`, and `bundle/selected_item` nodes.
#[derive(Clone, Debug, Default)]
pub struct ItemEvalContext {
    pub bool_properties: BTreeMap<String, bool>,
    pub select_properties: BTreeMap<String, String>,
    pub numeric_properties: BTreeMap<String, f32>,
}

impl ItemEvalContext {
    pub fn with_bool(mut self, property: impl Into<String>, value: bool) -> Self {
        let key = canonical_mc_id(&property.into());
        self.bool_properties.insert(key, value);
        self
    }

    pub fn with_select(mut self, property: impl Into<String>, value: impl Into<String>) -> Self {
        let key = canonical_mc_id(&property.into());
        self.select_properties.insert(key, value.into());
        self
    }

    pub fn with_numeric(mut self, property: impl Into<String>, value: f32) -> Self {
        let key = canonical_mc_id(&property.into());
        self.numeric_properties.insert(key, clean_f32(value));
        self
    }

    pub fn eval_bool(&self, property: &str) -> bool {
        let canon = canonical_mc_id(property);
        if let Some(&v) = self.bool_properties.get(&canon) {
            return v;
        }
        let short = strip_mc_namespace(property);
        self.bool_properties.get(short).copied().unwrap_or(false)
    }

    pub fn eval_select(&self, property: &str) -> Option<&str> {
        let canon = canonical_mc_id(property);
        if let Some(v) = self.select_properties.get(&canon) {
            return Some(v.as_str());
        }
        let short = strip_mc_namespace(property);
        self.select_properties.get(short).map(String::as_str)
    }

    pub fn eval_numeric(&self, property: &str) -> f32 {
        let canon = canonical_mc_id(property);
        if let Some(&v) = self.numeric_properties.get(&canon) {
            return v;
        }
        let short = strip_mc_namespace(property);
        self.numeric_properties.get(short).copied().unwrap_or(0.0)
    }
}

impl ItemModelNode {
    /// Evaluate this item model tree under `ctx` into an ordered list of leaf models.
    pub fn resolve(&self, ctx: &ItemEvalContext) -> Vec<ResolvedItemModel> {
        let mut out = Vec::new();
        self.resolve_into(ctx, &mut out);
        out
    }

    fn resolve_into(&self, ctx: &ItemEvalContext, out: &mut Vec<ResolvedItemModel>) {
        match self {
            ItemModelNode::Model { model, tints } => {
                out.push(ResolvedItemModel {
                    model: model.clone(),
                    tints: tints.clone(),
                    special: None,
                });
            }
            ItemModelNode::Condition {
                property,
                on_true,
                on_false,
                ..
            } => {
                if ctx.eval_bool(property) {
                    on_true.resolve_into(ctx, out);
                } else {
                    on_false.resolve_into(ctx, out);
                }
            }
            ItemModelNode::Select {
                property,
                cases,
                fallback,
                ..
            } => {
                if let Some(val) = ctx.eval_select(property) {
                    for case in cases {
                        if case
                            .when
                            .iter()
                            .any(|w| w == val || strip_mc_namespace(w) == strip_mc_namespace(val))
                        {
                            case.model.resolve_into(ctx, out);
                            return;
                        }
                    }
                }
                if let Some(fb) = fallback {
                    fb.resolve_into(ctx, out);
                }
            }
            ItemModelNode::RangeDispatch {
                property,
                scale,
                entries,
                fallback,
            } => {
                let scaled = ctx.eval_numeric(property) * (*scale);
                let mut best: Option<(f32, &ItemModelNode)> = None;
                for entry in entries {
                    if scaled >= entry.threshold
                        && best.is_none_or(|(prev_t, _)| entry.threshold >= prev_t)
                    {
                        best = Some((entry.threshold, &entry.model));
                    }
                }
                if let Some((_, matched)) = best {
                    matched.resolve_into(ctx, out);
                } else if let Some(fb) = fallback {
                    fb.resolve_into(ctx, out);
                }
            }
            ItemModelNode::Special { base, meta, .. } => {
                out.push(ResolvedItemModel {
                    model: base.clone(),
                    tints: Vec::new(),
                    special: Some(meta.clone()),
                });
            }
            ItemModelNode::BundleSelectedItem => {
                if let Some(sel) = ctx.eval_select("minecraft:bundle/selected_item") {
                    if !sel.is_empty() {
                        out.push(ResolvedItemModel {
                            model: sel.to_owned(),
                            tints: Vec::new(),
                            special: None,
                        });
                    }
                }
            }
            ItemModelNode::Composite { models } => {
                for child in models {
                    child.resolve_into(ctx, out);
                }
            }
            ItemModelNode::Empty => {}
        }
    }
}

fn strip_mc_namespace(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn canonical_mc_id(id: &str) -> String {
    if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    }
}

/// Parse a modern `assets/<ns>/items/<id>.json` item model definition.
///
/// Supports `minecraft:model`, `minecraft:condition`, `minecraft:select`,
/// `minecraft:composite`, and `minecraft:empty` (with or without `minecraft:` prefix).
/// Returns an explicit `Err` on malformed JSON or missing required fields.
pub fn parse_item_definition_json(json: &str) -> Result<ItemDefinition, String> {
    let root = ItemJsonParser::new(json).parse_root()?;
    let obj = root
        .as_object()
        .ok_or_else(|| "item definition root must be a JSON object".to_string())?;

    let model_val = obj
        .get("model")
        .ok_or_else(|| "item definition missing required `model` object".to_string())?;
    let model = parse_item_model_node(model_val, 0)?;

    let hand_animation_on_swap = match obj.get("hand_animation_on_swap") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| "`hand_animation_on_swap` must be a boolean".to_string())?,
        None => true,
    };
    let oversized_in_gui = match obj.get("oversized_in_gui") {
        Some(v) => v
            .as_bool()
            .ok_or_else(|| "`oversized_in_gui` must be a boolean".to_string())?,
        None => false,
    };

    Ok(ItemDefinition {
        model,
        hand_animation_on_swap,
        oversized_in_gui,
    })
}

/// Parse a legacy `assets/<ns>/models/item/<id>.json` model file for fallback usage.
pub fn parse_legacy_item_model_json(json: &str) -> Result<LegacyItemModel, String> {
    let root = ItemJsonParser::new(json).parse_root()?;
    let obj = root
        .as_object()
        .ok_or_else(|| "legacy item model root must be a JSON object".to_string())?;

    let parent = match obj.get("parent") {
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| "legacy item model `parent` must be a string".to_string())?
                .to_string(),
        ),
        None => None,
    };

    let mut textures = BTreeMap::new();
    if let Some(tex_val) = obj.get("textures") {
        let tex_obj = tex_val
            .as_object()
            .ok_or_else(|| "legacy item model `textures` must be an object".to_string())?;
        for (k, v) in tex_obj {
            let s = v
                .as_str()
                .ok_or_else(|| format!("legacy item model texture `{k}` must be a string"))?;
            textures.insert(k.clone(), s.to_string());
        }
    }

    let mut overrides = Vec::new();
    if let Some(ov_val) = obj.get("overrides") {
        let arr = ov_val
            .as_array()
            .ok_or_else(|| "legacy item model `overrides` must be an array".to_string())?;
        for (idx, item) in arr.iter().enumerate() {
            let ov_obj = item
                .as_object()
                .ok_or_else(|| format!("legacy item model `overrides[{idx}]` must be an object"))?;
            let model = ov_obj
                .get("model")
                .and_then(ItemJsonVal::as_str)
                .ok_or_else(|| {
                    format!("legacy item model `overrides[{idx}]` missing string `model`")
                })?
                .to_string();
            let mut predicates = BTreeMap::new();
            if let Some(pred_val) = ov_obj.get("predicate") {
                let pred_obj = pred_val.as_object().ok_or_else(|| {
                    format!("legacy item model `overrides[{idx}].predicate` must be an object")
                })?;
                for (pk, pv) in pred_obj {
                    let num = pv.as_f64().ok_or_else(|| {
                        format!(
                            "legacy item model `overrides[{idx}].predicate.{pk}` must be a number"
                        )
                    })?;
                    predicates.insert(pk.clone(), num as f32);
                }
            }
            overrides.push(LegacyItemOverride { predicates, model });
        }
    }

    if parent.is_none() && textures.is_empty() && obj.get("elements").is_none() {
        return Err(
            "legacy item model must declare at least one of `parent`, `textures`, or `elements`"
                .to_string(),
        );
    }

    Ok(LegacyItemModel {
        parent,
        textures,
        overrides,
    })
}

/// Load an item definition preferring modern `items/*.json` and falling back to
/// legacy `models/item/*.json` when `modern_json` is `None`.
///
/// If `modern_json` is `Some` but invalid, this returns an explicit `Err` rather than
/// silently masking the parse failure.
pub fn parse_item_definition_with_legacy_fallback(
    modern_json: Option<&str>,
    legacy_json: Option<&str>,
    fallback_model_id: &str,
) -> Result<LoadedItemDefinition, String> {
    if let Some(src) = modern_json {
        let definition = parse_item_definition_json(src)
            .map_err(|e| format!("failed to parse modern item definition: {e}"))?;
        return Ok(LoadedItemDefinition {
            definition,
            source: ItemDefinitionSource::Modern,
            legacy_model: None,
        });
    }

    if let Some(src) = legacy_json {
        let legacy = parse_legacy_item_model_json(src)
            .map_err(|e| format!("failed to parse legacy item model fallback: {e}"))?;
        let model_id = if fallback_model_id.is_empty() {
            legacy
                .parent
                .clone()
                .unwrap_or_else(|| "minecraft:item/generated".to_string())
        } else {
            canonical_mc_id(fallback_model_id)
        };
        let definition = ItemDefinition {
            model: ItemModelNode::Model {
                model: model_id,
                tints: Vec::new(),
            },
            hand_animation_on_swap: true,
            oversized_in_gui: false,
        };
        return Ok(LoadedItemDefinition {
            definition,
            source: ItemDefinitionSource::LegacyFallback,
            legacy_model: Some(legacy),
        });
    }

    Err(format!(
        "item definition missing for `{fallback_model_id}`: neither modern items/*.json nor legacy models/item/*.json was provided"
    ))
}

fn parse_item_model_node(val: &ItemJsonVal, depth: usize) -> Result<ItemModelNode, String> {
    if depth >= MAX_ITEM_JSON_DEPTH {
        return Err("item model nesting exceeds maximum depth".to_string());
    }
    let obj = val
        .as_object()
        .ok_or_else(|| "item model node must be a JSON object".to_string())?;
    let raw_type = obj
        .get("type")
        .and_then(ItemJsonVal::as_str)
        .ok_or_else(|| "item model node missing required string `type`".to_string())?;

    match strip_mc_namespace(raw_type) {
        "model" => {
            let model = obj
                .get("model")
                .and_then(ItemJsonVal::as_str)
                .ok_or_else(|| "`minecraft:model` missing required string `model`".to_string())?
                .to_string();
            let mut tints = Vec::new();
            if let Some(tints_val) = obj.get("tints") {
                let arr = tints_val
                    .as_array()
                    .ok_or_else(|| "`minecraft:model.tints` must be an array".to_string())?;
                for (i, t) in arr.iter().enumerate() {
                    tints.push(
                        parse_item_tint_source(t)
                            .map_err(|e| format!("`minecraft:model.tints[{i}]`: {e}"))?,
                    );
                }
            }
            Ok(ItemModelNode::Model { model, tints })
        }
        "condition" => {
            let property = obj
                .get("property")
                .and_then(ItemJsonVal::as_str)
                .ok_or_else(|| {
                    "`minecraft:condition` missing required string `property`".to_string()
                })?
                .to_string();
            let component = optional_string_field(obj, "component", "minecraft:condition")?;
            let predicate = optional_string_field(obj, "predicate", "minecraft:condition")?;
            let index = optional_usize_field(obj, "index", "minecraft:condition")?;
            let on_true_val = obj
                .get("on_true")
                .ok_or_else(|| "`minecraft:condition` missing required `on_true`".to_string())?;
            let on_false_val = obj
                .get("on_false")
                .ok_or_else(|| "`minecraft:condition` missing required `on_false`".to_string())?;
            let on_true = Box::new(parse_item_model_node(on_true_val, depth + 1)?);
            let on_false = Box::new(parse_item_model_node(on_false_val, depth + 1)?);
            Ok(ItemModelNode::Condition {
                property,
                component,
                predicate,
                index,
                on_true,
                on_false,
            })
        }
        "select" => {
            let property = obj
                .get("property")
                .and_then(ItemJsonVal::as_str)
                .ok_or_else(|| "`minecraft:select` missing required string `property`".to_string())?
                .to_string();
            let block_state_property =
                optional_string_field(obj, "block_state_property", "minecraft:select")?;
            let component = optional_string_field(obj, "component", "minecraft:select")?;
            let index = optional_usize_field(obj, "index", "minecraft:select")?;
            let cases_val = obj
                .get("cases")
                .ok_or_else(|| "`minecraft:select` missing required `cases` array".to_string())?;
            let cases_arr = cases_val
                .as_array()
                .ok_or_else(|| "`minecraft:select.cases` must be an array".to_string())?;
            let mut cases = Vec::with_capacity(cases_arr.len());
            for (i, case_val) in cases_arr.iter().enumerate() {
                let case_obj = case_val.as_object().ok_or_else(|| {
                    format!("`minecraft:select.cases[{i}]` must be a JSON object")
                })?;
                let when_val = case_obj.get("when").ok_or_else(|| {
                    format!("`minecraft:select.cases[{i}]` missing required `when`")
                })?;
                let when = parse_select_when_values(when_val)
                    .map_err(|e| format!("`minecraft:select.cases[{i}].when`: {e}"))?;
                let model_val = case_obj.get("model").ok_or_else(|| {
                    format!("`minecraft:select.cases[{i}]` missing required `model`")
                })?;
                let model = parse_item_model_node(model_val, depth + 1)?;
                cases.push(ItemSelectCase { when, model });
            }
            let fallback = match obj.get("fallback") {
                Some(fb) => Some(Box::new(parse_item_model_node(fb, depth + 1)?)),
                None => None,
            };
            Ok(ItemModelNode::Select {
                property,
                block_state_property,
                component,
                index,
                cases,
                fallback,
            })
        }
        "range_dispatch" => {
            let property = obj
                .get("property")
                .and_then(ItemJsonVal::as_str)
                .ok_or_else(|| {
                    "`minecraft:range_dispatch` missing required string `property`".to_string()
                })?
                .to_string();
            let scale = match obj.get("scale") {
                Some(v) => v.as_f64().ok_or_else(|| {
                    "`minecraft:range_dispatch.scale` must be a number".to_string()
                })? as f32,
                None => 1.0,
            };
            let entries_val = obj.get("entries").ok_or_else(|| {
                "`minecraft:range_dispatch` missing required `entries` array".to_string()
            })?;
            let entries_arr = entries_val
                .as_array()
                .ok_or_else(|| "`minecraft:range_dispatch.entries` must be an array".to_string())?;
            let mut entries = Vec::with_capacity(entries_arr.len());
            for (i, entry_val) in entries_arr.iter().enumerate() {
                let entry_obj = entry_val.as_object().ok_or_else(|| {
                    format!("`minecraft:range_dispatch.entries[{i}]` must be a JSON object")
                })?;
                let threshold = entry_obj
                    .get("threshold")
                    .and_then(ItemJsonVal::as_f64)
                    .ok_or_else(|| {
                        format!(
                            "`minecraft:range_dispatch.entries[{i}]` missing numeric `threshold`"
                        )
                    })? as f32;
                let model_val = entry_obj.get("model").ok_or_else(|| {
                    format!("`minecraft:range_dispatch.entries[{i}]` missing `model`")
                })?;
                let model = parse_item_model_node(model_val, depth + 1)?;
                entries.push(ItemRangeDispatchEntry { threshold, model });
            }
            let fallback = match obj.get("fallback") {
                Some(fb) => Some(Box::new(parse_item_model_node(fb, depth + 1)?)),
                None => None,
            };
            Ok(ItemModelNode::RangeDispatch {
                property,
                scale: if scale.is_finite() { scale } else { 1.0 },
                entries,
                fallback,
            })
        }
        "special" => {
            let base = obj
                .get("base")
                .and_then(ItemJsonVal::as_str)
                .ok_or_else(|| "`minecraft:special` missing required string `base`".to_string())?
                .to_string();
            let model_obj = obj.get("model").and_then(ItemJsonVal::as_object);
            let model_type = model_obj
                .and_then(|m| m.get("type"))
                .and_then(ItemJsonVal::as_str)
                .unwrap_or("minecraft:special")
                .to_string();
            let mut meta = SpecialModelMeta {
                model_type: model_type.clone(),
                ..Default::default()
            };
            if let Some(m) = model_obj {
                meta.color = m
                    .get("color")
                    .and_then(ItemJsonVal::as_str)
                    .map(str::to_owned);
                meta.texture = m
                    .get("texture")
                    .and_then(ItemJsonVal::as_str)
                    .map(str::to_owned);
                meta.kind = m
                    .get("kind")
                    .and_then(ItemJsonVal::as_str)
                    .map(str::to_owned);
                meta.animation = m
                    .get("animation")
                    .and_then(ItemJsonVal::as_f64)
                    .map(|v| v as f32);
                meta.openness = m
                    .get("openness")
                    .and_then(ItemJsonVal::as_f64)
                    .map(|v| v as f32);
                for (k, v) in m {
                    if matches!(
                        k.as_str(),
                        "type" | "color" | "texture" | "kind" | "animation" | "openness"
                    ) {
                        continue;
                    }
                    let val_str = match v {
                        ItemJsonVal::Str(sv) => sv.clone(),
                        ItemJsonVal::Num(nv) => nv.to_string(),
                        ItemJsonVal::Bool(bv) => bv.to_string(),
                        _ => continue,
                    };
                    meta.extra.insert(k.clone(), val_str);
                }
            }
            Ok(ItemModelNode::Special {
                base,
                model_type,
                meta,
            })
        }
        "bundle/selected_item" => Ok(ItemModelNode::BundleSelectedItem),
        "composite" => {
            let models_val = obj.get("models").ok_or_else(|| {
                "`minecraft:composite` missing required `models` array".to_string()
            })?;
            let models_arr = models_val
                .as_array()
                .ok_or_else(|| "`minecraft:composite.models` must be an array".to_string())?;
            let mut models = Vec::with_capacity(models_arr.len());
            for child in models_arr {
                models.push(parse_item_model_node(child, depth + 1)?);
            }
            Ok(ItemModelNode::Composite { models })
        }
        "empty" => Ok(ItemModelNode::Empty),
        other => Err(format!("unsupported item model node type `{other}`")),
    }
}

fn optional_string_field(
    obj: &BTreeMap<String, ItemJsonVal>,
    field: &str,
    ctx: &str,
) -> Result<Option<String>, String> {
    match obj.get(field) {
        Some(v) => v
            .as_str()
            .map(|s| Some(s.to_string()))
            .ok_or_else(|| format!("`{ctx}.{field}` must be a string")),
        None => Ok(None),
    }
}

fn optional_usize_field(
    obj: &BTreeMap<String, ItemJsonVal>,
    field: &str,
    ctx: &str,
) -> Result<Option<usize>, String> {
    match obj.get(field) {
        Some(v) => {
            let n = v
                .as_f64()
                .ok_or_else(|| format!("`{ctx}.{field}` must be a non-negative integer"))?;
            if !n.is_finite() || n < 0.0 || n.fract() != 0.0 {
                return Err(format!("`{ctx}.{field}` must be a non-negative integer"));
            }
            Ok(Some(n as usize))
        }
        None => Ok(None),
    }
}

fn parse_select_when_values(val: &ItemJsonVal) -> Result<Vec<String>, String> {
    match val {
        ItemJsonVal::Str(s) => Ok(vec![s.clone()]),
        ItemJsonVal::Bool(b) => Ok(vec![b.to_string()]),
        ItemJsonVal::Num(n) => {
            if n.fract() == 0.0 {
                Ok(vec![(*n as i64).to_string()])
            } else {
                Ok(vec![n.to_string()])
            }
        }
        ItemJsonVal::Arr(arr) => {
            if arr.is_empty() {
                return Err("`when` array must not be empty".to_string());
            }
            let mut out = Vec::with_capacity(arr.len());
            for elem in arr {
                match elem {
                    ItemJsonVal::Str(s) => out.push(s.clone()),
                    ItemJsonVal::Bool(b) => out.push(b.to_string()),
                    ItemJsonVal::Num(n) => {
                        if n.fract() == 0.0 {
                            out.push((*n as i64).to_string());
                        } else {
                            out.push(n.to_string());
                        }
                    }
                    _ => {
                        return Err(
                            "`when` array elements must be strings, numbers, or booleans"
                                .to_string(),
                        );
                    }
                }
            }
            Ok(out)
        }
        _ => Err("`when` must be a scalar or array of scalars".to_string()),
    }
}

fn parse_rgb_value(val: &ItemJsonVal) -> Result<u32, String> {
    match val {
        ItemJsonVal::Num(n) => {
            if !n.is_finite() {
                return Err("color value must be finite".to_string());
            }
            Ok((*n as i64 as u32) & 0x00FF_FFFF)
        }
        ItemJsonVal::Arr(arr) if arr.len() == 3 => {
            let mut rgb = [0u8; 3];
            for (i, c) in arr.iter().enumerate() {
                let f = c
                    .as_f64()
                    .ok_or_else(|| "RGB array components must be numbers".to_string())?;
                rgb[i] = (f.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            Ok(((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32))
        }
        _ => Err("color must be an integer RGB or 3-element float array".to_string()),
    }
}

fn parse_item_tint_source(val: &ItemJsonVal) -> Result<ItemTintSource, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "tint entry must be a JSON object".to_string())?;
    let raw_type = obj
        .get("type")
        .and_then(ItemJsonVal::as_str)
        .ok_or_else(|| "tint entry missing required string `type`".to_string())?;
    let default_rgb = match obj.get("default") {
        Some(v) => parse_rgb_value(v)?,
        None => 0xFF_FFFF,
    };

    match strip_mc_namespace(raw_type) {
        "constant" => {
            let v = obj
                .get("value")
                .ok_or_else(|| "`minecraft:constant` tint missing `value`".to_string())?;
            Ok(ItemTintSource::Constant {
                value: parse_rgb_value(v)?,
            })
        }
        "dye" => Ok(ItemTintSource::Dye {
            default: default_rgb,
        }),
        "grass" => {
            let temperature = obj
                .get("temperature")
                .and_then(ItemJsonVal::as_f64)
                .unwrap_or(0.5) as f32;
            let downfall = obj
                .get("downfall")
                .and_then(ItemJsonVal::as_f64)
                .unwrap_or(0.5) as f32;
            Ok(ItemTintSource::Grass {
                temperature,
                downfall,
            })
        }
        "firework" => Ok(ItemTintSource::Firework {
            default: default_rgb,
        }),
        "potion" => Ok(ItemTintSource::Potion {
            default: default_rgb,
        }),
        "map_color" => Ok(ItemTintSource::MapColor {
            default: default_rgb,
        }),
        "team" => Ok(ItemTintSource::Team {
            default: default_rgb,
        }),
        "custom_model_data" => {
            let index =
                optional_usize_field(obj, "index", "minecraft:custom_model_data")?.unwrap_or(0);
            Ok(ItemTintSource::CustomModelData {
                index,
                default: default_rgb,
            })
        }
        other => Ok(ItemTintSource::Unknown {
            kind: other.to_string(),
            default: default_rgb,
        }),
    }
}

// ============================================================================
// Self-Contained Zero-Dependency JSON Parser for Item Definitions
// ============================================================================

#[derive(Clone, Debug)]
enum ItemJsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<ItemJsonVal>),
    Obj(BTreeMap<String, ItemJsonVal>),
}

impl ItemJsonVal {
    fn as_object(&self) -> Option<&BTreeMap<String, ItemJsonVal>> {
        match self {
            ItemJsonVal::Obj(m) => Some(m),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[ItemJsonVal]> {
        match self {
            ItemJsonVal::Arr(a) => Some(a),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            ItemJsonVal::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            ItemJsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_f64(&self) -> Option<f64> {
        match self {
            ItemJsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }
}

struct ItemJsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ItemJsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn parse_root(&mut self) -> Result<ItemJsonVal, String> {
        self.skip_ws();
        let val = self.parse_value(0)?;
        self.skip_ws();
        if self.pos != self.bytes.len() {
            return Err(format!("trailing characters at byte {}", self.pos));
        }
        Ok(val)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\n' | b'\r')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Result<ItemJsonVal, String> {
        if depth >= MAX_ITEM_JSON_DEPTH {
            return Err("JSON nesting depth exceeded".to_string());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(depth + 1),
            Some(b'[') => self.parse_array(depth + 1),
            Some(b'"') => self.parse_string().map(ItemJsonVal::Str),
            Some(b't') => self.expect_literal(b"true", ItemJsonVal::Bool(true)),
            Some(b'f') => self.expect_literal(b"false", ItemJsonVal::Bool(false)),
            Some(b'n') => self.expect_literal(b"null", ItemJsonVal::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_number(),
            Some(ch) => Err(format!(
                "unexpected byte '{}' at offset {}",
                ch as char, self.pos
            )),
            None => Err(format!("unexpected EOF at offset {}", self.pos)),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], val: ItemJsonVal) -> Result<ItemJsonVal, String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(format!("invalid literal at byte {}", self.pos))
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<ItemJsonVal, String> {
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(ItemJsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(format!("expected object key string at byte {}", self.pos));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!(
                    "expected ':' after key `{key}` at byte {}",
                    self.pos
                ));
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(ItemJsonVal::Obj(map));
                }
                _ => return Err(format!("expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<ItemJsonVal, String> {
        self.pos += 1; // '['
        let mut out = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(ItemJsonVal::Arr(out));
        }
        loop {
            let val = self.parse_value(depth)?;
            out.push(val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(ItemJsonVal::Arr(out));
                }
                _ => return Err(format!("expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.pos += 1; // '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    if self.pos >= self.bytes.len() {
                        return Err("unterminated escape sequence in string".to_string());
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
                            if self.pos + 4 > self.bytes.len() {
                                return Err("truncated \\uXXXX escape".to_string());
                            }
                            let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                                .map_err(|_| "invalid UTF-8 in \\uXXXX escape".to_string())?;
                            let code = u32::from_str_radix(hex, 16)
                                .map_err(|_| format!("invalid hex escape `\\u{hex}`"))?;
                            let ch = char::from_u32(code)
                                .ok_or_else(|| format!("invalid unicode scalar U+{code:04X}"))?;
                            out.push(ch);
                            self.pos += 4;
                        }
                        other => {
                            return Err(format!("invalid escape `\\{}`", other as char));
                        }
                    }
                }
                c if c < 0x20 => {
                    return Err(format!("unescaped control byte 0x{c:02X} in string"));
                }
                _ => {
                    // Decode full UTF-8 character starting at self.pos - 1
                    let start = self.pos - 1;
                    let s = std::str::from_utf8(&self.bytes[start..])
                        .map_err(|_| format!("invalid UTF-8 at byte {start}"))?;
                    let ch = s
                        .chars()
                        .next()
                        .ok_or_else(|| "unexpected EOF in UTF-8 string".to_string())?;
                    out.push(ch);
                    self.pos = start + ch.len_utf8();
                }
            }
        }
        Err("unterminated JSON string".to_string())
    }

    fn parse_number(&mut self) -> Result<ItemJsonVal, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let mut digits = 0usize;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
            digits += 1;
        }
        if digits == 0 {
            return Err(format!("invalid number at byte {start}"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let mut frac = 0usize;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
                frac += 1;
            }
            if frac == 0 {
                return Err(format!("invalid fractional number at byte {start}"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let mut exp = 0usize;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
                exp += 1;
            }
            if exp == 0 {
                return Err(format!("invalid exponent in number at byte {start}"));
            }
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| format!("invalid UTF-8 in number at byte {start}"))?;
        let n = slice
            .parse::<f64>()
            .map_err(|_| format!("failed to parse number `{slice}`"))?;
        Ok(ItemJsonVal::Num(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn set_px(buf: &mut [u8], w: usize, x: usize, y: usize, a: u8) {
        let i = (y * w + x) * 4;
        buf[i] = 255;
        buf[i + 1] = 200;
        buf[i + 2] = 100;
        buf[i + 3] = a;
    }

    #[test]
    fn transparent_texture_emits_zero_quads_and_invalid_dims_error() {
        let empty = vec![0u8; 16 * 16 * 4];
        assert!(
            extrude_item_texture_rgba(16, 16, &empty)
                .unwrap()
                .is_empty()
        );

        assert!(extrude_item_texture_rgba(0, 16, &[]).is_err());
        assert!(extrude_item_texture_rgba(12, 16, &[0u8; 12 * 16 * 4]).is_err());
        assert!(extrude_item_texture_rgba(16, 16, &[0u8; 10]).is_err());
    }

    #[test]
    fn single_pixel_emits_exact_6_watertight_quads_with_outward_winding() {
        let mut buf = vec![0u8; 16 * 16 * 4];
        set_px(&mut buf, 16, 5, 7, 255);
        let quads = extrude_item_texture_rgba(16, 16, &buf).unwrap();
        assert_eq!(quads.len(), 6);
        for q in &quads {
            let c = cross(
                sub(q.positions[1], q.positions[0]),
                sub(q.positions[2], q.positions[0]),
            );
            assert!(
                dot(c, q.normal) > 0.0,
                "winding mismatch for normal {:?}",
                q.normal
            );
            for uv in &q.uvs {
                assert!((0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]));
            }
        }
    }

    #[test]
    fn solid_2x2_block_greedily_merges_to_6_quads_and_l_shape_has_exact_edges() {
        // 2x2 solid block inside 4x4 texture -> 1 front + 1 back + 4 merged side strips = 6 quads
        let mut solid = vec![0u8; 4 * 4 * 4];
        for y in 1..=2 {
            for x in 1..=2 {
                set_px(&mut solid, 4, x, y, 255);
            }
        }
        let solid_quads = extrude_item_texture_rgba(4, 4, &solid).unwrap();
        assert_eq!(solid_quads.len(), 6);

        // L-shape: (1,1), (1,2), (2,2) inside 4x4 texture
        // Front/Back greedy rects: 2 rects * 2 sides = 4 quads
        // Side edges:
        //   +Y: (1,1) [1 strip] + (2,2) [1 strip] = 2
        //   -Y: (1,2)..(2,2) [1 merged strip] = 1
        //   -X: (1,1)..(1,2) [1 merged strip] = 1
        //   +X: (1,1) [1 strip] + (2,2) [1 strip] = 2
        // Total = 4 + 6 = 10 quads
        let mut l_buf = vec![0u8; 4 * 4 * 4];
        set_px(&mut l_buf, 4, 1, 1, 255);
        set_px(&mut l_buf, 4, 1, 2, 255);
        set_px(&mut l_buf, 4, 2, 2, 255);
        let l_quads = extrude_item_texture_rgba(4, 4, &l_buf).unwrap();
        assert_eq!(l_quads.len(), 10);

        let count_normal = |n: [f32; 3]| l_quads.iter().filter(|q| q.normal == n).count();
        assert_eq!(count_normal([0.0, 0.0, 1.0]), 2);
        assert_eq!(count_normal([0.0, 0.0, -1.0]), 2);
        assert_eq!(count_normal([0.0, 1.0, 0.0]), 2);
        assert_eq!(count_normal([0.0, -1.0, 0.0]), 1);
        assert_eq!(count_normal([-1.0, 0.0, 0.0]), 1);
        assert_eq!(count_normal([1.0, 0.0, 0.0]), 2);
    }

    #[test]
    fn display_transforms_produce_finite_trs_for_all_actions() {
        for kind in [
            ItemDisplayKind::Generated,
            ItemDisplayKind::Handheld,
            ItemDisplayKind::Block,
        ] {
            for action in [
                ItemUseAction::None,
                ItemUseAction::Swing(0.5),
                ItemUseAction::Block(1.0),
                ItemUseAction::BowDraw(0.75),
                ItemUseAction::Eat(0.3),
                ItemUseAction::Swing(f32::NAN),
            ] {
                let tr =
                    compute_item_display_transform(kind, ItemViewContext::FirstPersonRight, action);
                assert!(tr.translation.iter().all(|v| v.is_finite()));
                assert!(tr.rotation_deg.iter().all(|v| v.is_finite()));
                assert!(tr.scale.iter().all(|v| v.is_finite() && *v > 0.0));
            }
        }
    }

    #[test]
    fn parse_modern_model_with_tints_and_flags() {
        let json = r#"{
            "hand_animation_on_swap": false,
            "oversized_in_gui": true,
            "model": {
                "type": "minecraft:model",
                "model": "minecraft:item/leather_chestplate",
                "tints": [
                    { "type": "minecraft:dye", "default": 10511680 },
                    { "type": "minecraft:constant", "value": [1.0, 0.5, 0.0] }
                ]
            }
        }"#;
        let def = parse_item_definition_json(json).unwrap();
        assert!(!def.hand_animation_on_swap);
        assert!(def.oversized_in_gui);
        let resolved = def.model.resolve(&ItemEvalContext::default());
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].model, "minecraft:item/leather_chestplate");
        assert_eq!(
            resolved[0].tints,
            vec![
                ItemTintSource::Dye { default: 10511680 },
                ItemTintSource::Constant { value: 0xFF8000 },
            ]
        );
    }

    #[test]
    fn parse_and_resolve_condition_select_and_composite() {
        let json = r#"{
            "model": {
                "type": "minecraft:composite",
                "models": [
                    {
                        "type": "minecraft:condition",
                        "property": "minecraft:using_item",
                        "on_true": {
                            "type": "minecraft:model",
                            "model": "minecraft:item/shield_blocking"
                        },
                        "on_false": {
                            "type": "minecraft:model",
                            "model": "minecraft:item/shield"
                        }
                    },
                    {
                        "type": "minecraft:select",
                        "property": "minecraft:display_context",
                        "cases": [
                            {
                                "when": ["gui", "ground"],
                                "model": {
                                    "type": "minecraft:model",
                                    "model": "minecraft:item/shield_icon_overlay"
                                }
                            }
                        ],
                        "fallback": {
                            "type": "minecraft:empty"
                        }
                    }
                ]
            }
        }"#;
        let def = parse_item_definition_json(json).unwrap();

        let ctx_gui = ItemEvalContext::default()
            .with_bool("using_item", true)
            .with_select("display_context", "gui");
        let r_gui = def.model.resolve(&ctx_gui);
        assert_eq!(r_gui.len(), 2);
        assert_eq!(r_gui[0].model, "minecraft:item/shield_blocking");
        assert_eq!(r_gui[1].model, "minecraft:item/shield_icon_overlay");

        let ctx_hand = ItemEvalContext::default()
            .with_bool("using_item", false)
            .with_select("display_context", "firstperson_righthand");
        let r_hand = def.model.resolve(&ctx_hand);
        assert_eq!(r_hand.len(), 1);
        assert_eq!(r_hand[0].model, "minecraft:item/shield");
    }

    #[test]
    fn legacy_item_model_fallback_and_error_observability() {
        let legacy_json = r#"{
            "parent": "minecraft:item/handheld",
            "textures": {
                "layer0": "minecraft:item/diamond_sword"
            },
            "overrides": [
                {
                    "predicate": { "damaged": 1, "damage": 0.5 },
                    "model": "minecraft:item/diamond_sword_damaged"
                }
            ]
        }"#;

        let loaded = parse_item_definition_with_legacy_fallback(
            None,
            Some(legacy_json),
            "item/diamond_sword",
        )
        .unwrap();
        assert_eq!(loaded.source, ItemDefinitionSource::LegacyFallback);
        let resolved = loaded.definition.model.resolve(&ItemEvalContext::default());
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].model, "minecraft:item/diamond_sword");
        let legacy = loaded.legacy_model.unwrap();
        assert_eq!(legacy.parent.as_deref(), Some("minecraft:item/handheld"));
        assert_eq!(
            legacy.textures.get("layer0").map(String::as_str),
            Some("minecraft:item/diamond_sword")
        );
        assert_eq!(legacy.overrides.len(), 1);
        assert_eq!(
            legacy.overrides[0].model,
            "minecraft:item/diamond_sword_damaged"
        );

        // Broken modern JSON must NOT be silently swallowed into legacy fallback.
        let err = parse_item_definition_with_legacy_fallback(
            Some(r#"{ "model": { "type": "minecraft:model" } }"#),
            Some(legacy_json),
            "item/diamond_sword",
        );
        assert!(err.is_err());

        // Missing both must return explicit error.
        let missing = parse_item_definition_with_legacy_fallback(None, None, "item/missing");
        assert!(missing.is_err());
    }

    #[test]
    fn parses_and_evaluates_range_dispatch_special_and_bundle_selected_item() {
        let bow_json = r#"{
            "model": {
                "type": "minecraft:range_dispatch",
                "property": "minecraft:use_duration",
                "scale": 1.0,
                "fallback": { "type": "minecraft:model", "model": "minecraft:item/bow_pulling_0" },
                "entries": [
                    { "threshold": 0.65, "model": { "type": "minecraft:model", "model": "minecraft:item/bow_pulling_1" } },
                    { "threshold": 0.90, "model": { "type": "minecraft:model", "model": "minecraft:item/bow_pulling_2" } }
                ]
            }
        }"#;
        let bow_def = parse_item_definition_json(bow_json).unwrap();
        let r0 = bow_def
            .model
            .resolve(&ItemEvalContext::default().with_numeric("minecraft:use_duration", 0.2));
        let r1 = bow_def
            .model
            .resolve(&ItemEvalContext::default().with_numeric("minecraft:use_duration", 0.72));
        let r2 = bow_def
            .model
            .resolve(&ItemEvalContext::default().with_numeric("minecraft:use_duration", 0.95));
        assert_eq!(r0[0].model, "minecraft:item/bow_pulling_0");
        assert_eq!(r1[0].model, "minecraft:item/bow_pulling_1");
        assert_eq!(r2[0].model, "minecraft:item/bow_pulling_2");

        let shield_json = r#"{
            "model": {
                "type": "minecraft:special",
                "base": "minecraft:item/shield",
                "model": { "type": "minecraft:shield" }
            }
        }"#;
        let shield_def = parse_item_definition_json(shield_json).unwrap();
        let sr = shield_def.model.resolve(&ItemEvalContext::default());
        assert_eq!(sr.len(), 1);
        assert_eq!(sr[0].model, "minecraft:item/shield");

        let bundle_json = r#"{ "model": { "type": "minecraft:bundle/selected_item" } }"#;
        let bundle_def = parse_item_definition_json(bundle_json).unwrap();
        assert!(
            bundle_def
                .model
                .resolve(&ItemEvalContext::default())
                .is_empty()
        );
        let br = bundle_def.model.resolve(
            &ItemEvalContext::default()
                .with_select("minecraft:bundle/selected_item", "minecraft:item/diamond"),
        );
        assert_eq!(br.len(), 1);
        assert_eq!(br[0].model, "minecraft:item/diamond");
    }

    #[test]
    fn parses_special_model_sub_parameters_for_banner_bed_skull_chest_and_trident() {
        let banner_json = r#"{
            "model": {
                "type": "minecraft:special",
                "base": "minecraft:item/template_banner",
                "model": { "type": "minecraft:banner", "color": "blue" }
            }
        }"#;
        let def = parse_item_definition_json(banner_json).expect("banner special");
        let resolved = def.model.resolve(&ItemEvalContext::default());
        assert_eq!(resolved.len(), 1);
        let sp = resolved[0].special.as_ref().expect("special meta");
        assert_eq!(sp.model_type, "minecraft:banner");
        assert_eq!(sp.color.as_deref(), Some("blue"));

        let skull_json = r#"{
            "model": {
                "type": "minecraft:special",
                "base": "minecraft:item/template_skull",
                "model": { "type": "minecraft:head", "kind": "dragon", "animation": 0.5 }
            }
        }"#;
        let skull_res = parse_item_definition_json(skull_json)
            .expect("skull special")
            .model
            .resolve(&ItemEvalContext::default());
        let sp2 = skull_res[0].special.as_ref().expect("skull meta");
        assert_eq!(sp2.kind.as_deref(), Some("dragon"));
        assert_eq!(sp2.animation, Some(0.5));

        let chest_json = r#"{
            "model": {
                "type": "minecraft:special",
                "base": "minecraft:item/chest",
                "model": { "type": "minecraft:chest", "texture": "minecraft:christmas", "openness": 0.75 }
            }
        }"#;
        let chest_res = parse_item_definition_json(chest_json)
            .expect("chest special")
            .model
            .resolve(&ItemEvalContext::default());
        let sp3 = chest_res[0].special.as_ref().expect("chest meta");
        assert_eq!(sp3.texture.as_deref(), Some("minecraft:christmas"));
        assert_eq!(sp3.openness, Some(0.75));
    }
}
