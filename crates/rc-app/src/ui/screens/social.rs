//! F28 (v108) & Track E2: Social Interactions screen (`[P]`) with live online/blocked player search,
//! vanilla 26.4.1 9-slice GUI widgets, unlimited scrollable player list, and UUID + TextComponent
//! + custom-format chat blocking (`social_muted_players` in `options.txt`).

use std::collections::HashSet;

use rc_proto::ServerEdition;
use rc_proto::text_component::{TextComponent, TextContent};

use crate::assets::vanilla_ui_sprites::{
    draw_vanilla_button, draw_vanilla_list_row, draw_vanilla_panel, draw_vanilla_scrollbar,
    draw_vanilla_text_field,
};
use crate::inventory::HudSpriteTiles;
use crate::renderer::{HudTexVertex, HudVertex, push_tiled_gui_sprite};
use crate::ui::font::{draw_text_centered, draw_text_left, push_rect};
use crate::ui::vanilla_modals::{VanillaModalState, player_name_hash};
use crate::ui::{UiAction, UiHitbox};

/// Maximum player rows rendered per viewport page in the Social Interactions list.
pub const SOCIAL_VISIBLE_ROWS: usize = 7;

/// Clamp a scroll offset after applying a signed row delta (`-1` = up, `+1` = down).
pub fn clamp_social_scroll(offset: usize, delta: i32, total_items: usize) -> usize {
    let max_offset = total_items.saturating_sub(SOCIAL_VISIBLE_ROWS);
    let base = offset.min(max_offset) as i64;
    (base + delta as i64).clamp(0, max_offset as i64) as usize
}

/// Strip legacy Minecraft `§x` formatting codes from a chat line for reliable sender matching.
fn strip_mc_formatting(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            let _ = chars.next();
        } else {
            out.push(ch);
        }
    }
    out
}

/// Flatten a `TextComponent` recursively into plain unformatted text.
fn flatten_component_plain(comp: &TextComponent, out: &mut String) {
    match &comp.content {
        TextContent::Literal(s) => out.push_str(s),
        TextContent::Translate { fallback, with, .. } => {
            if let Some(fb) = fallback {
                out.push_str(fb);
            } else {
                for arg in with {
                    flatten_component_plain(arg, out);
                }
            }
        }
        TextContent::Keybind(k) => out.push_str(k),
    }
    for extra in &comp.extra {
        flatten_component_plain(extra, out);
    }
}

/// Extract the sender player name from a structured Minecraft `TextComponent` when present
/// (e.g. `chat.type.text`, `chat.type.announcement`, `commands.message.display.incoming`).
pub fn extract_sender_from_component(comp: &TextComponent) -> Option<String> {
    if let TextContent::Translate { key, with, .. } = &comp.content
        && (key.starts_with("chat.type.") || key.starts_with("commands.message.display."))
        && let Some(first_arg) = with.first()
    {
        let mut buf = String::new();
        flatten_component_plain(first_arg, &mut buf);
        let clean = strip_mc_formatting(&buf).trim().to_owned();
        if !clean.is_empty() {
            return Some(clean);
        }
    }
    None
}

/// F28 (v108) & Track E2: Returns true if `chat_line` was sent by any locally blocked player
/// (case-insensitive, resilient to `§` color codes and `<Name>`, `[Name]`, `Name:`,
/// `Name »`, `Name >`, and `Name |` server chat formats).
pub fn is_chat_line_blocked(chat_line: &str, muted_players: &HashSet<String>) -> bool {
    if muted_players.is_empty() || chat_line.is_empty() {
        return false;
    }
    let clean = strip_mc_formatting(chat_line).trim().to_ascii_lowercase();
    muted_players.iter().any(|name| {
        let low = name.trim().to_ascii_lowercase();
        if low.is_empty() {
            return false;
        }
        let angle = format!("<{low}>");
        let bracket = format!("[{low}]");
        let colon = format!("{low}:");
        let guillemet = format!("{low} »");
        let guillemet_tight = format!("{low}»");
        let chevron = format!("{low} >");
        let pipe = format!("{low} |");
        clean.contains(&angle)
            || clean.contains(&bracket)
            || clean.starts_with(&colon)
            || clean.contains(&format!(" {colon}"))
            || clean.starts_with(&guillemet)
            || clean.contains(&format!(" {guillemet}"))
            || clean.starts_with(&guillemet_tight)
            || clean.starts_with(&chevron)
            || clean.contains(&format!(" {chevron}"))
            || clean.starts_with(&pipe)
            || clean.contains(&format!(" {pipe}"))
    })
}

/// Track E2: Structured chat blocking check supporting UUID matching, `TextComponent` sender
/// extraction, and fallback plain-text / custom server format matching.
pub fn is_chat_message_blocked(
    sender_uuid: Option<[u8; 16]>,
    component: Option<&TextComponent>,
    chat_line: &str,
    muted_players: &HashSet<String>,
    muted_uuids: &HashSet<[u8; 16]>,
) -> bool {
    if let Some(uuid) = sender_uuid
        && uuid != [0u8; 16]
        && muted_uuids.contains(&uuid)
    {
        return true;
    }
    if let Some(comp) = component
        && let Some(sender) = extract_sender_from_component(comp)
    {
        let sender_low = sender.to_ascii_lowercase();
        if muted_players
            .iter()
            .any(|m| m.trim().eq_ignore_ascii_case(&sender_low))
        {
            return true;
        }
    }
    is_chat_line_blocked(chat_line, muted_players)
}

/// F28 (v108): Combine online players and persisted blocked players, then filter by
/// case-insensitive search substring and optional `blocked_only` tab.
pub fn filter_social_players(
    online_players: &[String],
    muted_players: &HashSet<String>,
    search_query: &str,
    blocked_only: bool,
) -> Vec<String> {
    let q = search_query.trim().to_ascii_lowercase();
    let mut seen_low = HashSet::new();
    let mut merged: Vec<String> = Vec::with_capacity(online_players.len() + muted_players.len());

    for name in online_players {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        if seen_low.insert(low) {
            merged.push(trimmed.to_owned());
        }
    }
    for name in muted_players {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        if seen_low.insert(low) {
            merged.push(trimmed.to_owned());
        }
    }

    merged.retain(|name| {
        if blocked_only && !muted_players.contains(name) {
            return false;
        }
        if q.is_empty() {
            return true;
        }
        name.to_ascii_lowercase().contains(&q)
    });
    merged.sort_by_key(|a| a.to_ascii_lowercase());
    merged
}

/// F28 (v108) & Track E2: Draw the `[P]` Social Interactions screen with vanilla 9-slice widgets,
/// online/blocked player search bar, All / Blocked tab switch, scrollable player list,
/// and per-player local chat block/unblock toggle persisted to config.
#[allow(clippy::too_many_arguments)]
pub fn draw_social_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hud_sprites: &HudSpriteTiles,
    state: &VanillaModalState,
    online_players: &[String],
    edition: ServerEdition,
    aspect: f32,
) -> Vec<UiHitbox> {
    let mut hitboxes = Vec::new();
    let safe_aspect = aspect.max(0.5);
    let gp = crate::ui::theme::vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let accent = if edition == ServerEdition::Bedrock {
        [0.22, 0.85, 0.45, 1.0]
    } else {
        [1.0, 0.88, 0.35, 1.0]
    };
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.66]);

    let x0 = -0.62;
    let x1 = 0.62;
    let y0 = -0.64;
    let y1 = 0.64;
    draw_vanilla_panel(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites
            .social_bg
            .as_ref()
            .or(hud_sprites.popup_bg.as_ref()),
        px,
        py,
        [0.10, 0.11, 0.14, 0.95],
        [0.34, 0.37, 0.42, 0.92],
    );

    draw_text_left(
        top_out,
        "社交互动 [P]",
        x0 + 0.06,
        y1 - 0.08,
        0.0048,
        safe_aspect,
        accent,
    );
    let trust = match edition {
        ServerEdition::Java => "Java 版聊天签名：已验证 / 本地屏蔽持久化",
        ServerEdition::Bedrock => "基岩版安全过滤 / 本地屏蔽持久化",
    };
    draw_text_left(
        top_out,
        trust,
        x0 + 0.06,
        y1 - 0.145,
        0.0033,
        safe_aspect,
        [0.45, 0.92, 0.55, 1.0],
    );

    // Filter tabs: All vs Blocked (vanilla 9-slice buttons)
    let tab_y1 = y1 - 0.185;
    let tab_y0 = tab_y1 - 0.068;
    let all_x0 = x0 + 0.06;
    let all_x1 = -0.02;
    let blk_x0 = 0.02;
    let blk_x1 = x1 - 0.06;
    draw_vanilla_button(
        bg_out,
        tex_out,
        all_x0,
        tab_y0,
        all_x1,
        tab_y1,
        hud_sprites,
        !state.social_blocked_only,
        false,
        px,
        if !state.social_blocked_only {
            [0.82, 1.0, 0.88]
        } else {
            [0.72, 0.75, 0.80]
        },
    );
    draw_vanilla_button(
        bg_out,
        tex_out,
        blk_x0,
        tab_y0,
        blk_x1,
        tab_y1,
        hud_sprites,
        state.social_blocked_only,
        false,
        px,
        if state.social_blocked_only {
            [1.0, 0.72, 0.72]
        } else {
            [0.72, 0.75, 0.80]
        },
    );
    draw_text_centered(
        top_out,
        &format!("全部 ({})", online_players.len()),
        (all_x0 + all_x1) * 0.5,
        (tab_y0 + tab_y1) * 0.5,
        0.0036,
        safe_aspect,
        [0.95, 0.95, 0.95, 1.0],
    );
    draw_text_centered(
        top_out,
        &format!("已屏蔽 ({})", state.muted_players.len()),
        (blk_x0 + blk_x1) * 0.5,
        (tab_y0 + tab_y1) * 0.5,
        0.0036,
        safe_aspect,
        [1.0, 0.86, 0.86, 1.0],
    );
    hitboxes.push(UiHitbox {
        x0: all_x0,
        y0: tab_y0,
        x1: all_x1,
        y1: tab_y1,
        action: UiAction::SocialSetBlockedFilter(false),
    });
    hitboxes.push(UiHitbox {
        x0: blk_x0,
        y0: tab_y0,
        x1: blk_x1,
        y1: tab_y1,
        action: UiAction::SocialSetBlockedFilter(true),
    });

    // Search input box (vanilla text_field 9-slice)
    let sr_y1 = tab_y0 - 0.022;
    let sr_y0 = sr_y1 - 0.068;
    let sr_x0 = x0 + 0.06;
    let sr_x1 = x1 - 0.06;
    draw_vanilla_text_field(
        bg_out,
        tex_out,
        sr_x0,
        sr_y0,
        sr_x1,
        sr_y1,
        hud_sprites,
        !state.social_search.is_empty(),
        px,
        py,
    );
    let search_txt = if state.social_search.is_empty() {
        "搜索玩家名... (直接键入过滤)".to_owned()
    } else {
        format!("搜索: {}_", state.social_search)
    };
    let search_col = if state.social_search.is_empty() {
        [0.62, 0.66, 0.72, 0.92]
    } else {
        [0.96, 0.98, 0.96, 1.0]
    };
    draw_text_left(
        top_out,
        &search_txt,
        sr_x0 + 0.025,
        (sr_y0 + sr_y1) * 0.5,
        0.0035,
        safe_aspect,
        search_col,
    );

    let online_set: HashSet<&str> = online_players.iter().map(String::as_str).collect();
    let visible = filter_social_players(
        online_players,
        &state.muted_players,
        &state.social_search,
        state.social_blocked_only,
    );

    let needs_scroll = visible.len() > SOCIAL_VISIBLE_ROWS;
    let scroll_offset = clamp_social_scroll(state.social_scroll_offset, 0, visible.len());
    let row_right = if needs_scroll { x1 - 0.11 } else { x1 - 0.05 };

    if visible.is_empty() {
        let empty_msg = if !state.social_search.trim().is_empty() {
            "未找到匹配的在线或已屏蔽玩家"
        } else if state.social_blocked_only {
            "当前没有已屏蔽的玩家"
        } else {
            "当前无其他在线玩家"
        };
        draw_text_centered(
            top_out,
            empty_msg,
            0.0,
            -0.06,
            0.0039,
            safe_aspect,
            [0.72, 0.75, 0.80, 1.0],
        );
    } else {
        let icon_h = 0.054;
        let icon_w = icon_h / safe_aspect;
        let page_end = (scroll_offset + SOCIAL_VISIBLE_ROWS).min(visible.len());
        for (i, name) in visible[scroll_offset..page_end].iter().enumerate() {
            let y = (sr_y0 - 0.062) - i as f32 * 0.084;
            let muted = state.muted_players.contains(name);
            let is_online = online_set.contains(name.as_str());
            let (tint, fallback_bg) = if muted {
                ([1.0, 0.65, 0.65], [0.35, 0.10, 0.10, 0.84])
            } else {
                ([0.82, 0.86, 0.92], [0.14, 0.16, 0.20, 0.84])
            };
            draw_vanilla_list_row(
                bg_out,
                tex_out,
                x0 + 0.05,
                y - 0.026,
                row_right,
                y + 0.044,
                hud_sprites,
                tint,
                px,
                py,
                fallback_bg,
            );
            let status = if muted {
                "[已屏蔽]"
            } else if is_online {
                "[在线]"
            } else {
                "[离线]"
            };
            let line = format!("{name}  {status}");
            draw_text_left(
                top_out,
                &line,
                x0 + 0.08,
                y + 0.004,
                0.0037,
                safe_aspect,
                [0.95, 0.95, 0.95, 1.0],
            );

            let bx0 = row_right - 0.03 - icon_w;
            let bx1 = row_right - 0.03;
            let by0 = y - 0.018;
            let by1 = by0 + icon_h;
            let btn_spr = if muted {
                hud_sprites.social_unmute_btn.as_ref()
            } else {
                hud_sprites.social_mute_btn.as_ref()
            };
            if let Some(spr) = btn_spr {
                push_tiled_gui_sprite(tex_out, bx0, by0, bx1, by1, spr, [1.0; 3]);
            } else {
                draw_vanilla_button(
                    bg_out,
                    tex_out,
                    bx0,
                    by0,
                    bx1,
                    by1,
                    hud_sprites,
                    false,
                    false,
                    px,
                    if muted {
                        [1.0, 0.55, 0.55]
                    } else {
                        [0.78, 0.86, 0.95]
                    },
                );
            }
            hitboxes.push(UiHitbox {
                x0: bx0,
                y0: by0,
                x1: bx1,
                y1: by1,
                action: UiAction::ToggleMutePlayer(player_name_hash(name)),
            });
        }

        if needs_scroll {
            let sb_x0 = x1 - 0.09;
            let sb_x1 = x1 - 0.055;
            let up_y1 = sr_y0 - 0.018;
            let up_y0 = up_y1 - 0.056;
            let dn_y0 = y0 + 0.095;
            let dn_y1 = dn_y0 + 0.056;
            let track_y1 = up_y0 - 0.012;
            let track_y0 = dn_y1 + 0.012;

            draw_vanilla_button(
                bg_out,
                tex_out,
                sb_x0,
                up_y0,
                sb_x1,
                up_y1,
                hud_sprites,
                false,
                scroll_offset == 0,
                px,
                [0.9, 0.92, 0.96],
            );
            draw_text_centered(
                top_out,
                "^",
                (sb_x0 + sb_x1) * 0.5,
                (up_y0 + up_y1) * 0.5,
                0.0036,
                safe_aspect,
                [0.95, 0.95, 0.95, 1.0],
            );
            hitboxes.push(UiHitbox {
                x0: sb_x0,
                y0: up_y0,
                x1: sb_x1,
                y1: up_y1,
                action: UiAction::SocialScroll(-1),
            });

            let max_off = visible.len().saturating_sub(SOCIAL_VISIBLE_ROWS).max(1);
            let frac_vis = (SOCIAL_VISIBLE_ROWS as f32 / visible.len() as f32).clamp(0.15, 1.0);
            let track_h = (track_y1 - track_y0).max(0.04);
            let thumb_h = (track_h * frac_vis).max(0.04);
            let travel = (track_h - thumb_h).max(0.0);
            let ratio = (scroll_offset as f32 / max_off as f32).clamp(0.0, 1.0);
            let thumb_y1 = track_y1 - travel * ratio;
            let thumb_y0 = thumb_y1 - thumb_h;
            draw_vanilla_scrollbar(
                bg_out,
                tex_out,
                sb_x0 + 0.004,
                track_y0,
                sb_x1 - 0.004,
                track_y1,
                thumb_y0,
                thumb_y1,
                hud_sprites,
                px,
                py,
            );

            draw_vanilla_button(
                bg_out,
                tex_out,
                sb_x0,
                dn_y0,
                sb_x1,
                dn_y1,
                hud_sprites,
                false,
                scroll_offset >= max_off,
                px,
                [0.9, 0.92, 0.96],
            );
            draw_text_centered(
                top_out,
                "v",
                (sb_x0 + sb_x1) * 0.5,
                (dn_y0 + dn_y1) * 0.5,
                0.0036,
                safe_aspect,
                [0.95, 0.95, 0.95, 1.0],
            );
            hitboxes.push(UiHitbox {
                x0: sb_x0,
                y0: dn_y0,
                x1: sb_x1,
                y1: dn_y1,
                action: UiAction::SocialScroll(1),
            });
        }
    }

    let footer = if needs_scroll {
        format!(
            "显示 {}-{} / {} · [ESC] 关闭 · 屏蔽列表已持久化",
            scroll_offset + 1,
            (scroll_offset + SOCIAL_VISIBLE_ROWS).min(visible.len()),
            visible.len()
        )
    } else {
        "按 [ESC] 关闭 · 屏蔽列表已自动保存至本地配置".to_owned()
    };
    draw_text_centered(
        top_out,
        &footer,
        0.0,
        y0 + 0.048,
        0.0033,
        safe_aspect,
        [0.78, 0.82, 0.86, 1.0],
    );
    hitboxes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_social_players_matches_search_and_blocked_only() {
        let online = vec!["Alice".to_owned(), "Bob".to_owned(), "Alex".to_owned()];
        let mut muted = HashSet::new();
        muted.insert("Bob".to_owned());
        muted.insert("CharlieOffline".to_owned());

        let all_al = filter_social_players(&online, &muted, "al", false);
        assert_eq!(all_al, vec!["Alex".to_owned(), "Alice".to_owned()]);

        let blocked_all = filter_social_players(&online, &muted, "", true);
        assert_eq!(
            blocked_all,
            vec!["Bob".to_owned(), "CharlieOffline".to_owned()]
        );

        let blocked_charlie = filter_social_players(&online, &muted, "charlie", true);
        assert_eq!(blocked_charlie, vec!["CharlieOffline".to_owned()]);
    }

    #[test]
    fn is_chat_line_blocked_strips_color_codes_and_matches_sender_and_custom_formats() {
        let mut muted = HashSet::new();
        muted.insert("Griefer99".to_owned());

        assert!(is_chat_line_blocked("§c<Griefer99> §fhello", &muted));
        assert!(is_chat_line_blocked("[Griefer99] whisper", &muted));
        assert!(is_chat_line_blocked("griefer99: test", &muted));
        assert!(is_chat_line_blocked("§6[VIP] Griefer99 » buy now", &muted));
        assert!(is_chat_line_blocked("Griefer99 > hey", &muted));
        assert!(is_chat_line_blocked("Griefer99 | chat", &muted));
        assert!(!is_chat_line_blocked("<Alice> hello Griefer99!", &muted));
    }

    #[test]
    fn is_chat_message_blocked_supports_uuid_and_text_component() {
        let muted_names: HashSet<String> = ["BadActor".to_owned()].into_iter().collect();
        let target_uuid = [7u8; 16];
        let muted_uuids: HashSet<[u8; 16]> = [target_uuid].into_iter().collect();

        // UUID match works even if the player renamed themselves in custom chat formatting
        assert!(is_chat_message_blocked(
            Some(target_uuid),
            None,
            "AnonymousNick: hello",
            &muted_names,
            &muted_uuids,
        ));

        // Structured TextComponent match (`chat.type.text`)
        let comp = TextComponent {
            content: TextContent::Translate {
                key: "chat.type.text".to_owned(),
                fallback: None,
                with: vec![
                    TextComponent::literal("§cBadActor"),
                    TextComponent::literal("unformatted payload"),
                ],
            },
            style: Default::default(),
            extra: Vec::new(),
        };
        assert!(is_chat_message_blocked(
            None,
            Some(&comp),
            "unformatted payload",
            &muted_names,
            &HashSet::new(),
        ));
    }

    #[test]
    fn social_scroll_clamps_and_renders_more_than_seven_players() {
        assert_eq!(clamp_social_scroll(0, 1, 5), 0);
        assert_eq!(clamp_social_scroll(0, 3, 12), 3);
        assert_eq!(clamp_social_scroll(3, 10, 12), 5);
        assert_eq!(clamp_social_scroll(2, -5, 12), 0);

        let online: Vec<String> = (1..=12).map(|i| format!("Player{i:02}")).collect();
        let state = VanillaModalState {
            social_scroll_offset: 4,
            ..Default::default()
        };
        let mut bg = Vec::new();
        let mut tex = Vec::new();
        let mut top = Vec::new();
        let hbs = draw_social_screen(
            &mut bg,
            &mut tex,
            &mut top,
            &HudSpriteTiles::default(),
            &state,
            &online,
            ServerEdition::Java,
            16.0 / 9.0,
        );
        assert!(
            hbs.iter()
                .any(|h| matches!(h.action, UiAction::SocialScroll(-1)))
        );
        assert!(
            hbs.iter()
                .any(|h| matches!(h.action, UiAction::SocialScroll(1)))
        );
    }
}
