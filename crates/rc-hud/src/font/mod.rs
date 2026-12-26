//! 1024x1024 Dynamic GPU Glyph Atlas text engine + authentic 9x9 pixel-art Minecraft HUD icons.
//!
//! - Loads official `ascii.png`, `nonlatin_european.png`, and `accented.png` from `minecraft.jar` /
//!   `ResourcePackStack` at runtime and auto-measures each glyph's true pixel width (`i`, `l`, `.`
//!   narrow kerning matching Vanilla Java 26.4.1 1:1).
//! - On-demand `fontdue` rasterization for CJK / arbitrary Unicode into the same 1024x1024
//!   `Rgba8Unorm` GPU atlas with incremental `queue.write_texture` uploads.
//! - Emits 1 textured quad per glyph (+ 1 drop-shadow quad), natively supporting 1px `0.25x`
//!   shadow, **Bold** (`§l` `+0.5px`), *Italic* (`§o` top shear), Underline (`§n`), Strikethrough
//!   (`§m`), Obfuscated (`§k` 20 Hz width-matched scramble), and `§0..f` / `§#RRGGBB` colors.

mod atlas;
mod bitmap_tables;
pub use bitmap_tables::glyph_5x7;
mod json_parser;
mod layout;

pub use atlas::{
    GLYPH_ATLAS_SIZE, GlyphAtlasUpload, drain_glyph_atlas_uploads,
    install_resource_pack_default_font_from_stack, install_resource_pack_font_json,
    install_vanilla_font_sheets,
};
pub use bitmap_tables::{
    ARMOR_MASK, BUBBLE_MASK, FLAME_MASK, HEART_HALF_MASK, HEART_MASK, HUNGER_HALF_MASK, HUNGER_MASK,
};
pub use json_parser::{
    FontInstallReport, FontProviderDef, ParsedFontDefinition, font_bitmap_resource_path,
    parse_font_definition_json,
};
pub use layout::{
    GlyphQuadMetrics, draw_armor_9x9, draw_bubble_9x9, draw_destroy_x_icon, draw_heart_9x9,
    draw_heart_9x9_tinted, draw_hunger_9x9, draw_icon_5x5, draw_splash_text_angled,
    draw_styled_spans, draw_styled_spans_centered, draw_styled_spans_fitted_centered,
    draw_styled_spans_fitted_left, draw_text_centered, draw_text_fitted_centered,
    draw_text_fitted_left, draw_text_left, draw_text_outlined_centered, draw_text_right,
    glyph_advance_mc, lookup_glyph_quad, measure_line_width_mc, parse_hex_color, push_rect,
    styled_spans_width, wrap_styled_spans_lines, text_width, wrap_styled_spans_ndc, wrap_text_lines_mc,
};

#[cfg(test)]
mod tests {
    use super::*;
    use rc_assets::EnvTextureImage;

    #[test]
    fn hex_color_parses_1_16_rgb_and_excluded_from_width() {
        let c = parse_hex_color("55ff55", 1.0).expect("valid hex");
        assert!((c[0] - 85.0 / 255.0).abs() < 1e-3);
        assert!((c[1] - 1.0).abs() < 1e-3);
        assert!((text_width("§#55ff55HI", 0.01, 1.0) - text_width("HI", 0.01, 1.0)).abs() < 1e-6);
    }

    #[test]
    fn proportional_kerning_and_single_quad_vertex_budget() {
        // `i`, `l`, `.` must be strictly narrower than `W`
        let wi = text_width("i", 0.01, 1.0);
        let wl = text_width("l", 0.01, 1.0);
        let wdot = text_width(".", 0.01, 1.0);
        let ww = text_width("W", 0.01, 1.0);
        assert!(wi < ww && wl < ww && wdot < ww);

        // Single glyph with drop shadow = 2 quads = 12 vertices (vs. 100+ with push_rect!)
        let mut verts = Vec::new();
        draw_text_left(&mut verts, "A", 0.0, 0.0, 0.01, 1.0, [1.0; 4]);
        assert_eq!(verts.len(), 12);
        assert!(verts[0].uv[0] >= 0.0 && verts[0].uv[1] >= 0.0);

        // Bold + Italic + Underline + Strikethrough + Obfuscated all emit clean quads
        let mut styled = Vec::new();
        draw_text_left(
            &mut styled,
            "§l§o§n§mHi§r §kAB",
            0.0,
            0.0,
            0.01,
            1.0,
            [1.0; 4],
        );
        assert!(styled.len() >= 48);
        assert!(text_width("§lAB", 0.01, 1.0) > text_width("AB", 0.01, 1.0));
    }

    #[test]
    fn wrap_text_lines_mc_respects_width_and_newlines() {
        let lines = wrap_text_lines_mc("Hello World\nSecond", 40.0);
        assert!(lines.len() >= 3, "expected wrapped lines, got {lines:?}");
        assert_eq!(lines.last().map(String::as_str), Some("Second"));
        let metrics = lookup_glyph_quad('A');
        assert!(metrics.advance > 0.0 && metrics.quad_h > 0.0);
    }

    #[test]
    fn parse_and_install_resource_pack_bitmap_and_space_icon_font() {
        let json = r#"{
            "providers": [
                {
                    "type": "space",
                    "advances": {
                        "\uE900": -8,
                        "\uE901": 6.5
                    }
                },
                {
                    "type": "bitmap",
                    "file": "serverpack:hud/badges.png",
                    "ascent": 9,
                    "height": 12,
                    "chars": [
                        "\uE910\uE911"
                    ]
                },
                {
                    "type": "reference",
                    "id": "minecraft:include/default"
                }
            ]
        }"#;
        let parsed = parse_font_definition_json(json).expect("valid font/default.json");
        assert_eq!(parsed.providers.len(), 2);
        assert_eq!(parsed.skipped_providers, 1);
        assert_eq!(
            font_bitmap_resource_path("serverpack:hud/badges.png"),
            "assets/serverpack/textures/hud/badges.png"
        );

        // 16x8 PNG containing two 8x8 icon cells (cell 0 opaque 6px wide, cell 1 opaque 8px wide)
        let mut rgba = vec![0u8; 16 * 8 * 4];
        for y in 0..8usize {
            for x in 0..6usize {
                let i = (y * 16 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[255, 200, 40, 255]);
            }
            for x in 8..16usize {
                let i = (y * 16 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[80, 220, 255, 255]);
            }
        }
        let sheet = EnvTextureImage {
            width: 16,
            height: 8,
            rgba,
        };
        let report = install_resource_pack_font_json(json, |path| {
            (path == "assets/serverpack/textures/hud/badges.png").then(|| sheet.clone())
        })
        .expect("install succeeded");
        assert_eq!(report.space_glyphs, 2);
        assert_eq!(report.bitmap_glyphs, 2);
        assert!(report.missing_textures.is_empty());

        let neg_space = lookup_glyph_quad('\u{E900}');
        assert_eq!(neg_space.quad_w, 0.0);
        assert!((neg_space.advance - (-8.0)).abs() < 1e-5);

        let pos_space = lookup_glyph_quad('\u{E901}');
        assert!((pos_space.advance - 6.5).abs() < 1e-5);

        let icon0 = lookup_glyph_quad('\u{E910}');
        assert!(icon0.uv[0] >= 0.0);
        assert!((icon0.quad_h - 12.0).abs() < 1e-5);
        assert!(
            (icon0.quad_w - 9.0).abs() < 1e-4,
            "6px * (12/8) = 9.0 MC px"
        );
        assert!((icon0.advance - 10.0).abs() < 1e-4);
    }

    #[test]
    fn parse_font_definition_json_rejects_invalid_payload() {
        assert!(parse_font_definition_json("{}").is_err());
        assert!(parse_font_definition_json("not-json").is_err());
    }
}
