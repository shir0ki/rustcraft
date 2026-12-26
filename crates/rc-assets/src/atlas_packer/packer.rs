//! Core vanilla Minecraft JAR extraction and 2D RGBA8 texture atlas packing.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use png::{ColorType, Decoder, Transformations};
use zip::ZipArchive;

use super::frame_decode::{blit_tile, decode_all_16x16_frames};
use super::model_json::{
    parse_block_model_json, parse_blockstate_primary_model, parse_item_model_def_json,
};
use super::pack_stack::{
    ScannedResourcePack, VANILLA_26_4_1_PACK_FORMAT, build_resource_pack_stack,
    read_pack_asset_bytes,
};
use crate::entity_atlas::{
    ENTITY_ATLAS_SIZE, EntityTextureAtlas, EnvironmentTextures, VanillaFontSheets, VanillaPanorama,
    decode_png_rgba, entity_texture_key_from_zip_path, load_vanilla_panorama,
};
use crate::gui_icons::GuiBlockIconAtlas;
use crate::{
    ATLAS_COLS, AnimatedTileStrip, CoreTextureSlots, TILE_SIZE, TiledGuiSprite, VanillaAtlas,
    parse_mcmeta_animation_full,
};

const MAX_PACK_PNG_BYTES: u64 = 32 * 1024 * 1024;

fn read_zip_entry_bounded(
    reader: &mut impl Read,
    out: &mut Vec<u8>,
    max_bytes: u64,
) -> std::io::Result<()> {
    out.clear();
    reader.take(max_bytes.saturating_add(1)).read_to_end(out)?;
    if out.len() as u64 > max_bytes {
        out.clear();
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "zip entry exceeds maximum allowed size",
        ));
    }
    Ok(())
}

/// Strictly loads the official Mojang `minecraft.jar` resource pack without any procedural fallback.
/// Returns `Err` if the JAR is missing or unreadable (required for entering the game).
pub fn load_vanilla_atlas_strict(jar_path: &Path) -> Result<VanillaAtlas, String> {
    load_from_jar(jar_path, &mut |_, _| {})
}

pub fn load_vanilla_atlas(jar_override: Option<&Path>) -> VanillaAtlas {
    load_vanilla_atlas_with_progress(jar_override, |_, _| {})
}

/// Load every vanilla block & item texture while reporting `(loaded, total)` progress.
pub fn load_vanilla_atlas_with_progress<F: FnMut(usize, usize)>(
    jar_override: Option<&Path>,
    mut on_progress: F,
) -> VanillaAtlas {
    if let Some(jar_path) = crate::source::resolve_textures_jar(&crate::source::unified_assets_root(), jar_override) {
        match load_from_jar(&jar_path, &mut on_progress) {
            Ok(atlas) => return atlas,
            Err(err) => {
                log::warn!(
                    "[assets] failed to read {}: {err}; falling back",
                    jar_path.display()
                );
            }
        }
    }
    log::warn!("[assets] official minecraft.jar resource pack not found; returning empty atlas");
    on_progress(1, 1);
    VanillaAtlas::empty_for_tests()
}

fn load_from_jar<F: FnMut(usize, usize)>(
    path: &Path,
    on_progress: &mut F,
) -> Result<VanillaAtlas, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|e| e.to_string())?;

    let mut block_entries: Vec<String> = Vec::new();
    let mut item_entries: Vec<String> = Vec::new();
    let mut model_entries: Vec<String> = Vec::new();
    let mut blockstate_entries: Vec<String> = Vec::new();
    let mut item_def_entries: Vec<String> = Vec::new();
    let mut particle_def_entries: Vec<String> = Vec::new();
    let mut entity_entries: Vec<(String, String)> = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name();
        if name.starts_with("assets/minecraft/textures/block/") && name.ends_with(".png") {
            block_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/textures/item/") && name.ends_with(".png") {
            item_entries.push(name.to_owned());
        } else if let Some(entity_key) = entity_texture_key_from_zip_path(name) {
            entity_entries.push((name.to_owned(), entity_key));
        } else if name.starts_with("assets/minecraft/models/block/") && name.ends_with(".json") {
            model_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/blockstates/") && name.ends_with(".json") {
            blockstate_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/items/") && name.ends_with(".json") {
            item_def_entries.push(name.to_owned());
        } else if name.starts_with("assets/minecraft/particles/") && name.ends_with(".json") {
            particle_def_entries.push(name.to_owned());
        }
    }
    block_entries.sort();
    item_entries.sort();

    const HUD_SPRITES: &[(&str, &str)] = &[
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/container.png",
            "hud/heart/container",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/container_blinking.png",
            "hud/heart/container_blinking",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/container_hardcore.png",
            "hud/heart/container_hardcore",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/container_hardcore_blinking.png",
            "hud/heart/container_hardcore_blinking",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/full.png",
            "hud/heart/full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/half.png",
            "hud/heart/half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/full_blinking.png",
            "hud/heart/full_blinking",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/half_blinking.png",
            "hud/heart/half_blinking",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/hardcore_full.png",
            "hud/heart/hardcore_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/hardcore_half.png",
            "hud/heart/hardcore_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/absorbing_full.png",
            "hud/heart/absorbing_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/absorbing_half.png",
            "hud/heart/absorbing_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/absorbing_hardcore_full.png",
            "hud/heart/absorbing_hardcore_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/absorbing_hardcore_half.png",
            "hud/heart/absorbing_hardcore_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/poisoned_full.png",
            "hud/heart/poisoned_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/poisoned_half.png",
            "hud/heart/poisoned_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/poisoned_hardcore_full.png",
            "hud/heart/poisoned_hardcore_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/poisoned_hardcore_half.png",
            "hud/heart/poisoned_hardcore_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/withered_full.png",
            "hud/heart/withered_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/withered_half.png",
            "hud/heart/withered_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/withered_hardcore_full.png",
            "hud/heart/withered_hardcore_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/withered_hardcore_half.png",
            "hud/heart/withered_hardcore_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/frozen_full.png",
            "hud/heart/frozen_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/frozen_half.png",
            "hud/heart/frozen_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/frozen_hardcore_full.png",
            "hud/heart/frozen_hardcore_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/frozen_hardcore_half.png",
            "hud/heart/frozen_hardcore_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/vehicle_container.png",
            "hud/heart/vehicle_container",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/vehicle_full.png",
            "hud/heart/vehicle_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/heart/vehicle_half.png",
            "hud/heart/vehicle_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/armor_empty.png",
            "hud/armor_empty",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/armor_half.png",
            "hud/armor_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/armor_full.png",
            "hud/armor_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/food_empty.png",
            "hud/food_empty",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/food_half.png",
            "hud/food_half",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/food_full.png",
            "hud/food_full",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/food_empty_hunger.png",
            "hud/food_empty_hunger",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/food_half_hunger.png",
            "hud/food_half_hunger",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/food_full_hunger.png",
            "hud/food_full_hunger",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/air.png",
            "hud/air",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/air_bursting.png",
            "hud/air_bursting",
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/air_empty.png",
            "hud/air_empty",
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/slot/helmet.png",
            "gui/slot_helmet",
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/slot/chestplate.png",
            "gui/slot_chestplate",
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/slot/leggings.png",
            "gui/slot_leggings",
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/slot/boots.png",
            "gui/slot_boots",
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/slot/shield.png",
            "gui/slot_shield",
        ),
    ];
    // (zip_path, atlas_key, crop_w_opt, crop_h_opt, downsample_factor)
    const WIDE_GUI_SPRITES: &[(&str, &str, usize, usize, usize)] = &[
        (
            "assets/minecraft/textures/gui/sprites/hud/hotbar.png",
            "hud/hotbar",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/hotbar_selection.png",
            "hud/hotbar_selection",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/experience_bar_background.png",
            "hud/experience_bar_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/experience_bar_progress.png",
            "hud/experience_bar_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/crosshair.png",
            "hud/crosshair",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/scroller.png",
            "container/creative_inventory/scroller",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/recipe_book/button.png",
            "gui/recipe_book_button",
            0,
            0,
            1,
        ),
        // Official 26.4.1 Container Panels (cropped to exact Vanilla GUI dimensions)
        (
            "assets/minecraft/textures/gui/container/inventory.png",
            "gui/container/inventory",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/creative_inventory/tab_items.png",
            "gui/container/creative_items",
            195,
            136,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/creative_inventory/tab_inventory.png",
            "gui/container/creative_inventory",
            195,
            136,
            1,
        ),
        // Official 26.4.1 Creative Inventory Tabs (26x32)
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_selected_1.png",
            "gui/tab_top_sel_1",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_selected_2.png",
            "gui/tab_top_sel_2",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_selected_7.png",
            "gui/tab_top_sel_7",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_unselected_1.png",
            "gui/tab_top_unsel_1",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_unselected_2.png",
            "gui/tab_top_unsel_2",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_top_unselected_7.png",
            "gui/tab_top_unsel_7",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_selected_1.png",
            "gui/tab_bot_sel_1",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_selected_2.png",
            "gui/tab_bot_sel_2",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_selected_7.png",
            "gui/tab_bot_sel_7",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_unselected_1.png",
            "gui/tab_bot_unsel_1",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_unselected_2.png",
            "gui/tab_bot_unsel_2",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/creative_inventory/tab_bottom_unselected_7.png",
            "gui/tab_bot_unsel_7",
            0,
            0,
            1,
        ),
        // Official 26.4.1 Menu Buttons (200x20) & Icons (15x15)
        (
            "assets/minecraft/textures/gui/sprites/widget/button.png",
            "gui/widget/button",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/button_highlighted.png",
            "gui/widget/button_highlighted",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/button_disabled.png",
            "gui/widget/button_disabled",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/slider.png",
            "gui/widget/slider",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/slider_highlighted.png",
            "gui/widget/slider_highlighted",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/slider_handle.png",
            "gui/widget/slider_handle",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/slider_handle_highlighted.png",
            "gui/widget/slider_handle_highlighted",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/text_field.png",
            "gui/widget/text_field",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/text_field_highlighted.png",
            "gui/widget/text_field_highlighted",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/scroller.png",
            "gui/widget/scroller",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/widget/scroller_background.png",
            "gui/widget/scroller_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/header_separator.png",
            "gui/header_separator",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/footer_separator.png",
            "gui/footer_separator",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/toast/advancement.png",
            "gui/toast/advancement",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/toast/recipe.png",
            "gui/toast/recipe",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/toast/system.png",
            "gui/toast/system",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/icon/language.png",
            "gui/icon/language",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/icon/accessibility.png",
            "gui/icon/accessibility",
            0,
            0,
            1,
        ),
        // Official 26.4.1 Title Logo & Edition Subtitle (crisp 2x: 512x128 & 256x32)
        (
            "assets/minecraft/textures/gui/title/minecraft.png",
            "gui/title/minecraft",
            0,
            0,
            2,
        ),
        (
            "assets/minecraft/textures/gui/title/edition.png",
            "gui/title/edition",
            0,
            0,
            2,
        ),
        // Official 26.4.1 Vanilla Recipe Book panel & sprites
        (
            "assets/minecraft/textures/gui/recipe_book.png",
            "gui/recipe_book/panel",
            147,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/recipe_book/tab.png",
            "gui/recipe_book/tab",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/recipe_book/tab_selected.png",
            "gui/recipe_book/tab_selected",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/recipe_book/slot_craftable.png",
            "gui/recipe_book/slot_craftable",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/recipe_book/slot_uncraftable.png",
            "gui/recipe_book/slot_uncraftable",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/recipe_book/filter_enabled.png",
            "gui/recipe_book/filter_enabled",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/recipe_book/filter_disabled.png",
            "gui/recipe_book/filter_disabled",
            0,
            0,
            1,
        ),
        // Official 26.4.1 Workstation Container Panels (176x166) & Furnace Progress Sprites
        (
            "assets/minecraft/textures/gui/container/crafting_table.png",
            "gui/container/crafting_table",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/furnace.png",
            "gui/container/furnace",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/shulker_box.png",
            "gui/container/chest",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/furnace/lit_progress.png",
            "gui/furnace/lit_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/furnace/burn_progress.png",
            "gui/furnace/burn_progress",
            0,
            0,
            1,
        ),
        // Official 26.4.1 Villager, Brewing Stand, Smithing Table & Multiplayer Server List Icons
        (
            "assets/minecraft/textures/gui/container/villager.png",
            "gui/container/villager",
            276,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/brewing_stand.png",
            "gui/container/brewing_stand",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/smithing.png",
            "gui/container/smithing",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/misc/unknown_server.png",
            "gui/misc/unknown_server",
            0,
            0,
            2,
        ),
        (
            "assets/minecraft/textures/gui/sprites/server_list/ping_5.png",
            "gui/server_list/ping_5",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/server_list/ping_3.png",
            "gui/server_list/ping_3",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/server_list/ping_1.png",
            "gui/server_list/ping_1",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/server_list/pinging_1.png",
            "gui/server_list/pinging_1",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/server_list/unreachable.png",
            "gui/server_list/unreachable",
            0,
            0,
            1,
        ),
        // Official 26.4.1 Modal Overlays (Advancements, Book, Social Interactions, Popup)
        (
            "assets/minecraft/textures/gui/advancements/window.png",
            "gui/advancements/window",
            252,
            140,
            1,
        ),
        (
            "assets/minecraft/textures/gui/book.png",
            "gui/book/panel",
            192,
            192,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/social_interactions/background.png",
            "gui/social/background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/social_interactions/mute_button.png",
            "gui/social/mute_button",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/social_interactions/unmute_button.png",
            "gui/social/unmute_button",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/popup/background.png",
            "gui/popup/background",
            0,
            0,
            1,
        ),
        // W63: Official 26.4.1 7-color + notched Boss Bar sprites (182x5)
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/pink_background.png",
            "gui/boss_bar/pink_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/pink_progress.png",
            "gui/boss_bar/pink_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/blue_background.png",
            "gui/boss_bar/blue_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/blue_progress.png",
            "gui/boss_bar/blue_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/red_background.png",
            "gui/boss_bar/red_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/red_progress.png",
            "gui/boss_bar/red_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/green_background.png",
            "gui/boss_bar/green_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/green_progress.png",
            "gui/boss_bar/green_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/yellow_background.png",
            "gui/boss_bar/yellow_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/yellow_progress.png",
            "gui/boss_bar/yellow_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/purple_background.png",
            "gui/boss_bar/purple_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/purple_progress.png",
            "gui/boss_bar/purple_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/white_background.png",
            "gui/boss_bar/white_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/white_progress.png",
            "gui/boss_bar/white_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/notched_6_background.png",
            "gui/boss_bar/notched_6_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/notched_6_progress.png",
            "gui/boss_bar/notched_6_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/notched_10_background.png",
            "gui/boss_bar/notched_10_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/notched_10_progress.png",
            "gui/boss_bar/notched_10_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/notched_12_background.png",
            "gui/boss_bar/notched_12_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/notched_12_progress.png",
            "gui/boss_bar/notched_12_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/notched_20_background.png",
            "gui/boss_bar/notched_20_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/boss_bar/notched_20_progress.png",
            "gui/boss_bar/notched_20_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/tooltip/background.png",
            "gui/tooltip/background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/tooltip/frame.png",
            "gui/tooltip/frame",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/crosshair_attack_indicator_background.png",
            "gui/hud/crosshair_attack_indicator_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/crosshair_attack_indicator_progress.png",
            "gui/hud/crosshair_attack_indicator_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/crosshair_attack_indicator_full.png",
            "gui/hud/crosshair_attack_indicator_full",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/hotbar_attack_indicator_background.png",
            "gui/hud/hotbar_attack_indicator_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/hotbar_attack_indicator_progress.png",
            "gui/hud/hotbar_attack_indicator_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/jump_bar_background.png",
            "hud/jump_bar_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/jump_bar_progress.png",
            "hud/jump_bar_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/effect_background.png",
            "hud/effect_background",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/hud/effect_background_ambient.png",
            "hud/effect_background_ambient",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/speed.png",
            "mob_effect/speed",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/jump_boost.png",
            "mob_effect/jump_boost",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/night_vision.png",
            "mob_effect/night_vision",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/regeneration.png",
            "mob_effect/regeneration",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/water_breathing.png",
            "mob_effect/water_breathing",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/haste.png",
            "mob_effect/haste",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/fire_resistance.png",
            "mob_effect/fire_resistance",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/poison.png",
            "mob_effect/poison",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/wither.png",
            "mob_effect/wither",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/absorption.png",
            "mob_effect/absorption",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/mob_effect/hunger.png",
            "mob_effect/hunger",
            0,
            0,
            1,
        ),
        // W67: Complete 26.4.1 Container Panels & Workstation Progress/Overlay Sprites
        (
            "assets/minecraft/textures/gui/container/villager2.png",
            "gui/container/villager",
            276,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/generic_54.png",
            "gui/container/generic_54",
            176,
            222,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/hopper.png",
            "gui/container/hopper",
            176,
            133,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/dispenser.png",
            "gui/container/dispenser",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/anvil.png",
            "gui/container/anvil",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/enchanting_table.png",
            "gui/container/enchanting_table",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/beacon.png",
            "gui/container/beacon",
            230,
            219,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/stonecutter.png",
            "gui/container/stonecutter",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/loom.png",
            "gui/container/loom",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/grindstone.png",
            "gui/container/grindstone",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/cartography_table.png",
            "gui/container/cartography_table",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/container/crafter.png",
            "gui/container/crafter",
            176,
            166,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/anvil/error.png",
            "gui/anvil/error",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/anvil/text_field.png",
            "gui/anvil/text_field",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/enchanting_table/enchantment_slot.png",
            "gui/enchanting/slot",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/enchanting_table/enchantment_slot_highlighted.png",
            "gui/enchanting/slot_highlighted",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/enchanting_table/enchantment_slot_disabled.png",
            "gui/enchanting/slot_disabled",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/enchanting_table/level_1.png",
            "gui/enchanting/level_1",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/enchanting_table/level_2.png",
            "gui/enchanting/level_2",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/enchanting_table/level_3.png",
            "gui/enchanting/level_3",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/brewing_stand/fuel_length.png",
            "gui/brewing/fuel_length",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/brewing_stand/brew_progress.png",
            "gui/brewing/brew_progress",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/brewing_stand/bubbles.png",
            "gui/brewing/bubbles",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/villager/trade_arrow.png",
            "gui/villager/trade_arrow",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/villager/trade_arrow_out_of_stock.png",
            "gui/villager/trade_arrow_out_of_stock",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/villager/discount_strikethrough.png",
            "gui/villager/discount_strikethrough",
            0,
            0,
            1,
        ),
        (
            "assets/minecraft/textures/gui/sprites/container/villager/scroller.png",
            "gui/villager/scroller",
            0,
            0,
            1,
        ),
    ];
    let total_expected = (block_entries.len() + item_entries.len() + HUD_SPRITES.len() + 5800)
        .max(1)
        .min(u16::MAX as usize);
    let rows = (total_expected as u32).div_ceil(ATLAS_COLS);
    let width = ATLAS_COLS * TILE_SIZE;
    let height = rows * TILE_SIZE;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let mut index = HashMap::with_capacity(total_expected);
    let mut gui_sprites: HashMap<String, TiledGuiSprite> = HashMap::new();
    let mut animated_tiles: Vec<AnimatedTileStrip> = Vec::new();
    let mut next_tile: u32 = 0;

    let mut block_count = 0usize;
    let mut item_count = 0usize;
    let mut processed = 0usize;
    on_progress(0, total_expected);

    for (is_block, list) in [(true, &block_entries), (false, &item_entries)] {
        for entry_name in list {
            if next_tile >= u16::MAX as u32 {
                break;
            }
            processed += 1;
            if processed % 48 == 0 || processed == total_expected {
                on_progress(processed, total_expected);
            }
            let mut png_bytes = Vec::new();
            {
                let Ok(mut zf) = zip.by_name(entry_name) else {
                    continue;
                };
                if read_zip_entry_bounded(&mut zf, &mut png_bytes, MAX_PACK_PNG_BYTES).is_err() {
                    continue;
                }
            }
            let is_double_flow =
                entry_name.ends_with("/water_flow.png") || entry_name.ends_with("/lava_flow.png");
            let Some(frames) = decode_all_16x16_frames(&png_bytes, is_double_flow) else {
                continue;
            };
            blit_tile(&mut rgba, width, next_tile, &frames[0]);
            if frames.len() > 1 {
                let mcmeta_name = format!("{entry_name}.mcmeta");
                let (frametime_ticks, interpolate, frame_sequence) = match zip.by_name(&mcmeta_name) {
                    Ok(mut mf) => {
                        let mut text = String::new();
                        let _ = mf.read_to_string(&mut text);
                        parse_mcmeta_animation_full(&text)
                    }
                    Err(_) => (2, false, Vec::new()),
                };
                animated_tiles.push(AnimatedTileStrip {
                    tile_index: next_tile,
                    kind: crate::AnimatedTileKind::from_asset_path(entry_name),
                    frames,
                    frametime_ticks,
                    interpolate,
                    frame_sequence,
                });
            }
            let short = entry_name
                .strip_prefix("assets/minecraft/textures/")
                .and_then(|s| s.strip_suffix(".png"))
                .unwrap_or(entry_name)
                .to_owned();
            index.insert(short, next_tile);
            next_tile += 1;
            if is_block {
                block_count += 1;
            } else {
                item_count += 1;
            }
        }
    }

    // Composite green plains-tinted `grass_block_side_overlay` onto `grass_block_side`
    if let (Some(&side_tile), Some(&ov_tile)) = (
        index.get("block/grass_block_side"),
        index.get("block/grass_block_side_overlay"),
    ) {
        let s_col = side_tile % ATLAS_COLS;
        let s_row = side_tile / ATLAS_COLS;
        let o_col = ov_tile % ATLAS_COLS;
        let o_row = ov_tile / ATLAS_COLS;
        let (tr, tg, tb) = (0.49f32, 0.78f32, 0.30f32);
        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                let si = (((s_row * TILE_SIZE + y) * width + (s_col * TILE_SIZE + x)) * 4) as usize;
                let oi = (((o_row * TILE_SIZE + y) * width + (o_col * TILE_SIZE + x)) * 4) as usize;
                let oa = rgba[oi + 3] as f32 / 255.0;
                if oa > 0.01 {
                    let or = (rgba[oi] as f32 * tr).min(255.0);
                    let og = (rgba[oi + 1] as f32 * tg).min(255.0);
                    let ob = (rgba[oi + 2] as f32 * tb).min(255.0);
                    rgba[si] = (or * oa + rgba[si] as f32 * (1.0 - oa))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    rgba[si + 1] = (og * oa + rgba[si + 1] as f32 * (1.0 - oa))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    rgba[si + 2] = (ob * oa + rgba[si + 2] as f32 * (1.0 - oa))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    // Load official 9x9 HUD sprites (heart, armor, food, air) into top-left 9x9 of 16x16 atlas tiles
    for &(zip_path, key) in HUD_SPRITES {
        if next_tile >= u16::MAX as u32 {
            break;
        }
        let mut png_bytes = Vec::new();
        {
            let Ok(mut zf) = zip.by_name(zip_path) else {
                continue;
            };
            if read_zip_entry_bounded(&mut zf, &mut png_bytes, MAX_PACK_PNG_BYTES).is_err() {
                continue;
            }
        }
        const MAX_ATLAS_PNG_BYTES: usize = 32 * 1024 * 1024;
        let mut decoder = Decoder::new_with_limits(
            png_bytes.as_slice(),
            png::Limits {
                bytes: MAX_ATLAS_PNG_BYTES,
            },
        );
        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
        if let Ok(mut reader) = decoder.read_info() {
            let out_len = reader.output_buffer_size();
            if out_len == 0 || out_len > MAX_ATLAS_PNG_BYTES {
                continue;
            }
            let mut buf = vec![0u8; out_len];
            if let Ok(info) = reader.next_frame(&mut buf) {
                let bytes = &buf[..info.buffer_size()];
                let w = info.width as usize;
                let h = info.height as usize;
                let ch = match info.color_type {
                    ColorType::Rgba => 4,
                    ColorType::Rgb => 3,
                    ColorType::GrayscaleAlpha => 2,
                    ColorType::Grayscale => 1,
                    ColorType::Indexed => 0,
                };
                if ch > 0 && w > 0 && h > 0 && bytes.len() >= w * h * ch {
                    let mut tile_buf = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
                    let sw = w.min(TILE_SIZE as usize);
                    let sh = h.min(TILE_SIZE as usize);
                    for y in 0..sh {
                        for x in 0..sw {
                            let si = (y * w + x) * ch;
                            let di = (y * TILE_SIZE as usize + x) * 4;
                            let (r, g, b, a) = match ch {
                                4 => (bytes[si], bytes[si + 1], bytes[si + 2], bytes[si + 3]),
                                3 => (bytes[si], bytes[si + 1], bytes[si + 2], 255),
                                2 => (bytes[si], bytes[si], bytes[si], bytes[si + 1]),
                                _ => (bytes[si], bytes[si], bytes[si], 255),
                            };
                            tile_buf[di] = r;
                            tile_buf[di + 1] = g;
                            tile_buf[di + 2] = b;
                            tile_buf[di + 3] = a;
                        }
                    }
                    blit_tile(&mut rgba, width, next_tile, &tile_buf);
                    index.insert(key.to_owned(), next_tile);
                    next_tile += 1;
                }
            }
        }
    }

    // Load & slice official 26.4.1 wide HUD/GUI sprites (containers, tabs, buttons, HUD, title)
    for &(zip_path, key, crop_w, crop_h, ds) in WIDE_GUI_SPRITES {
        if gui_sprites.contains_key(key) {
            continue;
        }
        let mut png_bytes = Vec::new();
        {
            let Ok(mut zf) = zip.by_name(zip_path) else {
                continue;
            };
            if read_zip_entry_bounded(&mut zf, &mut png_bytes, MAX_PACK_PNG_BYTES).is_err() {
                continue;
            }
        }
        const MAX_ATLAS_PNG_BYTES: usize = 32 * 1024 * 1024;
        let mut decoder = Decoder::new_with_limits(
            png_bytes.as_slice(),
            png::Limits {
                bytes: MAX_ATLAS_PNG_BYTES,
            },
        );
        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
        let Ok(mut reader) = decoder.read_info() else {
            continue;
        };
        let out_len = reader.output_buffer_size();
        if out_len == 0 || out_len > MAX_ATLAS_PNG_BYTES {
            continue;
        }
        let mut buf = vec![0u8; out_len];
        let Ok(info) = reader.next_frame(&mut buf) else {
            continue;
        };
        let bytes = &buf[..info.buffer_size()];
        let src_w = info.width as usize;
        let src_h = info.height as usize;
        let ch = match info.color_type {
            ColorType::Rgba => 4,
            ColorType::Rgb => 3,
            ColorType::GrayscaleAlpha => 2,
            ColorType::Grayscale => 1,
            ColorType::Indexed => 0,
        };
        if ch == 0 || src_w == 0 || src_h == 0 || bytes.len() < src_w * src_h * ch {
            continue;
        }
        let ds = ds.max(1);
        let eff_w = if crop_w > 0 { crop_w.min(src_w) } else { src_w };
        let eff_h = if crop_h > 0 { crop_h.min(src_h) } else { src_h };
        let w = (eff_w / ds).max(1);
        let h = (eff_h / ds).max(1);
        let tcols = (w as u32).div_ceil(TILE_SIZE);
        let trows = (h as u32).div_ceil(TILE_SIZE);
        let needed = (tcols * trows) as usize;
        let max_tiles = (ATLAS_COLS * rows) as usize;
        if (next_tile as usize) + needed > max_tiles {
            continue;
        }
        let mut tiles = Vec::with_capacity(needed);
        for tr in 0..trows {
            for tc in 0..tcols {
                let mut tile_buf = [0u8; (TILE_SIZE * TILE_SIZE * 4) as usize];
                for ly in 0..TILE_SIZE {
                    let dy = (tr * TILE_SIZE + ly) as usize;
                    if dy >= h {
                        break;
                    }
                    for lx in 0..TILE_SIZE {
                        let dx = (tc * TILE_SIZE + lx) as usize;
                        if dx >= w {
                            break;
                        }
                        let sy = (dy * ds).min(src_h - 1);
                        let sx = (dx * ds).min(src_w - 1);
                        let si = (sy * src_w + sx) * ch;
                        let di = ((ly * TILE_SIZE + lx) * 4) as usize;
                        let (r, g, b, a) = match ch {
                            4 => (bytes[si], bytes[si + 1], bytes[si + 2], bytes[si + 3]),
                            3 => (bytes[si], bytes[si + 1], bytes[si + 2], 255),
                            2 => (bytes[si], bytes[si], bytes[si], bytes[si + 1]),
                            _ => (bytes[si], bytes[si], bytes[si], 255),
                        };
                        tile_buf[di] = r;
                        tile_buf[di + 1] = g;
                        tile_buf[di + 2] = b;
                        tile_buf[di + 3] = a;
                    }
                }
                blit_tile(&mut rgba, width, next_tile, &tile_buf);
                tiles.push(next_tile);
                next_tile += 1;
            }
        }
        gui_sprites.insert(
            key.to_owned(),
            TiledGuiSprite {
                width: w as u32,
                height: h as u32,
                cols: tcols,
                rows: trows,
                tiles,
            },
        );
    }

    // Extract official 26.4.1 Steve skin parts from `entity/player/wide/steve.png` (64x64)
    if let Ok(mut zf) = zip.by_name("assets/minecraft/textures/entity/player/wide/steve.png") {
        let mut png_bytes = Vec::new();
        if read_zip_entry_bounded(&mut zf, &mut png_bytes, MAX_PACK_PNG_BYTES).is_ok() {
            const MAX_ATLAS_PNG_BYTES: usize = 32 * 1024 * 1024;
            let mut decoder = Decoder::new_with_limits(
                png_bytes.as_slice(),
                png::Limits {
                    bytes: MAX_ATLAS_PNG_BYTES,
                },
            );
            decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
            if let Some(mut reader) = decoder
                .read_info()
                .ok()
                .filter(|r| (1..=MAX_ATLAS_PNG_BYTES).contains(&r.output_buffer_size()))
            {
                let mut buf = vec![0u8; reader.output_buffer_size()];
                if let Ok(info) = reader.next_frame(&mut buf) {
                    let bytes = &buf[..info.buffer_size()];
                    let sw = info.width as usize;
                    let sh = info.height as usize;
                    let ch = match info.color_type {
                        ColorType::Rgba => 4,
                        ColorType::Rgb => 3,
                        _ => 0,
                    };
                    let max_tiles = (ATLAS_COLS * rows) as usize;
                    if ch >= 3
                        && sw >= 64
                        && sh >= 64
                        && bytes.len() >= sw * sh * ch
                        && (next_tile as usize) + 4 <= max_tiles
                    {
                        let px_at = |x: usize, y: usize| -> [u8; 4] {
                            let si = (y * sw + x) * ch;
                            [
                                bytes[si],
                                bytes[si + 1],
                                bytes[si + 2],
                                if ch == 4 { bytes[si + 3] } else { 255 },
                            ]
                        };
                        let extract_rect = |rx: usize,
                                            ry: usize,
                                            rw: usize,
                                            rh: usize,
                                            ov: Option<(usize, usize)>|
                         -> [u8; 1024] {
                            let mut out = [0u8; 1024];
                            for y in 0..16usize {
                                let sy = ry + (y * rh) / 16;
                                for x in 0..16usize {
                                    let sx = rx + (x * rw) / 16;
                                    let mut p = px_at(sx, sy);
                                    if let Some((ox, oy)) = ov {
                                        let op = px_at(ox + (x * rw) / 16, oy + (y * rh) / 16);
                                        if op[3] > 128 {
                                            p = op;
                                        }
                                    }
                                    let di = (y * 16 + x) * 4;
                                    out[di..di + 4].copy_from_slice(&p);
                                }
                            }
                            out
                        };
                        let parts = [
                            ("entity/steve_head", extract_rect(8, 8, 8, 8, Some((40, 8)))),
                            ("entity/steve_body", extract_rect(20, 20, 8, 12, None)),
                            ("entity/steve_arm", extract_rect(44, 20, 4, 12, None)),
                            ("entity/steve_leg", extract_rect(4, 20, 4, 12, None)),
                        ];
                        for (k, tbuf) in parts {
                            blit_tile(&mut rgba, width, next_tile, &tbuf);
                            index.insert(k.to_owned(), next_tile);
                            next_tile += 1;
                        }
                        // Also pack full 64x64 official steve.png as 16 contiguous 16x16 tiles (4x4 row-major)
                        // so 3D third-person Steve & first-person forearm sample bit-exact Mojang pixel art.
                        if (next_tile as usize) + 16 <= max_tiles {
                            let skin_base = next_tile;
                            for ty in 0..4usize {
                                for tx in 0..4usize {
                                    let mut tile_buf = [0u8; 1024];
                                    for py in 0..16usize {
                                        for px in 0..16usize {
                                            let p = px_at(tx * 16 + px, ty * 16 + py);
                                            let di = (py * 16 + px) * 4;
                                            tile_buf[di..di + 4].copy_from_slice(&p);
                                        }
                                    }
                                    blit_tile(&mut rgba, width, next_tile, &tile_buf);
                                    next_tile += 1;
                                }
                            }
                            index.insert("entity/steve_skin_base".to_owned(), skin_base);
                        }
                    }
                }
            }
        }
    }

    // Extract official 26.4.1 Chest top/front/side faces from `entity/chest/normal.png` (64x64)
    if let Ok(mut zf) = zip.by_name("assets/minecraft/textures/entity/chest/normal.png") {
        let mut png_bytes = Vec::new();
        if read_zip_entry_bounded(&mut zf, &mut png_bytes, MAX_PACK_PNG_BYTES).is_ok() {
            const MAX_ATLAS_PNG_BYTES: usize = 32 * 1024 * 1024;
            let mut decoder = Decoder::new_with_limits(
                png_bytes.as_slice(),
                png::Limits {
                    bytes: MAX_ATLAS_PNG_BYTES,
                },
            );
            decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
            if let Some(mut reader) = decoder
                .read_info()
                .ok()
                .filter(|r| (1..=MAX_ATLAS_PNG_BYTES).contains(&r.output_buffer_size()))
            {
                let mut buf = vec![0u8; reader.output_buffer_size()];
                if let Ok(info) = reader.next_frame(&mut buf) {
                    let bytes = &buf[..info.buffer_size()];
                    let w = info.width as usize;
                    let h = info.height as usize;
                    let ch = match info.color_type {
                        ColorType::Rgba => 4,
                        ColorType::Rgb => 3,
                        _ => 0,
                    };
                    if ch >= 3 && w >= 64 && h >= 64 && bytes.len() >= w * h * ch {
                        let px_at = |x: usize, y: usize| -> [u8; 4] {
                            let si = (y * w + x) * ch;
                            [
                                bytes[si],
                                bytes[si + 1],
                                bytes[si + 2],
                                if ch == 4 { bytes[si + 3] } else { 255 },
                            ]
                        };
                        let max_tiles = (ATLAS_COLS * rows) as usize;
                        if (next_tile as usize) + 3 <= max_tiles {
                            // Top lid (14x14 at (14,0) stretched to 16x16)
                            let mut top_buf = [0u8; 1024];
                            let mut front_buf = [0u8; 1024];
                            let mut side_buf = [0u8; 1024];
                            for y in 0..16usize {
                                let sy_top = (y * 14) / 16;
                                for x in 0..16usize {
                                    let sx = (x * 14) / 16;
                                    let di = (y * 16 + x) * 4;
                                    // 1.15+/26.4.1 chest UV: (28..42, 0..14) is the bright outer lid top;
                                    // (14..28, 0..14) is the dark hollow underside of the lid.
                                    top_buf[di..di + 4].copy_from_slice(&px_at(28 + sx, sy_top));
                                    // Front (vertically flipped in 1.15+ chest sheet so latch notch meets seam):
                                    // top 5 rows = lid front (42..56, 18 down to 14), bottom 11 rows = base front (42..56, 42 down to 33)
                                    let fp = if y < 5 {
                                        px_at(42 + sx, 18 - y.min(4))
                                    } else {
                                        px_at(42 + sx, 42 - ((y - 5) * 10 / 11).min(9))
                                    };
                                    front_buf[di..di + 4].copy_from_slice(&fp);
                                    // Side (vertically flipped to match lid/base shading)
                                    let sp = if y < 5 {
                                        px_at(sx, 18 - y.min(4))
                                    } else {
                                        px_at(sx, 42 - ((y - 5) * 10 / 11).min(9))
                                    };
                                    side_buf[di..di + 4].copy_from_slice(&sp);
                                }
                            }
                            // Iron clasp on front center (x=7..9, y=3..7) from latch UV (1..3, 1..5)
                            for y in 3..7usize {
                                for x in 7..9usize {
                                    let di = (y * 16 + x) * 4;
                                    front_buf[di..di + 4]
                                        .copy_from_slice(&px_at(1 + (x - 7), 1 + (y - 3)));
                                }
                            }
                            for (key, buf16) in [
                                ("entity/chest_top", &top_buf),
                                ("entity/chest_front", &front_buf),
                                ("entity/chest_side", &side_buf),
                            ] {
                                blit_tile(&mut rgba, width, next_tile, buf16);
                                index.insert(key.to_owned(), next_tile);
                                next_tile += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    let lookup = |key: &str| index.get(key).copied().unwrap_or(0);
    let core = CoreTextureSlots {
        stone: lookup("block/stone"),
        water_still: lookup("block/water_still"),
        water_flow: lookup("block/water_flow"),
        water_overlay: lookup("block/water_overlay"),
        lava_still: lookup("block/lava_still"),
        lava_flow: lookup("block/lava_flow"),
        destroy_stages: [
            lookup("block/destroy_stage_0"),
            lookup("block/destroy_stage_1"),
            lookup("block/destroy_stage_2"),
            lookup("block/destroy_stage_3"),
            lookup("block/destroy_stage_4"),
            lookup("block/destroy_stage_5"),
            lookup("block/destroy_stage_6"),
            lookup("block/destroy_stage_7"),
            lookup("block/destroy_stage_8"),
            lookup("block/destroy_stage_9"),
        ],
    };

    let mut atlas = VanillaAtlas {
        width,
        height,
        rgba,
        mip_levels: Vec::new(),
        normal_rgba: Vec::new(),
        normal_mip_levels: Vec::new(),
        specular_rgba: Vec::new(),
        specular_mip_levels: Vec::new(),
        block_count,
        item_count,
        total_tiles: next_tile as usize,
        source_jar: Some(path.to_path_buf()),
        core,
        tile_index: index,
        gui_sprites,
        animated_tiles,
        raw_block_models: {
            let mut raw = HashMap::with_capacity(model_entries.len());
            for mpath in &model_entries {
                let Some(stem) = mpath
                    .strip_prefix("assets/minecraft/models/block/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(mpath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(parsed) =
                            rc_mesh::block_model::parse_raw_block_model_json(&text)
                        {
                            raw.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            raw
        },
        block_models: {
            let mut models = HashMap::with_capacity(model_entries.len());
            for mpath in &model_entries {
                let Some(stem) = mpath
                    .strip_prefix("assets/minecraft/models/block/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(mpath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(parsed) = parse_block_model_json(&text) {
                            models.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            models
        },
        blockstate_defs: {
            let mut defs = HashMap::with_capacity(blockstate_entries.len());
            for bpath in &blockstate_entries {
                let Some(stem) = bpath
                    .strip_prefix("assets/minecraft/blockstates/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(bpath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Ok(parsed) = rc_mesh::blockstate::parse_blockstate_json(&text) {
                            defs.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            defs
        },
        blockstate_models: {
            let mut bs = HashMap::with_capacity(blockstate_entries.len());
            for bpath in &blockstate_entries {
                let Some(stem) = bpath
                    .strip_prefix("assets/minecraft/blockstates/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(bpath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(mstem) = parse_blockstate_primary_model(&text) {
                            bs.insert(stem.to_owned(), mstem);
                        }
                    }
                }
            }
            bs
        },
        item_model_defs: {
            let mut defs = HashMap::with_capacity(item_def_entries.len());
            for ipath in &item_def_entries {
                let Some(stem) = ipath
                    .strip_prefix("assets/minecraft/items/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(ipath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(parsed) = parse_item_model_def_json(&text) {
                            defs.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            defs
        },
        item_definitions: {
            let mut full_defs = HashMap::with_capacity(item_def_entries.len());
            for ipath in &item_def_entries {
                let Some(stem) = ipath
                    .strip_prefix("assets/minecraft/items/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(ipath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Ok(parsed) = rc_mesh::item_model::parse_item_definition_json(&text) {
                            full_defs.insert(stem.to_owned(), parsed);
                        }
                    }
                }
            }
            full_defs
        },
        particle_defs: {
            let mut pdefs = HashMap::with_capacity(particle_def_entries.len());
            for ppath in &particle_def_entries {
                let Some(stem) = ppath
                    .strip_prefix("assets/minecraft/particles/")
                    .and_then(|s| s.strip_suffix(".json"))
                else {
                    continue;
                };
                if let Ok(mut zf) = zip.by_name(ppath) {
                    let mut text = String::new();
                    if zf.read_to_string(&mut text).is_ok() {
                        if let Some(pos) = text.find(r#""textures""#) {
                            let rest = &text[pos + 10..];
                            if let (Some(lb), Some(rb)) = (rest.find('['), rest.find(']')) {
                                if lb < rb {
                                    let mut frames = Vec::new();
                                    let inner = &rest[lb + 1..rb];
                                    let mut scan = inner;
                                    while let Some(q0) = scan.find('"') {
                                        let after = &scan[q0 + 1..];
                                        let Some(q1) = after.find('"') else {
                                            break;
                                        };
                                        let raw = &after[..q1];
                                        let bare = raw.strip_prefix("minecraft:").unwrap_or(raw);
                                        if !bare.is_empty() {
                                            if bare.starts_with("particle/") {
                                                frames.push(bare.to_owned());
                                            } else {
                                                frames.push(format!("particle/{bare}"));
                                            }
                                        }
                                        scan = &after[q1 + 1..];
                                    }
                                    if !frames.is_empty() {
                                        pdefs.insert(stem.to_owned(), frames);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            log::info!(
                "[assets] parsed {} particle sprite defs from JAR",
                pdefs.len()
            );
            pdefs
        },
        entity_atlas: {
            let mut decoded: Vec<(String, u32, u32, Vec<u8>)> =
                Vec::with_capacity(entity_entries.len());
            let mut png_buf = Vec::new();
            for (zpath, key) in &entity_entries {
                if let Ok(mut zf) = zip.by_name(zpath) {
                    png_buf.clear();
                    if read_zip_entry_bounded(&mut zf, &mut png_buf, MAX_PACK_PNG_BYTES).is_ok() {
                        if let Some((ew, eh, ergba)) = decode_png_rgba(&png_buf) {
                            decoded.push((key.clone(), ew, eh, ergba));
                        }
                    }
                }
            }
            let ea = EntityTextureAtlas::pack_entries(decoded, ENTITY_ATLAS_SIZE);
            log::info!(
                "[assets] packed {} entity/armor textures into {}x{} EntityTextureAtlas ({:.1} MB)",
                ea.len(),
                ea.width,
                ea.height,
                ea.rgba.len() as f32 / (1024.0 * 1024.0)
            );
            ea
        },
        env_textures: EnvironmentTextures::load_from_zip(&mut zip),
        font_sheets: VanillaFontSheets::load_from_zip(&mut zip),
        gui_icon_atlas: GuiBlockIconAtlas::empty_for_tests(),
        lang_overrides: HashMap::new(),
        sounds_json_override: None,
        splash_texts: {
            let mut lines = Vec::new();
            if let Ok(mut zf) = zip.by_name("assets/minecraft/texts/splashes.txt") {
                let mut txt = String::new();
                if zf.read_to_string(&mut txt).is_ok() {
                    for line in txt.lines() {
                        let t = line.trim();
                        if !t.is_empty() && !t.starts_with('#') {
                            lines.push(t.to_owned());
                        }
                    }
                }
            }
            lines
        },
    };
    atlas.rebuild_default_pbr_maps();
    atlas.rebuild_mipmaps();
    atlas.gui_icon_atlas = GuiBlockIconAtlas::build_from_atlas(&atlas);
    Ok(atlas)
}

/// Load Vanilla 26.4.1 atlas and overlay active `Server > User > Vanilla` `ResourcePackStack` + `pack.png` icons.
pub fn load_vanilla_atlas_with_packs(
    server_pack: Option<&Path>,
    user_packs: &[PathBuf],
    scanned_packs: &[ScannedResourcePack],
) -> VanillaAtlas {
    load_vanilla_atlas_with_packs_and_jar(None, server_pack, user_packs, scanned_packs)
}

/// Load Vanilla 26.4.1 atlas from an optional explicit client JAR and overlay `Server > User > Vanilla`.
pub fn load_vanilla_atlas_with_packs_and_jar(
    jar_override: Option<&Path>,
    server_pack: Option<&Path>,
    user_packs: &[PathBuf],
    scanned_packs: &[ScannedResourcePack],
) -> VanillaAtlas {
    let mut atlas = load_vanilla_atlas(jar_override);
    let has_overlays = server_pack.is_some() || !user_packs.is_empty();
    if has_overlays {
        let (stack, paths) =
            build_resource_pack_stack(server_pack, user_packs, atlas.source_jar.as_deref());
        atlas.apply_resource_pack_stack(&stack, VANILLA_26_4_1_PACK_FORMAT, &paths);
    }
    if !scanned_packs.is_empty() {
        atlas.pack_resource_pack_icons(scanned_packs);
        atlas.rebuild_mipmaps();
    }
    atlas
}

impl VanillaAtlas {
    /// Pick a deterministic session splash text from `texts/splashes.txt`.
    pub fn pick_splash_text(&self) -> Option<String> {
        if self.splash_texts.is_empty() {
            return None;
        }
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as usize)
            .unwrap_or(42);
        let idx = (secs.wrapping_mul(2654435761) >> 16) % self.splash_texts.len();
        self.splash_texts.get(idx).cloned()
    }
}

/// Load `panorama_0..5.png` through `ResourcePackStack` (`Server > User > Vanilla`), falling back to `load_vanilla_panorama`.
pub fn load_vanilla_panorama_from_stack(
    server_pack: Option<&Path>,
    user_packs: &[PathBuf],
    vanilla_jar: &Path,
) -> Option<VanillaPanorama> {
    if server_pack.is_some() || !user_packs.is_empty() {
        let (stack, paths) = build_resource_pack_stack(server_pack, user_packs, Some(vanilla_jar));
        let mut faces: Vec<Vec<u8>> = Vec::with_capacity(6);
        let mut face_size: u32 = 0;
        let mut ok = true;
        for i in 0..6 {
            let rel = format!("assets/minecraft/textures/gui/title/background/panorama_{i}.png");
            let bytes_opt = stack
                .resolve(VANILLA_26_4_1_PACK_FORMAT, &rel)
                .and_then(|hit| {
                    paths
                        .get(&hit.pack_id)
                        .and_then(|p| read_pack_asset_bytes(p, &hit.resolved_path))
                });
            if let Some((w, h, rgba)) = bytes_opt.as_deref().and_then(decode_png_rgba) {
                if w == h && w >= 64 && (face_size == 0 || face_size == w) {
                    face_size = w;
                    faces.push(rgba);
                    continue;
                }
            }
            ok = false;
            break;
        }
        if ok && faces.len() == 6 && face_size > 0 {
            if let Ok(arr) = <[Vec<u8>; 6]>::try_from(faces) {
                return Some(VanillaPanorama {
                    size: face_size,
                    faces: arr,
                });
            }
        }
    }
    load_vanilla_panorama(vanilla_jar)
}
