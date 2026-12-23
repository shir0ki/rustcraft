//! Bedrock Edition-style Recipe Book & Console Gamepad Legend Bar.
//!
//! Replaces Java's cramped 3x3 manual grid workflow with Bedrock's clean,
//! category-tabbed, gamepad-and-touch-friendly Recipe Book:
//! - 4 Bedrock tabs (`CONSTRUCTION`, `EQUIPMENT`, `ITEMS`, `NATURE`) via click or `LB`/`RB`
//! - Instant `Craftable Only` filter (`Y` on gamepad)
//! - D-pad / Stick grid cursor with 1-press `[A]` Craft 1 & `[X]` Craft All
//! - Iconic Bedrock bottom-edge controller button prompt pills whenever a gamepad is active.

#![allow(dead_code)]

use crate::inventory::PlayerInventory;
use crate::renderer::{HudTexVertex, HudVertex, push_inventory_item_icon, push_tiled_gui_sprite};
use crate::ui::font::{draw_text_centered, draw_text_left, draw_text_right, push_rect};
use crate::ui::theme::VANILLA_GUI_PX;
use crate::ui::{ScreenState, UiAction, UiHitbox};

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RecipeCategory {
    Construction,
    Equipment,
    Items,
    Nature,
}

impl RecipeCategory {
    pub const ALL: [Self; 4] = [
        Self::Construction,
        Self::Equipment,
        Self::Items,
        Self::Nature,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Construction => "建筑",
            Self::Equipment => "装备",
            Self::Items => "物品",
            Self::Nature => "自然",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Construction => Self::Equipment,
            Self::Equipment => Self::Items,
            Self::Items => Self::Nature,
            Self::Nature => Self::Construction,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Construction => Self::Nature,
            Self::Equipment => Self::Construction,
            Self::Items => Self::Equipment,
            Self::Nature => Self::Items,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BedrockRecipeEntry {
    pub id: i32,
    pub name: &'static str,
    pub category: RecipeCategory,
    pub ingredients: &'static str,
    pub accent_rgb: [f32; 3],
    pub craft_idx: usize,
}

pub const BEDROCK_RECIPES: &[BedrockRecipeEntry] = &[
    BedrockRecipeEntry { id: 1, name: "橡木木板 x4", category: RecipeCategory::Construction, ingredients: "1x 橡木原木", accent_rgb: [0.76, 0.58, 0.36], craft_idx: 0 },
    BedrockRecipeEntry { id: 2, name: "工作台", category: RecipeCategory::Construction, ingredients: "4x 木板", accent_rgb: [0.68, 0.45, 0.25], craft_idx: 2 },
    BedrockRecipeEntry { id: 3, name: "箱子", category: RecipeCategory::Construction, ingredients: "8x 木板", accent_rgb: [0.72, 0.50, 0.22], craft_idx: 5 },
    BedrockRecipeEntry { id: 4, name: "熔炉", category: RecipeCategory::Construction, ingredients: "8x 圆石", accent_rgb: [0.55, 0.56, 0.58], craft_idx: 4 },
    BedrockRecipeEntry { id: 5, name: "木镐", category: RecipeCategory::Equipment, ingredients: "3x 木板 + 2x 木棍", accent_rgb: [0.70, 0.52, 0.30], craft_idx: 8 },
    BedrockRecipeEntry { id: 6, name: "石镐", category: RecipeCategory::Equipment, ingredients: "3x 圆石 + 2x 木棍", accent_rgb: [0.58, 0.60, 0.62], craft_idx: 9 },
    BedrockRecipeEntry { id: 7, name: "铁剑", category: RecipeCategory::Equipment, ingredients: "2x 铁锭 + 1x 木棍", accent_rgb: [0.74, 0.76, 0.80], craft_idx: 15 },
    BedrockRecipeEntry { id: 8, name: "钻石剑", category: RecipeCategory::Equipment, ingredients: "2x 钻石 + 1x 木棍", accent_rgb: [0.32, 0.82, 0.88], craft_idx: 16 },
    BedrockRecipeEntry { id: 9, name: "木棍 x4", category: RecipeCategory::Items, ingredients: "2x 木板", accent_rgb: [0.60, 0.44, 0.26], craft_idx: 1 },
    BedrockRecipeEntry { id: 10, name: "火把 x4", category: RecipeCategory::Items, ingredients: "1x 煤炭 + 1x 木棍", accent_rgb: [0.98, 0.80, 0.28], craft_idx: 3 },
    BedrockRecipeEntry { id: 11, name: "面包", category: RecipeCategory::Nature, ingredients: "3x 小麦", accent_rgb: [0.85, 0.66, 0.32], craft_idx: 7 },
];

#[derive(Clone, Debug)]
pub struct BedrockRecipeBookState {
    pub category: RecipeCategory,
    pub craftable_only: bool,
    pub cursor: usize,
    pub open: bool,
}

impl Default for BedrockRecipeBookState {
    fn default() -> Self {
        Self {
            category: RecipeCategory::Construction,
            craftable_only: false,
            cursor: 0,
            open: true,
        }
    }
}

impl BedrockRecipeBookState {
    pub fn visible_recipes(&self) -> Vec<&'static BedrockRecipeEntry> {
        BEDROCK_RECIPES
            .iter()
            .filter(|r| r.category == self.category)
            .collect()
    }

    pub fn visible_recipes_for(&self, inv: &PlayerInventory) -> Vec<&'static BedrockRecipeEntry> {
        BEDROCK_RECIPES
            .iter()
            .filter(|r| r.category == self.category && (!self.craftable_only || inv.can_craft_idx(r.craft_idx)))
            .collect()
    }

    pub fn selected_recipe(&self) -> Option<&'static BedrockRecipeEntry> {
        let list = self.visible_recipes();
        if list.is_empty() {
            None
        } else {
            Some(list[self.cursor % list.len()])
        }
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let len = self.visible_recipes().len().max(1) as isize;
        self.cursor = ((self.cursor as isize + delta).rem_euclid(len)) as usize;
    }

    pub fn next_category(&mut self) {
        self.category = self.category.next();
        self.cursor = 0;
    }

    pub fn prev_category(&mut self) {
        self.category = self.category.prev();
        self.cursor = 0;
    }
}

/// Render the official Vanilla 26.4.1 Recipe Book panel on the left side of Inventory / CraftingTable.
pub fn append_bedrock_recipe_book(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    aspect: f32,
    state: &BedrockRecipeBookState,
    inv: &PlayerInventory,
) {
    if !state.open {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let gp = VANILLA_GUI_PX;
    let inv_px = gp / safe_aspect;
    let inv_py = gp;

    // Align right edge flush beside the 176x166 Survival Inventory panel (`-88 * inv_px`)
    // and scale cleanly so both the 147x166 book and 35x27 left tabs stay 100% on-screen.
    let inv_left = -88.0 * inv_px;
    let inv_cy = 4.0 * inv_py;
    let max_total_w = (inv_left - 2.0 * inv_px - (-0.985)).max(0.30);
    let natural_px = inv_px;
    let fit_px = max_total_w / (147.0 + 30.0);
    let px = natural_px.min(fit_px);
    let py = px * safe_aspect;

    let panel_w = 147.0 * px;
    let panel_h = 166.0 * py;
    let x1 = inv_left - 3.0 * inv_px;
    let x0 = x1 - panel_w;
    let y1 = inv_cy + panel_h * 0.5;
    let y0 = inv_cy - panel_h * 0.5;

    let gx = |u: f32| x0 + u * px;
    let gy = |v: f32| y1 - v * py;

    // 1. Official 4 left bookmark tabs (`tab.png` / `tab_selected.png`, 35x27)
    let tab_icons: [usize; 4] = [0, 15, 3, 7]; // Oak Planks, Iron Sword, Torch, Bread
    for (i, cat) in RecipeCategory::ALL.iter().enumerate() {
        let active = *cat == state.category;
        let ty1 = gy(3.0 + i as f32 * 27.0);
        let ty0 = ty1 - 27.0 * py;
        let tx1 = x0 + if active { 4.0 * px } else { 2.0 * px };
        let tx0 = tx1 - 35.0 * px;
        let tab_spr = if active {
            inv.hud_sprites.recipe_book_tab_selected.as_ref()
        } else {
            inv.hud_sprites.recipe_book_tab.as_ref()
        };
        if let Some(spr) = tab_spr {
            push_tiled_gui_sprite(tex_out, tx0, ty0, tx1, ty1, spr, [1.0; 3]);
        } else {
            let bg = if active { [0.76, 0.76, 0.76, 0.98] } else { [0.54, 0.54, 0.54, 0.95] };
            push_rect(bg_out, tx0, ty0, tx1, ty1, bg);
        }
        // Draw real Minecraft item icon on the bookmark tab
        let icon_s = 16.0;
        let ix0 = tx0 + if active { 9.0 * px } else { 11.0 * px };
        let iy0 = ty0 + 5.5 * py;
        if let Some(cat_idx) = inv.recipe_output_catalog_idx(tab_icons[i]) {
            push_inventory_item_icon(tex_out, ix0, iy0, ix0 + icon_s * px, iy0 + icon_s * py, inv, cat_idx, false);
        }
        hitboxes.push(UiHitbox {
            x0: tx0, y0: ty0, x1: x0 + 2.0 * px, y1: ty1,
            action: UiAction::RecipeBookCategory(i),
        });
    }

    // 2. Official 147x166 Recipe Book Panel (`assets/minecraft/textures/gui/recipe_book.png`)
    if let Some(ref spr) = inv.hud_sprites.recipe_book_panel {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0; 3]);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.78, 0.78, 0.78, 0.98]);
    }

    // Category title inside the top search bar region (`u=25..106, v=13..27`)
    let header_title = format!("配方 · {}", state.category.label());
    draw_text_left(
        top_out,
        &header_title,
        gx(27.0),
        gy(20.0),
        0.0040,
        safe_aspect,
        [0.95, 0.95, 0.95, 1.0],
    );

    // 3. Official Craftable-Only Filter Toggle (`filter_enabled.png` / `filter_disabled.png`, 26x16 at u=110, v=12)
    let fx0 = gx(110.0);
    let fx1 = gx(136.0);
    let fy1 = gy(12.0);
    let fy0 = gy(28.0);
    let filter_spr = if state.craftable_only {
        inv.hud_sprites.recipe_book_filter_enabled.as_ref()
    } else {
        inv.hud_sprites.recipe_book_filter_disabled.as_ref()
    };
    if let Some(spr) = filter_spr {
        push_tiled_gui_sprite(tex_out, fx0, fy0, fx1, fy1, spr, [1.0; 3]);
    } else {
        push_rect(
            bg_out, fx0, fy0, fx1, fy1,
            if state.craftable_only { [0.22, 0.62, 0.34, 0.96] } else { [0.36, 0.36, 0.36, 0.96] },
        );
    }
    hitboxes.push(UiHitbox {
        x0: fx0, y0: fy0, x1: fx1, y1: fy1,
        action: UiAction::RecipeBookToggleCraftable,
    });

    // 4. Official 5x4 Recipe Grid (`slot_craftable.png` / `slot_uncraftable.png`, 25x25 at u=11, v=31)
    let recipes = state.visible_recipes_for(inv);
    if recipes.is_empty() {
        draw_text_centered(
            top_out,
            "暂无可合成配方",
            (x0 + x1) * 0.5,
            gy(82.0),
            0.0042,
            safe_aspect,
            [0.85, 0.85, 0.85, 0.95],
        );
    } else {
        let sel_idx = state.cursor % recipes.len();
        for (i, r) in recipes.iter().take(20).enumerate() {
            let col = (i % 5) as f32;
            let row = (i / 5) as f32;
            let sx0 = gx(11.0 + col * 25.0);
            let sx1 = sx0 + 25.0 * px;
            let sy1 = gy(31.0 + row * 25.0);
            let sy0 = sy1 - 25.0 * py;
            let craftable = inv.can_craft_idx(r.craft_idx);
            let slot_spr = if craftable {
                inv.hud_sprites.recipe_book_slot_craftable.as_ref()
            } else {
                inv.hud_sprites.recipe_book_slot_uncraftable.as_ref()
            };
            if let Some(spr) = slot_spr {
                let tint = if i == sel_idx { [1.0, 1.0, 1.0] } else { [0.94, 0.94, 0.94] };
                push_tiled_gui_sprite(tex_out, sx0, sy0, sx1, sy1, spr, tint);
            } else {
                let c = if craftable { [0.55, 0.55, 0.55, 0.95] } else { [0.58, 0.28, 0.28, 0.95] };
                push_rect(bg_out, sx0, sy0, sx1, sy1, c);
            }
            if let Some(cat_idx) = inv.recipe_output_catalog_idx(r.craft_idx) {
                let pad_x = 4.5 * px;
                let pad_y = 4.5 * py;
                push_inventory_item_icon(tex_out, sx0 + pad_x, sy0 + pad_y, sx1 - pad_x, sy1 - pad_y, inv, cat_idx, false);
            }
            hitboxes.push(UiHitbox {
                x0: sx0, y0: sy0, x1: sx1, y1: sy1,
                action: UiAction::CraftRecipe(r.craft_idx),
            });
        }

        // Selected recipe name + ingredients in the Vanilla bottom bar (`v=137..158`)
        if let Some(sel) = recipes.get(sel_idx) {
            draw_text_centered(
                top_out,
                sel.name,
                (x0 + x1) * 0.5,
                gy(142.0),
                0.0040,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            draw_text_centered(
                top_out,
                sel.ingredients,
                (x0 + x1) * 0.5,
                gy(153.0),
                0.0036,
                safe_aspect,
                [0.84, 0.88, 0.84, 0.96],
            );
        }
    }
}

/// Iconic Bedrock Edition console gamepad bottom button prompt bar.
pub fn append_bedrock_gamepad_legend(
    out: &mut Vec<HudVertex>,
    aspect: f32,
    screen: ScreenState,
    gamepad_connected: bool,
) {
    if !gamepad_connected {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let (left_prompt, right_prompt) = match screen {
        ScreenState::InGame => (
            "[A] 跳跃  [B] 丢弃  [Y] 背包  [RS] 视角",
            "[LB/RB] 快捷栏  [LT] 使用  [RT] 挖掘  [START] 暂停",
        ),
        ScreenState::Inventory | ScreenState::CraftingTable => (
            "[A] 合成 1 个  [X] 全部合成  [Y] 筛选",
            "[LB/RB] 分类  [十字键] 选择  [B] 关闭",
        ),
        ScreenState::Chest => (
            "[A] 拿取  [X] 快速移动",
            "[十字键] 槽位  [B] 关闭",
        ),
        ScreenState::Multiplayer => (
            "[A] 加入服务器  [Y] 刷新延迟",
            "[LB/RB] Java/基岩版  [B] 返回",
        ),
        _ => ("[A] 确认", "[B] 返回"),
    };

    let y0 = -0.99;
    let y1 = -0.93;
    push_rect(out, -0.99, y0, -0.10, y1, [0.06, 0.08, 0.11, 0.76]);
    push_rect(out, 0.06, y0, 0.99, y1, [0.06, 0.08, 0.11, 0.76]);
    draw_text_left(out, left_prompt, -0.97, (y0 + y1) * 0.5, 0.0035, safe_aspect, [0.92, 0.97, 0.94, 0.96]);
    draw_text_right(out, right_prompt, 0.97, (y0 + y1) * 0.5, 0.0035, safe_aspect, [0.92, 0.97, 0.94, 0.96]);
}
