//! 3D-to-2D screen-space projected floating nametags above remote players & entities.
//!
//! Projects `(x, y + 2.18, z)` through the active `Camera::view_proj`, culls behind-camera
//! or out-of-range entities, hides sneaking players when occluded behind solid blocks, and
//! renders full `#RRGGBB` server rank prefixes via the W61 GPU Glyph Atlas.

use glam::{Mat4, Vec4};
use rc_proto::text_component::StyledTextSpan;

use crate::HudVertex;
use crate::font::{
    draw_styled_spans_centered, draw_text_centered, push_rect, styled_spans_width, text_width,
};
use crate::viewport::UiTheme;

#[derive(Clone, Debug)]
pub struct NametagEntry {
    pub world_pos: [f32; 3],
    pub label: String,
    pub spans: Vec<StyledTextSpan>,
    pub sneaking: bool,
    /// True when the line-of-sight from the camera to the entity's head is blocked by a solid block.
    pub occluded: bool,
}

/// Project & render floating nametags directly into `top_out` HUD vertices.
pub fn append_floating_nametags(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    view_proj: Mat4,
    cam_pos: [f32; 3],
    tags: &[NametagEntry],
    theme: UiTheme,
) {
    append_floating_nametags_with_distance(out, aspect, view_proj, cam_pos, tags, theme, 64.0);
}

/// 26.2 `minecraft:name_tag_distance`: configurable entity nametag visibility limit (`0..=512` blocks).
pub fn append_floating_nametags_with_distance(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    view_proj: Mat4,
    cam_pos: [f32; 3],
    tags: &[NametagEntry],
    theme: UiTheme,
    max_distance: f32,
) {
    if tags.is_empty() || max_distance <= 0.5 {
        return;
    }
    let max_dist_sq = max_distance.clamp(0.5, 512.0).powi(2);
    let safe_aspect = aspect.max(0.5);

    for tag in tags {
        if tag.label.is_empty() && tag.spans.is_empty() {
            continue;
        }
        // Vanilla Java: sneaking players' nametags are completely hidden behind solid blocks
        if tag.sneaking && tag.occluded {
            continue;
        }
        let dx = tag.world_pos[0] - cam_pos[0];
        let dy = tag.world_pos[1] - cam_pos[1];
        let dz = tag.world_pos[2] - cam_pos[2];
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq > max_dist_sq || dist_sq < 0.25 {
            continue;
        }
        let dist = dist_sq.sqrt();

        let y_off = if tag.sneaking { 1.88 } else { 2.18 };
        let clip = view_proj
            * Vec4::new(
                tag.world_pos[0],
                tag.world_pos[1] + y_off,
                tag.world_pos[2],
                1.0,
            );
        if clip.w <= 0.1 {
            continue;
        }
        let nx = clip.x / clip.w;
        let ny = clip.y / clip.w;
        // P2-F8-01: Relax screen-edge cull to 1.05/1.02 to prevent abrupt nametag pop-out at viewport margins.
        if nx.abs() > 1.05 || ny.abs() > 1.02 {
            continue;
        }

        // Subtle distance scaling clamped so far tags stay readable
        let scale = (0.0046 * (6.0 / dist.max(3.0)).clamp(0.68, 1.08)).clamp(0.0030, 0.0050);
        let pad_x = 0.012 / safe_aspect;
        let label_w = if !tag.spans.is_empty() {
            styled_spans_width(&tag.spans, scale, safe_aspect)
        } else {
            text_width(&tag.label, scale, safe_aspect)
        };
        let half_w = label_w * 0.5 + pad_x;
        let half_h = scale * 4.8 + 0.006;

        // Sneaking dims the nametag pill & text; behind-wall non-sneaking players also dim subtly like Vanilla
        let alpha_mult = if tag.sneaking {
            0.32
        } else if tag.occluded {
            0.42
        } else {
            1.0
        };
        let bg_col = match theme {
            // Java Edition: classic 25% black translucent nametag backdrop
            UiTheme::Java => [0.0, 0.0, 0.0, 0.28 * alpha_mult],
            // Bedrock Edition: higher-contrast dark slate gamertag pill
            UiTheme::Bedrock => [0.05, 0.07, 0.10, 0.48 * alpha_mult],
        };

        push_rect(
            out,
            nx - half_w,
            ny - half_h,
            nx + half_w,
            ny + half_h,
            bg_col,
        );
        if !tag.spans.is_empty() {
            draw_styled_spans_centered(
                out,
                &tag.spans,
                nx,
                ny,
                scale,
                safe_aspect,
                0.96 * alpha_mult,
            );
        } else {
            let txt_col = [0.96, 0.97, 1.0, 0.96 * alpha_mult];
            draw_text_centered(out, &tag.label, nx, ny, scale, safe_aspect, txt_col);
        }
    }
}
