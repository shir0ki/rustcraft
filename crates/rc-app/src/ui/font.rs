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
    const SPRITE: [&str; 9] = [
        ".##...##.",
        "#HH#.#FF#",
        "#HFF#FFF#",
        "#FFFFFFF#",
        "#FFFFFFF#",
        ".#FFFFF#.",
        "..#FFF#..",
        "...#F#...",
        "....#....",
    ];
    let px_h = size_y / 9.0;
    let px_w = px_h / aspect.max(0.5);
    let top_y = y0 + size_y;
    for (ry, row) in SPRITE.iter().enumerate() {
        for (rx, &b) in row.as_bytes().iter().take(9).enumerate() {
            let col = match b {
                b'#' => Some([0.05, 0.05, 0.06, 0.98]),
                b'H' => {
                    if state >= 1 {
                        Some([1.0, 0.78, 0.78, 1.0])
                    } else {
                        Some([0.18, 0.06, 0.07, 0.90])
                    }
                }
                b'F' => {
                    let filled = state >= 2 || (state == 1 && rx < 4);
                    if filled {
                        Some([0.92, 0.12, 0.14, 1.0])
                    } else {
                        Some([0.18, 0.06, 0.07, 0.90])
                    }
                }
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
            let filled = state >= 2 || (state == 1 && rx < 4);
            let col = match b {
                b'#' => Some([0.08, 0.09, 0.11, 0.98]),
                b'H' => Some(if filled { [0.95, 0.97, 1.0, 1.0] } else { [0.24, 0.26, 0.30, 0.88] }),
                b'F' => Some(if filled { [0.76, 0.80, 0.86, 1.0] } else { [0.22, 0.24, 0.28, 0.88] }),
                b'S' => Some(if filled { [0.54, 0.58, 0.65, 1.0] } else { [0.16, 0.18, 0.22, 0.88] }),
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
            let filled = state >= 2 || (state == 1 && rx < 5);
            let col = match b {
                b'#' => Some([0.10, 0.06, 0.04, 0.98]),
                b'H' => Some(if filled { [0.96, 0.66, 0.36, 1.0] } else { [0.22, 0.15, 0.12, 0.88] }),
                b'F' => Some(if filled { [0.74, 0.40, 0.16, 1.0] } else { [0.18, 0.12, 0.10, 0.88] }),
                b'S' => Some(if filled { [0.52, 0.24, 0.10, 1.0] } else { [0.14, 0.10, 0.08, 0.88] }),
                b'B' => Some(if filled { [0.92, 0.88, 0.78, 1.0] } else { [0.28, 0.25, 0.22, 0.88] }),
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
pub fn draw_globe_9x9(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32, color: [f32; 4]) {
    const SPRITE: [&str; 9] = [
        "..#####..",
        ".#..#..#.",
        "#.#.#.#.#",
        "#..###..#",
        "#########",
        "#..###..#",
        "#.#.#.#.#",
        ".#..#..#.",
        "..#####..",
    ];
    draw_sprite_9x9(out, x0, y0, size_y, aspect, SPRITE, |b| {
        if b == b'#' { Some(color) } else { None }
    });
}

/// Measures NDC width of `text` (supports full Unicode/CJK when system font is present).
pub fn text_width(text: &str, pixel_h: f32, aspect: f32) -> f32 {
    if unicode_font::has_unicode_font() {
        return unicode_font::measure_unicode_width(text, pixel_h, aspect);
    }
    bitmap_text_width(text, pixel_h, aspect)
}

fn bitmap_text_width(text: &str, pixel_h: f32, aspect: f32) -> f32 {
    let pixel_w = pixel_h / aspect.max(0.5);
    let mut chars = 0usize;
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        if ch == '§' && it.peek().is_some() {
            let _ = it.next();
            continue;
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
pub fn draw_armor_slot_icon(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    slot_idx: usize,
    tier_rgb: Option<[f32; 3]>,
) {
    const HELMET: [&str; 12] = [
        "............",
        "..OOOOOOOO..",
        ".OHHHHHHHHO.",
        ".OHBBBBBBHO.",
        ".OBB....BBO.",
        ".OBB....BBO.",
        ".OB......BO.",
        ".OO......OO.",
        "............",
        "............",
        "............",
        "............",
    ];
    const CHESTPLATE: [&str; 12] = [
        "............",
        ".OOO....OOO.",
        "OHBBO..OBBHO",
        "OHBBBOOBBBHO",
        "OBBBBBBBBBBO",
        "OOBBBBBBBBOO",
        "..OBBBBBBO..",
        "..OBBSSBBO..",
        "..OBBBBBBO..",
        "..OBSSSSBO..",
        "..OOOOOOOO..",
        "............",
    ];
    const LEGGINGS: [&str; 12] = [
        "............",
        "..OOOOOOOO..",
        "..OHHHHHHO..",
        "..OBBBBBBO..",
        "..OBB..BBO..",
        "..OBB..BBO..",
        "..OBB..BBO..",
        "..OBS..SBO..",
        "..OBS..SBO..",
        "..OOO..OOO..",
        "............",
        "............",
    ];
    const BOOTS: [&str; 12] = [
        "............",
        "............",
        "............",
        "..OOO..OOO..",
        "..OBO..OBO..",
        "..OBO..OBO..",
        ".OHBO..OBHO.",
        ".OBBO..OBBO.",
        ".OSSO..OSSO.",
        ".OOOO..OOOO.",
        "............",
        "............",
    ];
    let grid = match slot_idx {
        0 => &HELMET,
        1 => &CHESTPLATE,
        2 => &LEGGINGS,
        _ => &BOOTS,
    };
    let safe_aspect = aspect.max(0.5);
    let cell_h = size_y / 12.0;
    let cell_w = cell_h / safe_aspect;

    let (outline_c, base_c, hi_c, sh_c) = if let Some([r, g, b]) = tier_rgb {
        (
            [0.06, 0.06, 0.08, 0.98],
            [r, g, b, 1.0],
            [(r + 0.18).min(1.0), (g + 0.18).min(1.0), (b + 0.18).min(1.0), 1.0],
            [r * 0.68, g * 0.68, b * 0.68, 1.0],
        )
    } else {
        // Authentic Vanilla empty armor slot recessed silhouette
        (
            [0.34, 0.34, 0.34, 0.80],
            [0.43, 0.43, 0.43, 0.85],
            [0.47, 0.47, 0.47, 0.85],
            [0.38, 0.38, 0.38, 0.85],
        )
    };

    for (r, row) in grid.iter().enumerate() {
        let py1 = y0 + size_y - r as f32 * cell_h;
        let py0 = py1 - cell_h;
        for (c, ch) in row.chars().enumerate() {
            let col = match ch {
                'O' => outline_c,
                'B' => base_c,
                'H' => hi_c,
                'S' => sh_c,
                _ => continue,
            };
            let px0 = x0 + c as f32 * cell_w;
            push_rect(out, px0, py0, px0 + cell_w, py1, col);
        }
    }
}

/// Draws Vanilla Minecraft's recessed Shield silhouette inside an empty Offhand slot.
pub fn draw_shield_slot_icon(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
) {
    const SHIELD: [&str; 12] = [
        "............",
        "..OOOOOOOO..",
        "..OHBBBBBO..",
        "..OHBSSBBO..",
        "..OBBSSBBO..",
        "..OBBSSBBO..",
        "..OBBBBBBO..",
        "..OBBBBBBO..",
        "...OBBBBO...",
        "....OBBO....",
        ".....OO.....",
        "............",
    ];
    let safe_aspect = aspect.max(0.5);
    let cell_h = size_y / 12.0;
    let cell_w = cell_h / safe_aspect;
    for (r, row) in SHIELD.iter().enumerate() {
        let py1 = y0 + size_y - r as f32 * cell_h;
        let py0 = py1 - cell_h;
        for (c, ch) in row.chars().enumerate() {
            let col = match ch {
                'O' => [0.34, 0.34, 0.34, 0.78],
                'B' => [0.43, 0.43, 0.43, 0.82],
                'H' => [0.48, 0.48, 0.48, 0.82],
                'S' => [0.37, 0.37, 0.37, 0.82],
                _ => continue,
            };
            let px0 = x0 + c as f32 * cell_w;
            push_rect(out, px0, py0, px0 + cell_w, py1, col);
        }
    }
}

/// Draws Vanilla Minecraft's iconic 20x18 green Recipe Book button sprite.
pub fn draw_recipe_book_20x18(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = (h / 18.0) / safe_aspect;
    let py = h / 18.0;
    // Rounded stone button frame
    push_rect(out, x0 + px, y0, x0 + w - px, y0 + h, [0.16, 0.16, 0.18, 0.96]);
    push_rect(out, x0, y0 + py, x0 + w, y0 + h - py, [0.16, 0.16, 0.18, 0.96]);
    push_rect(out, x0 + px, y0 + py, x0 + w - px, y0 + h - py, [0.58, 0.58, 0.60, 0.98]);
    push_rect(out, x0 + px, y0 + 2.0 * py, x0 + w - 2.0 * px, y0 + h - py, [0.80, 0.80, 0.82, 0.98]);
    push_rect(out, x0 + 2.0 * px, y0 + 2.0 * py, x0 + w - 2.0 * px, y0 + h - 2.0 * py, [0.68, 0.68, 0.70, 0.98]);

    // Green knowledge book icon centered inside
    let bx0 = x0 + 4.0 * px;
    let bx1 = x0 + w - 4.0 * px;
    let by0 = y0 + 3.0 * py;
    let by1 = y0 + h - 3.0 * py;
    // Book dark outline
    push_rect(out, bx0, by0, bx1, by1, [0.06, 0.22, 0.06, 0.99]);
    // Bright emerald green cover
    push_rect(out, bx0 + px, by0 + py, bx1 - px, by1 - py, [0.22, 0.68, 0.20, 1.0]);
    push_rect(out, bx0 + px, by1 - 3.0 * py, bx1 - 2.0 * px, by1 - py, [0.34, 0.82, 0.28, 1.0]);
    // Cream white pages along bottom edge
    push_rect(out, bx0 + 2.0 * px, by0 + py, bx1 - px, by0 + 3.0 * py, [0.94, 0.92, 0.82, 1.0]);
    // Gold bookmark ribbon on right
    push_rect(out, bx1 - 4.0 * px, by0 + 2.0 * py, bx1 - 2.0 * px, by1 - 2.0 * py, [0.96, 0.82, 0.22, 1.0]);
}

/// Draws Vanilla Minecraft's crisp right-pointing crafting arrow (`16x15`).
pub fn draw_crafting_arrow_16x15(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    color: [f32; 4],
) {
    const ARROW: [&str; 11] = [
        "........#...",
        "........##..",
        "........###.",
        "############",
        "############",
        "############",
        "############",
        "############",
        "........###.",
        "........##..",
        "........#...",
    ];
    let safe_aspect = aspect.max(0.5);
    let cell_h = size_y / 11.0;
    let cell_w = cell_h / safe_aspect;
    for (r, row) in ARROW.iter().enumerate() {
        let py1 = y0 + size_y - r as f32 * cell_h;
        let py0 = py1 - cell_h;
        for (c, ch) in row.chars().enumerate() {
            if ch == '#' {
                let px0 = x0 + c as f32 * cell_w;
                push_rect(out, px0, py0, px0 + cell_w, py1, color);
            }
        }
    }
}

/// Draws a rotated splash text string (e.g. -20 deg bright yellow `#FFFF00` with `#3F3F00` shadow).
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

/// Draws `JAVA EDITION` centered directly beneath the 3D title logo with 2px pure-black outline.
pub fn draw_java_edition_subtitle(
    out: &mut Vec<HudVertex>,
    text: &str,
    cx: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    // Wide letter tracking like Vanilla `J A V A   E D I T I O N`
    let mut spaced = String::with_capacity(text.len() * 2);
    for (i, ch) in text.chars().enumerate() {
        if i > 0 {
            spaced.push(' ');
        }
        spaced.push(ch);
    }
    let w = bitmap_text_width(&spaced, pixel_h, safe_aspect);
    let x0 = cx - w * 0.5;
    let ox = (pixel_h * 0.45) / safe_aspect;
    let oy = pixel_h * 0.45;
    let black = [0.0, 0.0, 0.0, 1.0];
    for &(dx, dy) in &[
        (-ox, 0.0), (ox, 0.0), (0.0, -oy), (0.0, oy),
        (-ox, -oy), (ox, -oy), (-ox, oy), (ox, oy),
        (ox * 1.3, -oy * 1.6), (0.0, -oy * 1.6),
    ] {
        draw_bitmap_left(out, &spaced, x0 + dx, cy + dy, pixel_h, safe_aspect, black);
    }
    // Bright crisp Vanilla off-white/silver face with pure white top edge
    draw_bitmap_left(out, &spaced, x0, cy - oy * 0.22, pixel_h, safe_aspect, [0.84, 0.84, 0.86, 1.0]);
    draw_bitmap_left(out, &spaced, x0, cy, pixel_h, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
}

/// Custom chunky 7x8 block-letter mask for the 3D Minecraft-style title logo.
/// Letter `'A'` features an embedded Creeper pixel face inside its body!
fn logo_glyph_7x8(ch: char) -> [&'static str; 8] {
    match ch.to_ascii_uppercase() {
        'R' => [
            "######.",
            "#######",
            "##...##",
            "######.",
            "#####..",
            "##..##.",
            "##...##",
            "##...##",
        ],
        'U' => [
            "##...##",
            "##...##",
            "##...##",
            "##...##",
            "##...##",
            "##...##",
            "#######",
            ".#####.",
        ],
        'S' => [
            ".######",
            "#######",
            "##.....",
            ".#####.",
            "..#####",
            ".....##",
            "#######",
            "######.",
        ],
        'T' => [
            "#######",
            "#######",
            "..###..",
            "..###..",
            "..###..",
            "..###..",
            "..###..",
            "..###..",
        ],
        'C' => [
            ".######",
            "#######",
            "##.....",
            "##.....",
            "##.....",
            "##.....",
            "#######",
            ".######",
        ],
        // 'A' with iconic Creeper pixel face carved inside!
        'A' => [
            ".#####.",
            "#######",
            "#######",
            "##.#.##",
            "###.###",
            "##...##",
            "##.#.##",
            "##...##",
        ],
        'F' => [
            "#######",
            "#######",
            "##.....",
            "######.",
            "######.",
            "##.....",
            "##.....",
            "##.....",
        ],
        'M' => [
            "##...##",
            "###.###",
            "#######",
            "##.#.##",
            "##...##",
            "##...##",
            "##...##",
            "##...##",
        ],
        'I' => [
            ".#####.",
            ".#####.",
            "..###..",
            "..###..",
            "..###..",
            "..###..",
            ".#####.",
            ".#####.",
        ],
        'N' => [
            "##...##",
            "###..##",
            "####.##",
            "#######",
            "##.####",
            "##..###",
            "##...##",
            "##...##",
        ],
        'E' => [
            "#######",
            "#######",
            "##.....",
            "######.",
            "######.",
            "##.....",
            "#######",
            "#######",
        ],
        _ => [
            ".......",
            ".......",
            ".......",
            ".......",
            ".......",
            ".......",
            ".......",
            ".......",
        ],
    }
}

/// Draws an iconic 6-layer 3D-extruded Minecraft-style stone block title logo (`RUSTCRAFT`),
/// featuring `#D0D0D0` stone-textured face, `#5A5A5A`/`#3E3E3E` 3D depth extrusion,
/// bold 2-3px `#000000` outer border, and an embedded Creeper pixel face inside `'A'`.
pub fn draw_minecraft_block_logo(
    out: &mut Vec<HudVertex>,
    text: &str,
    cx: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let cell_h = pixel_h * 0.88;
    let cell_w = cell_h / safe_aspect;
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return;
    }
    let advance = 7.6 * cell_w;
    let total_w = (chars.len() as f32) * advance - 0.6 * cell_w;
    let start_x = cx - total_w * 0.5;
    let top_y = cy + 4.0 * cell_h;

    let draw_logo_pass = |out: &mut Vec<HudVertex>, ox: f32, oy: f32, color_fn: &dyn Fn(usize, usize, usize) -> [f32; 4]| {
        for (ci, &ch) in chars.iter().enumerate() {
            let rows = logo_glyph_7x8(ch);
            let gx = start_x + ci as f32 * advance + ox;
            for (ry, row) in rows.iter().enumerate() {
                let py1 = top_y + oy - ry as f32 * cell_h;
                let py0 = py1 - cell_h;
                for (rx, &b) in row.as_bytes().iter().enumerate() {
                    if b == b'#' {
                        let px0 = gx + rx as f32 * cell_w;
                        push_rect(out, px0, py0, px0 + cell_w, py1, color_fn(ci, rx, ry));
                    }
                }
            }
        }
    };

    // 1. Bold 2-3px pure-black outer silhouette behind all 6 extrusion layers
    let ol_x = 0.55 * cell_w;
    let ol_y = 0.55 * cell_h;
    let black = [0.0, 0.0, 0.0, 0.99];
    for depth in (0..=6).rev() {
        let dy = -(depth as f32) * cell_h * 0.42;
        for &(dx, dyo) in &[(-ol_x, 0.0), (ol_x, 0.0), (0.0, -ol_y), (0.0, ol_y), (-ol_x, -ol_y), (ol_x, -ol_y)] {
            draw_logo_pass(out, dx, dy + dyo, &|_, _, _| black);
        }
    }

    // 2. 6-layer 3D downward stone extrusion (#5A5A5A -> #3E3E3E)
    for depth in (1..=6).rev() {
        let dy = -(depth as f32) * cell_h * 0.42;
        let t = (depth as f32 - 1.0) / 5.0;
        let shade = 0.353 * (1.0 - t) + 0.243 * t; // #5A5A5A -> #3E3E3E
        draw_logo_pass(out, 0.0, dy, &|ci, rx, ry| {
            let crack = ((ci * 31 + rx * 17 + ry * 13 + depth * 7) % 11) == 0;
            let s = if crack { shade * 0.80 } else { shade };
            [s, s, s + 0.01, 1.0]
        });
    }

    // 3. Crisp black rim directly behind front face
    for &(dx, dy) in &[(-ol_x * 0.85, 0.0), (ol_x * 0.85, 0.0), (0.0, ol_y * 0.85), (0.0, -ol_y * 0.65)] {
        draw_logo_pass(out, dx, dy, &|_, _, _| black);
    }

    // 4. Front stone face (#D0D0D0 top, slight stone crack/dither, bright top bevel)
    draw_logo_pass(out, 0.0, 0.0, &|ci, rx, ry| {
        let hash = (ci * 53 + rx * 29 + ry * 19) % 13;
        let base: f32 = if ry == 0 {
            0.92 // Bright top lip
        } else if ry == 7 {
            0.68 // Lower bevel edge
        } else {
            0.816 // #D0D0D0
        };
        let delta: f32 = match hash {
            0 => -0.10, // dark stone crack pixel
            1 | 2 => -0.045,
            3 => 0.055,
            _ => 0.0,
        };
        let v = (base + delta).clamp(0.45, 0.98);
        [v, v, v + 0.008, 1.0]
    });
}

/// Helper to draw a 12x12 sprite grid from a char palette.
fn draw_sprite_12x12(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    rows: [&str; 12],
    palette: impl Fn(u8) -> Option<[f32; 4]>,
) {
    let px_h = size_y / 12.0;
    let px_w = px_h / aspect.max(0.5);
    let top_y = y0 + size_y;
    for (ry, row) in rows.iter().enumerate() {
        for (rx, &b) in row.as_bytes().iter().take(12).enumerate() {
            if let Some(col) = palette(b) {
                let cx0 = x0 + rx as f32 * px_w;
                let cy1 = top_y - ry as f32 * px_h;
                push_rect(out, cx0, cy1 - px_h, cx0 + px_w, cy1, col);
            }
        }
    }
}

/// 26.3 Language button icon: speech bubble containing a crisp globe.
pub fn draw_language_bubble_12x12(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32) {
    const SPRITE: [&str; 12] = [
        "..########..",
        ".#WWW##WWW#.",
        "#WW#W##W#WW#",
        "#W########W#",
        "#WW#W##W#WW#",
        "#W########W#",
        "#WW#W##W#WW#",
        ".#WWW##WWW#.",
        "..#####.##..",
        ".....##.....",
        "....#.......",
        "............",
    ];
    draw_sprite_12x12(out, x0, y0, size_y, aspect, SPRITE, |b| match b {
        b'#' => Some([1.0, 1.0, 1.0, 1.0]),
        b'W' => Some([0.38, 0.42, 0.50, 0.92]),
        _ => None,
    });
}

/// 26.3 Accessibility button icon: crisp white human figure with outstretched arms.
pub fn draw_accessibility_12x12(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32) {
    const SPRITE: [&str; 12] = [
        "....####....",
        "....####....",
        ".....##.....",
        ".##########.",
        ".##########.",
        "....####....",
        "....####....",
        "...##..##...",
        "...##..##...",
        "..##....##..",
        "..##....##..",
        "............",
    ];
    draw_sprite_12x12(out, x0, y0, size_y, aspect, SPRITE, |b| match b {
        b'#' => Some([1.0, 1.0, 1.0, 1.0]),
        _ => None,
    });
}

/// 26.3 Social / Player button icon: Steve-style head + shoulders silhouette.
pub fn draw_social_icon_12x12(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32) {
    const SPRITE: [&str; 12] = [
        "...######...",
        "...######...",
        "...#.##.#...",
        "...######...",
        "...##..##...",
        "....####....",
        "..########..",
        ".##########.",
        ".##########.",
        ".##.####.##.",
        ".##.####.##.",
        "............",
    ];
    draw_sprite_12x12(out, x0, y0, size_y, aspect, SPRITE, |b| match b {
        b'#' => Some([1.0, 1.0, 1.0, 1.0]),
        _ => None,
    });
}

/// 26.3 List / Mods / Shaders menu icon: 3 crisp bulleted bars.
pub fn draw_list_mods_12x12(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32) {
    const SPRITE: [&str; 12] = [
        "............",
        ".##..######.",
        ".##..######.",
        "............",
        ".##..######.",
        ".##..######.",
        "............",
        ".##..######.",
        ".##..######.",
        "............",
        "............",
        "............",
    ];
    draw_sprite_12x12(out, x0, y0, size_y, aspect, SPRITE, |b| match b {
        b'#' => Some([1.0, 1.0, 1.0, 1.0]),
        _ => None,
    });
}

/// Optional Realms News / Notification icon (small envelope with golden dot).
pub fn draw_news_icon_12x12(out: &mut Vec<HudVertex>, x0: f32, y0: f32, size_y: f32, aspect: f32) {
    const SPRITE: [&str; 12] = [
        "........YYY.",
        "........YYY.",
        ".########Y..",
        ".##....###..",
        ".#.#..#.##..",
        ".#..##..##..",
        ".#......##..",
        ".#......##..",
        ".#########..",
        "............",
        "............",
        "............",
    ];
    draw_sprite_12x12(out, x0, y0, size_y, aspect, SPRITE, |b| match b {
        b'#' => Some([1.0, 1.0, 1.0, 1.0]),
        b'Y' => Some([1.0, 0.84, 0.14, 1.0]),
        _ => None,
    });
}

/// Crisp black `X` icon for Creative Inventory's pale-red `#B88A8A` Destroy Item slot.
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
    draw_sprite_12x12(out, x0, y0, size_y, aspect, SPRITE, |b| match b {
        b'#' => Some([0.12, 0.08, 0.08, 0.95]),
        _ => None,
    });
}

/// Procedural 12x12 pixel-art icons for all 13 Creative Inventory category tabs:
/// Top-left 5: 0=Bricks, 1=Cyan Wool, 2=Grass Block, 3=Oak Sign, 4=Redstone
/// Top-right 2: 5=Bookshelf, 6=Compass
/// Bottom-left 5: 7=Diamond Pickaxe, 8=Iron Sword, 9=Golden Apple, 10=Iron Ingot, 11=Spawn Egg
/// Bottom-right 1: 12=Chest (Survival Inventory)
pub fn draw_creative_tab_icon(
    out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    size_y: f32,
    aspect: f32,
    tab_id: usize,
) {
    match tab_id {
        0 => {
            // Red Bricks block
            const S: [&str; 12] = [
                ".OOOOOOOOOO.",
                ".ORRRMMRRRO.",
                ".ORRRMMRRRO.",
                ".OMMMMMMMMM.",
                ".ORMMRRRRMO.",
                ".ORMMRRRRMO.",
                ".OMMMMMMMMM.",
                ".ORRRMMRRRO.",
                ".ORRRMMRRRO.",
                ".OMMMMMMMMM.",
                ".OOOOOOOOOO.",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.16, 0.08, 0.07, 1.0]),
                b'R' => Some([0.64, 0.27, 0.22, 1.0]),
                b'M' => Some([0.78, 0.76, 0.74, 1.0]),
                _ => None,
            });
        }
        1 => {
            // Cyan / Teal Wool block
            const S: [&str; 12] = [
                ".OOOOOOOOOO.",
                ".OHHCCCHCCO.",
                ".OHCCCCCHCO.",
                ".OCCSSCCCSO.",
                ".OCCHCCCCCO.",
                ".OCCCCHCCSO.",
                ".OCSSCCCCCO.",
                ".OCCCCSSCCO.",
                ".OHCCCCCSSO.",
                ".OCCSSSSSSO.",
                ".OOOOOOOOOO.",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.06, 0.24, 0.28, 1.0]),
                b'H' => Some([0.24, 0.74, 0.78, 1.0]),
                b'C' => Some([0.11, 0.56, 0.62, 1.0]),
                b'S' => Some([0.08, 0.42, 0.48, 1.0]),
                _ => None,
            });
        }
        2 => {
            // Grass Block
            const S: [&str; 12] = [
                ".OOOOOOOOOO.",
                ".OGGGGGGGGO.",
                ".OGHGGGHGG0.",
                ".OGGDGGGDGO.",
                ".ODDDGDDDD0.",
                ".ODDDDDDDDO.",
                ".ODDSDDDDDO.",
                ".ODDDDDSSDO.",
                ".ODDSDDDDDO.",
                ".ODDDDDDDDO.",
                ".OOOOOOOOOO.",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' | b'0' => Some([0.14, 0.10, 0.06, 1.0]),
                b'G' => Some([0.36, 0.68, 0.24, 1.0]),
                b'H' => Some([0.50, 0.80, 0.34, 1.0]),
                b'D' => Some([0.52, 0.36, 0.22, 1.0]),
                b'S' => Some([0.38, 0.26, 0.16, 1.0]),
                _ => None,
            });
        }
        3 => {
            // Oak Sign
            const S: [&str; 12] = [
                ".OOOOOOOOOO.",
                ".OWWWWWWWWO.",
                ".OWLLLLLLWO.",
                ".OWWWWWWWWO.",
                ".OWLLLLLLWO.",
                ".OWWWWWWWWO.",
                ".OOOOOOOOOO.",
                "....OSSO....",
                "....OSSO....",
                "....OSSO....",
                "....OOOO....",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.20, 0.14, 0.07, 1.0]),
                b'W' => Some([0.74, 0.58, 0.36, 1.0]),
                b'L' => Some([0.56, 0.42, 0.24, 1.0]),
                b'S' => Some([0.52, 0.38, 0.22, 1.0]),
                _ => None,
            });
        }
        4 => {
            // Redstone Dust
            const S: [&str; 12] = [
                "............",
                "....RRR.....",
                "...RHHHR....",
                "..RHRRRHR...",
                ".RHRRHRRHR..",
                ".RRRRHRRRR..",
                "..RRRRRRR...",
                "..RHRRRHR...",
                "...RRRRR....",
                "....RRR.....",
                "............",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'R' => Some([0.82, 0.08, 0.08, 1.0]),
                b'H' => Some([1.0, 0.36, 0.28, 1.0]),
                _ => None,
            });
        }
        5 => {
            // Bookshelf
            const S: [&str; 12] = [
                ".OOOOOOOOOO.",
                ".OWWWWWWWWO.",
                ".ORRGBBYRRO.",
                ".ORRGBBYRRO.",
                ".OWWWWWWWWO.",
                ".OWWWWWWWWO.",
                ".OBBRRGGYBO.",
                ".OBBRRGGYBO.",
                ".OWWWWWWWWO.",
                ".OWWWWWWWWO.",
                ".OOOOOOOOOO.",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.18, 0.12, 0.06, 1.0]),
                b'W' => Some([0.70, 0.54, 0.32, 1.0]),
                b'R' => Some([0.74, 0.22, 0.18, 1.0]),
                b'G' => Some([0.24, 0.62, 0.28, 1.0]),
                b'B' => Some([0.24, 0.38, 0.74, 1.0]),
                b'Y' => Some([0.86, 0.74, 0.24, 1.0]),
                _ => None,
            });
        }
        6 => {
            // Compass (Search)
            const S: [&str; 12] = [
                "...OOOOOO...",
                "..OSSSSSSO..",
                ".OSDDDDDDSO.",
                ".OSDWWWRDSO.",
                ".OSDWWRRDSO.",
                ".OSDWRRWDSO.",
                ".OSDRRWWDSO.",
                ".OSDDDDDDSO.",
                "..OSSSSSSO..",
                "...OOOOOO...",
                "............",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.14, 0.14, 0.16, 1.0]),
                b'S' => Some([0.72, 0.74, 0.78, 1.0]),
                b'D' => Some([0.22, 0.24, 0.28, 1.0]),
                b'W' => Some([0.92, 0.92, 0.94, 1.0]),
                b'R' => Some([0.92, 0.16, 0.16, 1.0]),
                _ => None,
            });
        }
        7 => {
            // Diamond Pickaxe
            const S: [&str; 12] = [
                "...OOOOOO...",
                "..ODDDDDDO..",
                "..OO....ODO.",
                "........ODO.",
                ".......OBO..",
                "......OBO...",
                ".....OBO....",
                "....OBO.....",
                "...OBO......",
                "..OBO.......",
                "..OO........",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.08, 0.16, 0.18, 1.0]),
                b'D' => Some([0.24, 0.88, 0.86, 1.0]),
                b'B' => Some([0.52, 0.34, 0.16, 1.0]),
                _ => None,
            });
        }
        8 => {
            // Iron Sword
            const S: [&str; 12] = [
                "........OOO.",
                ".......OIIO.",
                "......OIIO..",
                ".....OIIO...",
                "....OIIO....",
                "..OOIIO.....",
                "..OIIO......",
                "...OIIOO....",
                "..OBO..O....",
                ".OBO........",
                ".OO.........",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.16, 0.16, 0.18, 1.0]),
                b'I' => Some([0.84, 0.86, 0.90, 1.0]),
                b'B' => Some([0.52, 0.34, 0.16, 1.0]),
                _ => None,
            });
        }
        9 => {
            // Golden Apple
            const S: [&str; 12] = [
                ".....OO.....",
                "....OBO.....",
                "..OOOOOOO...",
                ".OGHGGGGGO..",
                ".OHGGGGGG0..",
                ".OGGGGGGG0..",
                ".OGGGGGSGO..",
                ".OGGGGGSGO..",
                "..OGGGSGO...",
                "...OOOOO....",
                "............",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' | b'0' => Some([0.32, 0.22, 0.04, 1.0]),
                b'B' => Some([0.44, 0.28, 0.12, 1.0]),
                b'H' => Some([1.0, 0.96, 0.62, 1.0]),
                b'G' => Some([0.96, 0.80, 0.16, 1.0]),
                b'S' => Some([0.78, 0.58, 0.08, 1.0]),
                _ => None,
            });
        }
        10 => {
            // Iron Ingot
            const S: [&str; 12] = [
                "............",
                "....OOOOO...",
                "...OHHHHIO..",
                "..OHHIIIIIO.",
                ".OHIIIIIISO.",
                ".OIIIIIISSO.",
                ".OISSSSSSO..",
                "..OOOOOOO...",
                "............",
                "............",
                "............",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.18, 0.18, 0.20, 1.0]),
                b'H' => Some([0.98, 0.98, 1.0, 1.0]),
                b'I' => Some([0.82, 0.84, 0.88, 1.0]),
                b'S' => Some([0.58, 0.60, 0.65, 1.0]),
                _ => None,
            });
        }
        11 => {
            // Spawn Egg
            const S: [&str; 12] = [
                "....OOOO....",
                "...OEEEEO...",
                "..OESSEEEO..",
                "..OEEEEESO..",
                ".OEEESEEEEO.",
                ".OESEEESEEO.",
                ".OEEEEEEEEO.",
                ".OEEESEEEEO.",
                "..OESEEEEO..",
                "...OOOOOO...",
                "............",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.14, 0.16, 0.12, 1.0]),
                b'E' => Some([0.76, 0.74, 0.66, 1.0]),
                b'S' => Some([0.24, 0.62, 0.28, 1.0]),
                _ => None,
            });
        }
        _ => {
            // 12: Survival Inventory Chest
            const S: [&str; 12] = [
                ".OOOOOOOOOO.",
                ".OWWWWWWWWO.",
                ".OWWWWWWWWO.",
                ".OOOOOOOOOO.",
                ".OWWWLLWWWO.",
                ".OWWWLLWWWO.",
                ".OWWWWWWWWO.",
                ".OWWWSSWWWO.",
                ".OWWWSSWWWO.",
                ".OOOOOOOOOO.",
                "............",
                "............",
            ];
            draw_sprite_12x12(out, x0, y0, size_y, aspect, S, |b| match b {
                b'O' => Some([0.18, 0.12, 0.05, 1.0]),
                b'W' => Some([0.74, 0.50, 0.20, 1.0]),
                b'S' => Some([0.58, 0.38, 0.14, 1.0]),
                b'L' => Some([0.86, 0.86, 0.88, 1.0]),
                _ => None,
            });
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
                if code.eq_ignore_ascii_case(&'r') {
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
