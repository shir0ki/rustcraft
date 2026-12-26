//! UI hitbox testing, mouse button clicks/drags & touchscreen gesture dispatch.

use crate::*;

impl App {
    /// R52 (v52): Apply continuous mouse drag ratio along the active slider track.
    pub(super) fn apply_active_slider_drag(&mut self, cursor_x: f32) {
        let Some(drag) = self.active_slider_drag else {
            return;
        };
        let span = (drag.track_x1 - drag.track_x0).max(1e-4);
        let ratio = ((cursor_x - drag.track_x0) / span).clamp(0.0, 1.0);
        match drag.target {
            crate::app::SliderDragTarget::Video(opt) => {
                self.settings.video.apply_slider_ratio(opt, ratio);
            }
            crate::app::SliderDragTarget::Audio(opt_id) => {
                if self.settings.audio.apply_slider_ratio(opt_id, ratio) {
                    self.audio.apply_settings(&self.settings.audio);
                }
            }
        }
    }

    pub(super) fn handle_mouse_input(
        &mut self,
        event_loop: &ActiveEventLoop,
        state: ElementState,
        button: MouseButton,
    ) {
        if self.loading.is_some() {
            return;
        }
        // R57 (v57) / P1-F7-02: Interactive rich-text chat ClickEvent & external URL confirmation modal.
        // Always release held mining / shield-blocking state on MouseInput::Released even in Chat.
        if self.screen == ScreenState::Chat {
            if state == ElementState::Released {
                if button == MouseButton::Left {
                    self.reset_mining();
                } else if button == MouseButton::Right {
                    self.fp_arm.shield_blocking = false;
                }
                return;
            }
            if state == ElementState::Pressed && button == MouseButton::Left {
                let (nx, ny) = self.cursor_ndc;
                if self.vanilla_modals.pending_chat_url.is_some() {
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, (nx, ny))
                    {
                        self.audio.play(SoundEvent::UiClick);
                        self.handle_ui_action(hit.action, event_loop);
                    }
                    return;
                }
                if let Some(ce) = self
                    .chat_span_hitboxes
                    .iter()
                    .rev()
                    .find(|hb| hb.click_event.is_some() && hb.contains(nx, ny))
                    .and_then(|hb| hb.click_event.clone())
                {
                    self.audio.play(SoundEvent::UiClick);
                    match ce {
                        rc_proto::text_component::ClickEvent::OpenUrl(url) => {
                            if !self.settings.video.chat_web_links {
                                self.set_toast("Web links are disabled in Chat Settings".to_owned());
                            } else {
                                let lower = url.trim().to_ascii_lowercase();
                                if lower.starts_with("https://") || lower.starts_with("http://") {
                                    self.vanilla_modals.pending_chat_url = Some(url);
                                } else {
                                    self.set_toast("Blocked unsafe non-HTTP(S) link".to_owned());
                                }
                            }
                        }
                        rc_proto::text_component::ClickEvent::RunCommand(cmd) => {
                            let clean = cmd.trim().to_owned();
                            if !clean.is_empty() {
                                if let Some(net) = &self.net {
                                    net.send_chat(clean.clone());
                                }
                                self.push_chat(format!("> {clean}"));
                                self.set_screen(ScreenState::InGame);
                            }
                        }
                        rc_proto::text_component::ClickEvent::SuggestCommand(cmd) => {
                            self.chat_input = cmd.clone();
                            self.chat_editor.set_text(cmd);
                            self.refresh_chat_suggestions(false);
                            self.sync_os_ime();
                        }
                        rc_proto::text_component::ClickEvent::CopyToClipboard(val) => {
                            let ok = crate::platform::clipboard_write(&val);
                            self.set_toast(if ok {
                                "Copied to clipboard".to_owned()
                            } else {
                                "Clipboard unavailable".to_owned()
                            });
                        }
                    }
                }
            }
            return;
        }
        if state == ElementState::Released {
            if self.inventory.quick_craft.active
                && matches!(
                    button,
                    MouseButton::Left | MouseButton::Right | MouseButton::Middle
                )
            {
                if let Some(tx) = self.inventory.finish_quick_craft(&mut self.offhand_slot) {
                    self.send_click_tx(tx);
                }
            }
            if button == MouseButton::Left {
                self.vanilla_modals.advancements_dragging = false;
                if self.active_slider_drag.take().is_some() {
                    self.persist_settings();
                }
                self.reset_mining();
            } else if button == MouseButton::Right {
                self.fp_arm.shield_blocking = false;
            }
            return;
        }

        // N44 (v213): Bind Mouse Middle & Side 4/5 buttons while listening on KeyBinds screen
        if self.screen == ScreenState::KeyBinds {
            if let Some(target_idx) = self.keybind_listening {
                if let Some(name) = crate::settings::mouse_button_to_bind_name(button) {
                    self.settings.controls.set_bind(target_idx, Some(name));
                    self.keybind_listening = None;
                    self.audio.play(SoundEvent::UiClick);
                    self.persist_settings();
                    return;
                }
            }
        }

        // Modal screens (MainMenu, PauseMenu, Inventory, CraftingTable, Furnace, Social overlay)
        if self.screen.is_modal() || self.vanilla_modals.social_open {
            let (nx, ny) = self.cursor_ndc;
            let shift_held =
                self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
            let is_container_screen = matches!(
                self.screen,
                ScreenState::Inventory
                    | ScreenState::CraftingTable
                    | ScreenState::Furnace
                    | ScreenState::Chest
            );
            if let Some(hit) = crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, (nx, ny)) {
                #[cfg(feature = "bedrock-experimental")]
                if !matches!(hit.action, UiAction::RecipeBookFocusSearch) {
                    self.recipe_book.search_focused = false;
                }
                if is_container_screen {
                    if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                        // N22 Mode 3: Creative Middle-Click Clone (full stack)
                        if button == MouseButton::Middle {
                            self.dispatch_container_click(proto_slot, 2, 3);
                            self.audio.play(SoundEvent::UiClick);
                            return;
                        }
                        // N22 Mode 1: Shift + Left-Click Quick Move
                        if button == MouseButton::Left && shift_held {
                            self.dispatch_container_click(proto_slot, 0, 1);
                            self.audio.play(SoundEvent::UiClick);
                            return;
                        }
                        // N22 Mode 6: Double-click Left on same slot -> Pickup All matching stacks
                        if button == MouseButton::Left {
                            let now = Instant::now();
                            let is_double =
                                self.inventory
                                    .last_left_click
                                    .is_some_and(|(prev_s, prev_t)| {
                                        prev_s == proto_slot
                                            && now.duration_since(prev_t).as_millis() <= 300
                                    });
                            if is_double && self.inventory.cursor_item.is_some() {
                                self.inventory.last_left_click = None;
                                self.dispatch_container_click(proto_slot, 0, 6);
                                self.audio.play(SoundEvent::UiClick);
                                return;
                            }
                            self.inventory.last_left_click = Some((proto_slot, now));
                        }
                        // N22 Mode 5: Quick Craft drag when holding >= 2 items on Left/Right press
                        if matches!(button, MouseButton::Left | MouseButton::Right)
                            && self.inventory.cursor_item.as_ref().is_some_and(|cur| {
                                cur.count >= 2
                                    && self
                                        .inventory
                                        .protocol_slot_get(proto_slot)
                                        .is_none_or(|st| st.catalog_idx == cur.catalog_idx)
                            })
                        {
                            let drag_mode = if button == MouseButton::Left {
                                0u8
                            } else {
                                1u8
                            };
                            if let Some(start_tx) = self.inventory.begin_quick_craft(drag_mode) {
                                self.send_click_tx(start_tx);
                                if let Some(add_tx) =
                                    self.inventory.add_quick_craft_slot(proto_slot)
                                {
                                    self.send_click_tx(add_tx);
                                }
                                self.audio.play(SoundEvent::UiClick);
                                return;
                            }
                        }
                        // N22 Mode 0: Pickup (left=whole stack, right=half/place-1)
                        if matches!(button, MouseButton::Left | MouseButton::Right) {
                            let btn = if button == MouseButton::Right {
                                1i8
                            } else {
                                0i8
                            };
                            self.dispatch_container_click(proto_slot, btn, 0);
                            self.audio.play(SoundEvent::UiClick);
                            return;
                        }
                    }
                }
                match (button, hit.action) {
                    (
                        MouseButton::Left,
                        UiAction::PlaceServerRecipe {
                            recipe_id,
                            craft_idx,
                            ..
                        },
                    ) => {
                        self.handle_ui_action(
                            UiAction::PlaceServerRecipe {
                                recipe_id,
                                craft_idx,
                                make_all: shift_held,
                            },
                            event_loop,
                        );
                    }
                    (MouseButton::Left, UiAction::CraftRecipe(r_idx)) if shift_held => {
                        self.handle_ui_action(UiAction::CraftRecipeAll(r_idx), event_loop);
                    }
                    (
                        MouseButton::Left,
                        UiAction::VideoDragSlider {
                            option,
                            track_x0,
                            track_x1,
                        },
                    ) => {
                        self.active_slider_drag = Some(crate::app::ActiveSliderDrag {
                            target: crate::app::SliderDragTarget::Video(option),
                            track_x0,
                            track_x1,
                        });
                        self.apply_active_slider_drag(nx);
                        self.audio.play(SoundEvent::UiClick);
                    }
                    (
                        MouseButton::Left,
                        UiAction::AudioDragSlider {
                            opt_id,
                            track_x0,
                            track_x1,
                        },
                    ) => {
                        self.active_slider_drag = Some(crate::app::ActiveSliderDrag {
                            target: crate::app::SliderDragTarget::Audio(opt_id),
                            track_x0,
                            track_x1,
                        });
                        self.apply_active_slider_drag(nx);
                        self.audio.play(SoundEvent::UiClick);
                    }
                    (MouseButton::Left, act) => {
                        self.handle_ui_action(act, event_loop);
                    }
                    _ => {}
                }
            } else if self.screen == ScreenState::Advancements && button == MouseButton::Left {
                self.vanilla_modals.advancements_dragging = true;
                self.vanilla_modals.advancements_drag_last = (nx, ny);
            } else if is_container_screen {
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.recipe_book.search_focused = false;
                }
                // N22 Mode 0 slot=-999: clicking outside the container panel throws held cursor item
                if self.inventory.cursor_item.is_some()
                    && matches!(button, MouseButton::Left | MouseButton::Right)
                {
                    let btn = if button == MouseButton::Right {
                        1i8
                    } else {
                        0i8
                    };
                    self.dispatch_container_click(-999, btn, 0);
                    self.audio.play(SoundEvent::UiClick);
                }
            }
            return;
        }

        if !self.cursor_grabbed {
            self.set_cursor_grab(true);
            return;
        }
        match button {
            MouseButton::Left => {
                self.fp_arm.trigger_swing();
                self.try_primary_attack_or_mine();
            }
            MouseButton::Right => {
                // N17 (v186): Firework rocket boost while Elytra gliding + sync UseItem
                if self.elytra_gliding {
                    if let Some(fw_hand) = self.held_firework_rocket_hand() {
                        self.elytra_firework_boost_ticks = 24;
                        if let Some(net) = self.net.as_ref() {
                            net.send_use_item(
                                fw_hand,
                                self.camera.yaw.to_degrees(),
                                self.camera.pitch.to_degrees(),
                            );
                        }
                        self.fp_arm.trigger_swing();
                        return;
                    }
                }
                self.fp_arm.shield_blocking = true;
                if let Some(net) = self.net.as_ref() {
                    if self.offhand_render_info().is_shield {
                        net.send_use_item(
                            1,
                            self.camera.yaw.to_degrees(),
                            self.camera.pitch.to_degrees(),
                        );
                    }
                }
                self.try_interact_or_place();
            }
            MouseButton::Middle => {
                if let Some(hit) = self.current_target() {
                    let [bx, by, bz] = hit.block;
                    let target_blk = self.world.get_block(bx, by, bz);
                    if let Some(net) = self.net.as_ref() {
                        net.send_pick_item_from_block(bx, by, bz, false);
                    }
                    if let Some(name) = self.inventory.pick_block(target_blk, &self.registry) {
                        self.held_label_timer = Instant::now();
                        self.audio.play(SoundEvent::UiClick);
                        self.set_toast(format!("PICKED {}", name.to_ascii_uppercase()));
                    }
                }
            }
            other_btn => {
                // N44 (v213): Dispatch mouse side buttons 4/5 (Back/Forward) & custom mouse binds
                if self.settings.controls.matches_mouse_button(12, other_btn) {
                    if let Some(net) = self.net.as_ref() {
                        net.send_swap_offhand();
                    }
                    self.hand_swing = 0.6;
                } else if self.settings.controls.matches_mouse_button(10, other_btn) {
                    if let Some(net) = self.net.as_ref() {
                        net.send_drop_item(false);
                    }
                    self.hand_swing = 0.5;
                } else if self.settings.controls.matches_mouse_button(16, other_btn) {
                    self.camera.perspective = self.camera.perspective.cycle();
                } else if self.settings.controls.matches_mouse_button(11, other_btn) {
                    self.set_screen(ScreenState::Inventory);
                } else if self.settings.controls.matches_mouse_button(17, other_btn) {
                    self.hide_hud = !self.hide_hud;
                } else if self.settings.controls.matches_mouse_button(24, other_btn) {
                    let on = self.camera.toggle_cinematic();
                    self.set_toast(if on {
                        "电影镜头: 开启"
                    } else {
                        "电影镜头: 关闭"
                    });
                } else if self.settings.controls.matches_mouse_button(9, other_btn) {
                    if let Some(hit) = self.current_target() {
                        let [bx, by, bz] = hit.block;
                        if let Some(net) = self.net.as_ref() {
                            net.send_pick_item_from_block(bx, by, bz, false);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn handle_touch_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        touch: winit::event::Touch,
    ) {
        if self.loading.is_some() {
            return;
        }
        let (w, h) = self
            .window
            .as_ref()
            .map(|win| {
                let sz = win.inner_size();
                (sz.width.max(1) as f32, sz.height.max(1) as f32)
            })
            .unwrap_or((1280.0, 720.0));
        let x = touch.location.x as f32;
        let y = touch.location.y as f32;
        let in_game = self.screen == ScreenState::InGame;
        let out = match touch.phase {
            winit::event::TouchPhase::Started => {
                self.touch.on_touch_start(touch.id, x, y, w, h, in_game)
            }
            winit::event::TouchPhase::Moved => {
                self.touch.on_touch_move(touch.id, x, y);
                None
            }
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                if !self.touch.mine_held() {
                    self.reset_mining();
                }
                self.touch.on_touch_end(touch.id, x, y)
            }
        };
        if let Some(ev) = out {
            match ev {
                TouchEventOut::UiTap(tx, ty) => {
                    let vp = crate::ui::theme::GuiViewport::compute(
                        w as u32,
                        h as u32,
                        self.settings.video.gui_scale,
                    );
                    self.cursor_ndc = vp.physical_to_ndc(tx, ty);
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_physical(&self.ui_hitboxes, (tx, ty), &vp)
                    {
                        self.handle_ui_action(hit.action, event_loop);
                    }
                }
                TouchEventOut::HotbarSelect(slot) => {
                    self.inventory.selected_slot = slot.min(8);
                    self.audio.play(SoundEvent::UiClick);
                }
                TouchEventOut::AttackTap => self.try_primary_attack_or_mine(),
                TouchEventOut::UseTap => self.try_interact_or_place(),
                TouchEventOut::ToggleSneak => {
                    self.set_toast(if self.touch.sneak_toggled {
                        "SNEAK: ON"
                    } else {
                        "SNEAK: OFF"
                    });
                }
                TouchEventOut::ToggleInventory => self.set_screen(ScreenState::Inventory),
                TouchEventOut::ToggleChat => self.set_screen(ScreenState::Chat),
                TouchEventOut::TogglePause => self.set_screen(ScreenState::PauseMenu),
                TouchEventOut::ToggleCameraF5 => {
                    self.camera.perspective = self.camera.perspective.cycle();
                    self.set_toast(format!("Camera -> {}", self.camera.perspective.label()));
                }
                TouchEventOut::ToggleTabList => {
                    self.touch_tab_toggle = !self.touch_tab_toggle;
                }
                TouchEventOut::DropOrOffhand => {
                    if self.edition_state.edition == rc_proto::ServerEdition::Java {
                        if let Some(net) = self.net.as_ref() {
                            net.send_swap_offhand();
                        }
                        self.set_toast("Swapped Off-Hand");
                    } else if let Some(net) = self.net.as_ref() {
                        net.send_drop_item(false);
                    }
                }
            }
        }
    }
}
