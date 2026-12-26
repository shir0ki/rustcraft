use super::maybe_push_slot_hover;
use rc_config::i18n;
use rc_inventory::{CreativeEntry, GameMode, PlayerInventory};
use rc_hud::{
    HudTexVertex, HudVertex, push_inventory_item_icon, push_inventory_stack_icon, push_tex_rect,
    push_tiled_gui_sprite,
};
use crate::font::{draw_text_fitted_left, draw_text_right, push_rect};
use crate::theme::{
    ButtonStyle, UiTheme, push_mc_creative_scrollbar, push_mc_creative_tab,
    push_mc_destroy_slot_18px, push_mc_panel_9slice, push_mc_slot, push_mc_slot_18px,
    push_themed_button, push_themed_panel, vanilla_gui_px,
};
use crate::{UiAction, UiHitbox};

pub fn append_inventory_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    theme: UiTheme,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    append_inventory_screen_with_tooltips(
        bg_out, tex_out, top_out, aspect, inv, theme, cursor_ndc, false,
    )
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
    let mut hovered_tooltip: Option<(rc_inventory::ItemStack, Option<f32>)> = None;
    let is_java = theme == UiTheme::Java;

    // 1:1 Vanilla world translucent dark overlay (`rgba(0,0,0,0.65)`) leaving 3D world & bottom hotbar faintly visible
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    let slot_w = 18.0 * px;
    let slot_h = 18.0 * py;
    let heading_col = if is_java {
        [0.251, 0.251, 0.251, 1.0]
    } else {
        [0.95, 0.97, 1.0, 1.0]
    };

    if inv.mode == GameMode::Creative && is_java {
        // =========================================================================
        // 1:1 Vanilla Minecraft Java 26.3 Creative Inventory (12 Category Tabs + Survival Inventory Tab 12)
        // Panel: 195x136 GUI px `#C6C6C6` 9-slice + 7 Top & 6 Bottom 26x32 Tabs!
        // =========================================================================
        let active_tab = inv.active_tab.min(12);
        let mut hovered_tooltip: Option<(rc_inventory::ItemStack, Option<f32>)> = None;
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
            (0.0, 0),
            (27.0, 1),
            (54.0, 2),
            (81.0, 3),
            (108.0, 4),
            (142.0, 5),
            (169.0, 6),
        ];
        let bot_tab_us: [(f32, usize); 6] = [
            (0.0, 7),
            (27.0, 8),
            (54.0, 9),
            (81.0, 10),
            (108.0, 11),
            (169.0, 12),
        ];

        let draw_tab_item = |tex_out: &mut Vec<HudTexVertex>,
                             top_out: &mut Vec<HudVertex>,
                             ix0: f32,
                             iy0: f32,
                             tab_id: usize| {
            let ix1 = ix0 + 16.0 * px;
            let iy1 = iy0 + 16.0 * py;
            if inv.atlas_bound {
                match tab_id {
                    // Official 1.20+/26.4.1 Creative Tab Icons:
                    // 0=Bricks, 1=Cyan Wool, 2=Grass Block, 3=Oak Sign, 4=Redstone, 5=Bookshelf, 6=Compass,
                    // 7=Diamond Shovel, 8=Netherite Sword, 9=Apple, 10=Iron Ingot, 11=Pig Spawn Egg, 12=Chest
                    1 => {
                        if let Some(t) = inv.hud_sprites.tab_cyan_wool {
                            rc_hud::push_isometric_block_icon(
                                tex_out,
                                ix0,
                                iy0,
                                ix1,
                                iy1,
                                rc_inventory::BlockIconFaces {
                                    top_tile: t,
                                    top_tint: [1.0; 3],
                                    left_tile: t,
                                    right_tile: t,
                                    side_tint: [1.0; 3],
                                    height_ratio: 1.0,
                                    gui_icon_uv: inv
                                        .catalog
                                        .iter()
                                        .position(|d| d.id == "cyan_wool")
                                        .and_then(|ci| inv.block_icon_faces(ci))
                                        .and_then(|f| f.gui_icon_uv),
                                },
                                0,
                            );
                            return;
                        }
                    }
                    3 => {
                        if let Some(t) = inv.hud_sprites.tab_oak_sign {
                            push_tex_rect(tex_out, ix0, iy0, ix1, iy1, t, [1.0; 3]);
                            return;
                        }
                    }
                    5 => {
                        if let (Some(side), Some(top)) = (
                            inv.hud_sprites.tab_bookshelf,
                            inv.hud_sprites.tab_oak_planks,
                        ) {
                            rc_hud::push_isometric_block_icon(
                                tex_out,
                                ix0,
                                iy0,
                                ix1,
                                iy1,
                                rc_inventory::BlockIconFaces {
                                    top_tile: top,
                                    top_tint: [1.0; 3],
                                    left_tile: side,
                                    right_tile: side,
                                    side_tint: [1.0; 3],
                                    height_ratio: 1.0,
                                    gui_icon_uv: inv
                                        .catalog
                                        .iter()
                                        .position(|d| d.id == "bookshelf")
                                        .and_then(|ci| inv.block_icon_faces(ci))
                                        .and_then(|f| f.gui_icon_uv),
                                },
                                0,
                            );
                            return;
                        }
                    }
                    6 => {
                        if let Some(t) = inv.hud_sprites.tab_compass {
                            push_tex_rect(tex_out, ix0, iy0, ix1, iy1, t, [1.0; 3]);
                            return;
                        }
                    }

                    8 => {
                        if let Some(t) = inv.hud_sprites.tab_netherite_sword {
                            push_tex_rect(tex_out, ix0, iy0, ix1, iy1, t, [1.0; 3]);
                            return;
                        }
                    }

                    11 => {
                        if let Some(t) = inv.hud_sprites.tab_pig_spawn_egg {
                            push_tex_rect(tex_out, ix0, iy0, ix1, iy1, t, [1.0; 3]);
                            return;
                        }
                    }
                    _ => {}
                }
                let fallback_ids: [&str; 13] = [
                    "bricks",
                    "oak_planks",
                    "grass_block",
                    "oak_planks",
                    "redstone",
                    "crafting_table",
                    "ender_pearl",
                    "diamond_pickaxe",
                    "iron_sword",
                    "golden_apple",
                    "iron_ingot",
                    "emerald",
                    "chest",
                ];
                if let Some(ci) = fallback_ids
                    .get(tab_id)
                    .and_then(|id| inv.find_catalog_idx(id))
                {
                    push_inventory_item_icon(tex_out, ix0, iy0, ix1, iy1, inv, ci, false);
                    return;
                }
            }
            let _ = top_out;
        };

        let tab_variant = |u: f32| -> usize {
            if u < 1.0 {
                0
            } else if u > 165.0 {
                2
            } else {
                1
            }
        };
        let has_official_creative = if active_tab == 12 {
            inv.hud_sprites.inv_panel_creative_survival.is_some()
        } else {
            inv.hud_sprites.inv_panel_creative_items.is_some()
        };

        // Pass 1: Draw all INACTIVE tabs tucked behind panel edge
        for &(u, tab_id) in &top_tab_us {
            if tab_id == active_tab {
                continue;
            }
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
            hitboxes.push(UiHitbox {
                x0: tx0,
                y0: panel_y1,
                x1: tx1,
                y1: ty1,
                action: UiAction::SelectTab(tab_id),
            });
        }
        for &(u, tab_id) in &bot_tab_us {
            if tab_id == active_tab {
                continue;
            }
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
            hitboxes.push(UiHitbox {
                x0: tx0,
                y0: ty0,
                x1: tx1,
                y1: panel_y0,
                action: UiAction::SelectTab(tab_id),
            });
        }

        // Main 195x136 panel: Official 26.4.1 `tab_items.png` / `tab_inventory.png`
        let panel_spr = if active_tab == 12 {
            inv.hud_sprites.inv_panel_creative_survival.as_ref()
        } else {
            inv.hud_sprites.inv_panel_creative_items.as_ref()
        };
        if let Some(spr) = panel_spr {
            push_tiled_gui_sprite(
                tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
            );
        } else {
            push_mc_panel_9slice(
                bg_out,
                panel_x0,
                panel_y0,
                panel_x1,
                panel_y1,
                gp,
                safe_aspect,
            );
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
                push_mc_creative_tab(
                    bg_out,
                    tx0,
                    panel_y1 - 1.0 * py,
                    tx1,
                    panel_y1 - 1.0 * py + tab_h,
                    gp,
                    safe_aspect,
                    true,
                    true,
                );
            }
            draw_tab_item(tex_out, top_out, tx0 + 5.0 * px, ty0 + 8.0 * py, tab_id);
            hitboxes.push(UiHitbox {
                x0: tx0,
                y0: panel_y1,
                x1: tx1,
                y1: ty1,
                action: UiAction::SelectTab(tab_id),
            });
        } else if let Some(&(u, tab_id)) = bot_tab_us.iter().find(|&&(_, id)| id == active_tab) {
            let tx0 = gx(u);
            let tx1 = tx0 + tab_w;
            let ty1 = panel_y0 + 4.0 * py;
            let ty0 = ty1 - tab_h;
            if let Some(ref spr) = inv.hud_sprites.tab_bot_sel[tab_variant(u)] {
                push_tiled_gui_sprite(tex_out, tx0, ty0, tx1, ty1, spr, [1.0; 3]);
            } else {
                push_mc_creative_tab(
                    bg_out,
                    tx0,
                    panel_y0 + 1.0 * py - tab_h,
                    tx1,
                    panel_y0 + 1.0 * py,
                    gp,
                    safe_aspect,
                    false,
                    true,
                );
            }
            draw_tab_item(tex_out, top_out, tx0 + 5.0 * px, ty0 + 10.0 * py, tab_id);
            hitboxes.push(UiHitbox {
                x0: tx0,
                y0: ty0,
                x1: tx1,
                y1: panel_y0,
                action: UiAction::SelectTab(tab_id),
            });
        }

        if active_tab == 12 {
            // Survival Inventory Tab (1:1 character preview + armor + offhand + 3x9 storage)
            let off_x0 = gx(35.0);
            let off_y1 = gy(19.0);
            push_mc_slot_18px(
                bg_out,
                off_x0,
                off_y1 - slot_h,
                off_x0 + slot_w,
                off_y1,
                gp,
                safe_aspect,
                false,
            );
            if let Some(tile) = inv.hud_sprites.slot_shield {
                push_tex_rect(
                    tex_out,
                    off_x0 + px,
                    off_y1 - slot_h + py,
                    off_x0 + slot_w - px,
                    off_y1 - py,
                    tile,
                    [1.0; 3],
                );
            }
            if cursor_ndc.0 >= off_x0 + px
                && cursor_ndc.0 <= off_x0 + slot_w - px
                && cursor_ndc.1 >= off_y1 - slot_h + py
                && cursor_ndc.1 <= off_y1 - py
            {
                if let Some(st) = &inv.offhand_stack {
                    hovered_tooltip = Some((st.clone(), inv.offhand_durability));
                }
            }
            maybe_push_slot_hover(
                top_out,
                cursor_ndc,
                off_x0 + px,
                off_y1 - slot_h + py,
                off_x0 + slot_w - px,
                off_y1 - py,
            );

            let _armor_names: [[&str; 4]; 5] = [
                [
                    "Leather Helmet",
                    "Leather Chestplate",
                    "Leather Leggings",
                    "Leather Boots",
                ],
                [
                    "Iron Helmet",
                    "Iron Chestplate",
                    "Iron Leggings",
                    "Iron Boots",
                ],
                [
                    "Golden Helmet",
                    "Golden Chestplate",
                    "Golden Leggings",
                    "Golden Boots",
                ],
                [
                    "Diamond Helmet",
                    "Diamond Chestplate",
                    "Diamond Leggings",
                    "Diamond Boots",
                ],
                [
                    "Helmet Slot",
                    "Chestplate Slot",
                    "Leggings Slot",
                    "Boots Slot",
                ],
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
                    Some(rc_assets::armor::ArmorTier::Leather | rc_assets::armor::ArmorTier::Turtle) => {
                        (inv.hud_sprites.equipped_armor[slot_idx], 0)
                    }
                    Some(
                        rc_assets::armor::ArmorTier::Iron
                        | rc_assets::armor::ArmorTier::Chainmail
                        | rc_assets::armor::ArmorTier::Copper,
                    ) => (inv.hud_sprites.equipped_armor[4 + slot_idx], 1),
                    Some(rc_assets::armor::ArmorTier::Gold) => {
                        (inv.hud_sprites.equipped_armor[8 + slot_idx], 2)
                    }
                    Some(rc_assets::armor::ArmorTier::Diamond | rc_assets::armor::ArmorTier::Netherite) => {
                        (inv.hud_sprites.equipped_armor[12 + slot_idx], 3)
                    }
                    None => (inv.hud_sprites.slot_armor[slot_idx], 4),
                };
                if let Some(tile) = official_tile {
                    push_tex_rect(
                        tex_out,
                        sx0 + px,
                        sy0 + py,
                        sx1 - px,
                        sy1 - py,
                        tile,
                        [1.0; 3],
                    );
                }
                if cursor_ndc.0 >= sx0 + px
                    && cursor_ndc.0 <= sx1 - px
                    && cursor_ndc.1 >= sy0 + py
                    && cursor_ndc.1 <= sy1 - py
                {
                    if let Some(st) = &inv.armor_stacks[slot_idx] {
                        hovered_tooltip = Some((st.clone(), None));
                    } else if tier_row < 4 {
                        hovered_slot_label = Some(_armor_names[tier_row][slot_idx]);
                    }
                }
                maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
            }

            let doll_x0 = gx(73.0);
            let doll_x1 = gx(122.0);
            let doll_y1 = gy(6.0);
            let doll_y0 = gy(49.0);
            push_mc_slot_18px(
                bg_out,
                doll_x0,
                doll_y0,
                doll_x1,
                doll_y1,
                gp,
                safe_aspect,
                false,
            );
            push_rect(
                bg_out,
                doll_x0 + px,
                doll_y0 + py,
                doll_x1 - px,
                doll_y1 - py,
                [0.0, 0.0, 0.0, 1.0],
            );
            // 3D Steve humanoid is rendered in hardware 3D Pass 2.5 inside `paperdoll_rect_ndc`.

            for row in 0..3 {
                for col in 0..9 {
                    let idx = row * 9 + col;
                    let sx0 = gx(8.0 + col as f32 * 18.0);
                    let sx1 = sx0 + slot_w;
                    let sy1 = gy(53.0 + row as f32 * 18.0);
                    let sy0 = sy1 - slot_h;
                    push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
                    let slot_hovered = cursor_ndc.0 >= sx0 + px
                        && cursor_ndc.0 <= sx1 - px
                        && cursor_ndc.1 >= sy0 + py
                        && cursor_ndc.1 <= sy1 - py;
                    if let Some(st) = &inv.storage[idx] {
                        let has_ench = st
                            .components
                            .as_ref()
                            .map(|c| c.has_glint())
                            .unwrap_or(false);
                        push_inventory_stack_icon(
                            tex_out,
                            sx0 + px,
                            sy0 + py,
                            sx1 - px,
                            sy1 - py,
                            inv,
                            st,
                            has_ench,
                        );
                        push_slot_decorations(
                            top_out,
                            sx0 + px,
                            sy0 + py,
                            sx1 - px,
                            sy1 - py,
                            px,
                            py,
                            safe_aspect,
                            inv,
                            st,
                            None,
                        );
                        if slot_hovered {
                            hovered_tooltip = Some((st.clone(), None));
                        }
                    }
                    maybe_push_slot_hover(
                        top_out,
                        cursor_ndc,
                        sx0 + px,
                        sy0 + py,
                        sx1 - px,
                        sy1 - py,
                    );
                    let storage_proto_slot = (9 + idx) as i16;
                    push_quick_craft_slot_preview(
                        tex_out,
                        top_out,
                        sx0 + px,
                        sy0 + py,
                        sx1 - px,
                        sy1 - py,
                        px,
                        py,
                        safe_aspect,
                        inv,
                        storage_proto_slot,
                        inv.storage[idx].as_ref(),
                    );
                    hitboxes.push(UiHitbox {
                        x0: sx0,
                        y0: sy0,
                        x1: sx1,
                        y1: sy1,
                        action: UiAction::ClickStorageSlot(idx),
                    });
                }
            }
        } else {
            // Creative Category Catalog Tab (0..=11): Category Title + 5x9 Contiguous Item Grid + 6px Scrollbar
            let tab_titles = [
                "建筑方块",
                "染色方块",
                "自然方块",
                "功能方块",
                "红石方块",
                "已保存快捷栏",
                "搜索物品",
                "工具与实用物品",
                "战斗用品",
                "食物与饮品",
                "原材料",
                "刷怪蛋",
            ];
            let title = tab_titles
                .get(active_tab)
                .copied()
                .unwrap_or("创造模式物品栏");
            draw_text_fitted_left(
                top_out,
                title,
                gx(8.0),
                gy(10.0),
                150.0 * px,
                0.0052,
                safe_aspect,
                heading_col,
            );

            let cat_items: Vec<usize> = match active_tab {
                0 => inv
                    .catalog
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| {
                        d.category == rc_inventory::ItemCategory::Blocks
                            && !matches!(
                                d.id,
                                "torch"
                                    | "redstone_torch"
                                    | "redstone"
                                    | "lever"
                                    | "poppy"
                                    | "tall_grass"
                                    | "crafting_table"
                                    | "furnace"
                                    | "chest"
                                    | "red_bed"
                                    | "enchanting_table"
                            )
                    })
                    .map(|(i, _)| i)
                    .collect(),
                1..=3 => inv
                    .catalog
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| d.category == rc_inventory::ItemCategory::Blocks)
                    .map(|(i, _)| i)
                    .collect(),
                4 | 7 => inv
                    .catalog
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| d.category == rc_inventory::ItemCategory::Tools)
                    .map(|(i, _)| i)
                    .collect(),
                8 => inv
                    .catalog
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| {
                        d.category == rc_inventory::ItemCategory::Tools
                            || d.name.contains("Sword")
                            || d.name.contains("Bow")
                    })
                    .map(|(i, _)| i)
                    .collect(),
                9 => inv
                    .catalog
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| d.category == rc_inventory::ItemCategory::FoodAndPotions)
                    .map(|(i, _)| i)
                    .collect(),
                10 => inv
                    .catalog
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| d.category == rc_inventory::ItemCategory::Materials)
                    .map(|(i, _)| i)
                    .collect(),
                _ => (0..inv.catalog.len()).collect(),
            };

            let tab_entries = inv
                .hud_sprites
                .creative_tabs
                .get(active_tab)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let use_jar_tab = !tab_entries.is_empty();
            let total_items = if use_jar_tab {
                tab_entries.len()
            } else {
                cat_items.len()
            };
            let total_rows = total_items.div_ceil(9);
            let max_scroll_row = total_rows.saturating_sub(5);
            let scroll_row = inv.creative_scroll_row.min(max_scroll_row);
            for row in 0..5 {
                for col in 0..9 {
                    let idx = (scroll_row + row) * 9 + col;
                    let sx0 = gx(8.0 + col as f32 * 18.0);
                    let sx1 = sx0 + slot_w;
                    let sy1 = gy(17.0 + row as f32 * 18.0);
                    let sy0 = sy1 - slot_h;
                    if !has_official_creative {
                        push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
                    }
                    let slot_hovered = cursor_ndc.0 >= sx0 + px
                        && cursor_ndc.0 <= sx1 - px
                        && cursor_ndc.1 >= sy0 + py
                        && cursor_ndc.1 <= sy1 - py;
                    if use_jar_tab {
                        if let Some(&entry) = tab_entries.get(idx) {
                            match entry {
                                CreativeEntry::Block(faces) => {
                                    rc_hud::push_isometric_block_icon(
                                        tex_out,
                                        sx0 + px,
                                        sy0 + py,
                                        sx1 - px,
                                        sy1 - py,
                                        faces,
                                        0,
                                    );
                                }
                                CreativeEntry::Item(tile) => {
                                    push_tex_rect(
                                        tex_out,
                                        sx0 + px,
                                        sy0 + py,
                                        sx1 - px,
                                        sy1 - py,
                                        tile,
                                        [1.0; 3],
                                    );
                                }
                            }
                            let fallback_ci = cat_items
                                .get(idx % cat_items.len().max(1))
                                .copied()
                                .unwrap_or(0);
                            if slot_hovered {
                                hovered_tooltip =
                                    Some((rc_inventory::ItemStack::new(fallback_ci, 1), None));
                            }
                            hitboxes.push(UiHitbox {
                                x0: sx0,
                                y0: sy0,
                                x1: sx1,
                                y1: sy1,
                                action: UiAction::EquipCatalogItem(fallback_ci),
                            });
                        }
                    } else if let Some(&cat_idx) = cat_items.get(idx) {
                        push_inventory_item_icon(
                            tex_out,
                            sx0 + px,
                            sy0 + py,
                            sx1 - px,
                            sy1 - py,
                            inv,
                            cat_idx,
                            false,
                        );
                        if slot_hovered {
                            hovered_tooltip =
                                Some((rc_inventory::ItemStack::new(cat_idx, 1), None));
                        }
                        hitboxes.push(UiHitbox {
                            x0: sx0,
                            y0: sy0,
                            x1: sx1,
                            y1: sy1,
                            action: UiAction::EquipCatalogItem(cat_idx),
                        });
                    }
                    maybe_push_slot_hover(
                        top_out,
                        cursor_ndc,
                        sx0 + px,
                        sy0 + py,
                        sx1 - px,
                        sy1 - py,
                    );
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
                push_tiled_gui_sprite(
                    tex_out,
                    sb_x0,
                    sb_y1 - 15.0 * py,
                    sb_x1,
                    sb_y1,
                    spr,
                    [1.0; 3],
                );
            } else {
                push_mc_creative_scrollbar(
                    bg_out,
                    gx(175.0),
                    gy(107.0),
                    gy(17.0),
                    scroll_ratio,
                    gp,
                    safe_aspect,
                );
            }
        }

        // Bottom 1x9 Contiguous Zero-Gap Hotbar (`u=8..170, v=111..129`, 4px below main area)
        for col in 0..9 {
            let sx0 = gx(8.0 + col as f32 * 18.0);
            let sx1 = sx0 + slot_w;
            let sy1 = gy(111.0);
            let sy0 = sy1 - slot_h;
            if !has_official_creative {
                push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
            }
            if let Some(stack) = &inv.hotbar[col] {
                let has_ench = stack
                    .components
                    .as_ref()
                    .map(|c| c.has_glint())
                    .unwrap_or(false);
                push_inventory_stack_icon(
                    tex_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    inv,
                    stack,
                    has_ench,
                );
                push_slot_decorations(
                    top_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    px,
                    py,
                    safe_aspect,
                    inv,
                    stack,
                    inv.hotbar_durability[col],
                );
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
            let hovered = cursor_ndc.0 >= sx0 + px
                && cursor_ndc.0 <= sx1 - px
                && cursor_ndc.1 >= sy0 + py
                && cursor_ndc.1 <= sy1 - py;
            if hovered {
                if let Some(stack) = &inv.hotbar[col] {
                    hovered_tooltip = Some((stack.clone(), inv.hotbar_durability[col]));
                }
            }
            hitboxes.push(UiHitbox {
                x0: sx0,
                y0: sy0,
                x1: sx1,
                y1: sy1,
                action: UiAction::SelectHotbarSlot(col),
            });
        }

        // Destroy Item Slot (`u=172, v=111`) exists ONLY on Tab 12 (Survival Inventory) in official Vanilla!
        if active_tab == 12 {
            let del_x0 = gx(172.0);
            let del_y1 = gy(111.0);
            if !has_official_creative {
                push_mc_destroy_slot_18px(
                    bg_out,
                    top_out,
                    del_x0,
                    del_y1 - slot_h,
                    del_x0 + slot_w,
                    del_y1,
                    gp,
                    safe_aspect,
                );
            }
            maybe_push_slot_hover(
                top_out,
                cursor_ndc,
                del_x0 + px,
                del_y1 - slot_h + py,
                del_x0 + slot_w - px,
                del_y1 - py,
            );
            hitboxes.push(UiHitbox {
                x0: del_x0,
                y0: del_y1 - slot_h,
                x1: del_x0 + slot_w,
                y1: del_y1,
                action: UiAction::DestroyHeldItem,
            });
        }

        if inv.cursor_item.is_none() {
            if let Some((ref stack, dur_frac)) = hovered_tooltip {
                let comps =
                    inv.build_stack_display_components(stack, dur_frac, advanced_tooltips_f3h);
                draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
            } else if let Some(slot_title) = hovered_slot_label {
                let comps = rc_proto::item_components::ItemDisplayComponents {
                    item_name: Some(rc_proto::text_component::TextComponent::literal(slot_title)),
                    ..Default::default()
                };
                draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
            }
        }

        // Floating cursor_item is rendered on top of all highlights & counts in `ui_pass.rs`.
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

    let has_official_surv =
        is_java && inv.mode == GameMode::Survival && inv.hud_sprites.inv_panel_survival.is_some();
    if has_official_surv {
        if let Some(ref spr) = inv.hud_sprites.inv_panel_survival {
            push_tiled_gui_sprite(
                tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
            );
        }
    } else if is_java {
        push_mc_panel_9slice(
            bg_out,
            panel_x0,
            panel_y0,
            panel_x1,
            panel_y1,
            gp,
            safe_aspect,
        );
    } else {
        push_themed_panel(
            theme,
            bg_out,
            panel_x0,
            panel_y0,
            panel_x1,
            panel_y1,
            safe_aspect,
        );
    }

    let hovered_slot_label: Option<&'static str> = None;
    if inv.mode == GameMode::Survival {
        // 1. TOP-LEFT: 4 Contiguous Vertical Armor Slots at u=7, v=7,25,43,61 (0px gap!)
        let _armor_names: [[&str; 4]; 5] = [
            [
                "Leather Helmet",
                "Leather Chestplate",
                "Leather Leggings",
                "Leather Boots",
            ],
            [
                "Iron Helmet",
                "Iron Chestplate",
                "Iron Leggings",
                "Iron Boots",
            ],
            [
                "Golden Helmet",
                "Golden Chestplate",
                "Golden Leggings",
                "Golden Boots",
            ],
            [
                "Diamond Helmet",
                "Diamond Chestplate",
                "Diamond Leggings",
                "Diamond Boots",
            ],
            [
                "Helmet Slot",
                "Chestplate Slot",
                "Leggings Slot",
                "Boots Slot",
            ],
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
            let (official_tile, _tier_row) = match inv.armor_loadout.slots[row] {
                Some(rc_assets::armor::ArmorTier::Leather | rc_assets::armor::ArmorTier::Turtle) => {
                    (inv.hud_sprites.equipped_armor[row], 0)
                }
                Some(
                    rc_assets::armor::ArmorTier::Iron
                    | rc_assets::armor::ArmorTier::Chainmail
                    | rc_assets::armor::ArmorTier::Copper,
                ) => (inv.hud_sprites.equipped_armor[4 + row], 1),
                Some(rc_assets::armor::ArmorTier::Gold) => (inv.hud_sprites.equipped_armor[8 + row], 2),
                Some(rc_assets::armor::ArmorTier::Diamond | rc_assets::armor::ArmorTier::Netherite) => {
                    (inv.hud_sprites.equipped_armor[12 + row], 3)
                }
                None => (inv.hud_sprites.slot_armor[row], 4),
            };
            if let Some(tile) = official_tile {
                push_tex_rect(
                    tex_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    tile,
                    [1.0; 3],
                );
            }
            if let Some(st) = &inv.armor_stacks[row] {
                let has_ench = st
                    .components
                    .as_ref()
                    .map(|c| c.has_glint())
                    .unwrap_or(false);
                push_inventory_stack_icon(
                    tex_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    inv,
                    st,
                    has_ench,
                );
                push_slot_decorations(
                    top_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    px,
                    py,
                    safe_aspect,
                    inv,
                    st,
                    None,
                );
            }
            let armor_proto_slot = (5 + row) as i16;
            if inv.quick_craft.is_slot_highlighted(armor_proto_slot) {
                push_rect(
                    top_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    [0.75, 0.92, 1.0, 0.42],
                );
            }
            if cursor_ndc.0 >= sx0 + px
                && cursor_ndc.0 <= sx1 - px
                && cursor_ndc.1 >= sy0 + py
                && cursor_ndc.1 <= sy1 - py
            {
                if let Some(st) = &inv.armor_stacks[row] {
                    hovered_tooltip = Some((st.clone(), None));
                }
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
            hitboxes.push(UiHitbox {
                x0: sx0,
                y0: sy0,
                x1: sx1,
                y1: sy1,
                action: UiAction::ClickArmorSlot(row),
            });
        }

        // 2. BLACK-FRAMED 3D PLAYER PAPERDOLL BOX at u=25..77, v=7..79 (52x72 exact Vanilla!)
        let doll_x0 = gx(25.0);
        let doll_x1 = gx(77.0);
        let doll_y1 = gy(7.0);
        let doll_y0 = gy(79.0);
        if !has_official_surv {
            push_mc_slot_18px(
                bg_out,
                doll_x0,
                doll_y0,
                doll_x1,
                doll_y1,
                gp,
                safe_aspect,
                false,
            );
            push_rect(
                bg_out,
                doll_x0 + px,
                doll_y0 + py,
                doll_x1 - px,
                doll_y1 - py,
                [0.0, 0.0, 0.0, 0.99],
            );
        }
        // 3D Steve humanoid is rendered in hardware 3D Pass 2.5 inside `paperdoll_rect_ndc`.

        // 3. OFFHAND / SHIELD SLOT at u=76, v=61
        let off_x0 = gx(76.0);
        let off_x1 = off_x0 + slot_w;
        let off_y1 = gy(61.0);
        let off_y0 = off_y1 - slot_h;
        if !has_official_surv {
            if is_java {
                push_mc_slot_18px(
                    bg_out,
                    off_x0,
                    off_y0,
                    off_x1,
                    off_y1,
                    gp,
                    safe_aspect,
                    false,
                );
            } else {
                push_mc_slot(
                    bg_out,
                    off_x0,
                    off_y0,
                    off_x1,
                    off_y1,
                    safe_aspect,
                    false,
                    false,
                );
            }
        }
        if let Some(tile) = inv.hud_sprites.slot_shield {
            push_tex_rect(
                tex_out,
                off_x0 + px,
                off_y0 + py,
                off_x1 - px,
                off_y1 - py,
                tile,
                [1.0; 3],
            );
        }
        if let Some(st) = &inv.offhand_stack {
            let has_ench = st
                .components
                .as_ref()
                .map(|c| c.has_glint())
                .unwrap_or(false);
            push_inventory_stack_icon(
                tex_out,
                off_x0 + px,
                off_y0 + py,
                off_x1 - px,
                off_y1 - py,
                inv,
                st,
                has_ench,
            );
            push_slot_decorations(
                top_out,
                off_x0 + px,
                off_y0 + py,
                off_x1 - px,
                off_y1 - py,
                px,
                py,
                safe_aspect,
                inv,
                st,
                inv.offhand_durability,
            );
        }
        if inv.quick_craft.is_slot_highlighted(45) {
            push_rect(
                top_out,
                off_x0 + px,
                off_y0 + py,
                off_x1 - px,
                off_y1 - py,
                [0.75, 0.92, 1.0, 0.42],
            );
        }
        if cursor_ndc.0 >= off_x0 + px
            && cursor_ndc.0 <= off_x1 - px
            && cursor_ndc.1 >= off_y0 + py
            && cursor_ndc.1 <= off_y1 - py
        {
            if let Some(st) = &inv.offhand_stack {
                hovered_tooltip = Some((st.clone(), inv.offhand_durability));
            }
        }
        maybe_push_slot_hover(
            top_out,
            cursor_ndc,
            off_x0 + px,
            off_y0 + py,
            off_x1 - px,
            off_y1 - py,
        );
        hitboxes.push(UiHitbox {
            x0: off_x0,
            y0: off_y0,
            x1: off_x1,
            y1: off_y1,
            action: UiAction::ClickOffhandSlot,
        });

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
                let grid_idx = r * 2 + c;
                let proto_slot = 1 + grid_idx;
                let sx0 = gx(97.0 + c as f32 * 18.0);
                let sy1 = gy(17.0 + r as f32 * 18.0);
                let sy0 = sy1 - slot_h;
                let sx1 = sx0 + slot_w;
                if !has_official_surv {
                    if is_java {
                        push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
                    } else {
                        push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, false);
                    }
                }
                if let Some(stack) = &inv.craft_grid[grid_idx] {
                    let has_ench = stack
                        .components
                        .as_ref()
                        .map(|comp| comp.has_glint())
                        .unwrap_or(false);
                    push_inventory_stack_icon(
                        tex_out,
                        sx0 + px,
                        sy0 + py,
                        sx1 - px,
                        sy1 - py,
                        inv,
                        stack,
                        has_ench,
                    );
                    push_slot_decorations(
                        top_out,
                        sx0 + px,
                        sy0 + py,
                        sx1 - px,
                        sy1 - py,
                        px,
                        py,
                        safe_aspect,
                        inv,
                        stack,
                        None,
                    );
                }
                push_quick_craft_slot_preview(
                    tex_out,
                    top_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    px,
                    py,
                    safe_aspect,
                    inv,
                    proto_slot as i16,
                    inv.craft_grid[grid_idx].as_ref(),
                );
                if cursor_ndc.0 >= sx0 + px
                    && cursor_ndc.0 <= sx1 - px
                    && cursor_ndc.1 >= sy0 + py
                    && cursor_ndc.1 <= sy1 - py
                {
                    if let Some(st) = &inv.craft_grid[grid_idx] {
                        hovered_tooltip = Some((st.clone(), None));
                    }
                }
                maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
                hitboxes.push(UiHitbox {
                    x0: sx0,
                    y0: sy0,
                    x1: sx1,
                    y1: sy1,
                    action: UiAction::ContainerSlotClick(proto_slot),
                });
            }
        }

        let out_x0 = gx(153.0);
        let out_x1 = out_x0 + slot_w;
        let out_y1 = gy(27.0);
        let out_y0 = out_y1 - slot_h;
        if !has_official_surv {
            if is_java {
                push_mc_slot_18px(
                    bg_out,
                    out_x0,
                    out_y0,
                    out_x1,
                    out_y1,
                    gp,
                    safe_aspect,
                    false,
                );
            } else {
                push_mc_slot(
                    bg_out,
                    out_x0,
                    out_y0,
                    out_x1,
                    out_y1,
                    safe_aspect,
                    false,
                    false,
                );
            }
        }
        if let Some(stack) = &inv.craft_output {
            let has_ench = stack
                .components
                .as_ref()
                .map(|comp| comp.has_glint())
                .unwrap_or(false);
            push_inventory_stack_icon(
                tex_out,
                out_x0 + px,
                out_y0 + py,
                out_x1 - px,
                out_y1 - py,
                inv,
                stack,
                has_ench,
            );
            push_slot_decorations(
                top_out,
                out_x0 + px,
                out_y0 + py,
                out_x1 - px,
                out_y1 - py,
                px,
                py,
                safe_aspect,
                inv,
                stack,
                None,
            );
        }
        if cursor_ndc.0 >= out_x0 + px
            && cursor_ndc.0 <= out_x1 - px
            && cursor_ndc.1 >= out_y0 + py
            && cursor_ndc.1 <= out_y1 - py
        {
            if let Some(st) = &inv.craft_output {
                hovered_tooltip = Some((st.clone(), None));
            }
        }
        maybe_push_slot_hover(
            top_out,
            cursor_ndc,
            out_x0 + px,
            out_y0 + py,
            out_x1 - px,
            out_y1 - py,
        );
        hitboxes.push(UiHitbox {
            x0: out_x0,
            y0: out_y0,
            x1: out_x1,
            y1: out_y1,
            action: UiAction::ContainerSlotClick(0),
        });

        let rb_x0 = gx(104.0);
        let rb_y1 = gy(61.0);
        let rb_w = 20.0 * px;
        let rb_h = 18.0 * py;
        let rb_y0 = rb_y1 - rb_h;
        if let Some(ref spr) = inv.hud_sprites.recipe_book_button {
            push_tiled_gui_sprite(tex_out, rb_x0, rb_y0, rb_x0 + rb_w, rb_y1, spr, [1.0; 3]);
        }
        maybe_push_slot_hover(top_out, cursor_ndc, rb_x0, rb_y0, rb_x0 + rb_w, rb_y1);
        hitboxes.push(UiHitbox {
            x0: rb_x0,
            y0: rb_y0,
            x1: rb_x0 + rb_w,
            y1: rb_y1,
            action: UiAction::ToggleRecipeBook,
        });
    } else {
        // Bedrock Creative header
        draw_text_fitted_left(
            top_out,
            &format!(
                "{} ({})",
                i18n::t("container.inventory"),
                i18n::t("gameMode.creative")
            ),
            gx(7.0),
            gy(14.0),
            120.0 * px,
            0.0056,
            safe_aspect,
            heading_col,
        );
        let tab_keys = [
            "gui.all",
            "gui.blocks",
            "gui.tools",
            "gui.materials",
            "gui.food",
        ];
        let tab_w = 31.0 * px;
        let tab_gap = 1.75 * px;
        let tab_y1 = gy(28.0);
        let tab_y0 = gy(48.0);
        for (ti, key) in tab_keys.iter().enumerate() {
            let tx0 = gx(7.0) + ti as f32 * (tab_w + tab_gap);
            let tx1 = tx0 + tab_w;
            let active = inv.active_tab == ti;
            push_themed_button(
                theme,
                bg_out,
                top_out,
                &mut hitboxes,
                tx0,
                tab_y0,
                tx1,
                tab_y1,
                &i18n::t(key),
                if active {
                    ButtonStyle::Primary
                } else {
                    ButtonStyle::Normal
                },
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
                push_rect(
                    top_out,
                    sx0 + px,
                    sy1 - 2.0 * py,
                    sx1 - px,
                    sy1 - py,
                    [1.0, 1.0, 0.25, 0.90],
                );
                push_rect(
                    top_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy0 + 2.0 * py,
                    [1.0, 1.0, 0.25, 0.90],
                );
                push_rect(
                    top_out,
                    sx0 + px,
                    sy0 + py,
                    sx0 + 2.0 * px,
                    sy1 - py,
                    [1.0, 1.0, 0.25, 0.90],
                );
                push_rect(
                    top_out,
                    sx1 - 2.0 * px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    [1.0, 1.0, 0.25, 0.90],
                );
            }

            let slot_hovered = cursor_ndc.0 >= sx0 + px
                && cursor_ndc.0 <= sx1 - px
                && cursor_ndc.1 >= sy0 + py
                && cursor_ndc.1 <= sy1 - py;
            if inv.mode == GameMode::Survival {
                if let Some(st) = &inv.storage[idx] {
                    let has_ench = st
                        .components
                        .as_ref()
                        .map(|c| c.has_glint())
                        .unwrap_or(false);
                    push_inventory_stack_icon(
                        tex_out,
                        sx0 + px,
                        sy0 + py,
                        sx1 - px,
                        sy1 - py,
                        inv,
                        st,
                        has_ench,
                    );
                    push_slot_decorations(
                        top_out,
                        sx0 + px,
                        sy0 + py,
                        sx1 - px,
                        sy1 - py,
                        px,
                        py,
                        safe_aspect,
                        inv,
                        st,
                        None,
                    );
                    if slot_hovered {
                        hovered_tooltip = Some((st.clone(), None));
                    }
                }
                push_quick_craft_slot_preview(
                    tex_out,
                    top_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    px,
                    py,
                    safe_aspect,
                    inv,
                    (9 + idx) as i16,
                    inv.storage[idx].as_ref(),
                );
                hitboxes.push(UiHitbox {
                    x0: sx0,
                    y0: sy0,
                    x1: sx1,
                    y1: sy1,
                    action: UiAction::ClickStorageSlot(idx),
                });
            } else if let Some(&cat_idx) = items.get(idx) {
                push_inventory_item_icon(
                    tex_out,
                    sx0 + px,
                    sy0 + py,
                    sx1 - px,
                    sy1 - py,
                    inv,
                    cat_idx,
                    false,
                );
                if slot_hovered {
                    hovered_tooltip = Some((rc_inventory::ItemStack::new(cat_idx, 1), None));
                }
                hitboxes.push(UiHitbox {
                    x0: sx0,
                    y0: sy0,
                    x1: sx1,
                    y1: sy1,
                    action: UiAction::EquipCatalogItem(cat_idx),
                });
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
        // Vanilla inventory never draws a yellow border on the held hotbar slot.
        let hl = inv.focused_slot == Some(col);
        if !has_official_surv {
            if is_java {
                push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, hl);
            } else {
                push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, hl);
            }
        }

        if let Some(stack) = &inv.hotbar[col] {
            let def = &inv.catalog[stack.catalog_idx];
            let has_ench = stack
                .components
                .as_ref()
                .map(|c| c.has_glint())
                .unwrap_or(false)
                || (def.is_tool_shape
                    && (inv.armor_loadout.sharpness > 0
                        || inv.armor_loadout.efficiency > 0
                        || inv.armor_loadout.power > 0
                        || inv.armor_loadout.unbreaking > 0));
            push_inventory_stack_icon(
                tex_out,
                sx0 + px,
                sy0 + py,
                sx1 - px,
                sy1 - py,
                inv,
                stack,
                has_ench,
            );
            push_slot_decorations(
                top_out,
                sx0 + px,
                sy0 + py,
                sx1 - px,
                sy1 - py,
                px,
                py,
                safe_aspect,
                inv,
                stack,
                inv.hotbar_durability[col],
            );
        }
        if cursor_ndc.0 >= sx0 + px
            && cursor_ndc.0 <= sx1 - px
            && cursor_ndc.1 >= sy0 + py
            && cursor_ndc.1 <= sy1 - py
        {
            if let Some(stack) = &inv.hotbar[col] {
                hovered_tooltip = Some((stack.clone(), inv.hotbar_durability[col]));
            }
        }
        let hb_proto_slot = (36 + col) as i16;
        push_quick_craft_slot_preview(
            tex_out,
            top_out,
            sx0 + px,
            sy0 + py,
            sx1 - px,
            sy1 - py,
            px,
            py,
            safe_aspect,
            inv,
            hb_proto_slot,
            inv.hotbar[col].as_ref(),
        );
        maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
        hitboxes.push(UiHitbox {
            x0: sx0,
            y0: sy0,
            x1: sx1,
            y1: sy1,
            action: UiAction::SelectHotbarSlot(col),
        });
    }

    if inv.cursor_item.is_none() {
        if let Some((ref stack, dur_frac)) = hovered_tooltip {
            let comps = inv.build_stack_display_components(stack, dur_frac, advanced_tooltips_f3h);
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        } else if let Some(slot_title) = hovered_slot_label {
            let comps = rc_proto::item_components::ItemDisplayComponents {
                item_name: Some(rc_proto::text_component::TextComponent::literal(slot_title)),
                ..Default::default()
            };
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        }
    }

    // Floating cursor_item is rendered on top of all highlights & counts in `ui_pass.rs`.
    hitboxes
}

/// Render Vanilla live Quick Craft (`mode=5`) drag-split preview inside a 16x16 slot:
/// draws a soft highlight, renders the preview item icon in empty slots, and displays the
/// resulting stack count (or `+add` delta if the slot already contains a matching stack).
#[allow(clippy::too_many_arguments)]
pub fn push_quick_craft_slot_preview(
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    px: f32,
    py: f32,
    safe_aspect: f32,
    inv: &PlayerInventory,
    proto_slot: i16,
    existing: Option<&rc_inventory::ItemStack>,
) {
    if !inv.quick_craft.is_slot_highlighted(proto_slot) {
        return;
    }
    push_rect(top_out, x0, y0, x1, y1, [0.85, 0.92, 1.0, 0.32]);
    let Some(cur) = &inv.cursor_item else {
        return;
    };
    let add = inv.quick_craft.preview_add_for_slot(proto_slot, cur.count);
    if add == 0 {
        return;
    }
    if existing.is_none() {
        push_inventory_stack_icon(tex_out, x0, y0, x1, y1, inv, cur, false);
        if add > 1 {
            let txt = format!("{add}");
            draw_text_right(
                top_out,
                &txt,
                x1 - 0.5 * px + 0.6 * px,
                y0 + 1.4 * py,
                0.0036,
                safe_aspect,
                [0.18, 0.18, 0.18, 0.95],
            );
            draw_text_right(
                top_out,
                &txt,
                x1 - 0.5 * px,
                y0 + 2.0 * py,
                0.0036,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    } else {
        draw_text_right(
            top_out,
            &format!("+{add}"),
            x1 - 0.5 * px,
            y1 - 4.5 * py,
            0.0036,
            safe_aspect,
            [1.0, 1.0, 0.55, 1.0],
        );
    }
}

/// Returns the exact inner NDC rectangle `(x0, y0, x1, y1)` of the Inventory 3D player paperdoll box,
/// or `None` when the current Inventory view has no paperdoll (e.g. Creative item catalog tabs 0..11).
pub fn paperdoll_rect_ndc(inv: &PlayerInventory, aspect: f32) -> Option<(f32, f32, f32, f32)> {
    let safe_aspect = aspect.max(0.5);
    let gp = vanilla_gui_px();
    let px = gp / safe_aspect;
    let py = gp;
    if inv.mode == GameMode::Creative {
        if inv.active_tab != 12 {
            return None;
        }
        let panel_w = 195.0 * px;
        let panel_h = 136.0 * py;
        let panel_x0 = -panel_w * 0.5;
        let panel_y1 = panel_h * 0.5 + 14.0 * py;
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

/// W64: Draw Vanilla slot overlays inside a 16×16 GUI-pixel slot (`sx0..sx1`, `sy0..sy1`):
/// 1. Exact HSV durability bar (`13×2` black backdrop + `1px` HSV smooth green→yellow→red fill)
/// 2. Translucent white item cooldown sweep curtain (`SetCooldown` `0x17`)
/// 3. Bottom-right shadowed stack count number
pub fn push_slot_decorations(
    top_out: &mut Vec<HudVertex>,
    sx0: f32,
    sy0: f32,
    sx1: f32,
    sy1: f32,
    px: f32,
    py: f32,
    safe_aspect: f32,
    inv: &PlayerInventory,
    stack: &rc_inventory::ItemStack,
    fallback_durability: Option<f32>,
) {
    // 1. Item Cooldown white sweep curtain (top-down receding as remaining fraction approaches 0)
    if let Some(def) = inv.catalog.get(stack.catalog_idx) {
        if let Some(cd_frac) = inv.item_cooldown_fraction(def.id) {
            let sweep_h = (sy1 - sy0) * cd_frac;
            if sweep_h > 0.0005 {
                push_rect(top_out, sx0, sy0, sx1, sy0 + sweep_h, [1.0, 1.0, 1.0, 0.48]);
            }
        }
    }

    // 2. Exact Vanilla HSV durability bar (`durability_bar_color`)
    let dur_info = stack.durability_bar().or_else(|| {
        let f = fallback_durability?.clamp(0.0, 1.0);
        if f >= 0.999 {
            return None;
        }
        let dmg = ((1.0 - f) * 1000.0).round() as i32;
        rc_proto::item_components::durability_bar_color(dmg.max(1), 1000)
    });
    if let Some((rem, rgb)) = dur_info {
        let bx0 = sx0 + 2.0 * px;
        let bx1 = (sx0 + 15.0 * px).min(sx1 - px);
        let by0 = sy0 + 1.0 * py;
        let by1 = by0 + 2.0 * py;
        push_rect(top_out, bx0, by0, bx1, by1, [0.0, 0.0, 0.0, 1.0]);
        let fill_w = (bx1 - bx0) * rem.clamp(0.0, 1.0);
        if fill_w > 0.0002 {
            let col = [
                rgb[0] as f32 / 255.0,
                rgb[1] as f32 / 255.0,
                rgb[2] as f32 / 255.0,
                1.0,
            ];
            push_rect(top_out, bx0, by0 + py, bx0 + fill_w, by1, col);
        }
    }

    // 3. Bottom-right shadowed stack count
    if stack.count > 1 {
        let txt = format!("{}", stack.count);
        draw_text_right(
            top_out,
            &txt,
            sx1 - 0.8 * px,
            sy0 + 2.6 * py,
            0.0044,
            safe_aspect,
            [0.12, 0.12, 0.12, 0.98],
        );
        draw_text_right(
            top_out,
            &txt,
            sx1 - 1.5 * px,
            sy0 + 3.3 * py,
            0.0044,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
    }
}

/// W64: Render a full Vanilla 26.4.1 Item Hover Tooltip via `build_item_tooltip` -> `RenderedTooltip`:
/// - Authentic `#100010F0` deep purple-black backdrop + `#5000FF50` (top) -> `#28007F50` (bottom)
///   double-pixel rounded-corner frame, automatically clamped to screen right/bottom bounds;
/// - GPU Glyph Atlas rich-text rendering (`#RRGGBB`, italic `custom_name`, bold, underline, strikethrough);
/// - Visual miniature item icon grid preview inside the tooltip for populated Shulker Boxes & Bundles.
pub fn draw_rich_item_tooltip(
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    cursor_ndc: (f32, f32),
    inv: &PlayerInventory,
    comps: &rc_proto::item_components::ItemDisplayComponents,
    aspect: f32,
) {
    let safe_aspect = aspect.max(0.5);
    let px = vanilla_gui_px() / safe_aspect;
    let py = vanilla_gui_px();

    let rendered = rc_proto::item_components::build_item_tooltip(comps, &rc_config::i18n::try_t);
    if rendered.lines.is_empty() && comps.container.is_empty() {
        return;
    }

    let font_scale = 0.0044_f32;
    // P1-F8-03: Cap tooltip text width to 1.50 NDC and wrap long Lore/description lines
    // on word or CJK character boundaries while preserving StyledTextSpan formatting.
    let max_allowed_text_w = 1.50_f32;
    let wrapped_lines = wrap_tooltip_styled_lines(&rendered.lines, max_allowed_text_w, font_scale, safe_aspect);
    let rendered_lines = &wrapped_lines;

    let line_h = 10.0 * py;
    let title_gap = if rendered_lines.len() > 1 {
        2.0 * py
    } else {
        0.0
    };

    let mut max_text_w = 0.0_f32;
    for line in rendered_lines {
        let w = crate::font::styled_spans_width(line, font_scale, safe_aspect);
        if w > max_text_w {
            max_text_w = w;
        }
    }

    // F25 (v105): Visual miniature item icon grid & weighted capacity bar for Bundles / Shulker Boxes
    let bundle_preview = inv.build_bundle_tooltip_preview(comps);
    let is_bundle = bundle_preview.is_some();
    let has_container = !comps.container.is_empty();
    let shown_items = bundle_preview
        .as_ref()
        .map_or_else(|| comps.container.len().min(12), |b| b.entries.len());
    let has_icon_grid = shown_items > 0;
    let grid_cols = if has_icon_grid {
        shown_items.clamp(1, 4)
    } else {
        0
    };
    let grid_rows = if has_icon_grid {
        shown_items.div_ceil(4)
    } else {
        0
    };
    let mini_slot = 18.0_f32;
    let grid_w = if has_icon_grid {
        (grid_cols as f32 * mini_slot + 2.0) * px
    } else {
        0.0
    };
    let grid_h = if has_icon_grid {
        let extra_more = if bundle_preview
            .as_ref()
            .map_or(comps.container.len() > 12, |b| b.overflow_count > 0)
        {
            10.0 * py
        } else {
            0.0
        };
        let extra_bundle_bar = if is_bundle { 12.0 * py } else { 0.0 };
        4.0 * py + grid_rows as f32 * mini_slot * py + extra_more + extra_bundle_bar
    } else if is_bundle {
        14.0 * py
    } else {
        0.0
    };

    let pad_x = 4.0 * px;
    let pad_y = 4.0 * py;
    let inner_w = max_text_w
        .max(grid_w)
        .max(if is_bundle { 76.0 * px } else { 32.0 * px });
    let text_h = rendered_lines.len() as f32 * line_h + title_gap;
    let inner_h = text_h + grid_h;
    let box_w = inner_w + pad_x * 2.0;
    let box_h = inner_h + pad_y * 2.0;

    // Automatic screen-edge clamping (avoid clipping right & bottom edges)
    let mut x0 = cursor_ndc.0 + 12.0 * px;
    if x0 + box_w + px > 0.98 {
        x0 = (cursor_ndc.0 - 12.0 * px - box_w).max(-0.98);
    }
    let mut y1 = cursor_ndc.1 + 12.0 * py;
    if y1 + py > 0.98 {
        y1 = 0.98 - py;
    }
    if y1 - box_h - py < -0.98 {
        y1 = (-0.98 + box_h + py).min(0.98 - py);
    }
    let x1 = x0 + box_w;
    let y0 = y1 - box_h;

    // Authentic Vanilla `#100010F0` backdrop with 1px rounded-corner outer extension
    let bg_col = [
        0x10 as f32 / 255.0,
        0.0,
        0x10 as f32 / 255.0,
        0xF0 as f32 / 255.0,
    ];
    // Top & bottom 1px outer extensions (rounded corners omit the 4 corner pixels)
    push_rect(top_out, x0, y1, x1, y1 + py, bg_col);
    push_rect(top_out, x0, y0 - py, x1, y0, bg_col);
    push_rect(top_out, x0 - px, y0, x0, y1, bg_col);
    push_rect(top_out, x1, y0, x1 + px, y1, bg_col);

    // Mini-grid area coordinates (if present)
    let grid_top_y = y1 - pad_y - text_h - 3.0 * py;
    let grid_bot_y = grid_top_y - grid_rows as f32 * mini_slot * py;
    let grid_left_x = x0 + pad_x;
    let grid_right_x = grid_left_x + grid_cols as f32 * mini_slot * px;

    if has_icon_grid {
        // Leave mini-icon grid area open in `top_out` so `tex_out` item icons render cleanly on top
        // of the occluded dark tooltip well without being covered by `top_out` backdrop.
        push_rect(top_out, x0, grid_top_y, x1, y1, bg_col);
        push_rect(top_out, x0, y0, x1, grid_bot_y, bg_col);
        push_rect(top_out, x0, grid_bot_y, grid_left_x, grid_top_y, bg_col);
        push_rect(top_out, grid_right_x, grid_bot_y, x1, grid_top_y, bg_col);

        // Occlude any underlying inventory icons in `tex_out` right behind the mini-grid
        if let Some(spr) = inv
            .hud_sprites
            .tooltip_bg
            .as_ref()
            .or(inv.hud_sprites.popup_bg.as_ref())
        {
            push_tiled_gui_sprite(
                tex_out,
                grid_left_x,
                grid_bot_y,
                grid_right_x,
                grid_top_y,
                spr,
                [0.10, 0.04, 0.14],
            );
        }

        let selected_bundle_idx = bundle_preview.as_ref().and_then(|b| b.selected_idx);

        // Render miniature 3D/2D item icons + slot wells & counts (with selected bundle item highlight)
        let iter_items: &[(String, u8)] = if has_container {
            &comps.container
        } else {
            &inv.bundle_contents.items
        };
        for (idx, (item_id, cnt)) in iter_items.iter().take(12).enumerate() {
            let r = idx / 4;
            let c = idx % 4;
            let mx0 = grid_left_x + c as f32 * mini_slot * px;
            let my1 = grid_top_y - r as f32 * mini_slot * py;
            let mx1 = mx0 + mini_slot * px;
            let my0 = my1 - mini_slot * py;
            let is_selected = selected_bundle_idx == Some(idx);
            let slot_b = if is_selected {
                [1.0, 0.88, 0.30, 0.98]
            } else {
                [0.28, 0.16, 0.42, 0.85]
            };
            push_rect(top_out, mx0, my1 - py, mx1, my1, slot_b);
            push_rect(top_out, mx0, my0, mx1, my0 + py, slot_b);
            push_rect(top_out, mx0, my0, mx0 + px, my1, slot_b);
            push_rect(top_out, mx1 - px, my0, mx1, my1, slot_b);

            if let Some(cat_idx) = inv.resolve_catalog_idx(item_id) {
                push_inventory_item_icon(
                    tex_out,
                    mx0 + px,
                    my0 + py,
                    mx1 - px,
                    my1 - py,
                    inv,
                    cat_idx,
                    false,
                );
            }
            if *cnt > 1 {
                let txt = format!("{cnt}");
                draw_text_right(
                    top_out,
                    &txt,
                    mx1 - 1.2 * px,
                    my0 + 2.6 * py,
                    0.0036,
                    safe_aspect,
                    [0.10, 0.10, 0.10, 0.98],
                );
                draw_text_right(
                    top_out,
                    &txt,
                    mx1 - 1.8 * px,
                    my0 + 3.2 * py,
                    0.0036,
                    safe_aspect,
                    [1.0, 1.0, 1.0, 1.0],
                );
            }
        }

        let mut cur_sub_y = grid_bot_y - 2.0 * py;
        let overflow = bundle_preview.as_ref().map_or_else(
            || comps.container.len().saturating_sub(12),
            |b| b.overflow_count,
        );
        if overflow > 0 {
            let more_txt = format!("and {overflow} more...");
            crate::font::draw_text_left(
                top_out,
                &more_txt,
                x0 + pad_x,
                cur_sub_y - 4.0 * py,
                0.0038,
                safe_aspect,
                [0.67, 0.67, 0.67, 1.0],
            );
            cur_sub_y -= 10.0 * py;
        }
        if let Some(ref bp) = bundle_preview {
            let bar_x0 = x0 + pad_x;
            let bar_x1 = x1 - pad_x;
            let bar_y1 = cur_sub_y - 1.0 * py;
            let bar_y0 = bar_y1 - 8.0 * py;
            push_rect(
                top_out,
                bar_x0,
                bar_y0,
                bar_x1,
                bar_y1,
                [0.14, 0.14, 0.18, 0.96],
            );
            let fill_col = if bp.is_full {
                [0.85, 0.22, 0.18, 1.0]
            } else {
                [0.28, 0.54, 0.96, 1.0]
            };
            push_rect(
                top_out,
                bar_x0,
                bar_y0,
                bar_x0 + (bar_x1 - bar_x0) * bp.fill_ratio,
                bar_y1,
                fill_col,
            );
            let lbl = bp.capacity_label();
            crate::font::draw_text_centered(
                top_out,
                &lbl,
                (bar_x0 + bar_x1) * 0.5,
                (bar_y0 + bar_y1) * 0.5,
                0.0036,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
        }
    } else {
        push_rect(top_out, x0, y0, x1, y1, bg_col);
        if let Some(ref bp) = bundle_preview {
            let bar_x0 = x0 + pad_x;
            let bar_x1 = x1 - pad_x;
            let bar_y1 = grid_top_y - 1.0 * py;
            let bar_y0 = bar_y1 - 8.0 * py;
            push_rect(
                top_out,
                bar_x0,
                bar_y0,
                bar_x1,
                bar_y1,
                [0.14, 0.14, 0.18, 0.96],
            );
            let lbl = bp.capacity_label();
            crate::font::draw_text_centered(
                top_out,
                &lbl,
                (bar_x0 + bar_x1) * 0.5,
                (bar_y0 + bar_y1) * 0.5,
                0.0036,
                safe_aspect,
                [0.82, 0.82, 0.86, 1.0],
            );
        }
    }

    // Authentic Vanilla gradient purple double-pixel inner border:
    // Top `#5000FF50` -> Bottom `#28007F50` (composited over `#100010F0` with crisp readability)
    let border_top = [0x50 as f32 / 255.0, 0.0, 1.0, 0.68];
    let border_bot = [0x28 as f32 / 255.0, 0.0, 0x7F as f32 / 255.0, 0.68];
    push_rect(top_out, x0, y1 - py, x1, y1, border_top);
    push_rect(top_out, x0, y0, x1, y0 + py, border_bot);
    let steps = 8usize;
    let span_y = (y1 - py) - (y0 + py);
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let tm = (t0 + t1) * 0.5;
        let col = [
            border_top[0] * (1.0 - tm) + border_bot[0] * tm,
            0.0,
            border_top[2] * (1.0 - tm) + border_bot[2] * tm,
            border_top[3],
        ];
        let sy_hi = (y1 - py) - span_y * t0;
        let sy_lo = (y1 - py) - span_y * t1;
        push_rect(top_out, x0, sy_lo, x0 + px, sy_hi, col);
        push_rect(top_out, x1 - px, sy_lo, x1, sy_hi, col);
    }

    // Styled rich-text lines via W61 GPU Glyph Atlas
    let mut cur_y = y1 - pad_y - 4.5 * py;
    for (idx, line) in rendered_lines.iter().enumerate() {
        crate::font::draw_styled_spans(
            top_out,
            line,
            x0 + pad_x,
            cur_y,
            font_scale,
            safe_aspect,
            1.0,
        );
        cur_y -= line_h;
        if idx == 0 {
            cur_y -= title_gap;
        }
    }
}

/// N45 (v214): Find the nearest UI hitbox in the requested D-Pad direction `(dx, dy)` in NDC space.
/// Uses a directional cone filter (`dot > 0.15`) and penalizes perpendicular offset (`dist + 2.2 * perp`)
/// so D-Pad navigation snaps cleanly across inventory grids and menu buttons.
pub fn find_magnetic_hitbox(
    hitboxes: &[UiHitbox],
    cur_ndc: (f32, f32),
    dir: (f32, f32),
) -> Option<usize> {
    if hitboxes.is_empty() {
        return None;
    }
    let dlen = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
    if dlen < 1e-4 {
        return Some(0);
    }
    let dx = dir.0 / dlen;
    let dy = dir.1 / dlen;

    let mut best_idx: Option<usize> = None;
    let mut best_score = f32::INFINITY;
    let mut nearest_any: Option<(usize, f32)> = None;

    for (i, hb) in hitboxes.iter().enumerate() {
        let cx = 0.5 * (hb.x0 + hb.x1);
        let cy = 0.5 * (hb.y0 + hb.y1);
        let vx = cx - cur_ndc.0;
        let vy = cy - cur_ndc.1;
        let dist_sq = vx * vx + vy * vy;
        if nearest_any.is_none_or(|(_, d)| dist_sq < d) {
            nearest_any = Some((i, dist_sq));
        }
        let dist = dist_sq.sqrt();
        if dist < 1e-3 {
            continue;
        }
        let forward = vx * dx + vy * dy;
        let cos_angle = forward / dist;
        if cos_angle <= 0.15 {
            continue;
        }
        let perp = (vx * dy - vy * dx).abs();
        let score = forward + perp * 2.2;
        if score < best_score {
            best_score = score;
            best_idx = Some(i);
        }
    }

    best_idx.or_else(|| nearest_any.map(|(i, _)| i))
}

/// P1-F8-03: Wrap styled tooltip lines so no line exceeds `max_w` NDC width,
/// splitting on whitespace or CJK/character boundaries while preserving span color & style.
pub fn wrap_tooltip_styled_lines(
    lines: &[Vec<rc_proto::text_component::StyledTextSpan>],
    max_w: f32,
    font_scale: f32,
    safe_aspect: f32,
) -> Vec<Vec<rc_proto::text_component::StyledTextSpan>> {
    crate::font::wrap_styled_spans_lines(lines, max_w, font_scale, safe_aspect)
}

#[cfg(test)]
mod p1_f8_03_tooltip_wrap_tests {
    use super::*;

    #[test]
    fn long_lore_line_wraps_within_max_ndc_width() {
        let span = rc_proto::text_component::StyledTextSpan::from_resolved(
            "这是一段非常非常长的中文物品描述文本加上一些 English Lore Words 用于验证 Tooltip 不会超出屏幕右侧边界并保持自动折行效果".to_string(),
            &rc_proto::text_component::TextStyle::default(),
        );
        let wrapped = wrap_tooltip_styled_lines(&[vec![span]], 0.80, 0.004, 16.0 / 9.0);
        assert!(wrapped.len() >= 2, "long lore should wrap into multiple lines");
        for line in &wrapped {
            let w = crate::font::styled_spans_width(line, 0.004, 16.0 / 9.0);
            assert!(w <= 0.85, "wrapped line width {w} exceeded max");
        }
    }

    #[test]
    fn multi_span_bold_tooltip_preserves_style_and_fits_max_width() {
        let bold_style = rc_proto::text_component::TextStyle {
            bold: Some(true),
            ..Default::default()
        };
        let s1 = rc_proto::text_component::StyledTextSpan::from_resolved(
            "[史诗附魔] ".to_string(),
            &bold_style,
        );
        let s2 = rc_proto::text_component::StyledTextSpan::from_resolved(
            "这是一段跨多个样式片段的长提示文本 with Bold Prefix and Mixed English Words to verify single-lock wrapping".to_string(),
            &rc_proto::text_component::TextStyle::default(),
        );
        let wrapped = wrap_tooltip_styled_lines(&[vec![s1, s2]], 0.72, 0.004, 16.0 / 9.0);
        assert!(wrapped.len() >= 2);
        assert!(wrapped[0][0].bold, "first span bold style must be preserved");
        for line in &wrapped {
            let w = crate::font::styled_spans_width(line, 0.004, 16.0 / 9.0);
            assert!(w <= 0.72 + 1e-4, "wrapped line width {w} exceeded 0.72");
        }
    }
}
