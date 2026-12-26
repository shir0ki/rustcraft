//! Shader control & video settings UI action handlers.

use super::super::*;

impl App {
    pub(super) fn handle_shader_control_action(&mut self, action: UiAction) -> Option<UiAction> {
        match action {
            UiAction::OpenShaderPacks => {
                self.push_screen(ScreenState::ShaderPacks);
            }
            UiAction::SelectShaderPack(idx) => {
                if let Some(pack) = self.shaders.select_index(idx) {
                    if !pack.id().eq_ignore_ascii_case("vanilla") {
                        self.last_shader_pack_id = pack.id().to_owned();
                    }
                    self.shader_options_page = 0;
                    self.apply_active_shader();
                }
            }
            UiAction::ToggleShaders => {
                let is_vanilla = self.shaders.active().id().eq_ignore_ascii_case("vanilla");
                if is_vanilla {
                    let target = self.last_shader_pack_id.clone();
                    if self.shaders.select_by_id(&target).is_none() {
                        let _ = self.shaders.select_index(1);
                    }
                } else {
                    self.last_shader_pack_id = self.shaders.active().id().to_owned();
                    let _ = self.shaders.select_by_id("vanilla");
                }
                self.apply_active_shader();
                self.persist_settings();
            }
            UiAction::OpenShaderFolder => {
                let dir = self.save_path.with_file_name("shaderpacks");
                let _ = std::fs::create_dir_all(&dir);
                self.set_toast(format!("光影目录: {}", dir.display()));
                self.push_chat(format!("SHADERPACKS DIR: {}", dir.display()));
            }
            UiAction::ShaderOptionStep(opt_idx, dir) => {
                use rc_data::shader_pack_meta::{ShaderOptionKind, ShaderOptionValue};
                let pack_id = self.shaders.active().id().to_owned();
                let meta = self.shaders.active().meta();
                if let Some(def) = meta.options.get(opt_idx) {
                    let cur_vals = self.settings.shader_option_values(&pack_id);
                    let cur = cur_vals.resolve_sanitized(def);
                    let entry = self.settings.shader_option_values_mut(&pack_id);
                    match (&def.kind, cur) {
                        (ShaderOptionKind::Toggle { .. }, ShaderOptionValue::Bool(b)) => {
                            entry.set_bool(&def.name, !b);
                        }
                        (ShaderOptionKind::Enum { choices, .. }, ShaderOptionValue::Enum(c)) => {
                            if !choices.is_empty() {
                                let i = choices.iter().position(|x| x == &c).unwrap_or(0);
                                let next = if dir < 0 {
                                    (i + choices.len() - 1) % choices.len()
                                } else {
                                    (i + 1) % choices.len()
                                };
                                entry.set_enum(&def.name, choices[next].clone());
                            }
                        }
                        (
                            ShaderOptionKind::IntRange { min, max, step, .. },
                            ShaderOptionValue::Int(v),
                        ) => {
                            let st = (*step).max(1);
                            let next = (v + (dir as i32) * st).clamp(*min, *max);
                            entry.set_int(&def.name, next);
                        }
                        (
                            ShaderOptionKind::FloatRange { min, max, step, .. },
                            ShaderOptionValue::Float(v),
                        ) => {
                            let st = if *step > 0.0 {
                                *step
                            } else {
                                ((*max - *min) / 10.0).max(0.05)
                            };
                            let raw = (v + (dir as f32) * st).clamp(*min, *max);
                            let rounded = (raw * 100.0).round() / 100.0;
                            entry.set_float(&def.name, rounded.clamp(*min, *max));
                        }
                        _ => {}
                    }
                    self.apply_active_shader();
                }
            }
            UiAction::ShaderOptionsPage(delta) => {
                let total = self
                    .shaders
                    .active()
                    .meta()
                    .options
                    .len()
                    .div_ceil(7)
                    .max(1);
                if delta < 0 {
                    self.shader_options_page = self.shader_options_page.saturating_sub(1);
                } else {
                    self.shader_options_page = (self.shader_options_page + 1).min(total - 1);
                }
            }
            UiAction::ShaderOptionsReset => {
                let pack_id = self.shaders.active().id().to_owned();
                self.settings.reset_shader_options(&pack_id);
                self.apply_active_shader();
                self.set_toast("当前光影包选项已恢复默认");
            }
            other => return Some(other),
        }
        None
    }

    /// Video settings, resolution/upscaler, bloom, FOV, fonts & resource pack stack actions.
    pub(super) fn handle_video_settings_action(&mut self, action: UiAction) -> Option<UiAction> {
        match action {
            UiAction::ToggleBloom => {
                self.bloom_enabled = !self.bloom_enabled;
                self.persist_settings();
                self.set_toast(format!(
                    "泛光 (Bloom): {}",
                    if self.bloom_enabled { "开" } else { "关" }
                ));
            }
            UiAction::VideoSelectTab(_tab) => {
                // Legacy tab state migrated to modern_video (MERGE-GATE HOOK: frame_render.rs:1130-1131).
            }
            UiAction::VideoOption(opt) => {
                self.settings.video.apply_option(opt);
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
            }
            UiAction::VideoDragSlider { .. } | UiAction::AudioDragSlider { .. } => {}
            UiAction::VideoResetDefaults => {
                self.settings.video = crate::settings::VideoSettings::default();
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
                self.set_toast("视频设置已重置为默认值");
            }
            UiAction::VideoApply => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_vsync(self.settings.video.vsync);
                }
                self.persist_settings();
                self.set_toast("视频与光影设置已应用并保存");
            }
            UiAction::ToggleUiTheme => {
                self.edition_state.toggle();
                self.ui_theme = self.edition_state.ui_theme();
                self.settings.ui_theme = self.ui_theme.as_cfg_str().to_owned();
                self.settings.save(&self.config_path);
            }
            UiAction::CycleUpscaler => {
                self.upscaler = self.upscaler.cycle();
                if let Some(r) = self.renderer.as_mut() {
                    r.set_upscaler(self.upscaler);
                }
                self.persist_settings();
                self.set_toast(format!("Upscaler -> {}", self.upscaler.label()));
            }
            UiAction::OpenResourcePacks => {
                let rp_dir = self.resource_packs_dir();
                let _ = std::fs::create_dir_all(&rp_dir);
                self.scanned_resource_packs = crate::assets::scan_resource_packs_dir(&rp_dir);
                self.resource_packs_snapshot = self.settings.selected_resource_packs.clone();
                self.push_screen(ScreenState::ResourcePacks);
            }
            UiAction::ResourcePackSelect(scan_idx) => {
                if let Some(pack) = self.scanned_resource_packs.get(scan_idx) {
                    if !self.settings.selected_resource_packs.contains(&pack.id) {
                        self.settings
                            .selected_resource_packs
                            .insert(0, pack.id.clone());
                    }
                }
            }
            UiAction::ResourcePackUnselect(sel_idx) => {
                if sel_idx < self.settings.selected_resource_packs.len() {
                    self.settings.selected_resource_packs.remove(sel_idx);
                }
            }
            UiAction::ResourcePackMoveUp(idx) => {
                if idx > 0 && idx < self.settings.selected_resource_packs.len() {
                    self.settings.selected_resource_packs.swap(idx - 1, idx);
                }
            }
            UiAction::ResourcePackMoveDown(idx) => {
                if idx + 1 < self.settings.selected_resource_packs.len() {
                    self.settings.selected_resource_packs.swap(idx, idx + 1);
                }
            }
            UiAction::ResourcePackApplyAndBack => {
                let changed = self.settings.selected_resource_packs != self.resource_packs_snapshot;
                self.pop_screen();
                if changed {
                    self.settings.save(&self.config_path);
                    let count = self.settings.selected_resource_packs.len();
                    let msg = if count == 0 {
                        "已切换回默认原版资源包".to_owned()
                    } else {
                        format!("正在后台重载 {count} 个资源包...")
                    };
                    self.spawn_async_atlas_reload(None, None, msg);
                }
            }
            UiAction::OpenVideoSettings => {
                self.push_screen(ScreenState::VideoSettings);
            }
            UiAction::OpenFontSettings => self.push_screen(ScreenState::FontSettings),
            UiAction::ToggleForceUnicode => {
                self.force_unicode_font = !self.force_unicode_font;
                self.set_toast(format!(
                    "强制使用 Unicode 字体: {}",
                    if self.force_unicode_font {
                        "开"
                    } else {
                        "关"
                    }
                ));
            }
            UiAction::CycleFov => {
                self.fov_deg = if self.fov_deg < 70.0 {
                    70.0
                } else if self.fov_deg < 80.0 {
                    80.0
                } else if self.fov_deg < 90.0 {
                    90.0
                } else if self.fov_deg < 100.0 {
                    100.0
                } else if self.fov_deg < 110.0 {
                    110.0
                } else if self.fov_deg < 125.0 {
                    125.0
                } else if self.fov_deg < 135.0 {
                    135.0
                } else {
                    70.0
                };
                self.camera.fov_radians = self.fov_deg.to_radians();
                self.persist_settings();
                self.set_toast(format!("FOV -> {:.0} deg", self.fov_deg));
            }
            other => return Some(other),
        }
        None
    }

}
