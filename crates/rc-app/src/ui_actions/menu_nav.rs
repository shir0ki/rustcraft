//! Menu navigation, workstation, world-select & pause-screen UI action handlers.

use super::super::*;

impl App {
    pub(super) fn handle_menu_nav_action(&mut self, action: UiAction, event_loop: &ActiveEventLoop) {
        match action {
            UiAction::PlaySingleplayer => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                    self.world_search.clear();
                    self.world_scroll = 0;
                    if self.selected_world_idx >= self.local_worlds.len() {
                        self.selected_world_idx = 0;
                    }
                }
                self.nav_stack.clear();
                self.set_screen(ScreenState::SingleplayerWorlds);
            }
            UiAction::OpenCreateWorld => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.create_world_draft = local_server::LocalWorldConfig::default();
                    self.create_world_seed_focused = false;
                    self.set_screen(ScreenState::CreateWorld);
                }
            }
            UiAction::SelectWorldRow(_idx) =>
            {
                #[cfg(feature = "offline-sandbox")]
                if _idx < self.local_worlds.len() {
                    self.selected_world_idx = _idx;
                }
            }
            UiAction::PlaySelectedWorld => {
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    self.launch_local_java_world(world.config);
                } else {
                    self.create_world_draft = local_server::LocalWorldConfig::default();
                    self.create_world_seed_focused = false;
                    self.set_screen(ScreenState::CreateWorld);
                }
            }
            UiAction::DeleteSelectedWorld => {
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx) {
                    self.pending_delete_world = Some(world.config.display_name.clone());
                }
            }
            UiAction::ConfirmDeleteWorld => {
                self.pending_delete_world = None;
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    match local_server::delete_local_world(
                        &self.assets_root,
                        &world.config.folder_name,
                    ) {
                        Ok(()) => {
                            self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                            if self.selected_world_idx >= self.local_worlds.len()
                                && self.selected_world_idx > 0
                            {
                                self.selected_world_idx -= 1;
                            }
                            self.set_toast(format!("已删除世界: {}", world.config.display_name));
                        }
                        Err(e) => self.set_toast(e),
                    }
                }
            }
            UiAction::CancelDeleteWorld => {
                self.pending_delete_world = None;
            }
            UiAction::CycleNewWorldGameMode => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.create_world_draft.gamemode = self.create_world_draft.gamemode.cycle();
                }
            }
            UiAction::CycleNewWorldDifficulty => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.create_world_draft.difficulty = self.create_world_draft.difficulty.cycle();
                }
            }
            UiAction::ToggleNewWorldCheats => {
                #[cfg(feature = "offline-sandbox")]
                {
                    self.create_world_draft.allow_cheats = !self.create_world_draft.allow_cheats;
                }
            }
            UiAction::FocusNewWorldName => {
                self.create_world_seed_focused = false;
            }
            UiAction::FocusNewWorldSeed => {
                self.create_world_seed_focused = true;
            }
            UiAction::ConfirmCreateWorld => {
                #[cfg(feature = "offline-sandbox")]
                {
                    let worlds_dir = self.assets_root.join("server").join("worlds");
                    let mut cfg = self.create_world_draft.clone();
                    if cfg.display_name.trim().is_empty() {
                        cfg.display_name = "新的世界".to_owned();
                    }
                    cfg.folder_name =
                        local_server::sanitize_world_folder(&cfg.display_name, &worlds_dir);
                    self.launch_local_java_world(cfg);
                }
            }
            UiAction::CancelLocalServer => {
                if self.connecting_mp_name.take().is_some() {
                    self.connecting_mp_status.clear();
                    self.net = None;
                    self.set_screen(ScreenState::Multiplayer);
                } else {
                    self.stop_local_singleplayer_backend();
                    #[cfg(feature = "offline-sandbox")]
                    {
                        self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                    }
                    self.set_screen(ScreenState::SingleplayerWorlds);
                }
            }
            UiAction::ResumeGame => self.set_screen(ScreenState::InGame),
            UiAction::OpenMainMenu => {
                self.stop_local_singleplayer_backend();
                self.nav_stack.clear();
                self.set_screen(ScreenState::MainMenu);
            }
            UiAction::BackScreen => {
                self.pop_screen();
            }
            UiAction::Noop => {}
            UiAction::QuitGame => {
                self.stop_local_singleplayer_backend();
                event_loop.exit();
            }
            UiAction::OpenMusicSounds => {
                self.push_screen(ScreenState::MusicSounds);
            }
            UiAction::OpenControls => {
                self.keybind_listening = None;
                self.push_screen(ScreenState::Controls);
            }
            UiAction::OpenMouseSettings => {
                self.push_screen(ScreenState::MouseSettings);
            }
            UiAction::OpenKeyBinds => {
                self.keybind_listening = None;
                self.push_screen(ScreenState::KeyBinds);
            }
            UiAction::AudioClickOption(opt_id) => {
                self.settings.audio.apply_option_click(opt_id);
                self.audio.apply_settings(&self.settings.audio);
                if opt_id == 12 {
                    self.audio.reload_device();
                    self.set_toast("音频输出设备已热重载");
                }
                self.subtitles.enabled = self.settings.audio.show_subtitles;
                self.persist_settings();
            }
            UiAction::AudioResetDefaults => {
                self.settings.audio = crate::settings::AudioSettings::default();
                self.audio.apply_settings(&self.settings.audio);
                self.subtitles.enabled = self.settings.audio.show_subtitles;
                self.persist_settings();
                self.set_toast("音频与 3D 音效设置已重置为默认");
            }
            UiAction::ControlsClickOption(opt_id) => {
                self.settings.controls.apply_option_click(opt_id);
                if !self.settings.controls.sneak_toggle {
                    self.sneak_toggled_on = false;
                }
                if !self.settings.controls.sprint_toggle {
                    self.sprint_toggled_on = false;
                }
                self.persist_settings();
            }
            UiAction::KeyBindStartCapture(idx) => {
                let i = idx as usize;
                if self.keybind_listening == Some(i) {
                    self.keybind_listening = None;
                } else if i < crate::settings::KEYBIND_COUNT {
                    self.keybind_listening = Some(i);
                }
            }
            UiAction::KeyBindResetOne(idx) => {
                self.keybind_listening = None;
                self.settings.controls.reset_one(idx as usize);
                self.persist_settings();
            }
            UiAction::KeyBindResetAll => {
                self.keybind_listening = None;
                self.settings.controls.reset_all();
                self.persist_settings();
                self.set_toast("所有按键绑定已重置为默认");
            }
            UiAction::KeyBindScroll(delta) => {
                let max_scroll = (crate::settings::KEYBIND_COUNT + 4).saturating_sub(8);
                if delta < 0 {
                    self.keybind_scroll = self.keybind_scroll.saturating_sub((-delta) as usize);
                } else {
                    self.keybind_scroll = (self.keybind_scroll + delta as usize).min(max_scroll);
                }
            }
            UiAction::DestroyHeldItem => {
                if self.net.is_some() {
                    if self.inventory.cursor_item.is_some() {
                        self.dispatch_container_click(-999, 0, 0);
                    } else if let Some(net) = self.net.as_ref() {
                        net.send_drop_item(true);
                    }
                } else if self.inventory.cursor_item.take().is_some() {
                    self.set_toast("已销毁手持物品".to_owned());
                } else {
                    let slot = self.inventory.selected_slot;
                    if self.inventory.hotbar[slot].take().is_some() {
                        self.set_toast("已销毁快捷栏物品".to_owned());
                    }
                }
            }
            UiAction::ToggleRecipeBook => {
                self.inventory.recipe_book_panel.open = !self.inventory.recipe_book_panel.open;
                if !self.inventory.recipe_book_panel.open {
                    self.inventory.recipe_book_panel.search_focused = false;
                }
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.recipe_book.open = self.inventory.recipe_book_panel.open;
                    if !self.recipe_book.open {
                        self.recipe_book.search_focused = false;
                    }
                }
                let tx = self.inventory.prepare_recipe_book_settings_tx(
                    self.inventory.recipe_book_panel.open,
                    self.inventory.recipe_book_panel.craftable_only,
                );
                if let Some(net) = self.net.as_ref() {
                    net.send_recipe_book_change_settings(tx.book_id, tx.open, tx.filtered);
                }
                self.set_toast(if self.inventory.recipe_book_panel.open {
                    "配方书: 开"
                } else {
                    "配方书: 关"
                });
            }
            UiAction::RecipeBookCategory(idx) => {
                #[cfg(feature = "bedrock-experimental")]
                if let Some(&cat) = ui::bedrock_recipe_book::RecipeCategory::ALL.get(idx) {
                    self.recipe_book.category = cat;
                    self.recipe_book.cursor = 0;
                    self.recipe_book.search_focused = false;
                }
                #[cfg(not(feature = "bedrock-experimental"))]
                let _ = idx;
            }
            UiAction::RecipeBookToggleCraftable => {
                self.inventory.recipe_book_panel.craftable_only =
                    !self.inventory.recipe_book_panel.craftable_only;
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.recipe_book.craftable_only =
                        self.inventory.recipe_book_panel.craftable_only;
                    self.recipe_book.cursor = 0;
                }
                let tx = self.inventory.prepare_recipe_book_settings_tx(
                    self.inventory.recipe_book_panel.open,
                    self.inventory.recipe_book_panel.craftable_only,
                );
                if let Some(net) = self.net.as_ref() {
                    net.send_recipe_book_change_settings(tx.book_id, tx.open, tx.filtered);
                }
                self.set_toast(if self.inventory.recipe_book_panel.craftable_only {
                    "配方筛选: 仅显示可合成"
                } else {
                    "配方筛选: 显示全部"
                });
            }
            UiAction::RecipeBookFocusSearch => {
                self.inventory.recipe_book_panel.search_focused = true;
                #[cfg(feature = "bedrock-experimental")]
                {
                    self.recipe_book.search_focused = true;
                }
            }
            UiAction::PlaceServerRecipe {
                recipe_id,
                craft_idx,
                make_all,
            } => {
                if let Some(net) = self.net.as_ref() {
                    let wid = self.inventory.current_window_id();
                    net.send_place_recipe(wid, recipe_id, make_all);
                    self.set_toast(if make_all {
                        format!("已请求一键摆放全部配方 #{recipe_id}")
                    } else {
                        format!("已请求摆放配方 #{recipe_id}")
                    });
                } else if let Some(ci) = craft_idx {
                    let res = if make_all {
                        self.inventory.craft_recipe_all(ci)
                    } else {
                        self.inventory.craft_recipe(ci)
                    };
                    if let Some(msg) = res {
                        self.set_toast(msg.clone());
                        self.push_chat(msg);
                        self.held_label_timer = Instant::now();
                    } else {
                        self.set_toast("合成材料不足");
                    }
                }
            }
            UiAction::CraftRecipeAll(r_idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_place_recipe(self.inventory.current_window_id(), r_idx as i32, true);
                    self.set_toast("Sent recipe request to server");
                } else if let Some(msg) = self.inventory.craft_recipe_all(r_idx) {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.held_label_timer = Instant::now();
                } else {
                    self.set_toast("Missing crafting ingredients");
                }
            }
            UiAction::SplitHotbarSlot(slot) => {
                let proto_slot = self
                    .protocol_slot_for_action(UiAction::SelectHotbarSlot(slot))
                    .unwrap_or((36 + slot) as i16);
                self.dispatch_container_click(proto_slot, 1, 0);
                #[cfg(feature = "bedrock-experimental")]
                if let Some(net) = self.net.as_ref() {
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(
                            self.inventory.current_state_id(),
                            slot as u8,
                            (slot as u8 + 9) % 36,
                            1,
                        );
                    }
                }
            }
            UiAction::QuickMoveHotbarSlot(slot) => {
                let proto_slot = self
                    .protocol_slot_for_action(UiAction::SelectHotbarSlot(slot))
                    .unwrap_or((36 + slot) as i16);
                self.dispatch_container_click(proto_slot, 0, 1);
                #[cfg(feature = "bedrock-experimental")]
                if let Some(net) = self.net.as_ref() {
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(
                            self.inventory.current_state_id(),
                            slot as u8,
                            (slot as u8 + 9) % 36,
                            64,
                        );
                    }
                }
            }
            UiAction::ClickStorageSlot(slot) => {
                let shift = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                let proto_slot = self
                    .protocol_slot_for_action(UiAction::ClickStorageSlot(slot))
                    .unwrap_or((9 + slot) as i16);
                self.dispatch_container_click(proto_slot, 0, if shift { 1 } else { 0 });
                #[cfg(feature = "bedrock-experimental")]
                if let Some(net) = self.net.as_ref() {
                    if self.edition_state.edition == rc_proto::ServerEdition::Bedrock {
                        net.send_bedrock_item_stack_request(
                            self.inventory.current_state_id(),
                            (9 + slot) as u8,
                            (slot % 9) as u8,
                            64,
                        );
                    }
                }
            }
            UiAction::ClickArmorSlot(row) => {
                let shift = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                if let Some(proto_slot) =
                    self.protocol_slot_for_action(UiAction::ClickArmorSlot(row))
                {
                    self.dispatch_container_click(proto_slot, 0, if shift { 1 } else { 0 });
                }
            }
            UiAction::ClickOffhandSlot => {
                let shift = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                if let Some(proto_slot) = self.protocol_slot_for_action(UiAction::ClickOffhandSlot)
                {
                    self.dispatch_container_click(proto_slot, 0, if shift { 1 } else { 0 });
                }
            }
            UiAction::ExecuteTrade(idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_select_trade(idx as i32);
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast(format!("SENT TRADE #{} TO SERVER", idx + 1));
                } else if let Some(msg) = self.inventory.execute_villager_trade(idx) {
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                } else {
                    self.set_toast("NOT ENOUGH ITEMS TO TRADE!");
                }
            }
            UiAction::BrewPotion(idx) => {
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(0);
                    net.send_container_click(
                        wid,
                        self.remote_window_state_id,
                        (idx as i16).clamp(0, 3),
                        0,
                        0,
                    );
                    self.audio.play(SoundEvent::UiClick);
                    self.set_toast("SENT BREWING REQUEST TO SERVER");
                } else if let Some(msg) = self.inventory.brew_potion(idx) {
                    self.audio.play(SoundEvent::Drink);
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                } else {
                    self.set_toast("NEED BLAZE POWDER + REAGENT!");
                }
            }
            UiAction::Respawn => {
                self.death_anim_secs = 0.0;
                self.camera.damage_tilt_roll = 0.0;
                self.damage_flash = 0.0;
                if let Some(net) = self.net.as_ref() {
                    net.send_respawn();
                } else {
                    let [sx, sy, sz] = self.spawn_point;
                    self.player = PlayerState::spawn_at(SimVec3::new(sx, sy, sz));
                    self.camera.pos = Vec3::new(sx as f32, sy as f32 + 1.62, sz as f32);
                    self.inventory.health = 20.0;
                    self.inventory.hunger = 20.0;
                    self.inventory.saturation = 5.0;
                    self.inventory.air = 20.0;
                }
                self.set_screen(ScreenState::InGame);
                self.set_toast("Respawned".to_owned());
            }
            UiAction::ToggleGamemode => self.toggle_gamemode(),
            UiAction::CycleWeather => {
                if self.net.is_none() {
                    let w = self.weather.cycle();
                    self.set_toast(format!("Weather -> {}", w.label()));
                } else {
                    self.set_toast("天气由服务器权威控制".to_owned());
                }
            }
            UiAction::SaveWorld => self.save_world(),
            UiAction::SelectTab(tab) => {
                self.inventory.active_tab = tab;
                self.inventory.creative_scroll_row = 0;
            }
            UiAction::EquipCatalogItem(cat_idx) => {
                if self.net.is_none() {
                    self.inventory.equip_catalog_item(cat_idx);
                    self.held_label_timer = Instant::now();
                } else {
                    self.set_toast("联机物品栏由服务器权威控制".to_owned());
                }
            }
            UiAction::SelectHotbarSlot(slot) => {
                if matches!(
                    self.screen,
                    ScreenState::Inventory
                        | ScreenState::CraftingTable
                        | ScreenState::Furnace
                        | ScreenState::Chest
                ) {
                    let proto_slot = self
                        .protocol_slot_for_action(UiAction::SelectHotbarSlot(slot))
                        .unwrap_or((36 + slot) as i16);
                    self.dispatch_container_click(proto_slot, 0, 0);
                } else {
                    self.inventory.selected_slot = slot;
                }
                self.held_label_timer = Instant::now();
            }
            UiAction::CraftRecipe(r_idx) => {
                if let Some(net) = self.net.as_ref() {
                    net.send_place_recipe(self.remote_window_id.unwrap_or(0), r_idx as i32, false);
                } else if let Some(msg) = self.inventory.craft_recipe(r_idx) {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                    self.held_label_timer = Instant::now();
                } else {
                    self.set_toast("Missing crafting ingredients");
                }
            }
            UiAction::FurnaceLoadInput => {
                if self.net.is_some() {
                    let hotbar_slot = self.inventory.selected_slot;
                    let proto_slot = self
                        .protocol_slot_for_action(UiAction::SelectHotbarSlot(hotbar_slot))
                        .unwrap_or((30 + hotbar_slot) as i16);
                    self.dispatch_container_click(proto_slot, 0, 1);
                } else if let Some(msg) = self.inventory.furnace_load_input_from_selected() {
                    self.set_toast(msg);
                } else {
                    self.set_toast("Hold Raw Iron, Raw Gold, Sand, or Cobble to smelt");
                }
            }
            UiAction::FurnaceLoadFuel => {
                if self.net.is_some() {
                    let hotbar_slot = self.inventory.selected_slot;
                    let proto_slot = self
                        .protocol_slot_for_action(UiAction::SelectHotbarSlot(hotbar_slot))
                        .unwrap_or((30 + hotbar_slot) as i16);
                    self.dispatch_container_click(proto_slot, 0, 1);
                } else if let Some(msg) = self.inventory.furnace_load_fuel() {
                    self.set_toast(msg);
                } else {
                    self.set_toast("No Coal, Logs, Planks, or Sticks for fuel");
                }
            }
            UiAction::FurnaceTakeOutput => {
                if self.net.is_some() {
                    self.dispatch_container_click(2, 0, 1);
                } else if let Some(msg) = self.inventory.furnace_take_output() {
                    self.set_toast(msg.clone());
                    self.push_chat(msg);
                }
            }
            UiAction::OpenOptions => self.push_screen(ScreenState::Options),
            UiAction::OpenSkinCustomization => self.push_screen(ScreenState::SkinCustomization),
            UiAction::OpenChatSettings => self.push_screen(ScreenState::ChatSettings),
            UiAction::OpenAccessibilitySettings => {
                self.push_screen(ScreenState::AccessibilitySettings)
            }
            UiAction::OpenCreditsAttribution => self.push_screen(ScreenState::CreditsAttribution),
            // N57 (v226): Singleplayer World Manager actions
            UiAction::OpenEditWorld => {
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    self.vanilla_modals.edit_world_folder = world.config.folder_name;
                    self.vanilla_modals.edit_world_name = world.config.display_name;
                    self.vanilla_modals.edit_world_status.clear();
                    self.set_screen(ScreenState::EditWorld);
                }
            }
            UiAction::SaveEditWorldName => {
                #[cfg(feature = "offline-sandbox")]
                {
                    let folder = self.vanilla_modals.edit_world_folder.clone();
                    let name = self.vanilla_modals.edit_world_name.clone();
                    match local_server::rename_local_world(&self.assets_root, &folder, &name) {
                        Ok(()) => {
                            self.local_worlds = local_server::list_local_worlds(&self.assets_root);
                            self.set_toast(format!("已重命名世界为: {name}"));
                            self.set_screen(ScreenState::SingleplayerWorlds);
                        }
                        Err(e) => {
                            self.vanilla_modals.edit_world_status = e.clone();
                            self.set_toast(e);
                        }
                    }
                }
            }
            UiAction::BackupSelectedWorld => {
                #[cfg(feature = "offline-sandbox")]
                {
                    let folder = self.vanilla_modals.edit_world_folder.clone();
                    match local_server::backup_local_world(&self.assets_root, &folder) {
                        Ok((path, bytes)) => {
                            let kb = bytes as f64 / 1024.0;
                            let msg = format!(
                                "备份已保存: {} ({:.1} KB)",
                                path.file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("backup.zip"),
                                kb
                            );
                            self.vanilla_modals.edit_world_status = msg.clone();
                            self.set_toast(msg);
                        }
                        Err(e) => {
                            self.vanilla_modals.edit_world_status = e.clone();
                            self.set_toast(e);
                        }
                    }
                }
            }
            UiAction::OpenSelectedWorldFolder => {
                let folder = self.vanilla_modals.edit_world_folder.clone();
                let dir = self.assets_root.join("server").join("worlds").join(folder);
                match crate::platform::open_directory_in_file_manager(&dir) {
                    Ok(()) => {
                        self.vanilla_modals.edit_world_status = "已打开世界文件夹".to_owned();
                    }
                    Err(e) => {
                        self.vanilla_modals.edit_world_status = e.clone();
                        self.set_toast(e);
                    }
                }
            }
            UiAction::RecreateSelectedWorld => {
                #[cfg(feature = "offline-sandbox")]
                if let Some(world) = self.local_worlds.get(self.selected_world_idx).cloned() {
                    let worlds_dir = self.assets_root.join("server").join("worlds");
                    self.create_world_draft =
                        local_server::recreate_local_world_config(&world.config, &worlds_dir);
                    self.create_world_seed_focused = false;
                    self.set_screen(ScreenState::CreateWorld);
                    self.set_toast("已复用原世界种子与规则，确认即可创建新世界");
                }
            }
            UiAction::OpenAdvancementsModal => {
                self.vanilla_modals.advancements_open = false;
                self.vanilla_modals.advancements_pan = [0.0, 0.0];
                self.vanilla_modals.advancements_dragging = false;
                self.push_screen(ScreenState::Advancements);
            }
            UiAction::OpenStatisticsModal => {
                self.vanilla_modals.advancements_open = false;
                self.vanilla_modals.statistics_scroll = 0;
                self.push_screen(ScreenState::Statistics);
            }
            UiAction::AdvancementsSelectTab(ti) => {
                self.vanilla_modals.advancements_tab = ti % 5;
                self.vanilla_modals.advancements_pan = [0.0, 0.0];
            }
            UiAction::StatisticsSelectCategory(ci) => {
                self.vanilla_modals.statistics_category = ci % 4;
                self.vanilla_modals.statistics_scroll = 0;
            }
            UiAction::SignSelectLine(line_idx) => {
                self.vanilla_modals.sign_active_line = line_idx.min(3);
            }
            UiAction::SignDone => {
                if self.vanilla_modals.sign_editor_open {
                    if let Some(net) = &self.net {
                        let p = self.vanilla_modals.sign_pos;
                        net.send_sign_update(
                            p[0],
                            p[1],
                            p[2],
                            self.vanilla_modals.sign_is_front,
                            self.vanilla_modals.sign_lines.clone(),
                        );
                    }
                    self.vanilla_modals.sign_editor_open = false;
                    self.set_cursor_grab(self.screen.captures_cursor());
                }
            }
            UiAction::BookPrevPage => {
                self.vanilla_modals.book_page_idx =
                    self.vanilla_modals.book_page_idx.saturating_sub(1);
            }
            UiAction::BookNextPage => {
                let max_p = self.vanilla_modals.book_pages.len().saturating_sub(1);
                self.vanilla_modals.book_page_idx =
                    (self.vanilla_modals.book_page_idx + 1).min(max_p);
            }
            UiAction::BookSetPage(p_idx) => {
                let max_p = self.vanilla_modals.book_pages.len().saturating_sub(1);
                self.vanilla_modals.book_page_idx = p_idx.min(max_p);
            }
            UiAction::BookClickCommand(cidx) => {
                let raw_page = self
                    .vanilla_modals
                    .book_pages
                    .get(self.vanilla_modals.book_page_idx)
                    .map(|s| s.as_str())
                    .unwrap_or("");
                if let Some(cmd) = ui::vanilla_modals::extract_book_page_command_at(raw_page, cidx)
                {
                    let clean = cmd.strip_prefix('/').unwrap_or(&cmd);
                    if let Some(net) = &self.net {
                        net.send_chat(format!("/{clean}"));
                    }
                    self.push_chat(format!("[书本指令] /{clean}"));
                }
                self.vanilla_modals.book_open = false;
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::BookAddPage => {
                if self.vanilla_modals.book_editable && self.vanilla_modals.book_pages.len() < 100 {
                    self.vanilla_modals.book_pages.push(String::new());
                    self.vanilla_modals.book_page_idx = self.vanilla_modals.book_pages.len() - 1;
                }
            }
            UiAction::BookStartSign => {
                if self.vanilla_modals.book_editable {
                    self.vanilla_modals.book_signing = true;
                }
            }
            UiAction::BookSignCancel => {
                self.vanilla_modals.book_signing = false;
            }
            UiAction::BookSignConfirm => {
                if self.vanilla_modals.book_editable {
                    let title = if self.vanilla_modals.book_title.trim().is_empty() {
                        "未命名成书".to_owned()
                    } else {
                        self.vanilla_modals.book_title.trim().to_owned()
                    };
                    if let Some(net) = &self.net {
                        net.send_edit_book(
                            self.vanilla_modals.book_slot,
                            self.vanilla_modals.book_pages.clone(),
                            Some(title.clone()),
                        );
                    }
                    self.vanilla_modals.book_signing = false;
                    self.vanilla_modals.book_editable = false;
                    self.vanilla_modals.book_open = false;
                    self.set_cursor_grab(self.screen.captures_cursor());
                    self.set_toast(format!("已署名成书: {title}"));
                }
            }
            UiAction::BookSaveDone => {
                if self.vanilla_modals.book_editable {
                    if let Some(net) = &self.net {
                        net.send_edit_book(
                            self.vanilla_modals.book_slot,
                            self.vanilla_modals.book_pages.clone(),
                            None,
                        );
                    }
                }
                self.vanilla_modals.book_open = false;
                self.vanilla_modals.book_signing = false;
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::BookClose => {
                if let Some(wid) = self.vanilla_modals.book_lectern_window_id.take() {
                    if let Some(net) = &self.net {
                        net.send_container_close(wid);
                    }
                }
                self.vanilla_modals.book_open = false;
                self.vanilla_modals.book_signing = false;
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::LecternTakeBook => {
                if let Some(wid) = self.vanilla_modals.book_lectern_window_id.take() {
                    if let Some(net) = &self.net {
                        net.send_container_button_click(wid, 3);
                    }
                }
                self.vanilla_modals.book_open = false;
                self.set_cursor_grab(self.screen.captures_cursor());
            }
            UiAction::OpenLanguage => {
                self.language_search.clear();
                self.language_scroll = 0;
                self.push_screen(ScreenState::Language);
            }
            UiAction::SelectLanguage(idx) => {
                if let Some(lang) = crate::i18n::SUPPORTED_LANGUAGES.get(idx) {
                    let _ = crate::i18n::reload_global_vanilla_base(&self.assets_root, lang.code);
                    if let Some(ref jar_path) = self.launch.jar_override {
                        let _ = crate::i18n::overlay_from_zip(jar_path);
                    }
                    self.sync_client_information_to_server();
                    self.persist_settings();
                    self.set_toast(format!(
                        "{}: {}",
                        crate::i18n::t("options.language.title"),
                        lang.native_name
                    ));
                }
            }
            UiAction::CycleSensitivity => {
                self.mouse_sens = if self.mouse_sens < 0.8 {
                    1.0
                } else if self.mouse_sens < 1.3 {
                    1.5
                } else {
                    0.6
                };
                self.persist_settings();
                self.set_toast(format!("Sensitivity -> {:.1}x", self.mouse_sens));
            }
            UiAction::ToggleMusic => {
                let on = self.audio.toggle_music();
                self.persist_settings();
                self.set_toast(format!("Music: {}", if on { "ON" } else { "PAUSED" }));
            }
            UiAction::ChestTakeSlot(idx) => {
                let quick_move = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                if self.inventory.active_container.is_some() || self.net.is_some() {
                    self.dispatch_container_click(idx as i16, 0, if quick_move { 1 } else { 0 });
                } else if let Some(msg) = self.chests.take_slot(idx, &mut self.inventory) {
                    self.set_toast(msg);
                }
            }
            UiAction::ContainerSlotClick(idx) => {
                let quick_move = self.keys.contains(&KeyCode::ShiftLeft)
                    || self.keys.contains(&KeyCode::ShiftRight);
                if self.inventory.active_container.is_some() || self.net.is_some() {
                    self.dispatch_container_click(idx as i16, 0, if quick_move { 1 } else { 0 });
                }
            }
            UiAction::ChestStoreHeld => {
                if self.net.is_some() {
                    let hotbar_slot = self.inventory.selected_slot;
                    if let Some(proto_slot) =
                        self.protocol_slot_for_action(UiAction::SelectHotbarSlot(hotbar_slot))
                    {
                        self.dispatch_container_click(proto_slot, 0, 1);
                    }
                } else if let Some(msg) = self.chests.store_selected(&mut self.inventory) {
                    self.set_toast(msg);
                } else {
                    self.set_toast("Select a hotbar item or free a chest slot");
                }
            }
            UiAction::StationAction(act_id) => {
                self.audio.play(SoundEvent::UiClick);
                if let Some(net) = self.net.as_ref() {
                    let wid = self.remote_window_id.unwrap_or(1);
                    match act_id {
                        1 => {
                            let rename = if !self.vanilla_modals.anvil_rename.is_empty() {
                                self.vanilla_modals.anvil_rename.clone()
                            } else {
                                self.inventory.selected_item_name().to_owned()
                            };
                            net.send_rename_item(rename.clone());
                            net.send_container_click(wid, self.remote_window_state_id, 2, 0, 0);
                            self.set_toast(format!("已发送铁砧操作至服务端: {rename}"));
                        }
                        2 => {
                            net.send_container_click(wid, self.remote_window_state_id, 2, 0, 0);
                            self.set_toast("已发送砂轮操作至服务端");
                        }
                        10..=12 => {
                            let btn = act_id - 10;
                            net.send_container_button_click(wid, btn);
                            self.set_toast(format!("已发送附魔选项 #{} 至服务端", btn + 1));
                        }
                        20..=22 => {
                            let btn = act_id - 20;
                            net.send_container_button_click(wid, btn);
                            self.set_toast(format!("已发送切石机配方 #{} 至服务端", btn + 1));
                        }
                        30..=32 => {
                            let btn = act_id - 30;
                            net.send_container_button_click(wid, btn);
                            self.set_toast(format!("已发送织布机图案 #{} 至服务端", btn + 1));
                        }
                        40..=43 => {
                            let (eff_name, lbl) = match act_id {
                                40 => ("speed", "迅捷"),
                                41 => ("haste", "急迫"),
                                42 => ("regeneration", "生命恢复"),
                                _ => ("jump_boost", "跳跃提升"),
                            };
                            if let Some(eff_id) = self
                                .registry_store
                                .registry_id_by_name("minecraft:mob_effect", eff_name)
                            {
                                net.send_set_beacon(Some(eff_id), None);
                                self.set_toast(format!("已发送信标主效果至服务端: {lbl}"));
                            } else {
                                self.set_toast(format!("信标效果注册表未就绪: {lbl}"));
                            }
                        }
                        50..=58 => {
                            let slot = (act_id - 50) as usize;
                            if let Some(tx) = self.inventory.toggle_crafter_slot_tx(slot) {
                                net.send_container_slot_state_changed(
                                    tx.slot_id,
                                    tx.window_id,
                                    tx.enabled,
                                );
                                self.set_toast(format!(
                                    "合成器槽位 {} 已{}",
                                    slot + 1,
                                    if tx.enabled { "启用" } else { "锁定" }
                                ));
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                match act_id {
                    1 => {
                        if let Some(msg) = self.inventory.anvil_repair_selected() {
                            self.set_toast(msg);
                        } else {
                            self.set_toast("请手持工具并确保至少有 1 级经验");
                        }
                    }
                    2 => {
                        if let Some(msg) = self.inventory.grindstone_disenchant() {
                            self.set_toast(msg);
                        } else {
                            self.set_toast("当前没有可祛除的附魔");
                        }
                    }
                    10..=12 => {
                        let tier = act_id - 9;
                        if let Some(msg) = self.inventory.enchant_tier(tier) {
                            self.set_toast(msg);
                        } else {
                            self.set_toast(format!(
                                "经验或青金石不足：需要 {tier} 级经验与 {tier} 个青金石"
                            ));
                        }
                    }
                    20..=22 => {
                        let target = match act_id {
                            20 => "stone_bricks",
                            21 => "cobblestone_slab",
                            _ => "cobblestone_wall",
                        };
                        if let Some(msg) = self.inventory.stonecut_variant(target) {
                            self.set_toast(msg);
                        } else {
                            self.set_toast("背包中缺少石头或圆石");
                        }
                    }
                    30..=32 => {
                        let pat = match act_id {
                            30 => "斜条纹",
                            31 => "十字",
                            _ => "边框",
                        };
                        self.set_toast(format!("织布机已应用旗帜图案: {pat}"));
                    }
                    35 => self.set_toast("制图台：地图比例尺已扩展 (Zoom Out)"),
                    36 => self.set_toast("制图台：已复制当前地图"),
                    40..=43 => {
                        let (kind, lbl) = match act_id {
                            40 => (crate::inventory::StatusEffectKind::Speed, "迅捷 I"),
                            41 => (crate::inventory::StatusEffectKind::Haste, "急迫 I"),
                            42 => (
                                crate::inventory::StatusEffectKind::Regeneration,
                                "生命恢复 I",
                            ),
                            _ => (crate::inventory::StatusEffectKind::JumpBoost, "跳跃提升 I"),
                        };
                        if let Some(bpos) = self.block_entities.active_beacon_pos {
                            self.block_entities.set_beacon_primary_effect(bpos, kind);
                        }
                        self.inventory.add_effect(kind, 180.0);
                        self.set_toast(format!("信标主效果已切换: {lbl}"));
                    }
                    50..=58 => {
                        let slot = (act_id - 50) as usize;
                        if let Some(tx) = self.inventory.toggle_crafter_slot_tx(slot) {
                            if let Some(net) = self.net.as_ref() {
                                net.send_container_slot_state_changed(
                                    tx.slot_id,
                                    tx.window_id,
                                    tx.enabled,
                                );
                            }
                            self.set_toast(format!(
                                "合成器槽位 {} 已{}",
                                slot + 1,
                                if tx.enabled { "启用" } else { "锁定" }
                            ));
                        }
                    }
                    59 => {
                        let active = 9 - self.inventory.crafter_disabled_mask.count_ones();
                        self.set_toast(format!("1.21 合成器已触发脉冲合成 (启用槽位: {active}/9)"));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
