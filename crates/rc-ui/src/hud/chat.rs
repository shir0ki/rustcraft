//! Rich-text chat overlay, Brigadier command highlighting & chat filtering.

use crate::font::{draw_text_left, push_rect};
use crate::theme::UiTheme;
use rc_hud::HudVertex;

/// Structured rich-text chat entry passed from the frame snapshot into the HUD chat renderer.
#[derive(Clone, Debug)]
pub struct ChatLineView {
    pub plain: String,
    pub spans: Vec<rc_proto::text_component::StyledTextSpan>,
    pub alpha: f32,
    pub trust: rc_proto::ChatTrustKind,
}

/// Runtime chat appearance & filtering configuration from Vanilla Chat Settings.
#[derive(Copy, Clone, Debug)]
pub struct ChatRenderConfig {
    /// `0 = Shown`, `1 = Commands Only`, `2 = Hidden`
    pub visibility: u8,
    /// `10..=100`%
    pub text_opacity: u8,
    /// `0..=100`%
    pub bg_opacity: u8,
    /// `0..=100`%
    pub line_spacing: u8,
    /// Vanilla Chat Settings -> Chat Colors (when false, strips span colors to plain white)
    pub chat_colors: bool,
}

impl Default for ChatRenderConfig {
    fn default() -> Self {
        Self {
            visibility: 0,
            text_opacity: 100,
            bg_opacity: 50,
            line_spacing: 0,
            chat_colors: true,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn append_chat_overlay(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    messages: &[ChatLineView],
    chat_open: bool,
    chat_input: &str,
    chat_suggestions: &[String],
    chat_suggestion_idx: usize,
    chat_scroll: usize,
    elapsed_secs: f32,
    theme: UiTheme,
) {
    append_chat_overlay_configured(
        out,
        aspect,
        messages,
        chat_open,
        chat_input,
        chat_suggestions,
        chat_suggestion_idx,
        chat_scroll,
        elapsed_secs,
        theme,
        ChatRenderConfig::default(),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn append_chat_overlay_configured(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    messages: &[ChatLineView],
    chat_open: bool,
    chat_input: &str,
    chat_suggestions: &[String],
    chat_suggestion_idx: usize,
    chat_scroll: usize,
    elapsed_secs: f32,
    theme: UiTheme,
    cfg: ChatRenderConfig,
) {
    let mut ignored = Vec::new();
    append_chat_overlay_interactive(
        out,
        aspect,
        messages,
        chat_open,
        chat_input,
        chat_suggestions,
        chat_suggestion_idx,
        chat_scroll,
        elapsed_secs,
        theme,
        cfg,
        (-2.0, -2.0),
        &mut ignored,
    );
}

/// R57 (v57): Interactive chat overlay that records ClickEvent/HoverEvent span hitboxes
/// and renders a Vanilla purple-bordered tooltip on hover when chat is open.
#[allow(clippy::too_many_arguments)]
pub fn append_chat_overlay_interactive(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    messages: &[ChatLineView],
    chat_open: bool,
    chat_input: &str,
    chat_suggestions: &[String],
    chat_suggestion_idx: usize,
    chat_scroll: usize,
    elapsed_secs: f32,
    theme: UiTheme,
    cfg: ChatRenderConfig,
    cursor_ndc: (f32, f32),
    chat_hits_out: &mut Vec<crate::multiplayer_hud::ChatSpanHitbox>,
) {
    if cfg.visibility == 2 && !chat_open {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let px_h = 0.0052;
    let spacing_mult = 1.0 + (cfg.line_spacing.min(100) as f32 / 100.0) * 0.65;
    let line_h = px_h * 10.5 * spacing_mult;
    let left_x = -0.96;
    let box_w = if theme == UiTheme::Bedrock {
        1.04
    } else {
        0.96
    };
    let wrap_max_w = (box_w - 0.036_f32).max(0.32);
    // Java Edition: classic bottom-left chat; Bedrock Edition: upper-left chat (clear of touch stick)
    let base_y = if theme == UiTheme::Bedrock {
        0.06
    } else {
        -0.58
    };

    // Expand messages into pixel-width-wrapped visual lines (oldest -> newest)
    let mut wrapped_lines: Vec<(
        Vec<rc_proto::text_component::StyledTextSpan>,
        f32,
        rc_proto::ChatTrustKind,
    )> = Vec::with_capacity(messages.len() * 2);
    for msg in messages {
        if !(chat_open || msg.alpha > 0.02) {
            continue;
        }
        if cfg.visibility == 1 && !chat_open && msg.plain.trim_start().starts_with('<') {
            continue;
        }
        let mut source_spans = if !msg.spans.is_empty() {
            msg.spans.clone()
        } else {
            rc_config::i18n::flatten_text_or_component(&msg.plain, None)
        };
        if !cfg.chat_colors {
            for sp in &mut source_spans {
                sp.color_srgb = [255, 255, 255, 255];
                sp.color_linear = [1.0, 1.0, 1.0, 1.0];
            }
        }
        let lines =
            crate::font::wrap_styled_spans_ndc(&source_spans, wrap_max_w, px_h, safe_aspect);
        for line in lines {
            wrapped_lines.push((line, msg.alpha, msg.trust));
        }
    }

    let max_rows = if chat_open { 10 } else { 8 };
    let total_lines = wrapped_lines.len();
    let max_scroll_lines = total_lines.saturating_sub(max_rows);
    let skip_n = if chat_open {
        chat_scroll.min(max_scroll_lines)
    } else {
        0
    };
    let visible: Vec<&(
        Vec<rc_proto::text_component::StyledTextSpan>,
        f32,
        rc_proto::ChatTrustKind,
    )> = wrapped_lines
        .iter()
        .rev()
        .skip(skip_n)
        .take(max_rows)
        .collect();

    let text_alpha_scale = (cfg.text_opacity.clamp(10, 100) as f32) / 100.0;
    let bg_alpha_scale = (cfg.bg_opacity.min(100) as f32) / 100.0;

    if !visible.is_empty() {
        let total_h = visible.len() as f32 * line_h + 0.025;
        let bg_alpha = (if chat_open { 0.85 } else { 0.72 }) * bg_alpha_scale;
        if bg_alpha > 0.01 {
            push_rect(
                out,
                left_x - 0.015,
                base_y,
                left_x + box_w,
                base_y + total_h,
                [0.0, 0.0, 0.0, bg_alpha],
            );
        }
        for (idx, (spans, alpha, trust)) in visible.iter().enumerate() {
            let a = (if chat_open { 0.96 } else { *alpha }) * text_alpha_scale;
            let cy = base_y + 0.016 + idx as f32 * line_h + line_h * 0.35;
            // 1.19.1+ Chat Trust / System indicator 2px left-edge color bar
            let trust_col = match trust {
                rc_proto::ChatTrustKind::Signed => [0.22, 0.84, 0.42, a],
                rc_proto::ChatTrustKind::Modified => [0.95, 0.62, 0.18, a],
                rc_proto::ChatTrustKind::Unsigned => [0.58, 0.62, 0.68, a * 0.90],
                rc_proto::ChatTrustKind::System => [0.28, 0.76, 0.98, a * 0.92],
            };
            push_rect(
                out,
                left_x - 0.015,
                cy - line_h * 0.42,
                left_x - 0.009,
                cy + line_h * 0.42,
                trust_col,
            );
            crate::font::draw_styled_spans(out, spans, left_x, cy, px_h, safe_aspect, a);
            if chat_open {
                let mut sx = left_x;
                for span in spans {
                    let sw = crate::font::styled_spans_width(
                        std::slice::from_ref(span),
                        px_h,
                        safe_aspect,
                    );
                    if (span.click_event.is_some() || span.hover_event.is_some()) && sw > 1e-4 {
                        chat_hits_out.push(crate::multiplayer_hud::ChatSpanHitbox {
                            x0: sx,
                            y0: cy - line_h * 0.48,
                            x1: sx + sw,
                            y1: cy + line_h * 0.48,
                            click_event: span.click_event.clone(),
                            hover_event: span.hover_event.clone(),
                        });
                    }
                    sx += sw;
                }
            }
        }
        if chat_open {
            if let Some(hovered) = chat_hits_out
                .iter()
                .rev()
                .find(|hb| hb.hover_event.is_some() && hb.contains(cursor_ndc.0, cursor_ndc.1))
            {
                if let Some(ref he) = hovered.hover_event {
                    crate::multiplayer_hud::draw_chat_hover_tooltip(
                        out,
                        he,
                        cursor_ndc,
                        safe_aspect,
                    );
                }
            }
        }
        // 1.19.1 Right-edge chat scrollbar when chat is open & wrapped history exceeds visible rows
        if chat_open && total_lines > max_rows {
            let frac = (skip_n as f32 / max_scroll_lines.max(1) as f32).clamp(0.0, 1.0);
            let track_x0 = left_x + box_w - 0.012;
            let track_x1 = left_x + box_w - 0.003;
            push_rect(
                out,
                track_x0,
                base_y + 0.006,
                track_x1,
                base_y + total_h - 0.006,
                [0.18, 0.20, 0.24, 0.72],
            );
            let thumb_h = ((max_rows as f32 / total_lines as f32) * (total_h - 0.016)).max(0.035);
            let thumb_y0 = base_y + 0.008 + frac * ((total_h - 0.016) - thumb_h).max(0.0);
            push_rect(
                out,
                track_x0,
                thumb_y0,
                track_x1,
                thumb_y0 + thumb_h,
                [0.76, 0.82, 0.90, 0.92],
            );
        }
    }

    if chat_open {
        let in_y0 = base_y - 0.085;
        let in_y1 = base_y - 0.018;
        push_rect(
            out,
            left_x - 0.015,
            in_y0,
            left_x + box_w,
            in_y1,
            [0.06, 0.09, 0.13, 0.88],
        );
        push_rect(
            out,
            left_x - 0.015,
            in_y0,
            left_x + box_w,
            in_y0 + 0.004,
            [0.35, 0.82, 0.55, 0.95],
        );
        let cursor = if ((elapsed_secs * 2.5) as u32) % 2 == 0 {
            "_"
        } else {
            " "
        };
        let has_ime_preedit = chat_input.contains("§n§e");
        let raw_trimmed: String = if has_ime_preedit {
            // Preserve inline IME underline formatting (`§n§e...§r`) without slicing formatting codes.
            if let Some(pos) = chat_input.find("§n§e") {
                let (prefix, preedit_and_tail) = chat_input.split_at(pos);
                let tail_chars = preedit_and_tail.chars().count();
                let prefix_keep = 62usize.saturating_sub(tail_chars);
                let trimmed_prefix: String = prefix
                    .chars()
                    .rev()
                    .take(prefix_keep)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                format!("{trimmed_prefix}{preedit_and_tail}")
            } else {
                chat_input.to_owned()
            }
        } else {
            chat_input
                .chars()
                .rev()
                .take(62)
                .collect::<String>()
                .chars()
                .rev()
                .collect()
        };
        let ghost_suffix = if has_ime_preedit {
            String::new()
        } else {
            crate::multiplayer_hud::compute_inline_ghost_suffix(
                chat_input,
                chat_suggestions,
                chat_suggestion_idx,
            )
            .unwrap_or_default()
        };
        let display = if raw_trimmed.starts_with('/') && !has_ime_preedit {
            format!(
                "§7> {}§8{}§r{cursor}",
                format_brigadier_command(&raw_trimmed),
                ghost_suffix
            )
        } else if !ghost_suffix.is_empty() {
            format!("> {raw_trimmed}§8{ghost_suffix}§r{cursor}")
        } else {
            format!("> {raw_trimmed}{cursor}")
        };
        draw_text_left(
            out,
            &display,
            left_x,
            (in_y0 + in_y1) * 0.5,
            px_h,
            safe_aspect,
            [0.95, 0.98, 0.96, 1.0],
        );

        // N21 (v190): Brigadier / Tab-Completion candidate popup above chat input
        crate::multiplayer_hud::append_command_suggest_popup(
            out,
            left_x,
            in_y1,
            line_h,
            px_h,
            safe_aspect,
            chat_suggestions,
            chat_suggestion_idx,
        );
    }
}

/// arguments by Brigadier slot palette (§b/§e/§a/§d/§6), and unknown commands red (§c).
pub fn format_brigadier_command(input: &str) -> String {
    let Some(rest) = input.strip_prefix('/') else {
        return input.to_owned();
    };
    const KNOWN_CMDS: &[&str] = &[
        "help",
        "tp",
        "teleport",
        "gamemode",
        "time",
        "weather",
        "give",
        "setblock",
        "fill",
        "summon",
        "kill",
        "effect",
        "clear",
        "xp",
        "experience",
        "seed",
        "locate",
        "gamerule",
        "difficulty",
        "spawnpoint",
        "setworldspawn",
        "say",
        "msg",
        "tell",
        "w",
        "me",
        "list",
        "ban",
        "kick",
        "op",
        "deop",
        "whitelist",
        "stop",
        "save-all",
        "reload",
        "waypoint",
        "dialog",
        "tick",
        "fly",
        "speed",
        "locatebiome",
        "enchant",
        "advancement",
        "recipe",
        "scoreboard",
        "team",
        "worldborder",
        "title",
        "playsound",
        "particle",
        "data",
    ];
    const ARG_COLORS: [&str; 5] = ["§b", "§e", "§a", "§d", "§6"];
    let mut out = String::with_capacity(input.len() + 24);
    out.push_str("§7/");
    let mut first = true;
    let mut arg_idx = 0usize;
    let mut cmd_valid = true;
    for (idx, part) in rest.split(' ').enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        if first {
            first = false;
            let lc = part.to_ascii_lowercase();
            cmd_valid = lc.is_empty() || KNOWN_CMDS.iter().any(|&c| c == lc || c.starts_with(&lc));
            if cmd_valid {
                out.push_str("§f");
            } else {
                out.push_str("§c");
            }
            out.push_str(part);
        } else {
            if !cmd_valid {
                out.push_str("§c");
            } else {
                out.push_str(ARG_COLORS[arg_idx % ARG_COLORS.len()]);
                arg_idx += 1;
            }
            out.push_str(part);
        }
    }
    out
}

/// W65: Authentic Vanilla Java 1.9+ / 26.4.1 Attack Cooldown Indicator
/// (`attack_indicator`: `0 = Off`, `1 = Crosshair`, `2 = Hotbar`).
/// Draws `crosshair_attack_indicator_{background,progress,full}.png` below the center crosshair
/// or `hotbar_attack_indicator_{background,progress}.png` beside the hotbar, with crisp procedural fallbacks.

#[cfg(test)]
mod brigadier_tests {
    use super::format_brigadier_command;

    #[test]
    fn brigadier_highlights_known_and_unknown_commands() {
        let ok = format_brigadier_command("/tp @s 0 64 0");
        assert!(ok.contains("§ftp"));
        assert!(ok.contains("§b@s"));
        assert!(ok.contains("§e0"));
        let bad = format_brigadier_command("/notarealcmd 123");
        assert!(bad.contains("§cnotarealcmd"));
    }
}

#[cfg(test)]
mod v68_chat_tests {
    use super::*;

    #[test]
    fn chat_visibility_hidden_and_commands_only_filter() {
        let msgs = vec![
            ChatLineView {
                plain: "<Steve> hello".to_owned(),
                spans: rc_config::i18n::flatten_text_or_component("<Steve> hello", None),
                alpha: 1.0,
                trust: rc_proto::ChatTrustKind::Signed,
            },
            ChatLineView {
                plain: "[System] Saved".to_owned(),
                spans: rc_config::i18n::flatten_text_or_component("[System] Saved", None),
                alpha: 1.0,
                trust: rc_proto::ChatTrustKind::System,
            },
        ];
        let mut v_hidden = Vec::new();
        append_chat_overlay_configured(
            &mut v_hidden,
            16.0 / 9.0,
            &msgs,
            false,
            "",
            &[],
            0,
            0,
            1.0,
            UiTheme::Java,
            ChatRenderConfig {
                visibility: 2,
                ..Default::default()
            },
        );
        assert!(v_hidden.is_empty());

        let mut v_cmd = Vec::new();
        append_chat_overlay_configured(
            &mut v_cmd,
            16.0 / 9.0,
            &msgs,
            false,
            "",
            &[],
            0,
            0,
            1.0,
            UiTheme::Java,
            ChatRenderConfig {
                visibility: 1,
                ..Default::default()
            },
        );
        let mut v_all = Vec::new();
        append_chat_overlay_configured(
            &mut v_all,
            16.0 / 9.0,
            &msgs,
            false,
            "",
            &[],
            0,
            0,
            1.0,
            UiTheme::Java,
            ChatRenderConfig {
                visibility: 0,
                ..Default::default()
            },
        );
        assert!(!v_cmd.is_empty());
        assert!(v_cmd.len() < v_all.len());
    }
}


#[cfg(test)]
mod v10_chat_colors_tests {
    use super::*;

    #[test]
    fn chat_colors_false_strips_span_colors_to_white() {
        let style = rc_proto::text_component::TextStyle {
            color: Some([255, 64, 64, 255]),
            ..rc_proto::text_component::TextStyle::default()
        };
        let span = rc_proto::text_component::StyledTextSpan::from_resolved("Alert".to_owned(), &style);
        let msg = ChatLineView {
            plain: "Alert".to_owned(),
            spans: vec![span],
            alpha: 1.0,
            trust: rc_proto::ChatTrustKind::System,
        };
        let mut verts = Vec::new();
        let cfg = ChatRenderConfig {
            chat_colors: false,
            bg_opacity: 0,
            ..ChatRenderConfig::default()
        };
        append_chat_overlay_configured(
            &mut verts,
            16.0 / 9.0,
            &[msg],
            true,
            "",
            &[],
            0,
            0,
            0.0,
            UiTheme::Java,
            cfg,
        );
        // Any non-trust-bar glyph vertex should not carry the stripped red [1.0, 0.2, 0.2] color
        let has_red_glyph = verts
            .iter()
            .any(|v| v.color[0] > 0.9 && v.color[1] < 0.3 && v.color[2] < 0.3);
        assert!(
            !has_red_glyph,
            "chat_colors=false must strip colored spans to white"
        );
    }
}
