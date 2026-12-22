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
use crate::renderer::HudVertex;
use crate::ui::font::{draw_text_centered, draw_text_left, draw_text_right, push_rect};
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
            Self::Construction => "BUILD",
            Self::Equipment => "GEAR",
            Self::Items => "ITEMS",
            Self::Nature => "NATURE",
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
    BedrockRecipeEntry { id: 1, name: "OAK PLANKS x4", category: RecipeCategory::Construction, ingredients: "1x OAK LOG", accent_rgb: [0.76, 0.58, 0.36], craft_idx: 0 },
    BedrockRecipeEntry { id: 2, name: "CRAFTING TABLE", category: RecipeCategory::Construction, ingredients: "4x PLANKS", accent_rgb: [0.68, 0.45, 0.25], craft_idx: 2 },
    BedrockRecipeEntry { id: 3, name: "CHEST", category: RecipeCategory::Construction, ingredients: "8x PLANKS", accent_rgb: [0.72, 0.50, 0.22], craft_idx: 3 },
    BedrockRecipeEntry { id: 4, name: "FURNACE", category: RecipeCategory::Construction, ingredients: "8x COBBLE", accent_rgb: [0.55, 0.56, 0.58], craft_idx: 4 },
    BedrockRecipeEntry { id: 5, name: "WOOD PICKAXE", category: RecipeCategory::Equipment, ingredients: "3x PLANK + 2x STICK", accent_rgb: [0.70, 0.52, 0.30], craft_idx: 5 },
    BedrockRecipeEntry { id: 6, name: "STONE PICKAXE", category: RecipeCategory::Equipment, ingredients: "3x COBBLE + 2x STICK", accent_rgb: [0.58, 0.60, 0.62], craft_idx: 6 },
    BedrockRecipeEntry { id: 7, name: "STONE SWORD", category: RecipeCategory::Equipment, ingredients: "2x COBBLE + 1x STICK", accent_rgb: [0.64, 0.66, 0.70], craft_idx: 7 },
    BedrockRecipeEntry { id: 8, name: "SHIELD", category: RecipeCategory::Equipment, ingredients: "6x PLANK + 1x IRON", accent_rgb: [0.52, 0.42, 0.30], craft_idx: 8 },
    BedrockRecipeEntry { id: 9, name: "STICKS x4", category: RecipeCategory::Items, ingredients: "2x PLANKS", accent_rgb: [0.60, 0.44, 0.26], craft_idx: 1 },
    BedrockRecipeEntry { id: 10, name: "TORCH x4", category: RecipeCategory::Items, ingredients: "1x COAL + 1x STICK", accent_rgb: [0.98, 0.80, 0.28], craft_idx: 9 },
    BedrockRecipeEntry { id: 11, name: "BREAD", category: RecipeCategory::Nature, ingredients: "3x WHEAT", accent_rgb: [0.85, 0.66, 0.32], craft_idx: 10 },
    BedrockRecipeEntry { id: 12, name: "RED BED", category: RecipeCategory::Nature, ingredients: "3x WOOL + 3x PLANK", accent_rgb: [0.86, 0.24, 0.22], craft_idx: 11 },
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

/// Render the Bedrock-style Recipe Book panel on the left side of Inventory / CraftingTable.
pub fn append_bedrock_recipe_book(
    out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    aspect: f32,
    state: &BedrockRecipeBookState,
    inv: &PlayerInventory,
) {
    if !state.open {
        return;
    }
    let safe_aspect = aspect.max(0.5);
    let x0 = -0.96;
    let x1 = -0.34;
    let y0 = -0.56;
    let y1 = 0.62;

    // Bedrock OreUI dark slate panel with emerald top trim
    push_rect(out, x0, y0, x1, y1, [0.11, 0.12, 0.14, 0.94]);
    push_rect(out, x0, y1 - 0.012, x1, y1, [0.22, 0.78, 0.42, 0.96]);
    draw_text_left(out, "RECIPE BOOK", x0 + 0.024, y1 - 0.055, 0.0056, safe_aspect, [0.96, 0.98, 1.0, 1.0]);

    // Craftable-Only toggle pill (clickable)
    let filt_lbl = if state.craftable_only { "[Y] CRAFTABLE" } else { "[Y] ALL" };
    let fx0 = x1 - 0.24;
    let fy0 = y1 - 0.082;
    let fy1 = y1 - 0.026;
    push_rect(
        out,
        fx0,
        fy0,
        x1 - 0.016,
        fy1,
        if state.craftable_only { [0.16, 0.42, 0.26, 0.92] } else { [0.18, 0.20, 0.24, 0.88] },
    );
    draw_text_right(
        out,
        filt_lbl,
        x1 - 0.024,
        y1 - 0.055,
        0.0040,
        safe_aspect,
        if state.craftable_only { [0.35, 0.92, 0.52, 1.0] } else { [0.72, 0.78, 0.84, 0.92] },
    );
    hitboxes.push(UiHitbox {
        x0: fx0, y0: fy0,
        x1: x1 - 0.016, y1: fy1,
        action: UiAction::RecipeBookToggleCraftable,
    });

    // 4 Bedrock Category Tabs
    let tab_y1 = y1 - 0.10;
    let tab_y0 = tab_y1 - 0.075;
    let tab_w = (x1 - x0 - 0.04) / 4.0;
    for (i, cat) in RecipeCategory::ALL.iter().enumerate() {
        let tx0 = x0 + 0.02 + i as f32 * tab_w;
        let tx1 = tx0 + tab_w - 0.008;
        let active = *cat == state.category;
        let bg = if active { [0.20, 0.62, 0.36, 0.95] } else { [0.17, 0.19, 0.23, 0.90] };
        push_rect(out, tx0, tab_y0, tx1, tab_y1, bg);
        draw_text_centered(
            out,
            cat.label(),
            (tx0 + tx1) * 0.5,
            (tab_y0 + tab_y1) * 0.5,
            0.0038,
            safe_aspect,
            [0.98, 0.99, 1.0, 1.0],
        );
        hitboxes.push(UiHitbox {
            x0: tx0, y0: tab_y0,
            x1: tx1, y1: tab_y1,
            action: UiAction::RecipeBookCategory(i),
        });
    }

    // Large clickable / gamepad-selectable Bedrock recipe cards
    let recipes = state.visible_recipes_for(inv);
    let card_h = 0.145;
    let mut cy1 = tab_y0 - 0.028;
    if recipes.is_empty() {
        draw_text_centered(
            out,
            "NO CRAFTABLE RECIPES",
            (x0 + x1) * 0.5,
            (y0 + tab_y0) * 0.5,
            0.0042,
            safe_aspect,
            [0.65, 0.70, 0.76, 0.90],
        );
    }
    for (i, r) in recipes.iter().enumerate() {
        let cy0 = cy1 - card_h;
        if cy0 < y0 + 0.08 {
            break;
        }
        let craftable = inv.can_craft_idx(r.craft_idx);
        let selected = i == (state.cursor % recipes.len().max(1));
        let border = if selected {
            if craftable { [0.30, 0.92, 0.52, 0.98] } else { [0.78, 0.36, 0.34, 0.92] }
        } else if craftable {
            [0.24, 0.54, 0.36, 0.90]
        } else {
            [0.24, 0.27, 0.32, 0.75]
        };
        let card_bg = if craftable { [0.15, 0.17, 0.20, 0.96] } else { [0.12, 0.13, 0.15, 0.90] };
        push_rect(out, x0 + 0.02, cy0, x1 - 0.02, cy1, border);
        push_rect(out, x0 + 0.026, cy0 + 0.006, x1 - 0.026, cy1 - 0.006, card_bg);

        // Item icon swatch
        let sw = 0.062 / safe_aspect;
        push_rect(
            out,
            x0 + 0.04,
            (cy0 + cy1) * 0.5 - 0.036,
            x0 + 0.04 + sw,
            (cy0 + cy1) * 0.5 + 0.036,
            [r.accent_rgb[0], r.accent_rgb[1], r.accent_rgb[2], 0.98],
        );
        draw_text_left(out, r.name, x0 + 0.055 + sw, cy1 - 0.044, 0.0048, safe_aspect, [0.96, 0.98, 1.0, 1.0]);
        draw_text_left(out, r.ingredients, x0 + 0.055 + sw, cy0 + 0.042, 0.0036, safe_aspect, [0.68, 0.76, 0.82, 0.94]);

        hitboxes.push(UiHitbox {
            x0: x0 + 0.02, y0: cy0,
            x1: x1 - 0.02, y1: cy1,
            action: UiAction::CraftRecipe(r.craft_idx),
        });
        cy1 = cy0 - 0.018;
    }

    // Bottom hint row
    draw_text_centered(
        out,
        "[A/CLICK] CRAFT 1   [X/SHIFT] CRAFT ALL   [LB/RB] TAB",
        (x0 + x1) * 0.5,
        y0 + 0.036,
        0.0034,
        safe_aspect,
        [0.72, 0.84, 0.78, 0.92],
    );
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
            "[A] JUMP  [B] DROP  [Y] INV  [RS] F5",
            "[LB/RB] HOTBAR  [LT] USE  [RT] MINE  [START] PAUSE",
        ),
        ScreenState::Inventory | ScreenState::CraftingTable => (
            "[A] CRAFT 1  [X] CRAFT ALL  [Y] FILTER",
            "[LB/RB] CATEGORY  [DPAD] SELECT  [B] CLOSE",
        ),
        ScreenState::Chest => (
            "[A] TAKE  [X] QUICK MOVE",
            "[DPAD] SLOT  [B] CLOSE",
        ),
        ScreenState::Multiplayer => (
            "[A] JOIN SERVER  [Y] REFRESH PING",
            "[LB/RB] JAVA/BEDROCK  [B] BACK",
        ),
        _ => ("[A] CONFIRM", "[B] BACK"),
    };

    let y0 = -0.99;
    let y1 = -0.93;
    push_rect(out, -0.99, y0, -0.10, y1, [0.06, 0.08, 0.11, 0.76]);
    push_rect(out, 0.06, y0, 0.99, y1, [0.06, 0.08, 0.11, 0.76]);
    draw_text_left(out, left_prompt, -0.97, (y0 + y1) * 0.5, 0.0035, safe_aspect, [0.92, 0.97, 0.94, 0.96]);
    draw_text_right(out, right_prompt, 0.97, (y0 + y1) * 0.5, 0.0035, safe_aspect, [0.92, 0.97, 0.94, 0.96]);
}
