use rc_gameplay::camera::Camera;

use super::GpuRenderer;
use super::hud_geom::{append_hud_geometry, append_touch_hud};
use super::types::{HeldItemRenderInfo, HotbarIcon, HudTexVertex, HudVertex, UiOverlayData};

pub(super) struct UiPassUploads {
    pub(super) hud_count: u32,
    pub(super) hud_tex_count: u32,
    pub(super) hud_tex_split: u32,
    pub(super) hud_top_count: u32,
    pub(super) hud_top_split: u32,
    pub(super) crosshair_count: u32,
    pub(super) fade_count: u32,
}

impl GpuRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_ui_pass_geometry(
        &mut self,
        camera: &Camera,
        aspect: f32,
        elapsed_secs: f32,
        held_item: HeldItemRenderInfo,
        selected_slot: usize,
        hotbar_icons: &[HotbarIcon],
        overlay: &UiOverlayData<'_>,
        fade_overlay_alpha: f32,
        fade_detail: &str,
        show_in_game_hud: bool,
        is_first_person: bool,
        ui_hitboxes: &mut Vec<rc_ui::UiHitbox>,
        chat_span_hitboxes: &mut Vec<rc_ui::multiplayer_hud::ChatSpanHitbox>,
    ) -> UiPassUploads {
        let world = self.world.as_ref().expect("world initialized");
        let entity_atlas_lookup = rc_entity_meshes::entity_meshes::EntityAtlasLookup {
            rects: &world.entity_atlas_rects,
            width: world.entity_atlas_width,
            height: world.entity_atlas_height,
        };
        let offhand_hud =
            if overlay.ui_theme == rc_ui::theme::UiTheme::Java && held_item.offhand.occupied {
                Some(held_item.offhand)
            } else {
                None
            };
        ui_hitboxes.clear();
        chat_span_hitboxes.clear();
        let mut crosshair_verts = std::mem::take(&mut self.scratch.crosshair_verts);
        let mut hud_verts = std::mem::take(&mut self.scratch.hud_bg_verts);
        let mut hud_tex_verts = std::mem::take(&mut self.scratch.hud_tex_verts);
        if show_in_game_hud {
            append_hud_geometry(
                &mut crosshair_verts,
                &mut hud_verts,
                &mut hud_tex_verts,
                aspect,
                selected_slot,
                hotbar_icons,
                offhand_hud,
                overlay.screen == rc_ui::ScreenState::InGame
                    && overlay.sleeping_fade < 0.05
                    && is_first_person,
                overlay.ui_theme,
            );
        }
        let mut hud_top_verts = std::mem::take(&mut self.scratch.hud_top_verts);
        if show_in_game_hud {
            if let Some(th) = overlay.touch_hud {
                if th.enabled {
                    append_touch_hud(
                        &mut hud_verts,
                        &mut hud_top_verts,
                        th,
                        self.gpu.config.width.max(1) as f32,
                        self.gpu.config.height.max(1) as f32,
                        aspect,
                    );
                }
            }
            rc_ui::hud::append_survival_hud(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                hotbar_icons,
                overlay.held_label_alpha,
                overlay.damage_flash,
                overlay.underwater,
                overlay.in_lava,
                overlay.blindness_strength,
                overlay.sleeping_fade,
                overlay.break_progress,
                overlay.ui_theme,
                overlay.player_xyz,
                overlay.offhand_slot,
                overlay.control_settings.main_hand_left,
                overlay.screen_filters.powder_snow_freeze,
                elapsed_secs,
                overlay.screen_filters.portal_distortion,
                overlay.screen_filters.darkness_pulse
                    * (overlay.video_settings.darkness_pulsing as f32 / 100.0).clamp(0.0, 1.0),
                world.fire_tiles,
            );
            rc_ui::hud::append_locator_bar(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                camera.pos.to_array(),
                camera.yaw,
                overlay.nametags,
            );
            rc_ui::hud::append_status_effects(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                &overlay.inventory.effects,
                &overlay.inventory.hud_sprites,
                elapsed_secs,
                overlay.ui_theme,
            );
            rc_ui::hud::append_chat_overlay_interactive(
                &mut hud_top_verts,
                aspect,
                overlay.chat_messages,
                overlay.chat_open,
                overlay.chat_input,
                overlay.chat_suggestions,
                overlay.chat_suggestion_idx,
                overlay.chat_scroll,
                elapsed_secs,
                overlay.ui_theme,
                rc_ui::hud::ChatRenderConfig {
                    visibility: overlay.video_settings.chat_visibility,
                    text_opacity: overlay.video_settings.chat_text_opacity,
                    bg_opacity: overlay.video_settings.text_bg_opacity,
                    line_spacing: overlay.video_settings.chat_line_spacing,
                    chat_colors: overlay.video_settings.chat_colors,
                },
                overlay.cursor_ndc,
                chat_span_hitboxes,
            );
            let wb_warn = overlay
                .world_border
                .warning_intensity(camera.pos.x as f64, camera.pos.z as f64);
            if wb_warn > 0.02 {
                // W45: Soft multi-band crimson edge vignette when entering world border warning_blocks
                for step in 0..4 {
                    let f = 1.0 - step as f32 * 0.24;
                    let inset_y = 0.055 * (step as f32 + 1.0);
                    let prev_y = 0.055 * step as f32;
                    let inset_x = 0.040 * (step as f32 + 1.0);
                    let prev_x = 0.040 * step as f32;
                    let a = (wb_warn * 0.20 * f * f).clamp(0.0, 0.32);
                    let c = [0.92, 0.08, 0.08, a];
                    rc_ui::font::push_rect(
                        &mut hud_verts,
                        -1.0,
                        1.0 - inset_y,
                        1.0,
                        1.0 - prev_y,
                        c,
                    );
                    rc_ui::font::push_rect(
                        &mut hud_verts,
                        -1.0,
                        -1.0 + prev_y,
                        1.0,
                        -1.0 + inset_y,
                        c,
                    );
                    rc_ui::font::push_rect(
                        &mut hud_verts,
                        -1.0 + prev_x,
                        -1.0 + inset_y,
                        -1.0 + inset_x,
                        1.0 - inset_y,
                        c,
                    );
                    rc_ui::font::push_rect(
                        &mut hud_verts,
                        1.0 - inset_x,
                        -1.0 + inset_y,
                        1.0 - prev_x,
                        1.0 - inset_y,
                        c,
                    );
                }
            }
            if overlay.ui_theme == rc_ui::theme::UiTheme::Java {
                rc_ui::hud::append_subtitles_hud(
                    &mut hud_top_verts,
                    overlay.subtitles,
                    aspect,
                    overlay.video_settings.gui_scale,
                    camera.pos.to_array(),
                    camera.right().to_array(),
                    camera.forward().to_array(),
                );
            }
            if overlay.ui_theme == rc_ui::theme::UiTheme::Java {
                overlay.frame_graph.append_hud(&mut hud_top_verts, aspect);
                if !overlay.chat_open {
                    rc_ui::hud::append_frame_oscilloscope_hud(
                        &mut hud_top_verts,
                        aspect,
                        overlay.frame_metrics,
                        !overlay.debug_lines.is_empty(),
                    );
                }
            }
            if overlay.autosave_indicator_timer > 0.01 {
                let a = (overlay.autosave_indicator_timer * 1.4).clamp(0.0, 1.0);
                let dots = match ((elapsed_secs * 3.0) as u32) % 4 {
                    0 => "",
                    1 => ".",
                    2 => "..",
                    _ => "...",
                };
                rc_ui::font::push_rect(
                    &mut hud_top_verts,
                    0.56,
                    -0.96,
                    0.97,
                    -0.89,
                    [0.06, 0.07, 0.10, 0.72 * a],
                );
                rc_ui::font::draw_text_right(
                    &mut hud_top_verts,
                    &format!("SAVING WORLD{dots}"),
                    0.955,
                    -0.925,
                    0.0040,
                    aspect.max(0.5),
                    [0.92, 0.96, 0.98, a],
                );
            }
            rc_ui::multiplayer_hud::append_boss_bars(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.mp_hud,
                &overlay.inventory.hud_sprites,
            );
            rc_ui::scoreboard::append_scoreboard_sidebar(
                &mut hud_top_verts,
                aspect,
                &overlay.mp_hud.scoreboard,
                overlay.ui_theme,
            );
            rc_ui::nametags::append_floating_nametags_with_distance(
                &mut hud_top_verts,
                aspect,
                camera.view_proj(aspect),
                camera.pos.to_array(),
                overlay.nametags,
                overlay.ui_theme,
                overlay.video_settings.name_tag_distance as f32,
            );
            rc_ui::multiplayer_hud::append_titles_and_actionbar(
                &mut hud_top_verts,
                aspect,
                overlay.mp_hud,
            );
            if overlay.tab_held {
                rc_ui::multiplayer_hud::append_tab_player_list(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.mp_hud,
                    overlay.local_username,
                    overlay.server_label,
                    overlay.ui_theme,
                    Some(&entity_atlas_lookup),
                );
            }
            let toast_offset = if overlay.ui_theme == rc_hud::UiTheme::Java {
                (overlay.edition_state.notices.len() as f32 * 0.138).min(0.55)
            } else {
                0.0
            };
            rc_ui::hud::append_debug_hud(
                &mut hud_top_verts,
                aspect,
                overlay.debug_lines,
                overlay.ui_theme,
                toast_offset,
            );
            if overlay.debug_lines.is_empty() {
                rc_ui::hud::append_perf_hud_overlay(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    &overlay.inventory.hud_sprites,
                    aspect,
                    overlay.video_settings,
                    overlay.current_fps,
                    [
                        overlay.player_xyz[0] as f64,
                        overlay.player_xyz[1] as f64,
                        overlay.player_xyz[2] as f64,
                    ],
                );
            }
        }
        if matches!(
            overlay.screen,
            rc_ui::ScreenState::Inventory
                | rc_ui::ScreenState::CraftingTable
                | rc_ui::ScreenState::Furnace
                | rc_ui::ScreenState::VillagerTrade
                | rc_ui::ScreenState::BrewingStand
                | rc_ui::ScreenState::SmithingTable
                | rc_ui::ScreenState::Chest
        ) {
            // Authentic Vanilla Minecraft container world-dimming scrim (rgba ~16,16,16,0.68)
            rc_ui::font::push_rect(
                &mut hud_verts,
                -1.0,
                -1.0,
                1.0,
                1.0,
                [0.05, 0.05, 0.07, 0.66],
            );
        } else if overlay.screen == rc_ui::ScreenState::PauseMenu {
            rc_ui::font::push_rect(
                &mut hud_verts,
                -1.0,
                -1.0,
                1.0,
                1.0,
                [0.04, 0.04, 0.06, 0.50],
            );
        }
        rc_ui::theme::set_high_contrast(overlay.video_settings.high_contrast);
        let screen_hitboxes = match overlay.screen {
            rc_ui::ScreenState::MainMenu => {
                let mut hbs = rc_ui::screens::append_main_menu_with_cursor(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.shader_name,
                    overlay.inventory.mode,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                    overlay.video_settings.hide_splash_texts,
                    elapsed_secs,
                );
                let badge_hbs = rc_ui::screens::append_main_menu_account_badge(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.vanilla_modals,
                    &overlay.vanilla_modals.realms_session.username,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                );
                hbs.extend(badge_hbs);
                hbs
            }
            #[cfg(feature = "offline-sandbox")]
            rc_ui::ScreenState::SingleplayerWorlds => {
                rc_ui::screens::append_singleplayer_worlds_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.ui_theme,
                    overlay.local_worlds,
                    overlay.selected_world_idx,
                    overlay.world_search,
                    overlay.world_scroll,
                    &overlay.inventory.hud_sprites,
                    overlay.pending_delete_world,
                    overlay.cursor_ndc,
                )
            }
            #[cfg(feature = "offline-sandbox")]
            rc_ui::ScreenState::CreateWorld => rc_ui::screens::append_create_world_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.create_world_draft,
                overlay.create_world_seed_focused,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            #[cfg(feature = "offline-sandbox")]
            rc_ui::ScreenState::EditWorld => rc_ui::screens::append_edit_world_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.vanilla_modals,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            #[cfg(not(feature = "offline-sandbox"))]
            rc_ui::ScreenState::SingleplayerWorlds
            | rc_ui::ScreenState::CreateWorld
            | rc_ui::ScreenState::EditWorld => {
                rc_ui::screens::append_singleplayer_frontend_notice_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::AssetSetupWizard
            | rc_ui::ScreenState::VideoSettings
            | rc_ui::ScreenState::ShaderPacks => Vec::new(),
            rc_ui::ScreenState::ConnectingLocalServer => {
                rc_ui::screens::append_connecting_local_server_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.ui_theme,
                    overlay.connecting_world_name,
                    overlay.connecting_status,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::PauseMenu => rc_ui::screens::append_pause_menu_with_cursor(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_name,
                overlay.inventory.mode,
                overlay.weather_kind,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
                if overlay.video_settings.music_toast {
                    overlay.current_music_track
                } else {
                    None
                },
            ),
            rc_ui::ScreenState::Inventory => {
                rc_ui::screens::append_inventory_screen_with_tooltips(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.inventory,
                    overlay.ui_theme,
                    overlay.cursor_ndc,
                    overlay.debug_tools.advanced_tooltips_f3h,
                )
            }
            rc_ui::ScreenState::CraftingTable => {
                rc_ui::screens::append_crafting_table_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.inventory,
                    overlay.ui_theme,
                    overlay.cursor_ndc,
                    overlay.debug_tools.advanced_tooltips_f3h,
                )
            }
            rc_ui::ScreenState::Furnace => rc_ui::screens::append_furnace_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
                overlay.cursor_ndc,
                overlay.debug_tools.advanced_tooltips_f3h,
            ),
            rc_ui::ScreenState::VillagerTrade => {
                rc_ui::screens::append_villager_trade_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.inventory,
                    overlay.ui_theme,
                    overlay.cursor_ndc,
                    overlay.debug_tools.advanced_tooltips_f3h,
                )
            }
            rc_ui::ScreenState::BrewingStand => {
                rc_ui::screens::append_brewing_stand_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.inventory,
                    overlay.ui_theme,
                    overlay.cursor_ndc,
                    overlay.debug_tools.advanced_tooltips_f3h,
                )
            }
            rc_ui::ScreenState::SmithingTable => {
                rc_ui::screens::append_smithing_table_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.inventory,
                    overlay.ui_theme,
                    overlay.cursor_ndc,
                    overlay.debug_tools.advanced_tooltips_f3h,
                )
            }
            rc_ui::ScreenState::Chest => rc_ui::screens::append_chest_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.chest_slots,
                overlay.ui_theme,
                overlay.cursor_ndc,
                overlay.debug_tools.advanced_tooltips_f3h,
            ),
            rc_ui::ScreenState::Language => rc_ui::screens::append_language_screen_ex(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.language_search,
                overlay.language_scroll,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            rc_ui::ScreenState::Options => rc_ui::screens::append_options_screen_ex(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_name,
                overlay.music_enabled,
                overlay.fov_deg,
                overlay.mouse_sens,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            rc_ui::ScreenState::MusicSounds => rc_ui::screens::append_music_sounds_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.audio_settings,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            rc_ui::ScreenState::Controls => rc_ui::screens::append_controls_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.control_settings,
                overlay.mouse_sens,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            rc_ui::ScreenState::MouseSettings => {
                rc_ui::screens::append_mouse_settings_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.control_settings,
                    overlay.mouse_sens,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::KeyBinds => rc_ui::screens::append_key_binds_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.control_settings,
                overlay.keybind_scroll,
                overlay.keybind_listening,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            rc_ui::ScreenState::FontSettings => {
                rc_ui::screens::append_font_settings_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.force_unicode_font,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::Multiplayer => rc_ui::screens::append_multiplayer_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.servers,
                overlay.server_pinger,
                overlay.edition_state.edition,
                overlay.selected_server_idx,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            rc_ui::ScreenState::EditServer => rc_ui::screens::append_edit_server_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.server_form_name,
                overlay.server_form_addr,
                overlay.server_form_addr_focused,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            rc_ui::ScreenState::DirectConnect => {
                rc_ui::screens::append_direct_connect_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.ui_theme,
                    overlay.server_form_addr,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::SkinCustomization => {
                rc_ui::screens::append_skin_customization_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.video_settings,
                    overlay.control_settings.main_hand_left,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::ChatSettings => {
                rc_ui::screens::append_chat_settings_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.video_settings,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::AccessibilitySettings => {
                rc_ui::screens::append_accessibility_settings_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.video_settings,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::ResourcePacks => {
                rc_ui::screens::append_resource_packs_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.resource_packs,
                    overlay.selected_resource_packs,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::OnlineOptions => {
                rc_ui::screens::append_online_telemetry_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.video_settings,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::CreditsAttribution => {
                rc_ui::screens::append_credits_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::OpenToLan => rc_ui::screens::append_open_to_lan_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.vanilla_modals,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            rc_ui::ScreenState::Realms => rc_ui::screens::append_realms_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.vanilla_modals,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            s @ (rc_ui::ScreenState::Anvil
            | rc_ui::ScreenState::EnchantingTable
            | rc_ui::ScreenState::Stonecutter
            | rc_ui::ScreenState::Loom
            | rc_ui::ScreenState::Grindstone
            | rc_ui::ScreenState::CartographyTable
            | rc_ui::ScreenState::Beacon
            | rc_ui::ScreenState::Crafter) => rc_ui::screens::append_extra_station_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                s,
                overlay.inventory,
                overlay.vanilla_modals,
                overlay.ui_theme,
                overlay.cursor_ndc,
                overlay.debug_tools.advanced_tooltips_f3h,
            ),
            rc_ui::ScreenState::Dead => rc_ui::multiplayer_hud::build_death_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.cursor_ndc,
                overlay.inventory.xp_level,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
            ),
            rc_ui::ScreenState::Advancements => {
                rc_ui::screens::advancements::append_advancements_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.vanilla_modals,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::Statistics => {
                rc_ui::screens::statistics::append_statistics_screen(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.ui_theme,
                    &overlay.inventory.hud_sprites,
                    overlay.vanilla_modals,
                    overlay.cursor_ndc,
                )
            }
            rc_ui::ScreenState::InGame | rc_ui::ScreenState::Chat => Vec::new(),
        };
        ui_hitboxes.extend(screen_hitboxes);
        rc_ui::edition::append_edition_feedback_hud(
            &mut hud_verts,
            &mut hud_tex_verts,
            &mut hud_top_verts,
            aspect,
            overlay.edition_state,
            &overlay.inventory.hud_sprites,
            overlay.screen == rc_ui::ScreenState::InGame,
        );
        let fade_count = if fade_overlay_alpha > 0.005 {
            let mut fade_verts = std::mem::take(&mut self.scratch.fade_verts);
            fade_verts.clear();
            fade_verts.extend(rc_ui::hud::build_loading_geometry(
                aspect,
                1.0,
                "READY",
                fade_detail,
                elapsed_secs,
                fade_overlay_alpha,
            ));
            let count = self
                .scratch
                .fade_vb
                .upload(&self.gpu.device, &self.gpu.queue, &fade_verts);
            self.scratch.fade_verts = fade_verts;
            count
        } else {
            0
        };
        // Keep hud_verts strictly triangle-aligned (no stray 1-vertex padding before overlays).
        #[cfg(feature = "bedrock-experimental")]
        if matches!(
            overlay.screen,
            rc_ui::ScreenState::Inventory | rc_ui::ScreenState::CraftingTable
        ) {
            rc_ui::bedrock_recipe_book::append_bedrock_recipe_book(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                ui_hitboxes,
                aspect,
                overlay.recipe_book,
                overlay.inventory,
            );
        }
        if overlay.screen == rc_ui::ScreenState::InGame && !overlay.hide_hud {
            // 3D First-person hand & held item are rendered cleanly in Pass 1.5 (`append_first_person_hand`).
            let is_java = overlay.edition_state.edition == rc_proto::ServerEdition::Java;
            // Totem of Undying pop-up animation
            overlay
                .totem_anim
                .append_overlay(&mut hud_top_verts, aspect);
            overlay.screen_filters.append_overlays_with_scale(
                &mut hud_top_verts,
                overlay.video_settings.darkness_pulsing as f32 / 100.0,
            );
            if is_java {
                rc_ui::hud::append_attack_indicator(
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    overlay.inventory,
                    overlay.attack_charge,
                    overlay.attack_target_in_range,
                    overlay.video_settings.attack_indicator,
                    aspect,
                    overlay.control_settings.main_hand_left,
                );
            }
            rc_ui::vanilla_polish::draw_f3_f4_gamemode_wheel(
                &mut hud_top_verts,
                overlay.debug_tools,
                aspect,
            );
            rc_ui::vanilla_polish::draw_ime_preedit_bar(
                &mut hud_top_verts,
                overlay.ime_preedit,
                aspect,
            );
            // Bedrock-exclusive Paper Doll (top-left)
            #[cfg(feature = "bedrock-experimental")]
            {
                if !is_java {
                    rc_ui::bedrock_native::draw_bedrock_paper_doll(
                        &mut hud_top_verts,
                        overlay.bedrock_native,
                        overlay.player_sneaking,
                        overlay.player_gliding,
                        aspect,
                    );
                }
                if overlay.bedrock_native.emote_wheel_open {
                    rc_ui::bedrock_native::draw_bedrock_emote_wheel(&mut hud_top_verts, aspect);
                }
            }
        }
        if overlay.screen == rc_ui::ScreenState::InGame
            && !overlay.hide_hud
            && !overlay.nametags.is_empty()
        {
            let gp = rc_ui::theme::vanilla_gui_px();
            let px = gp / aspect.max(0.5);
            let py = gp;
            let bar_w = 182.0 * px;
            let bar_y = -0.96 + 24.0 * py;
            let cam_fwd = camera.forward();
            let cam_yaw = cam_fwd.z.atan2(cam_fwd.x);
            for (i, nt) in overlay.nametags.iter().enumerate() {
                let dx = nt.world_pos[0] - camera.pos.x;
                let dy = nt.world_pos[1] - camera.pos.y;
                let dz = nt.world_pos[2] - camera.pos.z;
                let target_yaw = dz.atan2(dx);
                let mut rel = target_yaw - cam_yaw;
                while rel > std::f32::consts::PI {
                    rel -= std::f32::consts::TAU;
                }
                while rel < -std::f32::consts::PI {
                    rel += std::f32::consts::TAU;
                }
                let frac = (rel / 1.05).clamp(-1.0, 1.0);
                let mx = frac * (bar_w * 0.46);
                let palette = [
                    [0.98, 0.78, 0.16, 1.0],
                    [0.24, 0.86, 0.92, 1.0],
                    [0.42, 0.92, 0.36, 1.0],
                    [0.96, 0.42, 0.62, 1.0],
                    [0.74, 0.52, 0.98, 1.0],
                ];
                let col = palette[i % palette.len()];
                let sz_x = 3.2 * px;
                let sz_y = 3.2 * py;
                rc_ui::font::push_rect(
                    &mut hud_top_verts,
                    mx - sz_x - px,
                    bar_y - sz_y - py,
                    mx + sz_x + px,
                    bar_y + sz_y + py,
                    [0.0, 0.0, 0.0, 0.92],
                );
                rc_ui::font::push_rect(
                    &mut hud_top_verts,
                    mx - sz_x,
                    bar_y - sz_y,
                    mx + sz_x,
                    bar_y + sz_y,
                    col,
                );
                if dy.abs() > 6.0 {
                    let ay = if dy > 0.0 {
                        bar_y + sz_y + 2.5 * py
                    } else {
                        bar_y - sz_y - 3.5 * py
                    };
                    rc_ui::font::push_rect(
                        &mut hud_top_verts,
                        mx - 1.5 * px,
                        ay,
                        mx + 1.5 * px,
                        ay + 1.5 * py,
                        [1.0, 1.0, 1.0, 0.95],
                    );
                }
            }
        }
        #[cfg(feature = "bedrock-experimental")]
        if overlay.bedrock_native.active_form.is_some() {
            rc_ui::bedrock_native::draw_bedrock_modal_form(
                &mut hud_top_verts,
                overlay.bedrock_native,
                aspect,
            );
        }
        if let Some((map_id, ref grid)) = overlay.active_map_preview {
            if overlay.screen == rc_ui::ScreenState::InGame && !overlay.hide_hud {
                rc_ui::vanilla_modals::draw_handheld_map_preview(
                    &mut hud_top_verts,
                    grid,
                    map_id,
                    aspect,
                );
            }
        }
        if overlay.vanilla_modals.advancements_open {
            rc_ui::vanilla_modals::draw_advancements_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                overlay.edition_state.edition,
                aspect,
            );
        } else if let Some(ref url) = overlay.vanilla_modals.pending_chat_url {
            let url_hbs = rc_ui::vanilla_modals::draw_chat_url_confirm_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                url,
                aspect,
            );
            ui_hitboxes.extend(url_hbs);
        } else if overlay.vanilla_modals.cmd_block_open {
            let cmd_hbs = rc_ui::vanilla_modals::draw_command_block_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                aspect,
            );
            ui_hitboxes.extend(cmd_hbs);
        } else if overlay.vanilla_modals.struct_block_open {
            let sb_hbs = rc_ui::vanilla_modals::draw_structure_block_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                aspect,
            );
            ui_hitboxes.extend(sb_hbs);
        } else if overlay.vanilla_modals.social_open {
            let mut names: Vec<String> = overlay
                .mp_hud
                .players
                .values()
                .map(|p| p.name.clone())
                .collect();
            names.sort();
            let social_hbs = rc_ui::screens::social::draw_social_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                &names,
                overlay.edition_state.edition,
                aspect,
            );
            ui_hitboxes.extend(social_hbs);
        } else if let Some(ref rp_prompt) = overlay.vanilla_modals.resource_pack_prompt {
            let rp_hbs = rc_ui::vanilla_modals::draw_resource_pack_prompt_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                rp_prompt,
                aspect,
            );
            ui_hitboxes.extend(rp_hbs);
        } else if overlay.vanilla_modals.server_links_open {
            let link_hbs = rc_ui::vanilla_modals::draw_server_links_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                aspect,
            );
            ui_hitboxes.extend(link_hbs);
        } else if overlay.vanilla_modals.sign_editor_open {
            let sign_hbs = rc_ui::vanilla_modals::draw_sign_editor_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                overlay.ime_preedit,
                aspect,
            );
            ui_hitboxes.extend(sign_hbs);
        } else if overlay.vanilla_modals.book_open {
            let book_hbs = rc_ui::vanilla_modals::draw_book_viewer_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                overlay.ime_preedit,
                aspect,
            );
            ui_hitboxes.extend(book_hbs);
        } else if let Some(ref reason) = overlay.vanilla_modals.disconnected_reason {
            if overlay.screen == rc_ui::ScreenState::Multiplayer {
                let dc_hbs = rc_ui::vanilla_modals::draw_disconnected_overlay(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    &overlay.inventory.hud_sprites,
                    reason,
                    overlay.vanilla_modals.disconnected_spans.as_deref(),
                    overlay.edition_state.edition,
                    aspect,
                );
                ui_hitboxes.extend(dc_hbs);
            }
        }
        #[cfg(feature = "bedrock-experimental")]
        rc_ui::bedrock_recipe_book::append_bedrock_gamepad_legend(
            &mut hud_top_verts,
            aspect,
            overlay.screen,
            overlay.gamepad_connected,
        );
        // Record split point before floating cursor_item so the held cursor stack always draws
        // ON TOP of all slot hover highlights, quick-craft overlays, and slot stack counts.
        let hud_tex_split = hud_tex_verts.len() as u32;
        let hud_top_split = hud_top_verts.len() as u32;
        let is_container_screen = matches!(
            overlay.screen,
            rc_ui::ScreenState::Inventory
                | rc_ui::ScreenState::CraftingTable
                | rc_ui::ScreenState::Furnace
                | rc_ui::ScreenState::Chest
                | rc_ui::ScreenState::EnchantingTable
                | rc_ui::ScreenState::Anvil
                | rc_ui::ScreenState::Stonecutter
                | rc_ui::ScreenState::Loom
                | rc_ui::ScreenState::Grindstone
                | rc_ui::ScreenState::CartographyTable
                | rc_ui::ScreenState::Beacon
                | rc_ui::ScreenState::Crafter
                | rc_ui::ScreenState::SmithingTable
                | rc_ui::ScreenState::BrewingStand
                | rc_ui::ScreenState::VillagerTrade
        );
        if is_container_screen {
            if let Some(cur) = &overlay.inventory.cursor_item {
                let remaining = overlay.inventory.quick_craft.preview_remaining(cur.count);
                if remaining > 0 {
                    let safe_aspect = aspect.max(0.5);
                    let gp = rc_ui::theme::vanilla_gui_px();
                    let px = gp / safe_aspect;
                    let py = gp;
                    let (cx, cy) = overlay.cursor_ndc;
                    let half_w = 8.0 * px;
                    let half_h = 8.0 * py;
                    super::hud_geom::push_inventory_stack_icon(
                        &mut hud_tex_verts,
                        cx - half_w,
                        cy - half_h,
                        cx + half_w,
                        cy + half_h,
                        overlay.inventory,
                        cur,
                        false,
                    );
                    if remaining > 1 {
                        let count_str = format!("{remaining}");
                        rc_ui::font::draw_text_right(
                            &mut hud_top_verts,
                            &count_str,
                            cx + half_w + 0.6 * px,
                            cy - half_h + 1.4 * py,
                            0.0038,
                            safe_aspect,
                            [0.18, 0.18, 0.18, 0.95],
                        );
                        rc_ui::font::draw_text_right(
                            &mut hud_top_verts,
                            &count_str,
                            cx + half_w,
                            cy - half_h + 2.0 * py,
                            0.0038,
                            safe_aspect,
                            [1.0, 1.0, 1.0, 1.0],
                        );
                    }
                }
            }
        }

        let hud_count = self
            .scratch
            .hud_vb
            .upload(&self.gpu.device, &self.gpu.queue, &hud_verts);
        let hud_tex_count =
            self.scratch
                .hud_tex_vb
                .upload(&self.gpu.device, &self.gpu.queue, &hud_tex_verts);
        let hud_top_count =
            self.scratch
                .hud_top_vb
                .upload(&self.gpu.device, &self.gpu.queue, &hud_top_verts);
        self.scratch.hud_bg_verts = hud_verts;
        self.scratch.hud_tex_verts = hud_tex_verts;
        self.scratch.hud_top_verts = hud_top_verts;

        let modal_open = overlay.vanilla_modals.advancements_open
            || overlay.vanilla_modals.social_open
            || overlay.vanilla_modals.sign_editor_open
            || overlay.vanilla_modals.book_open
            || overlay.vanilla_modals.server_links_open
            || overlay.vanilla_modals.resource_pack_prompt.is_some();
        let crosshair_count = if crosshair_verts.is_empty() || modal_open {
            0
        } else {
            self.scratch
                .crosshair_vb
                .upload(&self.gpu.device, &self.gpu.queue, &crosshair_verts)
        };
        self.scratch.crosshair_verts = crosshair_verts;

        UiPassUploads {
            hud_count,
            hud_tex_count,
            hud_tex_split,
            hud_top_count,
            hud_top_split,
            crosshair_count,
            fade_count,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_ui_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color_view: &wgpu::TextureView,
        elapsed_secs: f32,
        aspect: f32,
        overlay: &UiOverlayData<'_>,
        ui: &UiPassUploads,
    ) {
        self.flush_glyph_atlas_uploads();
        let Some(world) = self.world.as_ref() else {
            return;
        };
        let hud_count = ui.hud_count;
        let crosshair_count = ui.crosshair_count;
        let hud_tex_count = ui.hud_tex_count;
        let hud_tex_split = ui.hud_tex_split.min(hud_tex_count);
        let hud_top_count = ui.hud_top_count;
        let hud_top_split = ui.hud_top_split.min(hud_top_count);
        let fade_count = ui.fade_count;
        // Pass 2: 2D Crosshair, Survival HUD, Inventory & Overlays.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-hud-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            let is_menu_panorama = overlay.screen == rc_ui::ScreenState::MainMenu
                || (!overlay.in_world_session
                    && matches!(
                        overlay.screen,
                        rc_ui::ScreenState::SingleplayerWorlds
                            | rc_ui::ScreenState::CreateWorld
                            | rc_ui::ScreenState::EditWorld
                            | rc_ui::ScreenState::AssetSetupWizard
                            | rc_ui::ScreenState::ConnectingLocalServer
                            | rc_ui::ScreenState::Language
                            | rc_ui::ScreenState::FontSettings
                            | rc_ui::ScreenState::Options
                            | rc_ui::ScreenState::MusicSounds
                            | rc_ui::ScreenState::Controls
                            | rc_ui::ScreenState::MouseSettings
                            | rc_ui::ScreenState::KeyBinds
                            | rc_ui::ScreenState::VideoSettings
                            | rc_ui::ScreenState::Multiplayer
                            | rc_ui::ScreenState::EditServer
                            | rc_ui::ScreenState::DirectConnect
                            | rc_ui::ScreenState::ShaderPacks
                            | rc_ui::ScreenState::SkinCustomization
                            | rc_ui::ScreenState::ChatSettings
                            | rc_ui::ScreenState::AccessibilitySettings
                            | rc_ui::ScreenState::ResourcePacks
                            | rc_ui::ScreenState::OnlineOptions
                            | rc_ui::ScreenState::CreditsAttribution
                            | rc_ui::ScreenState::Realms
                    ));
            if is_menu_panorama {
                if let Some(pano) = &self.panorama {
                    let blur_amt = if overlay.screen == rc_ui::ScreenState::MainMenu {
                        0.0f32
                    } else {
                        (overlay.video_settings.menu_blur as f32 / 10.0).clamp(0.0, 1.0)
                    };
                    let pano_speed = overlay.video_settings.panorama_scroll_speed as f32 / 100.0;
                    self.gpu.queue.write_buffer(
                        &pano.uniform_buf,
                        0,
                        bytemuck::cast_slice(&[elapsed_secs * pano_speed, aspect, blur_amt, 0.0]),
                    );
                    pass.set_pipeline(&pano.pipeline);
                    pass.set_bind_group(0, &pano.bind_group, &[]);
                    pass.draw(0..3, 0..1);
                }
            }

            if let Some(hslice) = self.scratch.hud_vb.slice_for::<HudVertex>(hud_count) {
                pass.set_pipeline(&self.hud_pipeline);
                pass.set_bind_group(0, &self.glyph_bind_group, &[]);
                pass.set_vertex_buffer(0, hslice);
                pass.draw(0..hud_count, 0..1);
            }

            if let Some(xslice) = self
                .scratch
                .crosshair_vb
                .slice_for::<HudVertex>(crosshair_count)
            {
                pass.set_pipeline(&self.crosshair_pipeline);
                pass.set_bind_group(0, &self.glyph_bind_group, &[]);
                pass.set_vertex_buffer(0, xslice);
                pass.draw(0..crosshair_count, 0..1);
            }

            if hud_tex_split > 0 {
                if let Some(tslice) = self
                    .scratch
                    .hud_tex_vb
                    .slice_for::<HudTexVertex>(hud_tex_count)
                {
                    pass.set_pipeline(&world.hud_tex_pipeline);
                    pass.set_bind_group(0, &world.main_bind_group, &[]);
                    pass.set_vertex_buffer(0, tslice);
                    pass.draw(0..hud_tex_split, 0..1);
                }
            }

            if hud_top_split > 0 {
                if let Some(top_slice) = self
                    .scratch
                    .hud_top_vb
                    .slice_for::<HudVertex>(hud_top_count)
                {
                    pass.set_pipeline(&self.hud_pipeline);
                    pass.set_bind_group(0, &self.glyph_bind_group, &[]);
                    pass.set_vertex_buffer(0, top_slice);
                    pass.draw(0..hud_top_split, 0..1);
                }
            }

            if hud_tex_count > hud_tex_split {
                if let Some(tslice) = self
                    .scratch
                    .hud_tex_vb
                    .slice_for::<HudTexVertex>(hud_tex_count)
                {
                    pass.set_pipeline(&world.hud_tex_pipeline);
                    pass.set_bind_group(0, &world.main_bind_group, &[]);
                    pass.set_vertex_buffer(0, tslice);
                    pass.draw(hud_tex_split..hud_tex_count, 0..1);
                }
            }

            if hud_top_count > hud_top_split {
                if let Some(top_slice) = self
                    .scratch
                    .hud_top_vb
                    .slice_for::<HudVertex>(hud_top_count)
                {
                    pass.set_pipeline(&self.hud_pipeline);
                    pass.set_bind_group(0, &self.glyph_bind_group, &[]);
                    pass.set_vertex_buffer(0, top_slice);
                    pass.draw(hud_top_split..hud_top_count, 0..1);
                }
            }

            if let Some(fslice) = self.scratch.fade_vb.slice_for::<HudVertex>(fade_count) {
                pass.set_pipeline(&self.hud_pipeline);
                pass.set_bind_group(0, &self.glyph_bind_group, &[]);
                pass.set_vertex_buffer(0, fslice);
                pass.draw(0..fade_count, 0..1);
            }
        }
    }
}

// MERGE-GATE HOOK: can be promoted to `mod modern_ui_pass;` in `renderer/mod.rs`.
#[path = "modern_ui_pass.rs"]
mod modern_ui_pass;
