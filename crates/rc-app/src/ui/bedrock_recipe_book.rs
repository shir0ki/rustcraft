//! Vanilla 26.4.1 / Bedrock-unified Recipe Book & Console Gamepad Legend Bar.
//!
//! N24 (v193): Protocol-synced recipe book (`RecipeBookAdd`, `RecipeBookRemove`,
//! `RecipeBookSettings`), category tab filtering, craftable-only toggle, Chinese/English/Pinyin
//! name search, and 1-click `PlaceRecipe { window_id, recipe_id, make_all }`.

use crate::inventory::PlayerInventory;
use crate::renderer::{HudTexVertex, HudVertex, push_inventory_item_icon, push_tiled_gui_sprite};
use crate::ui::font::{draw_text_centered, draw_text_left, draw_text_right, push_rect};
use crate::ui::theme::vanilla_gui_px;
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

    pub fn from_protocol_category(category_id: i32) -> Self {
        match category_id {
            0 => Self::Construction, // crafting_building_blocks
            1 => Self::Items,        // crafting_redstone
            2 => Self::Equipment,    // crafting_equipment
            3 => Self::Nature,       // crafting_misc / food
            _ => Self::Items,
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
    pub en_id: &'static str,
    pub pinyin: &'static str,
    pub pinyin_abbr: &'static str,
    pub category: RecipeCategory,
    pub ingredients: &'static str,
    pub craft_idx: usize,
}

pub const BEDROCK_RECIPES: &[BedrockRecipeEntry] = &[
    BedrockRecipeEntry {
        id: 1,
        name: "橡木木板 x4",
        en_id: "oak_planks",
        pinyin: "xiangmumuban",
        pinyin_abbr: "xmmb",
        category: RecipeCategory::Construction,
        ingredients: "1x 橡木原木",
        craft_idx: 0,
    },
    BedrockRecipeEntry {
        id: 2,
        name: "工作台",
        en_id: "crafting_table",
        pinyin: "gongzuotai",
        pinyin_abbr: "gzt",
        category: RecipeCategory::Construction,
        ingredients: "4x 木板",
        craft_idx: 2,
    },
    BedrockRecipeEntry {
        id: 3,
        name: "箱子",
        en_id: "chest",
        pinyin: "xiangzi",
        pinyin_abbr: "xz",
        category: RecipeCategory::Construction,
        ingredients: "8x 木板",
        craft_idx: 5,
    },
    BedrockRecipeEntry {
        id: 4,
        name: "熔炉",
        en_id: "furnace",
        pinyin: "ronglu",
        pinyin_abbr: "rl",
        category: RecipeCategory::Construction,
        ingredients: "8x 圆石",
        craft_idx: 4,
    },
    BedrockRecipeEntry {
        id: 5,
        name: "木镐",
        en_id: "wooden_pickaxe",
        pinyin: "mugao",
        pinyin_abbr: "mg",
        category: RecipeCategory::Equipment,
        ingredients: "3x 木板 + 2x 木棍",
        craft_idx: 8,
    },
    BedrockRecipeEntry {
        id: 6,
        name: "石镐",
        en_id: "stone_pickaxe",
        pinyin: "shigao",
        pinyin_abbr: "sg",
        category: RecipeCategory::Equipment,
        ingredients: "3x 圆石 + 2x 木棍",
        craft_idx: 9,
    },
    BedrockRecipeEntry {
        id: 7,
        name: "铁剑",
        en_id: "iron_sword",
        pinyin: "tiejian",
        pinyin_abbr: "tj",
        category: RecipeCategory::Equipment,
        ingredients: "2x 铁锭 + 1x 木棍",
        craft_idx: 15,
    },
    BedrockRecipeEntry {
        id: 8,
        name: "钻石剑",
        en_id: "diamond_sword",
        pinyin: "zuanshijian",
        pinyin_abbr: "zsj",
        category: RecipeCategory::Equipment,
        ingredients: "2x 钻石 + 1x 木棍",
        craft_idx: 16,
    },
    BedrockRecipeEntry {
        id: 9,
        name: "木棍 x4",
        en_id: "stick",
        pinyin: "mugun",
        pinyin_abbr: "mg",
        category: RecipeCategory::Items,
        ingredients: "2x 木板",
        craft_idx: 1,
    },
    BedrockRecipeEntry {
        id: 10,
        name: "火把 x4",
        en_id: "torch",
        pinyin: "huoba",
        pinyin_abbr: "hb",
        category: RecipeCategory::Items,
        ingredients: "1x 煤炭 + 1x 木棍",
        craft_idx: 3,
    },
    BedrockRecipeEntry {
        id: 11,
        name: "面包",
        en_id: "bread",
        pinyin: "mianbao",
        pinyin_abbr: "mb",
        category: RecipeCategory::Nature,
        ingredients: "3x 小麦",
        craft_idx: 7,
    },
];

/// N24 (v193): Server-unlocked recipe entry synchronized via `RecipeBookAdd` / `RecipeBookRemove`.
#[derive(Clone, Debug)]
pub struct SyncedRecipeEntry {
    pub display_id: i32,
    pub category: RecipeCategory,
    pub result_item_id: Option<i32>,
    pub highlight: bool,
}

/// Unified renderable recipe item combining server-synced recipes and built-in recipe metadata.
#[derive(Clone, Debug)]
pub struct VisibleRecipeItem {
    pub recipe_id: i32,
    pub craft_idx: Option<usize>,
    pub catalog_idx: Option<usize>,
    pub title: String,
    pub subtitle: String,
    pub craftable: bool,
}

#[derive(Clone, Debug)]
pub struct BedrockRecipeBookState {
    pub category: RecipeCategory,
    pub craftable_only: bool,
    pub cursor: usize,
    pub open: bool,
    pub search_query: String,
    pub search_focused: bool,
    pub synced_recipes: Vec<SyncedRecipeEntry>,
    pub furnace_open: bool,
    pub furnace_filtered: bool,
    pub blast_furnace_open: bool,
    pub blast_furnace_filtered: bool,
    pub smoker_open: bool,
    pub smoker_filtered: bool,
}

impl Default for BedrockRecipeBookState {
    fn default() -> Self {
        Self {
            category: RecipeCategory::Construction,
            craftable_only: false,
            cursor: 0,
            open: true,
            search_query: String::new(),
            search_focused: false,
            synced_recipes: Vec::new(),
            furnace_open: false,
            furnace_filtered: false,
            blast_furnace_open: false,
            blast_furnace_filtered: false,
            smoker_open: false,
            smoker_filtered: false,
        }
    }
}

/// Match query against Chinese name, English ID/name, full Pinyin, or Pinyin initials.
pub fn matches_recipe_query(
    query: &str,
    zh_name: &str,
    en_id: &str,
    pinyin: &str,
    pinyin_abbr: &str,
) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    zh_name.to_lowercase().contains(&q)
        || en_id.to_ascii_lowercase().contains(&q)
        || en_id.replace('_', " ").to_ascii_lowercase().contains(&q)
        || (!pinyin.is_empty() && pinyin.contains(&q))
        || (!pinyin_abbr.is_empty() && pinyin_abbr.contains(&q))
}

impl BedrockRecipeBookState {
    /// N24: Apply S2C `RecipeBookAdd` packet; returns count of newly unlocked notification recipes.
    pub fn apply_recipe_book_add(
        &mut self,
        entries: &[rc_proto::RecipeBookEntry],
        replace: bool,
    ) -> usize {
        if replace {
            self.synced_recipes.clear();
        }
        let mut notify_count = 0usize;
        for e in entries {
            if e.show_notification {
                notify_count += 1;
            }
            let cat = RecipeCategory::from_protocol_category(e.category_id);
            if let Some(existing) = self
                .synced_recipes
                .iter_mut()
                .find(|r| r.display_id == e.display_id)
            {
                existing.category = cat;
                existing.result_item_id = e.result_item_id;
                existing.highlight = e.highlight;
            } else {
                self.synced_recipes.push(SyncedRecipeEntry {
                    display_id: e.display_id,
                    category: cat,
                    result_item_id: e.result_item_id,
                    highlight: e.highlight,
                });
            }
        }
        notify_count
    }

    /// N24: Apply S2C `RecipeBookRemove` packet.
    pub fn apply_recipe_book_remove(&mut self, display_ids: &[i32]) {
        if display_ids.is_empty() {
            return;
        }
        self.synced_recipes
            .retain(|r| !display_ids.contains(&r.display_id));
    }

    /// N24: Apply S2C `RecipeBookSettings` packet.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_recipe_book_settings(
        &mut self,
        crafting_open: bool,
        crafting_filtered: bool,
        furnace_open: bool,
        furnace_filtered: bool,
        blast_furnace_open: bool,
        blast_furnace_filtered: bool,
        smoker_open: bool,
        smoker_filtered: bool,
    ) {
        self.open = crafting_open;
        self.craftable_only = crafting_filtered;
        self.furnace_open = furnace_open;
        self.furnace_filtered = furnace_filtered;
        self.blast_furnace_open = blast_furnace_open;
        self.blast_furnace_filtered = blast_furnace_filtered;
        self.smoker_open = smoker_open;
        self.smoker_filtered = smoker_filtered;
    }

    pub fn visible_recipes(&self) -> Vec<&'static BedrockRecipeEntry> {
        let searching = !self.search_query.trim().is_empty();
        BEDROCK_RECIPES
            .iter()
            .filter(|r| {
                (searching || r.category == self.category)
                    && matches_recipe_query(
                        &self.search_query,
                        r.name,
                        r.en_id,
                        r.pinyin,
                        r.pinyin_abbr,
                    )
            })
            .collect()
    }

    pub fn visible_items_for(&self, inv: &PlayerInventory) -> Vec<VisibleRecipeItem> {
        let searching = !self.search_query.trim().is_empty();
        if !self.synced_recipes.is_empty() {
            let mut out = Vec::new();
            for sr in &self.synced_recipes {
                if !searching && sr.category != self.category {
                    continue;
                }
                let cat_idx = sr.result_item_id.and_then(|id| {
                    let u = id.max(0) as usize;
                    (u < inv.catalog.len()).then_some(u)
                });
                let (en_id, display_name) = cat_idx
                    .and_then(|ci| inv.catalog.get(ci))
                    .map(|d| (d.id, d.name))
                    .unwrap_or(("", "Server Recipe"));
                let matched_builtin = BEDROCK_RECIPES.iter().find(|b| b.en_id == en_id);
                let zh_title = matched_builtin.map_or(display_name, |b| b.name);
                let pinyin = matched_builtin.map_or("", |b| b.pinyin);
                let pinyin_abbr = matched_builtin.map_or("", |b| b.pinyin_abbr);
                if !matches_recipe_query(&self.search_query, zh_title, en_id, pinyin, pinyin_abbr) {
                    continue;
                }
                let craft_idx = matched_builtin.map(|b| b.craft_idx);
                let craftable = craft_idx.map_or(true, |ci| inv.can_craft_idx(ci));
                if self.craftable_only && !craftable {
                    continue;
                }
                out.push(VisibleRecipeItem {
                    recipe_id: sr.display_id,
                    craft_idx,
                    catalog_idx: cat_idx
                        .or_else(|| craft_idx.and_then(|ci| inv.recipe_output_catalog_idx(ci))),
                    title: zh_title.to_owned(),
                    subtitle: matched_builtin
                        .map(|b| b.ingredients.to_owned())
                        .unwrap_or_else(|| format!("配方 #{}", sr.display_id)),
                    craftable,
                });
            }
            if !out.is_empty() || searching {
                return out;
            }
        }

        BEDROCK_RECIPES
            .iter()
            .filter(|r| {
                (searching || r.category == self.category)
                    && (!self.craftable_only || inv.can_craft_idx(r.craft_idx))
                    && matches_recipe_query(
                        &self.search_query,
                        r.name,
                        r.en_id,
                        r.pinyin,
                        r.pinyin_abbr,
                    )
            })
            .map(|r| VisibleRecipeItem {
                recipe_id: r.id,
                craft_idx: Some(r.craft_idx),
                catalog_idx: inv.recipe_output_catalog_idx(r.craft_idx),
                title: r.name.to_owned(),
                subtitle: r.ingredients.to_owned(),
                craftable: inv.can_craft_idx(r.craft_idx),
            })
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
    let gp = vanilla_gui_px();
    let inv_px = gp / safe_aspect;
    let inv_py = gp;

    // Align right edge flush beside the 176x166 Survival Inventory panel (`-88 * inv_px`)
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
            let bg = if active {
                [0.76, 0.76, 0.76, 0.98]
            } else {
                [0.54, 0.54, 0.54, 0.95]
            };
            push_rect(bg_out, tx0, ty0, tx1, ty1, bg);
        }
        let icon_s = 16.0;
        let ix0 = tx0 + if active { 9.0 * px } else { 11.0 * px };
        let iy0 = ty0 + 5.5 * py;
        if let Some(cat_idx) = inv.recipe_output_catalog_idx(tab_icons[i]) {
            push_inventory_item_icon(
                tex_out,
                ix0,
                iy0,
                ix0 + icon_s * px,
                iy0 + icon_s * py,
                inv,
                cat_idx,
                false,
            );
        }
        hitboxes.push(UiHitbox {
            x0: tx0,
            y0: ty0,
            x1: x0 + 2.0 * px,
            y1: ty1,
            action: UiAction::RecipeBookCategory(i),
        });
    }

    // 2. Official 147x166 Recipe Book Panel (`assets/minecraft/textures/gui/recipe_book.png`)
    if let Some(ref spr) = inv.hud_sprites.recipe_book_panel {
        push_tiled_gui_sprite(tex_out, x0, y0, x1, y1, spr, [1.0; 3]);
    } else {
        push_rect(bg_out, x0, y0, x1, y1, [0.78, 0.78, 0.78, 0.98]);
    }

    // Search input bar (`u=25..106, v=13..27`) supporting Chinese / English / Pinyin filter
    let sb_x0 = gx(25.0);
    let sb_x1 = gx(106.0);
    let sb_y1 = gy(13.0);
    let sb_y0 = gy(27.0);
    if state.search_focused {
        push_rect(
            top_out,
            sb_x0,
            sb_y0,
            sb_x1,
            sb_y1,
            [0.12, 0.16, 0.22, 0.55],
        );
    }
    let header_title = if !state.search_query.is_empty() {
        if state.search_focused {
            format!("{}_", state.search_query)
        } else {
            state.search_query.clone()
        }
    } else if state.search_focused {
        "输入中/英/拼音_".to_owned()
    } else {
        format!("搜 {} · 拼音", state.category.label())
    };
    draw_text_left(
        top_out,
        &header_title,
        gx(27.0),
        gy(20.0),
        0.0038,
        safe_aspect,
        if state.search_query.is_empty() && !state.search_focused {
            [0.78, 0.80, 0.82, 0.92]
        } else {
            [1.0, 1.0, 0.92, 1.0]
        },
    );
    hitboxes.push(UiHitbox {
        x0: sb_x0,
        y0: sb_y0,
        x1: sb_x1,
        y1: sb_y1,
        action: UiAction::RecipeBookFocusSearch,
    });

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
            bg_out,
            fx0,
            fy0,
            fx1,
            fy1,
            if state.craftable_only {
                [0.22, 0.62, 0.34, 0.96]
            } else {
                [0.36, 0.36, 0.36, 0.96]
            },
        );
    }
    hitboxes.push(UiHitbox {
        x0: fx0,
        y0: fy0,
        x1: fx1,
        y1: fy1,
        action: UiAction::RecipeBookToggleCraftable,
    });

    // 4. Official 5x4 Recipe Grid (`slot_craftable.png` / `slot_uncraftable.png`, 25x25 at u=11, v=31)
    let recipes = state.visible_items_for(inv);
    if recipes.is_empty() {
        draw_text_centered(
            top_out,
            if state.search_query.is_empty() {
                "暂无可合成配方"
            } else {
                "未找到匹配配方"
            },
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
            let slot_spr = if r.craftable {
                inv.hud_sprites.recipe_book_slot_craftable.as_ref()
            } else {
                inv.hud_sprites.recipe_book_slot_uncraftable.as_ref()
            };
            if let Some(spr) = slot_spr {
                let tint = if i == sel_idx {
                    [1.0, 1.0, 1.0]
                } else {
                    [0.94, 0.94, 0.94]
                };
                push_tiled_gui_sprite(tex_out, sx0, sy0, sx1, sy1, spr, tint);
            } else {
                let c = if r.craftable {
                    [0.55, 0.55, 0.55, 0.95]
                } else {
                    [0.58, 0.28, 0.28, 0.95]
                };
                push_rect(bg_out, sx0, sy0, sx1, sy1, c);
            }
            if let Some(cat_idx) = r.catalog_idx {
                let pad_x = 4.5 * px;
                let pad_y = 4.5 * py;
                push_inventory_item_icon(
                    tex_out,
                    sx0 + pad_x,
                    sy0 + pad_y,
                    sx1 - pad_x,
                    sy1 - pad_y,
                    inv,
                    cat_idx,
                    false,
                );
            }
            hitboxes.push(UiHitbox {
                x0: sx0,
                y0: sy0,
                x1: sx1,
                y1: sy1,
                action: UiAction::PlaceServerRecipe {
                    recipe_id: r.recipe_id,
                    craft_idx: r.craft_idx,
                    make_all: false,
                },
            });
        }

        if let Some(sel) = recipes.get(sel_idx) {
            draw_text_centered(
                top_out,
                &sel.title,
                (x0 + x1) * 0.5,
                gy(142.0),
                0.0040,
                safe_aspect,
                [1.0, 1.0, 1.0, 1.0],
            );
            draw_text_centered(
                top_out,
                &sel.subtitle,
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
        ScreenState::Chest => ("[A] 拿取  [X] 快速移动", "[十字键] 槽位  [B] 关闭"),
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
    draw_text_left(
        out,
        left_prompt,
        -0.97,
        (y0 + y1) * 0.5,
        0.0035,
        safe_aspect,
        [0.92, 0.97, 0.94, 0.96],
    );
    draw_text_right(
        out,
        right_prompt,
        0.97,
        (y0 + y1) * 0.5,
        0.0035,
        safe_aspect,
        [0.92, 0.97, 0.94, 0.96],
    );
}
