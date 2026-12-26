//! Chat, titles, BossBar, Tab list, scoreboard, advancements, forms & UI overlay handlers.

use super::super::*;

impl App {
    pub(super) fn dispatch_ui_event(&mut self, wev: WorldEvent) {
        match wev {
            WorldEvent::CommandsTree { root_commands } => {
                self.brigadier_root_commands = root_commands;
            }
            WorldEvent::Chat {
                message,
                component,
                trust,
                sender_uuid: packet_sender_uuid,
                ..
            } => {
                let spans = if let Some(comp) = component.as_ref() {
                    crate::i18n::flatten_component_i18n(comp)
                } else {
                    let localized = crate::i18n::localize_server_chat(&message);
                    crate::i18n::flatten_text_or_component(&localized, None)
                };
                let plain = {
                    let p = rc_proto::text_component::spans_plain_text(&spans);
                    if p.is_empty() {
                        crate::i18n::localize_server_chat(&message)
                    } else {
                        p
                    }
                };
                let sender_uuid = packet_sender_uuid.or_else(|| {
                    component
                        .as_ref()
                        .and_then(crate::ui::screens::social::extract_sender_from_component)
                        .and_then(|sender_name| {
                            self.mp_hud
                                .players
                                .iter()
                                .find(|(_, info)| info.name.eq_ignore_ascii_case(&sender_name))
                                .map(|(uuid, _)| *uuid)
                        })
                });
                if self
                    .vanilla_modals
                    .is_chat_blocked(sender_uuid, component.as_ref(), &plain)
                {
                    return;
                }
                self.push_chat_styled(plain, spans, trust);
            }
            WorldEvent::TitleText { text, component } => {
                let spans = crate::i18n::flatten_text_or_component(&text, component.as_ref());
                self.mp_hud.set_title_styled(text, spans);
            }
            WorldEvent::SubtitleText { text, component } => {
                let spans = crate::i18n::flatten_text_or_component(&text, component.as_ref());
                self.mp_hud.set_subtitle_styled(text, spans);
            }
            WorldEvent::ActionBarText { text, component } => {
                let spans = crate::i18n::flatten_text_or_component(&text, component.as_ref());
                self.mp_hud.set_action_bar_styled(text, spans);
            }
            WorldEvent::TitlesAnimation {
                fade_in,
                stay,
                fade_out,
            } => {
                self.mp_hud.set_title_times(fade_in, stay, fade_out);
            }
            WorldEvent::BossBar { uuid, action } => {
                self.mp_hud.apply_boss_bar(uuid, action);
            }
            WorldEvent::PlayerInfoUpdate { entries } => {
                for e in &entries {
                    if let Some(url) = &e.skin_url {
                        self.net_cache
                            .request_skin(e.uuid, url.clone(), e.skin_is_slim);
                    }
                    if let Some(cape_url) = &e.cape_url {
                        self.net_cache.request_cape(e.uuid, cape_url.clone());
                    }
                }
                self.mp_hud.apply_player_info_update(entries);
            }
            WorldEvent::PlayerInfoRemove { uuids } => {
                self.mp_hud.apply_player_info_remove(&uuids);
            }
            WorldEvent::ScoreboardObjective {
                name,
                mode,
                display_name,
                display_component,
            } => {
                if mode == 1 {
                    self.mp_hud.scoreboard.remove_objective(&name);
                } else {
                    let spans = crate::i18n::flatten_text_or_component(
                        &display_name,
                        display_component.as_ref(),
                    );
                    self.mp_hud.scoreboard.upsert_objective_styled(
                        name.clone(),
                        display_name,
                        spans,
                    );
                    // Bedrock 0x6B SetDisplayObjective combines upsert + sidebar activation
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        self.mp_hud.scoreboard.set_sidebar(name);
                    }
                }
            }
            WorldEvent::ScoreboardDisplay { position, name } => {
                self.mp_hud.scoreboard.set_display_slot(position, name);
            }
            WorldEvent::ScoreboardScore {
                owner,
                objective,
                score,
                display_name,
                display_component,
            } => {
                let raw_lbl = display_name.as_deref().unwrap_or(&owner);
                let spans =
                    crate::i18n::flatten_text_or_component(raw_lbl, display_component.as_ref());
                self.mp_hud.scoreboard.set_score_styled(
                    &objective,
                    owner,
                    display_name,
                    spans,
                    score,
                );
            }
            WorldEvent::ScoreboardReset { owner, objective } => {
                self.mp_hud
                    .scoreboard
                    .reset_score(&owner, objective.as_deref());
            }
            WorldEvent::CommandSuggestions { matches, .. } => {
                self.chat_suggestions = matches;
                self.chat_suggestion_idx = 0;
            }
            WorldEvent::CustomPayload { channel, data } => {
                if channel == "minecraft:brand" {
                    let mut c = 0usize;
                    if let Ok(brand) = rc_proto::read_string(&data, &mut c, 256) {
                        self.push_chat(format!("[Server] Brand: {brand}"));
                    }
                }
            }
            WorldEvent::TeamUpdate {
                name,
                mode,
                prefix,
                suffix,
                color,
                entities,
            } => {
                self.teams
                    .apply(name, mode, prefix, suffix, color, entities);
            }
            WorldEvent::OpenSignEditor { x, y, z, is_front } => {
                let st = self.world.get_block(x, y, z);
                let bname = self.registry.get(st).name.as_ref();
                let wood = ui::vanilla_modals::detect_sign_wood_type(bname);
                let existing = self.block_entities.signs.get(&[x, y, z]).map(|s| {
                    if is_front {
                        s.front_text.lines.clone()
                    } else {
                        s.back_text.lines.clone()
                    }
                });
                self.vanilla_modals
                    .open_sign_editor([x, y, z], is_front, wood, existing);
                self.set_cursor_grab(false);
                let side_label = if is_front { "正面" } else { "背面" };
                self.push_chat(format!("[告示牌] 正在编辑 {wood} 告示牌（{side_label}）({x}, {y}, {z})，按 ESC 或点击完成保存"));
            }
            WorldEvent::TabListHeaderFooter {
                header,
                footer,
                header_component,
                footer_component,
            } => {
                self.mp_hud.set_tab_header_footer(
                    header,
                    header_component.as_ref(),
                    footer,
                    footer_component.as_ref(),
                );
            }
            WorldEvent::AdvancementUnlocked { id, title } => {
                self.vanilla_modals.record_advancement(id, title.clone());
                let heading = if self.edition_state.edition == rc_proto::ServerEdition::Java {
                    "Advancement Made!"
                } else {
                    "Achievement Unlocked!"
                };
                self.edition_state.push_notice(
                    crate::edition::NoticeKind::Milestone,
                    heading,
                    title,
                );
            }
            WorldEvent::AdvancementsSync {
                reset,
                added,
                removed,
            } => {
                if reset {
                    self.vanilla_modals.unlocked_advancements.clear();
                }
                if !removed.is_empty() {
                    self.vanilla_modals
                        .unlocked_advancements
                        .retain(|(id, _)| !removed.iter().any(|r| r == id));
                }
                let mut last_new: Option<String> = None;
                for (id, title) in added {
                    let already = self
                        .vanilla_modals
                        .unlocked_advancements
                        .iter()
                        .any(|(u, _)| u == &id);
                    if !already {
                        self.vanilla_modals.record_advancement(id, title.clone());
                        last_new = Some(title);
                    }
                }
                if let Some(title) = last_new {
                    let heading = if self.edition_state.edition == rc_proto::ServerEdition::Bedrock
                    {
                        "Achievement Unlocked!"
                    } else {
                        "Advancement Made!"
                    };
                    self.edition_state.push_notice(
                        crate::edition::NoticeKind::Milestone,
                        heading,
                        title,
                    );
                }
            }
            WorldEvent::AwardStats { entries } => {
                for (cat, stat, val) in entries {
                    self.vanilla_modals.upsert_typed_stat(cat, stat, val);
                    self.vanilla_modals
                        .record_stat(format!("STAT_{cat}_{stat}"), val);
                }
            }
            WorldEvent::BedrockModalForm { form_id, form_json } => {
                #[cfg(feature = "bedrock-experimental")]
                self.bedrock_native.open_form(form_id, &form_json);
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = (form_id, form_json);
            }
            WorldEvent::ServerLinks { links } => {
                self.vanilla_modals.server_links = links.clone();
                self.registry_store.server_links = links
                    .into_iter()
                    .map(|(label, url)| rc_proto::java_registry::ServerLinkEntry { label, url })
                    .collect();
            }
            WorldEvent::BedrockToast { title, content } => {
                self.edition_state.push_notice(
                    crate::edition::NoticeKind::Milestone,
                    &title,
                    content,
                );
            }
            _ => {}
        }
    }
}
