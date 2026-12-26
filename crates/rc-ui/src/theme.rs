//! Dual UI Theme Engine — 1:1 Vanilla Minecraft Java Edition 26.3 + Bedrock OreUI:
//! - `UiTheme::Java`: Pixel-accurate Minecraft Java 26.3 GUI widgets:
//!   - Blurred-panorama 3-zone translucent overlays + 2px `header_separator` / `footer_separator`
//!   - Dithered stone `200×20` / `98×20` / `150×20` / `20×20` buttons with Vanilla blue hover + 1px white rim
//!   - Pure-black `#000000` `200×20` search box with `#FFFFFF` focused border & `_` cursor
//!   - `6px` vertical scrollbar (`#000000` track, `#C0C0C0` thumb with `#FFFFFF`/`#808080` bevel)
//!   - Notched-corner `#C6C6C6` 9-slice panels, `26×32` Creative category tabs, contiguous `18×18` `#8B8B8B`
//!     recessed slots, `#B88A8A` Destroy Item slot, and `182×22` hotbar with `24×24` 3D silver selector.
//! - `UiTheme::Bedrock`: Minecraft Bedrock / OreUI emerald primary CTA, flat slate cards, split menus.



pub use rc_hud::viewport::{
    ButtonStyle, GuiViewport, UiTheme, active_gui_viewport, is_high_contrast,
    set_active_gui_viewport, set_high_contrast, vanilla_gui_px,
};

use rc_hud::HudVertex;
use crate::font::{draw_text_fitted_centered, draw_text_fitted_left, push_rect};
use crate::{UiAction, UiHitbox};

/// Simple deterministic hash for authentic pixel-art stone/dirt dithering.
#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// Renders Minecraft Java 26.3's 2px horizontal separator (`header_separator` / `footer_separator`):
/// 1px crisp dark line + 1px subtle light highlight line.
pub fn push_mc_horizontal_separator(
    bg_out: &mut Vec<HudVertex>,
    y: f32,
    gui_px: f32,
    is_header: bool,
) {
    let py = gui_px;
    if is_header {
        // Dark line on bottom edge of header, subtle light highlight 1px above it
        push_rect(bg_out, -1.0, y, 1.0, y + py, [0.0, 0.0, 0.0, 0.88]);
        push_rect(
            bg_out,
            -1.0,
            y + py,
            1.0,
            y + 2.0 * py,
            [0.85, 0.85, 0.88, 0.16],
        );
    } else {
        // Dark line on top edge of footer, subtle light highlight 1px below it
        push_rect(bg_out, -1.0, y - py, 1.0, y, [0.0, 0.0, 0.0, 0.88]);
        push_rect(
            bg_out,
            -1.0,
            y - 2.0 * py,
            1.0,
            y - py,
            [0.85, 0.85, 0.88, 0.16],
        );
    }
}

/// Draw a theme-authentic button (default non-hovered wrapper).
#[allow(clippy::too_many_arguments)]
pub fn push_themed_button(
    theme: UiTheme,
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    label: &str,
    style: ButtonStyle,
    aspect: f32,
    action: UiAction,
) {
    push_themed_button_ex(
        theme, bg_out, top_out, hitboxes, x0, y0, x1, y1, label, style, aspect, false, action,
    );
}

/// Draw a theme-authentic button with explicit hover state:
/// - Java 26.3: `#6E6E6E`–`#7B7B7B` deterministic stone grain, `1px` `#000000` outer border,
///   `1px` `#B8B8B8` top/left highlight, `2px` `#4E4E4E` bottom/right shadow;
///   Hover overlays Vanilla blue-tinted stone highlight + crisp `1px` `#FFFFFF` border!
/// - Bedrock: OreUI flat button with 3D bottom lip.
#[allow(clippy::too_many_arguments)]
pub fn push_themed_button_ex(
    theme: UiTheme,
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    label: &str,
    style: ButtonStyle,
    aspect: f32,
    hovered: bool,
    action: UiAction,
) {
    let safe_aspect = aspect.max(0.5);
    // Derive exact 1 GUI pixel from standard 20px button height
    let py = ((y1 - y0) / 20.0).clamp(0.0035, 0.011);
    let px = py / safe_aspect;
    let max_text_w = ((x1 - x0) - 8.0 * px).max(0.02);

    match theme {
        UiTheme::Java => {
            let disabled = style == ButtonStyle::Disabled;
            let active_hover = hovered && !disabled;
            let hc = is_high_contrast();
            // 1. Crisp 1px outer border (#000000 normal, #FFFFFF hovered; High Contrast: cyan/yellow)
            let rim = if hc {
                if disabled {
                    [0.36, 0.36, 0.38, 0.98]
                } else if active_hover {
                    [1.0, 1.0, 0.0, 1.0]
                } else {
                    [0.0, 0.95, 1.0, 1.0]
                }
            } else if active_hover {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [0.0, 0.0, 0.0, 0.99]
            };
            push_rect(bg_out, x0, y0, x1, y1, rim);
            let ix0 = x0 + px;
            let iy0 = y0 + py;
            let ix1 = x1 - px;
            let iy1 = y1 - py;

            let (shadow_c, hi_c, face_c, grain_hi, grain_lo, grain_deep) = if disabled {
                // Authentic Vanilla disabled dark stone button (#2D2D2F)
                (
                    [0.145, 0.145, 0.155, 0.98],
                    [0.235, 0.235, 0.245, 0.98],
                    [0.180, 0.180, 0.190, 0.98],
                    [0.195, 0.195, 0.205, 0.40],
                    [0.165, 0.165, 0.175, 0.40],
                    [0.150, 0.150, 0.160, 0.35],
                )
            } else if active_hover {
                // Latest 1.20.2–26.4.1 Vanilla `button_highlighted.png`: neutral stone gray + crisp 1px white outline (no old blue tint!)
                (
                    [0.325, 0.325, 0.330, 0.99], // bottom/right shadow
                    [0.750, 0.750, 0.755, 0.99], // top/left highlight
                    [0.485, 0.485, 0.490, 0.99], // neutral stone face
                    [0.515, 0.515, 0.520, 0.55],
                    [0.455, 0.455, 0.460, 0.55],
                    [0.420, 0.420, 0.425, 0.42],
                )
            } else {
                // Authentic 26.3 stone button (#6E6E6E - #7B7B7B face, #B8B8B8 top/left, #4E4E4E bottom/right)
                (
                    [0.306, 0.306, 0.310, 0.99], // #4E4E4E
                    [0.722, 0.722, 0.725, 0.99], // #B8B8B8
                    [0.455, 0.455, 0.460, 0.99], // ~#747474 mid between #6E6E6E and #7B7B7B
                    [0.482, 0.482, 0.486, 0.55], // #7B7B7B
                    [0.431, 0.431, 0.435, 0.55], // #6E6E6E
                    [0.395, 0.395, 0.400, 0.42],
                )
            };

            // 2. Bottom & right 2px dark stone shadow (#4E4E4E)
            push_rect(bg_out, ix0, iy0, ix1, iy1, shadow_c);
            // 3. Top & left 1px bright highlight (#B8B8B8)
            push_rect(bg_out, ix0, iy0 + 2.0 * py, ix1 - 2.0 * px, iy1, hi_c);
            // 4. Main stone face (High Contrast: pure black #000000 body)
            let fx0 = ix0 + px;
            let fy0 = iy0 + 2.0 * py;
            let fx1 = ix1 - 2.0 * px;
            let fy1 = iy1 - py;
            if hc {
                push_rect(bg_out, ix0, iy0, ix1, iy1, [0.02, 0.02, 0.04, 0.98]);
            } else {
                push_rect(bg_out, fx0, fy0, fx1, fy1, face_c);
            }

            // 5. Deterministic pixel-noise stone grain across button face
            let cols = (((fx1 - fx0) / (3.0 * px)).round() as usize).clamp(2, 64);
            let rows = 5usize;
            let cw = (fx1 - fx0) / cols as f32;
            let ch = (fy1 - fy0) / rows as f32;
            for r in 0..rows {
                for c in 0..cols {
                    let h = hash_u32((r as u32) * 53 + (c as u32) * 19 + 7);
                    let col = match h % 5 {
                        0 => grain_hi,
                        1 => grain_lo,
                        2 => grain_deep,
                        _ => continue,
                    };
                    let gx0 = fx0 + c as f32 * cw;
                    let gy0 = fy0 + r as f32 * ch;
                    push_rect(bg_out, gx0, gy0, gx0 + cw, gy0 + ch, col);
                }
            }

            // 6. Centered white (or pale-yellow hovered) text with 1px #3F3F3F bottom-right shadow
            if !label.is_empty() {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5 + py * 0.35;
                let fh = ((y1 - y0) * 0.255).clamp(0.0046, 0.0074);
                let sh_x = px * 0.85;
                let sh_y = py * 0.85;
                let text_col = if disabled {
                    [0.627, 0.627, 0.627, 0.94]
                } else if active_hover {
                    [1.0, 1.0, 0.65, 1.0]
                } else {
                    [0.98, 0.98, 0.98, 1.0]
                };
                let shadow_txt = if disabled {
                    [0.12, 0.12, 0.12, 0.85]
                } else if active_hover {
                    [0.24, 0.24, 0.14, 0.98]
                } else {
                    [0.247, 0.247, 0.247, 0.98]
                };
                draw_text_fitted_centered(
                    top_out,
                    label,
                    cx + sh_x,
                    cy - sh_y,
                    max_text_w,
                    fh,
                    safe_aspect,
                    shadow_txt,
                );
                draw_text_fitted_centered(
                    top_out,
                    label,
                    cx,
                    cy,
                    max_text_w,
                    fh,
                    safe_aspect,
                    text_col,
                );
            }
        }
        UiTheme::Bedrock => {
            let (face, top_hi, lip, border, text_col) = match style {
                ButtonStyle::Primary => (
                    [0.235, 0.522, 0.153, 0.99],
                    [0.365, 0.675, 0.265, 0.99],
                    [0.114, 0.302, 0.075, 0.99],
                    [0.08, 0.16, 0.06, 0.98],
                    [1.0, 1.0, 1.0, 1.0],
                ),
                ButtonStyle::Danger => (
                    [0.64, 0.20, 0.20, 0.99],
                    [0.78, 0.34, 0.34, 0.99],
                    [0.36, 0.10, 0.10, 0.99],
                    [0.14, 0.05, 0.05, 0.98],
                    [1.0, 0.97, 0.97, 1.0],
                ),
                ButtonStyle::Disabled => (
                    [0.42, 0.43, 0.45, 0.86],
                    [0.50, 0.51, 0.53, 0.86],
                    [0.24, 0.25, 0.27, 0.90],
                    [0.14, 0.14, 0.15, 0.92],
                    [0.66, 0.67, 0.70, 0.90],
                ),
                ButtonStyle::Normal => (
                    [0.816, 0.820, 0.831, 0.98],
                    [0.945, 0.949, 0.957, 0.99],
                    [0.345, 0.349, 0.365, 0.99],
                    [0.118, 0.118, 0.122, 0.98],
                    [0.118, 0.118, 0.122, 1.0],
                ),
            };
            let lip_h = ((y1 - y0) * 0.14).max(0.008);
            let bcol = if hovered {
                [1.0, 1.0, 1.0, 0.98]
            } else {
                border
            };
            push_rect(bg_out, x0 - px, y0 - py, x1 + px, y1 + py, bcol);
            push_rect(bg_out, x0, y0, x1, y0 + lip_h, lip);
            push_rect(bg_out, x0, y0 + lip_h, x1, y1, face);
            push_rect(bg_out, x0, y1 - py * 1.4, x1, y1, top_hi);
            if !label.is_empty() {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + lip_h + y1) * 0.5;
                let fh = ((y1 - y0) * 0.26).clamp(0.0048, 0.0082);
                if style != ButtonStyle::Normal {
                    draw_text_fitted_centered(
                        top_out,
                        label,
                        cx + px,
                        cy - py,
                        max_text_w,
                        fh,
                        safe_aspect,
                        [0.06, 0.12, 0.05, 0.90],
                    );
                }
                draw_text_fitted_centered(
                    top_out,
                    label,
                    cx,
                    cy,
                    max_text_w,
                    fh,
                    safe_aspect,
                    text_col,
                );
            }
        }
    }

    if style != ButtonStyle::Disabled {
        hitboxes.push(UiHitbox {
            x0,
            y0,
            x1,
            y1,
            action,
        });
    }
}

/// Renders Minecraft Java 26.3's pure-black `#000000` `200×20` search input box
/// with `1px` `#FFFFFF` focused border and left-padded white `_` cursor.
#[allow(clippy::too_many_arguments)]
pub fn push_mc_search_box(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    query: &str,
    focused: bool,
    gui_px: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = gui_px / safe_aspect;
    let py = gui_px;

    let border = if focused {
        [1.0, 1.0, 1.0, 1.0]
    } else {
        [0.627, 0.627, 0.627, 0.98] // #A0A0A0
    };
    // 1px crisp outer border + pure black interior
    push_rect(bg_out, x0, y0, x1, y1, border);
    push_rect(
        bg_out,
        x0 + px,
        y0 + py,
        x1 - px,
        y1 - py,
        [0.0, 0.0, 0.0, 1.0],
    );

    let text_x = x0 + 5.0 * px;
    let text_cy = (y0 + y1) * 0.5 + 0.3 * py;
    let max_w = ((x1 - x0) - 10.0 * px).max(0.02);
    let fh = ((y1 - y0) * 0.255).clamp(0.0046, 0.0070);

    if query.is_empty() {
        // Draw crisp white `_` cursor vertically aligned with text baseline on left padding
        if focused {
            let cur_x0 = x0 + 6.0 * px;
            let cur_x1 = cur_x0 + 6.0 * px;
            let cur_y0 = y0 + 7.2 * py;
            let cur_y1 = cur_y0 + 1.5 * py;
            push_rect(
                top_out,
                cur_x0,
                cur_y0,
                cur_x1,
                cur_y1,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    } else {
        let display = if focused {
            format!("{query}_")
        } else {
            query.to_owned()
        };
        draw_text_fitted_left(
            top_out,
            &display,
            text_x,
            text_cy,
            max_w,
            fh,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
    }
}

/// Renders Minecraft Java 26.3's `6px` wide vertical scrollbar:
/// Pure black `#000000` track + `#C0C0C0` thumb with `1px` `#FFFFFF` top/left highlight
/// and `1px` `#808080` bottom/right shadow.
#[allow(clippy::too_many_arguments)]
pub fn push_mc_scrollbar(
    bg_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    y1: f32,
    thumb_top_frac: f32,
    thumb_len_frac: f32,
    gui_px: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = gui_px / safe_aspect;
    let py = gui_px;
    let x1 = x0 + 6.0 * px;

    // 1. Pure black 6px track
    push_rect(bg_out, x0, y0, x1, y1, [0.0, 0.0, 0.0, 0.98]);

    // 2. Thumb geometry
    let track_h = (y1 - y0).max(8.0 * py);
    let frac_h = thumb_len_frac.clamp(0.12, 1.0);
    let thumb_h = (track_h * frac_h).max(12.0 * py).min(track_h);
    let max_travel = (track_h - thumb_h).max(0.0);
    let ty1 = y1 - max_travel * thumb_top_frac.clamp(0.0, 1.0);
    let ty0 = ty1 - thumb_h;

    // 3. Bottom/right 1px shadow (#808080)
    push_rect(bg_out, x0, ty0, x1, ty1, [0.502, 0.502, 0.502, 1.0]);
    // 4. Top/left 1px highlight (#FFFFFF)
    push_rect(bg_out, x0, ty0 + py, x1 - px, ty1, [1.0, 1.0, 1.0, 1.0]);
    // 5. Inner light-grey body (#C0C0C0)
    push_rect(
        bg_out,
        x0 + px,
        ty0 + py,
        x1 - px,
        ty1 - py,
        [0.753, 0.753, 0.753, 1.0],
    );
}

/// Authentic 1:1 Vanilla Minecraft Java `#C6C6C6` 9-slice container panel
/// with true notched 2px rounded pixel corners, white top-left highlight, and `#555555` bottom-right shadow.
pub fn push_mc_panel_9slice(
    bg_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    gui_px: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = gui_px / safe_aspect;
    let py = gui_px;

    let hc = is_high_contrast();
    let black = if hc {
        [1.0, 1.0, 0.0, 0.99]
    } else {
        [0.0, 0.0, 0.0, 0.99]
    };
    let white = if hc {
        [0.0, 0.95, 1.0, 0.99]
    } else {
        [1.0, 1.0, 1.0, 0.99]
    };
    let shadow = if hc {
        [0.18, 0.22, 0.28, 0.99]
    } else {
        [0.333, 0.333, 0.333, 0.99]
    };
    let face = if hc {
        [0.05, 0.05, 0.07, 0.99]
    } else {
        [0.776, 0.776, 0.776, 0.99]
    };

    // Outer notched black silhouette (2px pixel-rounded corners)
    push_rect(bg_out, x0 + 2.0 * px, y0, x1 - 2.0 * px, y1, black);
    push_rect(bg_out, x0, y0 + 2.0 * py, x1, y1 - 2.0 * py, black);
    push_rect(bg_out, x0 + px, y0 + py, x1 - px, y1 - py, black);

    // Inner bevelled body (1px inset from black rim)
    let ix0 = x0 + px;
    let iy0 = y0 + py;
    let ix1 = x1 - px;
    let iy1 = y1 - py;
    // Bottom-right 2px shadow fill (#555555)
    push_rect(bg_out, ix0 + px, iy0, ix1 - px, iy1 - py, shadow);
    push_rect(bg_out, ix0, iy0 + py, ix1, iy1 - 2.0 * py, shadow);
    // Top-left 2px white highlight (#FFFFFF)
    push_rect(bg_out, ix0 + px, iy0 + 2.0 * py, ix1 - 2.0 * px, iy1, white);
    push_rect(bg_out, ix0, iy0 + 2.0 * py, ix1 - 2.0 * px, iy1 - py, white);
    // Inner face (#C6C6C6)
    push_rect(
        bg_out,
        ix0 + 2.0 * px,
        iy0 + 2.0 * py,
        ix1 - 2.0 * px,
        iy1 - 2.0 * py,
        face,
    );
    // Corner transition pixels (top-right and bottom-left bevel joins are #C6C6C6)
    push_rect(
        bg_out,
        ix1 - 3.0 * px,
        iy1 - 2.0 * py,
        ix1 - px,
        iy1 - py,
        face,
    );
    push_rect(
        bg_out,
        ix0 + px,
        iy0 + py,
        ix0 + 3.0 * px,
        iy0 + 2.0 * py,
        face,
    );
}

/// Authentic 1:1 Vanilla Minecraft Java `26×32` Creative Inventory Category Tab.
/// - `is_top == true`: tab protrudes upward from the top edge of the main panel.
/// - `is_top == false`: tab protrudes downward from the bottom edge of the main panel.
/// - `active == true`: `#C6C6C6` face seamlessly fuses into the main panel, covering its outer black rim!
#[allow(clippy::too_many_arguments)]
pub fn push_mc_creative_tab(
    bg_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    gui_px: f32,
    aspect: f32,
    is_top: bool,
    active: bool,
) {
    let safe_aspect = aspect.max(0.5);
    let px = gui_px / safe_aspect;
    let py = gui_px;

    let black = [0.0, 0.0, 0.0, 0.99];
    let (face, hi, sh) = if active {
        (
            [0.776, 0.776, 0.776, 0.99], // #C6C6C6 seamless match with panel!
            [1.0, 1.0, 1.0, 0.99],
            [0.333, 0.333, 0.333, 0.99],
        )
    } else {
        (
            [0.486, 0.486, 0.490, 0.99], // #7C7C7D recessed inactive tab (distinct from #C6C6C6 active)
            [0.615, 0.615, 0.620, 0.99],
            [0.235, 0.235, 0.240, 0.99],
        )
    };

    if is_top {
        // Notched top corners only; flat bottom connects to panel top
        push_rect(bg_out, x0 + 2.0 * px, y0, x1 - 2.0 * px, y1, black);
        push_rect(bg_out, x0, y0, x1, y1 - 2.0 * py, black);
        push_rect(bg_out, x0 + px, y0, x1 - px, y1 - py, black);

        let ix0 = x0 + px;
        let ix1 = x1 - px;
        let iy1 = y1 - py;
        let iy0 = if active { y0 - 3.0 * py } else { y0 };
        // Shadow right
        push_rect(bg_out, ix0, iy0, ix1, iy1 - py, sh);
        // Highlight top & left
        push_rect(bg_out, ix0 + px, iy0, ix1 - px, iy1, hi);
        push_rect(bg_out, ix0, iy0, ix1 - 2.0 * px, iy1 - py, hi);
        // Main face
        push_rect(
            bg_out,
            ix0 + 2.0 * px,
            iy0,
            ix1 - 2.0 * px,
            iy1 - 2.0 * py,
            face,
        );
        if active {
            // Seamlessly erase panel top border & highlight under active tab
            push_rect(
                bg_out,
                ix0 + 2.0 * px,
                y0 - 3.5 * py,
                ix1 - 2.0 * px,
                y0 + 2.0 * py,
                face,
            );
        }
    } else {
        // Notched bottom corners only; flat top connects to panel bottom
        push_rect(bg_out, x0 + 2.0 * px, y0, x1 - 2.0 * px, y1, black);
        push_rect(bg_out, x0, y0 + 2.0 * py, x1, y1, black);
        push_rect(bg_out, x0 + px, y0 + py, x1 - px, y1, black);

        let ix0 = x0 + px;
        let ix1 = x1 - px;
        let iy0 = y0 + py;
        let iy1 = if active { y1 + 3.5 * py } else { y1 };
        // Shadow bottom & right
        push_rect(bg_out, ix0 + px, iy0, ix1 - px, iy1, sh);
        push_rect(bg_out, ix0, iy0 + py, ix1, iy1, sh);
        // Highlight left
        push_rect(bg_out, ix0, iy0 + 2.0 * py, ix0 + 2.0 * px, iy1, hi);
        // Main face
        push_rect(
            bg_out,
            ix0 + 2.0 * px,
            iy0 + 2.0 * py,
            ix1 - 2.0 * px,
            iy1,
            face,
        );
        if active {
            // Seamlessly fuse with panel bottom edge (cover panel's black rim & #555555 bottom shadow!)
            push_rect(
                bg_out,
                ix0 + 2.0 * px,
                y1 - 2.0 * py,
                ix1 - 2.0 * px,
                y1 + 4.2 * py,
                face,
            );
            // Keep crisp black outer edges on left & right extending cleanly to panel rim
            push_rect(bg_out, x0, y1, x0 + px, y1 + py, black);
            push_rect(bg_out, x1 - px, y1, x1, y1 + py, black);
        }
    }
}

/// Authentic 1:1 Vanilla Minecraft Java contiguous 18×18 GUI-pixel recessed inventory slot.
/// Zero gap when tiled side-by-side (`x + 18*px`, `y - 18*py`).
pub fn push_mc_slot_18px(
    bg_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    gui_px: f32,
    aspect: f32,
    selected: bool,
) {
    let safe_aspect = aspect.max(0.5);
    let px = gui_px / safe_aspect;
    let py = gui_px;

    // 1. Bottom-right 1px white highlight (#FFFFFF)
    push_rect(bg_out, x0, y0, x1, y1, [1.0, 1.0, 1.0, 0.99]);
    // 2. Top-left 1px dark shadow (#373737)
    push_rect(
        bg_out,
        x0,
        y0 + py,
        x1 - px,
        y1,
        [0.216, 0.216, 0.216, 0.99],
    );
    // 3. Corner transition pixels (top-right & bottom-left are neutral #8B8B8B)
    push_rect(
        bg_out,
        x1 - px,
        y1 - py,
        x1,
        y1,
        [0.545, 0.545, 0.545, 0.99],
    );
    push_rect(
        bg_out,
        x0,
        y0,
        x0 + px,
        y0 + py,
        [0.545, 0.545, 0.545, 0.99],
    );
    // 4. Inner 16x16 slot face (#8B8B8B)
    push_rect(
        bg_out,
        x0 + px,
        y0 + py,
        x1 - px,
        y1 - py,
        [0.545, 0.545, 0.545, 0.99],
    );

    if selected {
        push_rect(
            bg_out,
            x0 + px,
            y1 - 2.0 * py,
            x1 - px,
            y1 - py,
            [1.0, 1.0, 1.0, 0.80],
        );
        push_rect(
            bg_out,
            x0 + px,
            y0 + py,
            x1 - px,
            y0 + 2.0 * py,
            [1.0, 1.0, 1.0, 0.80],
        );
        push_rect(
            bg_out,
            x0 + px,
            y0 + py,
            x0 + 2.0 * px,
            y1 - py,
            [1.0, 1.0, 1.0, 0.80],
        );
        push_rect(
            bg_out,
            x1 - 2.0 * px,
            y0 + py,
            x1 - px,
            y1 - py,
            [1.0, 1.0, 1.0, 0.80],
        );
    }
}

/// Creative Inventory pale-red (`#B88A8A`) Destroy Item recessed slot with crisp black `X`.
pub fn push_mc_destroy_slot_18px(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    gui_px: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = gui_px / safe_aspect;
    let py = gui_px;

    // 1px recessed bevel + pale red #B88A8A interior
    push_rect(bg_out, x0, y0, x1, y1, [1.0, 1.0, 1.0, 0.99]);
    push_rect(
        bg_out,
        x0,
        y0 + py,
        x1 - px,
        y1,
        [0.216, 0.216, 0.216, 0.99],
    );
    push_rect(
        bg_out,
        x1 - px,
        y1 - py,
        x1,
        y1,
        [0.722, 0.541, 0.541, 0.99],
    );
    push_rect(
        bg_out,
        x0,
        y0,
        x0 + px,
        y0 + py,
        [0.722, 0.541, 0.541, 0.99],
    );
    push_rect(
        bg_out,
        x0 + px,
        y0 + py,
        x1 - px,
        y1 - py,
        [0.722, 0.541, 0.541, 0.99],
    );

    let icon_h = 12.0 * py;
    let icon_w = 12.0 * px;
    crate::font::draw_destroy_x_icon(
        top_out,
        (x0 + x1) * 0.5 - icon_w * 0.5,
        (y0 + y1) * 0.5 - icon_h * 0.5,
        icon_h,
        safe_aspect,
    );
}

/// Authentic Minecraft recessed inventory slot (Java `#8B8B8B` or Bedrock dark slate).
pub fn push_mc_slot(
    bg_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    aspect: f32,
    is_java: bool,
    selected: bool,
) {
    let safe_aspect = aspect.max(0.5);
    if is_java {
        let gui_px = ((y1 - y0) / 18.0).max(0.0025);
        push_mc_slot_18px(bg_out, x0, y0, x1, y1, gui_px, safe_aspect, selected);
    } else {
        let px = 0.0034 / safe_aspect;
        let py = 0.0034;
        let border = if selected {
            [0.36, 0.88, 0.48, 1.0]
        } else {
            [0.30, 0.34, 0.42, 0.90]
        };
        let b = if selected { 1.8 } else { 1.0 };
        push_rect(
            bg_out,
            x0 - px * b,
            y0 - py * b,
            x1 + px * b,
            y1 + py * b,
            border,
        );
        push_rect(bg_out, x0, y0, x1, y1, [0.16, 0.18, 0.23, 0.96]);
    }
}

/// Authentic 1:1 Vanilla Minecraft Java 182×22 GUI-pixel contiguous Hotbar + 24×24 Selector Frame.
/// Returns `(bar_x0, bar_x1, bar_y0, bar_y1, slot_step_x, slot_h)` so HUD vitals & XP bar align flush!
pub fn push_mc_hotbar(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    selected_slot: usize,
) -> (f32, f32, f32, f32, f32, f32) {
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;

    let bar_w = 182.0 * px;
    let bar_h = 22.0 * py;
    let bar_x0 = -bar_w * 0.5;
    let bar_x1 = bar_w * 0.5;
    let bar_y0 = -1.0 + 1.0 * py;
    let bar_y1 = bar_y0 + bar_h;

    // 1. Authentic Vanilla translucent dark hotbar backdrop (world subtly visible through slots!)
    let slot_step = 20.0 * px;
    // Outer 1px dark rim
    push_rect(
        bg_out,
        bar_x0,
        bar_y1 - py,
        bar_x1,
        bar_y1,
        [0.05, 0.05, 0.06, 0.78],
    );
    push_rect(
        bg_out,
        bar_x0,
        bar_y0,
        bar_x1,
        bar_y0 + py,
        [0.05, 0.05, 0.06, 0.78],
    );
    push_rect(
        bg_out,
        bar_x0,
        bar_y0,
        bar_x0 + px,
        bar_y1,
        [0.05, 0.05, 0.06, 0.78],
    );
    push_rect(
        bg_out,
        bar_x1 - px,
        bar_y0,
        bar_x1,
        bar_y1,
        [0.05, 0.05, 0.06, 0.78],
    );
    // Inner subtle metallic bevel ring
    push_rect(
        bg_out,
        bar_x0 + px,
        bar_y1 - 2.0 * py,
        bar_x1 - px,
        bar_y1 - py,
        [0.56, 0.56, 0.58, 0.72],
    );
    push_rect(
        bg_out,
        bar_x0 + px,
        bar_y0 + py,
        bar_x1 - px,
        bar_y0 + 2.0 * py,
        [0.34, 0.34, 0.36, 0.74],
    );
    push_rect(
        bg_out,
        bar_x0 + px,
        bar_y0 + py,
        bar_x0 + 2.0 * px,
        bar_y1 - py,
        [0.50, 0.50, 0.52, 0.72],
    );
    push_rect(
        bg_out,
        bar_x1 - 2.0 * px,
        bar_y0 + py,
        bar_x1 - px,
        bar_y1 - py,
        [0.38, 0.38, 0.40, 0.74],
    );

    // 2. 9 contiguous 20x20 slots (translucent dark interior + thin 1px slot dividers)
    for i in 0..9 {
        let sx0 = bar_x0 + px + i as f32 * slot_step;
        let sx1 = sx0 + slot_step;
        let sy0 = bar_y0 + py;
        let sy1 = bar_y1 - py;
        push_rect(
            bg_out,
            sx0 + px,
            sy0 + py,
            sx1 - px,
            sy1 - py,
            [0.07, 0.07, 0.08, 0.46],
        );
        if i > 0 {
            push_rect(
                bg_out,
                sx0,
                sy0 + py,
                sx0 + px,
                sy1 - py,
                [0.44, 0.44, 0.46, 0.68],
            );
        }
    }

    // 3. Iconic 24×24 thick 3D silver-white metallic active slot selector protruding 1px outside hotbar
    let sel = selected_slot.min(8);
    let sel_x0 = bar_x0 - px + sel as f32 * slot_step;
    let sel_x1 = sel_x0 + 24.0 * px;
    let sel_y0 = bar_y0 - py;
    let sel_y1 = bar_y1 + py;

    let frame_outer = [0.04, 0.04, 0.05, 0.95];
    let frame_hi = [0.96, 0.96, 0.97, 0.99];
    let frame_mid = [0.78, 0.79, 0.81, 0.98];
    let frame_sh = [0.46, 0.47, 0.49, 0.98];

    // Top 4px border
    push_rect(
        top_out,
        sel_x0,
        sel_y1 - 4.0 * py,
        sel_x1,
        sel_y1,
        frame_outer,
    );
    push_rect(
        top_out,
        sel_x0 + px,
        sel_y1 - 3.0 * py,
        sel_x1 - px,
        sel_y1 - py,
        frame_mid,
    );
    push_rect(
        top_out,
        sel_x0 + px,
        sel_y1 - 2.0 * py,
        sel_x1 - px,
        sel_y1 - py,
        frame_hi,
    );
    // Bottom 4px border
    push_rect(
        top_out,
        sel_x0,
        sel_y0,
        sel_x1,
        sel_y0 + 4.0 * py,
        frame_outer,
    );
    push_rect(
        top_out,
        sel_x0 + px,
        sel_y0 + py,
        sel_x1 - px,
        sel_y0 + 3.0 * py,
        frame_mid,
    );
    push_rect(
        top_out,
        sel_x0 + px,
        sel_y0 + py,
        sel_x1 - px,
        sel_y0 + 2.0 * py,
        frame_sh,
    );
    // Left 4px border
    push_rect(
        top_out,
        sel_x0,
        sel_y0,
        sel_x0 + 4.0 * px,
        sel_y1,
        frame_outer,
    );
    push_rect(
        top_out,
        sel_x0 + px,
        sel_y0 + py,
        sel_x0 + 3.0 * px,
        sel_y1 - py,
        frame_mid,
    );
    push_rect(
        top_out,
        sel_x0 + px,
        sel_y0 + py,
        sel_x0 + 2.0 * px,
        sel_y1 - py,
        frame_hi,
    );
    // Right 4px border
    push_rect(
        top_out,
        sel_x1 - 4.0 * px,
        sel_y0,
        sel_x1,
        sel_y1,
        frame_outer,
    );
    push_rect(
        top_out,
        sel_x1 - 3.0 * px,
        sel_y0 + py,
        sel_x1 - px,
        sel_y1 - py,
        frame_mid,
    );
    push_rect(
        top_out,
        sel_x1 - 2.0 * px,
        sel_y0 + py,
        sel_x1 - px,
        sel_y1 - py,
        frame_sh,
    );

    (bar_x0, bar_x1, bar_y0, bar_y1, slot_step, 20.0 * py)
}

/// Authentic Vanilla Creative Inventory recessed `#8B8B8B` scrollbar track + `#C6C6C6` beveled knob.
pub fn push_mc_creative_scrollbar(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    y1: f32,
    scroll_frac: f32,
    gp: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = gp / safe_aspect;
    let py = gp;
    let w = 12.0 * px;
    let x1 = x0 + w;

    // Recessed #8B8B8B track (matches slot interior!)
    push_rect(out, x0, y0, x1, y1, [0.545, 0.545, 0.545, 1.0]);
    push_rect(out, x0, y1 - py, x1, y1, [0.216, 0.216, 0.216, 1.0]);
    push_rect(out, x0, y0, x0 + px, y1, [0.216, 0.216, 0.216, 1.0]);
    push_rect(out, x0, y0, x1, y0 + py, [1.0, 1.0, 1.0, 1.0]);
    push_rect(out, x1 - px, y0, x1, y1, [1.0, 1.0, 1.0, 1.0]);

    // Classic 12x15 beveled #C6C6C6 thumb with horizontal grip lines
    let thumb_h = (15.0 * py).min((y1 - y0) * 0.35);
    let track_span = ((y1 - y0) - 2.0 * py - thumb_h).max(0.0);
    let ty1 = (y1 - py) - track_span * scroll_frac.clamp(0.0, 1.0);
    let ty0 = ty1 - thumb_h;
    let tx0 = x0 + px;
    let tx1 = x1 - px;
    push_rect(out, tx0, ty0, tx1, ty1, [0.776, 0.776, 0.776, 1.0]);
    push_rect(out, tx0, ty1 - py, tx1, ty1, [1.0, 1.0, 1.0, 1.0]);
    push_rect(out, tx0, ty0, tx0 + px, ty1, [1.0, 1.0, 1.0, 1.0]);
    push_rect(out, tx0, ty0, tx1, ty0 + py, [0.333, 0.333, 0.333, 1.0]);
    push_rect(out, tx1 - px, ty0, tx1, ty1, [0.333, 0.333, 0.333, 1.0]);
    // 3 subtle grip lines
    for g in 0..3 {
        let gy = ty0 + (4.0 + g as f32 * 3.0) * py;
        push_rect(
            out,
            tx0 + 2.0 * px,
            gy,
            tx1 - 2.0 * px,
            gy + py,
            [0.46, 0.46, 0.46, 1.0],
        );
    }
}

/// Draw a themed modal panel frame (Java `#C6C6C6` 9-slice vs. Bedrock dark OreUI card).
pub fn push_themed_panel(
    theme: UiTheme,
    bg_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    match theme {
        UiTheme::Java => {
            push_mc_panel_9slice(bg_out, x0, y0, x1, y1, vanilla_gui_px(), safe_aspect);
        }
        UiTheme::Bedrock => {
            let px = 0.006 / safe_aspect;
            let py = 0.006;
            push_rect(
                bg_out,
                x0 - px,
                y0 - py,
                x1 + px,
                y1 + py,
                [0.06, 0.07, 0.09, 0.96],
            );
            push_rect(bg_out, x0, y0, x1, y1, [0.145, 0.153, 0.176, 0.97]);
            push_rect(
                bg_out,
                x0,
                y1 - py * 1.4,
                x1,
                y1,
                [0.235, 0.522, 0.153, 0.98],
            );
        }
    }
}

#[cfg(test)]
mod gui_viewport_tests {
    use super::*;

    #[test]
    fn auto_scale_computes_crisp_integer_factors_across_displays() {
        let fhd = GuiViewport::compute(1920, 1080, 0);
        assert_eq!(fhd.scale, 4);
        assert_eq!((fhd.gui_w, fhd.gui_h), (480.0, 270.0));

        let qhd = GuiViewport::compute(2560, 1440, 0);
        assert_eq!(qhd.scale, 6);
        assert!((qhd.gui_w - 2560.0 / 6.0).abs() < 0.01);

        let uhd = GuiViewport::compute(3840, 2160, 0);
        assert_eq!(uhd.scale, 6);
        assert_eq!((uhd.gui_w, uhd.gui_h), (640.0, 360.0));

        let retina = GuiViewport::compute(2880, 1800, 0);
        assert_eq!(retina.scale, 6);
        assert_eq!((retina.gui_w, retina.gui_h), (480.0, 300.0));

        // Explicit gui_scale 1..=4 honored when viewport fits >= 320x240
        for req in 1u8..=4 {
            let vp = GuiViewport::compute(1920, 1080, req);
            assert_eq!(vp.scale, req as u32);
        }
    }

    #[test]
    fn gui_ndc_and_physical_cursor_hit_test_are_pixel_exact() {
        let vp = GuiViewport::compute(2560, 1440, 3);
        assert_eq!(vp.scale, 3);
        let (x0, y1) = vp.gui_to_ndc(100.0, 50.0);
        let (x1, y0) = vp.gui_to_ndc(116.0, 66.0);
        let hb = crate::UiHitbox {
            x0,
            y0,
            x1,
            y1,
            action: crate::UiAction::Noop,
        };
        // Click physical center of that 16x16 logical slot: (108 * 3, 58 * 3)
        let (nx, ny) = vp.physical_to_ndc(108.0 * 3.0, 58.0 * 3.0);
        assert!(hb.contains(nx, ny));
        // 1 logical pixel outside must miss
        let (ox, oy) = vp.physical_to_ndc(98.0 * 3.0, 58.0 * 3.0);
        assert!(!hb.contains(ox, oy));
    }
}
