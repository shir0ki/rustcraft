//! 3D Display entity mesh builders (`minecraft:block_display`, `minecraft:item_display`, `minecraft:text_display`).
//!
//! Supports:
//! - Automatic line wrapping (`line_width_mc`, default `200` MC px matching Vanilla)
//! - Background plate quad (`background_argb`, default `0x4000_0000` / 25% black)
//! - See-through rendering flag (`see_through`, depth-test bypass hint for renderer)
//! - All 4 Vanilla Billboard constraints (`Fixed`, `Vertical`, `Horizontal`, `Center`)
//! - `§` / `§#RRGGBB` colors, bold (`§l`), italic shear (`§o`), and optional 1px drop shadow

#![allow(dead_code)]
use glam::{Mat3, Mat4, Quat, Vec3};

use crate::renderer::EntityVertex;
use crate::ui::font::{
    lookup_glyph_quad, measure_line_width_mc, parse_hex_color, wrap_text_lines_mc,
};

/// Vanilla `0.025` blocks per canonical Minecraft font pixel (`1 / 40`).
pub const MC_PIXEL_TO_BLOCKS: f32 = 0.025;
/// Vanilla line height in canonical Minecraft font pixels (`9` px per line).
pub const LINE_HEIGHT_MC: f32 = 9.0;
/// Vanilla default `TextDisplay` line wrap width in MC pixels.
pub const DEFAULT_LINE_WIDTH_MC: f32 = 200.0;
/// Vanilla default `TextDisplay` background ARGB (25% opaque black).
pub const DEFAULT_BACKGROUND_ARGB: u32 = 0x4000_0000;

/// Vanilla `Display` entity billboard orientation constraint (`0..=3`).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum BillboardConstraint {
    #[default]
    Fixed,
    Vertical,
    Horizontal,
    Center,
}

impl BillboardConstraint {
    /// Decode Vanilla entity metadata byte (`0=fixed, 1=vertical, 2=horizontal, 3=center`).
    pub const fn from_byte(value: u8) -> Self {
        match value {
            1 => Self::Vertical,
            2 => Self::Horizontal,
            3 => Self::Center,
            _ => Self::Fixed,
        }
    }

    /// Parse Vanilla string name (case-insensitive).
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "vertical" => Self::Vertical,
            "horizontal" => Self::Horizontal,
            "center" => Self::Center,
            _ => Self::Fixed,
        }
    }
}

/// Horizontal text alignment inside a `TextDisplay` bounding box.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum TextDisplayAlign {
    #[default]
    Center,
    Left,
    Right,
}

/// Input specification for building a 3D `TextDisplay` mesh.
#[derive(Clone, Debug)]
pub struct TextDisplaySpec {
    pub text: String,
    pub world_pos: Vec3,
    pub translation: Vec3,
    pub scale: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub line_width_mc: f32,
    pub background_argb: Option<u32>,
    pub use_default_background: bool,
    pub text_opacity: u8,
    pub shadow: bool,
    pub see_through: bool,
    pub billboard: BillboardConstraint,
    pub align: TextDisplayAlign,
    pub sky_light: u8,
    pub block_light: u8,
}

impl Default for TextDisplaySpec {
    fn default() -> Self {
        Self {
            text: String::new(),
            world_pos: Vec3::ZERO,
            translation: Vec3::ZERO,
            scale: Vec3::ONE,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            line_width_mc: DEFAULT_LINE_WIDTH_MC,
            background_argb: Some(DEFAULT_BACKGROUND_ARGB),
            use_default_background: false,
            text_opacity: 255,
            shadow: false,
            see_through: false,
            billboard: BillboardConstraint::Fixed,
            align: TextDisplayAlign::Center,
            sky_light: 15,
            block_light: 0,
        }
    }
}

/// Built 3D geometry for a `TextDisplay` entity, separated into background plate and text quads.
#[derive(Clone)]
pub(crate) struct TextDisplayMesh {
    pub(crate) bg_vertices: Vec<EntityVertex>,
    pub(crate) bg_alpha: f32,
    pub(crate) text_vertices: Vec<EntityVertex>,
    pub(crate) text_alpha: f32,
    pub(crate) see_through: bool,
    pub(crate) line_count: usize,
    pub(crate) basis: (Vec3, Vec3, Vec3),
}

/// Compute orthonormal `(right, up, forward)` billboard basis vectors in world space.
/// `forward` points from the display plane toward the viewer.
pub fn compute_billboard_basis(
    constraint: BillboardConstraint,
    entity_pos: Vec3,
    camera_pos: Vec3,
    entity_yaw_deg: f32,
    entity_pitch_deg: f32,
) -> (Vec3, Vec3, Vec3) {
    let world_up = Vec3::Y;
    let to_cam = camera_pos - entity_pos;

    let yaw_rad = entity_yaw_deg.to_radians();
    let pitch_rad = entity_pitch_deg.to_radians();
    let (sy, cy) = yaw_rad.sin_cos();
    let (sp, cp) = pitch_rad.sin_cos();
    let fixed_forward = Vec3::new(-sy * cp, -sp, cy * cp).normalize_or(Vec3::Z);

    let forward = match constraint {
        BillboardConstraint::Fixed => fixed_forward,
        BillboardConstraint::Vertical => {
            let horiz = Vec3::new(to_cam.x, 0.0, to_cam.z);
            if horiz.length_squared() > 1e-6 {
                horiz.normalize()
            } else {
                Vec3::Z
            }
        }
        BillboardConstraint::Horizontal => {
            let entity_horiz = Vec3::new(-sy, 0.0, cy).normalize_or(Vec3::Z);
            let proj_h = to_cam.dot(entity_horiz);
            let v = entity_horiz * proj_h + Vec3::Y * to_cam.y;
            if v.length_squared() > 1e-6 {
                v.normalize()
            } else {
                entity_horiz
            }
        }
        BillboardConstraint::Center => {
            if to_cam.length_squared() > 1e-6 {
                to_cam.normalize()
            } else {
                Vec3::Z
            }
        }
    };

    let right = world_up.cross(forward).normalize_or(Vec3::X);
    let up = forward.cross(right).normalize_or(Vec3::Y);
    (right, up, forward)
}

#[inline]
fn pack_light_mode(base_mode: u32, sky_light: u8, block_light: u8) -> u32 {
    let sky = (sky_light.min(15) as u32) << 8;
    let blk = (block_light.min(15) as u32) << 12;
    (base_mode & 0x0F) | sky | blk
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn push_world_quad(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    right: Vec3,
    up: Vec3,
    normal: Vec3,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    italic_shear: f32,
    uv: [f32; 4],
    color: [f32; 3],
    tex_mode: u32,
) {
    let top_shift = italic_shear;
    let bot_shift = -italic_shear * 0.25;
    let p_bl = origin + right * (x0 + bot_shift) + up * y0;
    let p_br = origin + right * (x1 + bot_shift) + up * y0;
    let p_tr = origin + right * (x1 + top_shift) + up * y1;
    let p_tl = origin + right * (x0 + top_shift) + up * y1;

    let v = |p: Vec3, u: f32, v_coord: f32| EntityVertex {
        pos: p.to_array(),
        normal: normal.to_array(),
        color,
        uv: [u, v_coord],
        tex_mode,
        tex_id: 0,
    };
    let bl = v(p_bl, uv[0], uv[3]);
    let br = v(p_br, uv[2], uv[3]);
    let tr = v(p_tr, uv[2], uv[1]);
    let tl = v(p_tl, uv[0], uv[1]);
    out.extend_from_slice(&[bl, br, tr, bl, tr, tl]);
}

/// Build background plate and glyph quad geometry for a `TextDisplay` entity.
pub(crate) fn build_text_display_mesh(spec: &TextDisplaySpec, camera_pos: Vec3) -> TextDisplayMesh {
    let anchor = spec.world_pos + spec.translation;
    let (right, up, forward) = compute_billboard_basis(
        spec.billboard,
        anchor,
        camera_pos,
        spec.yaw_deg,
        spec.pitch_deg,
    );

    let sx = spec.scale.x.max(0.01) * MC_PIXEL_TO_BLOCKS;
    let sy = spec.scale.y.max(0.01) * MC_PIXEL_TO_BLOCKS;
    let s_right = right * sx;
    let s_up = up * sy;

    let lines = wrap_text_lines_mc(&spec.text, spec.line_width_mc);
    let line_widths: Vec<f32> = lines.iter().map(|l| measure_line_width_mc(l)).collect();
    let max_line_w = line_widths.iter().copied().fold(0.0f32, f32::max);
    let total_h = lines.len() as f32 * LINE_HEIGHT_MC;

    let bg_argb = if spec.use_default_background {
        Some(DEFAULT_BACKGROUND_ARGB)
    } else {
        spec.background_argb
    };

    let mut bg_vertices = Vec::new();
    let mut bg_alpha = 0.0f32;
    let tex_mode_solid = pack_light_mode(0, spec.sky_light, spec.block_light);
    let tex_mode_glyph = pack_light_mode(0, spec.sky_light, spec.block_light);

    // Push background plate slightly behind glyphs along `-forward` to prevent z-fighting.
    if let Some(argb) = bg_argb {
        let a = ((argb >> 24) & 0xFF) as f32 / 255.0;
        if a > 0.004 && max_line_w > 0.0 {
            bg_alpha = a;
            let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
            let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
            let b = (argb & 0xFF) as f32 / 255.0;
            let bg_origin = anchor - forward * 0.002;
            let pad_x = 1.0f32;
            let pad_y = 1.0f32;
            let bx0 = -max_line_w * 0.5 - pad_x;
            let bx1 = max_line_w * 0.5 + pad_x;
            let by0 = -total_h * 0.5 - pad_y;
            let by1 = total_h * 0.5 + pad_y;
            push_world_quad(
                &mut bg_vertices,
                bg_origin,
                s_right,
                s_up,
                forward,
                bx0,
                by0,
                bx1,
                by1,
                0.0,
                [-1.0, -1.0, -1.0, -1.0],
                [r, g, b],
                tex_mode_solid,
            );
        }
    }

    let mut text_vertices = Vec::new();
    let text_alpha = spec.text_opacity as f32 / 255.0;

    if text_alpha > 0.004 {
        let top_cy = total_h * 0.5 - LINE_HEIGHT_MC * 0.5;
        for (line_idx, line) in lines.iter().enumerate() {
            let line_w = line_widths[line_idx];
            let cy = top_cy - line_idx as f32 * LINE_HEIGHT_MC;
            let mut cursor_x = match spec.align {
                TextDisplayAlign::Center => -line_w * 0.5,
                TextDisplayAlign::Left => -max_line_w * 0.5,
                TextDisplayAlign::Right => max_line_w * 0.5 - line_w,
            };

            let mut cur_color = [1.0f32, 1.0, 1.0];
            let mut bold = false;
            let mut italic = false;

            let mut it = line.chars().peekable();
            while let Some(ch) = it.next() {
                if ch == '§' {
                    if let Some(code) = it.next() {
                        if code == '#' {
                            let mut hex = String::with_capacity(6);
                            for _ in 0..6 {
                                if let Some(h) = it.next() {
                                    hex.push(h);
                                }
                            }
                            if let Some(rgba) = parse_hex_color(&hex, 1.0) {
                                cur_color = [rgba[0], rgba[1], rgba[2]];
                                bold = false;
                                italic = false;
                            }
                        } else {
                            match code.to_ascii_lowercase() {
                                'l' => bold = true,
                                'o' => italic = true,
                                'r' => {
                                    cur_color = [1.0, 1.0, 1.0];
                                    bold = false;
                                    italic = false;
                                }
                                _ => {
                                    if let Some(rgba) =
                                        rc_proto::text_component::mc_color_from_code(code, 1.0)
                                    {
                                        cur_color = [rgba[0], rgba[1], rgba[2]];
                                        bold = false;
                                        italic = false;
                                    }
                                }
                            }
                        }
                        continue;
                    }
                }

                let gm = lookup_glyph_quad(ch);
                let adv = gm.advance + if bold { 1.0 } else { 0.0 };
                let shear = if italic { 1.0 } else { 0.0 };

                if gm.quad_w > 0.0 && gm.quad_h > 0.0 && gm.uv[0] >= 0.0 {
                    let gx0 = cursor_x + gm.offset_x;
                    let gx1 = gx0 + gm.quad_w;
                    let gy0 = cy + gm.offset_y_bot;
                    let gy1 = gy0 + gm.quad_h;

                    if spec.shadow {
                        let sh_col = [
                            cur_color[0] * 0.25,
                            cur_color[1] * 0.25,
                            cur_color[2] * 0.25,
                        ];
                        let sh_origin = anchor - forward * 0.0005;
                        push_world_quad(
                            &mut text_vertices,
                            sh_origin,
                            s_right,
                            s_up,
                            forward,
                            gx0 + 1.0,
                            gy0 - 1.0,
                            gx1 + 1.0,
                            gy1 - 1.0,
                            shear,
                            gm.uv,
                            sh_col,
                            tex_mode_glyph,
                        );
                        if bold {
                            push_world_quad(
                                &mut text_vertices,
                                sh_origin,
                                s_right,
                                s_up,
                                forward,
                                gx0 + 1.5,
                                gy0 - 1.0,
                                gx1 + 1.5,
                                gy1 - 1.0,
                                shear,
                                gm.uv,
                                sh_col,
                                tex_mode_glyph,
                            );
                        }
                    }

                    push_world_quad(
                        &mut text_vertices,
                        anchor,
                        s_right,
                        s_up,
                        forward,
                        gx0,
                        gy0,
                        gx1,
                        gy1,
                        shear,
                        gm.uv,
                        cur_color,
                        tex_mode_glyph,
                    );
                    if bold {
                        push_world_quad(
                            &mut text_vertices,
                            anchor,
                            s_right,
                            s_up,
                            forward,
                            gx0 + 0.5,
                            gy0,
                            gx1 + 0.5,
                            gy1,
                            shear,
                            gm.uv,
                            cur_color,
                            tex_mode_glyph,
                        );
                    }
                }

                cursor_x += adv;
            }
        }
    }

    TextDisplayMesh {
        bg_vertices,
        bg_alpha,
        text_vertices,
        text_alpha,
        see_through: spec.see_through,
        line_count: lines.len(),
        basis: (right, up, forward),
    }
}

/// Decomposed Vanilla `Display` entity transformation (`T * R_left * S * R_right`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DisplayTransform {
    pub translation: Vec3,
    pub scale: Vec3,
    pub left_rotation: Quat,
    pub right_rotation: Quat,
}

impl Default for DisplayTransform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            scale: Vec3::ONE,
            left_rotation: Quat::IDENTITY,
            right_rotation: Quat::IDENTITY,
        }
    }
}

impl DisplayTransform {
    pub fn from_arrays(
        translation: [f32; 3],
        scale: [f32; 3],
        left_rot_xyzw: [f32; 4],
        right_rot_xyzw: [f32; 4],
    ) -> Self {
        let lq = Quat::from_xyzw(
            left_rot_xyzw[0],
            left_rot_xyzw[1],
            left_rot_xyzw[2],
            left_rot_xyzw[3],
        );
        let rq = Quat::from_xyzw(
            right_rot_xyzw[0],
            right_rot_xyzw[1],
            right_rot_xyzw[2],
            right_rot_xyzw[3],
        );
        Self {
            translation: Vec3::from_array(translation),
            scale: Vec3::from_array(scale),
            left_rotation: if lq.length_squared() > 1e-8 {
                lq.normalize()
            } else {
                Quat::IDENTITY
            },
            right_rotation: if rq.length_squared() > 1e-8 {
                rq.normalize()
            } else {
                Quat::IDENTITY
            },
        }
    }

    /// Smoothly interpolate between `self` (previous keyframe) and `target` using `lerp` + shortest-arc `slerp`.
    pub fn interpolate(&self, target: &Self, alpha: f32) -> Self {
        let t = alpha.clamp(0.0, 1.0);
        let l_end = if self.left_rotation.dot(target.left_rotation) < 0.0 {
            -target.left_rotation
        } else {
            target.left_rotation
        };
        let r_end = if self.right_rotation.dot(target.right_rotation) < 0.0 {
            -target.right_rotation
        } else {
            target.right_rotation
        };
        Self {
            translation: self.translation.lerp(target.translation, t),
            scale: self.scale.lerp(target.scale, t),
            left_rotation: self.left_rotation.slerp(l_end, t).normalize(),
            right_rotation: self.right_rotation.slerp(r_end, t).normalize(),
        }
    }

    /// Compose Mojang `Transformation` 4x4 matrix: `T * R_left * S * R_right`.
    #[inline]
    #[allow(clippy::wrong_self_convention)]
    pub fn to_matrix(&self) -> Mat4 {
        Mat4::from_translation(self.translation)
            * Mat4::from_quat(self.left_rotation)
            * Mat4::from_scale(self.scale)
            * Mat4::from_quat(self.right_rotation)
    }
}

/// Resolve final `(sky_light, block_light)` in `0..=15` for a Display entity.
/// When `brightness_override` is `Some(v)` with `v >= 0`, decodes Vanilla packed light
/// `(block_light << 4) | (sky_light << 20)`; otherwise falls back to sampled world lighting.
#[inline]
pub const fn resolve_display_light(
    brightness_override: Option<i32>,
    world_sky_light: u8,
    world_block_light: u8,
) -> (u8, u8) {
    match brightness_override {
        Some(packed) if packed >= 0 => {
            let block = ((packed >> 4) & 0x0F) as u8;
            let sky = ((packed >> 20) & 0x0F) as u8;
            (sky, block)
        }
        _ => (
            if world_sky_light > 15 {
                15
            } else {
                world_sky_light
            },
            if world_block_light > 15 {
                15
            } else {
                world_block_light
            },
        ),
    }
}

/// Vanilla `item_display` display transform context.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum ItemDisplayTransform {
    #[default]
    None,
    ThirdPersonLeftHand,
    ThirdPersonRightHand,
    FirstPersonLeftHand,
    FirstPersonRightHand,
    Head,
    Gui,
    Ground,
    Fixed,
}

impl ItemDisplayTransform {
    #[inline]
    pub const fn scale_factor(self) -> f32 {
        match self {
            Self::Ground => 0.5,
            Self::Head => 0.625,
            Self::Fixed => 0.5,
            Self::ThirdPersonLeftHand | Self::ThirdPersonRightHand => 0.55,
            Self::FirstPersonLeftHand | Self::FirstPersonRightHand => 0.68,
            Self::Gui | Self::None => 1.0,
        }
    }
}

/// Render specification for `minecraft:block_display`.
#[derive(Clone, Debug)]
pub struct BlockDisplaySpec {
    pub world_pos: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub prev_transform: DisplayTransform,
    pub target_transform: DisplayTransform,
    pub interp_alpha: f32,
    pub billboard: BillboardConstraint,
    pub brightness_override: Option<i32>,
    pub world_sky_light: u8,
    pub world_block_light: u8,
    pub color: [f32; 3],
    pub tex_id: Option<u32>,
}

impl Default for BlockDisplaySpec {
    fn default() -> Self {
        Self {
            world_pos: Vec3::ZERO,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            prev_transform: DisplayTransform::default(),
            target_transform: DisplayTransform::default(),
            interp_alpha: 1.0,
            billboard: BillboardConstraint::Fixed,
            brightness_override: None,
            world_sky_light: 15,
            world_block_light: 0,
            color: [1.0, 1.0, 1.0],
            tex_id: None,
        }
    }
}

/// Render specification for `minecraft:item_display`.
#[derive(Clone, Debug)]
pub struct ItemDisplaySpec {
    pub world_pos: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub prev_transform: DisplayTransform,
    pub target_transform: DisplayTransform,
    pub interp_alpha: f32,
    pub billboard: BillboardConstraint,
    pub display_context: ItemDisplayTransform,
    pub brightness_override: Option<i32>,
    pub world_sky_light: u8,
    pub world_block_light: u8,
    pub color: [f32; 3],
    pub tex_id: Option<u32>,
    pub is_block_item: bool,
    pub enchanted: bool,
}

impl Default for ItemDisplaySpec {
    fn default() -> Self {
        Self {
            world_pos: Vec3::ZERO,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            prev_transform: DisplayTransform::default(),
            target_transform: DisplayTransform::default(),
            interp_alpha: 1.0,
            billboard: BillboardConstraint::Fixed,
            display_context: ItemDisplayTransform::None,
            brightness_override: None,
            world_sky_light: 15,
            world_block_light: 0,
            color: [1.0, 1.0, 1.0],
            tex_id: None,
            is_block_item: false,
            enchanted: false,
        }
    }
}

#[inline]
fn billboard_model_matrix(
    constraint: BillboardConstraint,
    world_pos: Vec3,
    camera_pos: Vec3,
    yaw_deg: f32,
    pitch_deg: f32,
    local_transform: &DisplayTransform,
) -> Mat4 {
    let (right, up, forward) =
        compute_billboard_basis(constraint, world_pos, camera_pos, yaw_deg, pitch_deg);
    let basis = Mat4::from_mat3(Mat3::from_cols(right, up, forward));
    Mat4::from_translation(world_pos) * basis * local_transform.to_matrix()
}

/// Emit a transformed 6-face unit box `[min..max]` into `out` with packed light & optional texture ID.
#[allow(clippy::too_many_arguments)]
fn push_transformed_box(
    out: &mut Vec<EntityVertex>,
    model: Mat4,
    min: Vec3,
    max: Vec3,
    color: [f32; 3],
    tex_mode: u32,
    tex_id: u32,
) {
    let normal_mat = Mat3::from_mat4(model);
    let faces: [([Vec3; 4], Vec3, [[f32; 2]; 4]); 6] = [
        // +Z front
        (
            [
                Vec3::new(min.x, min.y, max.z),
                Vec3::new(max.x, min.y, max.z),
                Vec3::new(max.x, max.y, max.z),
                Vec3::new(min.x, max.y, max.z),
            ],
            Vec3::Z,
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        // -Z back
        (
            [
                Vec3::new(max.x, min.y, min.z),
                Vec3::new(min.x, min.y, min.z),
                Vec3::new(min.x, max.y, min.z),
                Vec3::new(max.x, max.y, min.z),
            ],
            Vec3::NEG_Z,
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        // +X right
        (
            [
                Vec3::new(max.x, min.y, max.z),
                Vec3::new(max.x, min.y, min.z),
                Vec3::new(max.x, max.y, min.z),
                Vec3::new(max.x, max.y, max.z),
            ],
            Vec3::X,
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        // -X left
        (
            [
                Vec3::new(min.x, min.y, min.z),
                Vec3::new(min.x, min.y, max.z),
                Vec3::new(min.x, max.y, max.z),
                Vec3::new(min.x, max.y, min.z),
            ],
            Vec3::NEG_X,
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        // +Y top
        (
            [
                Vec3::new(min.x, max.y, max.z),
                Vec3::new(max.x, max.y, max.z),
                Vec3::new(max.x, max.y, min.z),
                Vec3::new(min.x, max.y, min.z),
            ],
            Vec3::Y,
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
        // -Y bottom
        (
            [
                Vec3::new(min.x, min.y, min.z),
                Vec3::new(max.x, min.y, min.z),
                Vec3::new(max.x, min.y, max.z),
                Vec3::new(min.x, min.y, max.z),
            ],
            Vec3::NEG_Y,
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        ),
    ];

    for (corners, local_n, uvs) in faces {
        let wn = (normal_mat * local_n).normalize_or(local_n).to_array();
        let verts: [EntityVertex; 4] = std::array::from_fn(|i| {
            let wp = model.transform_point3(corners[i]);
            EntityVertex {
                pos: wp.to_array(),
                normal: wn,
                color,
                uv: uvs[i],
                tex_mode,
                tex_id,
            }
        });
        out.extend_from_slice(&[verts[0], verts[1], verts[2], verts[0], verts[2], verts[3]]);
    }
}

/// Build and append 3D geometry for `minecraft:block_display` with quaternion interpolation
/// and world-light / `brightness_override` sampling.
pub(crate) fn append_block_display_mesh(
    out: &mut Vec<EntityVertex>,
    spec: &BlockDisplaySpec,
    camera_pos: Vec3,
) {
    let xform = spec
        .prev_transform
        .interpolate(&spec.target_transform, spec.interp_alpha);
    let model = billboard_model_matrix(
        spec.billboard,
        spec.world_pos,
        camera_pos,
        spec.yaw_deg,
        spec.pitch_deg,
        &xform,
    );
    let (sky, blk) = resolve_display_light(
        spec.brightness_override,
        spec.world_sky_light,
        spec.world_block_light,
    );
    let (base_mode, tex_id) = match spec.tex_id {
        Some(id) => (1u32, id),
        None => (0u32, 0u32),
    };
    let tex_mode = pack_light_mode(base_mode, sky, blk);
    // Vanilla BlockDisplay places the block in local `[0, 1]^3` before applying Transformation.
    push_transformed_box(
        out,
        model,
        Vec3::ZERO,
        Vec3::ONE,
        spec.color,
        tex_mode,
        tex_id,
    );
}

/// Build and append 3D geometry for `minecraft:item_display` with quaternion interpolation,
/// display context scaling, optional enchant glint, and world-light / `brightness_override` sampling.
pub(crate) fn append_item_display_mesh(
    out: &mut Vec<EntityVertex>,
    spec: &ItemDisplaySpec,
    camera_pos: Vec3,
) {
    let xform = spec
        .prev_transform
        .interpolate(&spec.target_transform, spec.interp_alpha);
    let ctx_scale = spec.display_context.scale_factor();
    let model = billboard_model_matrix(
        spec.billboard,
        spec.world_pos,
        camera_pos,
        spec.yaw_deg,
        spec.pitch_deg,
        &xform,
    ) * Mat4::from_scale(Vec3::splat(ctx_scale));
    let (sky, blk) = resolve_display_light(
        spec.brightness_override,
        spec.world_sky_light,
        spec.world_block_light,
    );
    let (base_mode, tex_id) = match spec.tex_id {
        Some(id) => (1u32, id),
        None => (0u32, 0u32),
    };
    let mut tex_mode = pack_light_mode(base_mode, sky, blk);
    if spec.enchanted {
        tex_mode |= 0x10;
    }
    let half = if spec.is_block_item {
        Vec3::splat(0.5)
    } else {
        Vec3::new(0.5, 0.5, 0.03125)
    };
    push_transformed_box(out, model, -half, half, spec.color, tex_mode, tex_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn billboard_constraints_orient_correctly() {
        let entity = Vec3::ZERO;
        let cam = Vec3::new(0.0, 5.0, 5.0);

        let (_, _, f_fixed) =
            compute_billboard_basis(BillboardConstraint::Fixed, entity, cam, 0.0, 0.0);
        assert!((f_fixed.z - 1.0).abs() < 1e-5 && f_fixed.y.abs() < 1e-5);

        let (_, _, f_vert) =
            compute_billboard_basis(BillboardConstraint::Vertical, entity, cam, 90.0, 30.0);
        assert!(f_vert.y.abs() < 1e-5 && f_vert.z > 0.99);

        let (_, _, f_horiz) =
            compute_billboard_basis(BillboardConstraint::Horizontal, entity, cam, 0.0, 0.0);
        assert!(f_horiz.y > 0.6 && f_horiz.z > 0.6);

        let (_, _, f_center) =
            compute_billboard_basis(BillboardConstraint::Center, entity, cam, 90.0, -45.0);
        let expected = (cam - entity).normalize();
        assert!(f_center.distance(expected) < 1e-5);
    }

    #[test]
    fn text_display_builds_wrapped_lines_background_and_see_through() {
        let spec = TextDisplaySpec {
            text: "Hello World Test Line".to_string(),
            line_width_mc: 45.0,
            background_argb: Some(0x8011_2233),
            see_through: true,
            shadow: true,
            billboard: BillboardConstraint::Center,
            ..Default::default()
        };
        let mesh = build_text_display_mesh(&spec, Vec3::new(0.0, 0.0, 4.0));
        assert!(
            mesh.line_count >= 2,
            "expected wrapping, got {}",
            mesh.line_count
        );
        assert_eq!(mesh.bg_vertices.len(), 6);
        assert!(mesh.bg_alpha > 0.49 && mesh.bg_alpha < 0.51);
        assert!(!mesh.text_vertices.is_empty());
        assert!(mesh.see_through);
    }

    #[test]
    fn display_transform_slerp_and_brightness_override_work() {
        let a = DisplayTransform::default();
        let b = DisplayTransform {
            translation: Vec3::new(2.0, 0.0, 0.0),
            scale: Vec3::splat(3.0),
            left_rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            right_rotation: Quat::IDENTITY,
        };
        let mid = a.interpolate(&b, 0.5);
        assert!((mid.translation.x - 1.0).abs() < 1e-5);
        assert!((mid.scale.x - 2.0).abs() < 1e-5);
        let (_, angle) = mid.left_rotation.to_axis_angle();
        assert!((angle - std::f32::consts::FRAC_PI_4).abs() < 1e-4);

        // Brightness override `(block=7 << 4) | (sky=12 << 20)` overrides world light
        assert_eq!(
            resolve_display_light(Some((12 << 20) | (7 << 4)), 2, 1),
            (12, 7)
        );
        assert_eq!(resolve_display_light(None, 11, 5), (11, 5));
        assert_eq!(resolve_display_light(Some(-1), 9, 4), (9, 4));

        let mut verts = Vec::new();
        let bspec = BlockDisplaySpec {
            world_pos: Vec3::new(10.0, 64.0, 0.0),
            prev_transform: a,
            target_transform: b,
            interp_alpha: 0.5,
            brightness_override: Some((14 << 20) | (6 << 4)),
            tex_id: Some(42),
            ..Default::default()
        };
        append_block_display_mesh(&mut verts, &bspec, Vec3::new(10.0, 64.0, 5.0));
        assert_eq!(verts.len(), 36);
        assert_eq!(verts[0].tex_id, 42);
        assert_eq!((verts[0].tex_mode >> 8) & 0x0F, 14);
        assert_eq!((verts[0].tex_mode >> 12) & 0x0F, 6);

        let mut iver = Vec::new();
        let ispec = ItemDisplaySpec {
            world_pos: Vec3::new(0.0, 64.0, 0.0),
            display_context: ItemDisplayTransform::Ground,
            world_sky_light: 10,
            world_block_light: 8,
            enchanted: true,
            ..Default::default()
        };
        append_item_display_mesh(&mut iver, &ispec, Vec3::new(0.0, 64.0, 4.0));
        assert_eq!(iver.len(), 36);
        assert_ne!(iver[0].tex_mode & 0x10, 0);
        assert_eq!((iver[0].tex_mode >> 8) & 0x0F, 10);
        assert_eq!((iver[0].tex_mode >> 12) & 0x0F, 8);
    }
}
