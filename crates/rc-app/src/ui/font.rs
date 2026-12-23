//! Crisp Unicode/CJK + 5x7 fallback pixel font, auto-fitted text helpers,
//! and authentic 9x9 pixel-art Minecraft HUD icons (hearts, armor, hunger, bubbles, globe).

#![allow(dead_code)]

use crate::renderer::HudVertex;
use crate::ui::unicode_font;

pub const HEART_MASK: [u8; 5] = [0b01010, 0b11111, 0b11111, 0b01110, 0b00100];
pub const HEART_HALF_MASK: [u8; 5] = [0b01000, 0b11100, 0b11100, 0b01100, 0b00100];
pub const ARMOR_MASK: [u8; 5] = [0b11111, 0b11111, 0b11111, 0b01110, 0b00100];
pub const HUNGER_MASK: [u8; 5] = [0b01110, 0b11110, 0b11100, 0b01010, 0b00001];
pub const HUNGER_HALF_MASK: [u8; 5] = [0b01100, 0b11000, 0b11000, 0b01000, 0b00000];
pub const BUBBLE_MASK: [u8; 5] = [0b01110, 0b10111, 0b11111, 0b11111, 0b01110];
pub const FLAME_MASK: [u8; 5] = [0b00100, 0b01110, 0b11111, 0b11011, 0b01110];

pub fn push_rect(out: &mut Vec<HudVertex>, x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 4]) {
    let v = |x, y| HudVertex { pos: [x, y], color };
    out.extend_from_slice(&[
        v(x0, y0), v(x1, y0), v(x1, y1),
        v(x0, y0), v(x1, y1), v(x0, y1),
    ]);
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

/// Draws a 9x9 pixel-art icon from a 9-row string sprite map (`#` = outline, `F` = fill,
/// `H` = highlight, `S` = shadow/dark interior, `B` = bone/accent).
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
pub fn draw_heart_9x9(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32, state: i32) {
    draw_heart_9x9_tinted(out, x0, y0, size_y, aspect, state, [1.0, 1.0, 1.0]);
}

pub fn draw_heart_9x9_tinted(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32, state: i32, tint: [f32; 3]) {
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
                    if tint[2] > 0.9 && tint[0] < 0.6 { [0.82, 0.97, 1.0, 1.0] }
                    else if tint[1] > 0.7 && tint[0] < 0.7 { [0.80, 0.96, 0.55, 1.0] }
                    else { [1.0, 0.82, 0.82, 1.0] }
                } else { [0.24, 0.24, 0.24, 0.92] }),
                b'F' => Some(if filled {
                    if tint[2] > 0.9 && tint[0] < 0.6 { [0.35, 0.84, 1.0, 1.0] }
                    else if tint[1] > 0.7 && tint[0] < 0.7 { [0.56, 0.82, 0.22, 1.0] }
                    else { [1.0, 0.075, 0.075, 1.0] }
                } else { [0.18, 0.18, 0.18, 0.92] }),
                b'S' => Some(if filled {
                    if tint[2] > 0.9 && tint[0] < 0.6 { [0.16, 0.52, 0.78, 1.0] }
                    else if tint[1] > 0.7 && tint[0] < 0.7 { [0.34, 0.54, 0.12, 1.0] }
                    else { [0.74, 0.0, 0.0, 1.0] }
                } else { [0.14, 0.14, 0.14, 0.92] }),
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
pub fn draw_armor_9x9(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32, state: i32) {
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
                b'H' => Some(if filled { [0.95, 0.97, 1.0, 1.0] } else { [0.26, 0.26, 0.28, 0.92] }),
                b'F' => Some(if filled { [0.76, 0.80, 0.86, 1.0] } else { [0.20, 0.20, 0.22, 0.92] }),
                b'S' => Some(if filled { [0.52, 0.56, 0.63, 1.0] } else { [0.15, 0.15, 0.17, 0.92] }),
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
/// Matches Vanilla right-aligned orientation: meat top-right, bone bottom-left; half fills right side.
pub fn draw_hunger_9x9(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32, state: i32) {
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
            // Hunger drains left-to-right on the right side of the HUD, so half-drumstick fills right half
            let filled = state >= 2 || (state == 1 && rx >= 4);
            let col = match b {
                b'#' => Some([0.0, 0.0, 0.0, 0.98]),
                b'H' => Some(if filled { [0.96, 0.66, 0.34, 1.0] } else { [0.26, 0.22, 0.20, 0.92] }),
                b'F' => Some(if filled { [0.76, 0.42, 0.16, 1.0] } else { [0.20, 0.17, 0.15, 0.92] }),
                b'S' => Some(if filled { [0.52, 0.24, 0.09, 1.0] } else { [0.15, 0.13, 0.12, 0.92] }),
                b'B' => Some(if filled { [0.94, 0.90, 0.80, 1.0] } else { [0.28, 0.26, 0.24, 0.92] }),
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

/// Crisp 9x9 Globe icon for the Language button on the Java Title Screen.
pub fn text_width(text: &str, pixel_h: f32, aspect: f32) -> f32 {
    if text.is_ascii() || !unicode_font::has_unicode_font() {
        return bitmap_text_width(text, pixel_h, aspect);
    }
    unicode_font::measure_unicode_width(text, pixel_h, aspect)
}

fn bitmap_text_width(text: &str, pixel_h: f32, aspect: f32) -> f32 {
    let pixel_w = pixel_h / aspect.max(0.5);
    let mut chars = 0usize;
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        if ch == '§' {
            if let Some(&next_ch) = it.peek() {
                let _ = it.next();
                if next_ch == '#' {
                    for _ in 0..6 {
                        if it.peek().is_some() {
                            let _ = it.next();
                        }
                    }
                }
                continue;
            }
        }
        chars += 1;
    }
    if chars == 0 {
        0.0
    } else {
        (chars * 6 - 1) as f32 * pixel_w
    }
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
    // Classic Minecraft blocky pixel font for all ASCII text; Unicode pixel-snapped font for CJK/symbols.
    if text.is_ascii() {
        draw_bitmap_left(out, text, x, cy, pixel_h, aspect, color);
        return;
    }
    if unicode_font::draw_unicode_left(out, text, x, cy, pixel_h, aspect, color) {
        return;
    }
    draw_bitmap_left(out, text, x, cy, pixel_h, aspect, color);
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
    let ox = (pixel_h * 0.42) / safe_aspect;
    let oy = pixel_h * 0.42;
    draw_text_centered(out, text, cx - ox, cy, pixel_h, safe_aspect, outline);
    draw_text_centered(out, text, cx + ox, cy, pixel_h, safe_aspect, outline);
    draw_text_centered(out, text, cx, cy - oy, pixel_h, safe_aspect, outline);
    draw_text_centered(out, text, cx, cy + oy, pixel_h, safe_aspect, outline);
    draw_text_centered(out, text, cx, cy, pixel_h, safe_aspect, fg);
}

/// Draws authentic 12x12 Minecraft pixel-art Armor slot sprites (0=Helmet, 1=Chestplate, 2=Leggings, 3=Boots).
/// When `tier_rgb` is `None`, renders Vanilla's recessed dark-grey empty-slot silhouette.
/// When `Some(rgb)`, renders a black-outlined shaded pixel-art armor piece.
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
    let mut local = Vec::with_capacity(512);
    let sh_x = (pixel_h * 0.65) / safe_aspect;
    let sh_y = pixel_h * 0.65;
    draw_text_fitted_centered(&mut local, text, sh_x, -sh_y, max_w, pixel_h, safe_aspect, [0.247, 0.247, 0.0, 0.98]);
    draw_text_fitted_centered(&mut local, text, 0.0, 0.0, max_w, pixel_h, safe_aspect, [1.0, 1.0, 0.0, 1.0]);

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
fn draw_bitmap_left(
    out: &mut Vec<HudVertex>,
    text: &str,
    mut x: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    color: [f32; 4],
) {
    let pixel_w = pixel_h / aspect.max(0.5);
    let top_y = cy + 3.5 * pixel_h;
    let mut cur_color = color;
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
                    }
                } else if code.eq_ignore_ascii_case(&'r') {
                    cur_color = color;
                } else if let Some(col) = rc_proto::text::mc_color_from_code(code, color[3]) {
                    cur_color = col;
                }
                continue;
            }
        }
        let rows = glyph_5x7(ch.to_ascii_uppercase());
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    let px0 = x + rx as f32 * pixel_w;
                    let py1 = top_y - ry as f32 * pixel_h;
                    push_rect(out, px0, py1 - pixel_h, px0 + pixel_w, py1, cur_color);
                }
            }
        }
        x += 6.0 * pixel_w;
    }
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b01000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '?' => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '|' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        _ => [0b00000; 7],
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

#[cfg(test)]
mod hex_color_tests {
    use super::{bitmap_text_width, parse_hex_color};

    #[test]
    fn hex_color_parses_1_16_rgb_and_excluded_from_width() {
        let c = parse_hex_color("55ff55", 1.0).expect("valid hex");
        assert!((c[0] - 85.0 / 255.0).abs() < 1e-3);
        assert!((c[1] - 1.0).abs() < 1e-3);
        assert_eq!(
            bitmap_text_width("§#55ff55HI", 0.01, 1.0),
            bitmap_text_width("HI", 0.01, 1.0)
        );
    }
}
