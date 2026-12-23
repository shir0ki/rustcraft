use crate::i18n;
use crate::inventory::{CreativeEntry, GameMode, PlayerInventory};
use crate::renderer::{HudTexVertex, HudVertex, push_inventory_item_icon, push_tex_rect, push_tiled_gui_sprite};
use crate::ui::font::{
    draw_text_fitted_left, draw_text_right, push_rect,
};
use crate::ui::theme::{
    ButtonStyle, UiTheme, VANILLA_GUI_PX, push_mc_creative_scrollbar, push_mc_creative_tab,
    push_mc_destroy_slot_18px, push_mc_panel_9slice, push_mc_slot, push_mc_slot_18px,
    push_themed_button, push_themed_panel,
};
use crate::ui::{UiAction, UiHitbox};
use super::maybe_push_slot_hover;

pub fn append_inventory_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    theme: UiTheme,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    append_inventory_screen_with_tooltips(bg_out, tex_out, top_out, aspect, inv, theme, cursor_ndc, false)
}

#[allow(clippy::too_many_arguments)]
pub fn append_inventory_screen_with_tooltips(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    theme: UiTheme,
    cursor_ndc: (f32, f32),
    advanced_tooltips_f3h: bool,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(72);
    let mut hovered_tooltip: Option<(usize, Option<f32>)> = None;
    let is_java = theme == UiTheme::Java;

    // 1:1 Vanilla world translucent dark overlay (`rgba(0,0,0,0.65)`) leaving 3D world & bottom hotbar faintly visible
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;
    let slot_w = 18.0 * px;
    let slot_h = 18.0 * py;
    let heading_col = if is_java { [0.251, 0.251, 0.251, 1.0] } else { [0.95, 0.97, 1.0, 1.0] };

    if inv.mode == GameMode::Creative && is_java {
        // =========================================================================
        // 1:1 Vanilla Minecraft Java 26.3 Creative Inventory (12 Category Tabs + Survival Inventory Tab 12)
        // Panel: 195x136 GUI px `#C6C6C6` 9-slice + 7 Top & 6 Bottom 26x32 Tabs!
        // =========================================================================
        let active_tab = inv.active_tab.min(12);
        let mut hovered_tooltip: Option<(usize, Option<f32>)> = None;
        let mut hovered_slot_label: Option<&'static str> = None;
        let panel_w = 195.0 * px;
        let panel_h = 136.0 * py;
        let panel_x0 = -panel_w * 0.5;
        let panel_x1 = panel_w * 0.5;
        let panel_y1 = panel_h * 0.5 + 14.0 * py;
        let panel_y0 = panel_y1 - panel_h;

        let gx = |u: f32| panel_x0 + u * px;
        let gy = |v: f32| panel_y1 - v * py;

        let tab_w = 26.0 * px;
        let tab_h = 32.0 * py;
        let top_tab_us: [(f32, usize); 7] = [
            (0.0, 0), (27.0, 1), (54.0, 2), (81.0, 3), (108.0, 4),
            (142.0, 5), (169.0, 6),
        ];
        let bot_tab_us: [(f32, usize); 6] = [
            (0.0, 7), (27.0, 8), (54.0, 9), (81.0, 10), (108.0, 11),
            (169.0, 12),
        ];

        let draw_tab_item = |tex_out: &mut Vec<HudTexVertex>, top_out: &mut Vec<HudVertex>, ix0: f32, iy0: f32, tab_id: usize| {
            let ix1 = ix0 + 16.0 * px;
            let iy1 = iy0 + 16.0 * py;
            if inv.atlas_bound {
                match tab_id {
                    // Official 1.20+/26.4.1 Creative Tab Icons:
                    // 0=Bricks, 1=Cyan Wool, 2=Grass Block, 3=Oak Sign, 4=Redstone, 5=Bookshelf, 6=Compass,
                    // 7=Diamond Shovel, 8=Netherite Sword, 9=Apple, 10=Iron Ingot, 11=Pig Spawn Egg, 12=Chest
                    1 => if let Some(t) = inv.hud_sprites.tab_cyan_wool {
                        crate::renderer::push_isometric_block_icon(tex_out, ix0, iy0, ix1, iy1, crate::inventory::BlockIconFaces {
                            top_tile: t, top_tint: [1.0; 3], left_tile: t, right_tile: t, side_tint: [1.0; 3], height_ratio: 1.0,
                        }, 0);
                        return;
                    },
                    3 => if let Some(t) = inv.hud_sprites.tab_oak_sign {
                        push_tex_rect(tex_out, ix0, iy0, ix1, iy1, t, [1.0; 3]);
                        return;
                    },
                    5 => if let (Some(side), Some(top)) = (inv.hud_sprites.tab_bookshelf, inv.hud_sprites.tab_oak_planks) {
                        crate::renderer::push_isometric_block_icon(tex_out, ix0, iy0, ix1, iy1, crate::inventory::BlockIconFaces {
                            top_tile: top, top_tint: [1.0; 3], left_tile: side, right_tile: side, side_tint: [1.0; 3], height_ratio: 1.0,
                        }, 0);
                        return;
                    },
                    6 => if let Some(t) = inv.hud_sprites.tab_compass {
                        push_tex_rect(tex_out, ix0, iy0, ix1, iy1, t, [1.0; 3]);
                        return;
                    },

                    8 => if let Some(t) = inv.hud_sprites.tab_netherite_sword {
                        push_tex_rect(tex_out, ix0, iy0, ix1, iy1, t, [1.0; 3]);
                        return;
                    },

                    11 => if let Some(t) = inv.hud_sprites.tab_pig_spawn_egg {
                        push_tex_rect(tex_out, ix0, iy0, ix1, iy1, t, [1.0; 3]);
                        return;
                    },
                    _ => {}
                }
                let fallback_ids: [&str; 13] = [
                    "bricks", "oak_planks", "grass_block", "oak_planks", "redstone",
                    "crafting_table", "ender_pearl", "diamond_pickaxe", "iron_sword",
                    "golden_apple", "iron_ingot", "emerald", "chest",
                ];
                if let Some(ci) = fallback_ids.get(tab_id).and_then(|id| inv.find_catalog_idx(id)) {
                    push_inventory_item_icon(tex_out, ix0, iy0, ix1, iy1, inv, ci, false);
                    return;
                }
            }
            let _ = top_out;
        };

        let tab_variant = |u: f32| -> usize {
            if u < 1.0 { 0 } else if u > 165.0 { 2 } else { 1 }
        };
        let has_official_creative = if active_tab == 12 {
            inv.hud_sprites.inv_panel_creative_survival.is_some()
        } else {
            inv.hud_sprites.inv_panel_creative_items.is_some()
        };

        // Pass 1: Draw all INACTIVE tabs tucked behind panel edge
        for &(u, tab_id) in &top_tab_us {
            if tab_id == active_tab { continue; }
            let tx0 = gx(u);
            let tx1 = tx0 + tab_w;
            let ty0 = panel_y1 - 4.0 * py;
            let ty1 = ty0 + tab_h;
            if let Some(ref spr) = inv.hud_sprites.tab_top_unsel[tab_variant(u)] {
                push_tiled_gui_sprite(tex_out, tx0, ty0, tx1, ty1, spr, [1.0; 3]);
            } else {
                push_mc_creative_tab(bg_out, tx0, ty0, tx1, ty1, gp, safe_aspect, true, false);
            }
            draw_tab_item(tex_out, top_out, tx0 + 5.0 * px, ty0 + 8.0 * py, tab_id);
            hitboxes.push(UiHitbox { x0: tx0, y0: panel_y1, x1: tx1, y1: ty1, action: UiAction::SelectTab(tab_id) });
        }
        for &(u, tab_id) in &bot_tab_us {
            if tab_id == active_tab { continue; }
            let tx0 = gx(u);
            let tx1 = tx0 + tab_w;
            let ty1 = panel_y0 + 4.0 * py;
            let ty0 = ty1 - tab_h;
            if let Some(ref spr) = inv.hud_sprites.tab_bot_unsel[tab_variant(u)] {
                push_tiled_gui_sprite(tex_out, tx0, ty0, tx1, ty1, spr, [1.0; 3]);
            } else {
                push_mc_creative_tab(bg_out, tx0, ty0, tx1, ty1, gp, safe_aspect, false, false);
            }
            draw_tab_item(tex_out, top_out, tx0 + 5.0 * px, ty0 + 10.0 * py, tab_id);
            hitboxes.push(UiHitbox { x0: tx0, y0: ty0, x1: tx1, y1: panel_y0, action: UiAction::SelectTab(tab_id) });
        }

        // Main 195x136 panel: Official 26.4.1 `tab_items.png` / `tab_inventory.png`
        let panel_spr = if active_tab == 12 {
            inv.hud_sprites.inv_panel_creative_survival.as_ref()
        } else {
            inv.hud_sprites.inv_panel_creative_items.as_ref()
        };
        if let Some(spr) = panel_spr {
            push_tiled_gui_sprite(tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3]);
        } else {
            push_mc_panel_9slice(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, gp, safe_aspect);
        }

        // Pass 2: Draw the single ACTIVE tab AFTER panel so it fuses seamlessly!
        if let Some(&(u, tab_id)) = top_tab_us.iter().find(|&&(_, id)| id == active_tab) {
            let tx0 = gx(u);
            let tx1 = tx0 + tab_w;
            let ty0 = panel_y1 - 4.0 * py;
            let ty1 = ty0 + tab_h;
            if let Some(ref spr) = inv.hud_sprites.tab_top_sel[tab_variant(u)] {
                push_tiled_gui_sprite(tex_out, tx0, ty0, tx1, ty1, spr, [1.0; 3]);
            } else {
                push_mc_creative_tab(bg_out, tx0, panel_y1 - 1.0 * py, tx1, panel_y1 - 1.0 * py + tab_h, gp, safe_aspect, true, true);
            }
            draw_tab_item(tex_out, top_out, tx0 + 5.0 * px, ty0 + 8.0 * py, tab_id);
            hitboxes.push(UiHitbox { x0: tx0, y0: panel_y1, x1: tx1, y1: ty1, action: UiAction::SelectTab(tab_id) });
        } else if let Some(&(u, tab_id)) = bot_tab_us.iter().find(|&&(_, id)| id == active_tab) {
            let tx0 = gx(u);
            let tx1 = tx0 + tab_w;
            let ty1 = panel_y0 + 4.0 * py;
            let ty0 = ty1 - tab_h;
            if let Some(ref spr) = inv.hud_sprites.tab_bot_sel[tab_variant(u)] {
                push_tiled_gui_sprite(tex_out, tx0, ty0, tx1, ty1, spr, [1.0; 3]);
            } else {
                push_mc_creative_tab(bg_out, tx0, panel_y0 + 1.0 * py - tab_h, tx1, panel_y0 + 1.0 * py, gp, safe_aspect, false, true);
            }
            draw_tab_item(tex_out, top_out, tx0 + 5.0 * px, ty0 + 10.0 * py, tab_id);
            hitboxes.push(UiHitbox { x0: tx0, y0: ty0, x1: tx1, y1: panel_y0, action: UiAction::SelectTab(tab_id) });
        }

        if active_tab == 12 {
            // Survival Inventory Tab (1:1 character preview + armor + offhand + 3x9 storage)
            let off_x0 = gx(35.0);
            let off_y1 = gy(19.0);
            push_mc_slot_18px(bg_out, off_x0, off_y1 - slot_h, off_x0 + slot_w, off_y1, gp, safe_aspect, false);
            if let Some(tile) = inv.hud_sprites.slot_shield {
                push_tex_rect(tex_out, off_x0 + px, off_y1 - slot_h + py, off_x0 + slot_w - px, off_y1 - py, tile, [1.0; 3]);
            }
            if cursor_ndc.0 >= off_x0 + px && cursor_ndc.0 <= off_x0 + slot_w - px && cursor_ndc.1 >= off_y1 - slot_h + py && cursor_ndc.1 <= off_y1 - py {
                hovered_slot_label = Some("Offhand / Shield");
            }
            maybe_push_slot_hover(top_out, cursor_ndc, off_x0 + px, off_y1 - slot_h + py, off_x0 + slot_w - px, off_y1 - py);

            let armor_names: [[&str; 4]; 5] = [
                ["Leather Helmet", "Leather Chestplate", "Leather Leggings", "Leather Boots"],
                ["Iron Helmet", "Iron Chestplate", "Iron Leggings", "Iron Boots"],
                ["Golden Helmet", "Golden Chestplate", "Golden Leggings", "Golden Boots"],
                ["Diamond Helmet", "Diamond Chestplate", "Diamond Leggings", "Diamond Boots"],
                ["Helmet Slot", "Chestplate Slot", "Leggings Slot", "Boots Slot"],
            ];
            let armor_coords: [(f32, f32, usize); 4] = [
                (54.0, 6.0, 0),
                (54.0, 31.0, 1),
                (124.0, 6.0, 2),
                (124.0, 31.0, 3),
            ];
            for &(au, av, slot_idx) in &armor_coords {
                let sx0 = gx(au);
                let sy1 = gy(av);
                let sy0 = sy1 - slot_h;
                let sx1 = sx0 + slot_w;
                push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
                let (official_tile, tier_row) = match inv.armor_loadout.slots[slot_idx] {
                    Some(crate::armor::ArmorTier::Leather) => (inv.hud_sprites.equipped_armor[slot_idx], 0),
                    Some(crate::armor::ArmorTier::Iron) => (inv.hud_sprites.equipped_armor[4 + slot_idx], 1),
                    Some(crate::armor::ArmorTier::Gold) => (inv.hud_sprites.equipped_armor[8 + slot_idx], 2),
                    Some(crate::armor::ArmorTier::Diamond) => (inv.hud_sprites.equipped_armor[12 + slot_idx], 3),
                    None => (inv.hud_sprites.slot_armor[slot_idx], 4),
                };
                if let Some(tile) = official_tile {
                    push_tex_rect(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, tile, [1.0; 3]);
                }
                if cursor_ndc.0 >= sx0 + px && cursor_ndc.0 <= sx1 - px && cursor_ndc.1 >= sy0 + py && cursor_ndc.1 <= sy1 - py {
                    hovered_slot_label = Some(armor_names[tier_row][slot_idx]);
                }
                maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
            }

            let doll_x0 = gx(73.0);
            let doll_x1 = gx(122.0);
            let doll_y1 = gy(6.0);
            let doll_y0 = gy(49.0);
            push_mc_slot_18px(bg_out, doll_x0, doll_y0, doll_x1, doll_y1, gp, safe_aspect, false);
            push_rect(bg_out, doll_x0 + px, doll_y0 + py, doll_x1 - px, doll_y1 - py, [0.0, 0.0, 0.0, 1.0]);
            // 3D Steve humanoid is rendered in hardware 3D Pass 2.5 inside `paperdoll_rect_ndc`.

            for row in 0..3 {
                for col in 0..9 {
                    let idx = row * 9 + col;
                    let sx0 = gx(8.0 + col as f32 * 18.0);
                    let sx1 = sx0 + slot_w;
                    let sy1 = gy(53.0 + row as f32 * 18.0);
                    let sy0 = sy1 - slot_h;
                    push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
                    let slot_hovered = cursor_ndc.0 >= sx0 + px && cursor_ndc.0 <= sx1 - px && cursor_ndc.1 >= sy0 + py && cursor_ndc.1 <= sy1 - py;
                    if let Some(st) = &inv.storage[idx] {
                        push_inventory_item_icon(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, inv, st.catalog_idx, false);
                        if st.count > 1 {
                            let txt = format!("{}", st.count);
                            draw_text_right(top_out, &txt, sx1 - 2.0 * px, sy0 + 3.6 * py, 0.0044, safe_aspect, [0.12, 0.12, 0.12, 0.98]);
                            draw_text_right(top_out, &txt, sx1 - 2.7 * px, sy0 + 4.3 * py, 0.0044, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
                        }
                        if slot_hovered {
                            hovered_tooltip = Some((st.catalog_idx, None));
                        }
                    }
                    maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
                    hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::ClickStorageSlot(idx) });
                }
            }
        } else {
            // Creative Category Catalog Tab (0..=11): Category Title + 5x9 Contiguous Item Grid + 6px Scrollbar
            let tab_titles = [
                "建筑方块", "染色方块", "自然方块", "功能方块", "红石方块",
                "已保存快捷栏", "搜索物品", "工具与实用物品", "战斗用品", "食物与饮品", "原材料", "刷怪蛋",
            ];
            let title = tab_titles.get(active_tab).copied().unwrap_or("创造模式物品栏");
            draw_text_fitted_left(top_out, title, gx(8.0), gy(10.0), 150.0 * px, 0.0052, safe_aspect, heading_col);

            let cat_items: Vec<usize> = match active_tab {
                0 => inv.catalog.iter().enumerate().filter(|(_, d)| {
                    d.category == crate::inventory::ItemCategory::Blocks
                        && !matches!(d.id, "torch" | "redstone_torch" | "redstone" | "lever" | "poppy" | "tall_grass" | "crafting_table" | "furnace" | "chest" | "red_bed" | "enchanting_table")
                }).map(|(i, _)| i).collect(),
                1 | 2 | 3 => inv.catalog.iter().enumerate().filter(|(_, d)| d.category == crate::inventory::ItemCategory::Blocks).map(|(i, _)| i).collect(),
                4 | 7 => inv.catalog.iter().enumerate().filter(|(_, d)| d.category == crate::inventory::ItemCategory::Tools).map(|(i, _)| i).collect(),
                8 => inv.catalog.iter().enumerate().filter(|(_, d)| d.category == crate::inventory::ItemCategory::Tools || d.name.contains("Sword") || d.name.contains("Bow")).map(|(i, _)| i).collect(),
                9 => inv.catalog.iter().enumerate().filter(|(_, d)| d.category == crate::inventory::ItemCategory::FoodAndPotions).map(|(i, _)| i).collect(),
                10 => inv.catalog.iter().enumerate().filter(|(_, d)| d.category == crate::inventory::ItemCategory::Materials).map(|(i, _)| i).collect(),
                _ => (0..inv.catalog.len()).collect(),
            };

            let tab_entries = inv.hud_sprites.creative_tabs.get(active_tab).map(Vec::as_slice).unwrap_or(&[]);
            let use_jar_tab = !tab_entries.is_empty();
            let total_items = if use_jar_tab { tab_entries.len() } else { cat_items.len() };
            let total_rows = (total_items + 8) / 9;
            let max_scroll_row = total_rows.saturating_sub(5);
            let scroll_row = inv.creative_scroll_row.min(max_scroll_row);
            for row in 0..5 {
                for col in 0..9 {
                    let idx = (scroll_row + row) * 9 + col;
                    let sx0 = gx(8.0 + col as f32 * 18.0);
                    let sx1 = sx0 + slot_w;
                    let sy1 = gy(17.0 + row as f32 * 18.0);
                    let sy0 = sy1 - slot_h;
                    if !has_official_creative { push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false); }
                    let slot_hovered = cursor_ndc.0 >= sx0 + px && cursor_ndc.0 <= sx1 - px && cursor_ndc.1 >= sy0 + py && cursor_ndc.1 <= sy1 - py;
                    if use_jar_tab {
                        if let Some(&entry) = tab_entries.get(idx) {
                            match entry {
                                CreativeEntry::Block(faces) => {
                                    crate::renderer::push_isometric_block_icon(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, faces, 0);
                                }
                                CreativeEntry::Item(tile) => {
                                    push_tex_rect(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, tile, [1.0; 3]);
                                }
                            }
                            let fallback_ci = cat_items.get(idx % cat_items.len().max(1)).copied().unwrap_or(0);
                            if slot_hovered {
                                hovered_tooltip = Some((fallback_ci, None));
                            }
                            hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::EquipCatalogItem(fallback_ci) });
                        }
                    } else if let Some(&cat_idx) = cat_items.get(idx) {
                        push_inventory_item_icon(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, inv, cat_idx, false);
                        if slot_hovered {
                            hovered_tooltip = Some((cat_idx, None));
                        }
                        hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::EquipCatalogItem(cat_idx) });
                    }
                    maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
                }
            }
            let scroll_ratio = if max_scroll_row == 0 {
                0.0
            } else {
                (scroll_row as f32 / max_scroll_row as f32).clamp(0.0, 1.0)
            };
            if let Some(ref spr) = inv.hud_sprites.scroller {
                let sb_x0 = gx(175.0);
                let sb_x1 = sb_x0 + 12.0 * px;
                let track_top = gy(18.0);
                let track_span = (107.0 - 18.0 - 15.0) * py;
                let sb_y1 = track_top - track_span * scroll_ratio;
                push_tiled_gui_sprite(tex_out, sb_x0, sb_y1 - 15.0 * py, sb_x1, sb_y1, spr, [1.0; 3]);
            } else {
                push_mc_creative_scrollbar(bg_out, gx(175.0), gy(107.0), gy(17.0), scroll_ratio, gp, safe_aspect);
            }
        }

        // Bottom 1x9 Contiguous Zero-Gap Hotbar (`u=8..170, v=111..129`, 4px below main area)
        for col in 0..9 {
            let sx0 = gx(8.0 + col as f32 * 18.0);
            let sx1 = sx0 + slot_w;
            let sy1 = gy(111.0);
            let sy0 = sy1 - slot_h;
            let selected = col == inv.selected_slot;
            if !has_official_creative { push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, selected); }
            if let Some(stack) = &inv.hotbar[col] {
                push_inventory_item_icon(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, inv, stack.catalog_idx, false);
                if stack.count > 1 {
                    let txt = format!("{}", stack.count);
                    draw_text_right(top_out, &txt, sx1 - 2.0 * px, sy0 + 3.6 * py, 0.0044, safe_aspect, [0.12, 0.12, 0.12, 0.98]);
                    draw_text_right(top_out, &txt, sx1 - 2.7 * px, sy0 + 4.3 * py, 0.0044, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
                }
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
            let hovered = cursor_ndc.0 >= sx0 + px && cursor_ndc.0 <= sx1 - px && cursor_ndc.1 >= sy0 + py && cursor_ndc.1 <= sy1 - py;
            if hovered {
                if let Some(stack) = &inv.hotbar[col] {
                    if inv.catalog.get(stack.catalog_idx).map(|d| d.id.contains("bundle")).unwrap_or(false) {
                        append_bundle_tooltip(top_out, cursor_ndc, &inv.bundle_contents, safe_aspect);
                    } else {
                        hovered_tooltip = Some((stack.catalog_idx, inv.hotbar_durability[col]));
                    }
                }
            }
            hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::SelectHotbarSlot(col) });
        }

        // Destroy Item Slot (`u=172, v=111`) exists ONLY on Tab 12 (Survival Inventory) in official Vanilla!
        if active_tab == 12 {
            let del_x0 = gx(172.0);
            let del_y1 = gy(111.0);
            if !has_official_creative {
                push_mc_destroy_slot_18px(bg_out, top_out, del_x0, del_y1 - slot_h, del_x0 + slot_w, del_y1, gp, safe_aspect);
            }
            maybe_push_slot_hover(top_out, cursor_ndc, del_x0 + px, del_y1 - slot_h + py, del_x0 + slot_w - px, del_y1 - py);
            hitboxes.push(UiHitbox {
                x0: del_x0,
                y0: del_y1 - slot_h,
                x1: del_x0 + slot_w,
                y1: del_y1,
                action: UiAction::DestroyHeldItem,
            });
        }

        if inv.cursor_item.is_none() {
            if let Some((cat_idx, dur_frac)) = hovered_tooltip {
                if let Some(def) = inv.catalog.get(cat_idx) {
                    let id_line = format!("minecraft:{}", def.id);
                    let mut lore: Vec<&str> = Vec::new();
                    if advanced_tooltips_f3h {
                        lore.push(&id_line);
                    }
                    let has_ench = def.is_tool_shape
                        && (inv.armor_loadout.sharpness > 0
                            || inv.armor_loadout.efficiency > 0
                            || inv.armor_loadout.power > 0
                            || inv.armor_loadout.unbreaking > 0);
                    crate::ui::vanilla_modals::draw_vanilla_item_tooltip(
                        top_out,
                        cursor_ndc.0,
                        cursor_ndc.1,
                        def.name,
                        &lore,
                        dur_frac,
                        has_ench,
                        safe_aspect,
                    );
                }
            } else if let Some(slot_title) = hovered_slot_label {
                crate::ui::vanilla_modals::draw_vanilla_item_tooltip(
                    top_out,
                    cursor_ndc.0,
                    cursor_ndc.1,
                    slot_title,
                    &[],
                    None,
                    false,
                    safe_aspect,
                );
            }
        }

        // Floating cursor_item if holding an item
        if let Some(cur) = &inv.cursor_item {
            let (cx, cy) = cursor_ndc;
            let half_h = 8.0 * py;
            let half_w = 8.0 * px;
            push_inventory_item_icon(tex_out, cx - half_w, cy - half_h, cx + half_w, cy + half_h, inv, cur.catalog_idx, false);
        }

        return hitboxes;
    }

    // =========================================================================
    // Exact 1:1 Vanilla Minecraft Java Survival Inventory (`inventory.png` 176x166)
    // =========================================================================
    let panel_w = 176.0 * px;
    let panel_h = 166.0 * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_x1 = panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let panel_y0 = panel_y1 - panel_h;

    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;

    let has_official_surv = is_java && inv.mode == GameMode::Survival && inv.hud_sprites.inv_panel_survival.is_some();
    if has_official_surv {
        if let Some(ref spr) = inv.hud_sprites.inv_panel_survival {
            push_tiled_gui_sprite(tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3]);
        }
    } else if is_java {
        push_mc_panel_9slice(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, gp, safe_aspect);
    } else {
        push_themed_panel(theme, bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let mut hovered_slot_label: Option<&'static str> = None;
    if inv.mode == GameMode::Survival {
        // 1. TOP-LEFT: 4 Contiguous Vertical Armor Slots at u=7, v=7,25,43,61 (0px gap!)
        let armor_names: [[&str; 4]; 5] = [
            ["Leather Helmet", "Leather Chestplate", "Leather Leggings", "Leather Boots"],
            ["Iron Helmet", "Iron Chestplate", "Iron Leggings", "Iron Boots"],
            ["Golden Helmet", "Golden Chestplate", "Golden Leggings", "Golden Boots"],
            ["Diamond Helmet", "Diamond Chestplate", "Diamond Leggings", "Diamond Boots"],
            ["Helmet Slot", "Chestplate Slot", "Leggings Slot", "Boots Slot"],
        ];
        for row in 0..4 {
            let sx0 = gx(7.0);
            let sy1 = gy(7.0 + row as f32 * 18.0);
            let sy0 = sy1 - slot_h;
            let sx1 = sx0 + slot_w;
            if !has_official_surv {
                if is_java {
                    push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
                } else {
                    push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, false);
                }
            }
            let (official_tile, tier_row) = match inv.armor_loadout.slots[row] {
                Some(crate::armor::ArmorTier::Leather) => (inv.hud_sprites.equipped_armor[row], 0),
                Some(crate::armor::ArmorTier::Iron) => (inv.hud_sprites.equipped_armor[4 + row], 1),
                Some(crate::armor::ArmorTier::Gold) => (inv.hud_sprites.equipped_armor[8 + row], 2),
                Some(crate::armor::ArmorTier::Diamond) => (inv.hud_sprites.equipped_armor[12 + row], 3),
                None => (inv.hud_sprites.slot_armor[row], 4),
            };
            if let Some(tile) = official_tile {
                push_tex_rect(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, tile, [1.0; 3]);
            }
            if cursor_ndc.0 >= sx0 + px && cursor_ndc.0 <= sx1 - px && cursor_ndc.1 >= sy0 + py && cursor_ndc.1 <= sy1 - py {
                hovered_slot_label = Some(armor_names[tier_row][row]);
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
        }

        // 2. BLACK-FRAMED 3D PLAYER PAPERDOLL BOX at u=25..77, v=7..79 (52x72 exact Vanilla!)
        let doll_x0 = gx(25.0);
        let doll_x1 = gx(77.0);
        let doll_y1 = gy(7.0);
        let doll_y0 = gy(79.0);
        push_mc_slot_18px(bg_out, doll_x0, doll_y0, doll_x1, doll_y1, gp, safe_aspect, false);
        push_rect(bg_out, doll_x0 + px, doll_y0 + py, doll_x1 - px, doll_y1 - py, [0.0, 0.0, 0.0, 0.99]);
        // 3D Steve humanoid is rendered in hardware 3D Pass 2.5 inside `paperdoll_rect_ndc`.

        // 3. OFFHAND / SHIELD SLOT at u=76, v=61
        let off_x0 = gx(76.0);
        let off_x1 = off_x0 + slot_w;
        let off_y1 = gy(61.0);
        let off_y0 = off_y1 - slot_h;
        if is_java {
            push_mc_slot_18px(bg_out, off_x0, off_y0, off_x1, off_y1, gp, safe_aspect, false);
        } else {
            push_mc_slot(bg_out, off_x0, off_y0, off_x1, off_y1, safe_aspect, false, false);
        }
        if let Some(tile) = inv.hud_sprites.slot_shield {
            push_tex_rect(tex_out, off_x0 + px, off_y0 + py, off_x1 - px, off_y1 - py, tile, [1.0; 3]);
        }
        if cursor_ndc.0 >= off_x0 + px && cursor_ndc.0 <= off_x1 - px && cursor_ndc.1 >= off_y0 + py && cursor_ndc.1 <= off_y1 - py {
            hovered_slot_label = Some("Offhand / Shield");
        }
        maybe_push_slot_hover(top_out, cursor_ndc, off_x0 + px, off_y0 + py, off_x1 - px, off_y1 - py);

        // 4. TOP-RIGHT: "Crafting" label, 2x2 Contiguous Grid, Arrow, Output Slot, Green Recipe Book
        draw_text_fitted_left(
            top_out,
            &i18n::t("container.crafting"),
            gx(97.0),
            gy(11.0),
            70.0 * px,
            0.0052,
            safe_aspect,
            heading_col,
        );

        for r in 0..2 {
            for c in 0..2 {
                let sx0 = gx(97.0 + c as f32 * 18.0);
                let sy1 = gy(17.0 + r as f32 * 18.0);
                let sy0 = sy1 - slot_h;
                let sx1 = sx0 + slot_w;
                if is_java {
                    push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
                } else {
                    push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, false);
                }
                maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
            }
        }



        let out_x0 = gx(153.0);
        let out_x1 = out_x0 + slot_w;
        let out_y1 = gy(27.0);
        let out_y0 = out_y1 - slot_h;
        if is_java {
            push_mc_slot_18px(bg_out, out_x0, out_y0, out_x1, out_y1, gp, safe_aspect, false);
        } else {
            push_mc_slot(bg_out, out_x0, out_y0, out_x1, out_y1, safe_aspect, false, false);
        }
        maybe_push_slot_hover(top_out, cursor_ndc, out_x0 + px, out_y0 + py, out_x1 - px, out_y1 - py);

        let rb_x0 = gx(104.0);
        let rb_y1 = gy(61.0);
        let rb_w = 20.0 * px;
        let rb_h = 18.0 * py;
        let rb_y0 = rb_y1 - rb_h;
        if let Some(ref spr) = inv.hud_sprites.recipe_book_button {
            push_tiled_gui_sprite(tex_out, rb_x0, rb_y0, rb_x0 + rb_w, rb_y1, spr, [1.0; 3]);
        }
        maybe_push_slot_hover(top_out, cursor_ndc, rb_x0, rb_y0, rb_x0 + rb_w, rb_y1);
        hitboxes.push(UiHitbox { x0: rb_x0, y0: rb_y0, x1: rb_x0 + rb_w, y1: rb_y1, action: UiAction::ToggleRecipeBook });
    } else {
        // Bedrock Creative header
        draw_text_fitted_left(
            top_out,
            &format!("{} ({})", i18n::t("container.inventory"), i18n::t("gameMode.creative")),
            gx(7.0),
            gy(14.0),
            120.0 * px,
            0.0056,
            safe_aspect,
            heading_col,
        );
        let tab_keys = ["gui.all", "gui.blocks", "gui.tools", "gui.materials", "gui.food"];
        let tab_w = 31.0 * px;
        let tab_gap = 1.75 * px;
        let tab_y1 = gy(28.0);
        let tab_y0 = gy(48.0);
        for (ti, key) in tab_keys.iter().enumerate() {
            let tx0 = gx(7.0) + ti as f32 * (tab_w + tab_gap);
            let tx1 = tx0 + tab_w;
            let active = inv.active_tab == ti;
            push_themed_button(
                theme, bg_out, top_out, &mut hitboxes,
                tx0, tab_y0, tx1, tab_y1,
                &i18n::t(key),
                if active { ButtonStyle::Primary } else { ButtonStyle::Normal },
                safe_aspect,
                UiAction::SelectTab(ti),
            );
        }
    }

    // 5. MIDDLE SECTION: 3x9 Contiguous Main Inventory at u=7..169, v=83..137 (0px gap!)
    let items = inv.filtered_catalog_indices();
    for row in 0..3 {
        for col in 0..9 {
            let idx = row * 9 + col;
            let sx0 = gx(7.0 + col as f32 * 18.0);
            let sx1 = sx0 + slot_w;
            let sy1 = gy(83.0 + row as f32 * 18.0);
            let sy0 = sy1 - slot_h;

            let kb_focused = inv.focused_slot == Some(idx + 9);
            if !has_official_surv {
                if is_java {
                    push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, kb_focused);
                } else {
                    push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, kb_focused);
                }
            } else if kb_focused {
                push_rect(top_out, sx0 + px, sy1 - 2.0 * py, sx1 - px, sy1 - py, [1.0, 1.0, 0.25, 0.90]);
                push_rect(top_out, sx0 + px, sy0 + py, sx1 - px, sy0 + 2.0 * py, [1.0, 1.0, 0.25, 0.90]);
                push_rect(top_out, sx0 + px, sy0 + py, sx0 + 2.0 * px, sy1 - py, [1.0, 1.0, 0.25, 0.90]);
                push_rect(top_out, sx1 - 2.0 * px, sy0 + py, sx1 - px, sy1 - py, [1.0, 1.0, 0.25, 0.90]);
            }

            let slot_hovered = cursor_ndc.0 >= sx0 + px && cursor_ndc.0 <= sx1 - px && cursor_ndc.1 >= sy0 + py && cursor_ndc.1 <= sy1 - py;
            if inv.mode == GameMode::Survival {
                if let Some(st) = &inv.storage[idx] {
                    push_inventory_item_icon(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, inv, st.catalog_idx, false);
                    if st.count > 1 {
                        let txt = format!("{}", st.count);
                        draw_text_right(top_out, &txt, sx1 - 2.0 * px, sy0 + 3.6 * py, 0.0044, safe_aspect, [0.12, 0.12, 0.12, 0.98]);
                        draw_text_right(top_out, &txt, sx1 - 2.7 * px, sy0 + 4.3 * py, 0.0044, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
                    }
                    if slot_hovered {
                        hovered_tooltip = Some((st.catalog_idx, None));
                    }
                }
                hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::ClickStorageSlot(idx) });
            } else if let Some(&cat_idx) = items.get(idx) {
                push_inventory_item_icon(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, inv, cat_idx, false);
                if slot_hovered {
                    hovered_tooltip = Some((cat_idx, None));
                }
                hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::EquipCatalogItem(cat_idx) });
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
        }
    }

    // 6. BOTTOM SECTION: 4px Vanilla Gap + 1x9 Contiguous Hotbar at u=7..169, v=141..159 (0px gap!)
    for col in 0..9 {
        let sx0 = gx(7.0 + col as f32 * 18.0);
        let sx1 = sx0 + slot_w;
        let sy1 = gy(141.0);
        let sy0 = sy1 - slot_h;
        let selected = col == inv.selected_slot;

        if is_java {
            let hl = selected || inv.focused_slot == Some(col);
            push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, hl);
        } else {
            let hl = selected || inv.focused_slot == Some(col);
            push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, hl);
        }

        if let Some(stack) = &inv.hotbar[col] {
            let def = &inv.catalog[stack.catalog_idx];
            let has_ench = inv.armor_loadout.sharpness > 0
                || inv.armor_loadout.efficiency > 0
                || inv.armor_loadout.power > 0
                || inv.armor_loadout.unbreaking > 0;
            push_inventory_item_icon(
                tex_out,
                sx0 + px,
                sy0 + py,
                sx1 - px,
                sy1 - py,
                inv,
                stack.catalog_idx,
                has_ench && def.is_tool_shape,
            );
            if let Some(frac) = inv.hotbar_durability[col] {
                if frac < 0.999 {
                    let f = frac.clamp(0.0, 1.0);
                    let dcol = if f >= 0.5 {
                        let t = (f - 0.5) * 2.0;
                        [0.98 - t * 0.82, 0.92 + t * 0.04, 0.12, 1.0]
                    } else {
                        let t = f * 2.0;
                        [0.98, 0.16 + t * 0.76, 0.12, 1.0]
                    };
                    let bx0 = sx0 + 2.0 * px;
                    let bx1 = sx1 - 2.0 * px;
                    let by0 = sy0 + 2.0 * py;
                    let by1 = by0 + 2.0 * py;
                    push_rect(top_out, bx0, by0, bx1, by1, [0.0, 0.0, 0.0, 0.98]);
                    push_rect(top_out, bx0, by0 + py, bx0 + (bx1 - bx0) * f, by1, dcol);
                }
            }
            if stack.count > 1 {
                let txt = format!("{}", stack.count);
                draw_text_right(top_out, &txt, sx1 - 2.0 * px, sy0 + 3.6 * py, 0.0044, safe_aspect, [0.12, 0.12, 0.12, 0.98]);
                draw_text_right(top_out, &txt, sx1 - 2.7 * px, sy0 + 4.3 * py, 0.0044, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
            }
        }
        if cursor_ndc.0 >= sx0 + px && cursor_ndc.0 <= sx1 - px && cursor_ndc.1 >= sy0 + py && cursor_ndc.1 <= sy1 - py {
            if let Some(stack) = &inv.hotbar[col] {
                hovered_tooltip = Some((stack.catalog_idx, inv.hotbar_durability[col]));
            }
        }
        maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
        hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::SelectHotbarSlot(col) });
    }

    if inv.cursor_item.is_none() {
        if let Some((cat_idx, dur_frac)) = hovered_tooltip {
            if let Some(def) = inv.catalog.get(cat_idx) {
                let id_line = format!("minecraft:{}", def.id);
                let mut lore: Vec<&str> = Vec::new();
                if advanced_tooltips_f3h {
                    lore.push(&id_line);
                }
                let has_ench = def.is_tool_shape
                    && (inv.armor_loadout.sharpness > 0
                        || inv.armor_loadout.efficiency > 0
                        || inv.armor_loadout.power > 0
                        || inv.armor_loadout.unbreaking > 0);
                crate::ui::vanilla_modals::draw_vanilla_item_tooltip(
                    top_out,
                    cursor_ndc.0,
                    cursor_ndc.1,
                    def.name,
                    &lore,
                    dur_frac,
                    has_ench,
                    safe_aspect,
                );
            }
        } else if let Some(slot_title) = hovered_slot_label {
            crate::ui::vanilla_modals::draw_vanilla_item_tooltip(
                top_out,
                cursor_ndc.0,
                cursor_ndc.1,
                slot_title,
                &[],
                None,
                false,
                safe_aspect,
            );
        }
    }

    // Floating cursor_item when dragging/splitting stacks
    if let Some(cur) = &inv.cursor_item {
        let (cx, cy) = cursor_ndc;
        let half_h = 8.0 * py;
        let half_w = 8.0 * px;
        push_inventory_item_icon(tex_out, cx - half_w, cy - half_h, cx + half_w, cy + half_h, inv, cur.catalog_idx, false);
        if cur.count > 1 {
            draw_text_right(top_out, &format!("{}", cur.count), cx + half_w, cy - half_h + 2.0 * py, 0.0038, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
        }
    }

    hitboxes
}

/// Returns the exact inner NDC rectangle `(x0, y0, x1, y1)` of the Inventory 3D player paperdoll box,
/// or `None` when the current Inventory view has no paperdoll (e.g. Creative item catalog tabs 0..11).
pub fn paperdoll_rect_ndc(inv: &PlayerInventory, aspect: f32) -> Option<(f32, f32, f32, f32)> {
    let safe_aspect = aspect.max(0.5);
    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;
    if inv.mode == GameMode::Creative {
        if inv.active_tab != 12 {
            return None;
        }
        let panel_w = 195.0 * px;
        let panel_h = 136.0 * py;
        let panel_x0 = -panel_w * 0.5;
        let panel_y1 = panel_h * 0.5 + 2.0 * py;
        let gx = |u: f32| panel_x0 + u * px;
        let gy = |v: f32| panel_y1 - v * py;
        return Some((gx(73.0) + px, gy(49.0) + py, gx(122.0) - px, gy(6.0) - py));
    }
    let panel_w = 176.0 * px;
    let panel_h = 166.0 * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;
    Some((gx(25.0) + px, gy(79.0) + py, gx(77.0) - px, gy(7.0) - py))
}

/// 1.21.2 Vanilla Bundle interactive sub-tooltip: purple-bordered panel with fullness bar (`X/64`)
/// and 4-column miniature item slot preview with highlighted selected slot.
pub fn append_bundle_tooltip(
    top_out: &mut Vec<HudVertex>,
    cursor_ndc: (f32, f32),
    bundle: &crate::inventory::BundleContents,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = VANILLA_GUI_PX / safe_aspect;
    let py = VANILLA_GUI_PX;
    let w = 96.0 * px;
    let h = 54.0 * py;
    let x0 = (cursor_ndc.0 + 8.0 * px).min(0.96 - w);
    let y1 = (cursor_ndc.1 + 6.0 * py).min(0.96);
    let y0 = (y1 - h).max(-0.96);
    let x1 = x0 + w;

    push_rect(top_out, x0, y0, x1, y1, [0.06, 0.01, 0.09, 0.94]);
    let border = [0.31, 0.06, 0.98, 0.95];
    push_rect(top_out, x0, y1 - py, x1, y1, border);
    push_rect(top_out, x0, y0, x1, y0 + py, border);
    push_rect(top_out, x0, y0, x0 + px, y1, border);
    push_rect(top_out, x1 - px, y0, x1, y1, border);

    let weight = bundle.weight();
    let ratio = (weight as f32 / 64.0).clamp(0.0, 1.0);
    let label = if weight >= 64 {
        "Bundle (Full 64/64)".to_string()
    } else {
        format!("Bundle ({weight}/64)")
    };
    draw_text_fitted_left(top_out, &label, x0 + 4.0 * px, y1 - 8.0 * py, w - 8.0 * px, 0.0044, safe_aspect, [1.0, 1.0, 1.0, 1.0]);

    for slot in 0..4 {
        let sx0 = x0 + (6.0 + slot as f32 * 21.0) * px;
        let sy1 = y1 - 16.0 * py;
        let is_sel = !bundle.items.is_empty() && slot == (bundle.selected_idx % 4);
        let slot_col = if is_sel { [0.38, 0.34, 0.56, 0.95] } else { [0.18, 0.16, 0.22, 0.90] };
        push_rect(top_out, sx0, sy1 - 18.0 * py, sx0 + 18.0 * px, sy1, slot_col);
    }

    let bar_x0 = x0 + 6.0 * px;
    let bar_x1 = x1 - 6.0 * px;
    let bar_y0 = y0 + 5.0 * py;
    let bar_y1 = bar_y0 + 7.0 * py;
    push_rect(top_out, bar_x0, bar_y0, bar_x1, bar_y1, [0.14, 0.14, 0.18, 0.95]);
    let fill_col = if weight >= 64 { [0.85, 0.22, 0.18, 1.0] } else { [0.28, 0.54, 0.96, 1.0] };
    push_rect(top_out, bar_x0, bar_y0, bar_x0 + (bar_x1 - bar_x0) * ratio, bar_y1, fill_col);
}
