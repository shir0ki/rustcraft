//! Text measurement, wrapping, styled span rendering, and HUD 9x9 sprite icons.

use crate::HudVertex;

use super::atlas::atlas;

#[inline]
pub fn push_rect(out: &mut Vec<HudVertex>, x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 4]) {
    let vp = crate::viewport::active_gui_viewport();
    let (x0, y0) = (vp.snap_ndc_x(x0), vp.snap_ndc_y(y0));
    let (x1, y1) = (vp.snap_ndc_x(x1), vp.snap_ndc_y(y1));
    let v = |x, y| HudVertex {
        pos: [x, y],
        color,
        uv: [-1.0, -1.0],
    };
    out.extend_from_slice(&[
        v(x0, y0),
        v(x1, y0),
        v(x1, y1),
        v(x0, y0),
        v(x1, y1),
        v(x0, y1),
    ]);
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn push_glyph_quad(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    uv: [f32; 4],
    italic_shear: f32,
    color: [f32; 4],
) {
    let top_shift = italic_shear;
    let bot_shift = -italic_shear * 0.25;
    let bl = HudVertex {
        pos: [x0 + bot_shift, y0],
        color,
        uv: [uv[0], uv[3]],
    };
    let br = HudVertex {
        pos: [x1 + bot_shift, y0],
        color,
        uv: [uv[2], uv[3]],
    };
    let tr = HudVertex {
        pos: [x1 + top_shift, y1],
        color,
        uv: [uv[2], uv[1]],
    };
    let tl = HudVertex {
        pos: [x0 + top_shift, y1],
        color,
        uv: [uv[0], uv[1]],
    };
    out.extend_from_slice(&[bl, br, tr, bl, tr, tl]);
}

pub fn draw_icon_5x5(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    pattern: &[u8; 5],
    color: [f32; 4],
) {
    let px_h = size_y / 5.0;
    let px_w = px_h / aspect.max(0.5);
    let top_y = y0 + size_y;
    for (ry, bits) in pattern.iter().enumerate() {
        for rx in 0..5 {
            if (bits & (1 << (4 - rx))) != 0 {
                let cx0 = x0 + rx as f32 * px_w;
                let cy1 = top_y - ry as f32 * px_h;
                push_rect(out, cx0, cy1 - px_h, cx0 + px_w, cy1, color);
            }
        }
    }
}

/// Draws a 9x9 pixel-art icon from a 9-row string sprite map.
fn draw_sprite_9x9(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    rows: [&str; 9],
    palette: impl Fn(u8) -> Option<[f32; 4]>,
) {
    let px_h = size_y / 9.0;
    let px_w = px_h / aspect.max(0.5);
    let top_y = y0 + size_y;
    for (ry, row) in rows.iter().enumerate() {
        for (rx, &b) in row.as_bytes().iter().take(9).enumerate() {
            if let Some(col) = palette(b) {
                let cx0 = x0 + rx as f32 * px_w;
                let cy1 = top_y - ry as f32 * px_h;
                push_rect(out, cx0, cy1 - px_h, cx0 + px_w, cy1, col);
            }
        }
    }
}

/// Authentic 9x9 Minecraft Java Heart icon (`state`: `2` = full, `1` = half, `0` = empty).
pub fn draw_heart_9x9(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    state: i32,
) {
    draw_heart_9x9_tinted(out, x0, y0, size_y, aspect, state, [1.0, 1.0, 1.0]);
}

pub fn draw_heart_9x9_tinted(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    state: i32,
    tint: [f32; 3],
) {
    const SPRITE: [&str; 9] = [
        ".##...##.",
        "#FF#.#FF#",
        "#FHFF#FF#",
        "#FFFFFFS#",
        "#FFFFFFS#",
        ".#FFFFS#.",
        "..#FFS#..",
        "...#S#...",
        "....#....",
    ];
    let px_h = size_y / 9.0;
    let px_w = px_h / aspect.max(0.5);
    let top_y = y0 + size_y;
    for (ry, row) in SPRITE.iter().enumerate() {
        for (rx, &b) in row.as_bytes().iter().take(9).enumerate() {
            let filled = state >= 2 || (state == 1 && rx < 5);
            let col = match b {
                b'#' => Some([0.0, 0.0, 0.0, 0.98]),
                b'H' => Some(if filled {
                    if tint[2] > 0.9 && tint[0] < 0.6 {
                        [0.82, 0.97, 1.0, 1.0]
                    } else if tint[1] > 0.7 && tint[0] < 0.7 {
                        [0.80, 0.96, 0.55, 1.0]
                    } else {
                        [1.0, 0.82, 0.82, 1.0]
                    }
                } else {
                    [0.24, 0.24, 0.24, 0.92]
                }),
                b'F' => Some(if filled {
                    if tint[2] > 0.9 && tint[0] < 0.6 {
                        [0.35, 0.84, 1.0, 1.0]
                    } else if tint[1] > 0.7 && tint[0] < 0.7 {
                        [0.56, 0.82, 0.22, 1.0]
                    } else {
                        [1.0, 0.075, 0.075, 1.0]
                    }
                } else {
                    [0.18, 0.18, 0.18, 0.92]
                }),
                b'S' => Some(if filled {
                    if tint[2] > 0.9 && tint[0] < 0.6 {
                        [0.16, 0.52, 0.78, 1.0]
                    } else if tint[1] > 0.7 && tint[0] < 0.7 {
                        [0.34, 0.54, 0.12, 1.0]
                    } else {
                        [0.74, 0.0, 0.0, 1.0]
                    }
                } else {
                    [0.14, 0.14, 0.14, 0.92]
                }),
                _ => None,
            };
            if let Some(c) = col {
                let cx0 = x0 + rx as f32 * px_w;
                let cy1 = top_y - ry as f32 * px_h;
                push_rect(out, cx0, cy1 - px_h, cx0 + px_w, cy1, c);
            }
        }
    }
}

/// Authentic 9x9 Minecraft Java Armor icon (`state`: `2` = full, `1` = half, `0` = empty).
pub fn draw_armor_9x9(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    state: i32,
) {
    const SPRITE: [&str; 9] = [
        ".##...##.",
        "#HH###FF#",
        "#HFFFFFS#",
        "#FFFFFFS#",
        "#FFFFFFS#",
        ".#FFFFS#.",
        ".#FFFFS#.",
        "..#FFS#..",
        "...###...",
    ];
    let px_h = size_y / 9.0;
    let px_w = px_h / aspect.max(0.5);
    let top_y = y0 + size_y;
    for (ry, row) in SPRITE.iter().enumerate() {
        for (rx, &b) in row.as_bytes().iter().take(9).enumerate() {
            let filled = state >= 2 || (state == 1 && rx < 5);
            let col = match b {
                b'#' => Some([0.0, 0.0, 0.0, 0.98]),
                b'H' => Some(if filled {
                    [0.95, 0.97, 1.0, 1.0]
                } else {
                    [0.26, 0.26, 0.28, 0.92]
                }),
                b'F' => Some(if filled {
                    [0.76, 0.80, 0.86, 1.0]
                } else {
                    [0.20, 0.20, 0.22, 0.92]
                }),
                b'S' => Some(if filled {
                    [0.52, 0.56, 0.63, 1.0]
                } else {
                    [0.15, 0.15, 0.17, 0.92]
                }),
                _ => None,
            };
            if let Some(c) = col {
                let cx0 = x0 + rx as f32 * px_w;
                let cy1 = top_y - ry as f32 * px_h;
                push_rect(out, cx0, cy1 - px_h, cx0 + px_w, cy1, c);
            }
        }
    }
}

/// Authentic 9x9 Minecraft Java Hunger Drumstick icon (`state`: `2` = full, `1` = half, `0` = empty).
pub fn draw_hunger_9x9(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    state: i32,
) {
    const SPRITE: [&str; 9] = [
        "..####...",
        ".#HHFF#..",
        "#HFFFFS#.",
        "#FFFFFS#.",
        ".#FFFS##.",
        "..####BB#",
        ".....#BB#",
        "......##.",
        ".........",
    ];
    let px_h = size_y / 9.0;
    let px_w = px_h / aspect.max(0.5);
    let top_y = y0 + size_y;
    for (ry, row) in SPRITE.iter().enumerate() {
        for (rx, &b) in row.as_bytes().iter().take(9).enumerate() {
            let filled = state >= 2 || (state == 1 && rx >= 4);
            let col = match b {
                b'#' => Some([0.0, 0.0, 0.0, 0.98]),
                b'H' => Some(if filled {
                    [0.96, 0.66, 0.34, 1.0]
                } else {
                    [0.26, 0.22, 0.20, 0.92]
                }),
                b'F' => Some(if filled {
                    [0.76, 0.42, 0.16, 1.0]
                } else {
                    [0.20, 0.17, 0.15, 0.92]
                }),
                b'S' => Some(if filled {
                    [0.52, 0.24, 0.09, 1.0]
                } else {
                    [0.15, 0.13, 0.12, 0.92]
                }),
                b'B' => Some(if filled {
                    [0.94, 0.90, 0.80, 1.0]
                } else {
                    [0.28, 0.26, 0.24, 0.92]
                }),
                _ => None,
            };
            if let Some(c) = col {
                let cx0 = x0 + rx as f32 * px_w;
                let cy1 = top_y - ry as f32 * px_h;
                push_rect(out, cx0, cy1 - px_h, cx0 + px_w, cy1, c);
            }
        }
    }
}

/// Authentic 9x9 Minecraft Java Air Bubble icon.
pub fn draw_bubble_9x9(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32) {
    const SPRITE: [&str; 9] = [
        "..#####..",
        ".#HFFFF#.",
        "#HHFFFFF#",
        "#HFFFFFF#",
        "#FFFFFFS#",
        "#FFFFFSS#",
        ".#FFFSS#.",
        "..#####..",
        ".........",
    ];
    draw_sprite_9x9(out, x0, y0, size_y, aspect, SPRITE, |b| match b {
        b'#' => Some([0.08, 0.34, 0.68, 0.96]),
        b'H' => Some([0.92, 0.98, 1.0, 1.0]),
        b'F' => Some([0.28, 0.74, 0.98, 0.95]),
        b'S' => Some([0.16, 0.52, 0.88, 0.95]),
        _ => None,
    });
}

/// Measures the exact NDC width of any UTF-8 string using true glyph pixel widths
/// (proportional `i`/`l`/`.` kerning, CJK metrics, `§l` bold `+1px`, stripping `§` / `§#RRGGBB`).
pub fn text_width(text: &str, pixel_h: f32, aspect: f32) -> f32 {
    let pixel_w = pixel_h / aspect.max(0.5);
    let Ok(mut st) = atlas().lock() else {
        return 0.0;
    };
    let mut total_mc = 0.0f32;
    let mut bold = false;
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        if ch == '§' {
            if let Some(code) = it.next() {
                if code == '#' {
                    for _ in 0..6 {
                        let _ = it.next();
                    }
                    bold = false;
                } else {
                    match code.to_ascii_lowercase() {
                        'l' => bold = true,
                        'r' | '0'..='9' | 'a'..='f' => bold = false,
                        _ => {}
                    }
                }
                continue;
            }
        }
        let g = st.get_or_insert(ch);
        total_mc += g.advance + if bold && g.quad_w > 0.0 { 1.0 } else { 0.0 };
    }
    if total_mc > 0.0 {
        (total_mc - 1.0).max(0.0) * pixel_w
    } else {
        0.0
    }
}

/// Wrap styled text span lines to fit within `max_w` NDC width using a single font-atlas lock
/// and zero per-character heap allocations, preserving span colors and formatting flags.
pub fn wrap_styled_spans_lines(
    lines: &[Vec<rc_proto::text_component::StyledTextSpan>],
    max_w: f32,
    pixel_h: f32,
    aspect: f32,
) -> Vec<Vec<rc_proto::text_component::StyledTextSpan>> {
    let pixel_w = pixel_h / aspect.max(0.5);
    let Ok(mut st) = atlas().lock() else {
        return lines.to_vec();
    };
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        if line.is_empty() {
            out.push(Vec::new());
            continue;
        }
        let mut total_mc = 0.0f32;
        for span in line {
            for ch in span.text.chars() {
                if ch == '\n' {
                    continue;
                }
                let g = st.get_or_insert(ch);
                total_mc += g.advance + if span.bold { 1.0 } else { 0.0 };
            }
        }
        let full_w = if total_mc > 0.0 {
            (total_mc - 1.0).max(0.0) * pixel_w
        } else {
            0.0
        };
        if full_w <= max_w {
            out.push(line.clone());
            continue;
        }
        let mut cur_line: Vec<rc_proto::text_component::StyledTextSpan> = Vec::new();
        let mut cur_mc = 0.0f32;
        for span in line {
            let mut chunk = String::new();
            for ch in span.text.chars() {
                let ch_mc = if ch == '\n' {
                    0.0
                } else {
                    let g = st.get_or_insert(ch);
                    g.advance + if span.bold { 1.0 } else { 0.0 }
                };
                let next_w = ((cur_mc + ch_mc) - 1.0).max(0.0) * pixel_w;
                if next_w > max_w && (!cur_line.is_empty() || !chunk.is_empty()) {
                    if !chunk.is_empty() {
                        let mut seg = span.clone();
                        seg.text = std::mem::take(&mut chunk);
                        cur_line.push(seg);
                    }
                    out.push(std::mem::take(&mut cur_line));
                    cur_mc = 0.0;
                    if ch == ' ' {
                        continue;
                    }
                }
                chunk.push(ch);
                cur_mc += ch_mc;
            }
            if !chunk.is_empty() {
                let mut seg = span.clone();
                seg.text = chunk;
                cur_line.push(seg);
            }
        }
        if !cur_line.is_empty() {
            out.push(cur_line);
        }
    }
    out
}

pub fn draw_text_centered(
    out: &mut Vec<HudVertex>,
    text: &str,
    cx: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    color: [f32; 4],
) {
    let w = text_width(text, pixel_h, aspect);
    draw_text_left(out, text, cx - w * 0.5, cy, pixel_h, aspect, color);
}

/// Draws centered text automatically scaled down so its width NEVER exceeds `max_w`.
#[allow(clippy::too_many_arguments)]
pub fn draw_text_fitted_centered(
    out: &mut Vec<HudVertex>,
    text: &str,
    cx: f32,
    cy: f32,
    max_w: f32,
    pixel_h: f32,
    aspect: f32,
    color: [f32; 4],
) {
    let w = text_width(text, pixel_h, aspect);
    let eff_h = if w > max_w && w > 1e-5 {
        pixel_h * (max_w / w)
    } else {
        pixel_h
    };
    draw_text_centered(out, text, cx, cy, eff_h, aspect, color);
}

/// Draws left-aligned text automatically scaled down so its width NEVER exceeds `max_w`.
#[allow(clippy::too_many_arguments)]
pub fn draw_text_fitted_left(
    out: &mut Vec<HudVertex>,
    text: &str,
    x: f32,
    cy: f32,
    max_w: f32,
    pixel_h: f32,
    aspect: f32,
    color: [f32; 4],
) {
    let w = text_width(text, pixel_h, aspect);
    let eff_h = if w > max_w && w > 1e-5 {
        pixel_h * (max_w / w)
    } else {
        pixel_h
    };
    draw_text_left(out, text, x, cy, eff_h, aspect, color);
}

pub fn draw_text_right(
    out: &mut Vec<HudVertex>,
    text: &str,
    rx: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    color: [f32; 4],
) {
    let w = text_width(text, pixel_h, aspect);
    draw_text_left(out, text, rx - w, cy, pixel_h, aspect, color);
}

pub fn draw_text_left(
    out: &mut Vec<HudVertex>,
    text: &str,
    x: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    color: [f32; 4],
) {
    // Suppress automatic drop shadow on already-dark ink (e.g. `#404040` inventory titles or manual shadow passes).
    let luma = 0.299 * color[0] + 0.587 * color[1] + 0.114 * color[2];
    draw_text_left_internal(out, text, x, cy, pixel_h, aspect, color, luma >= 0.28);
}

#[allow(clippy::too_many_arguments)]
fn draw_text_left_internal(
    out: &mut Vec<HudVertex>,
    text: &str,
    mut x: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    color: [f32; 4],
    drop_shadow: bool,
) {
    if text.is_empty() {
        return;
    }
    let pixel_w = pixel_h / aspect.max(0.5);
    let Ok(mut st) = atlas().lock() else {
        return;
    };

    let mut cur_color = color;
    let mut bold = false;
    let mut italic = false;
    let mut underline = false;
    let mut strikethrough = false;
    let mut obfuscated = false;

    let mut char_idx = 0usize;
    let mut it = text.chars().peekable();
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
                    if let Some(rgb) = parse_hex_color(&hex, color[3]) {
                        cur_color = rgb;
                        bold = false;
                        italic = false;
                        underline = false;
                        strikethrough = false;
                        obfuscated = false;
                    }
                } else {
                    match code.to_ascii_lowercase() {
                        'k' => obfuscated = true,
                        'l' => bold = true,
                        'm' => strikethrough = true,
                        'n' => underline = true,
                        'o' => italic = true,
                        'r' => {
                            cur_color = color;
                            bold = false;
                            italic = false;
                            underline = false;
                            strikethrough = false;
                            obfuscated = false;
                        }
                        _ => {
                            if let Some(col) =
                                rc_proto::text_component::mc_color_from_code(code, color[3])
                            {
                                cur_color = col;
                                bold = false;
                                italic = false;
                                underline = false;
                                strikethrough = false;
                                obfuscated = false;
                            }
                        }
                    }
                }
                continue;
            }
        }

        let base_glyph = st.get_or_insert(ch);
        let draw_glyph = if obfuscated {
            let scrambled = st.pick_obfuscated(ch, base_glyph.advance, char_idx);
            st.get_or_insert(scrambled)
        } else {
            base_glyph
        };
        char_idx += 1;

        let adv_mc = base_glyph.advance
            + if bold && base_glyph.quad_w > 0.0 {
                1.0
            } else {
                0.0
            };
        let adv_ndc = adv_mc * pixel_w;
        let shadow_col = [
            cur_color[0] * 0.25,
            cur_color[1] * 0.25,
            cur_color[2] * 0.25,
            cur_color[3],
        ];
        let italic_shear = if italic { pixel_w } else { 0.0 };
        let bold_dx = 0.5 * pixel_w;

        if draw_glyph.quad_w > 0.0 && draw_glyph.quad_h > 0.0 && draw_glyph.uv[0] >= 0.0 {
            let gx0 = x + draw_glyph.offset_x * pixel_w;
            let gx1 = gx0 + draw_glyph.quad_w * pixel_w;
            let gy0 = cy + draw_glyph.offset_y_bot * pixel_h;
            let gy1 = gy0 + draw_glyph.quad_h * pixel_h;

            // 1px bottom-right 0.25x dark drop shadow (1:1 Vanilla Minecraft)
            if drop_shadow {
                push_glyph_quad(
                    out,
                    gx0 + pixel_w,
                    gy0 - pixel_h,
                    gx1 + pixel_w,
                    gy1 - pixel_h,
                    draw_glyph.uv,
                    italic_shear,
                    shadow_col,
                );
                if bold {
                    push_glyph_quad(
                        out,
                        gx0 + pixel_w + bold_dx,
                        gy0 - pixel_h,
                        gx1 + pixel_w + bold_dx,
                        gy1 - pixel_h,
                        draw_glyph.uv,
                        italic_shear,
                        shadow_col,
                    );
                }
            }

            // Foreground glyph quad (+0.5px overstrike when Bold)
            push_glyph_quad(
                out,
                gx0,
                gy0,
                gx1,
                gy1,
                draw_glyph.uv,
                italic_shear,
                cur_color,
            );
            if bold {
                push_glyph_quad(
                    out,
                    gx0 + bold_dx,
                    gy0,
                    gx1 + bold_dx,
                    gy1,
                    draw_glyph.uv,
                    italic_shear,
                    cur_color,
                );
            }
        }

        // Strikethrough (`§m`) — 1px horizontal bar across vertical center (skip negative-space glyphs)
        if strikethrough && adv_ndc > 0.0 {
            let sy0 = cy - 0.5 * pixel_h;
            let sy1 = sy0 + pixel_h;
            if drop_shadow {
                push_rect(
                    out,
                    x + pixel_w,
                    sy0 - pixel_h,
                    x + adv_ndc + pixel_w,
                    sy1 - pixel_h,
                    shadow_col,
                );
            }
            push_rect(out, x, sy0, x + adv_ndc, sy1, cur_color);
        }

        // Underline (`§n`) — 1px horizontal bar just below baseline (skip negative-space glyphs)
        if underline && adv_ndc > 0.0 {
            let uy1 = cy - 3.6 * pixel_h;
            let uy0 = uy1 - pixel_h;
            if drop_shadow {
                push_rect(
                    out,
                    x + pixel_w,
                    uy0 - pixel_h,
                    x + adv_ndc + pixel_w,
                    uy1 - pixel_h,
                    shadow_col,
                );
            }
            push_rect(out, x, uy0, x + adv_ndc, uy1, cur_color);
        }

        x += adv_ndc;
    }
}

/// Canonical glyph quad metrics in Minecraft 8px-tall font units for 3D text display entities.
#[derive(Copy, Clone, Debug)]
pub struct GlyphQuadMetrics {
    pub uv: [f32; 4],
    pub offset_x: f32,
    pub offset_y_bot: f32,
    pub quad_w: f32,
    pub quad_h: f32,
    pub advance: f32,
}

/// Looks up (or rasterizes on demand) a character's GPU Glyph Atlas UV rect and MC-pixel metrics.
pub fn lookup_glyph_quad(ch: char) -> GlyphQuadMetrics {
    let Ok(mut st) = atlas().lock() else {
        return GlyphQuadMetrics {
            uv: [-1.0, -1.0, -1.0, -1.0],
            offset_x: 0.0,
            offset_y_bot: 0.0,
            quad_w: 0.0,
            quad_h: 0.0,
            advance: if ch.is_whitespace() { 4.0 } else { 6.0 },
        };
    };
    let g = st.get_or_insert(ch);
    GlyphQuadMetrics {
        uv: g.uv,
        offset_x: g.offset_x,
        offset_y_bot: g.offset_y_bot,
        quad_w: g.quad_w,
        quad_h: g.quad_h,
        advance: g.advance,
    }
}

/// Measures a single line's width in canonical Minecraft pixels (strips `§` / `§#RRGGBB`, adds `+1px` for bold).
pub fn measure_line_width_mc(text: &str) -> f32 {
    let Ok(mut st) = atlas().lock() else {
        return 0.0;
    };
    let mut total_mc = 0.0f32;
    let mut bold = false;
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        if ch == '\n' {
            continue;
        }
        if ch == '§' {
            if let Some(code) = it.next() {
                if code == '#' {
                    for _ in 0..6 {
                        let _ = it.next();
                    }
                    bold = false;
                } else {
                    match code.to_ascii_lowercase() {
                        'l' => bold = true,
                        'r' | '0'..='9' | 'a'..='f' => bold = false,
                        _ => {}
                    }
                }
                continue;
            }
        }
        let g = st.get_or_insert(ch);
        total_mc += g.advance + if bold { 1.0 } else { 0.0 };
    }
    if total_mc > 0.0 {
        (total_mc - 1.0).max(0.0)
    } else {
        0.0
    }
}

/// Wraps UTF-8 text (preserving explicit `\n` breaks and `§` / `§#RRGGBB` formatting across lines)
/// so no emitted line exceeds `max_width_mc` canonical Minecraft pixels.
pub fn wrap_text_lines_mc(text: &str, max_width_mc: f32) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let limit = max_width_mc.max(8.0);
    let mut lines: Vec<String> = Vec::new();
    let mut active_prefix = String::new();
    let mut bold = false;

    for raw_line in text.split('\n') {
        let mut cur = active_prefix.clone();
        let mut cur_w = 0.0f32;
        let mut last_space_byte: Option<usize> = None;
        let mut last_space_w = 0.0f32;
        let mut has_visible = false;

        let mut it = raw_line.chars().peekable();
        while let Some(ch) = it.next() {
            if ch == '§' {
                if let Some(code) = it.next() {
                    cur.push('§');
                    cur.push(code);
                    if code == '#' {
                        let mut hex = String::with_capacity(6);
                        for _ in 0..6 {
                            if let Some(h) = it.next() {
                                cur.push(h);
                                hex.push(h);
                            }
                        }
                        bold = false;
                        active_prefix.clear();
                        active_prefix.push_str("§#");
                        active_prefix.push_str(&hex);
                    } else {
                        let lc = code.to_ascii_lowercase();
                        match lc {
                            'l' => {
                                bold = true;
                                if !active_prefix.contains("§l") {
                                    active_prefix.push_str("§l");
                                }
                            }
                            'o' | 'n' | 'm' | 'k' => {
                                let tag = ['§', lc];
                                let tag_s: String = tag.iter().collect();
                                if !active_prefix.contains(&tag_s) {
                                    active_prefix.push_str(&tag_s);
                                }
                            }
                            'r' => {
                                bold = false;
                                active_prefix.clear();
                            }
                            '0'..='9' | 'a'..='f' => {
                                bold = false;
                                active_prefix.clear();
                                active_prefix.push('§');
                                active_prefix.push(code);
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
            }

            let adv = glyph_advance_mc(ch, bold);
            let next_w = if has_visible {
                cur_w + adv
            } else {
                (adv - 1.0).max(0.0)
            };

            if ch == ' ' {
                last_space_byte = Some(cur.len());
                last_space_w = cur_w;
            }

            if has_visible && next_w > limit {
                if let Some(sp_idx) = last_space_byte.take() {
                    let head = cur[..sp_idx].to_string();
                    let tail = cur[sp_idx..].trim_start_matches(' ').to_string();
                    lines.push(head);
                    cur = format!("{}{}", active_prefix, tail);
                    cur_w = (cur_w - last_space_w).max(0.0);
                    has_visible = !tail.is_empty();
                } else {
                    lines.push(std::mem::take(&mut cur));
                    cur = active_prefix.clone();
                    cur_w = 0.0;
                    has_visible = false;
                }
                if ch == ' ' {
                    continue;
                }
            }

            cur.push(ch);
            cur_w = if has_visible { cur_w + adv } else { adv };
            has_visible = true;
        }
        lines.push(cur);
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Returns the canonical Minecraft pixel advance width of a single character (`+1.0` if bold)
/// using the live W61 1024x1024 GPU Glyph Atlas metrics.
pub fn glyph_advance_mc(ch: char, bold: bool) -> f32 {
    let Ok(mut st) = atlas().lock() else {
        return if bold { 7.0 } else { 6.0 };
    };
    let g = st.get_or_insert(ch);
    g.advance + if bold { 1.0 } else { 0.0 }
}

/// Measures the exact NDC width of structured `StyledTextSpan`s using W61 GPU Glyph Atlas metrics.
pub fn styled_spans_width(
    spans: &[rc_proto::text_component::StyledTextSpan],
    pixel_h: f32,
    aspect: f32,
) -> f32 {
    let pixel_w = pixel_h / aspect.max(0.5);
    let Ok(mut st) = atlas().lock() else {
        return 0.0;
    };
    let mut total_mc = 0.0f32;
    for span in spans {
        for ch in span.text.chars() {
            if ch == '\n' {
                continue;
            }
            let g = st.get_or_insert(ch);
            total_mc += g.advance + if span.bold { 1.0 } else { 0.0 };
        }
    }
    if total_mc > 0.0 {
        (total_mc - 1.0).max(0.0) * pixel_w
    } else {
        0.0
    }
}

/// Wraps structured `StyledTextSpan`s to fit inside `max_w_ndc` using real GPU glyph pixel widths.
pub fn wrap_styled_spans_ndc(
    spans: &[rc_proto::text_component::StyledTextSpan],
    max_w_ndc: f32,
    pixel_h: f32,
    aspect: f32,
) -> Vec<Vec<rc_proto::text_component::StyledTextSpan>> {
    let pixel_w = (pixel_h / aspect.max(0.5)).max(1e-6);
    let max_mc = (max_w_ndc / pixel_w).max(8.0);
    rc_proto::text_component::wrap_styled_spans(spans, max_mc, glyph_advance_mc)
}

/// Renders structured `StyledTextSpan`s directly via the W61 1024x1024 GPU Glyph Atlas,
/// preserving `#RRGGBB` truecolor, `shadow_color` overrides, bold (`+0.5px`), italic shear,
/// underline, strikethrough, and 20 Hz width-matched obfuscation.
#[allow(clippy::too_many_arguments)]
pub fn draw_styled_spans(
    out: &mut Vec<HudVertex>,
    spans: &[rc_proto::text_component::StyledTextSpan],
    mut x: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    alpha_mult: f32,
) {
    if spans.is_empty() || alpha_mult <= 0.005 {
        return;
    }
    let pixel_w = pixel_h / aspect.max(0.5);
    let Ok(mut st) = atlas().lock() else {
        return;
    };
    let mut char_idx = 0usize;

    for span in spans {
        let fg = [
            span.color_srgb[0] as f32 / 255.0,
            span.color_srgb[1] as f32 / 255.0,
            span.color_srgb[2] as f32 / 255.0,
            (span.color_srgb[3] as f32 / 255.0) * alpha_mult,
        ];
        if fg[3] <= 0.005 {
            continue;
        }
        let shadow_col = match span.shadow_color_srgb {
            Some([sr, sg, sb, sa]) => [
                sr as f32 / 255.0,
                sg as f32 / 255.0,
                sb as f32 / 255.0,
                (sa as f32 / 255.0) * alpha_mult,
            ],
            None => [fg[0] * 0.25, fg[1] * 0.25, fg[2] * 0.25, fg[3]],
        };
        let draw_shadow = shadow_col[3] > 0.005;
        let italic_shear = if span.italic { pixel_w } else { 0.0 };
        let bold_dx = 0.5 * pixel_w;

        for ch in span.text.chars() {
            if ch == '\n' {
                continue;
            }
            let base_glyph = st.get_or_insert(ch);
            let draw_glyph = if span.obfuscated {
                let scrambled = st.pick_obfuscated(ch, base_glyph.advance, char_idx);
                st.get_or_insert(scrambled)
            } else {
                base_glyph
            };
            char_idx += 1;

            let adv_mc = base_glyph.advance + if span.bold { 1.0 } else { 0.0 };
            let adv_ndc = adv_mc * pixel_w;

            if draw_glyph.quad_w > 0.0 && draw_glyph.quad_h > 0.0 && draw_glyph.uv[0] >= 0.0 {
                let gx0 = x + draw_glyph.offset_x * pixel_w;
                let gx1 = gx0 + draw_glyph.quad_w * pixel_w;
                let gy0 = cy + draw_glyph.offset_y_bot * pixel_h;
                let gy1 = gy0 + draw_glyph.quad_h * pixel_h;

                if draw_shadow {
                    push_glyph_quad(
                        out,
                        gx0 + pixel_w,
                        gy0 - pixel_h,
                        gx1 + pixel_w,
                        gy1 - pixel_h,
                        draw_glyph.uv,
                        italic_shear,
                        shadow_col,
                    );
                    if span.bold {
                        push_glyph_quad(
                            out,
                            gx0 + pixel_w + bold_dx,
                            gy0 - pixel_h,
                            gx1 + pixel_w + bold_dx,
                            gy1 - pixel_h,
                            draw_glyph.uv,
                            italic_shear,
                            shadow_col,
                        );
                    }
                }

                push_glyph_quad(out, gx0, gy0, gx1, gy1, draw_glyph.uv, italic_shear, fg);
                if span.bold {
                    push_glyph_quad(
                        out,
                        gx0 + bold_dx,
                        gy0,
                        gx1 + bold_dx,
                        gy1,
                        draw_glyph.uv,
                        italic_shear,
                        fg,
                    );
                }
            }

            if span.strikethrough {
                let sy0 = cy - 0.5 * pixel_h;
                let sy1 = sy0 + pixel_h;
                if draw_shadow {
                    push_rect(
                        out,
                        x + pixel_w,
                        sy0 - pixel_h,
                        x + adv_ndc + pixel_w,
                        sy1 - pixel_h,
                        shadow_col,
                    );
                }
                push_rect(out, x, sy0, x + adv_ndc, sy1, fg);
            }

            if span.underlined {
                let uy1 = cy - 3.6 * pixel_h;
                let uy0 = uy1 - pixel_h;
                if draw_shadow {
                    push_rect(
                        out,
                        x + pixel_w,
                        uy0 - pixel_h,
                        x + adv_ndc + pixel_w,
                        uy1 - pixel_h,
                        shadow_col,
                    );
                }
                push_rect(out, x, uy0, x + adv_ndc, uy1, fg);
            }

            x += adv_ndc;
        }
    }
}

/// Renders centered structured `StyledTextSpan`s.
#[allow(clippy::too_many_arguments)]
pub fn draw_styled_spans_centered(
    out: &mut Vec<HudVertex>,
    spans: &[rc_proto::text_component::StyledTextSpan],
    cx: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    alpha_mult: f32,
) {
    let w = styled_spans_width(spans, pixel_h, aspect);
    draw_styled_spans(out, spans, cx - w * 0.5, cy, pixel_h, aspect, alpha_mult);
}

/// Renders centered structured `StyledTextSpan`s scaled down if wider than `max_w`.
#[allow(clippy::too_many_arguments)]
pub fn draw_styled_spans_fitted_centered(
    out: &mut Vec<HudVertex>,
    spans: &[rc_proto::text_component::StyledTextSpan],
    cx: f32,
    cy: f32,
    max_w: f32,
    pixel_h: f32,
    aspect: f32,
    alpha_mult: f32,
) {
    let w = styled_spans_width(spans, pixel_h, aspect);
    let eff_h = if w > max_w && w > 1e-5 {
        pixel_h * (max_w / w)
    } else {
        pixel_h
    };
    draw_styled_spans_centered(out, spans, cx, cy, eff_h, aspect, alpha_mult);
}

/// Renders left-aligned structured `StyledTextSpan`s scaled down if wider than `max_w`.
#[allow(clippy::too_many_arguments)]
pub fn draw_styled_spans_fitted_left(
    out: &mut Vec<HudVertex>,
    spans: &[rc_proto::text_component::StyledTextSpan],
    x: f32,
    cy: f32,
    max_w: f32,
    pixel_h: f32,
    aspect: f32,
    alpha_mult: f32,
) {
    let w = styled_spans_width(spans, pixel_h, aspect);
    let eff_h = if w > max_w && w > 1e-5 {
        pixel_h * (max_w / w)
    } else {
        pixel_h
    };
    draw_styled_spans(out, spans, x, cy, eff_h, aspect, alpha_mult);
}

/// Draws centered text with an authentic 4-way 1px outline (used for Minecraft's lime-green XP level number).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_outlined_centered(
    out: &mut Vec<HudVertex>,
    text: &str,
    cx: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    fg: [f32; 4],
    outline: [f32; 4],
) {
    let safe_aspect = aspect.max(0.5);
    let w = text_width(text, pixel_h, safe_aspect);
    let x = cx - w * 0.5;
    let ox = (pixel_h * 0.72) / safe_aspect;
    let oy = pixel_h * 0.72;
    draw_text_left_internal(out, text, x - ox, cy, pixel_h, safe_aspect, outline, false);
    draw_text_left_internal(out, text, x + ox, cy, pixel_h, safe_aspect, outline, false);
    draw_text_left_internal(out, text, x, cy - oy, pixel_h, safe_aspect, outline, false);
    draw_text_left_internal(out, text, x, cy + oy, pixel_h, safe_aspect, outline, false);
    draw_text_left_internal(out, text, x, cy, pixel_h, safe_aspect, fg, false);
}

/// Draws angled bouncing yellow splash text on the Title Screen using the GPU Glyph Atlas.
#[allow(clippy::too_many_arguments)]
pub fn draw_splash_text_angled(
    out: &mut Vec<HudVertex>,
    text: &str,
    cx: f32,
    cy: f32,
    max_w: f32,
    pixel_h: f32,
    angle_deg: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let w = text_width(text, pixel_h, safe_aspect);
    let eff_h = if w > max_w && w > 1e-5 {
        pixel_h * (max_w / w)
    } else {
        pixel_h
    };
    let eff_w = text_width(text, eff_h, safe_aspect);
    let mut local = Vec::with_capacity(text.len().saturating_mul(12).max(24));
    let sh_x = eff_h / safe_aspect;
    let sh_y = eff_h;
    draw_text_left_internal(
        &mut local,
        text,
        -eff_w * 0.5 + sh_x,
        -sh_y,
        eff_h,
        safe_aspect,
        [0.247, 0.247, 0.0, 0.98],
        false,
    );
    draw_text_left_internal(
        &mut local,
        text,
        -eff_w * 0.5,
        0.0,
        eff_h,
        safe_aspect,
        [1.0, 1.0, 0.0, 1.0],
        false,
    );

    let rad = angle_deg.to_radians();
    let (sin_a, cos_a) = rad.sin_cos();
    for v in local {
        let sx = v.pos[0] * safe_aspect;
        let sy = v.pos[1];
        let rx = sx * cos_a - sy * sin_a;
        let ry = sx * sin_a + sy * cos_a;
        out.push(HudVertex {
            pos: [cx + rx / safe_aspect, cy + ry],
            color: v.color,
            uv: v.uv,
        });
    }
}

pub fn draw_destroy_x_icon(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32) {
    const SPRITE: [&str; 12] = [
        "............",
        ".##......##.",
        ".###....###.",
        "..###..###..",
        "...######...",
        "....####....",
        "....####....",
        "...######...",
        "..###..###..",
        ".###....###.",
        ".##......##.",
        "............",
    ];
    let safe_aspect = aspect.max(0.5);
    let cell_y = size_y / 12.0;
    let cell_x = cell_y / safe_aspect;
    let c = [0.12, 0.08, 0.08, 0.95];
    for (row, line) in SPRITE.iter().enumerate() {
        for (col, b) in line.bytes().enumerate() {
            if b == b'#' {
                let px0 = x0 + col as f32 * cell_x;
                let py1 = y0 + (12 - row) as f32 * cell_y;
                push_rect(out, px0, py1 - cell_y, px0 + cell_x, py1, c);
            }
        }
    }
}

/// 1.16 24-bit hex RGB color parser (`RRGGBB` -> linear/sRGB `[r, g, b, a]`).
pub fn parse_hex_color(hex: &str, alpha: f32) -> Option<[f32; 4]> {
    if hex.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([
        ((v >> 16) & 0xFF) as f32 / 255.0,
        ((v >> 8) & 0xFF) as f32 / 255.0,
        (v & 0xFF) as f32 / 255.0,
        alpha,
    ])
}
