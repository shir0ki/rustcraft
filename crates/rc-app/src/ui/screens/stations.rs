use crate::inventory::PlayerInventory;
use crate::renderer::{HudTexVertex, HudVertex, push_inventory_item_icon, push_tiled_gui_sprite};
use crate::ui::font::{
    draw_text_centered, draw_text_left, draw_text_right, push_rect,
};
use crate::ui::theme::{UiTheme, VANILLA_GUI_PX};
use crate::ui::{UiAction, UiHitbox};
use super::{maybe_push_slot_hover, push_java_bevel_panel};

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
                push_inventory_item_icon(tex_out, sx0, sy0, sx1, sy1, inv, st.catalog_idx, false);
                if st.count > 1 {
                    let txt = format!("{}", st.count);
                    draw_text_right(top_out, &txt, sx1 - 0.5 * px, sy0 + 2.5 * py, 0.0038, safe_aspect, [0.98, 0.98, 0.98, 1.0]);
                }
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
            hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: on_slot_action(slot_idx) });
        }
    }
    // 9 hotbar slots (u=8, v=142)
    for col in 0..9 {
        let sx0 = gx(8.0 + col as f32 * 18.0);
        let sy1 = gy(142.0);
        let sx1 = sx0 + 16.0 * px;
        let sy0 = sy1 - 16.0 * py;
        if let Some(st) = &inv.hotbar[col] {
            push_inventory_item_icon(tex_out, sx0, sy0, sx1, sy1, inv, st.catalog_idx, false);
            if st.count > 1 {
                let txt = format!("{}", st.count);
                draw_text_right(top_out, &txt, sx1 - 0.5 * px, sy0 + 2.5 * py, 0.0038, safe_aspect, [0.98, 0.98, 0.98, 1.0]);
            }
        }
        maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
        hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: on_slot_action(col) });
    }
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
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(48);
    let _ = theme;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = VANILLA_GUI_PX;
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
        push_tiled_gui_sprite(tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3]);
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_left(top_out, "合成", gx(29.0), gy(10.0), 0.0046, safe_aspect, hcol);
    draw_text_left(top_out, "物品栏", gx(8.0), gy(76.0), 0.0046, safe_aspect, hcol);

    // 3x3 crafting grid hover feedback (`u=30, v=17`)
    for row in 0..3 {
        for col in 0..3 {
            let sx0 = gx(30.0 + col as f32 * 18.0);
            let sy1 = gy(17.0 + row as f32 * 18.0);
            maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy1 - 16.0 * py, sx0 + 16.0 * px, sy1);
        }
    }
    // Output slot (`u=124, v=35`)
    let ox0 = gx(124.0);
    let oy1 = gy(35.0);
    maybe_push_slot_hover(top_out, cursor_ndc, ox0, oy1 - 16.0 * py, ox0 + 16.0 * px, oy1);

    draw_player_inventory_grid(
        tex_out, top_out, &mut hitboxes, inv, gx, gy, px, py, safe_aspect, cursor_ndc,
        |slot| if slot < 9 { UiAction::SelectHotbarSlot(slot) } else { UiAction::Noop },
    );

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
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(42);
    let _ = theme;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = VANILLA_GUI_PX;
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
        push_tiled_gui_sprite(tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3]);
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_centered(top_out, "熔炉", 0.0, gy(10.0), 0.0046, safe_aspect, hcol);
    draw_text_left(top_out, "物品栏", gx(8.0), gy(76.0), 0.0046, safe_aspect, hcol);

    // Input slot (`u=56, v=17`) -> click loads held smeltable
    let in_x0 = gx(56.0);
    let in_y1 = gy(17.0);
    let in_x1 = in_x0 + 16.0 * px;
    let in_y0 = in_y1 - 16.0 * py;
    if let Some(st) = inv.furnace.input.as_ref() {
        push_inventory_item_icon(tex_out, in_x0, in_y0, in_x1, in_y1, inv, st.catalog_idx, false);
        if st.count > 1 {
            draw_text_right(top_out, &format!("{}", st.count), in_x1 - 0.5 * px, in_y0 + 2.5 * py, 0.0038, safe_aspect, [0.98, 0.98, 0.98, 1.0]);
        }
    }
    maybe_push_slot_hover(top_out, cursor_ndc, in_x0, in_y0, in_x1, in_y1);
    hitboxes.push(UiHitbox { x0: in_x0, y0: in_y0, x1: in_x1, y1: in_y1, action: UiAction::FurnaceLoadInput });

    // Official lit flame progress (`u=56, v=36, 14x14`)
    let burn_r = inv.furnace.burn_ratio().clamp(0.0, 1.0);
    if burn_r > 0.01 {
        if let Some(ref spr) = inv.hud_sprites.furnace_lit_progress {
            let fy0 = gy(50.0);
            let fy1 = fy0 + 14.0 * py * burn_r;
            push_tiled_gui_sprite(tex_out, gx(56.0), fy0, gx(70.0), fy1, spr, [1.0; 3]);
        }
    }

    // Fuel slot (`u=56, v=53`) -> click loads held fuel
    let fl_x0 = gx(56.0);
    let fl_y1 = gy(53.0);
    let fl_x1 = fl_x0 + 16.0 * px;
    let fl_y0 = fl_y1 - 16.0 * py;
    if let Some(st) = inv.furnace.fuel.as_ref() {
        push_inventory_item_icon(tex_out, fl_x0, fl_y0, fl_x1, fl_y1, inv, st.catalog_idx, false);
        if st.count > 1 {
            draw_text_right(top_out, &format!("{}", st.count), fl_x1 - 0.5 * px, fl_y0 + 2.5 * py, 0.0038, safe_aspect, [0.98, 0.98, 0.98, 1.0]);
        }
    }
    maybe_push_slot_hover(top_out, cursor_ndc, fl_x0, fl_y0, fl_x1, fl_y1);
    hitboxes.push(UiHitbox { x0: fl_x0, y0: fl_y0, x1: fl_x1, y1: fl_y1, action: UiAction::FurnaceLoadFuel });

    // Official smelting arrow progress (`u=79, v=34, 24x16`)
    let smelt_r = inv.furnace.smelt_ratio().clamp(0.0, 1.0);
    if smelt_r > 0.01 {
        if let Some(ref spr) = inv.hud_sprites.furnace_burn_progress {
            let ax0 = gx(79.0);
            let ax1 = ax0 + 24.0 * px * smelt_r;
            push_tiled_gui_sprite(tex_out, ax0, gy(50.0), ax1, gy(34.0), spr, [1.0; 3]);
        }
    }

    // Output slot (`u=116, v=35`) -> click takes smelted output
    let out_x0 = gx(116.0);
    let out_y1 = gy(35.0);
    let out_x1 = out_x0 + 16.0 * px;
    let out_y0 = out_y1 - 16.0 * py;
    if let Some(st) = inv.furnace.output.as_ref() {
        push_inventory_item_icon(tex_out, out_x0, out_y0, out_x1, out_y1, inv, st.catalog_idx, false);
        if st.count > 1 {
            draw_text_right(top_out, &format!("{}", st.count), out_x1 - 0.5 * px, out_y0 + 2.5 * py, 0.0038, safe_aspect, [0.98, 0.98, 0.98, 1.0]);
        }
    }
    maybe_push_slot_hover(top_out, cursor_ndc, out_x0, out_y0, out_x1, out_y1);
    hitboxes.push(UiHitbox { x0: out_x0, y0: out_y0, x1: out_x1, y1: out_y1, action: UiAction::FurnaceTakeOutput });

    draw_player_inventory_grid(
        tex_out, top_out, &mut hitboxes, inv, gx, gy, px, py, safe_aspect, cursor_ndc,
        |slot| if slot < 9 { UiAction::SelectHotbarSlot(slot) } else { UiAction::Noop },
    );

    hitboxes
}

/// Authentic 1:1 Vanilla 26.4.1 27-slot Chest Container Screen (`textures/gui/container/shulker_box.png`, 176x166).
pub fn append_chest_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    chest_slots: Option<&[Option<crate::inventory::ItemStack>; 27]>,
    theme: UiTheme,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(64);
    let _ = theme;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = VANILLA_GUI_PX;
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
        push_tiled_gui_sprite(tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3]);
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_left(top_out, "箱子", gx(8.0), gy(10.0), 0.0046, safe_aspect, hcol);
    draw_text_left(top_out, "物品栏", gx(8.0), gy(76.0), 0.0046, safe_aspect, hcol);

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
                    push_inventory_item_icon(tex_out, sx0, sy0, sx1, sy1, inv, st.catalog_idx, false);
                    if st.count > 1 {
                        draw_text_right(top_out, &format!("{}", st.count), sx1 - 0.5 * px, sy0 + 2.5 * py, 0.0038, safe_aspect, [0.98, 0.98, 0.98, 1.0]);
                    }
                }
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
            hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::ChestTakeSlot(idx) });
        }
    }

    // Player inventory & hotbar slots (clicking hotbar stores held item into chest)
    draw_player_inventory_grid(
        tex_out, top_out, &mut hitboxes, inv, gx, gy, px, py, safe_aspect, cursor_ndc,
        |_| UiAction::ChestStoreHeld,
    );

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
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let _ = theme;
    let mut hitboxes = Vec::with_capacity(48);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = VANILLA_GUI_PX;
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
        push_tiled_gui_sprite(tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3]);
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_centered(top_out, "交易", gx(52.0), gy(10.0), 0.0044, safe_aspect, hcol);
    draw_text_centered(top_out, &format!("村民 · 绿宝石: {}", inv.count_item("emerald")), gx(186.0), gy(10.0), 0.0044, safe_aspect, hcol);
    draw_text_left(top_out, "物品栏", gx(108.0), gy(76.0), 0.0044, safe_aspect, hcol);

    // Left trade offer buttons (`u=5..93, v=18..158`, 20px per offer)
    for (i, offer) in crate::inventory::VILLAGER_TRADES.iter().enumerate().take(7) {
        let rx0 = gx(5.0);
        let rx1 = gx(93.0);
        let ry1 = gy(18.0 + i as f32 * 20.0);
        let ry0 = ry1 - 20.0 * py;
        let can = inv.mode == crate::inventory::GameMode::Creative || inv.count_item(offer.cost_id) >= offer.cost_qty as u32;
        let hov = cursor_ndc.0 >= rx0 && cursor_ndc.0 <= rx1 && cursor_ndc.1 >= ry0 && cursor_ndc.1 <= ry1;
        let style = if !can { crate::ui::theme::ButtonStyle::Disabled } else { crate::ui::theme::ButtonStyle::Normal };
        super::push_vanilla_button_9slice(
            UiTheme::Java, bg_out, tex_out, top_out, &mut hitboxes,
            rx0, ry0, rx1, ry1,
            offer.label, style, safe_aspect, hov, &inv.hud_sprites, UiAction::ExecuteTrade(i),
        );
    }

    // Player inventory on right side (`u=108, v=84`)
    let gx_inv = |u: f32| panel_x0 + (u + 100.0) * px;
    draw_player_inventory_grid(
        tex_out, top_out, &mut hitboxes, inv, gx_inv, gy, px, py, safe_aspect, cursor_ndc,
        |slot| if slot < 9 { UiAction::SelectHotbarSlot(slot) } else { UiAction::Noop },
    );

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
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let _ = theme;
    let mut hitboxes = Vec::with_capacity(48);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = VANILLA_GUI_PX;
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
        push_tiled_gui_sprite(tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3]);
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_centered(top_out, "酿造台", 0.0, gy(10.0), 0.0046, safe_aspect, hcol);
    let fuel_txt = if inv.brewing_stand.ingredient.is_some() {
        let pct = ((inv.brewing_stand.brew_secs / crate::inventory::BrewingStandState::BREW_DURATION_SECS) * 100.0)
            .clamp(0.0, 100.0) as u32;
        format!("燃料:{}/20 · 酿造中 {}%", inv.brewing_stand.fuel_uses, pct)
    } else {
        format!("燃料:{}/20", inv.brewing_stand.fuel_uses)
    };
    draw_text_left(top_out, &fuel_txt, gx(8.0), gy(24.0), 0.0038, safe_aspect, hcol);
    draw_text_left(top_out, "物品栏", gx(8.0), gy(76.0), 0.0046, safe_aspect, hcol);

    // Fuel bar (`u=60, v=44, w=18, h=4`) & Brew progress arrow (`u=97, v=16, w=9, h=28`)
    let fuel_frac = (inv.brewing_stand.fuel_uses as f32 / crate::inventory::BrewingStandState::MAX_FUEL_USES as f32).clamp(0.0, 1.0);
    if fuel_frac > 0.0 {
        push_rect(top_out, gx(60.0), gy(48.0), gx(60.0 + 18.0 * fuel_frac), gy(44.0), [0.98, 0.72, 0.14, 1.0]);
    }
    if inv.brewing_stand.ingredient.is_some() {
        let prog = (inv.brewing_stand.brew_secs / crate::inventory::BrewingStandState::BREW_DURATION_SECS).clamp(0.0, 1.0);
        push_rect(top_out, gx(97.0), gy(16.0 + 28.0 * prog), gx(106.0), gy(16.0), [0.95, 0.95, 0.95, 0.85]);
    }

    // 3 clickable bottle slots (`u=56,v=51`, `u=79,v=58`, `u=102,v=51`) + ingredient slot (`u=79,v=17`)
    let bottle_pos = [(56.0_f32, 51.0_f32), (79.0, 58.0), (102.0, 51.0), (79.0, 17.0)];
    for (i, &(u, v)) in bottle_pos.iter().enumerate() {
        let sx0 = gx(u);
        let sy1 = gy(v);
        let sx1 = sx0 + 16.0 * px;
        let sy0 = sy1 - 16.0 * py;
        maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
        if i < crate::inventory::BREW_RECIPES.len() {
            hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::BrewPotion(i) });
        }
    }

    draw_player_inventory_grid(
        tex_out, top_out, &mut hitboxes, inv, gx, gy, px, py, safe_aspect, cursor_ndc,
        |slot| if slot < 9 { UiAction::SelectHotbarSlot(slot) } else { UiAction::Noop },
    );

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
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let _ = theme;
    let mut hitboxes = Vec::with_capacity(44);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.0, 0.0, 0.0, 0.65]);

    let gp = VANILLA_GUI_PX;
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
        push_tiled_gui_sprite(tex_out, panel_x0, panel_y0, panel_x1, panel_y1, spr, [1.0; 3]);
    } else {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    let hcol = [0.251, 0.251, 0.251, 1.0];
    draw_text_left(top_out, "升级装备", gx(44.0), gy(18.0), 0.0046, safe_aspect, hcol);
    draw_text_left(top_out, "物品栏", gx(8.0), gy(76.0), 0.0046, safe_aspect, hcol);

    // Template (`u=8,v=48`), Equipment (`u=26,v=48`), Material (`u=44,v=48`), Output (`u=98,v=48`)
    for &u in &[8.0_f32, 26.0, 44.0, 98.0] {
        let sx0 = gx(u);
        let sy1 = gy(48.0);
        maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy1 - 16.0 * py, sx0 + 16.0 * px, sy1);
    }

    draw_player_inventory_grid(
        tex_out, top_out, &mut hitboxes, inv, gx, gy, px, py, safe_aspect, cursor_ndc,
        |slot| if slot < 9 { UiAction::SelectHotbarSlot(slot) } else { UiAction::Noop },
    );

    hitboxes
}
