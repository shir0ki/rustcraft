//! F3 debug-overlay chord state machine and `F3 + <key>` shortcut dispatch.
//!
//! Separated from `input/keybinds.rs` so debug chords (hitboxes, chunk borders, tooltips,
//! pack/audio/chunk reloads, render distance, gamemode wheel, clipboard TP, diagnostics export)
//! stay isolated from core gameplay and modal keyboard handling.

use crate::*;

/// Tracks whether `F3` is currently held and whether any `F3 + <key>` chord fired before release.
/// If a chord fired, releasing `F3` does NOT toggle the main debug overlay.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct F3ChordState {
    pub f3_held: bool,
    pub chord_used: bool,
}

impl F3ChordState {
    /// Handle `F3` key press. Returns `true` if `Alt+F3` should immediately toggle the frame-time graph.
    pub fn on_f3_press(&mut self, alt_held: bool) -> bool {
        self.f3_held = true;
        if alt_held {
            self.chord_used = true;
            true
        } else {
            self.chord_used = false;
            false
        }
    }

    /// Record that an `F3 + <key>` combination was triggered while `F3` is held.
    pub fn mark_chord_used(&mut self) {
        if self.f3_held {
            self.chord_used = true;
        }
    }

    /// Handle `F3` key release. Returns `true` iff the main F3 debug HUD should toggle.
    pub fn on_f3_release(&mut self) -> bool {
        let should_toggle = self.f3_held && !self.chord_used;
        self.f3_held = false;
        self.chord_used = false;
        should_toggle
    }
}

impl App {
    /// Handle `F3 + <key>` debug shortcuts when `F3` is held.
    /// Returns `true` if `code` was consumed as an F3 chord.
    pub(super) fn try_handle_f3_debug_chord(&mut self, code: KeyCode) -> bool {
        use crate::debug_overlays::DebugChordAction;
        let is_java = self.edition_state.edition == rc_proto::ServerEdition::Java;

        match crate::debug_overlays::resolve_f3_chord(code) {
            Some(DebugChordAction::ToggleHitboxes) if is_java => {
                self.f3_chord.mark_chord_used();
                self.debug_hitboxes = !self.debug_hitboxes;
                let state = if self.debug_hitboxes { "shown" } else { "hidden" };
                self.push_chat(format!("[Debug]: Hitboxes & sightlines: {state}"));
                self.set_toast(format!(
                    "实体碰撞箱/视线: {}",
                    if self.debug_hitboxes { "开启" } else { "关闭" }
                ));
                return true;
            }
            Some(DebugChordAction::ToggleChunkBorders) if is_java => {
                self.f3_chord.mark_chord_used();
                self.debug_chunk_borders = !self.debug_chunk_borders;
                let state = if self.debug_chunk_borders { "shown" } else { "hidden" };
                self.push_chat(format!("[Debug]: Chunk borders: {state}"));
                self.set_toast(format!(
                    "区块边界: {}",
                    if self.debug_chunk_borders { "开启" } else { "关闭" }
                ));
                return true;
            }
            Some(DebugChordAction::ToggleAdvancedTooltips) => {
                self.f3_chord.mark_chord_used();
                self.debug_tools.advanced_tooltips_f3h = !self.debug_tools.advanced_tooltips_f3h;
                let state = if self.debug_tools.advanced_tooltips_f3h {
                    "shown"
                } else {
                    "hidden"
                };
                let detail = if self.debug_tools.advanced_tooltips_f3h {
                    self.inventory
                        .selected_item()
                        .map(|item| {
                            let lines = crate::debug_overlays::format_advanced_item_tooltip(
                                item.id, None, 0,
                            );
                            format!(" ({})", lines.join(" | "))
                        })
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                self.push_chat(format!("[Debug]: Advanced tooltips: {state}{detail}"));
                self.set_toast(format!(
                    "物品高级提示 (F3+H): {}",
                    if self.debug_tools.advanced_tooltips_f3h {
                        "开启"
                    } else {
                        "关闭"
                    }
                ));
                return true;
            }
            Some(DebugChordAction::ReloadResourcePacksAndAudio) if is_java => {
                self.f3_chord.mark_chord_used();
                self.audio.reload_device();
                self.spawn_async_atlas_reload(
                    self.net_cache.active_server_pack.clone(),
                    None,
                    "资源包与音频设备已重载".to_owned(),
                );
                self.push_chat(
                    "[Debug]: Reloading resource packs & audio device in background...".to_owned(),
                );
                self.set_toast("正在后台重载资源包与音频设备...");
                return true;
            }
            Some(DebugChordAction::ReloadAudioAndSubtitles) if is_java => {
                self.f3_chord.mark_chord_used();
                self.audio.reload_device();
                self.subtitles.enabled = !self.subtitles.enabled;
                self.settings.audio.show_subtitles = self.subtitles.enabled;
                self.push_chat(format!(
                    "[Debug]: Audio device reloaded | Subtitles: {}",
                    if self.subtitles.enabled { "ON" } else { "OFF" }
                ));
                self.set_toast(format!(
                    "音频已重载 | 字幕: {}",
                    if self.subtitles.enabled { "开启" } else { "关闭" }
                ));
                return true;
            }
            Some(DebugChordAction::ReloadChunks) if is_java => {
                self.f3_chord.mark_chord_used();
                self.mesh_cache.clear();
                if let Some(r) = self.renderer.as_mut() {
                    r.upload_meshes(Vec::new());
                }
                self.push_chat("[Debug]: Reloaded all chunks".to_owned());
                return true;
            }
            Some(DebugChordAction::CycleRenderDistance) if is_java => {
                self.f3_chord.mark_chord_used();
                let shift = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                let cur = self.settings.video.render_distance as i32;
                let next = if shift {
                    (cur - 1).max(2)
                } else {
                    (cur + 1).min(32)
                } as u8;
                self.settings.video.render_distance = next;
                self.push_chat(format!("[Debug]: Render Distance: {next}"));
                self.set_toast(format!("渲染距离 (F3+F): {next} 区块"));
                return true;
            }
            Some(DebugChordAction::ToggleCreativeSpectator) if is_java => {
                self.f3_chord.mark_chord_used();
                let cmd = self.debug_tools.toggle_f3_n();
                self.spectator.active = cmd.contains("spectator");
                if let Some(net) = &self.net {
                    net.send_chat(cmd);
                }
                self.push_chat(format!("[Debug]: {cmd}"));
                self.set_toast(format!(
                    "游戏模式 (F3+N): {}",
                    if self.spectator.active { "旁观" } else { "创造" }
                ));
                return true;
            }
            Some(DebugChordAction::TogglePauseOnLostFocus) => {
                self.f3_chord.mark_chord_used();
                self.debug_tools.pause_on_lost_focus = !self.debug_tools.pause_on_lost_focus;
                let en = self.debug_tools.pause_on_lost_focus;
                self.push_chat(format!(
                    "[Debug]: Pause on lost focus: {}",
                    if en { "enabled" } else { "disabled" }
                ));
                self.set_toast(format!(
                    "失焦自动暂停 (F3+P): {}",
                    if en { "开启" } else { "关闭" }
                ));
                return true;
            }
            _ => {}
        }

        match code {
            KeyCode::KeyC if is_java => {
                self.f3_chord.mark_chord_used();
                let p = self.player.pos;
                let yaw_deg = self.camera.yaw.to_degrees();
                let pitch_deg = self.camera.pitch.to_degrees();
                let dim_id = match self.dimension {
                    Dimension::Overworld => "minecraft:overworld",
                    Dimension::Nether => "minecraft:the_nether",
                    Dimension::TheEnd => "minecraft:the_end",
                };
                let cmd = vanilla_polish::ImeInputState::format_f3_c_tp(
                    dim_id,
                    [p.x, p.y, p.z],
                    yaw_deg,
                    pitch_deg,
                );
                crate::platform::clipboard_write(&cmd);
                self.ime_state.last_copied_tp = Some(cmd.clone());
                self.push_chat(format!("[Debug]: 已复制到剪贴板: {cmd}"));
                true
            }
            KeyCode::KeyV => {
                self.f3_chord.mark_chord_used();
                // 1.21.6: F3 + V prints client-side version info in chat
                self.push_chat(format!(
                    "[Debug]: RustCraft {} (Protocol {}, wgpu 24)",
                    rc_data::VANILLA_VERSION,
                    rc_data::DEFAULT_PROTOCOL_VERSION
                ));
                true
            }
            KeyCode::F4 => {
                self.f3_chord.mark_chord_used();
                self.debug_tools.cycle_wheel();
                true
            }
            KeyCode::F6 => {
                self.f3_chord.mark_chord_used();
                // 26.3: F3 + F6 cycles independent F3 debug overlay GUI scale
                self.settings
                    .video
                    .apply_option(crate::settings::VideoOption::DebugGuiScale);
                let lbl = match self.settings.video.debug_gui_scale {
                    0 => "Auto",
                    1 => "Unchanged",
                    2 => "2x",
                    3 => "3x",
                    _ => "4x",
                };
                self.push_chat(format!("[Debug]: Debug GUI Scale: {lbl}"));
                true
            }
            KeyCode::KeyI if is_java => {
                self.f3_chord.mark_chord_used();
                let cp = self.camera.pos;
                let cf = self.camera.forward();
                if let Some(hit) = rc_sim::raycast_block(
                    &self.world,
                    &self.registry,
                    rc_sim::Vec3::new(cp.x as f64, cp.y as f64, cp.z as f64),
                    rc_sim::Vec3::new(cf.x as f64, cf.y as f64, cf.z as f64),
                    6.0,
                ) {
                    let blk = self.world.get_block(hit.block[0], hit.block[1], hit.block[2]);
                    let name = &self.registry.get(blk).name;
                    self.push_chat(format!(
                        "[Debug]: /setblock {} {} {} {}",
                        hit.block[0], hit.block[1], hit.block[2], name
                    ));
                } else {
                    self.push_chat("[Debug]: No target block in reach".to_owned());
                }
                true
            }
            KeyCode::KeyQ if is_java => {
                self.f3_chord.mark_chord_used();
                self.push_chat(
                    "F3+1 Pie | F3+2 FPS | F3+3 Net | F3+A Chunks | F3+B Hitboxes | F3+C Coords | F3+F RenderDist | F3+N Creative/Spec | F3+P PauseOnBlur | F3+D Clear Chat | F3+G Borders | F3+H Tooltips | F3+I Inspect | F3+L Diag | F3+N Mode | F3+S Audio | F3+T Packs"
                        .to_owned(),
                );
                true
            }
            KeyCode::KeyD => {
                self.f3_chord.mark_chord_used();
                self.chat_history.clear();
                self.chat_scroll = 0;
                self.set_toast("已清空聊天记录 (F3+D)");
                true
            }
            KeyCode::KeyL => {
                self.f3_chord.mark_chord_used();
                let base_dir = self.save_path.parent().unwrap_or(std::path::Path::new("."));
                let diag_dir = crate::screenshot::diagnostics_dir(base_dir);
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.request_screenshot(diag_dir.clone());
                }
                crate::debug_overlays::collect_registry_diagnostics(&self.registry);
                for ent in self.entities.iter() {
                    let is_unknown_entity = self
                        .registry_store
                        .resolve_entity_type_name(ent.entity_type)
                        .is_none()
                        && ent.entity_type_name.is_empty();
                    if is_unknown_entity {
                        crate::debug_overlays::record_unknown_entity(format!(
                            "entity_id={} (unrecognized type_id={})",
                            ent.id, ent.entity_type
                        ));
                    }
                }
                match crate::debug_overlays::write_diag_report(base_dir, "F3+L", Some(&diag_dir)) {
                    Ok((report_path, snap)) => {
                        self.push_chat(format!(
                            "[Debug]: Exported diagnostics -> {} (missing_tex={}, missing_models={}, unknown_entities={}, errors={})",
                            report_path.display(),
                            snap.missing_textures.len(),
                            snap.missing_models.len(),
                            snap.unknown_entities.len(),
                            snap.recent_errors.len()
                        ));
                        self.set_toast("已导出诊断截图与 diag_report.txt/json (F3+L)");
                    }
                    Err(e) => {
                        crate::debug_overlays::record_recent_error(format!(
                            "F3+L diag export failed: {e}"
                        ));
                        log::warn!("[diag] F3+L export failed: {e}");
                        self.push_chat(format!("[Debug]: Diagnostics export failed: {e}"));
                    }
                }
                true
            }
            _ => false,
        }
    }
}
