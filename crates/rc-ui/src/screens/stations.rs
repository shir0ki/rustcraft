use super::inventory::{
    draw_rich_item_tooltip, push_quick_craft_slot_preview, push_slot_decorations,
};
use super::{maybe_push_slot_hover, push_java_bevel_panel};
use rc_inventory::PlayerInventory;
use rc_hud::{
    HudTexVertex, HudVertex, push_inventory_stack_icon, push_tiled_gui_sprite,
    push_tiled_gui_sprite_clipped_x, push_tiled_gui_sprite_clipped_y,
    push_tiled_gui_sprite_clipped_y_top_down,
};
use crate::font::{draw_text_centered, draw_text_left, push_rect};
use crate::theme::{UiTheme, vanilla_gui_px};
use crate::{UiAction, UiHitbox};

/// F26 (v106): Render the Vanilla-style Recipe Book side panel (search bar, craftable-only filter toggle,
/// and 5x4 quick-fill recipe grid emitting `UiAction::PlaceServerRecipe` / `RecipeBookToggleCraftable`).
fn append_station_recipe_book_panel(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    inv: &PlayerInventory,
    panel_x0: f32,
    panel_y0: f32,
    panel_y1: f32,
    px: f32,
    py: f32,
    safe_aspect: f32,
    cursor_ndc: (f32, f32),
) {
    if !inv.recipe_book_panel.open {
        return;
    }
    let rb_w = 147.0 * px;
    let x1 = panel_x0 - 4.0 * px;
    let x0 = x1 - rb_w;
    let y0 = panel_y0;
    let y1 = panel_y1;
    push_java_bevel_panel(bg_out, x0, y0, x1, y1, safe_aspect);

    // Search input box (`u=25..106, v=13..27`)
    let sx0 = x0 + 24.0 * px;
    let sx1 = x0 + 106.0 * px;
    let sy1 = y1 - 12.0 * py;
    let sy0 = sy1 - 14.0 * py;
    let s_bg = if inv.recipe_book_panel.search_focused {
        [0.10, 0.14, 0.22, 0.96]
    } else {
        [0.08, 0.08, 0.10, 0.92]
    };
    push_rect(top_out, sx0, sy0, sx1, sy1, s_bg);
    let q_disp = if inv.recipe_book_panel.search_query.is_empty() {
        if inv.recipe_book_panel.search_focused {
            "_".to_owned()
        } else {
            "搜索配方...".to_owned()
        }
    } else if inv.recipe_book_panel.search_focused {
        format!("{}_", inv.recipe_book_panel.search_query)
    } else {
        inv.recipe_book_panel.search_query.clone()
    };
    draw_text_left(
        top_out,
        &q_disp,
        sx0 + 3.0 * px,
        (sy0 + sy1) * 0.5,
        0.0034,
        safe_aspect,
        [0.92, 0.92, 0.92, 1.0],
    );
    hitboxes.push(UiHitbox {
        x0: sx0,
        y0: sy0,
        x1: sx1,
        y1: sy1,
        action: UiAction::RecipeBookFocusSearch,
    });

    // Craftable-only filter toggle button (`u=110..136, v=12..28`)
    let fx0 = x0 + 110.0 * px;
    let fx1 = fx0 + 26.0 * px;
    let fy1 = y1 - 11.0 * py;
    let fy0 = fy1 - 16.0 * py;
    let f_col = if inv.recipe_book_panel.craftable_only {
        [0.22, 0.56, 0.26, 0.96]
    } else {
        [0.28, 0.28, 0.32, 0.92]
    };
    push_rect(top_out, fx0, fy0, fx1, fy1, f_col);
    draw_text_centered(
        top_out,
        if inv.recipe_book_panel.craftable_only {
            "可合"
        } else {
            "全部"
        },
        (fx0 + fx1) * 0.5,
        (fy0 + fy1) * 0.5,
        0.0032,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    maybe_push_slot_hover(top_out, cursor_ndc, fx0, fy0, fx1, fy1);
    hitboxes.push(UiHitbox {
        x0: fx0,
        y0: fy0,
        x1: fx1,
        y1: fy1,
        action: UiAction::RecipeBookToggleCraftable,
    });

    // Filtered 5x4 recipe quick-fill grid
    let filtered = inv.recipe_book_panel.filtered_recipe_indices(inv);
    for (slot_i, &recipe_idx) in filtered.iter().take(20).enumerate() {
        let col = slot_i % 5;
        let row = slot_i / 5;
        let gx0 = x0 + 11.0 * px + col as f32 * 25.0 * px;
        let gy1 = y1 - 33.0 * py - row as f32 * 25.0 * py;
        let gx1 = gx0 + 22.0 * px;
        let gy0 = gy1 - 22.0 * py;
        let can = inv.can_craft_idx(recipe_idx);
        let cell_bg = if can {
            [0.22, 0.32, 0.22, 0.88]
        } else {
            [0.34, 0.18, 0.18, 0.84]
        };
        push_rect(top_out, gx0, gy0, gx1, gy1, cell_bg);
        if let Some(cat_idx) = inv.recipe_output_catalog_idx(recipe_idx) {
            let preview_stack = rc_inventory::ItemStack::new(cat_idx, 1);
            push_inventory_stack_icon(
                tex_out,
                gx0 + 3.0 * px,
                gy0 + 3.0 * py,
                gx1 - 3.0 * px,
                gy1 - 3.0 * py,
                inv,
                &preview_stack,
                false,
            );
        }
        maybe_push_slot_hover(top_out, cursor_ndc, gx0, gy0, gx1, gy1);
        hitboxes.push(UiHitbox {
            x0: gx0,
            y0: gy0,
            x1: gx1,
            y1: gy1,
            action: UiAction::PlaceServerRecipe {
                recipe_id: recipe_idx as i32,
                craft_idx: Some(recipe_idx),
                make_all: false,
            },
        });
    }
}

fn draw_player_inventory_grid(
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    inv: &PlayerInventory,
    gx: impl Fn(f32) -> f32,
    gy: impl Fn(f32) -> f32,
    px: f32,
    py: f32,
    safe_aspect: f32,
    cursor_ndc: (f32, f32),
    on_slot_action: impl Fn(usize) -> UiAction,
    hovered_out: &mut Option<(rc_inventory::ItemStack, Option<f32>)>,
) {
    // 27 main storage slots (3 rows x 9 cols at u=8, v=84)
    for row in 0..3 {
        for col in 0..9 {
            let slot_idx = 9 + row * 9 + col;
            let sx0 = gx(8.0 + col as f32 * 18.0);
            let sy1 = gy(84.0 + row as f32 * 18.0);
            let sx1 = sx0 + 16.0 * px;
            let sy0 = sy1 - 16.0 * py;
            if let Some(st) = &inv.storage[row * 9 + col] {
                let has_ench = st.components.as_ref().is_some_and(|c| c.has_glint());
                push_inventory_stack_icon(tex_out, sx0, sy0, sx1, sy1, inv, st, has_ench);
                push_slot_decorations(
                    top_out,
                    sx0,
                    sy0,
                    sx1,
                    sy1,
                    px,
                    py,
                    safe_aspect,
                    inv,
                    st,
                    None,
                );
                if cursor_ndc.0 >= sx0
                    && cursor_ndc.0 <= sx1
                    && cursor_ndc.1 >= sy0
                    && cursor_ndc.1 <= sy1
                {
                    *hovered_out = Some((st.clone(), None));
                }
            }
            if let Some(ref c) = inv.active_container {
                let proto_slot = (c.container_slot_count() + row * 9 + col) as i16;
                push_quick_craft_slot_preview(
                    tex_out,
                    top_out,
                    sx0,
                    sy0,
                    sx1,
                    sy1,
                    px,
                    py,
                    safe_aspect,
                    inv,
                    proto_slot,
                    inv.storage[row * 9 + col].as_ref(),
                );
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
            hitboxes.push(UiHitbox {
                x0: sx0,
                y0: sy0,
                x1: sx1,
                y1: sy1,
                action: on_slot_action(slot_idx),
            });
        }
    }
    // 9 hotbar slots (u=8, v=142)
    for col in 0..9 {
        let sx0 = gx(8.0 + col as f32 * 18.0);
        let sy1 = gy(142.0);
        let sx1 = sx0 + 16.0 * px;
        let sy0 = sy1 - 16.0 * py;
        if let Some(st) = &inv.hotbar[col] {
            let has_ench = st.components.as_ref().is_some_and(|c| c.has_glint());
            push_inventory_stack_icon(tex_out, sx0, sy0, sx1, sy1, inv, st, has_ench);
            push_slot_decorations(
                top_out,
                sx0,
                sy0,
                sx1,
                sy1,
                px,
                py,
                safe_aspect,
                inv,
                st,
                inv.hotbar_durability[col],
            );
            if cursor_ndc.0 >= sx0
                && cursor_ndc.0 <= sx1
                && cursor_ndc.1 >= sy0
                && cursor_ndc.1 <= sy1
            {
                *hovered_out = Some((st.clone(), inv.hotbar_durability[col]));
            }
        }
        if let Some(ref c) = inv.active_container {
            let proto_slot = (c.container_slot_count() + 27 + col) as i16;
            push_quick_craft_slot_preview(
                tex_out,
                top_out,
                sx0,
                sy0,
                sx1,
                sy1,
                px,
                py,
                safe_aspect,
                inv,
                proto_slot,
                inv.hotbar[col].as_ref(),
            );
        }
        maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
        hitboxes.push(UiHitbox {
            x0: sx0,
            y0: sy0,
            x1: sx1,
            y1: sy1,
            action: on_slot_action(col),
        });
    }
}

/// Render a server-synced workstation container slot (`inv.protocol_slot_get(slot_idx)`) with
/// item icon, glint, durability/count decorations, hover highlight, tooltip capture, and
/// `UiAction::ContainerSlotClick(slot_idx)` hitbox.
#[allow(clippy::too_many_arguments)]
fn draw_remote_container_slot(
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    inv: &PlayerInventory,
    slot_idx: usize,
    sx0: f32,
    sy0: f32,
    sx1: f32,
    sy1: f32,
    px: f32,
    py: f32,
    safe_aspect: f32,
    cursor_ndc: (f32, f32),
    hovered: &mut Option<(rc_inventory::ItemStack, Option<f32>)>,
) {
    if let Some(st) = inv.protocol_slot_get(slot_idx as i16) {
        let has_glint = st.components.as_ref().is_some_and(|c| c.has_glint());
        push_inventory_stack_icon(tex_out, sx0, sy0, sx1, sy1, inv, st, has_glint);
        push_slot_decorations(
            top_out,
            sx0,
            sy0,
            sx1,
            sy1,
            px,
            py,
            safe_aspect,
            inv,
            st,
            None,
        );
        if cursor_ndc.0 >= sx0
            && cursor_ndc.0 <= sx1
            && cursor_ndc.1 >= sy0
            && cursor_ndc.1 <= sy1
        {
            *hovered = Some((st.clone(), None));
        }
    }
    push_quick_craft_slot_preview(
        tex_out,
        top_out,
        sx0,
        sy0,
        sx1,
        sy1,
        px,
        py,
        safe_aspect,
        inv,
        slot_idx as i16,
        inv.protocol_slot_get(slot_idx as i16),
    );
    maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
    hitboxes.push(UiHitbox {
        x0: sx0,
        y0: sy0,
        x1: sx1,
        y1: sy1,
        action: UiAction::ContainerSlotClick(slot_idx),
    });
}

/// Authentic 1:1 Vanilla 26.4.1 Crafting Table Screen (`textures/gui/container/crafting_table.png`, 176x166).
pub fn append_crafting_table_screen(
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
    let mut hitboxes = Vec::with_capacity(48);
    let _ = theme;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = vanilla_gui_px()
        .min(1.92 / 166.0)
        .min(1.92 * safe_aspect / 176.0);
    let px = gp / safe_aspect;
    let py = gp;
    let panel_w = 176.0 * px;
    let panel_h = 166.0 * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_x1 = panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let panel_y0 = panel_y1 - panel_h;
    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;

    if let Some(ref spr) = inv.hud_sprites.inv_panel_crafting_table {
        push_tiled_gui_sprite(
            tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
        );
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_left(
        top_out,
        "合成",
        gx(29.0),
        gy(10.0),
        0.0046,
        safe_aspect,
        hcol,
    );
    draw_text_left(
        top_out,
        "物品栏",
        gx(8.0),
        gy(76.0),
        0.0046,
        safe_aspect,
        hcol,
    );

    let mut hovered: Option<(rc_inventory::ItemStack, Option<f32>)> = None;

    // 3x3 crafting grid (`u=30, v=17`, Java protocol slots 1..=9)
    for row in 0..3 {
        for col in 0..3 {
            let slot_idx = 1 + row * 3 + col;
            let sx0 = gx(30.0 + col as f32 * 18.0);
            let sy1 = gy(17.0 + row as f32 * 18.0);
            draw_remote_container_slot(
                tex_out,
                top_out,
                &mut hitboxes,
                inv,
                slot_idx,
                sx0,
                sy1 - 16.0 * py,
                sx0 + 16.0 * px,
                sy1,
                px,
                py,
                safe_aspect,
                cursor_ndc,
                &mut hovered,
            );
        }
    }
    // Output slot (`u=124, v=35`, Java protocol slot 0)
    let ox0 = gx(124.0);
    let oy1 = gy(35.0);
    draw_remote_container_slot(
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        0,
        ox0,
        oy1 - 16.0 * py,
        ox0 + 16.0 * px,
        oy1,
        px,
        py,
        safe_aspect,
        cursor_ndc,
        &mut hovered,
    );

    // F26 (v106): Official Recipe Book toggle button (`u=5, v=35`, 20x18)
    let rb_x0 = gx(5.0);
    let rb_y1 = gy(35.0);
    let rb_x1 = rb_x0 + 20.0 * px;
    let rb_y0 = rb_y1 - 18.0 * py;
    if let Some(ref spr) = inv.hud_sprites.recipe_book_button {
        push_tiled_gui_sprite(tex_out, rb_x0, rb_y0, rb_x1, rb_y1, spr, [1.0; 3]);
    } else {
        push_rect(
            top_out,
            rb_x0,
            rb_y0,
            rb_x1,
            rb_y1,
            [0.24, 0.48, 0.24, 0.92],
        );
        draw_text_centered(
            top_out,
            "书",
            (rb_x0 + rb_x1) * 0.5,
            (rb_y0 + rb_y1) * 0.5,
            0.0038,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
    }
    maybe_push_slot_hover(top_out, cursor_ndc, rb_x0, rb_y0, rb_x1, rb_y1);
    hitboxes.push(UiHitbox {
        x0: rb_x0,
        y0: rb_y0,
        x1: rb_x1,
        y1: rb_y1,
        action: UiAction::ToggleRecipeBook,
    });
    append_station_recipe_book_panel(
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        panel_x0,
        panel_y0,
        panel_y1,
        px,
        py,
        safe_aspect,
        cursor_ndc,
    );

    draw_player_inventory_grid(
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        gx,
        gy,
        px,
        py,
        safe_aspect,
        cursor_ndc,
        |slot| {
            if slot < 9 {
                UiAction::SelectHotbarSlot(slot)
            } else {
                UiAction::ClickStorageSlot(slot - 9)
            }
        },
        &mut hovered,
    );
    if inv.cursor_item.is_none() {
        if let Some((ref st, dur)) = hovered {
            let comps = inv.build_stack_display_components(st, dur, advanced_tooltips_f3h);
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        }
    }

    hitboxes
}

/// Authentic 1:1 Vanilla 26.4.1 Furnace Smelting Screen (`textures/gui/container/furnace.png`, 176x166).
pub fn append_furnace_screen(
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
    let mut hitboxes = Vec::with_capacity(42);
    let _ = theme;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = vanilla_gui_px()
        .min(1.92 / 166.0)
        .min(1.92 * safe_aspect / 176.0);
    let px = gp / safe_aspect;
    let py = gp;
    let panel_w = 176.0 * px;
    let panel_h = 166.0 * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_x1 = panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let panel_y0 = panel_y1 - panel_h;
    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;

    if let Some(ref spr) = inv.hud_sprites.inv_panel_furnace {
        push_tiled_gui_sprite(
            tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
        );
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_centered(top_out, "熔炉", 0.0, gy(10.0), 0.0046, safe_aspect, hcol);
    draw_text_left(
        top_out,
        "物品栏",
        gx(8.0),
        gy(76.0),
        0.0046,
        safe_aspect,
        hcol,
    );

    let mut hovered: Option<(rc_inventory::ItemStack, Option<f32>)> = None;

    // Input slot (`u=56, v=17`) -> click loads held smeltable
    let in_x0 = gx(56.0);
    let in_y1 = gy(17.0);
    let in_x1 = in_x0 + 16.0 * px;
    let in_y0 = in_y1 - 16.0 * py;
    if let Some(st) = inv.furnace.input.as_ref() {
        push_inventory_stack_icon(tex_out, in_x0, in_y0, in_x1, in_y1, inv, st, false);
        push_slot_decorations(
            top_out,
            in_x0,
            in_y0,
            in_x1,
            in_y1,
            px,
            py,
            safe_aspect,
            inv,
            st,
            None,
        );
        if cursor_ndc.0 >= in_x0
            && cursor_ndc.0 <= in_x1
            && cursor_ndc.1 >= in_y0
            && cursor_ndc.1 <= in_y1
        {
            hovered = Some((st.clone(), None));
        }
    }
    maybe_push_slot_hover(top_out, cursor_ndc, in_x0, in_y0, in_x1, in_y1);
    hitboxes.push(UiHitbox {
        x0: in_x0,
        y0: in_y0,
        x1: in_x1,
        y1: in_y1,
        action: UiAction::FurnaceLoadInput,
    });

    // Official 14x14 lit flame progress (`u=56, v=36..50`, bottom-up UV clip without stretching)
    let burn_r = inv.furnace.burn_ratio().clamp(0.0, 1.0);
    if burn_r > 0.01 {
        if let Some(ref spr) = inv.hud_sprites.furnace_lit_progress {
            push_tiled_gui_sprite_clipped_y(
                tex_out,
                gx(56.0),
                gy(50.0),
                gx(70.0),
                gy(36.0),
                spr,
                burn_r,
                [1.0; 3],
            );
        }
    }

    // Fuel slot (`u=56, v=53`) -> click loads held fuel
    let fl_x0 = gx(56.0);
    let fl_y1 = gy(53.0);
    let fl_x1 = fl_x0 + 16.0 * px;
    let fl_y0 = fl_y1 - 16.0 * py;
    if let Some(st) = inv.furnace.fuel.as_ref() {
        push_inventory_stack_icon(tex_out, fl_x0, fl_y0, fl_x1, fl_y1, inv, st, false);
        push_slot_decorations(
            top_out,
            fl_x0,
            fl_y0,
            fl_x1,
            fl_y1,
            px,
            py,
            safe_aspect,
            inv,
            st,
            None,
        );
        if cursor_ndc.0 >= fl_x0
            && cursor_ndc.0 <= fl_x1
            && cursor_ndc.1 >= fl_y0
            && cursor_ndc.1 <= fl_y1
        {
            hovered = Some((st.clone(), None));
        }
    }
    maybe_push_slot_hover(top_out, cursor_ndc, fl_x0, fl_y0, fl_x1, fl_y1);
    hitboxes.push(UiHitbox {
        x0: fl_x0,
        y0: fl_y0,
        x1: fl_x1,
        y1: fl_y1,
        action: UiAction::FurnaceLoadFuel,
    });

    // Official 24x16 smelting arrow progress (`u=79..103, v=34..50`, left-to-right UV clip)
    let smelt_r = inv.furnace.smelt_ratio().clamp(0.0, 1.0);
    if smelt_r > 0.01 {
        if let Some(ref spr) = inv.hud_sprites.furnace_burn_progress {
            push_tiled_gui_sprite_clipped_x(
                tex_out,
                gx(79.0),
                gy(50.0),
                gx(103.0),
                gy(34.0),
                spr,
                smelt_r,
                [1.0; 3],
            );
        }
    }

    // Output slot (`u=116, v=35`) -> click takes smelted output
    let out_x0 = gx(116.0);
    let out_y1 = gy(35.0);
    let out_x1 = out_x0 + 16.0 * px;
    let out_y0 = out_y1 - 16.0 * py;
    if let Some(st) = inv.furnace.output.as_ref() {
        push_inventory_stack_icon(tex_out, out_x0, out_y0, out_x1, out_y1, inv, st, false);
        push_slot_decorations(
            top_out,
            out_x0,
            out_y0,
            out_x1,
            out_y1,
            px,
            py,
            safe_aspect,
            inv,
            st,
            None,
        );
        if cursor_ndc.0 >= out_x0
            && cursor_ndc.0 <= out_x1
            && cursor_ndc.1 >= out_y0
            && cursor_ndc.1 <= out_y1
        {
            hovered = Some((st.clone(), None));
        }
    }
    maybe_push_slot_hover(top_out, cursor_ndc, out_x0, out_y0, out_x1, out_y1);
    hitboxes.push(UiHitbox {
        x0: out_x0,
        y0: out_y0,
        x1: out_x1,
        y1: out_y1,
        action: UiAction::FurnaceTakeOutput,
    });

    // F26 (v106): Official Furnace Recipe Book toggle button (`u=20, v=35`, 20x18)
    let frb_x0 = gx(20.0);
    let frb_y1 = gy(35.0);
    let frb_x1 = frb_x0 + 20.0 * px;
    let frb_y0 = frb_y1 - 18.0 * py;
    if let Some(ref spr) = inv.hud_sprites.recipe_book_button {
        push_tiled_gui_sprite(tex_out, frb_x0, frb_y0, frb_x1, frb_y1, spr, [1.0; 3]);
    } else {
        push_rect(
            top_out,
            frb_x0,
            frb_y0,
            frb_x1,
            frb_y1,
            [0.24, 0.48, 0.24, 0.92],
        );
        draw_text_centered(
            top_out,
            "书",
            (frb_x0 + frb_x1) * 0.5,
            (frb_y0 + frb_y1) * 0.5,
            0.0038,
            safe_aspect,
            [1.0, 1.0, 1.0, 1.0],
        );
    }
    maybe_push_slot_hover(top_out, cursor_ndc, frb_x0, frb_y0, frb_x1, frb_y1);
    hitboxes.push(UiHitbox {
        x0: frb_x0,
        y0: frb_y0,
        x1: frb_x1,
        y1: frb_y1,
        action: UiAction::ToggleRecipeBook,
    });
    append_station_recipe_book_panel(
        bg_out,
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        panel_x0,
        panel_y0,
        panel_y1,
        px,
        py,
        safe_aspect,
        cursor_ndc,
    );

    draw_player_inventory_grid(
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        gx,
        gy,
        px,
        py,
        safe_aspect,
        cursor_ndc,
        |slot| {
            if slot < 9 {
                UiAction::SelectHotbarSlot(slot)
            } else {
                UiAction::Noop
            }
        },
        &mut hovered,
    );
    if inv.cursor_item.is_none() {
        if let Some((ref st, dur)) = hovered {
            let comps = inv.build_stack_display_components(st, dur, advanced_tooltips_f3h);
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        }
    }

    hitboxes
}

/// Authentic 1:1 Vanilla 26.4.1 27-slot Chest Container Screen (`textures/gui/container/shulker_box.png`, 176x166).
pub fn append_chest_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    chest_slots: Option<&[Option<rc_inventory::ItemStack>; 27]>,
    theme: UiTheme,
    cursor_ndc: (f32, f32),
    advanced_tooltips_f3h: bool,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(64);
    let _ = theme;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = vanilla_gui_px()
        .min(1.92 / 166.0)
        .min(1.92 * safe_aspect / 176.0);
    let px = gp / safe_aspect;
    let py = gp;
    let panel_w = 176.0 * px;
    let panel_h = 166.0 * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_x1 = panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let panel_y0 = panel_y1 - panel_h;
    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;

    if let Some(ref spr) = inv.hud_sprites.inv_panel_chest {
        push_tiled_gui_sprite(
            tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
        );
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_left(
        top_out,
        "箱子",
        gx(8.0),
        gy(10.0),
        0.0046,
        safe_aspect,
        hcol,
    );
    draw_text_left(
        top_out,
        "物品栏",
        gx(8.0),
        gy(76.0),
        0.0046,
        safe_aspect,
        hcol,
    );

    let mut hovered: Option<(rc_inventory::ItemStack, Option<f32>)> = None;

    // 27 chest slots (`u=8, v=18`)
    for row in 0..3 {
        for col in 0..9 {
            let idx = row * 9 + col;
            let sx0 = gx(8.0 + col as f32 * 18.0);
            let sy1 = gy(18.0 + row as f32 * 18.0);
            let sx1 = sx0 + 16.0 * px;
            let sy0 = sy1 - 16.0 * py;
            if let Some(slots) = chest_slots {
                if let Some(st) = &slots[idx] {
                    let has_ench = st.components.as_ref().is_some_and(|c| c.has_glint());
                    push_inventory_stack_icon(tex_out, sx0, sy0, sx1, sy1, inv, st, has_ench);
                    push_slot_decorations(
                        top_out,
                        sx0,
                        sy0,
                        sx1,
                        sy1,
                        px,
                        py,
                        safe_aspect,
                        inv,
                        st,
                        None,
                    );
                    if cursor_ndc.0 >= sx0
                        && cursor_ndc.0 <= sx1
                        && cursor_ndc.1 >= sy0
                        && cursor_ndc.1 <= sy1
                    {
                        hovered = Some((st.clone(), None));
                    }
                }
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
            hitboxes.push(UiHitbox {
                x0: sx0,
                y0: sy0,
                x1: sx1,
                y1: sy1,
                action: UiAction::ChestTakeSlot(idx),
            });
        }
    }

    // Player inventory & hotbar slots (clicking hotbar stores held item into chest)
    draw_player_inventory_grid(
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        gx,
        gy,
        px,
        py,
        safe_aspect,
        cursor_ndc,
        |_| UiAction::ChestStoreHeld,
        &mut hovered,
    );
    if inv.cursor_item.is_none() {
        if let Some((ref st, dur)) = hovered {
            let comps = inv.build_stack_display_components(st, dur, advanced_tooltips_f3h);
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        }
    }

    hitboxes
}

/// Authentic 1:1 Vanilla 26.4.1 Villager Trading Screen (`textures/gui/container/villager.png`, 276x166).
pub fn append_villager_trade_screen(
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
    let _ = theme;
    let mut hitboxes = Vec::with_capacity(48);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = vanilla_gui_px();
    let px = (gp / safe_aspect).min(1.92 / 276.0);
    let py = px * safe_aspect;
    let panel_w = 276.0 * px;
    let panel_h = 166.0 * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_x1 = panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let panel_y0 = panel_y1 - panel_h;
    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;

    if let Some(ref spr) = inv.hud_sprites.inv_panel_villager {
        push_tiled_gui_sprite(
            tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
        );
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_centered(
        top_out,
        "交易",
        gx(52.0),
        gy(10.0),
        0.0044,
        safe_aspect,
        hcol,
    );
    draw_text_centered(
        top_out,
        &format!("村民 · 绿宝石: {}", inv.count_item("emerald")),
        gx(186.0),
        gy(10.0),
        0.0044,
        safe_aspect,
        hcol,
    );
    draw_text_left(
        top_out,
        "物品栏",
        gx(108.0),
        gy(76.0),
        0.0044,
        safe_aspect,
        hcol,
    );

    // Left trade offer list (`u=5..93, v=18..158`, 20px per offer) with discount strikethrough & trade arrow
    let trade_count = rc_inventory::VILLAGER_TRADES.len();
    for (i, offer) in rc_inventory::VILLAGER_TRADES.iter().enumerate().take(7) {
        let rx0 = gx(5.0);
        let rx1 = gx(93.0);
        let ry1 = gy(18.0 + i as f32 * 20.0);
        let ry0 = ry1 - 20.0 * py;
        let can = inv.mode == rc_inventory::GameMode::Creative
            || inv.count_item(offer.cost_id) >= offer.cost_qty as u32;
        let hov = cursor_ndc.0 >= rx0
            && cursor_ndc.0 <= rx1
            && cursor_ndc.1 >= ry0
            && cursor_ndc.1 <= ry1;
        let style = if !can {
            crate::theme::ButtonStyle::Disabled
        } else {
            crate::theme::ButtonStyle::Normal
        };
        super::push_vanilla_button_9slice(
            UiTheme::Java,
            bg_out,
            tex_out,
            top_out,
            &mut hitboxes,
            rx0,
            ry0,
            rx1,
            ry1,
            "",
            style,
            safe_aspect,
            hov,
            &inv.hud_sprites,
            UiAction::ExecuteTrade(i),
        );
        // Discounted original price strikethrough (`discount_strikethrough`) -> current price + arrow + result label
        let orig_cost = (offer.cost_qty as u32 + 2).min(64);
        let strike_x0 = rx0 + 4.0 * px;
        let strike_y = (ry0 + ry1) * 0.5;
        draw_text_left(
            top_out,
            &format!("{orig_cost}"),
            strike_x0,
            strike_y,
            0.0036,
            safe_aspect,
            [0.70, 0.25, 0.25, 0.92],
        );
        if let Some(ref strike_spr) = inv.hud_sprites.villager_discount_strike {
            push_tiled_gui_sprite(
                tex_out,
                strike_x0 - px,
                strike_y - 1.5 * py,
                strike_x0 + 10.0 * px,
                strike_y + 1.5 * py,
                strike_spr,
                [1.0; 3],
            );
        } else {
            push_rect(
                top_out,
                strike_x0 - px,
                strike_y - 0.6 * py,
                strike_x0 + 9.0 * px,
                strike_y + 0.6 * py,
                [0.92, 0.22, 0.22, 0.95],
            );
        }
        draw_text_left(
            top_out,
            &format!("{}", offer.cost_qty),
            rx0 + 16.0 * px,
            strike_y,
            0.0038,
            safe_aspect,
            [0.42, 0.96, 0.42, 1.0],
        );
        let arrow_spr = if can {
            inv.hud_sprites.villager_trade_arrow.as_ref()
        } else {
            inv.hud_sprites
                .villager_trade_arrow_out_of_stock
                .as_ref()
                .or(inv.hud_sprites.villager_trade_arrow.as_ref())
        };
        if let Some(arr) = arrow_spr {
            push_tiled_gui_sprite(
                tex_out,
                rx0 + 30.0 * px,
                strike_y - 4.5 * py,
                rx0 + 40.0 * px,
                strike_y + 4.5 * py,
                arr,
                [1.0; 3],
            );
        }
        draw_text_left(
            top_out,
            offer.label,
            rx0 + 43.0 * px,
            strike_y,
            0.0035,
            safe_aspect,
            if can {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                [0.65, 0.65, 0.65, 1.0]
            },
        );
    }
    // Villager trade list scrollbar (`u=94, v=18, 6x27`)
    if let Some(ref sc) = inv.hud_sprites.villager_scroller {
        let tint = if trade_count > 7 { [1.0; 3] } else { [0.62; 3] };
        push_tiled_gui_sprite(tex_out, gx(94.0), gy(45.0), gx(100.0), gy(18.0), sc, tint);
    }
    // Right-side trade input/output slots (`u=136, v=37`, `u=162, v=37`, `u=220, v=37`)
    for &u in &[136.0_f32, 162.0, 220.0] {
        let sx0 = gx(u);
        let sy1 = gy(37.0);
        maybe_push_slot_hover(
            top_out,
            cursor_ndc,
            sx0,
            sy1 - 16.0 * py,
            sx0 + 16.0 * px,
            sy1,
        );
    }

    // Player inventory on right side (`u=108, v=84`)
    let gx_inv = |u: f32| panel_x0 + (u + 100.0) * px;
    let mut hovered: Option<(rc_inventory::ItemStack, Option<f32>)> = None;
    draw_player_inventory_grid(
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        gx_inv,
        gy,
        px,
        py,
        safe_aspect,
        cursor_ndc,
        |slot| {
            if slot < 9 {
                UiAction::SelectHotbarSlot(slot)
            } else {
                UiAction::Noop
            }
        },
        &mut hovered,
    );
    if inv.cursor_item.is_none() {
        if let Some((ref st, dur)) = hovered {
            let comps = inv.build_stack_display_components(st, dur, advanced_tooltips_f3h);
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        }
    }

    hitboxes
}

/// Authentic 1:1 Vanilla 26.4.1 Brewing Stand Screen (`textures/gui/container/brewing_stand.png`, 176x166).
pub fn append_brewing_stand_screen(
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
    let _ = theme;
    let mut hitboxes = Vec::with_capacity(48);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = vanilla_gui_px()
        .min(1.92 / 166.0)
        .min(1.92 * safe_aspect / 176.0);
    let px = gp / safe_aspect;
    let py = gp;
    let panel_w = 176.0 * px;
    let panel_h = 166.0 * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_x1 = panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let panel_y0 = panel_y1 - panel_h;
    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;

    if let Some(ref spr) = inv.hud_sprites.inv_panel_brewing_stand {
        push_tiled_gui_sprite(
            tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
        );
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_centered(top_out, "酿造台", 0.0, gy(10.0), 0.0046, safe_aspect, hcol);
    let fuel_txt = if inv.brewing_stand.ingredient.is_some() {
        let pct = ((inv.brewing_stand.brew_secs
            / rc_inventory::BrewingStandState::BREW_DURATION_SECS)
            * 100.0)
            .clamp(0.0, 100.0) as u32;
        format!("燃料:{}/20 · 酿造中 {}%", inv.brewing_stand.fuel_uses, pct)
    } else {
        format!("燃料:{}/20", inv.brewing_stand.fuel_uses)
    };
    draw_text_left(
        top_out,
        &fuel_txt,
        gx(8.0),
        gy(24.0),
        0.0038,
        safe_aspect,
        hcol,
    );
    draw_text_left(
        top_out,
        "物品栏",
        gx(8.0),
        gy(76.0),
        0.0046,
        safe_aspect,
        hcol,
    );

    // Official 26.4.1 Blaze Fuel Bar (`u=60, v=44, 18x4`), Brew Progress (`u=97, v=16, 9x28`) & Bubbles (`u=63, v=14, 12x29`)
    let fuel_frac = (inv.brewing_stand.fuel_uses as f32
        / rc_inventory::BrewingStandState::MAX_FUEL_USES as f32)
        .clamp(0.0, 1.0);
    if fuel_frac > 0.0 {
        if let Some(ref spr) = inv.hud_sprites.brewing_fuel_length {
            push_tiled_gui_sprite_clipped_x(
                tex_out,
                gx(60.0),
                gy(48.0),
                gx(78.0),
                gy(44.0),
                spr,
                fuel_frac,
                [1.0; 3],
            );
        } else {
            push_rect(
                top_out,
                gx(60.0),
                gy(48.0),
                gx(60.0 + 18.0 * fuel_frac),
                gy(44.0),
                [0.98, 0.72, 0.14, 1.0],
            );
        }
    }
    if inv.brewing_stand.ingredient.is_some() {
        let prog = (inv.brewing_stand.brew_secs
            / rc_inventory::BrewingStandState::BREW_DURATION_SECS)
            .clamp(0.0, 1.0);
        if let Some(ref spr) = inv.hud_sprites.brewing_brew_progress {
            push_tiled_gui_sprite_clipped_y_top_down(
                tex_out,
                gx(97.0),
                gy(44.0),
                gx(106.0),
                gy(16.0),
                spr,
                prog,
                [1.0; 3],
            );
        } else {
            push_rect(
                top_out,
                gx(97.0),
                gy(16.0 + 28.0 * prog),
                gx(106.0),
                gy(16.0),
                [0.95, 0.95, 0.95, 0.85],
            );
        }
        // Vanilla 7-step rising bubble animation (`[29, 24, 20, 16, 11, 6, 0]` px)
        const BUBBLE_STEPS: [f32; 7] = [
            0.0,
            6.0 / 29.0,
            11.0 / 29.0,
            16.0 / 29.0,
            20.0 / 29.0,
            24.0 / 29.0,
            1.0,
        ];
        let step_idx = ((inv.brewing_stand.brew_secs * 10.0) as usize) % BUBBLE_STEPS.len();
        let bubble_frac = BUBBLE_STEPS[step_idx];
        if bubble_frac > 0.01 {
            if let Some(ref spr) = inv.hud_sprites.brewing_bubbles {
                push_tiled_gui_sprite_clipped_y(
                    tex_out,
                    gx(63.0),
                    gy(43.0),
                    gx(75.0),
                    gy(14.0),
                    spr,
                    bubble_frac,
                    [1.0; 3],
                );
            }
        }
    }
    // Blaze powder fuel slot (`u=17, v=17`)
    maybe_push_slot_hover(top_out, cursor_ndc, gx(17.0), gy(33.0), gx(33.0), gy(17.0));

    // 3 clickable bottle slots (`u=56,v=51`, `u=79,v=58`, `u=102,v=51`) + ingredient slot (`u=79,v=17`)
    let bottle_pos = [
        (56.0_f32, 51.0_f32),
        (79.0, 58.0),
        (102.0, 51.0),
        (79.0, 17.0),
    ];
    for (i, &(u, v)) in bottle_pos.iter().enumerate() {
        let sx0 = gx(u);
        let sy1 = gy(v);
        let sx1 = sx0 + 16.0 * px;
        let sy0 = sy1 - 16.0 * py;
        maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
        if i < rc_inventory::BREW_RECIPES.len() {
            hitboxes.push(UiHitbox {
                x0: sx0,
                y0: sy0,
                x1: sx1,
                y1: sy1,
                action: UiAction::BrewPotion(i),
            });
        }
    }

    let mut hovered: Option<(rc_inventory::ItemStack, Option<f32>)> = None;
    draw_player_inventory_grid(
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        gx,
        gy,
        px,
        py,
        safe_aspect,
        cursor_ndc,
        |slot| {
            if slot < 9 {
                UiAction::SelectHotbarSlot(slot)
            } else {
                UiAction::Noop
            }
        },
        &mut hovered,
    );
    if inv.cursor_item.is_none() {
        if let Some((ref st, dur)) = hovered {
            let comps = inv.build_stack_display_components(st, dur, advanced_tooltips_f3h);
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        }
    }

    hitboxes
}

/// Authentic 1:1 Vanilla 26.4.1 Smithing Table Screen (`textures/gui/container/smithing.png`, 176x166).
pub fn append_smithing_table_screen(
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
    let _ = theme;
    let mut hitboxes = Vec::with_capacity(44);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = vanilla_gui_px()
        .min(1.92 / 166.0)
        .min(1.92 * safe_aspect / 176.0);
    let px = gp / safe_aspect;
    let py = gp;
    let panel_w = 176.0 * px;
    let panel_h = 166.0 * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_x1 = panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let panel_y0 = panel_y1 - panel_h;
    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;

    if let Some(ref spr) = inv.hud_sprites.inv_panel_smithing {
        push_tiled_gui_sprite(
            tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
        );
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_left(
        top_out,
        "升级装备",
        gx(44.0),
        gy(18.0),
        0.0046,
        safe_aspect,
        hcol,
    );
    draw_text_left(
        top_out,
        "物品栏",
        gx(8.0),
        gy(76.0),
        0.0046,
        safe_aspect,
        hcol,
    );

    let mut hovered: Option<(rc_inventory::ItemStack, Option<f32>)> = None;

    // Template (0: `u=8,v=48`), Equipment (1: `u=26,v=48`), Material (2: `u=44,v=48`), Output (3: `u=98,v=48`)
    for (slot_idx, &u) in [8.0_f32, 26.0, 44.0, 98.0].iter().enumerate() {
        let sx0 = gx(u);
        let sy1 = gy(48.0);
        draw_remote_container_slot(
            tex_out,
            top_out,
            &mut hitboxes,
            inv,
            slot_idx,
            sx0,
            sy1 - 16.0 * py,
            sx0 + 16.0 * px,
            sy1,
            px,
            py,
            safe_aspect,
            cursor_ndc,
            &mut hovered,
        );
    }

    draw_player_inventory_grid(
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        gx,
        gy,
        px,
        py,
        safe_aspect,
        cursor_ndc,
        |slot| {
            if slot < 9 {
                UiAction::SelectHotbarSlot(slot)
            } else {
                UiAction::ClickStorageSlot(slot - 9)
            }
        },
        &mut hovered,
    );
    if inv.cursor_item.is_none() {
        if let Some((ref st, dur)) = hovered {
            let comps = inv.build_stack_display_components(st, dur, advanced_tooltips_f3h);
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        }
    }

    hitboxes
}

/// Authentic 1:1 Vanilla 26.4.1 Workstation Container Screens backed by `textures/gui/container/*.png`:
/// - Anvil (`anvil.png` 176x166, rename text field, red-X error arrow, 2 inputs + output)
/// - Enchanting Table (`enchanting_table.png` 176x166, open book, item + lapis slots, 3 Galactic Alphabet scrolls + levels)
/// - Beacon (`beacon.png` 230x219, primary/secondary power buttons + payment slot)
/// - Stonecutter (`stonecutter.png` 176x166), Loom (`loom.png` 176x166), Grindstone (`grindstone.png` 176x166),
///   Cartography Table (`cartography_table.png` 176x166), Crafter (`crafter.png` 176x166, 3x3 toggleable slots).
#[allow(clippy::too_many_arguments)]
pub fn append_extra_station_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    screen: crate::ScreenState,
    inv: &PlayerInventory,
    modals: &crate::vanilla_modals::VanillaModalState,
    theme: UiTheme,
    cursor_ndc: (f32, f32),
    advanced_tooltips_f3h: bool,
) -> Vec<UiHitbox> {
    use crate::ScreenState;
    let safe_aspect = aspect.max(0.5);
    let _ = theme;
    let mut hitboxes = Vec::with_capacity(56);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let (gui_w, gui_h) = match screen {
        ScreenState::Beacon => (230.0_f32, 219.0_f32),
        _ => (176.0_f32, 166.0_f32),
    };
    let gp = vanilla_gui_px();
    let px = (gp / safe_aspect).min(1.88 / gui_w);
    let py = (px * safe_aspect).min(1.88 / gui_h);
    let px = py / safe_aspect;
    let panel_w = gui_w * px;
    let panel_h = gui_h * py;
    let panel_x0 = -panel_w * 0.5;
    let panel_x1 = panel_w * 0.5;
    let panel_y1 = panel_h * 0.5 + 4.0 * py;
    let panel_y0 = panel_y1 - panel_h;
    let gx = |u: f32| panel_x0 + u * px;
    let gy = |v: f32| panel_y1 - v * py;
    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    let panel_spr = match screen {
        ScreenState::Anvil => inv.hud_sprites.inv_panel_anvil.as_ref(),
        ScreenState::EnchantingTable => inv.hud_sprites.inv_panel_enchanting_table.as_ref(),
        ScreenState::Beacon => inv.hud_sprites.inv_panel_beacon.as_ref(),
        ScreenState::Stonecutter => inv.hud_sprites.inv_panel_stonecutter.as_ref(),
        ScreenState::Loom => inv.hud_sprites.inv_panel_loom.as_ref(),
        ScreenState::Grindstone => inv.hud_sprites.inv_panel_grindstone.as_ref(),
        ScreenState::CartographyTable => inv.hud_sprites.inv_panel_cartography_table.as_ref(),
        ScreenState::Crafter => inv.hud_sprites.inv_panel_crafter.as_ref(),
        _ => inv.hud_sprites.inv_panel_crafting_table.as_ref(),
    };
    if let Some(spr) = panel_spr {
        push_tiled_gui_sprite(
            tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3],
        );
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    let mut hovered: Option<(rc_inventory::ItemStack, Option<f32>)> = None;
    match screen {
        ScreenState::Anvil => {
            draw_text_left(
                top_out,
                "修复与命名",
                gx(60.0),
                gy(10.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            draw_text_left(
                top_out,
                "物品栏",
                gx(8.0),
                gy(76.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            // Rename text field (`u=59, v=20, 110x16`)
            if let Some(ref tf) = inv.hud_sprites.anvil_text_field {
                push_tiled_gui_sprite(
                    tex_out,
                    gx(59.0),
                    gy(36.0),
                    gx(169.0),
                    gy(20.0),
                    tf,
                    [1.0; 3],
                );
            } else {
                push_rect(
                    top_out,
                    gx(59.0),
                    gy(36.0),
                    gx(169.0),
                    gy(20.0),
                    [0.18, 0.18, 0.18, 0.92],
                );
            }
            let rename_disp = if !modals.anvil_rename.is_empty() {
                format!("{}_", modals.anvil_rename)
            } else if let Some(st) = inv.protocol_slot_get(0) {
                inv.catalog
                    .get(st.catalog_idx)
                    .map(|d| d.name.to_owned())
                    .unwrap_or_else(|| "输入物品名称...".to_owned())
            } else {
                inv.selected_item()
                    .map(|d| d.name.to_owned())
                    .unwrap_or_else(|| "输入物品名称...".to_owned())
            };
            draw_text_left(
                top_out,
                &rename_disp,
                gx(63.0),
                gy(28.0),
                0.0040,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            let anvil_cost = if inv.active_container.is_some() {
                modals.anvil_cost.max(0)
            } else {
                1
            };
            let is_creative = inv.mode == rc_inventory::GameMode::Creative;
            let too_expensive = anvil_cost >= 40 && !is_creative;
            let cant_afford = anvil_cost > 0 && !is_creative && inv.xp_level < anvil_cost as u32;
            // Red-X blocked arrow (`u=99, v=45, 28x21`)
            if too_expensive || cant_afford {
                if let Some(ref err) = inv.hud_sprites.anvil_error {
                    push_tiled_gui_sprite(
                        tex_out,
                        gx(99.0),
                        gy(66.0),
                        gx(127.0),
                        gy(45.0),
                        err,
                        [1.0; 3],
                    );
                }
            }
            // Exact Vanilla Anvil slots: Input1 (0: 27,47), Input2 (1: 76,47), Output (2: 134,47)
            for (slot_idx, &u) in [27.0_f32, 76.0, 134.0].iter().enumerate() {
                let sx0 = gx(u);
                let sy1 = gy(47.0);
                if inv.active_container.is_some() {
                    draw_remote_container_slot(
                        tex_out,
                        top_out,
                        &mut hitboxes,
                        inv,
                        slot_idx,
                        sx0,
                        sy1 - 16.0 * py,
                        sx0 + 16.0 * px,
                        sy1,
                        px,
                        py,
                        safe_aspect,
                        cursor_ndc,
                        &mut hovered,
                    );
                } else {
                    maybe_push_slot_hover(
                        top_out,
                        cursor_ndc,
                        sx0,
                        sy1 - 16.0 * py,
                        sx0 + 16.0 * px,
                        sy1,
                    );
                    hitboxes.push(UiHitbox {
                        x0: sx0,
                        y0: sy1 - 16.0 * py,
                        x1: sx0 + 16.0 * px,
                        y1: sy1,
                        action: if slot_idx == 2 {
                            UiAction::StationAction(1)
                        } else {
                            UiAction::Noop
                        },
                    });
                }
            }
            if anvil_cost > 0 {
                let cost_col = if !too_expensive && !cant_afford {
                    [0.50, 1.0, 0.13, 1.0]
                } else {
                    [1.0, 0.38, 0.38, 1.0]
                };
                let cost_lbl = if too_expensive {
                    "过于昂贵！".to_owned()
                } else {
                    format!("附魔花费: {anvil_cost}")
                };
                draw_text_left(
                    top_out,
                    &cost_lbl,
                    gx(98.0),
                    gy(71.0),
                    0.0038,
                    safe_aspect,
                    cost_col,
                );
            }
        }
        ScreenState::EnchantingTable => {
            draw_text_left(
                top_out,
                "附魔",
                gx(12.0),
                gy(9.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            draw_text_left(
                top_out,
                "物品栏",
                gx(8.0),
                gy(76.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            // Left open book emblem (`u=14..52, v=14..42`)
            push_rect(
                top_out,
                gx(18.0),
                gy(38.0),
                gx(46.0),
                gy(20.0),
                [0.58, 0.14, 0.14, 0.92],
            );
            push_rect(
                top_out,
                gx(20.0),
                gy(36.0),
                gx(31.5),
                gy(22.0),
                [0.94, 0.90, 0.78, 0.96],
            );
            push_rect(
                top_out,
                gx(32.5),
                gy(36.0),
                gx(44.0),
                gy(22.0),
                [0.90, 0.85, 0.72, 0.96],
            );
            // Exact Vanilla Enchanting slots: Item (0: `u=15, v=47`), Lapis Lazuli (1: `u=35, v=47`)
            for (slot_idx, &u) in [15.0_f32, 35.0].iter().enumerate() {
                let sx0 = gx(u);
                let sy1 = gy(47.0);
                draw_remote_container_slot(
                    tex_out,
                    top_out,
                    &mut hitboxes,
                    inv,
                    slot_idx,
                    sx0,
                    sy1 - 16.0 * py,
                    sx0 + 16.0 * px,
                    sy1,
                    px,
                    py,
                    safe_aspect,
                    cursor_ndc,
                    &mut hovered,
                );
            }
            // 3 Galactic Alphabet prophecy scrolls (`u=60, v=14 + i*19, 108x19`)
            let rune_texts = [
                "the elder scrolls",
                "klaatu berata niktu",
                "xyzzy bless arcane",
            ];
            let fallback_hints = ["锋利 I", "效率 II", "耐久 III"];
            let remote_ench = inv.active_container.is_some();
            for i in 0..3usize {
                let rx0 = gx(60.0);
                let rx1 = gx(168.0);
                let ry1 = gy(14.0 + i as f32 * 19.0);
                let ry0 = ry1 - 19.0 * py;
                let lvl = if remote_ench {
                    modals.enchant_levels[i].max(0) as u32
                } else {
                    (i + 1) as u32
                };
                let act_id = 10u8 + i as u8;
                let available = lvl > 0;
                let can = available
                    && (inv.mode == rc_inventory::GameMode::Creative || inv.xp_level >= lvl);
                let hov = is_hov(rx0, ry0, rx1, ry1);
                let slot_spr = if !can {
                    inv.hud_sprites.enchant_slot_disabled.as_ref()
                } else if hov {
                    inv.hud_sprites
                        .enchant_slot_highlighted
                        .as_ref()
                        .or(inv.hud_sprites.enchant_slot.as_ref())
                } else {
                    inv.hud_sprites.enchant_slot.as_ref()
                };
                if let Some(spr) = slot_spr {
                    push_tiled_gui_sprite(tex_out, rx0, ry0, rx1, ry1, spr, [1.0; 3]);
                } else {
                    let bg = if hov && can {
                        [0.46, 0.41, 0.31, 0.95]
                    } else {
                        [0.34, 0.30, 0.23, 0.95]
                    };
                    push_rect(top_out, rx0, ry0, rx1, ry1, bg);
                }
                if available {
                    if let Some(ref lvl_spr) = inv.hud_sprites.enchant_levels[i] {
                        push_tiled_gui_sprite(
                            tex_out,
                            rx0 + 1.0 * px,
                            ry0 + 2.0 * py,
                            rx0 + 17.0 * px,
                            ry1 - 1.0 * py,
                            lvl_spr,
                            [1.0; 3],
                        );
                    }
                    let clue_text = if remote_ench {
                        let clue_id = modals.enchant_clues[i];
                        if clue_id >= 0 {
                            format!("? #{clue_id}")
                        } else {
                            "...".to_owned()
                        }
                    } else {
                        fallback_hints[i].to_owned()
                    };
                    draw_text_left(
                        top_out,
                        rune_texts[i],
                        rx0 + 20.0 * px,
                        ry1 - 6.0 * py,
                        0.0034,
                        safe_aspect,
                        if can {
                            [0.42, 0.36, 0.25, 1.0]
                        } else {
                            [0.22, 0.19, 0.14, 1.0]
                        },
                    );
                    draw_text_left(
                        top_out,
                        &clue_text,
                        rx0 + 20.0 * px,
                        ry0 + 5.0 * py,
                        0.0033,
                        safe_aspect,
                        if hov && can {
                            [1.0, 1.0, 0.55, 1.0]
                        } else {
                            [0.85, 0.85, 0.85, 0.90]
                        },
                    );
                    draw_text_left(
                        top_out,
                        &format!("{lvl}"),
                        rx1 - 11.0 * px,
                        ry0 + 5.5 * py,
                        0.0040,
                        safe_aspect,
                        if can {
                            [0.50, 1.0, 0.13, 1.0]
                        } else {
                            [0.35, 0.55, 0.15, 1.0]
                        },
                    );
                    hitboxes.push(UiHitbox {
                        x0: rx0,
                        y0: ry0,
                        x1: rx1,
                        y1: ry1,
                        action: UiAction::StationAction(act_id),
                    });
                }
            }
        }
        ScreenState::Beacon => {
            draw_text_centered(
                top_out,
                "主效果",
                gx(62.0),
                gy(12.0),
                0.0044,
                safe_aspect,
                [0.92, 0.92, 0.92, 1.0],
            );
            draw_text_centered(
                top_out,
                "辅助效果",
                gx(169.0),
                gy(12.0),
                0.0044,
                safe_aspect,
                [0.92, 0.92, 0.92, 1.0],
            );
            let powers = [
                ("迅捷", 40u8, 42.0_f32, 22.0_f32),
                ("急迫", 41u8, 66.0, 22.0),
                ("恢复", 42u8, 42.0, 47.0),
                ("跳跃", 43u8, 66.0, 47.0),
            ];
            for &(lbl, act_id, u, v) in &powers {
                let bx0 = gx(u);
                let by1 = gy(v);
                let bx1 = bx0 + 22.0 * px;
                let by0 = by1 - 22.0 * py;
                super::push_vanilla_button_9slice(
                    UiTheme::Java,
                    bg_out,
                    tex_out,
                    top_out,
                    &mut hitboxes,
                    bx0,
                    by0,
                    bx1,
                    by1,
                    lbl,
                    crate::theme::ButtonStyle::Normal,
                    safe_aspect,
                    is_hov(bx0, by0, bx1, by1),
                    &inv.hud_sprites,
                    UiAction::StationAction(act_id),
                );
            }
            // Beacon payment slot (0: `u=136, v=110`)
            draw_remote_container_slot(
                tex_out,
                top_out,
                &mut hitboxes,
                inv,
                0,
                gx(136.0),
                gy(126.0),
                gx(152.0),
                gy(110.0),
                px,
                py,
                safe_aspect,
                cursor_ndc,
                &mut hovered,
            );
        }
        ScreenState::Stonecutter => {
            draw_text_left(
                top_out,
                "切石机",
                gx(8.0),
                gy(8.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            draw_text_left(
                top_out,
                "物品栏",
                gx(8.0),
                gy(76.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            // Input (0: `u=20, v=33`), Output (1: `u=143, v=33`)
            draw_remote_container_slot(
                tex_out,
                top_out,
                &mut hitboxes,
                inv,
                0,
                gx(20.0),
                gy(49.0),
                gx(36.0),
                gy(33.0),
                px,
                py,
                safe_aspect,
                cursor_ndc,
                &mut hovered,
            );
            draw_remote_container_slot(
                tex_out,
                top_out,
                &mut hitboxes,
                inv,
                1,
                gx(143.0),
                gy(49.0),
                gx(159.0),
                gy(33.0),
                px,
                py,
                safe_aspect,
                cursor_ndc,
                &mut hovered,
            );
            // Recipe grid (`u=52, v=14`, 4x3 cells of 16x18)
            let recipes = [("石砖", 20u8), ("台阶", 21u8), ("石墙", 22u8)];
            for (i, &(lbl, act_id)) in recipes.iter().enumerate() {
                let bx0 = gx(52.0 + (i % 4) as f32 * 16.0);
                let by1 = gy(14.0 + (i / 4) as f32 * 18.0);
                let bx1 = bx0 + 16.0 * px;
                let by0 = by1 - 18.0 * py;
                super::push_vanilla_button_9slice(
                    UiTheme::Java,
                    bg_out,
                    tex_out,
                    top_out,
                    &mut hitboxes,
                    bx0,
                    by0,
                    bx1,
                    by1,
                    lbl,
                    crate::theme::ButtonStyle::Normal,
                    safe_aspect,
                    is_hov(bx0, by0, bx1, by1),
                    &inv.hud_sprites,
                    UiAction::StationAction(act_id),
                );
            }
        }
        ScreenState::Loom => {
            draw_text_left(
                top_out,
                "织布机",
                gx(8.0),
                gy(8.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            draw_text_left(
                top_out,
                "物品栏",
                gx(8.0),
                gy(76.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            // Banner (0: `13,26`), Dye (1: `33,26`), Pattern (2: `23,45`), Output (3: `143,58`)
            for (slot_idx, &(u, v)) in [
                (13.0_f32, 26.0_f32),
                (33.0, 26.0),
                (23.0, 45.0),
                (143.0, 58.0),
            ]
            .iter()
            .enumerate()
            {
                draw_remote_container_slot(
                    tex_out,
                    top_out,
                    &mut hitboxes,
                    inv,
                    slot_idx,
                    gx(u),
                    gy(v + 16.0),
                    gx(u + 16.0),
                    gy(v),
                    px,
                    py,
                    safe_aspect,
                    cursor_ndc,
                    &mut hovered,
                );
            }
            for (i, &(lbl, act_id)) in [("斜", 30u8), ("十", 31u8), ("框", 32u8)]
                .iter()
                .enumerate()
            {
                let bx0 = gx(60.0 + i as f32 * 14.0);
                let by1 = gy(14.0);
                super::push_vanilla_button_9slice(
                    UiTheme::Java,
                    bg_out,
                    tex_out,
                    top_out,
                    &mut hitboxes,
                    bx0,
                    by1 - 14.0 * py,
                    bx0 + 14.0 * px,
                    by1,
                    lbl,
                    crate::theme::ButtonStyle::Normal,
                    safe_aspect,
                    is_hov(bx0, by1 - 14.0 * py, bx0 + 14.0 * px, by1),
                    &inv.hud_sprites,
                    UiAction::StationAction(act_id),
                );
            }
        }
        ScreenState::Grindstone => {
            draw_text_left(
                top_out,
                "修复与祛魔",
                gx(8.0),
                gy(8.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            draw_text_left(
                top_out,
                "物品栏",
                gx(8.0),
                gy(76.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            for (slot_idx, &(u, v, fallback_act)) in [
                (49.0_f32, 19.0_f32, UiAction::Noop),
                (49.0, 40.0, UiAction::Noop),
                (129.0, 34.0, UiAction::StationAction(2)),
            ]
            .iter()
            .enumerate()
            {
                let sx0 = gx(u);
                let sy1 = gy(v);
                if inv.active_container.is_some() {
                    draw_remote_container_slot(
                        tex_out,
                        top_out,
                        &mut hitboxes,
                        inv,
                        slot_idx,
                        sx0,
                        sy1 - 16.0 * py,
                        sx0 + 16.0 * px,
                        sy1,
                        px,
                        py,
                        safe_aspect,
                        cursor_ndc,
                        &mut hovered,
                    );
                } else {
                    maybe_push_slot_hover(
                        top_out,
                        cursor_ndc,
                        sx0,
                        sy1 - 16.0 * py,
                        sx0 + 16.0 * px,
                        sy1,
                    );
                    hitboxes.push(UiHitbox {
                        x0: sx0,
                        y0: sy1 - 16.0 * py,
                        x1: sx0 + 16.0 * px,
                        y1: sy1,
                        action: fallback_act,
                    });
                }
            }
        }
        ScreenState::CartographyTable => {
            draw_text_left(
                top_out,
                "制图台",
                gx(8.0),
                gy(8.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            draw_text_left(
                top_out,
                "物品栏",
                gx(8.0),
                gy(76.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            for (slot_idx, &(u, v, fallback_act)) in [
                (15.0_f32, 15.0_f32, UiAction::Noop),
                (15.0, 52.0, UiAction::Noop),
                (145.0, 39.0, UiAction::StationAction(35)),
            ]
            .iter()
            .enumerate()
            {
                let sx0 = gx(u);
                let sy1 = gy(v);
                if inv.active_container.is_some() {
                    draw_remote_container_slot(
                        tex_out,
                        top_out,
                        &mut hitboxes,
                        inv,
                        slot_idx,
                        sx0,
                        sy1 - 16.0 * py,
                        sx0 + 16.0 * px,
                        sy1,
                        px,
                        py,
                        safe_aspect,
                        cursor_ndc,
                        &mut hovered,
                    );
                } else {
                    maybe_push_slot_hover(
                        top_out,
                        cursor_ndc,
                        sx0,
                        sy1 - 16.0 * py,
                        sx0 + 16.0 * px,
                        sy1,
                    );
                    hitboxes.push(UiHitbox {
                        x0: sx0,
                        y0: sy1 - 16.0 * py,
                        x1: sx0 + 16.0 * px,
                        y1: sy1,
                        action: fallback_act,
                    });
                }
            }
        }
        ScreenState::Crafter => {
            let active_slots = 9 - inv.crafter_disabled_mask.count_ones();
            draw_text_left(
                top_out,
                &format!("合成器 ({active_slots}/9)"),
                gx(26.0),
                gy(9.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            draw_text_left(
                top_out,
                "物品栏",
                gx(8.0),
                gy(76.0),
                0.0044,
                safe_aspect,
                hcol,
            );
            // F26 (v106): 3x3 toggleable Crafter slots (`u=26 + c*18, v=17 + r*18`) with lock border & click-to-toggle packet
            for r in 0..3 {
                for c in 0..3 {
                    let idx = r * 3 + c;
                    let disabled = (inv.crafter_disabled_mask & (1u16 << idx)) != 0;
                    let sx0 = gx(26.0 + c as f32 * 18.0);
                    let sy1 = gy(17.0 + r as f32 * 18.0);
                    let sx1 = sx0 + 16.0 * px;
                    let sy0 = sy1 - 16.0 * py;
                    if disabled {
                        push_rect(top_out, sx0, sy0, sx1, sy1, [0.36, 0.14, 0.14, 0.80]);
                        let border = [0.78, 0.28, 0.28, 0.95];
                        push_rect(top_out, sx0, sy1 - py, sx1, sy1, border);
                        push_rect(top_out, sx0, sy0, sx1, sy0 + py, border);
                        push_rect(top_out, sx0, sy0, sx0 + px, sy1, border);
                        push_rect(top_out, sx1 - px, sy0, sx1, sy1, border);
                        draw_text_centered(
                            top_out,
                            "X",
                            (sx0 + sx1) * 0.5,
                            (sy0 + sy1) * 0.5,
                            0.0040,
                            safe_aspect,
                            [1.0, 0.85, 0.85, 1.0],
                        );
                    } else if let Some(st) = inv.protocol_slot_get(idx as i16) {
                        let has_glint = st.components.as_ref().is_some_and(|c| c.has_glint());
                        push_inventory_stack_icon(tex_out, sx0, sy0, sx1, sy1, inv, st, has_glint);
                        push_slot_decorations(
                            top_out,
                            sx0,
                            sy0,
                            sx1,
                            sy1,
                            px,
                            py,
                            safe_aspect,
                            inv,
                            st,
                            None,
                        );
                        if cursor_ndc.0 >= sx0
                            && cursor_ndc.0 <= sx1
                            && cursor_ndc.1 >= sy0
                            && cursor_ndc.1 <= sy1
                        {
                            hovered = Some((st.clone(), None));
                        }
                    }
                    maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
                    hitboxes.push(UiHitbox {
                        x0: sx0,
                        y0: sy0,
                        x1: sx1,
                        y1: sy1,
                        action: UiAction::StationAction(50 + idx as u8),
                    });
                }
            }
            // Crafter output slot (9: `u=134, v=35`)
            let ox0 = gx(134.0);
            let oy1 = gy(35.0);
            draw_remote_container_slot(
                tex_out,
                top_out,
                &mut hitboxes,
                inv,
                9,
                ox0,
                oy1 - 16.0 * py,
                ox0 + 16.0 * px,
                oy1,
                px,
                py,
                safe_aspect,
                cursor_ndc,
                &mut hovered,
            );
        }
        _ => {}
    }

    // Standard player inventory grid (Beacon offsets by +28px X, +53px Y; all 176x166 stations use u=8, v=84/142)
    let (inv_du, inv_dv) = if screen == ScreenState::Beacon {
        (28.0_f32, 53.0_f32)
    } else {
        (0.0, 0.0)
    };
    let gx_inv = |u: f32| panel_x0 + (u + inv_du) * px;
    let gy_inv = |v: f32| panel_y1 - (v + inv_dv) * py;
    draw_player_inventory_grid(
        tex_out,
        top_out,
        &mut hitboxes,
        inv,
        gx_inv,
        gy_inv,
        px,
        py,
        safe_aspect,
        cursor_ndc,
        |slot| {
            if slot < 9 {
                UiAction::SelectHotbarSlot(slot)
            } else {
                UiAction::ClickStorageSlot(slot - 9)
            }
        },
        &mut hovered,
    );
    if inv.cursor_item.is_none() {
        if let Some((ref st, dur)) = hovered {
            let comps = inv.build_stack_display_components(st, dur, advanced_tooltips_f3h);
            draw_rich_item_tooltip(tex_out, top_out, cursor_ndc, inv, &comps, safe_aspect);
        }
    }

    hitboxes
}
