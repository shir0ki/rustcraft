//! Gamepad action dispatch (modal D-Pad focus navigation, container clicks, and gameplay shortcuts).

use crate::*;

impl App {
    pub(super) fn dispatch_gamepad_actions(&mut self, actions: Vec<GamepadAction>) {
        let in_modal = self.screen.is_modal();
        let is_container = matches!(
            self.screen,
            ScreenState::Inventory
                | ScreenState::CraftingTable
                | ScreenState::Furnace
                | ScreenState::Chest
        );
        for act in actions {
            match act {
                // D-Pad magnetic focus navigation across menus & inventory grids
                GamepadAction::NavUp
                | GamepadAction::NavDown
                | GamepadAction::NavLeft
                | GamepadAction::NavRight
                    if in_modal =>
                {
                    let dir = match act {
                        GamepadAction::NavUp => (0.0, 1.0),
                        GamepadAction::NavDown => (0.0, -1.0),
                        GamepadAction::NavLeft => (-1.0, 0.0),
                        _ => (1.0, 0.0),
                    };
                    if let Some(idx) = crate::ui::screens::find_magnetic_hitbox(
                        &self.ui_hitboxes,
                        self.cursor_ndc,
                        dir,
                    ) {
                        let hb = self.ui_hitboxes[idx];
                        self.cursor_ndc = (0.5 * (hb.x0 + hb.x1), 0.5 * (hb.y0 + hb.y1));
                        self.audio.play(SoundEvent::UiClick);
                    }
                }
                // Modal container actions — A=pickup/place, X=half/single, Y=quick-move, B=close
                GamepadAction::UiConfirmA if is_container => {
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc)
                    {
                        if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                            self.dispatch_container_click(proto_slot, 0, 0);
                            self.audio.play(SoundEvent::UiClick);
                        }
                    }
                }
                GamepadAction::UiHalfX if is_container => {
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc)
                    {
                        if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                            self.dispatch_container_click(proto_slot, 1, 0);
                            self.audio.play(SoundEvent::UiClick);
                        }
                    }
                }
                GamepadAction::UiQuickMoveY if is_container => {
                    if let Some(hit) =
                        crate::ui::UiHitbox::hit_test_ndc(&self.ui_hitboxes, self.cursor_ndc)
                    {
                        if let Some(proto_slot) = self.protocol_slot_for_action(hit.action) {
                            self.dispatch_container_click(proto_slot, 0, 1);
                            self.audio.play(SoundEvent::UiClick);
                        }
                    }
                }
                GamepadAction::UiCancelB if in_modal => {
                    if is_container || self.screen == ScreenState::PauseMenu {
                        self.set_screen(ScreenState::InGame);
                    } else {
                        self.pop_screen();
                    }
                    self.audio.play(SoundEvent::UiClick);
                }
                GamepadAction::HotbarPrev if !in_modal => self.cycle_slot(-1),
                GamepadAction::HotbarNext if !in_modal => self.cycle_slot(1),
                GamepadAction::UseItem if self.screen == ScreenState::InGame => {
                    self.try_interact_or_place();
                }
                GamepadAction::AttackTap if self.screen == ScreenState::InGame => {
                    self.fp_arm.trigger_swing();
                    self.try_primary_attack_or_mine();
                }
                GamepadAction::ToggleInventory if !is_container => {
                    if self.screen == ScreenState::InGame {
                        self.set_screen(ScreenState::Inventory);
                    }
                }
                GamepadAction::TogglePause => {
                    if self.screen == ScreenState::InGame {
                        self.set_screen(ScreenState::PauseMenu);
                    } else if self.screen.is_modal() {
                        self.set_screen(ScreenState::InGame);
                    }
                }
                GamepadAction::ToggleDebug => {
                    self.show_debug_hud = !self.show_debug_hud;
                }
                GamepadAction::ToggleFly if !in_modal => {
                    self.fly_mode = !self.fly_mode;
                    self.set_toast(if self.fly_mode { "FLY: ON" } else { "FLY: OFF" });
                }
                GamepadAction::ToggleCameraF5 if !in_modal => {
                    self.camera.perspective = self.camera.perspective.cycle();
                    self.set_toast(format!("Camera -> {}", self.camera.perspective.label()));
                }
                GamepadAction::ToggleSneak if !in_modal => {
                    self.touch.sneak_toggled = !self.touch.sneak_toggled;
                }
                _ => {}
            }
        }
    }
}
