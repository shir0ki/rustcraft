//! Pure-Rust Unicode / CJK TrueType Font Rasterizer (`fontdue`) feeding the 1024x1024 GPU Glyph Atlas.
//!
//! Cross-platform priority system font discovery with zero copyrighted font redistribution:
//! - Latin / Digits: Google Sans -> PingFang SC (macOS) -> Microsoft YaHei (Windows) -> Inter -> Roboto / Segoe UI -> Noto Sans CJK
//! - CJK / Unicode:  PingFang SC (macOS 苹方) -> Microsoft YaHei (Windows 微软雅黑) -> Noto Sans CJK SC (Linux / Android) -> WenQuanYi / SimHei

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use fontdue::{Font, FontSettings};

/// Rasterization height in pixels for on-demand Unicode/CJK glyphs uploaded to the 1024x1024 GPU atlas.
pub const UNICODE_RASTER_PX: u16 = 24;

/// Rasterized RGBA8 glyph ready for incremental `queue.write_texture` upload into the GPU Glyph Atlas.
#[derive(Clone)]
pub struct RasterizedGlyphBitmap {
    pub width: u32,
    pub height: u32,
    pub xmin: i32,
    pub ymin: i32,
    pub advance: f32,
    pub raster_px: u16,
    pub rgba: Vec<u8>,
}

struct UnicodeFontEngine {
    latin_font: Option<Font>,
    cjk_font: Option<Font>,
    cache: HashMap<(char, u16), RasterizedGlyphBitmap>,
}

const CJK_FONT_CANDIDATES: &[(&str, u32)] = &[
    ("/System/Library/Fonts/PingFang.ttc", 0),
    ("/System/Library/Fonts/Supplemental/PingFang.ttc", 0),
    ("/System/Library/Fonts/STHeiti Medium.ttc", 0),
    ("C:\\Windows\\Fonts\\msyh.ttc", 0),
    ("C:\\Windows\\Fonts\\msyhl.ttc", 0),
    ("C:\\Windows\\Fonts\\simhei.ttf", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
    ("/system/fonts/NotoSansCJK-Regular.ttc", 2),
    ("/system/fonts/NotoSansCJK-Regular.ttc", 0),
    ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
    ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
    ("/Library/Fonts/Arial Unicode.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
];

/// Probe and read the first available system CJK/Unicode font file for UI frameworks (e.g. `egui`).
/// Returns `(font_bytes, ttc_collection_index)`.
pub fn load_cjk_font_bytes() -> Option<(Vec<u8>, u32)> {
    if let Ok(custom) = std::env::var("RUSTCRAFT_FONT") {
        let p = PathBuf::from(custom);
        if let Ok(bytes) = std::fs::read(&p) {
            return Some((bytes, 0));
        }
    }
    for &(path, index) in CJK_FONT_CANDIDATES {
        if let Ok(bytes) = std::fs::read(path) {
            return Some((bytes, index));
        }
    }
    None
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

        let latin_candidates: &[(&str, u32)] = &[
            ("/system/fonts/GoogleSans-Medium.ttf", 0),
            ("/system/fonts/GoogleSans-Regular.ttf", 0),
            (
                "/usr/share/fonts/truetype/google-sans/GoogleSans-Medium.ttf",
                0,
            ),
            (
                "/usr/share/fonts/truetype/google-sans/GoogleSans-Regular.ttf",
                0,
            ),
            ("/Library/Fonts/GoogleSans-Regular.ttf", 0),
            ("C:\\Windows\\Fonts\\GoogleSans-Regular.ttf", 0),
            ("/System/Library/Fonts/PingFang.ttc", 0),
            ("/System/Library/Fonts/Supplemental/PingFang.ttc", 0),
            ("C:\\Windows\\Fonts\\msyh.ttc", 0),
            ("C:\\Windows\\Fonts\\msyhl.ttc", 0),
            ("/usr/share/fonts/opentype/inter/Inter-Medium.otf", 0),
            ("/usr/share/fonts/opentype/inter/Inter-Regular.otf", 0),
            ("/system/fonts/Roboto-Regular.ttf", 0),
            ("C:\\Windows\\Fonts\\segoeui.ttf", 0),
        ];

        let cjk_candidates = CJK_FONT_CANDIDATES;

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

    fn get_or_rasterize_rgba(&mut self, ch: char, px_size: u16) -> Option<RasterizedGlyphBitmap> {
        let key = (ch, px_size);
        if let Some(cached) = self.cache.get(&key) {
            return Some(cached.clone());
        }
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
        let mut rgba = Vec::with_capacity(metrics.width * metrics.height * 4);
        for &cov in &bitmap {
            // Crisp contrast curve keeps thin CJK strokes sharp on small HUD labels while preserving AA edges.
            let a = if cov < 16 {
                0
            } else {
                ((cov as u32 * 285) / 255).min(255) as u8
            };
            rgba.extend_from_slice(&[255, 255, 255, a]);
        }
        let out = RasterizedGlyphBitmap {
            width: metrics.width as u32,
            height: metrics.height as u32,
            xmin: metrics.xmin,
            ymin: metrics.ymin,
            advance: metrics.advance_width,
            raster_px: px_size,
            rgba,
        };
        if self.cache.len() >= 4096 {
            self.cache.clear();
        }
        self.cache.insert(key, out.clone());
        Some(out)
    }
}

static FONT_ENGINE: OnceLock<Mutex<UnicodeFontEngine>> = OnceLock::new();

fn engine() -> &'static Mutex<UnicodeFontEngine> {
    FONT_ENGINE.get_or_init(|| Mutex::new(UnicodeFontEngine::load_system_font()))
}

/// Returns `true` if a system TrueType/OpenType Unicode font was loaded successfully.
pub fn has_unicode_font() -> bool {
    engine().lock().map(|e| e.has_any_font()).unwrap_or(false)
}

/// On-demand `fontdue` rasterization of any Unicode/CJK glyph into an RGBA8 bitmap for the GPU Glyph Atlas.
pub fn rasterize_glyph_rgba(ch: char) -> Option<RasterizedGlyphBitmap> {
    let mut eng = engine().lock().ok()?;
    if !eng.has_any_font() {
        return None;
    }
    eng.get_or_rasterize_rgba(ch, UNICODE_RASTER_PX)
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
    fn unicode_cjk_glyphs_rasterize_to_rgba_for_gpu_atlas() {
        if has_unicode_font() {
            let g = rasterize_glyph_rgba('中')
                .or_else(|| rasterize_glyph_rgba('A'))
                .expect("glyph");
            assert!(g.width > 0 && g.height > 0);
            assert_eq!(g.rgba.len(), (g.width * g.height * 4) as usize);
            assert!(g.advance > 0.0);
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
