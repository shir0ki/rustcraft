//! Dynamic 1024x1024 R8 glyph atlas shelf-packer and resource-pack font installer.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use rc_assets::{EnvTextureImage, VanillaFontSheets};
use crate::unicode_font;

use super::bitmap_tables::{
    ACCENTED_SHEET_ROWS, ASCII_SHEET_ROWS, NONLATIN_EUROPEAN_ROWS, glyph_5x7_proportional,
};
use super::json_parser::{
    FontInstallReport, FontProviderDef, font_bitmap_resource_path, parse_font_definition_json,
};

pub const GLYPH_ATLAS_SIZE: u32 = 1024;

/// Pending sub-rect RGBA8 upload for incremental `queue.write_texture` into the 1024x1024 GPU atlas.
pub struct GlyphAtlasUpload {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Cached glyph metrics in canonical Minecraft 8px-tall font units (`1.0` = 1 MC pixel).
#[derive(Copy, Clone, Debug)]
pub(super) struct CachedGlyph {
    /// Normalized `[u0, v0, u1, v1]` in the 1024x1024 GPU Glyph Atlas.
    pub(super) uv: [f32; 4],
    /// Horizontal offset from pen origin in MC pixels.
    pub(super) offset_x: f32,
    /// Vertical offset of quad bottom from `cy` in MC pixels.
    pub(super) offset_y_bot: f32,
    /// Quad width in MC pixels (`0.0` for whitespace).
    pub(super) quad_w: f32,
    /// Quad height in MC pixels (`0.0` for whitespace).
    pub(super) quad_h: f32,
    /// Horizontal cursor advance in MC pixels (includes Mojang's 1px inter-character gap).
    pub(super) advance: f32,
    /// True if this glyph came from an official JAR/resource-pack bitmap sheet.
    pub(super) from_sheet: bool,
}

struct ShelfPacker {
    cursor_x: u32,
    cursor_y: u32,
    shelf_h: u32,
    /// Protected vertical watermark below which dynamic glyphs are recycled on overflow,
    /// preserving pinned Vanilla/resource-pack bitmap sheet pixels in `[0..static_y)`.
    static_y: u32,
}

impl ShelfPacker {
    fn new() -> Self {
        Self {
            cursor_x: 1,
            cursor_y: 1,
            shelf_h: 0,
            static_y: 1,
        }
    }

    fn reset(&mut self) {
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.shelf_h = 0;
        self.static_y = 1;
    }

    fn lock_static_region(&mut self) {
        self.static_y = (self.cursor_y + self.shelf_h + 1).min(GLYPH_ATLAS_SIZE.saturating_sub(2));
        self.cursor_x = 1;
        self.cursor_y = self.static_y;
        self.shelf_h = 0;
    }

    fn reset_dynamic(&mut self) {
        self.cursor_x = 1;
        self.cursor_y = self.static_y;
        self.shelf_h = 0;
    }

    /// Allocates `(x, y)` with 1px transparent padding on all sides to prevent UV bleeding.
    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w == 0 || h == 0 || w + 2 > GLYPH_ATLAS_SIZE || h + 2 > GLYPH_ATLAS_SIZE {
            return None;
        }
        if self.cursor_x + w + 1 > GLYPH_ATLAS_SIZE {
            self.cursor_x = 1;
            self.cursor_y += self.shelf_h + 1;
            self.shelf_h = 0;
        }
        if self.cursor_y + h + 1 > GLYPH_ATLAS_SIZE {
            return None;
        }
        let pos = (self.cursor_x, self.cursor_y);
        self.cursor_x += w + 1;
        self.shelf_h = self.shelf_h.max(h);
        Some(pos)
    }
}

pub(super) struct GlyphAtlasState {
    packer: ShelfPacker,
    glyphs: HashMap<char, CachedGlyph>,
    /// Width buckets (rounded MC advance px -> list of printable ASCII chars) for `§k` obfuscation.
    obfuscate_buckets: HashMap<u8, Vec<char>>,
    pending_uploads: Vec<GlyphAtlasUpload>,
    full_clear_pending: bool,
    has_vanilla_sheets: bool,
    epoch: Instant,
}

impl GlyphAtlasState {
    fn new() -> Self {
        let mut s = Self {
            packer: ShelfPacker::new(),
            glyphs: HashMap::with_capacity(512),
            obfuscate_buckets: HashMap::new(),
            pending_uploads: Vec::new(),
            full_clear_pending: true,
            has_vanilla_sheets: false,
            epoch: Instant::now(),
        };
        // Pre-seed printable ASCII fallback glyphs so splash screen & unit tests work immediately.
        s.seed_procedural_ascii_fallback();
        s
    }

    fn register_obfuscate_char(&mut self, ch: char, advance: f32) {
        if ch.is_ascii_graphic() {
            let bucket = advance.round().clamp(1.0, 16.0) as u8;
            let list = self.obfuscate_buckets.entry(bucket).or_default();
            if !list.contains(&ch) {
                list.push(ch);
            }
        }
    }

    pub(super) fn pick_obfuscated(&self, ch: char, advance: f32, char_idx: usize) -> char {
        if ch.is_whitespace() {
            return ch;
        }
        let tick = (self.epoch.elapsed().as_millis() / 50) as usize; // 20 Hz Vanilla scramble
        let bucket = advance.round().clamp(1.0, 16.0) as u8;
        let pool = self
            .obfuscate_buckets
            .get(&bucket)
            .filter(|v| !v.is_empty())
            .or_else(|| self.obfuscate_buckets.get(&6))
            .or_else(|| self.obfuscate_buckets.values().find(|v| !v.is_empty()));
        if let Some(list) = pool {
            let hash = tick
                .wrapping_mul(2654435761)
                .wrapping_add(char_idx.wrapping_mul(2246822519))
                .wrapping_add((ch as usize).wrapping_mul(3266489917));
            list[hash % list.len()]
        } else {
            ch
        }
    }

    fn alloc_and_queue(&mut self, w: u32, h: u32, rgba: Vec<u8>) -> Option<[f32; 4]> {
        let (ax, ay) = match self.packer.alloc(w, h) {
            Some(pos) => pos,
            None => {
                // Atlas overflow recovery: recycle only dynamic glyphs below `static_y`
                // so pinned Vanilla/resource-pack bitmap sheet UVs stay intact.
                if self.packer.static_y > 1 {
                    self.packer.reset_dynamic();
                    self.glyphs.retain(|_, g| g.from_sheet);
                    let clear_h = GLYPH_ATLAS_SIZE.saturating_sub(self.packer.static_y);
                    if clear_h > 0 {
                        self.pending_uploads.push(GlyphAtlasUpload {
                            x: 0,
                            y: self.packer.static_y,
                            width: GLYPH_ATLAS_SIZE,
                            height: clear_h,
                            rgba: vec![0u8; (GLYPH_ATLAS_SIZE * clear_h * 4) as usize],
                        });
                    }
                } else {
                    self.packer.reset();
                    self.glyphs.retain(|_, g| g.from_sheet);
                    self.full_clear_pending = true;
                }
                self.packer.alloc(w, h)?
            }
        };
        self.pending_uploads.push(GlyphAtlasUpload {
            x: ax,
            y: ay,
            width: w,
            height: h,
            rgba,
        });
        let inv = 1.0 / GLYPH_ATLAS_SIZE as f32;
        Some([
            ax as f32 * inv,
            ay as f32 * inv,
            (ax + w) as f32 * inv,
            (ay + h) as f32 * inv,
        ])
    }

    /// Installs official Mojang `ascii.png`, `nonlatin_european.png`, and `accented.png` sheets.
    fn install_vanilla_sheets(&mut self, sheets: &VanillaFontSheets) {
        let has_any = sheets.ascii.is_some()
            || sheets.nonlatin_european.is_some()
            || sheets.accented.is_some();
        if !has_any {
            return;
        }
        self.packer.reset();
        self.glyphs.clear();
        self.obfuscate_buckets.clear();
        self.pending_uploads.clear();
        self.full_clear_pending = true;
        self.has_vanilla_sheets = true;

        if let Some(img) = &sheets.ascii {
            self.ingest_bitmap_sheet(img, &ASCII_SHEET_ROWS, 16, 8.0, 7.0, true);
        } else {
            self.seed_procedural_ascii_fallback();
        }
        if let Some(img) = &sheets.accented {
            self.ingest_bitmap_sheet(img, ACCENTED_SHEET_ROWS, 16, 12.0, 10.0, false);
        }
        if let Some(img) = &sheets.nonlatin_european {
            self.ingest_bitmap_sheet(img, NONLATIN_EUROPEAN_ROWS, 16, 8.0, 7.0, false);
        }
        self.packer.lock_static_region();
    }

    /// Slices a Mojang bitmap font sheet, auto-measuring each glyph's real pixel width
    /// (rightmost `alpha > 0` column) so narrow characters (`i`, `l`, `.`, `:`, `!`, `|`) pack tightly.
    fn ingest_bitmap_sheet(
        &mut self,
        img: &EnvTextureImage,
        rows: &[&str],
        cols: u32,
        target_height_mc: f32,
        ascent_mc: f32,
        overwrite: bool,
    ) {
        if img.width < cols || img.height == 0 || rows.is_empty() {
            return;
        }
        let cell_w = img.width / cols;
        // Official sheets may have more rows in the PNG than our mapped table; derive cell_h cleanly.
        let inferred_rows = if rows.len() == 16 && img.height == img.width {
            16
        } else {
            let square_cell = cell_w.max(1);
            let h_by_ratio =
                ((square_cell as f32 * (target_height_mc / 8.0)).round() as u32).max(1);
            if img.height >= h_by_ratio * rows.len() as u32 {
                img.height / h_by_ratio
            } else {
                rows.len() as u32
            }
        };
        let cell_h = (img.height / inferred_rows.max(1)).max(1);
        if cell_w == 0 || cell_h == 0 {
            return;
        }

        let scale_to_mc = target_height_mc / cell_h as f32;
        // Baseline sits at `cy - 3.5` in canonical MC font units (cap height 7, descender 1).
        let baseline_mc = -3.5f32;
        let offset_y_bot = baseline_mc + ascent_mc - target_height_mc;

        for (ry, row_str) in rows.iter().enumerate() {
            if (ry as u32 + 1) * cell_h > img.height {
                break;
            }
            for (cx, ch) in row_str.chars().take(cols as usize).enumerate() {
                if ch == '\0' {
                    continue;
                }
                if !overwrite && self.glyphs.contains_key(&ch) {
                    continue;
                }
                let src_x0 = cx as u32 * cell_w;
                let src_y0 = ry as u32 * cell_h;

                // Measure real rightmost opaque pixel column inside the cell (Mojang `getActualGlyphWidth`).
                let mut rightmost: Option<u32> = None;
                'scan: for lx in (0..cell_w).rev() {
                    for ly in 0..cell_h {
                        let px = src_x0 + lx;
                        let py = src_y0 + ly;
                        let idx = ((py * img.width + px) * 4 + 3) as usize;
                        if img.rgba.get(idx).copied().unwrap_or(0) > 8 {
                            rightmost = Some(lx);
                            break 'scan;
                        }
                    }
                }

                let Some(max_col) = rightmost else {
                    // Whitespace (e.g. `' '`): standard Mojang 4px space advance.
                    let adv = 4.0;
                    self.glyphs.insert(
                        ch,
                        CachedGlyph {
                            uv: [-1.0, -1.0, -1.0, -1.0],
                            offset_x: 0.0,
                            offset_y_bot: 0.0,
                            quad_w: 0.0,
                            quad_h: 0.0,
                            advance: adv,
                            from_sheet: true,
                        },
                    );
                    continue;
                };

                let crop_w = (max_col + 1).min(cell_w);
                let mut rgba = vec![0u8; (crop_w * cell_h * 4) as usize];
                for ly in 0..cell_h {
                    let src_row = (((src_y0 + ly) * img.width + src_x0) * 4) as usize;
                    let dst_row = (ly * crop_w * 4) as usize;
                    let row_bytes = (crop_w * 4) as usize;
                    if src_row + row_bytes <= img.rgba.len() {
                        rgba[dst_row..dst_row + row_bytes]
                            .copy_from_slice(&img.rgba[src_row..src_row + row_bytes]);
                    }
                }

                let Some(uv) = self.alloc_and_queue(crop_w, cell_h, rgba) else {
                    continue;
                };
                let glyph_w_mc = crop_w as f32 * scale_to_mc;
                // Mojang exact advance: ceil(actual_width_mc) + 1.0 inter-glyph gap.
                let advance = glyph_w_mc.ceil().max(1.0) + 1.0;
                self.glyphs.insert(
                    ch,
                    CachedGlyph {
                        uv,
                        offset_x: 0.0,
                        offset_y_bot,
                        quad_w: glyph_w_mc,
                        quad_h: target_height_mc,
                        advance,
                        from_sheet: true,
                    },
                );
                self.register_obfuscate_char(ch, advance);
            }
        }
    }

    /// Procedural crisp 5x7 fallback glyphs with proportional real-width trimming
    /// (used in unit tests / splash screen before `minecraft.jar` finishes loading).
    fn seed_procedural_ascii_fallback(&mut self) {
        self.glyphs.insert(
            ' ',
            CachedGlyph {
                uv: [-1.0, -1.0, -1.0, -1.0],
                offset_x: 0.0,
                offset_y_bot: 0.0,
                quad_w: 0.0,
                quad_h: 0.0,
                advance: 4.0,
                from_sheet: false,
            },
        );
        for code in 33u8..=126u8 {
            let ch = code as char;
            self.insert_procedural_glyph(ch);
        }
    }

    fn insert_procedural_glyph(&mut self, ch: char) -> Option<CachedGlyph> {
        let rows = glyph_5x7_proportional(ch);
        let mut min_x = 5usize;
        let mut max_x = 0usize;
        let mut any = false;
        for &bits in &rows {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    min_x = min_x.min(rx);
                    max_x = max_x.max(rx);
                    any = true;
                }
            }
        }
        if !any {
            let g = CachedGlyph {
                uv: [-1.0, -1.0, -1.0, -1.0],
                offset_x: 0.0,
                offset_y_bot: 0.0,
                quad_w: 0.0,
                quad_h: 0.0,
                advance: 4.0,
                from_sheet: false,
            };
            self.glyphs.insert(ch, g);
            return Some(g);
        }

        let crop_w = (max_x - min_x + 1) as u32;
        let crop_h = 7u32;
        let mut rgba = vec![0u8; (crop_w * crop_h * 4) as usize];
        for (ry, &bits) in rows.iter().enumerate() {
            for lx in 0..crop_w {
                let rx = min_x + lx as usize;
                if (bits & (1 << (4 - rx))) != 0 {
                    let idx = ((ry as u32 * crop_w + lx) * 4) as usize;
                    rgba[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        let uv = self.alloc_and_queue(crop_w, crop_h, rgba)?;
        let advance = crop_w as f32 + 1.0;
        let g = CachedGlyph {
            uv,
            offset_x: 0.0,
            offset_y_bot: -3.5,
            quad_w: crop_w as f32,
            quad_h: 7.0,
            advance,
            from_sheet: false,
        };
        self.glyphs.insert(ch, g);
        self.register_obfuscate_char(ch, advance);
        Some(g)
    }

    pub(super) fn get_or_insert(&mut self, ch: char) -> CachedGlyph {
        if let Some(&g) = self.glyphs.get(&ch) {
            return g;
        }
        if ch.is_whitespace() {
            let g = CachedGlyph {
                uv: [-1.0, -1.0, -1.0, -1.0],
                offset_x: 0.0,
                offset_y_bot: 0.0,
                quad_w: 0.0,
                quad_h: 0.0,
                advance: if ch == '\t' { 16.0 } else { 4.0 },
                from_sheet: false,
            };
            self.glyphs.insert(ch, g);
            return g;
        }
        // On-demand `fontdue` rasterization for CJK / Japanese / Korean / arbitrary Unicode!
        if let Some(rg) = unicode_font::rasterize_glyph_rgba(ch) {
            let mc_per_px = 9.0 / rg.raster_px.max(1) as f32;
            let advance = (rg.advance * mc_per_px).max(2.0);
            if rg.width == 0 || rg.height == 0 {
                let g = CachedGlyph {
                    uv: [-1.0, -1.0, -1.0, -1.0],
                    offset_x: 0.0,
                    offset_y_bot: 0.0,
                    quad_w: 0.0,
                    quad_h: 0.0,
                    advance,
                    from_sheet: false,
                };
                self.glyphs.insert(ch, g);
                return g;
            }
            if let Some(uv) = self.alloc_and_queue(rg.width, rg.height, rg.rgba) {
                let g = CachedGlyph {
                    uv,
                    offset_x: rg.xmin as f32 * mc_per_px,
                    offset_y_bot: -3.0 + rg.ymin as f32 * mc_per_px,
                    quad_w: rg.width as f32 * mc_per_px,
                    quad_h: rg.height as f32 * mc_per_px,
                    advance,
                    from_sheet: false,
                };
                self.glyphs.insert(ch, g);
                return g;
            }
        }
        // Final fallback if no system TTF font is installed in headless test environments.
        if let Some(g) = self.insert_procedural_glyph(ch) {
            return g;
        }
        CachedGlyph {
            uv: [-1.0, -1.0, -1.0, -1.0],
            offset_x: 0.0,
            offset_y_bot: 0.0,
            quad_w: 0.0,
            quad_h: 0.0,
            advance: 6.0,
            from_sheet: false,
        }
    }
}

static GLYPH_ATLAS: OnceLock<Mutex<GlyphAtlasState>> = OnceLock::new();

pub(super) fn atlas() -> &'static Mutex<GlyphAtlasState> {
    GLYPH_ATLAS.get_or_init(|| Mutex::new(GlyphAtlasState::new()))
}

impl GlyphAtlasState {
    fn install_space_provider(&mut self, advances: &[(char, f32)]) -> usize {
        let mut count = 0usize;
        for &(ch, advance) in advances {
            self.glyphs.insert(
                ch,
                CachedGlyph {
                    uv: [-1.0, -1.0, -1.0, -1.0],
                    offset_x: 0.0,
                    offset_y_bot: 0.0,
                    quad_w: 0.0,
                    quad_h: 0.0,
                    advance,
                    from_sheet: true,
                },
            );
            count += 1;
        }
        count
    }

    fn install_custom_bitmap_provider(
        &mut self,
        img: &EnvTextureImage,
        rows: &[String],
        target_height_mc: f32,
        ascent_mc: f32,
    ) -> usize {
        let row_count = rows.len() as u32;
        let cols = rows.first().map(|r| r.chars().count() as u32).unwrap_or(0);
        if row_count == 0 || cols == 0 || img.width < cols || img.height < row_count {
            log::warn!(
                "[font] custom bitmap image ({}x{}) too small for {}x{} grid",
                img.width,
                img.height,
                cols,
                row_count
            );
            return 0;
        }
        let cell_w = img.width / cols;
        let cell_h = img.height / row_count;
        if cell_w == 0 || cell_h == 0 {
            return 0;
        }
        let scale_to_mc = target_height_mc / cell_h as f32;
        let baseline_mc = -3.5f32;
        let offset_y_bot = baseline_mc + ascent_mc - target_height_mc;
        let mut installed = 0usize;

        for (ry, row_str) in rows.iter().enumerate() {
            for (cx, ch) in row_str.chars().take(cols as usize).enumerate() {
                if ch == '\0' {
                    continue;
                }
                let src_x0 = cx as u32 * cell_w;
                let src_y0 = ry as u32 * cell_h;
                let mut rightmost: Option<u32> = None;
                'scan: for lx in (0..cell_w).rev() {
                    for ly in 0..cell_h {
                        let px = src_x0 + lx;
                        let py = src_y0 + ly;
                        let idx = ((py * img.width + px) * 4 + 3) as usize;
                        if img.rgba.get(idx).copied().unwrap_or(0) > 8 {
                            rightmost = Some(lx);
                            break 'scan;
                        }
                    }
                }
                let Some(max_col) = rightmost else {
                    self.glyphs.insert(
                        ch,
                        CachedGlyph {
                            uv: [-1.0, -1.0, -1.0, -1.0],
                            offset_x: 0.0,
                            offset_y_bot: 0.0,
                            quad_w: 0.0,
                            quad_h: 0.0,
                            advance: 4.0,
                            from_sheet: true,
                        },
                    );
                    installed += 1;
                    continue;
                };
                let crop_w = (max_col + 1).min(cell_w);
                let mut rgba = vec![0u8; (crop_w * cell_h * 4) as usize];
                for ly in 0..cell_h {
                    let src_row = (((src_y0 + ly) * img.width + src_x0) * 4) as usize;
                    let dst_row = (ly * crop_w * 4) as usize;
                    let row_bytes = (crop_w * 4) as usize;
                    if src_row + row_bytes <= img.rgba.len() {
                        rgba[dst_row..dst_row + row_bytes]
                            .copy_from_slice(&img.rgba[src_row..src_row + row_bytes]);
                    }
                }
                let Some(uv) = self.alloc_and_queue(crop_w, cell_h, rgba) else {
                    log::warn!(
                        "[font] glyph atlas full while packing custom icon U+{:04X} ({crop_w}x{cell_h})",
                        ch as u32
                    );
                    continue;
                };
                let glyph_w_mc = crop_w as f32 * scale_to_mc;
                let advance = glyph_w_mc.ceil().max(1.0) + 1.0;
                self.glyphs.insert(
                    ch,
                    CachedGlyph {
                        uv,
                        offset_x: 0.0,
                        offset_y_bot,
                        quad_w: glyph_w_mc,
                        quad_h: target_height_mc,
                        advance,
                        from_sheet: true,
                    },
                );
                installed += 1;
            }
        }
        installed
    }
}

/// F24 (v104): Parse and install `bitmap` and `space` providers from a resource-pack
/// `font/default.json` into the live GPU Glyph Atlas using `load_texture` to fetch PNGs.
pub fn install_resource_pack_font_json<F>(
    json_str: &str,
    mut load_texture: F,
) -> Result<FontInstallReport, String>
where
    F: FnMut(&str) -> Option<EnvTextureImage>,
{
    let parsed = parse_font_definition_json(json_str)?;
    let mut report = FontInstallReport::default();
    let mut st = atlas()
        .lock()
        .map_err(|_| "glyph atlas mutex poisoned".to_owned())?;

    for provider in &parsed.providers {
        match provider {
            FontProviderDef::Space { advances } => {
                report.space_glyphs += st.install_space_provider(advances);
            }
            FontProviderDef::Bitmap {
                file,
                ascent,
                height,
                chars,
            } => {
                let rel_path = font_bitmap_resource_path(file);
                if let Some(img) = load_texture(&rel_path) {
                    report.bitmap_glyphs +=
                        st.install_custom_bitmap_provider(&img, chars, *height, *ascent);
                } else {
                    log::warn!("[font] missing resource-pack font bitmap texture '{rel_path}'");
                    report.missing_textures.push(rel_path);
                }
            }
        }
    }
    Ok(report)
}

fn decode_font_png_rgba(png_bytes: &[u8]) -> Result<EnvTextureImage, String> {
    const MAX_FONT_PNG_BUF_BYTES: usize = 64 * 1024 * 1024;
    let mut decoder = png::Decoder::new_with_limits(
        png_bytes,
        png::Limits {
            bytes: MAX_FONT_PNG_BUF_BYTES,
        },
    );
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("png header decode failed: {e}"))?;
    let out_len = reader.output_buffer_size();
    if out_len == 0 || out_len > MAX_FONT_PNG_BUF_BYTES {
        return Err(format!("font png buffer size {out_len} exceeds 64 MiB safety limit"));
    }
    let mut buf = vec![0u8; out_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("png frame decode failed: {e}"))?;
    let bytes = &buf[..info.buffer_size()];
    let px_count = (info.width as usize)
        .checked_mul(info.height as usize)
        .ok_or_else(|| "png dimensions overflow".to_owned())?;
    let mut rgba = vec![255u8; px_count * 4];
    match info.color_type {
        png::ColorType::Rgba => {
            if bytes.len() < px_count * 4 {
                return Err("truncated RGBA png buffer".to_owned());
            }
            rgba.copy_from_slice(&bytes[..px_count * 4]);
        }
        png::ColorType::Rgb => {
            if bytes.len() < px_count * 3 {
                return Err("truncated RGB png buffer".to_owned());
            }
            for i in 0..px_count {
                rgba[i * 4..i * 4 + 3].copy_from_slice(&bytes[i * 3..i * 3 + 3]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            if bytes.len() < px_count * 2 {
                return Err("truncated GrayscaleAlpha png buffer".to_owned());
            }
            for i in 0..px_count {
                let g = bytes[i * 2];
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
                rgba[i * 4 + 3] = bytes[i * 2 + 1];
            }
        }
        png::ColorType::Grayscale => {
            if bytes.len() < px_count {
                return Err("truncated Grayscale png buffer".to_owned());
            }
            for i in 0..px_count {
                let g = bytes[i];
                rgba[i * 4] = g;
                rgba[i * 4 + 1] = g;
                rgba[i * 4 + 2] = g;
            }
        }
        other => return Err(format!("unsupported png color type: {other:?}")),
    }
    Ok(EnvTextureImage {
        width: info.width,
        height: info.height,
        rgba,
    })
}

/// F24 (v104): Load and install `assets/minecraft/font/default.json` (and its referenced bitmap
/// sheets) from a [`rc_data::resource_pack::ResourcePackStack`] into the GPU Glyph Atlas.
#[allow(dead_code)]
pub fn install_resource_pack_default_font_from_stack(
    stack: &rc_data::resource_pack::ResourcePackStack,
    target_pack_format: u32,
    pack_archives: &HashMap<String, std::path::PathBuf>,
) -> Result<Option<FontInstallReport>, String> {
    let Some(hit) = stack.resolve(target_pack_format, "assets/minecraft/font/default.json") else {
        return Ok(None);
    };
    let Some(pack_path) = pack_archives.get(&hit.pack_id) else {
        return Err(format!(
            "resource pack archive '{}' not found for font/default.json",
            hit.pack_id
        ));
    };
    let Some(raw_bytes) = rc_assets::read_pack_asset_bytes(pack_path, &hit.resolved_path)
    else {
        return Err(format!(
            "failed to read '{}' from pack '{}'",
            hit.resolved_path, hit.pack_id
        ));
    };
    let json_str = std::str::from_utf8(&raw_bytes)
        .map_err(|e| format!("font/default.json is not valid UTF-8: {e}"))?;
    let report = install_resource_pack_font_json(json_str, |rel_path| {
        let tex_hit = stack.resolve(target_pack_format, rel_path)?;
        let tex_pack = pack_archives.get(&tex_hit.pack_id)?;
        let png_bytes = rc_assets::read_pack_asset_bytes(tex_pack, &tex_hit.resolved_path)?;
        match decode_font_png_rgba(&png_bytes) {
            Ok(img) => Some(img),
            Err(err) => {
                log::warn!("[font] failed to decode '{rel_path}': {err}");
                None
            }
        }
    })?;
    Ok(Some(report))
}

/// Installs Vanilla `ascii.png`, `nonlatin_european.png`, and `accented.png` from `minecraft.jar`
/// / `ResourcePackStack` into the 1024x1024 GPU Glyph Atlas.
pub fn install_vanilla_font_sheets(sheets: &VanillaFontSheets) {
    if let Ok(mut st) = atlas().lock() {
        st.install_vanilla_sheets(sheets);
    }
}

/// Drains pending incremental RGBA8 sub-rect uploads for `queue.write_texture` in `renderer/mod.rs`.
/// Returns `(full_clear_needed, uploads)`.
pub fn drain_glyph_atlas_uploads() -> (bool, Vec<GlyphAtlasUpload>) {
    let Ok(mut st) = atlas().lock() else {
        return (false, Vec::new());
    };
    let clear = st.full_clear_pending;
    st.full_clear_pending = false;
    let uploads = std::mem::take(&mut st.pending_uploads);
    (clear, uploads)
}
