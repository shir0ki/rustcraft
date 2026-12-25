//! Mouse look camera control, cursor movement tracking & scroll-wheel hotbar/UI cycling.

use crate::*;

impl App {
    pub(super) fn handle_mouse_wheel(&mut self, delta: MouseScrollDelta) {
        let scroll_scale =
            (self.settings.controls.scroll_sensitivity as f32 / 100.0).clamp(0.5, 2.0);
        let y = match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                if self.settings.controls.discrete_scrolling {
                    y.signum()
                } else {
                    y * scroll_scale
                }
            }
            MouseScrollDelta::PixelDelta(pos) => {
                if self.settings.controls.discrete_scrolling {
                    (pos.y as f32).signum()
                } else {
                    (pos.y as f32 / 24.0) * scroll_scale
                }
            }
        };
        if self.screen == ScreenState::InGame
            && self.fly_mode
            && (self.keys.contains(&KeyCode::AltLeft) || self.keys.contains(&KeyCode::AltRight))
        {
            let step = if y > 0.0 {
                1.15
            } else if y < 0.0 {
                1.0 / 1.15
            } else {
                1.0
            };
            self.fly_speed_mult = (self.fly_speed_mult * step).clamp(0.2, 4.0);
            self.set_toast(format!("FLY SPEED: {:.1}x", self.fly_speed_mult));
            return;
        }
        if matches!(
            self.screen,
            ScreenState::Inventory
                | ScreenState::CraftingTable
                | ScreenState::Furnace
                | ScreenState::Chest
        ) && y.abs() > 0.0
        {
            let step = if y > 0.0 { -1 } else { 1 };
            if let Some(hit) = crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc)
            {
                if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                    if let Some(tx) = self.inventory.scroll_bundle_slot(proto_slot, step) {
                        if let Some(net) = &self.net {
                            net.send_select_bundle_item(tx.slot_id, tx.selected_item_index);
                        }
                        return;
                    }
                }
            }
        }
        if self.screen == ScreenState::Inventory {
            if self.inventory.mode != GameMode::Creative
                && !self.inventory.bundle_contents.items.is_empty()
                && y.abs() > 0.0
            {
                self.inventory
                    .bundle_contents
                    .cycle_selection(if y > 0.0 { -1 } else { 1 });
                return;
            }
            if self.inventory.mode == GameMode::Creative {
                let active_tab = self.inventory.active_tab.min(12);
                let count = self
                    .inventory
                    .hud_sprites
                    .creative_tabs
                    .get(active_tab)
                    .map(|v| v.len())
                    .unwrap_or(0)
                    .max(self.inventory.catalog.len());
                let max_row = count.div_ceil(9).saturating_sub(5);
                if y < 0.0 {
                    self.inventory.creative_scroll_row =
                        (self.inventory.creative_scroll_row + 1).min(max_row);
                } else if y > 0.0 {
                    self.inventory.creative_scroll_row =
                        self.inventory.creative_scroll_row.saturating_sub(1);
                }
                return;
            }
        }
        if self.screen == ScreenState::Statistics {
            let total = crate::ui::screens::statistics::statistics_rows_for_category(
                &self.vanilla_modals,
                self.vanilla_modals.statistics_category,
            )
            .len();
            let max_scroll =
                total.saturating_sub(crate::ui::screens::statistics::STATISTICS_VISIBLE_ROWS);
            if y < 0.0 {
                self.vanilla_modals.statistics_scroll =
                    (self.vanilla_modals.statistics_scroll + 1).min(max_scroll);
            } else if y > 0.0 {
                self.vanilla_modals.statistics_scroll =
                    self.vanilla_modals.statistics_scroll.saturating_sub(1);
            }
            return;
        }
        if self.screen == ScreenState::KeyBinds {
            let max_scroll = (crate::settings::KEYBIND_COUNT + 4).saturating_sub(8);
            if y < 0.0 {
                self.keybind_scroll = (self.keybind_scroll + 1).min(max_scroll);
            } else if y > 0.0 {
                self.keybind_scroll = self.keybind_scroll.saturating_sub(1);
            }
            return;
        }
        if self.screen == ScreenState::Language {
            let total = i18n::filter_languages(&self.language_search).len();
            let max_scroll = total.saturating_sub(8);
            if y < 0.0 {
                self.language_scroll = (self.language_scroll + 1).min(max_scroll);
            } else if y > 0.0 {
                self.language_scroll = self.language_scroll.saturating_sub(1);
            }
            return;
        }
        if self.screen == ScreenState::Chat {
            let max_scroll = self.chat_history.len().saturating_mul(3);
            if y > 0.0 {
                self.chat_scroll = (self.chat_scroll + 2).min(max_scroll);
            } else if y < 0.0 {
                self.chat_scroll = self.chat_scroll.saturating_sub(2);
            }
            return;
        }
        if self.screen == ScreenState::SingleplayerWorlds {
            #[cfg(feature = "offline-sandbox")]
            let max_scroll = self.local_worlds.len().saturating_sub(3);
            #[cfg(not(feature = "offline-sandbox"))]
            let max_scroll = 0usize;
            if y < 0.0 {
                self.world_scroll = (self.world_scroll + 1).min(max_scroll);
            } else if y > 0.0 {
                self.world_scroll = self.world_scroll.saturating_sub(1);
            }
            return;
        }
        if self.screen != ScreenState::InGame {
            return;
        }
        if self.spectator.active {
            self.spectator.adjust_speed(y);
        } else if y > 0.0 {
            self.cycle_slot(-1);
        } else if y < 0.0 {
            self.cycle_slot(1);
        }
    }

    pub(super) fn handle_cursor_moved(&mut self, position: winit::dpi::PhysicalPosition<f64>) {
        if let Some(w) = self.window.as_ref() {
            let sz = w.inner_size();
            if sz.width > 0 && sz.height > 0 {
                let vp = crate::ui::theme::GuiViewport::compute(
                    sz.width,
                    sz.height,
                    self.settings.video.gui_scale,
                );
                crate::ui::theme::set_active_gui_viewport(
                    sz.width,
                    sz.height,
                    self.settings.video.gui_scale,
                );
                if self.cursor_grabbed
                    && self.screen == ScreenState::InGame
                    && (!self.settings.controls.raw_input || self.cursor_grab_confined)
                {
                    let cx = sz.width as f64 * 0.5;
                    let cy = sz.height as f64 * 0.5;
                    let (px, py) = self.last_cursor_phys.unwrap_or((cx, cy));
                    let dx = position.x - px;
                    let dy = position.y - py;
                    if !self.settings.controls.raw_input && (dx.abs() > 1e-4 || dy.abs() > 1e-4) {
                        let zoom = self.camera.spyglass_sensitivity_scale();
                        let (dyaw, dpitch) = crate::camera::mojang_mouse_delta_radians(
                            dx,
                            dy,
                            self.mouse_sens,
                            self.settings.controls.invert_mouse,
                            zoom,
                        );
                        self.camera.apply_look_delta(dyaw, dpitch);
                    }
                    // Multi-monitor anti-escape recenter in Confined or non-Raw-Input mode
                    if (position.x - cx).abs() > 48.0 || (position.y - cy).abs() > 48.0 {
                        let _ = w.set_cursor_position(winit::dpi::PhysicalPosition::new(cx, cy));
                        self.last_cursor_phys = Some((cx, cy));
                    } else {
                        self.last_cursor_phys = Some((position.x, position.y));
                    }
                    return;
                }
                self.cursor_ndc = vp.physical_to_ndc(position.x as f32, position.y as f32);
                if self.active_slider_drag.is_some() {
                    self.apply_active_slider_drag(self.cursor_ndc.0);
                }
                if self.screen == ScreenState::Advancements
                    && self.vanilla_modals.advancements_dragging
                {
                    let dx = self.cursor_ndc.0 - self.vanilla_modals.advancements_drag_last.0;
                    let dy = self.cursor_ndc.1 - self.vanilla_modals.advancements_drag_last.1;
                    self.vanilla_modals.advancements_pan[0] =
                        (self.vanilla_modals.advancements_pan[0] + dx).clamp(-1.4, 0.6);
                    self.vanilla_modals.advancements_pan[1] =
                        (self.vanilla_modals.advancements_pan[1] + dy).clamp(-0.6, 0.6);
                    self.vanilla_modals.advancements_drag_last = self.cursor_ndc;
                }
                if self.inventory.quick_craft.active
                    && matches!(
                        self.screen,
                        ScreenState::Inventory
                            | ScreenState::CraftingTable
                            | ScreenState::Furnace
                            | ScreenState::Chest
                    )
                {
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc)
                    {
                        if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                            if let Some(tx) = self.inventory.add_quick_craft_slot(proto_slot) {
                                self.send_click_tx(tx);
                            }
                        }
                    }
                }
            }
        }
    }
}
