//! R58 (v58): Vanilla Advancements tree screen with clickable tabs, mouse-drag panning,
//! parent-child connector lines, gold/gray completion frames, and hover description tooltips.

use crate::assets::vanilla_ui_sprites::{draw_vanilla_button, draw_vanilla_panel};
use crate::inventory::HudSpriteTiles;
use crate::renderer::{HudTexVertex, HudVertex};
use crate::ui::font::{
    draw_text_centered, draw_text_fitted_centered, draw_text_fitted_left, push_rect,
};
use crate::ui::theme::UiTheme;
use crate::ui::vanilla_modals::VanillaModalState;
use crate::ui::{UiAction, UiHitbox};

pub struct AdvancementNodeSpec {
    pub id: &'static str,
    pub parent: Option<&'static str>,
    pub title: &'static str,
    pub desc: &'static str,
    pub grid_x: f32,
    pub grid_y: f32,
    pub is_goal: bool,
}

pub const ADVANCEMENT_TABS: [&str; 5] =
    ["Minecraft", "Nether", "The End", "Adventure", "Husbandry"];

pub fn advancement_nodes_for_tab(tab: usize) -> &'static [AdvancementNodeSpec] {
    match tab % 5 {
        0 => &[
            AdvancementNodeSpec {
                id: "minecraft:story/root",
                parent: None,
                title: "Minecraft",
                desc: "The heart and story of the game",
                grid_x: 0.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/mine_stone",
                parent: Some("minecraft:story/root"),
                title: "Stone Age",
                desc: "Mine stone with your new pickaxe",
                grid_x: 1.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/upgrade_tools",
                parent: Some("minecraft:story/mine_stone"),
                title: "Getting an Upgrade",
                desc: "Construct a better pickaxe",
                grid_x: 2.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/smelt_iron",
                parent: Some("minecraft:story/upgrade_tools"),
                title: "Acquire Hardware",
                desc: "Smelt an iron ingot",
                grid_x: 3.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/obtain_armor",
                parent: Some("minecraft:story/smelt_iron"),
                title: "Suit Up",
                desc: "Protect yourself with iron armor",
                grid_x: 4.0,
                grid_y: -1.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/iron_tools",
                parent: Some("minecraft:story/smelt_iron"),
                title: "Isn't It Iron Pick",
                desc: "Upgrade your pickaxe to iron",
                grid_x: 4.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/lava_bucket",
                parent: Some("minecraft:story/smelt_iron"),
                title: "Hot Stuff",
                desc: "Fill a bucket with lava",
                grid_x: 4.0,
                grid_y: 1.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/mine_diamond",
                parent: Some("minecraft:story/iron_tools"),
                title: "Diamonds!",
                desc: "Acquire diamonds",
                grid_x: 5.0,
                grid_y: 0.0,
                is_goal: true,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/form_obsidian",
                parent: Some("minecraft:story/lava_bucket"),
                title: "Ice Bucket Challenge",
                desc: "Obtain a block of obsidian",
                grid_x: 5.0,
                grid_y: 1.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:story/enter_the_nether",
                parent: Some("minecraft:story/form_obsidian"),
                title: "We Need to Go Deeper",
                desc: "Build, light and enter a Nether Portal",
                grid_x: 6.0,
                grid_y: 1.0,
                is_goal: true,
            },
        ],
        1 => &[
            AdvancementNodeSpec {
                id: "minecraft:nether/root",
                parent: None,
                title: "Nether",
                desc: "Bring summer clothes",
                grid_x: 0.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:nether/find_fortress",
                parent: Some("minecraft:nether/root"),
                title: "A Terrible Fortress",
                desc: "Break your way into a Nether Fortress",
                grid_x: 1.0,
                grid_y: -0.6,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:nether/obtain_blaze_rod",
                parent: Some("minecraft:nether/find_fortress"),
                title: "Into Fire",
                desc: "Relieve a Blaze of its rod",
                grid_x: 2.0,
                grid_y: -0.6,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:nether/brew_potion",
                parent: Some("minecraft:nether/obtain_blaze_rod"),
                title: "Local Brewery",
                desc: "Brew a potion",
                grid_x: 3.0,
                grid_y: -0.6,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:nether/find_bastion",
                parent: Some("minecraft:nether/root"),
                title: "Those Were the Days",
                desc: "Enter a Bastion Remnant",
                grid_x: 1.0,
                grid_y: 0.7,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:nether/obtain_ancient_debris",
                parent: Some("minecraft:nether/root"),
                title: "Hidden in the Depths",
                desc: "Obtain Ancient Debris",
                grid_x: 2.0,
                grid_y: 0.7,
                is_goal: true,
            },
        ],
        2 => &[
            AdvancementNodeSpec {
                id: "minecraft:end/root",
                parent: None,
                title: "The End",
                desc: "Or the beginning?",
                grid_x: 0.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:end/kill_dragon",
                parent: Some("minecraft:end/root"),
                title: "Free the End",
                desc: "Good luck",
                grid_x: 1.0,
                grid_y: 0.0,
                is_goal: true,
            },
            AdvancementNodeSpec {
                id: "minecraft:end/enter_end_gateway",
                parent: Some("minecraft:end/kill_dragon"),
                title: "Remote Getaway",
                desc: "Escape the island",
                grid_x: 2.0,
                grid_y: -0.5,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:end/find_end_city",
                parent: Some("minecraft:end/enter_end_gateway"),
                title: "The City at the End",
                desc: "Go on in, what could happen?",
                grid_x: 3.0,
                grid_y: -0.5,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:end/elytra",
                parent: Some("minecraft:end/find_end_city"),
                title: "Sky's the Limit",
                desc: "Find Elytra",
                grid_x: 4.0,
                grid_y: -0.5,
                is_goal: true,
            },
        ],
        3 => &[
            AdvancementNodeSpec {
                id: "minecraft:adventure/root",
                parent: None,
                title: "Adventure",
                desc: "Adventure, exploration and combat",
                grid_x: 0.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:adventure/kill_a_mob",
                parent: Some("minecraft:adventure/root"),
                title: "Monster Hunter",
                desc: "Kill any hostile monster",
                grid_x: 1.0,
                grid_y: -0.6,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:adventure/trade",
                parent: Some("minecraft:adventure/root"),
                title: "What a Deal!",
                desc: "Successfully trade with a Villager",
                grid_x: 1.0,
                grid_y: 0.6,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:adventure/sleep_in_bed",
                parent: Some("minecraft:adventure/root"),
                title: "Sweet Dreams",
                desc: "Sleep in a bed to change your respawn point",
                grid_x: 2.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:adventure/adventuring_time",
                parent: Some("minecraft:adventure/sleep_in_bed"),
                title: "Adventuring Time",
                desc: "Discover every biome",
                grid_x: 3.0,
                grid_y: 0.0,
                is_goal: true,
            },
        ],
        _ => &[
            AdvancementNodeSpec {
                id: "minecraft:husbandry/root",
                parent: None,
                title: "Husbandry",
                desc: "The world is full of friends and food",
                grid_x: 0.0,
                grid_y: 0.0,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:husbandry/breed_an_animal",
                parent: Some("minecraft:husbandry/root"),
                title: "The Parrots and the Bats",
                desc: "Breed two animals together",
                grid_x: 1.0,
                grid_y: -0.5,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:husbandry/tame_an_animal",
                parent: Some("minecraft:husbandry/root"),
                title: "Best Friends Forever",
                desc: "Tame an animal",
                grid_x: 1.0,
                grid_y: 0.5,
                is_goal: false,
            },
            AdvancementNodeSpec {
                id: "minecraft:husbandry/plant_seed",
                parent: Some("minecraft:husbandry/root"),
                title: "A Seedy Place",
                desc: "Plant a seed and watch it grow",
                grid_x: 2.0,
                grid_y: 0.0,
                is_goal: false,
            },
        ],
    }
}

#[allow(clippy::too_many_arguments)]
pub fn append_advancements_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    hud_sprites: &HudSpriteTiles,
    modals: &VanillaModalState,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let py = 0.005_f32;
    let px = py / safe_aspect;
    let _ = theme;
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.03, 0.04, 0.06, 0.84]);

    let x0 = -0.84_f32;
    let x1 = 0.84_f32;
    let y0 = -0.74_f32;
    let y1 = 0.72_f32;
    // Outer window frame (official 9-slice advancements_window / popup_bg with fallback)
    draw_vanilla_panel(
        bg_out,
        tex_out,
        x0,
        y0,
        x1,
        y1,
        hud_sprites
            .advancements_window
            .as_ref()
            .or(hud_sprites.popup_bg.as_ref()),
        px,
        py,
        [0.17, 0.19, 0.23, 0.97],
        [0.06, 0.07, 0.09, 0.98],
    );

    draw_text_centered(
        top_out,
        &format!(
            "Advancements — {} (Drag to pan)",
            ADVANCEMENT_TABS[modals.advancements_tab % 5]
        ),
        0.0,
        y1 + 0.075,
        0.0056,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );

    let mut hbs = Vec::with_capacity(12);

    // 5 clickable tabs along the top
    let tab_y0 = y1 - 0.11;
    let tab_y1 = y1 - 0.02;
    let tab_gap = 0.016;
    let tab_w = (x1 - x0 - 0.06 - tab_gap * 4.0) / 5.0;
    for (ti, &label) in ADVANCEMENT_TABS.iter().enumerate() {
        let tx0 = x0 + 0.03 + ti as f32 * (tab_w + tab_gap);
        let tx1 = tx0 + tab_w;
        let active = (modals.advancements_tab % 5) == ti;
        let hovered = cursor_ndc.0 >= tx0
            && cursor_ndc.0 <= tx1
            && cursor_ndc.1 >= tab_y0
            && cursor_ndc.1 <= tab_y1;
        let tab_tint = if active {
            [1.0, 0.95, 0.78]
        } else {
            [0.88, 0.90, 0.94]
        };
        draw_vanilla_button(
            bg_out,
            tex_out,
            tx0,
            tab_y0,
            tx1,
            tab_y1,
            hud_sprites,
            active || hovered,
            false,
            px,
            tab_tint,
        );
        draw_text_fitted_centered(
            top_out,
            label,
            (tx0 + tx1) * 0.5,
            (tab_y0 + tab_y1) * 0.5,
            tab_w - 0.014,
            0.0044,
            safe_aspect,
            if active {
                [1.0, 0.96, 0.72, 1.0]
            } else {
                [0.85, 0.87, 0.90, 0.95]
            },
        );
        hbs.push(UiHitbox {
            x0: tx0,
            y0: tab_y0,
            x1: tx1,
            y1: tab_y1,
            action: UiAction::AdvancementsSelectTab(ti),
        });
    }

    // Tree canvas viewport
    let vx0 = x0 + 0.03;
    let vx1 = x1 - 0.03;
    let vy0 = y0 + 0.14;
    let vy1 = tab_y0 - 0.02;
    push_rect(bg_out, vx0, vy0, vx1, vy1, [0.09, 0.11, 0.14, 0.98]);

    let nodes = advancement_nodes_for_tab(modals.advancements_tab);
    let step_x = 0.28_f32;
    let step_y = 0.22_f32;
    let origin_x = vx0 + 0.14 + modals.advancements_pan[0];
    let origin_y = (vy0 + vy1) * 0.5 + modals.advancements_pan[1];
    let node_w = 0.21_f32;
    let node_h = 0.12_f32;

    let is_unlocked =
        |id: &str| -> bool { modals.unlocked_advancements.iter().any(|(u, _)| u == id) };

    // Pass 1: Parent -> child connector lines
    for node in nodes {
        let Some(pid) = node.parent else { continue };
        let Some(parent) = nodes.iter().find(|n| n.id == pid) else {
            continue;
        };
        let px = origin_x + parent.grid_x * step_x;
        let py = origin_y - parent.grid_y * step_y;
        let cx = origin_x + node.grid_x * step_x;
        let cy = origin_y - node.grid_y * step_y;
        let mid_x = (px + cx) * 0.5;
        let unlocked = is_unlocked(node.id);
        let line_col = if unlocked {
            [0.98, 0.84, 0.24, 0.95]
        } else {
            [0.52, 0.55, 0.62, 0.80]
        };
        let t = 0.005;
        // Clamp segments inside viewport
        let draw_seg = |out: &mut Vec<HudVertex>, ax0: f32, ay0: f32, ax1: f32, ay1: f32| {
            let rx0 = ax0.min(ax1).clamp(vx0 + 0.004, vx1 - 0.004);
            let rx1 = ax0.max(ax1).clamp(vx0 + 0.004, vx1 - 0.004);
            let ry0 = ay0.min(ay1).clamp(vy0 + 0.004, vy1 - 0.004);
            let ry1 = ay0.max(ay1).clamp(vy0 + 0.004, vy1 - 0.004);
            if rx1 > rx0 && ry1 > ry0 {
                push_rect(out, rx0, ry0, rx1, ry1, line_col);
            }
        };
        draw_seg(bg_out, px, py - t, mid_x, py + t);
        draw_seg(
            bg_out,
            mid_x - t / safe_aspect,
            py,
            mid_x + t / safe_aspect,
            cy,
        );
        draw_seg(bg_out, mid_x, cy - t, cx, cy + t);
    }

    // Pass 2: Node cards + hover detection
    let mut hovered_node: Option<(&AdvancementNodeSpec, bool)> = None;
    for node in nodes {
        let cx = origin_x + node.grid_x * step_x;
        let cy = origin_y - node.grid_y * step_y;
        let nx0 = cx - node_w * 0.5;
        let nx1 = cx + node_w * 0.5;
        let ny0 = cy - node_h * 0.5;
        let ny1 = cy + node_h * 0.5;
        if nx1 < vx0 || nx0 > vx1 || ny1 < vy0 || ny0 > vy1 {
            continue;
        }
        let unlocked = is_unlocked(node.id);
        let hovered = cursor_ndc.0 >= nx0.max(vx0)
            && cursor_ndc.0 <= nx1.min(vx1)
            && cursor_ndc.1 >= ny0.max(vy0)
            && cursor_ndc.1 <= ny1.min(vy1);
        if hovered {
            hovered_node = Some((node, unlocked));
        }

        let border = if unlocked {
            [0.98, 0.80, 0.16, 1.0] // Gold completed frame
        } else if node.is_goal {
            [0.62, 0.68, 0.78, 0.96]
        } else {
            [0.44, 0.47, 0.53, 0.95] // Gray incomplete frame
        };
        let fill = if unlocked {
            [0.24, 0.21, 0.10, 0.97]
        } else if hovered {
            [0.22, 0.25, 0.31, 0.97]
        } else {
            [0.14, 0.16, 0.20, 0.96]
        };

        let rx0 = nx0.max(vx0 + 0.004);
        let rx1 = nx1.min(vx1 - 0.004);
        let ry0 = ny0.max(vy0 + 0.004);
        let ry1 = ny1.min(vy1 - 0.004);
        if rx1 - rx0 < 0.04 || ry1 - ry0 < 0.03 {
            continue;
        }
        push_rect(bg_out, rx0, ry0, rx1, ry1, border);
        push_rect(
            bg_out,
            rx0 + 0.005,
            ry0 + 0.005,
            rx1 - 0.005,
            ry1 - 0.005,
            fill,
        );
        let badge = if unlocked { "★ " } else { "" };
        draw_text_fitted_centered(
            top_out,
            &format!("{badge}{}", node.title),
            (rx0 + rx1) * 0.5,
            (ry0 + ry1) * 0.5,
            (rx1 - rx0 - 0.016).max(0.02),
            0.0040,
            safe_aspect,
            if unlocked {
                [1.0, 0.94, 0.55, 1.0]
            } else {
                [0.88, 0.90, 0.94, 0.96]
            },
        );
    }

    // Hover tooltip on top of tree
    if let Some((node, unlocked)) = hovered_node {
        let status = if unlocked {
            "§aCompleted"
        } else {
            "§7Not yet unlocked"
        };
        let tooltip = rc_proto::text_component::HoverEvent::ShowText(format!(
            "§e{}\n{}\n§f{}",
            node.title, status, node.desc
        ));
        crate::ui::multiplayer_hud::draw_chat_hover_tooltip(
            top_out,
            &tooltip,
            cursor_ndc,
            safe_aspect,
        );
    }

    // Footer status + Done button
    let unlocked_count = nodes.iter().filter(|n| is_unlocked(n.id)).count();
    draw_text_fitted_left(
        top_out,
        &format!(
            "Tab progress: {unlocked_count}/{}  |  Server unlocked total: {}",
            nodes.len(),
            modals.unlocked_advancements.len()
        ),
        vx0,
        y0 + 0.07,
        0.92,
        0.0042,
        safe_aspect,
        [0.80, 0.86, 0.94, 0.95],
    );

    let done_w = (0.36 / safe_aspect).clamp(0.24, 0.42);
    let done_x0 = vx1 - done_w;
    let done_x1 = vx1;
    let done_y0 = y0 + 0.025;
    let done_y1 = done_y0 + 0.085;
    let done_hov = cursor_ndc.0 >= done_x0
        && cursor_ndc.0 <= done_x1
        && cursor_ndc.1 >= done_y0
        && cursor_ndc.1 <= done_y1;
    draw_vanilla_button(
        bg_out,
        tex_out,
        done_x0,
        done_y0,
        done_x1,
        done_y1,
        hud_sprites,
        done_hov,
        false,
        px,
        [1.0, 1.0, 1.0],
    );
    draw_text_centered(
        top_out,
        "Done",
        (done_x0 + done_x1) * 0.5,
        (done_y0 + done_y1) * 0.5,
        0.0046,
        safe_aspect,
        [1.0, 1.0, 1.0, 1.0],
    );
    hbs.push(UiHitbox {
        x0: done_x0,
        y0: done_y0,
        x1: done_x1,
        y1: done_y1,
        action: UiAction::BackScreen,
    });
    hbs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::TiledGuiSprite;

    fn dummy_sprite() -> TiledGuiSprite {
        TiledGuiSprite {
            tiles: vec![1],
            cols: 1,
            rows: 1,
            width: 16,
            height: 16,
        }
    }

    #[test]
    fn advancements_screen_emits_vanilla_9slice_vertices_when_sprites_present() {
        let sprites = HudSpriteTiles {
            advancements_window: Some(dummy_sprite()),
            widget_button: Some(dummy_sprite()),
            widget_button_highlighted: Some(dummy_sprite()),
            ..Default::default()
        };

        let modals = VanillaModalState::default();
        let mut bg = Vec::new();
        let mut tex = Vec::new();
        let mut top = Vec::new();
        let hbs = append_advancements_screen(
            &mut bg,
            &mut tex,
            &mut top,
            16.0 / 9.0,
            UiTheme::platform_default(),
            &sprites,
            &modals,
            (0.0, 0.0),
        );
        assert!(hbs.len() >= 6, "expected 5 tabs + Done button");
        assert!(!tex.is_empty(), "expected vanilla 9-slice textured vertices");
    }
}
