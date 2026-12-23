//! Pure-Rust Unicode / CJK TrueType Font Rasterizer & Crisp Modern UI Text Engine (`fontdue`).
//!
//! Cross-platform priority system font discovery with zero copyrighted font redistribution:
//! - Latin / Digits: Google Sans -> PingFang SC (macOS) -> Microsoft YaHei (Windows) -> Inter -> Roboto / Segoe UI -> Noto Sans CJK
//! - CJK / Unicode:  PingFang SC (macOS 苹方) -> Microsoft YaHei (Windows 微软雅黑) -> Noto Sans CJK SC (Linux / Android) -> WenQuanYi / SimHei

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use fontdue::{Font, FontSettings};

use crate::renderer::HudVertex;
use crate::ui::font::push_rect;

/// Cached rasterized glyph bitmap at crisp high-DPI size (24px with smooth alpha spans).
struct RasterGlyph {
    width: usize,
    height: usize,
    xmin: i32,
    ymin: i32,
    advance: f32,
    bitmap: Vec<u8>,
}

struct UnicodeFontEngine {
    /// Preferred modern sans-serif for ASCII / Latin / digits (Google Sans / PingFang / Microsoft YaHei / Inter).
    latin_font: Option<Font>,
    /// Preferred modern CJK sans-serif (PingFang SC / Microsoft YaHei / Noto Sans CJK SC).
    cjk_font: Option<Font>,
    cache: HashMap<(char, u16), RasterGlyph>,
}

fn load_first_available(candidates: &[(&str, u32)]) -> Option<Font> {
    for &(path, collection_index) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let settings = FontSettings {
                collection_index,
                scale: 48.0,
                ..FontSettings::default()
            };
            if let Ok(f) = Font::from_bytes(bytes, settings) {
                return Some(f);
            }
        }
    }
    None
}

impl UnicodeFontEngine {
    fn load_system_font() -> Self {
        // Honor explicit user font override first
        if let Ok(custom) = std::env::var("RUSTCRAFT_FONT") {
            let p = PathBuf::from(custom);
            if let Ok(bytes) = std::fs::read(&p) {
                if let Ok(f) = Font::from_bytes(bytes, FontSettings::default()) {
                    return Self {
                        latin_font: None,
                        cjk_font: Some(f),
                        cache: HashMap::new(),
                    };
                }
            }
        }

        // 1. Preferred Latin / UI Sans: Google Sans -> PingFang -> Microsoft YaHei -> Inter -> Roboto / Segoe UI
        let latin_candidates: &[(&str, u32)] = &[
            // Google Sans (Android / ChromeOS / Linux / macOS / Windows user-installed)
            ("/system/fonts/GoogleSans-Medium.ttf", 0),
            ("/system/fonts/GoogleSans-Regular.ttf", 0),
            ("/usr/share/fonts/truetype/google-sans/GoogleSans-Medium.ttf", 0),
            ("/usr/share/fonts/truetype/google-sans/GoogleSans-Regular.ttf", 0),
            ("/Library/Fonts/GoogleSans-Regular.ttf", 0),
            ("C:\\Windows\\Fonts\\GoogleSans-Regular.ttf", 0),
            // macOS PingFang SC (苹方)
            ("/System/Library/Fonts/PingFang.ttc", 0),
            ("/System/Library/Fonts/Supplemental/PingFang.ttc", 0),
            // Windows Microsoft YaHei (微软雅黑)
            ("C:\\Windows\\Fonts\\msyh.ttc", 0),
            ("C:\\Windows\\Fonts\\msyhl.ttc", 0),
            // Linux / Cross-platform modern geometric sans (Inter / Roboto / Segoe UI)
            ("/usr/share/fonts/opentype/inter/Inter-Medium.otf", 0),
            ("/usr/share/fonts/opentype/inter/Inter-Regular.otf", 0),
            ("/system/fonts/Roboto-Regular.ttf", 0),
            ("C:\\Windows\\Fonts\\segoeui.ttf", 0),
        ];

        // 2. Preferred CJK Sans: PingFang SC (苹方) -> Microsoft YaHei (微软雅黑) -> Noto Sans CJK SC -> WenQuanYi
        let cjk_candidates: &[(&str, u32)] = &[
            // macOS PingFang SC (苹方)
            ("/System/Library/Fonts/PingFang.ttc", 0),
            ("/System/Library/Fonts/Supplemental/PingFang.ttc", 0),
            ("/System/Library/Fonts/STHeiti Medium.ttc", 0),
            // Windows Microsoft YaHei (微软雅黑)
            ("C:\\Windows\\Fonts\\msyh.ttc", 0),
            ("C:\\Windows\\Fonts\\msyhl.ttc", 0),
            ("C:\\Windows\\Fonts\\simhei.ttf", 0),
            // Linux / Android Noto Sans CJK SC (思源黑体 / Google Noto)
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
            ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
            ("/system/fonts/NotoSansCJK-Regular.ttc", 2),
            ("/system/fonts/NotoSansCJK-Regular.ttc", 0),
            // Linux fallbacks
            ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
            ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
            ("/Library/Fonts/Arial Unicode.ttf", 0),
            ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
        ];

        let latin_font = load_first_available(latin_candidates);
        let cjk_font = load_first_available(cjk_candidates);

        Self {
            latin_font,
            cjk_font,
            cache: HashMap::new(),
        }
    }

    fn has_any_font(&self) -> bool {
        self.cjk_font.is_some() || self.latin_font.is_some()
    }

    fn get_or_rasterize(&mut self, ch: char, px_size: u16) -> Option<&RasterGlyph> {
        let key = (ch, px_size);
        if !self.cache.contains_key(&key) {
            // Use preferred Latin font (Google Sans / PingFang / YaHei / Inter) for ASCII,
            // and preferred CJK font (PingFang / YaHei / Noto Sans CJK) for CJK & symbols.
            let font = if ch.is_ascii() {
                self.latin_font
                    .as_ref()
                    .filter(|f| f.lookup_glyph_index(ch) != 0)
                    .or(self.cjk_font.as_ref())
            } else {
                self.cjk_font
                    .as_ref()
                    .filter(|f| f.lookup_glyph_index(ch) != 0)
                    .or(self.latin_font.as_ref())
            }?;
            let (metrics, bitmap) = font.rasterize(ch, px_size as f32);
            self.cache.insert(
                key,
                RasterGlyph {
                    width: metrics.width,
                    height: metrics.height,
                    xmin: metrics.xmin,
                    ymin: metrics.ymin,
                    advance: metrics.advance_width,
                    bitmap,
                },
            );
        }
        self.cache.get(&key)
    }
}

static FONT_ENGINE: OnceLock<Mutex<UnicodeFontEngine>> = OnceLock::new();

fn engine() -> &'static Mutex<UnicodeFontEngine> {
    FONT_ENGINE.get_or_init(|| Mutex::new(UnicodeFontEngine::load_system_font()))
}

/// Returns `true` if a system TrueType/OpenType Unicode font was loaded successfully.
pub fn has_unicode_font() -> bool {
    engine()
        .lock()
        .map(|e| e.has_any_font())
        .unwrap_or(false)
}

const RASTER_PX: u16 = 16;

/// Measures the NDC width of any UTF-8 string (including CJK + Minecraft `§` color codes).
pub fn measure_unicode_width(text: &str, pixel_h: f32, aspect: f32) -> f32 {
    let Ok(mut eng) = engine().lock() else {
        return 0.0;
    };
    if !eng.has_any_font() {
        return 0.0;
    }
    let px_size = RASTER_PX;
    let unit_y = (pixel_h * 9.0) / px_size as f32;
    let unit_x = unit_y / aspect.max(0.5);

    let mut total = 0.0f32;
    let mut it = text.chars().peekable();
    while let Some(ch) = it.next() {
        if ch == '§' && it.peek().is_some() {
            let _ = it.next();
            continue;
        }
        if let Some(g) = eng.get_or_rasterize(ch, px_size) {
            total += g.advance * unit_x;
        } else {
            total += (px_size as f32 * 0.55) * unit_x;
        }
    }
    total
}

/// Draws crisp anti-aliased Unicode/CJK text directly into `out` (`HudVertex`),
/// using quantized alpha run-length horizontal span merging for smooth edges & minimal GPU vertices.
pub fn draw_unicode_left(
    out: &mut Vec<HudVertex>,
    text: &str,
    mut x: f32,
    cy: f32,
    pixel_h: f32,
    aspect: f32,
    color: [f32; 4],
) -> bool {
    let Ok(mut eng) = engine().lock() else {
        return false;
    };
    if !eng.has_any_font() {
        return false;
    }
    let px_size = RASTER_PX;
    let unit_y = (pixel_h * 9.0) / px_size as f32;
    let unit_x = unit_y / aspect.max(0.5);
    let baseline_y = cy - (px_size as f32 * 0.34) * unit_y;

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
        if let Some(g) = eng.get_or_rasterize(ch, px_size) {
            let gx = x + g.xmin as f32 * unit_x;
            let top_y = baseline_y + (g.ymin + g.height as i32) as f32 * unit_y;

            // Crisp Minecraft-style 1-bit sharp pixel threshold (zero blurry grey halo)
            for ry in 0..g.height {
                let row_off = ry * g.width;
                let py1 = top_y - ry as f32 * unit_y;
                let py0 = py1 - unit_y;
                let mut rx = 0usize;
                while rx < g.width {
                    if g.bitmap[row_off + rx] >= 112 {
                        let start = rx;
                        while rx < g.width && g.bitmap[row_off + rx] >= 112 {
                            rx += 1;
                        }
                        let px0 = gx + start as f32 * unit_x;
                        let px1 = gx + rx as f32 * unit_x;
                        push_rect(out, px0, py0, px1, py1, cur_color);
                    } else {
                        rx += 1;
                    }
                }
            }
            x += g.advance * unit_x;
        } else {
            x += (px_size as f32 * 0.55) * unit_x;
        }
    }
    true
}

/// 1.20 Vanilla `unihex` glyph provider parser: decodes a single `<CODEPOINT>:<HEX_BITMAP>` line
/// (16px tall, width 8/16/24/32 px) and returns `(char, width_px, packed_bytes)`.
pub fn parse_unihex_line(line: &str) -> Option<(char, u8, Vec<u8>)> {
    let (cp_hex, bits_hex) = line.trim().split_once(':')?;
    if !(4..=6).contains(&cp_hex.len()) {
        return None;
    }
    let codepoint = u32::from_str_radix(cp_hex, 16).ok()?;
    let ch = char::from_u32(codepoint)?;
    let width_px: u8 = match bits_hex.len() {
        32 => 8,
        64 => 16,
        96 => 24,
        128 => 32,
        _ => return None,
    };
    let mut bytes = Vec::with_capacity(bits_hex.len() / 2);
    for pair in bits_hex.as_bytes().chunks_exact(2) {
        let s = std::str::from_utf8(pair).ok()?;
        bytes.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some((ch, width_px, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_cjk_glyphs_rasterize_cleanly() {
        if has_unicode_font() {
            let mut verts = Vec::new();
            let ok = draw_unicode_left(&mut verts, "单人游戏 / Options & 日本語", 0.0, 0.0, 0.005, 1.77, [1.0; 4]);
            assert!(ok);
            assert!(verts.len() > 60, "expected rasterized CJK/Latin glyph quads, got {}", verts.len());
            assert!(measure_unicode_width("单人游戏", 0.005, 1.77) > 0.01);
        }
    }

    #[test]
    fn unihex_parser_decodes_8px_and_16px_1_20_glyphs() {
        let line8 = format!("0041:{}", "00".repeat(16));
        let (ch8, w8, b8) = parse_unihex_line(&line8).expect("8px unihex");
        assert_eq!(ch8, 'A');
        assert_eq!(w8, 8);
        assert_eq!(b8.len(), 16);

        let line16 = format!("4E2D:{}", "FF00".repeat(16));
        let (ch16, w16, b16) = parse_unihex_line(&line16).expect("16px unihex");
        assert_eq!(ch16, '中');
        assert_eq!(w16, 16);
        assert_eq!(b16.len(), 32);
    }
}
