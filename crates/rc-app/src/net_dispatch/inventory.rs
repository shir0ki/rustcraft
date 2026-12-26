//! Container, inventory slot, recipe book, merchant, map & vitals event handlers.

use super::record_container_state_id;
use super::super::*;

impl App {
    pub(super) fn dispatch_inventory_event(&mut self, wev: WorldEvent) -> Option<WorldEvent> {
        match wev {
            WorldEvent::HealthUpdate {
                health,
                food,
                saturation,
            } => {
                let safe_health = if health.is_finite() {
                    health.clamp(0.0, 20.0)
                } else {
                    self.inventory.health
                };
                if safe_health < self.inventory.health - 0.1 {
                    self.damage_flash = 1.0;
                    self.audio.play(SoundEvent::Hurt);
                }
                self.inventory.health = safe_health;
                self.inventory.hunger = (food as f32).clamp(0.0, 20.0);
                if saturation.is_finite() {
                    self.inventory.saturation = saturation.clamp(0.0, 20.0);
                }
                if safe_health <= 0.0 && self.screen != ScreenState::Dead {
                    self.death_anim_secs = 0.0;
                    self.damage_flash = 1.0;
                    self.set_screen(ScreenState::Dead);
                }
            }
            WorldEvent::ExperienceUpdate {
                progress, level, ..
            } => {
                if progress.is_finite() {
                    self.inventory.xp_progress = progress.clamp(0.0, 1.0);
                }
                self.inventory.xp_level = level.max(0) as u32;
            }
            WorldEvent::HeldSlotUpdate { slot } => {
                self.inventory.selected_slot = (slot as usize).min(8);
                self.last_selected_slot = self.inventory.selected_slot;
            }
            WorldEvent::ContainerOpen {
                window_id,
                window_type,
                title,
            } => {
                self.remote_window_id = Some(window_id);
                self.remote_window_state_id = 0;
                let menu_name = self
                    .registry_store
                    .resolve_menu_type_name(window_type)
                    .map(|s| s.strip_prefix("minecraft:").unwrap_or(s));
                let is_lectern = menu_name == Some("lectern");
                if is_lectern {
                    self.vanilla_modals
                        .open_lectern_book(window_id, title.clone());
                    self.set_cursor_grab(false);
                    self.set_toast(format!("讲台: {title}"));
                } else {
                    self.inventory.open_remote_container(
                        window_id,
                        menu_name.unwrap_or("generic_9x3"),
                        title.clone(),
                    );
                    let target_screen = match menu_name {
                        Some("anvil") => ScreenState::Anvil,
                        Some("beacon") => ScreenState::Beacon,
                        Some("blast_furnace" | "furnace" | "smoker") => ScreenState::Furnace,
                        Some("brewing_stand") => ScreenState::BrewingStand,
                        Some("crafting") => ScreenState::CraftingTable,
                        Some("enchantment") => ScreenState::EnchantingTable,
                        Some("grindstone") => ScreenState::Grindstone,
                        Some("loom") => ScreenState::Loom,
                        Some("merchant") => ScreenState::VillagerTrade,
                        Some("smithing") => ScreenState::SmithingTable,
                        Some("cartography_table") => ScreenState::CartographyTable,
                        Some("stonecutter") => ScreenState::Stonecutter,
                        Some("crafter_3x3") => ScreenState::Crafter,
                        _ => ScreenState::Chest,
                    };
                    self.set_screen(target_screen);
                    self.set_toast(format!("Container: {title}"));
                }
            }
            WorldEvent::ContainerClose { window_id } => {
                self.inventory.close_remote_container(window_id);
                if self.vanilla_modals.book_lectern_window_id == Some(window_id) {
                    self.vanilla_modals.book_open = false;
                    self.vanilla_modals.book_lectern_window_id = None;
                    self.set_cursor_grab(self.screen.captures_cursor());
                }
                if self.remote_window_id == Some(window_id) {
                    self.remote_window_id = None;
                    self.remote_window_state_id = 0;
                    if matches!(
                        self.screen,
                        ScreenState::Chest
                            | ScreenState::CraftingTable
                            | ScreenState::Furnace
                            | ScreenState::BrewingStand
                            | ScreenState::VillagerTrade
                            | ScreenState::SmithingTable
                            | ScreenState::Anvil
                            | ScreenState::EnchantingTable
                            | ScreenState::Stonecutter
                            | ScreenState::Loom
                            | ScreenState::Grindstone
                            | ScreenState::CartographyTable
                            | ScreenState::Beacon
                            | ScreenState::Crafter
                    ) {
                        self.set_screen(ScreenState::InGame);
                    }
                }
            }
            WorldEvent::ContainerSetSlot {
                window_id,
                state_id,
                slot,
                item_count,
                item_id,
                components,
            } => {
                record_container_state_id(
                    self.remote_window_id,
                    &mut self.remote_window_state_id,
                    window_id,
                    state_id,
                );
                self.inventory.apply_server_container_slot(
                    window_id,
                    state_id,
                    slot,
                    item_count,
                    item_id,
                    components,
                    &mut self.offhand_slot,
                );
                if (window_id == 0 && slot == 6) || (window_id == -2 && slot == 38) {
                    self.local_chest_elytra_intact =
                        self.inventory.armor_stacks[1].as_ref().is_some_and(|s| {
                            let is_elytra = self.inventory.catalog[s.catalog_idx].id == "elytra";
                            let intact = s.components.as_ref().is_none_or(|c| {
                                match (c.damage, c.max_damage) {
                                    (Some(dmg), Some(max_d)) => dmg < max_d.saturating_sub(1),
                                    _ => true,
                                }
                            });
                            is_elytra && intact
                        });
                }
            }
            WorldEvent::ContainerSetContent {
                window_id,
                state_id,
                slots,
                slot_components,
                carried,
                carried_components,
            } => {
                record_container_state_id(
                    self.remote_window_id,
                    &mut self.remote_window_state_id,
                    window_id,
                    state_id,
                );
                // N23: Unconditionally overwrite local prediction & cancel any unfinished drag state.
                self.inventory.apply_server_container_content(
                    window_id,
                    state_id,
                    &slots,
                    &slot_components,
                    carried,
                    carried_components,
                    &mut self.offhand_slot,
                );
                if window_id == 0 {
                    self.local_chest_elytra_intact =
                        self.inventory.armor_stacks[1].as_ref().is_some_and(|s| {
                            let is_elytra = self.inventory.catalog[s.catalog_idx].id == "elytra";
                            let intact = s.components.as_ref().is_none_or(|c| {
                                match (c.damage, c.max_damage) {
                                    (Some(dmg), Some(max_d)) => dmg < max_d.saturating_sub(1),
                                    _ => true,
                                }
                            });
                            is_elytra && intact
                        });
                }
            }
            WorldEvent::SetCooldown {
                cooldown_group,
                ticks,
            } => {
                self.inventory.set_item_cooldown(&cooldown_group, ticks);
            }
            WorldEvent::UpdateRecipes {
                property_set_count,
                stonecutter_count,
            } => {
                self.push_chat(format!(
                    "[Recipes] Synced {property_set_count} property sets, {stonecutter_count} stonecutter recipes"
                ));
            }
            WorldEvent::RecipeBookAdd { entries, replace } => {
                #[cfg(feature = "bedrock-experimental")]
                {
                    let notify = self.recipe_book.apply_recipe_book_add(&entries, replace);
                    if notify > 0 {
                        let label = if notify == 1 {
                            entries
                                .iter()
                                .find(|e| e.show_notification)
                                .and_then(|e| e.result_item_id)
                                .and_then(|id| {
                                    let (cat_idx, resolved) =
                                        self.inventory.resolve_protocol_item_id(id);
                                    self.inventory
                                        .catalog
                                        .get(cat_idx)
                                        .map(|d| d.name.to_owned())
                                        .or(resolved)
                                })
                                .map(|name| format!("解锁新配方: {name}"))
                                .unwrap_or_else(|| "解锁了 1 个新配方!".to_owned())
                        } else {
                            format!("解锁了 {notify} 个新配方!")
                        };
                        self.set_toast(label);
                        self.audio.play(SoundEvent::UiClick);
                    }
                }
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = (entries, replace);
            }
            WorldEvent::RecipeBookRemove { display_ids } => {
                #[cfg(feature = "bedrock-experimental")]
                self.recipe_book.apply_recipe_book_remove(&display_ids);
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = display_ids;
            }
            WorldEvent::RecipeBookSettings {
                crafting_open,
                crafting_filtered,
                furnace_open,
                furnace_filtered,
                blast_furnace_open,
                blast_furnace_filtered,
                smoker_open,
                smoker_filtered,
            } => {
                #[cfg(feature = "bedrock-experimental")]
                self.recipe_book.apply_recipe_book_settings(
                    crafting_open,
                    crafting_filtered,
                    furnace_open,
                    furnace_filtered,
                    blast_furnace_open,
                    blast_furnace_filtered,
                    smoker_open,
                    smoker_filtered,
                );
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = (
                    crafting_open,
                    crafting_filtered,
                    furnace_open,
                    furnace_filtered,
                    blast_furnace_open,
                    blast_furnace_filtered,
                    smoker_open,
                    smoker_filtered,
                );
            }
            WorldEvent::OpenBook { hand } => {
                let slot = if hand == 1 {
                    40
                } else {
                    self.inventory.selected_slot as i32
                };
                let stack = if hand == 1 {
                    self.inventory.offhand_stack.as_ref()
                } else {
                    self.inventory.hotbar[self.inventory.selected_slot].as_ref()
                };
                let item_id = stack
                    .and_then(|st| self.inventory.catalog.get(st.catalog_idx))
                    .map(|c| c.id)
                    .unwrap_or("");
                let is_writable = item_id == "writable_book";
                let custom_title = stack
                    .and_then(|st| st.components.as_ref())
                    .and_then(|c| c.custom_name.as_ref())
                    .map(|tc| {
                        rc_proto::text_component::flatten_text_component(tc, &|_| None)
                            .into_iter()
                            .map(|sp| sp.text)
                            .collect::<String>()
                    });
                self.vanilla_modals
                    .open_hand_book(slot, is_writable, custom_title);
                self.set_cursor_grab(false);
            }
            WorldEvent::ContainerSetData {
                property, value, ..
            } => {
                self.vanilla_modals
                    .apply_container_property_for_screen(self.screen, property, value);
                match self.screen {
                    ScreenState::Furnace => match property {
                        0 => self.inventory.furnace.burn_remaining = (value.max(0) as f32) / 20.0,
                        1 => self.inventory.furnace.burn_max = (value.max(1) as f32) / 20.0,
                        2 => self.inventory.furnace.smelt_progress = (value.max(0) as f32) / 20.0,
                        3 => self.inventory.furnace.smelt_duration = (value.max(1) as f32) / 20.0,
                        _ => {}
                    },
                    ScreenState::BrewingStand => match property {
                        0 => {
                            let ticks_left = value.clamp(0, 400) as f32;
                            self.inventory.brewing_stand.brew_secs = (400.0 - ticks_left) / 20.0;
                        }
                        1 => {
                            self.inventory.brewing_stand.fuel_uses = value.clamp(0, 20) as u8;
                        }
                        _ => {}
                    },
                    ScreenState::Anvil if property == 0 => {
                        self.vanilla_modals.anvil_cost = value.max(0);
                    }
                    ScreenState::Crafter if (0..=8).contains(&property) => {
                        self.inventory
                            .set_crafter_slot_disabled(property as usize, value != 0);
                    }
                    _ => {}
                }
            }
            WorldEvent::MapItemData {
                map_id,
                scale,
                locked,
                decorations,
                x,
                z,
                w,
                h,
                data,
            } => {
                self.map_store.update_map_with_decorations(
                    map_id,
                    scale,
                    locked,
                    decorations,
                    x,
                    z,
                    w,
                    h,
                    &data,
                );
                if let (Some(canvas), Some(r)) =
                    (self.map_store.maps.get(&map_id), self.renderer.as_mut())
                {
                    let rgba = canvas.to_rgba_128x128();
                    let _ = r.upload_map_canvas(map_id, &rgba);
                }
            }
            WorldEvent::MerchantOffers {
                window_id, offers, ..
            } => {
                if self.remote_window_id.is_some() && self.remote_window_id != Some(window_id) {
                    return None;
                }
                self.vanilla_modals.merchant_offers = offers
                    .into_iter()
                    .map(
                        |(cost_a_id, cost_a_count, result_id, result_count, uses, max_uses)| {
                            ui::vanilla_modals::MerchantOffer {
                                cost_a_id,
                                cost_a_count,
                                result_id,
                                result_count,
                                uses,
                                max_uses,
                            }
                        },
                    )
                    .collect();
            }
            WorldEvent::BedrockInventoryContent { .. }
            | WorldEvent::BedrockInventorySlot { .. } => {}
            other => return Some(other),
        }
        None
    }

}
