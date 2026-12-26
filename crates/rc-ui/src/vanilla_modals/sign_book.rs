//! Vanilla 4-line Sign Editor and Book & Quill viewer overlays.


use super::VanillaModalState;
use rc_hud::vanilla_ui_sprites::draw_vanilla_button;
use rc_inventory::HudSpriteTiles;
use rc_hud::{HudTexVertex, HudVertex, push_tiled_gui_sprite};
use crate::font::{draw_text_fitted_centered, draw_text_fitted_left, push_rect};
use crate::{UiAction, UiHitbox};

/// N25 (v194): Extract wood type identifier from a Minecraft block registry name.
pub fn detect_sign_wood_type(block_name: &str) -> &'static str {
    let low = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
    for wood in [
        "pale_oak", "dark_oak", "spruce", "birch", "jungle", "acacia", "mangrove", "cherry",
        "bamboo", "crimson", "warped", "oak",
    ] {
        if low.contains(wood) {
            return wood;
        }
    }
    "oak"
}

/// N25 (v194): Vanilla 90px visual width estimator for sign lines (CJK=8px, ASCII=5px).
pub fn sign_line_visual_width(line: &str) -> usize {
    line.chars().map(|c| if c.is_ascii() { 5 } else { 8 }).sum()
}

fn sign_wood_tint_and_label(wood: &str) -> ([f32; 4], &'static str) {
    match wood {
        "spruce" => ([0.56, 0.42, 0.28, 0.98], "云杉木"),
        "birch" => ([0.92, 0.86, 0.68, 0.98], "白桦木"),
        "jungle" => ([0.78, 0.56, 0.42, 0.98], "丛林木"),
        "acacia" => ([0.82, 0.46, 0.26, 0.98], "金合欢木"),
        "dark_oak" => ([0.36, 0.24, 0.16, 0.98], "深色橡木"),
        "mangrove" => ([0.62, 0.26, 0.24, 0.98], "红树木"),
        "cherry" => ([0.96, 0.78, 0.82, 0.98], "樱花木"),
        "bamboo" => ([0.88, 0.78, 0.38, 0.98], "竹木"),
        "crimson" => ([0.56, 0.22, 0.36, 0.98], "绯红木"),
        "warped" => ([0.22, 0.54, 0.52, 0.98], "诡异木"),
        "pale_oak" => ([0.88, 0.86, 0.84, 0.98], "苍白橡木"),
        _ => ([0.86, 0.72, 0.50, 0.98], "橡木"),
    }
}

/// N25 (v194): Draw the dual-sided 4-line Sign Editor modal with wood-type board tinting,
/// Up/Down/Enter line switching, 90px width indicator, and clickable Done button.
pub fn draw_sign_editor_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    ime_preedit: &str,
    aspect: f32,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(6);
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.58]);
    let (board_tint, wood_zh) = sign_wood_tint_and_label(&state.sign_wood_type);
    let side_zh = if state.sign_is_front {
        "正面"
    } else {
        "背面"
    };
    let heading = format!("编辑{wood_zh}告示牌（{side_zh}）");
    draw_text_fitted_centered(
        top_out,
        &heading,
        0.0,
        0.58,
        1.10,
        0.0086,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let (x0, y0, x1, y1) = (-0.54, -0.22, 0.54, 0.44);
    push_rect(
        bg_out,
        x0 - 0.014,
        y0 - 0.014,
        x1 + 0.014,
        y1 + 0.014,
        [0.16, 0.11, 0.06, 0.98],
    );
    push_rect(bg_out, x0, y0, x1, y1, board_tint);
    for r in 1..4 {
        let plank_y = y0 + (y1 - y0) * (r as f32 / 4.0);
        push_rect(
            bg_out,
            x0,
            plank_y - 0.003,
            x1,
            plank_y + 0.003,
            [0.0, 0.0, 0.0, 0.16],
        );
    }

    let is_dark_wood = matches!(
        state.sign_wood_type.as_str(),
        "dark_oak" | "crimson" | "spruce" | "mangrove"
    );
    let text_col = if state.sign_glowing {
        [0.95, 1.0, 0.85, 1.0]
    } else if is_dark_wood {
        [0.94, 0.92, 0.88, 1.0]
    } else {
        [0.10, 0.07, 0.04, 1.0]
    };

    for i in 0..4 {
        let ly = 0.32 - (i as f32) * 0.145;
        let row_y0 = ly - 0.055;
        let row_y1 = ly + 0.055;
        if i == state.sign_active_line {
            push_rect(
                bg_out,
                x0 + 0.04,
                row_y0,
                x1 - 0.04,
                row_y1,
                [1.0, 0.94, 0.55, 0.28],
            );
        }
        hitboxes.push(UiHitbox {
            x0: x0 + 0.04,
            y0: row_y0,
            x1: x1 - 0.04,
            y1: row_y1,
            action: UiAction::SignSelectLine(i),
        });
        let display = if i == state.sign_active_line {
            if !ime_preedit.is_empty() {
                format!(
                    "{}{}_",
                    state.sign_lines[i],
                    crate::multiplayer_hud::format_ime_preedit_inline(ime_preedit)
                )
            } else {
                format!("{}_", state.sign_lines[i])
            }
        } else {
            state.sign_lines[i].clone()
        };
        if state.sign_glowing {
            draw_text_fitted_centered(
                top_out,
                &display,
                0.004,
                ly - 0.004,
                0.92,
                0.0078,
                safe_aspect,
                [0.15, 0.65, 0.45, 0.92],
            );
        }
        draw_text_fitted_centered(
            top_out,
            &display,
            0.0,
            ly,
            0.92,
            0.0078,
            safe_aspect,
            text_col,
        );
    }

    // Done button (official Vanilla 9-slice button sprite)
    let (bx0, by0, bx1, by1) = (-0.24, -0.44, 0.24, -0.32);
    let px = crate::theme::vanilla_gui_px() / safe_aspect;
    draw_vanilla_button(bg_out, tex_out, bx0, by0, bx1, by1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
    draw_text_fitted_centered(
        top_out,
        "完成",
        0.0,
        (by0 + by1) * 0.5,
        0.42,
        0.0068,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    hitboxes.push(UiHitbox {
        x0: bx0,
        y0: by0,
        x1: bx1,
        y1: by1,
        action: UiAction::SignDone,
    });

    draw_text_fitted_centered(
        top_out,
        "上下方向键 / Enter 换行 • ESC 或点击完成发送更新",
        0.0,
        -0.54,
        1.12,
        0.0052,
        safe_aspect,
        [0.86, 0.88, 0.92, 0.95],
    );
    hitboxes
}

/// Extracted book page clickable action from a JSON text component (`run_command` / `change_page`).
#[derive(Clone, Debug)]
enum BookClickAction {
    RunCommand(String),
    ChangePage(usize),
}

/// Extract clickable JSON component action (`clickEvent` / `click_event`) if present on a page.
fn extract_json_str_after_colon(s: &str) -> Option<String> {
    let colon = s.find(':')?;
    let after = s[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(esc) = chars.next() {
                out.push(esc);
            }
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn slice_enclosing_json_obj_tail(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                if depth == 0 {
                    return &s[..i];
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    s
}

fn extract_book_page_click_events(raw_page: &str) -> Vec<(String, BookClickAction)> {
    let trimmed = raw_page.trim();
    if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cursor = trimmed;
    while let Some(pos) = cursor.find("\"action\"") {
        let rest = &cursor[pos + 8..];
        let obj_scope = slice_enclosing_json_obj_tail(rest);
        let action_val = extract_json_str_after_colon(obj_scope);
        match action_val.as_deref() {
            Some("run_command") => {
                if let Some(vpos) = obj_scope
                    .find("\"value\"")
                    .or_else(|| obj_scope.find("\"command\""))
                {
                    if let Some(cmd) = extract_json_str_after_colon(&obj_scope[vpos..]) {
                        if !cmd.is_empty() {
                            out.push((format!("执行: {cmd}"), BookClickAction::RunCommand(cmd)));
                        }
                    }
                }
            }
            Some("change_page") => {
                if let Some(vpos) = obj_scope
                    .find("\"value\"")
                    .or_else(|| obj_scope.find("\"page\""))
                {
                    let after = &obj_scope[vpos..];
                    if let Some(colon) = after.find(':') {
                        let num_str: String = after[colon + 1..]
                            .chars()
                            .skip_while(|c| c.is_whitespace() || *c == '"')
                            .take_while(|c| c.is_ascii_digit())
                            .collect();
                        if let Ok(page_num) = num_str.parse::<usize>() {
                            if page_num > 0 {
                                out.push((
                                    format!("跳转到第 {page_num} 页"),
                                    BookClickAction::ChangePage(page_num - 1),
                                ));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        cursor = &cursor[pos + 8..];
        if out.len() >= 3 {
            break;
        }
    }
    out
}

/// Look up the N-th `run_command` click event on a JSON book page.
pub fn extract_book_page_command_at(raw_page: &str, idx: usize) -> Option<String> {
    extract_book_page_click_events(raw_page)
        .into_iter()
        .filter_map(|(_, act)| match act {
            BookClickAction::RunCommand(cmd) => Some(cmd),
            BookClickAction::ChangePage(_) => None,
        })
        .nth(idx)
}

/// N25 (v194): Draw the Book & Quill / Written Book / Lectern parchment page viewer (`book.png`)
/// with `v89` rich-text rendering, clickable `run_command`/`change_page`, Lectern "Take Book"
/// (`ContainerButtonClick(3)`), and multi-page edit + sign (`EditBook`).
pub fn draw_book_viewer_overlay(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    ime_preedit: &str,
    aspect: f32,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(12);
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.56]);

    // Centered parchment page panel (`book.png`, 146x180 aspect)
    let page_h = 1.18f32;
    let page_w = (page_h * (146.0 / 180.0)) / safe_aspect;
    let (x0, y0, x1, y1) = (-page_w * 0.5, -0.50, page_w * 0.5, 0.68);
    if let Some(spr) = hud_sprites.book_panel.as_ref() {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0, 1.0, 1.0]);
    } else {
        push_rect(
            bg_out,
            x0 - 0.015,
            y0 - 0.015,
            x1 + 0.015,
            y1 + 0.015,
            [0.34, 0.22, 0.12, 0.98],
        );
        push_rect(bg_out, x0, y0, x1, y1, [0.95, 0.91, 0.78, 0.98]);
    }

    let total = state.book_pages.len().max(1);
    let cur = state.book_page_idx.min(total - 1);

    if state.book_editable && state.book_signing {
        draw_text_fitted_centered(
            top_out,
            "输入书名：",
            0.0,
            0.44,
            page_w * 0.8,
            0.0072,
            safe_aspect,
            [0.16, 0.11, 0.07, 1.0],
        );
        push_rect(
            bg_out,
            x0 + 0.05,
            0.24,
            x1 - 0.05,
            0.36,
            [0.85, 0.80, 0.66, 0.92],
        );
        let title_disp = if !ime_preedit.is_empty() {
            format!(
                "{}{}_",
                state.book_title,
                crate::multiplayer_hud::format_ime_preedit_inline(ime_preedit)
            )
        } else {
            format!("{}_", state.book_title)
        };
        draw_text_fitted_centered(
            top_out,
            &title_disp,
            0.0,
            0.30,
            page_w * 0.78,
            0.0072,
            safe_aspect,
            [0.08, 0.05, 0.03, 1.0],
        );
        draw_text_fitted_centered(
            top_out,
            "注意：署名后书本将变为只读成书。",
            0.0,
            0.10,
            page_w * 0.82,
            0.0052,
            safe_aspect,
            [0.45, 0.22, 0.12, 0.95],
        );
        let px = crate::theme::vanilla_gui_px() / safe_aspect;
        let (sx0, sy0, sx1, sy1) = (x0, -0.66, -0.02, -0.54);
        draw_vanilla_button(bg_out, tex_out, sx0, sy0, sx1, sy1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
        draw_text_fitted_centered(
            top_out,
            "署名并合上",
            (sx0 + sx1) * 0.5,
            (sy0 + sy1) * 0.5,
            sx1 - sx0 - 0.02,
            0.0058,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: sx0,
            y0: sy0,
            x1: sx1,
            y1: sy1,
            action: UiAction::BookSignConfirm,
        });

        let (cx0, cy0, cx1, cy1) = (0.02, -0.66, x1, -0.54);
        draw_vanilla_button(bg_out, tex_out, cx0, cy0, cx1, cy1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
        draw_text_fitted_centered(
            top_out,
            "取消",
            (cx0 + cx1) * 0.5,
            (cy0 + cy1) * 0.5,
            cx1 - cx0 - 0.02,
            0.0058,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: cx0,
            y0: cy0,
            x1: cx1,
            y1: cy1,
            action: UiAction::BookSignCancel,
        });
        return hitboxes;
    }

    let page_header = format!("第 {} / {} 页", cur + 1, total);
    draw_text_fitted_left(
        top_out,
        &page_header,
        x0 + page_w * 0.14,
        y1 - 0.10,
        page_w * 0.72,
        0.0050,
        safe_aspect,
        [0.38, 0.28, 0.18, 0.95],
    );
    if !state.book_title.is_empty() && !state.book_editable {
        draw_text_fitted_centered(
            top_out,
            &state.book_title,
            0.0,
            y1 - 0.17,
            page_w * 0.78,
            0.0064,
            safe_aspect,
            [0.18, 0.11, 0.06, 1.0],
        );
    }

    let raw_page = state.book_pages.get(cur).map(|s| s.as_str()).unwrap_or("");
    let mut y_line = y1 - 0.25;
    let body_w = (page_w * 0.76).max(0.20);
    if !state.book_editable {
        // R59 (v59): Render written book pages with full rich-text StyledTextSpan colors & formatting
        let comp = rc_proto::text_component::parse_legacy_or_json_component(raw_page);
        let base_style = rc_proto::text_component::TextStyle {
            color: Some([30, 20, 10, 255]), // Dark parchment ink default
            ..Default::default()
        };
        let spans = rc_proto::text_component::flatten_text_component_with_base_style(
            &comp,
            &base_style,
            &|_| None,
        );
        let wrapped = crate::font::wrap_styled_spans_ndc(&spans, body_w, 0.0050, safe_aspect);
        for line in wrapped {
            if y_line <= y0 + 0.22 {
                break;
            }
            crate::font::draw_styled_spans(
                top_out,
                &line,
                x0 + page_w * 0.12,
                y_line,
                0.0050,
                safe_aspect,
                1.0,
            );
            y_line -= 0.058;
        }
    } else {
        // Book & Quill editable page with live R56 IME underlined preedit
        let rendered_text = if !ime_preedit.is_empty() {
            format!(
                "{raw_page}{}_",
                crate::multiplayer_hud::format_ime_preedit_inline(ime_preedit)
            )
        } else {
            format!("{raw_page}_")
        };
        let max_line_chars = 24usize;
        for para in rendered_text.split('\n') {
            let mut buf = String::new();
            for ch in para.chars() {
                buf.push(ch);
                if buf.chars().count() >= max_line_chars && !buf.ends_with('§') {
                    if y_line > y0 + 0.22 {
                        draw_text_fitted_left(
                            top_out,
                            &buf,
                            x0 + page_w * 0.12,
                            y_line,
                            body_w,
                            0.0050,
                            safe_aspect,
                            [0.12, 0.08, 0.04, 1.0],
                        );
                        y_line -= 0.058;
                    }
                    buf.clear();
                }
            }
            if (!buf.is_empty() || para.is_empty()) && y_line > y0 + 0.22 {
                draw_text_fitted_left(
                    top_out,
                    &buf,
                    x0 + page_w * 0.12,
                    y_line,
                    body_w,
                    0.0050,
                    safe_aspect,
                    [0.12, 0.08, 0.04, 1.0],
                );
                y_line -= 0.058;
            }
        }
    }

    if !state.book_editable {
        let clicks = extract_book_page_click_events(raw_page);
        let mut cy = y0 + 0.21;
        let mut cmd_idx = 0usize;
        for (label, act) in clicks {
            let (lx0, ly0, lx1, ly1) = (
                x0 + page_w * 0.12,
                cy - 0.025,
                x1 - page_w * 0.12,
                cy + 0.025,
            );
            push_rect(bg_out, lx0, ly0, lx1, ly1, [0.16, 0.34, 0.62, 0.22]);
            draw_text_fitted_left(
                top_out,
                &label,
                lx0 + 0.01,
                cy,
                0.0046,
                safe_aspect,
                (lx1 - lx0) - 0.02,
                [0.10, 0.24, 0.64, 1.0],
            );
            let ui_act = match act {
                BookClickAction::RunCommand(_) => {
                    let i = cmd_idx;
                    cmd_idx += 1;
                    UiAction::BookClickCommand(i)
                }
                BookClickAction::ChangePage(p) => UiAction::BookSetPage(p),
            };
            hitboxes.push(UiHitbox {
                x0: lx0,
                y0: ly0,
                x1: lx1,
                y1: ly1,
                action: ui_act,
            });
            cy += 0.058;
        }
    }

    if cur > 0 {
        let (px0, py0, px1, py1) = (x0 + page_w * 0.12, y0 + 0.06, x0 + page_w * 0.38, y0 + 0.14);
        push_rect(bg_out, px0, py0, px1, py1, [0.76, 0.66, 0.48, 0.85]);
        draw_text_fitted_centered(
            top_out,
            "< 上一页",
            (px0 + px1) * 0.5,
            (py0 + py1) * 0.5,
            px1 - px0 - 0.01,
            0.0048,
            safe_aspect,
            [0.18, 0.10, 0.04, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: px0,
            y0: py0,
            x1: px1,
            y1: py1,
            action: UiAction::BookPrevPage,
        });
    }
    if cur + 1 < total || state.book_editable {
        let (nx0, ny0, nx1, ny1) = (x1 - page_w * 0.38, y0 + 0.06, x1 - page_w * 0.12, y0 + 0.14);
        push_rect(bg_out, nx0, ny0, nx1, ny1, [0.76, 0.66, 0.48, 0.85]);
        let next_lbl = if cur + 1 < total {
            "下一页 >"
        } else {
            "+ 新页"
        };
        let next_act = if cur + 1 < total {
            UiAction::BookNextPage
        } else {
            UiAction::BookAddPage
        };
        draw_text_fitted_centered(
            top_out,
            next_lbl,
            (nx0 + nx1) * 0.5,
            (ny0 + ny1) * 0.5,
            nx1 - nx0 - 0.01,
            0.0048,
            safe_aspect,
            [0.18, 0.10, 0.04, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: nx0,
            y0: ny0,
            x1: nx1,
            y1: ny1,
            action: next_act,
        });
    }

    let px = crate::theme::vanilla_gui_px() / safe_aspect;
    if state.book_lectern_window_id.is_some() {
        let (tx0, ty0, tx1, ty1) = (x0, -0.66, -0.02, -0.54);
        draw_vanilla_button(bg_out, tex_out, tx0, ty0, tx1, ty1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
        draw_text_fitted_centered(
            top_out,
            "取下书",
            (tx0 + tx1) * 0.5,
            (ty0 + ty1) * 0.5,
            tx1 - tx0 - 0.02,
            0.0058,
            safe_aspect,
            [1.0, 0.96, 0.88, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: tx0,
            y0: ty0,
            x1: tx1,
            y1: ty1,
            action: UiAction::LecternTakeBook,
        });

        let (dx0, dy0, dx1, dy1) = (0.02, -0.66, x1, -0.54);
        draw_vanilla_button(bg_out, tex_out, dx0, dy0, dx1, dy1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
        draw_text_fitted_centered(
            top_out,
            "完成",
            (dx0 + dx1) * 0.5,
            (dy0 + dy1) * 0.5,
            dx1 - dx0 - 0.02,
            0.0058,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: dx0,
            y0: dy0,
            x1: dx1,
            y1: dy1,
            action: UiAction::BookClose,
        });
    } else if state.book_editable {
        let (sx0, sy0, sx1, sy1) = (x0, -0.66, -0.02, -0.54);
        draw_vanilla_button(bg_out, tex_out, sx0, sy0, sx1, sy1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
        draw_text_fitted_centered(
            top_out,
            "署名...",
            (sx0 + sx1) * 0.5,
            (sy0 + sy1) * 0.5,
            sx1 - sx0 - 0.02,
            0.0058,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: sx0,
            y0: sy0,
            x1: sx1,
            y1: sy1,
            action: UiAction::BookStartSign,
        });

        let (dx0, dy0, dx1, dy1) = (0.02, -0.66, x1, -0.54);
        draw_vanilla_button(bg_out, tex_out, dx0, dy0, dx1, dy1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
        draw_text_fitted_centered(
            top_out,
            "完成保存",
            (dx0 + dx1) * 0.5,
            (dy0 + dy1) * 0.5,
            dx1 - dx0 - 0.02,
            0.0058,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: dx0,
            y0: dy0,
            x1: dx1,
            y1: dy1,
            action: UiAction::BookSaveDone,
        });
    } else {
        let (dx0, dy0, dx1, dy1) = (-0.22, -0.66, 0.22, -0.54);
        draw_vanilla_button(bg_out, tex_out, dx0, dy0, dx1, dy1, hud_sprites, false, false, px, [1.0, 1.0, 1.0]);
        draw_text_fitted_centered(
            top_out,
            "完成",
            0.0,
            (dy0 + dy1) * 0.5,
            0.40,
            0.0058,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: dx0,
            y0: dy0,
            x1: dx1,
            y1: dy1,
            action: UiAction::BookClose,
        });
    }

    hitboxes
}

