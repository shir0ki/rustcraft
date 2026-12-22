//! Interactive modal screens: Main Menu, Pause Menu, Inventory (+2x2 hand-craft),
//! 3x3 Crafting Table Recipe Book, and animated Furnace Smelting UI.

use rc_data::recipes::CRAFT_RECIPES;

use crate::inventory::{GameMode, PlayerInventory};
use crate::renderer::{HudTexVertex, HudVertex, push_tex_rect};
use crate::i18n;
use crate::ui::font::{
    FLAME_MASK, draw_accessibility_12x12, draw_armor_slot_icon, draw_crafting_arrow_16x15,
    draw_creative_tab_icon, draw_icon_5x5, draw_java_edition_subtitle, draw_language_bubble_12x12,
    draw_list_mods_12x12, draw_minecraft_block_logo, draw_news_icon_12x12, draw_recipe_book_20x18,
    draw_shield_slot_icon, draw_social_icon_12x12, draw_splash_text_angled, draw_text_centered,
    draw_text_fitted_centered, draw_text_fitted_left, draw_text_left, draw_text_right, push_rect,
};
use crate::ui::theme::{
    ButtonStyle, UiTheme, VANILLA_GUI_PX, push_mc_26_3_menu_backdrop, push_mc_creative_tab,
    push_mc_destroy_slot_18px, push_mc_panel_9slice, push_mc_scrollbar, push_mc_search_box,
    push_mc_slot, push_mc_slot_18px, push_themed_button, push_themed_button_ex, push_themed_panel,
};
use crate::ui::{UiAction, UiHitbox};
use crate::weather::WeatherKind;

fn push_button(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    hitboxes: &mut Vec<UiHitbox>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    label: &str,
    accent: bool,
    aspect: f32,
    action: UiAction,
) {
    let safe_aspect = aspect.max(0.5);
    let border = if accent { [0.44, 0.90, 0.58, 0.98] } else { [0.42, 0.46, 0.55, 0.92] };
    let fill = if accent { [0.16, 0.44, 0.28, 0.95] } else { [0.16, 0.19, 0.24, 0.92] };
    push_rect(bg_out, x0 - 0.005 / safe_aspect, y0 - 0.005, x1 + 0.005 / safe_aspect, y1 + 0.005, border);
    push_rect(bg_out, x0, y0, x1, y1, fill);
    draw_text_fitted_centered(top_out, label, (x0 + x1) * 0.5, (y0 + y1) * 0.5, (x1 - x0) * 0.88, 0.0054, safe_aspect, [0.96, 0.98, 1.0, 1.0]);
    hitboxes.push(UiHitbox { x0, y0, x1, y1, action });
}

pub fn append_main_menu(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    mode: GameMode,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    append_main_menu_with_cursor(bg_out, top_out, aspect, shader_name, mode, theme, (-2.0, -2.0))
}

/// 1:1 Minecraft Java Edition 26.3 Title Screen with cursor hover states.
pub fn append_main_menu_with_cursor(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    mode: GameMode,
    theme: UiTheme,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(16);

    let switch_lbl = format!("{}: {}", i18n::t("menu.ui_style"), theme.short_label());
    let mode_val = if mode == GameMode::Creative {
        i18n::t("gameMode.creative")
    } else {
        i18n::t("gameMode.survival")
    };
    let mode_txt = format!("{}: {mode_val}", i18n::t("menu.mode"));
    let shader_txt = format!("{}: {shader_name}", i18n::t("menu.shaders"));

    let is_hovered = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    match theme {
        UiTheme::Java => {
            // 1:1 Minecraft Java Edition 26.3 Title Screen:
            // Full-color crisp 3D voxel panorama shines through with ZERO dark dim overlay!

            // 1. Chunky 6-layer 3D stone-block logo (with embedded Creeper pixel face in 'A')
            draw_minecraft_block_logo(top_out, "RUSTCRAFT", 0.0, 0.62, 0.030, safe_aspect);

            // 2. Centered `JAVA EDITION` crisp white outlined subtitle cleanly beneath main logo
            draw_java_edition_subtitle(top_out, &i18n::t("menu.edition_subtitle"), 0.0, 0.355, 0.0074, safe_aspect);

            // 3. -20 deg tilted bright yellow `#FFFF00` (`#3F3F00` shadow) splash text at bottom-right of logo
            draw_splash_text_angled(
                top_out,
                &i18n::t("menu.splash"),
                0.49,
                0.43,
                0.48,
                0.0066,
                20.0,
                safe_aspect,
            );

            // 4. Exact 26.3 integer GUI Scale 3 button grid (`gp = 1/120` at 720p)
            let gp = VANILLA_GUI_PX;
            let px = gp / safe_aspect;
            let py = gp;
            let bw = 200.0 * px;
            let half_w = 98.0 * px;
            let sq_w = 20.0 * px;
            let gap_x = 4.0 * px;
            let bh = 20.0 * py;
            let gap_y = 4.0 * py;
            let mut y = 0.05;

            // Row 1: Singleplayer (200x20)
            push_themed_button_ex(
                theme, bg_out, top_out, &mut hitboxes,
                -bw * 0.5, y, bw * 0.5, y + bh,
                &i18n::t("menu.singleplayer"), ButtonStyle::Normal, safe_aspect,
                is_hovered(-bw * 0.5, y, bw * 0.5, y + bh),
                UiAction::PlaySingleplayer,
            );
            y -= bh + gap_y;

            // Row 2: Multiplayer (200x20)
            push_themed_button_ex(
                theme, bg_out, top_out, &mut hitboxes,
                -bw * 0.5, y, bw * 0.5, y + bh,
                &i18n::t("menu.multiplayer"), ButtonStyle::Normal, safe_aspect,
                is_hovered(-bw * 0.5, y, bw * 0.5, y + bh),
                UiAction::OpenMultiplayer,
            );
            y -= bh + gap_y;

            // Row 3: Minecraft Realms (200x20) + optional 20x20 News/Notification icon button on right
            push_themed_button_ex(
                theme, bg_out, top_out, &mut hitboxes,
                -bw * 0.5, y, bw * 0.5, y + bh,
                &i18n::t("menu.realms"), ButtonStyle::Normal, safe_aspect,
                is_hovered(-bw * 0.5, y, bw * 0.5, y + bh),
                UiAction::OpenMultiplayer,
            );
            let news_x0 = bw * 0.5 + gap_x;
            let news_x1 = news_x0 + sq_w;
            push_themed_button_ex(
                theme, bg_out, top_out, &mut hitboxes,
                news_x0, y, news_x1, y + bh,
                "", ButtonStyle::Normal, safe_aspect,
                is_hovered(news_x0, y, news_x1, y + bh),
                UiAction::OpenMultiplayer,
            );
            draw_news_icon_12x12(
                top_out,
                (news_x0 + news_x1) * 0.5 - 6.0 * px,
                (y + y + bh) * 0.5 - 6.0 * py,
                12.0 * py,
                safe_aspect,
            );
            y -= bh + gap_y + 4.0 * py;

            // Row 4 (26.3 independent centered 20x20 icon button row: Social, Language, Accessibility, List/Shaders)
            let icon_count = 4usize;
            let row4_w = icon_count as f32 * sq_w + (icon_count - 1) as f32 * gap_x;
            let row4_x0 = -row4_w * 0.5;
            let icon_actions = [
                UiAction::OpenMultiplayer,
                UiAction::OpenLanguage,
                UiAction::OpenOptions,
                UiAction::OpenShaderPacks,
            ];
            for (idx, &act) in icon_actions.iter().enumerate() {
                let ix0 = row4_x0 + idx as f32 * (sq_w + gap_x);
                let ix1 = ix0 + sq_w;
                push_themed_button_ex(
                    theme, bg_out, top_out, &mut hitboxes,
                    ix0, y, ix1, y + bh,
                    "", ButtonStyle::Normal, safe_aspect,
                    is_hovered(ix0, y, ix1, y + bh),
                    act,
                );
                let ic_x = (ix0 + ix1) * 0.5 - 6.0 * px;
                let ic_y = (y + y + bh) * 0.5 - 6.0 * py;
                let ic_h = 12.0 * py;
                match idx {
                    0 => draw_social_icon_12x12(top_out, ic_x, ic_y, ic_h, safe_aspect),
                    1 => draw_language_bubble_12x12(top_out, ic_x, ic_y, ic_h, safe_aspect),
                    2 => draw_accessibility_12x12(top_out, ic_x, ic_y, ic_h, safe_aspect),
                    _ => draw_list_mods_12x12(top_out, ic_x, ic_y, ic_h, safe_aspect),
                }
            }
            y -= bh + gap_y + 4.0 * py;

            // Row 5: Options... (98x20) + 4px gap + Quit Game (98x20)
            let opt_x0 = -bw * 0.5;
            let opt_x1 = opt_x0 + half_w;
            let quit_x0 = bw * 0.5 - half_w;
            let quit_x1 = bw * 0.5;
            push_themed_button_ex(
                theme, bg_out, top_out, &mut hitboxes,
                opt_x0, y, opt_x1, y + bh,
                &i18n::t("menu.options"), ButtonStyle::Normal, safe_aspect,
                is_hovered(opt_x0, y, opt_x1, y + bh),
                UiAction::OpenOptions,
            );
            push_themed_button_ex(
                theme, bg_out, top_out, &mut hitboxes,
                quit_x0, y, quit_x1, y + bh,
                &i18n::t("menu.quit"), ButtonStyle::Normal, safe_aspect,
                is_hovered(quit_x0, y, quit_x1, y + bh),
                UiAction::QuitGame,
            );

            // 5. Vanilla bottom-left version & bottom-right copyright line with crisp 1px drop shadow
            let sh_x = 0.85 * px;
            let sh_y = 0.85 * py;
            let ver_txt = format!("RustCraft {}", rc_data::VANILLA_VERSION);
            let copy_txt = i18n::t("menu.copyright");
            draw_text_fitted_left(top_out, &ver_txt, -0.975 + sh_x, -0.945 - sh_y, 0.85, 0.0048, safe_aspect, [0.10, 0.10, 0.10, 0.96]);
            draw_text_fitted_left(top_out, &ver_txt, -0.975, -0.945, 0.85, 0.0048, safe_aspect, [1.0, 1.0, 1.0, 0.99]);
            draw_text_right(top_out, &copy_txt, 0.975 + sh_x, -0.945 - sh_y, 0.0048, safe_aspect, [0.10, 0.10, 0.10, 0.96]);
            draw_text_right(top_out, &copy_txt, 0.975, -0.945, 0.0048, safe_aspect, [1.0, 1.0, 1.0, 0.99]);
        }
        UiTheme::Bedrock => {
            // Bedrock / OreUI Asymmetric Split Main Menu
            push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.03, 0.05, 0.34]);

            push_rect(bg_out, -1.0, 0.78, 1.0, 1.0, [0.10, 0.11, 0.14, 0.86]);
            push_rect(bg_out, -1.0, 0.77, 1.0, 0.78, [0.235, 0.522, 0.153, 0.95]);
            draw_text_left(top_out, "RUSTCRAFT", -0.94, 0.89, 0.014, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
            draw_text_left(top_out, "BEDROCK EDITION UI", -0.50, 0.89, 0.0052, safe_aspect, [0.46, 0.92, 0.52, 0.98]);

            push_themed_button(
                theme, bg_out, top_out, &mut hitboxes,
                0.56, 0.83, 0.95, 0.95,
                &switch_lbl, ButtonStyle::Normal, safe_aspect, UiAction::ToggleUiTheme,
            );

            let lx0 = -0.92;
            let lx1 = -0.14;
            let mut y = 0.44;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + 0.16, &i18n::t("menu.play"), ButtonStyle::Primary, safe_aspect, UiAction::PlaySingleplayer);
            y -= 0.135;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + 0.108, &i18n::t("menu.servers"), ButtonStyle::Normal, safe_aspect, UiAction::OpenMultiplayer);
            y -= 0.130;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + 0.108, &i18n::t("menu.settings"), ButtonStyle::Normal, safe_aspect, UiAction::OpenOptions);
            y -= 0.130;
            let lang_btn = format!("{}: {}", i18n::t("options.language.title"), i18n::active_lang_name());
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + 0.108, &lang_btn, ButtonStyle::Normal, safe_aspect, UiAction::OpenLanguage);
            y -= 0.130;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + 0.108, &shader_txt, ButtonStyle::Normal, safe_aspect, UiAction::OpenShaderPacks);
            y -= 0.130;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + 0.108, &i18n::t("menu.quit"), ButtonStyle::Danger, safe_aspect, UiAction::QuitGame);

            let rx0 = 0.18;
            let rx1 = 0.92;
            push_themed_panel(theme, bg_out, rx0, -0.34, rx1, 0.60, safe_aspect);
            draw_text_fitted_left(top_out, &i18n::t("menu.profile"), rx0 + 0.04, 0.51, rx1 - rx0 - 0.08, 0.0056, safe_aspect, [0.46, 0.92, 0.52, 1.0]);
            draw_text_left(top_out, "RUSTCRAFTDEV", rx0 + 0.04, 0.40, 0.0076, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
            draw_text_fitted_left(
                top_out,
                &format!("PLATFORM: {}", crate::platform::platform_label()),
                rx0 + 0.04, 0.28, rx1 - rx0 - 0.08, 0.0046, safe_aspect, [0.76, 0.82, 0.90, 0.95],
            );
            draw_text_fitted_left(
                top_out,
                &format!("MC PROTOCOL: {}", rc_data::VANILLA_VERSION),
                rx0 + 0.04, 0.19, rx1 - rx0 - 0.08, 0.0046, safe_aspect, [0.76, 0.82, 0.90, 0.95],
            );
            draw_text_fitted_left(
                top_out,
                &format!("{}: {}", i18n::t("options.language.title"), i18n::active_lang_name()),
                rx0 + 0.04, 0.10, rx1 - rx0 - 0.08, 0.0046, safe_aspect, [0.52, 0.88, 0.96, 0.95],
            );

            push_themed_button(
                theme, bg_out, top_out, &mut hitboxes,
                rx0 + 0.04, -0.26, rx1 - 0.04, -0.11,
                &mode_txt, ButtonStyle::Normal, safe_aspect, UiAction::ToggleGamemode,
            );

            draw_text_fitted_left(
                top_out,
                &i18n::t("menu.hint_f8"),
                -0.94, -0.92, 1.20, 0.0044, safe_aspect, [0.80, 0.86, 0.92, 0.88],
            );
        }
    }

    hitboxes
}

pub fn append_pause_menu(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    mode: GameMode,
    weather: WeatherKind,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(12);

    let mode_val = if mode == GameMode::Creative { i18n::t("gameMode.creative") } else { i18n::t("gameMode.survival") };
    let weather_val = match weather {
        WeatherKind::Clear => i18n::t("weather.clear"),
        WeatherKind::Rain => i18n::t("weather.rain"),
        WeatherKind::Thunder => i18n::t("weather.thunder"),
    };
    let mode_txt = format!("{}: {mode_val}", i18n::t("menu.mode"));
    let weather_txt = format!("{}: {weather_val}", i18n::t("menu.weather"));
    let shader_txt = format!("{}: {shader_name}", i18n::t("menu.shaders"));
    let ui_txt = format!("{}: {}", i18n::t("menu.ui_style"), theme.short_label());

    match theme {
        UiTheme::Java => {
            push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.03, 0.05, 0.68]);
            draw_text_fitted_centered(top_out, &i18n::t("menu.game"), 0.0, 0.56, 0.90, 0.013, safe_aspect, [1.0, 1.0, 1.0, 1.0]);

            let bw = 0.74;
            let bh = 0.095;
            let gap = 0.026;
            let mut y = 0.34;

            push_themed_button(theme, bg_out, top_out, &mut hitboxes, -bw * 0.5, y, bw * 0.5, y + bh, &i18n::t("menu.returnToGame"), ButtonStyle::Primary, safe_aspect, UiAction::ResumeGame);
            y -= bh + gap;

            push_themed_button(theme, bg_out, top_out, &mut hitboxes, -bw * 0.5, y, -0.018, y + bh, &shader_txt, ButtonStyle::Normal, safe_aspect, UiAction::OpenShaderPacks);
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, 0.018, y, bw * 0.5, y + bh, &mode_txt, ButtonStyle::Normal, safe_aspect, UiAction::ToggleGamemode);
            y -= bh + gap;

            push_themed_button(theme, bg_out, top_out, &mut hitboxes, -bw * 0.5, y, -0.018, y + bh, &weather_txt, ButtonStyle::Normal, safe_aspect, UiAction::CycleWeather);
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, 0.018, y, bw * 0.5, y + bh, &ui_txt, ButtonStyle::Normal, safe_aspect, UiAction::ToggleUiTheme);
            y -= bh + gap;

            push_themed_button(theme, bg_out, top_out, &mut hitboxes, -bw * 0.5, y, -0.018, y + bh, &i18n::t("menu.options"), ButtonStyle::Normal, safe_aspect, UiAction::OpenOptions);
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, 0.018, y, bw * 0.5, y + bh, &format!("{} (F5)", i18n::t("menu.saveWorld")), ButtonStyle::Normal, safe_aspect, UiAction::SaveWorld);
            y -= bh + gap;

            push_themed_button(theme, bg_out, top_out, &mut hitboxes, -bw * 0.5, y, -0.018, y + bh, &i18n::t("menu.returnToMenu"), ButtonStyle::Normal, safe_aspect, UiAction::OpenMainMenu);
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, 0.018, y, bw * 0.5, y + bh, &i18n::t("menu.quit"), ButtonStyle::Danger, safe_aspect, UiAction::QuitGame);
        }
        UiTheme::Bedrock => {
            push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.03, 0.05, 0.42]);
            push_themed_panel(theme, bg_out, -0.96, -0.92, -0.18, 0.92, safe_aspect);
            draw_text_fitted_left(top_out, &i18n::t("menu.game"), -0.90, 0.80, 0.66, 0.012, safe_aspect, [1.0, 1.0, 1.0, 1.0]);

            let lx0 = -0.90;
            let lx1 = -0.24;
            let bh = 0.105;
            let gap = 0.026;
            let mut y = 0.56;

            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + bh + 0.025, &i18n::t("menu.returnToGame"), ButtonStyle::Primary, safe_aspect, UiAction::ResumeGame);
            y -= bh + gap + 0.025;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + bh, &i18n::t("menu.settings"), ButtonStyle::Normal, safe_aspect, UiAction::OpenOptions);
            y -= bh + gap;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + bh, &shader_txt, ButtonStyle::Normal, safe_aspect, UiAction::OpenShaderPacks);
            y -= bh + gap;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + bh, &mode_txt, ButtonStyle::Normal, safe_aspect, UiAction::ToggleGamemode);
            y -= bh + gap;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + bh, &weather_txt, ButtonStyle::Normal, safe_aspect, UiAction::CycleWeather);
            y -= bh + gap;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + bh, &ui_txt, ButtonStyle::Normal, safe_aspect, UiAction::ToggleUiTheme);
            y -= bh + gap;
            push_themed_button(theme, bg_out, top_out, &mut hitboxes, lx0, y, lx1, y + bh, &i18n::t("menu.returnToMenu"), ButtonStyle::Danger, safe_aspect, UiAction::OpenMainMenu);

            push_themed_button(theme, bg_out, top_out, &mut hitboxes, 0.56, 0.78, 0.94, 0.90, &i18n::t("menu.saveWorld"), ButtonStyle::Normal, safe_aspect, UiAction::SaveWorld);
        }
    }

    hitboxes
}

/// Interactive Inventory (`E` key) redesigned to 1:1 Authentic Minecraft Java Survival proportions:
/// Top half inside panel: 4 Armor slots + Black-framed 3D Player Paperdoll + Offhand slot + 2x2 Crafting Grid + Arrow + Output + Recipe Book + Quick-Craft strip.
/// Bottom half inside panel: 3x9 Main Inventory + 4px gap + 1x9 Hotbar.
fn maybe_push_slot_hover(
    top_out: &mut Vec<HudVertex>,
    cursor: (f32, f32),
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) {
    if cursor.0 >= x0 && cursor.0 <= x1 && cursor.1 >= y0 && cursor.1 <= y1 {
        push_rect(top_out, x0, y0, x1, y1, [1.0, 1.0, 1.0, 0.50]);
    }
}

pub fn append_inventory_screen(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    theme: UiTheme,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(72);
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
        // 1:1 Vanilla Minecraft Java 26.3 Creative "Survival Inventory" Tab
        // Panel: 195x136 GUI px `#C6C6C6` 9-slice + 7 Top & 6 Bottom 26x32 Tabs!
        // =========================================================================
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
        // Top 7 inactive tabs (tucked cleanly behind panel top edge):
        // Left 5: Bricks, Cyan Wool, Grass Block, Oak Sign, Redstone
        // Right 2: Bookshelf, Compass (Search)
        let top_tab_us: [(f32, usize); 7] = [
            (0.0, 0), (27.0, 1), (54.0, 2), (81.0, 3), (108.0, 4),
            (142.0, 5), (169.0, 6),
        ];
        for &(u, tab_id) in &top_tab_us {
            let tx0 = gx(u);
            let tx1 = tx0 + tab_w;
            let ty0 = panel_y1 - 4.0 * py;
            let ty1 = ty0 + tab_h;
            push_mc_creative_tab(bg_out, tx0, ty0, tx1, ty1, gp, safe_aspect, true, false);
            draw_creative_tab_icon(
                top_out,
                tx0 + 6.0 * px,
                ty0 + 10.0 * py,
                14.0 * py,
                safe_aspect,
                tab_id,
            );
            hitboxes.push(UiHitbox { x0: tx0, y0: panel_y1, x1: tx1, y1: ty1, action: UiAction::SelectTab(tab_id % 5) });
        }

        // Bottom left 5 inactive tabs: Diamond Pickaxe, Iron Sword, Golden Apple, Iron Ingot, Spawn Egg
        let bot_left_us: [(f32, usize); 5] = [
            (0.0, 7), (27.0, 8), (54.0, 9), (81.0, 10), (108.0, 11),
        ];
        for &(u, tab_id) in &bot_left_us {
            let tx0 = gx(u);
            let tx1 = tx0 + tab_w;
            let ty1 = panel_y0 + 4.0 * py;
            let ty0 = ty1 - tab_h;
            push_mc_creative_tab(bg_out, tx0, ty0, tx1, ty1, gp, safe_aspect, false, false);
            draw_creative_tab_icon(
                top_out,
                tx0 + 6.0 * px,
                ty0 + 8.0 * py,
                14.0 * py,
                safe_aspect,
                tab_id,
            );
            hitboxes.push(UiHitbox { x0: tx0, y0: ty0, x1: tx1, y1: panel_y0, action: UiAction::SelectTab(tab_id % 5) });
        }

        // Main `#C6C6C6` 9-slice notched panel (drawn OVER inactive tab roots)
        push_mc_panel_9slice(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, gp, safe_aspect);

        // Bottom-right ACTIVE Survival Inventory Chest Tab (drawn AFTER panel so `#C6C6C6` fuses seamlessly!)
        {
            let tx0 = gx(169.0);
            let tx1 = tx0 + tab_w;
            let ty1 = panel_y0 + 1.0 * py;
            let ty0 = ty1 - tab_h;
            push_mc_creative_tab(bg_out, tx0, ty0, tx1, ty1, gp, safe_aspect, false, true);
            draw_creative_tab_icon(
                top_out,
                tx0 + 6.0 * px,
                ty0 + 9.0 * py,
                14.0 * py,
                safe_aspect,
                12,
            );
            hitboxes.push(UiHitbox { x0: tx0, y0: ty0, x1: tx1, y1: panel_y0, action: UiAction::SelectTab(0) });
        }

        // Top Character & Equipment Zone (1:1 Creative Survival Inventory Tab layout):
        // Left: Offhand Shield silhouette slot (u=35, v=19, centered vertically between top/bottom armor)
        let off_x0 = gx(35.0);
        let off_y1 = gy(19.0);
        push_mc_slot_18px(bg_out, off_x0, off_y1 - slot_h, off_x0 + slot_w, off_y1, gp, safe_aspect, false);
        draw_shield_slot_icon(top_out, off_x0 + 2.0 * px, off_y1 - slot_h + 2.0 * py, 14.0 * py, safe_aspect);
        maybe_push_slot_hover(top_out, cursor_ndc, off_x0 + px, off_y1 - slot_h + py, off_x0 + slot_w - px, off_y1 - py);

        // 4 Symmetrical Armor Slots flush with top (v=6) and bottom (v=49) of black player preview:
        // Left (Helmet=0, Chestplate=1), Right (Leggings=2, Boots=3)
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
            let tier_rgb = match inv.armor_loadout.slots[slot_idx] {
                Some(crate::armor::ArmorTier::Diamond) => Some([0.24, 0.86, 0.84]),
                Some(crate::armor::ArmorTier::Gold) => Some([0.96, 0.80, 0.22]),
                Some(crate::armor::ArmorTier::Iron) => Some([0.82, 0.84, 0.88]),
                Some(crate::armor::ArmorTier::Leather) => Some([0.58, 0.36, 0.20]),
                None => None,
            };
            draw_armor_slot_icon(top_out, sx0 + 2.0 * px, sy0 + 2.0 * py, 14.0 * py, safe_aspect, slot_idx, tier_rgb);
            maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
        }

        // Centered Black-Framed Player Paperdoll Box (`u=73..122, v=6..49`)
        let doll_x0 = gx(73.0);
        let doll_x1 = gx(122.0);
        let doll_y1 = gy(6.0);
        let doll_y0 = gy(49.0);
        push_mc_slot_18px(bg_out, doll_x0, doll_y0, doll_x1, doll_y1, gp, safe_aspect, false);
        push_rect(bg_out, doll_x0 + px, doll_y0 + py, doll_x1 - px, doll_y1 - py, [0.0, 0.0, 0.0, 1.0]);
        draw_3d_player_paper_doll(top_out, doll_x0 + px, doll_y0 + py, doll_x1 - px, doll_y1 - py, safe_aspect, cursor_ndc, inv);

        // Middle 3x9 Contiguous Zero-Gap Main Inventory (`u=8..170, v=53..107`)
        for row in 0..3 {
            for col in 0..9 {
                let idx = row * 9 + col;
                let sx0 = gx(8.0 + col as f32 * 18.0);
                let sx1 = sx0 + slot_w;
                let sy1 = gy(53.0 + row as f32 * 18.0);
                let sy0 = sy1 - slot_h;
                push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
                if let Some(st) = &inv.storage[idx] {
                    let def = &inv.catalog[st.catalog_idx];
                    let tile = inv.tile_for_catalog(st.catalog_idx);
                    push_tex_rect(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, tile, def.tint);
                    if st.count > 1 {
                        let txt = format!("{}", st.count);
                        draw_text_right(top_out, &txt, sx1 - 1.1 * px, sy0 + 2.5 * py, 0.0046, safe_aspect, [0.0, 0.0, 0.0, 1.0]);
                        draw_text_right(top_out, &txt, sx1 - 1.9 * px, sy0 + 3.3 * py, 0.0046, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
                    }
                }
                maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
                hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::ClickStorageSlot(idx) });
            }
        }

        // Bottom 1x9 Contiguous Zero-Gap Hotbar (`u=8..170, v=111..129`, 4px below main inventory)
        for col in 0..9 {
            let sx0 = gx(8.0 + col as f32 * 18.0);
            let sx1 = sx0 + slot_w;
            let sy1 = gy(111.0);
            let sy0 = sy1 - slot_h;
            let selected = col == inv.selected_slot;
            push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, selected);
            if let Some(stack) = &inv.hotbar[col] {
                let def = &inv.catalog[stack.catalog_idx];
                let tile = inv.tile_for_catalog(stack.catalog_idx);
                push_tex_rect(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, tile, def.tint);
                if stack.count > 1 {
                    let txt = format!("{}", stack.count);
                    draw_text_right(top_out, &txt, sx1 - 1.1 * px, sy0 + 2.5 * py, 0.0046, safe_aspect, [0.0, 0.0, 0.0, 1.0]);
                    draw_text_right(top_out, &txt, sx1 - 1.9 * px, sy0 + 3.3 * py, 0.0046, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
                }
            }
            maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
            hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::SelectHotbarSlot(col) });
        }

        // Pale-red `#B88A8A` Destroy Item Slot with crisp black `X` right beside hotbar (`u=172, v=111`)
        let del_x0 = gx(172.0);
        let del_y1 = gy(111.0);
        push_mc_destroy_slot_18px(bg_out, top_out, del_x0, del_y1 - slot_h, del_x0 + slot_w, del_y1, gp, safe_aspect);
        maybe_push_slot_hover(top_out, cursor_ndc, del_x0 + px, del_y1 - slot_h + py, del_x0 + slot_w - px, del_y1 - py);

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

    if is_java {
        push_mc_panel_9slice(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, gp, safe_aspect);
    } else {
        push_themed_panel(theme, bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    }

    if inv.mode == GameMode::Survival {
        // 1. TOP-LEFT: 4 Contiguous Vertical Armor Slots at u=7, v=7,25,43,61 (0px gap!)
        for row in 0..4 {
            let sx0 = gx(7.0);
            let sy1 = gy(7.0 + row as f32 * 18.0);
            let sy0 = sy1 - slot_h;
            let sx1 = sx0 + slot_w;
            if is_java {
                push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
            } else {
                push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, false);
            }
            let tier_rgb = match inv.armor_loadout.slots[row] {
                Some(crate::armor::ArmorTier::Diamond) => Some([0.24, 0.86, 0.84]),
                Some(crate::armor::ArmorTier::Gold) => Some([0.96, 0.80, 0.22]),
                Some(crate::armor::ArmorTier::Iron) => Some([0.82, 0.84, 0.88]),
                Some(crate::armor::ArmorTier::Leather) => Some([0.58, 0.36, 0.20]),
                None => None,
            };
            let icon_h = 14.0 * py;
            let icon_w = 14.0 * px;
            draw_armor_slot_icon(
                top_out,
                sx0 + (slot_w - icon_w) * 0.5,
                sy0 + (slot_h - icon_h) * 0.5,
                icon_h,
                safe_aspect,
                row,
                tier_rgb,
            );
            maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
        }

        // 2. BLACK-FRAMED 3D PLAYER PAPERDOLL BOX at u=25..77, v=7..79 (52x72 exact Vanilla!)
        let doll_x0 = gx(25.0);
        let doll_x1 = gx(77.0);
        let doll_y1 = gy(7.0);
        let doll_y0 = gy(79.0);
        push_mc_slot_18px(bg_out, doll_x0, doll_y0, doll_x1, doll_y1, gp, safe_aspect, false);
        push_rect(bg_out, doll_x0 + px, doll_y0 + py, doll_x1 - px, doll_y1 - py, [0.0, 0.0, 0.0, 0.99]);
        draw_3d_player_paper_doll(top_out, doll_x0 + px, doll_y0 + py, doll_x1 - px, doll_y1 - py, safe_aspect, cursor_ndc, inv);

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
        let sh_h = 14.0 * py;
        let sh_w = 14.0 * px;
        draw_shield_slot_icon(
            top_out,
            off_x0 + (slot_w - sh_w) * 0.5,
            off_y0 + (slot_h - sh_h) * 0.5,
            sh_h,
            safe_aspect,
        );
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

        draw_crafting_arrow_16x15(
            bg_out,
            gx(136.0),
            gy(40.0),
            11.0 * py,
            safe_aspect,
            if is_java { [0.545, 0.545, 0.545, 0.99] } else { [0.72, 0.78, 0.86, 0.95] },
        );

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
        draw_recipe_book_20x18(top_out, rb_x0, rb_y0, rb_w, rb_h, safe_aspect);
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

            if is_java {
                push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, false);
            } else {
                push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, false);
            }

            if inv.mode == GameMode::Survival {
                if let Some(st) = &inv.storage[idx] {
                    let def = &inv.catalog[st.catalog_idx];
                    let tile = inv.tile_for_catalog(st.catalog_idx);
                    push_tex_rect(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, tile, def.tint);
                    if st.count > 1 {
                        let txt = format!("{}", st.count);
                        draw_text_right(top_out, &txt, sx1 - 1.2 * px, sy0 + 2.6 * py, 0.0040, safe_aspect, [0.16, 0.16, 0.16, 0.96]);
                        draw_text_right(top_out, &txt, sx1 - 1.9 * px, sy0 + 3.2 * py, 0.0040, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
                    }
                }
                hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::ClickStorageSlot(idx) });
            } else if let Some(&cat_idx) = items.get(idx) {
                let def = &inv.catalog[cat_idx];
                let tile = inv.tile_for_catalog(cat_idx);
                push_tex_rect(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, tile, def.tint);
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
            push_mc_slot_18px(bg_out, sx0, sy0, sx1, sy1, gp, safe_aspect, selected);
        } else {
            push_mc_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect, false, selected);
        }

        if let Some(stack) = &inv.hotbar[col] {
            let def = &inv.catalog[stack.catalog_idx];
            let has_ench = inv.armor_loadout.sharpness > 0
                || inv.armor_loadout.efficiency > 0
                || inv.armor_loadout.power > 0
                || inv.armor_loadout.unbreaking > 0;
            let tile = inv.tile_for_catalog(stack.catalog_idx)
                | if has_ench && def.is_tool_shape { 0x8000_0000 } else { 0 };
            push_tex_rect(tex_out, sx0 + px, sy0 + py, sx1 - px, sy1 - py, tile, def.tint);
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
                draw_text_right(top_out, &txt, sx1 - 1.2 * px, sy0 + 2.6 * py, 0.0040, safe_aspect, [0.16, 0.16, 0.16, 0.96]);
                draw_text_right(top_out, &txt, sx1 - 1.9 * px, sy0 + 3.2 * py, 0.0040, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
            }
        }
        maybe_push_slot_hover(top_out, cursor_ndc, sx0 + px, sy0 + py, sx1 - px, sy1 - py);
        hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::SelectHotbarSlot(col) });
    }

    // Floating cursor_item when dragging/splitting stacks
    if let Some(cur) = &inv.cursor_item {
        let (cx, cy) = cursor_ndc;
        let def = &inv.catalog[cur.catalog_idx];
        let tile = inv.tile_for_catalog(cur.catalog_idx);
        let half_h = 8.0 * py;
        let half_w = 8.0 * px;
        push_tex_rect(tex_out, cx - half_w, cy - half_h, cx + half_w, cy + half_h, tile, def.tint);
        if cur.count > 1 {
            draw_text_right(top_out, &format!("{}", cur.count), cx + half_w, cy - half_h + 2.0 * py, 0.0038, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
        }
    }

    hitboxes
}

/// Interactive 3x3 Crafting Table Screen (opened by right-clicking a placed Crafting Table).
fn push_java_bevel_panel(bg_out: &mut Vec<HudVertex>, x0: f32, y0: f32, x1: f32, y1: f32, safe_aspect: f32) {
    let bx = 0.008 / safe_aspect;
    let by = 0.008;
    let hx = 0.005 / safe_aspect;
    let hy = 0.005;
    push_rect(bg_out, x0 - bx, y0 - by, x1 + bx, y1 + by, [0.04, 0.04, 0.04, 0.98]);
    push_rect(bg_out, x0, y0, x1, y1, [0.776, 0.776, 0.776, 0.99]);
    push_rect(bg_out, x0, y1 - hy, x1, y1, [1.0, 1.0, 1.0, 0.98]);
    push_rect(bg_out, x0, y0, x0 + hx, y1, [1.0, 1.0, 1.0, 0.98]);
    push_rect(bg_out, x0, y0, x1, y0 + hy, [0.333, 0.333, 0.333, 0.98]);
    push_rect(bg_out, x1 - hx, y0, x1, y1, [0.333, 0.333, 0.333, 0.98]);
}

fn push_java_recessed_slot(bg_out: &mut Vec<HudVertex>, x0: f32, y0: f32, x1: f32, y1: f32, safe_aspect: f32) {
    let ex = 0.0035 / safe_aspect;
    let ey = 0.0035;
    push_rect(bg_out, x0 - ex, y0 - ey, x1 + ex, y1 + ey, [1.0, 1.0, 1.0, 0.96]);
    push_rect(bg_out, x0 - ex, y0, x1, y1 + ey, [0.216, 0.216, 0.216, 0.98]);
    push_rect(bg_out, x0, y0, x1, y1, [0.545, 0.545, 0.545, 0.98]);
}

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
    let mut hitboxes = Vec::with_capacity(32);
    let is_java = theme == UiTheme::Java;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.03, 0.04, 0.06, 0.68]);

    let panel_x0 = -0.78;
    let panel_x1 = 0.78;
    let panel_y0 = -0.68;
    let panel_y1 = 0.70;
    if is_java {
        push_java_bevel_panel(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, safe_aspect);
    } else {
        push_rect(bg_out, panel_x0 - 0.008 / safe_aspect, panel_y0 - 0.008, panel_x1 + 0.008 / safe_aspect, panel_y1 + 0.008, [0.58, 0.44, 0.28, 0.96]);
        push_rect(bg_out, panel_x0, panel_y0, panel_x1, panel_y1, [0.13, 0.14, 0.18, 0.97]);
    }

    let hcol = if is_java { [0.25, 0.25, 0.25, 1.0] } else { [0.98, 0.88, 0.64, 1.0] };
    let ecol = if is_java { [0.35, 0.35, 0.35, 0.95] } else { [0.64, 0.70, 0.78, 0.95] };
    draw_text_left(top_out, "CRAFTING TABLE (3X3 RECIPE BOOK)", panel_x0 + 0.04, panel_y1 - 0.055, 0.0062, safe_aspect, hcol);
    draw_text_right(top_out, "ESC / E TO CLOSE", panel_x1 - 0.04, panel_y1 - 0.055, 0.0044, safe_aspect, ecol);

    // 3 columns x 6 rows = 18 vanilla crafting recipes
    let cols = 3usize;
    let cw = (panel_x1 - panel_x0 - 0.12) / cols as f32;
    let ch = 0.155;
    let gap_x = 0.02;
    let gap_y = 0.022;
    let start_x = panel_x0 + 0.04;
    let start_y = panel_y1 - 0.12;

    for (idx, recipe) in CRAFT_RECIPES.iter().enumerate().take(18) {
        let col = idx % cols;
        let row = idx / cols;
        let x0 = start_x + col as f32 * (cw + gap_x);
        let x1 = x0 + cw - gap_x * 0.5;
        let y1 = start_y - row as f32 * (ch + gap_y);
        let y0 = y1 - ch;

        let ok = inv.can_craft(recipe);
        let bg = if ok { [0.16, 0.34, 0.24, 0.95] } else { [0.18, 0.19, 0.23, 0.86] };
        let bd = if ok { [0.42, 0.86, 0.56, 0.95] } else { [0.28, 0.30, 0.36, 0.80] };
        push_rect(bg_out, x0 - 0.003 / safe_aspect, y0 - 0.003, x1 + 0.003 / safe_aspect, y1 + 0.003, bd);
        push_rect(bg_out, x0, y0, x1, y1, bg);

        if let Some(cat_idx) = inv.find_catalog_idx(recipe.output_id) {
            let icon_h = ch * 0.58;
            let icon_w = icon_h / safe_aspect;
            let iy0 = (y0 + y1) * 0.5 - icon_h * 0.5;
            let tile = inv.tile_for_catalog(cat_idx);
            let tint = inv.catalog[cat_idx].tint;
            push_tex_rect(tex_out, x0 + 0.015, iy0, x0 + 0.015 + icon_w, iy0 + icon_h, tile, tint);
        }

        let tx = x0 + 0.085;
        draw_text_left(top_out, recipe.name, tx, y1 - 0.045, 0.0044, safe_aspect, if ok { [0.96, 1.0, 0.96, 1.0] } else { [0.72, 0.74, 0.78, 0.90] });
        let req: String = recipe
            .ingredients
            .iter()
            .map(|(id, q)| format!("{q}X {}", id.replace('_', " ").to_ascii_uppercase()))
            .collect::<Vec<_>>()
            .join(" + ");
        let req_short: String = req.chars().take(24).collect();
        draw_text_left(top_out, &req_short, tx, y0 + 0.042, 0.0034, safe_aspect, [0.68, 0.76, 0.82, 0.92]);

        maybe_push_slot_hover(top_out, cursor_ndc, x0, y0, x1, y1);
        hitboxes.push(UiHitbox { x0, y0, x1, y1, action: UiAction::CraftRecipe(idx) });
    }

    hitboxes
}

/// Interactive Furnace Smelting Screen (opened by right-clicking a placed Furnace).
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
    let mut hitboxes = Vec::with_capacity(12);
    let is_java = theme == UiTheme::Java;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.03, 0.04, 0.06, 0.68]);

    let px0 = -0.58;
    let px1 = 0.58;
    let py0 = -0.54;
    let py1 = 0.56;
    if is_java {
        push_java_bevel_panel(bg_out, px0, py0, px1, py1, safe_aspect);
    } else {
        push_rect(bg_out, px0 - 0.008 / safe_aspect, py0 - 0.008, px1 + 0.008 / safe_aspect, py1 + 0.008, [0.56, 0.48, 0.42, 0.96]);
        push_rect(bg_out, px0, py0, px1, py1, [0.13, 0.14, 0.17, 0.97]);
    }

    let hcol = if is_java { [0.25, 0.25, 0.25, 1.0] } else { [0.98, 0.72, 0.38, 1.0] };
    let ecol = if is_java { [0.35, 0.35, 0.35, 0.95] } else { [0.64, 0.70, 0.78, 0.95] };
    draw_text_left(top_out, "FURNACE SMELTING", px0 + 0.04, py1 - 0.055, 0.0062, safe_aspect, hcol);
    draw_text_right(top_out, "ESC / E TO CLOSE", px1 - 0.04, py1 - 0.055, 0.0044, safe_aspect, ecol);

    let slot_h = 0.14;
    let slot_w = slot_h / safe_aspect;

    // Input slot (top-left)
    let in_x0 = -0.32;
    let in_y0 = 0.18;
    draw_furnace_slot(bg_out, tex_out, top_out, in_x0, in_y0, slot_w, slot_h, safe_aspect, inv, inv.furnace.input.as_ref(), "INPUT", is_java, cursor_ndc);

    // Authentic Vanilla depleting burn flame gauge (dark silhouette + bottom-up lit rows)
    let burn_r = inv.furnace.burn_ratio().clamp(0.0, 1.0);
    let fl_icon_h = 0.085;
    let fl_x0 = in_x0 + slot_w * 0.22;
    let fl_y0_icon = 0.045;
    let empty_col = if is_java { [0.32, 0.32, 0.34, 0.92] } else { [0.24, 0.24, 0.28, 0.80] };
    draw_icon_5x5(bg_out, fl_x0, fl_y0_icon, fl_icon_h, safe_aspect, &FLAME_MASK, empty_col);
    if burn_r > 0.01 {
        let lit_rows = ((burn_r * 5.0).ceil() as usize).clamp(1, 5);
        let cell_h = fl_icon_h / 5.0;
        let cell_w = cell_h / safe_aspect;
        for row_from_bot in 0..lit_rows {
            let mask_row = FLAME_MASK[4 - row_from_bot];
            let ry0 = fl_y0_icon + row_from_bot as f32 * cell_h;
            let ry1 = ry0 + cell_h;
            let rcol = if row_from_bot <= 1 {
                [1.0, 0.88, 0.22, 0.98]
            } else {
                [0.98, 0.50, 0.10, 0.98]
            };
            for bit in 0..5 {
                if (mask_row & (1 << (4 - bit))) != 0 {
                    let rx0 = fl_x0 + bit as f32 * cell_w;
                    push_rect(top_out, rx0, ry0, rx0 + cell_w, ry1, rcol);
                }
            }
        }
    }

    // Fuel slot (bottom-left)
    let fl_y0 = -0.14;
    draw_furnace_slot(bg_out, tex_out, top_out, in_x0, fl_y0, slot_w, slot_h, safe_aspect, inv, inv.furnace.fuel.as_ref(), "FUEL", is_java, cursor_ndc);

    // Classic horizontal right-pointing smelting arrow track + smooth left-to-right fill
    let bar_x0 = -0.10;
    let bar_x1 = 0.12;
    let bar_y0 = 0.068;
    let bar_y1 = 0.102;
    let head_x1 = bar_x1 + 0.055;
    let mid_y = (bar_y0 + bar_y1) * 0.5;
    let track_col = if is_java { [0.545, 0.545, 0.545, 0.98] } else { [0.20, 0.22, 0.28, 0.95] };
    let fill_col = if is_java { [0.98, 0.98, 0.98, 0.98] } else { [0.96, 0.74, 0.24, 0.98] };
    push_rect(bg_out, bar_x0, bar_y0, bar_x1, bar_y1, track_col);
    push_rect(bg_out, bar_x1, bar_y0 - 0.018, bar_x1 + 0.022, bar_y1 + 0.018, track_col);
    push_rect(bg_out, bar_x1 + 0.022, mid_y - 0.020, bar_x1 + 0.040, mid_y + 0.020, track_col);
    push_rect(bg_out, bar_x1 + 0.040, mid_y - 0.010, head_x1, mid_y + 0.010, track_col);
    let total_arrow_w = head_x1 - bar_x0;
    let smelt_r = inv.furnace.smelt_ratio().clamp(0.0, 1.0);
    let fill_x1 = bar_x0 + total_arrow_w * smelt_r;
    if fill_x1 > bar_x0 + 0.001 {
        push_rect(top_out, bar_x0, bar_y0, fill_x1.min(bar_x1), bar_y1, fill_col);
        if fill_x1 > bar_x1 {
            push_rect(top_out, bar_x1, bar_y0 - 0.018, fill_x1.min(bar_x1 + 0.022), bar_y1 + 0.018, fill_col);
        }
        if fill_x1 > bar_x1 + 0.022 {
            push_rect(top_out, bar_x1 + 0.022, mid_y - 0.020, fill_x1.min(bar_x1 + 0.040), mid_y + 0.020, fill_col);
        }
        if fill_x1 > bar_x1 + 0.040 {
            push_rect(top_out, bar_x1 + 0.040, mid_y - 0.010, fill_x1.min(head_x1), mid_y + 0.010, fill_col);
        }
    }
    draw_text_centered(top_out, &format!("{:.0}%", smelt_r * 100.0), (bar_x0 + head_x1) * 0.5, bar_y1 + 0.036, 0.0044, safe_aspect, hcol);

    // Output slot (right)
    let out_x0 = 0.22;
    let out_y0 = 0.02;
    draw_furnace_slot(bg_out, tex_out, top_out, out_x0, out_y0, slot_w, slot_h, safe_aspect, inv, inv.furnace.output.as_ref(), "OUTPUT", is_java, cursor_ndc);

    // Action buttons along bottom
    let btn_y0 = py0 + 0.08;
    let btn_y1 = btn_y0 + 0.095;
    push_button(bg_out, top_out, &mut hitboxes, px0 + 0.04, btn_y0, -0.18, btn_y1, "LOAD HELD", false, safe_aspect, UiAction::FurnaceLoadInput);
    push_button(bg_out, top_out, &mut hitboxes, -0.15, btn_y0, 0.15, btn_y1, "ADD FUEL", false, safe_aspect, UiAction::FurnaceLoadFuel);
    push_button(bg_out, top_out, &mut hitboxes, 0.18, btn_y0, px1 - 0.04, btn_y1, "TAKE OUTPUT", inv.furnace.output.is_some(), safe_aspect, UiAction::FurnaceTakeOutput);

    let fhint_col = if is_java { [0.25, 0.25, 0.25, 1.0] } else { [0.68, 0.74, 0.82, 0.92] };
    draw_text_centered(top_out, "SMELTS: RAW IRON/GOLD -> INGOTS | SAND -> GLASS | COBBLE -> STONE", 0.0, py0 + 0.24, 0.0038, safe_aspect, fhint_col);

    hitboxes
}

#[allow(clippy::too_many_arguments)]
fn draw_furnace_slot(
    bg_out: &mut Vec<HudVertex>,
    tex_out: &mut Vec<HudTexVertex>,
    top_out: &mut Vec<HudVertex>,
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
    aspect: f32,
    inv: &PlayerInventory,
    stack: Option<&crate::inventory::ItemStack>,
    label: &str,
    is_java: bool,
    cursor_ndc: (f32, f32),
) {
    if is_java {
        push_java_recessed_slot(bg_out, x0, y0, x0 + w, y0 + h, aspect);
    } else {
        push_rect(bg_out, x0 - 0.004 / aspect, y0 - 0.004, x0 + w + 0.004 / aspect, y0 + h + 0.004, [0.42, 0.45, 0.52, 0.92]);
        push_rect(bg_out, x0, y0, x0 + w, y0 + h, [0.18, 0.20, 0.25, 0.96]);
    }
    let lcol = if is_java { [0.25, 0.25, 0.25, 1.0] } else { [0.76, 0.80, 0.86, 0.95] };
    draw_text_centered(top_out, label, x0 + w * 0.5, y0 + h + 0.025, 0.0038, aspect, lcol);
    if let Some(st) = stack {
        let def = &inv.catalog[st.catalog_idx];
        let tile = inv.tile_for_catalog(st.catalog_idx);
        let iy = h * 0.12;
        let ix = iy / aspect;
        push_tex_rect(tex_out, x0 + ix, y0 + iy, x0 + w - ix, y0 + h - iy, tile, def.tint);
        if st.count > 1 {
            let txt = format!("{}", st.count);
            draw_text_right(top_out, &txt, x0 + w - 0.006 / aspect, y0 + 0.020, 0.0042, aspect, [0.05, 0.05, 0.05, 0.92]);
            draw_text_right(top_out, &txt, x0 + w - 0.008 / aspect, y0 + 0.022, 0.0042, aspect, [0.98, 0.98, 0.98, 1.0]);
        }
    }
    maybe_push_slot_hover(top_out, cursor_ndc, x0, y0, x0 + w, y0 + h);
}

/// Interactive 27-slot Chest Container Screen (right-click any placed Chest).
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
    let mut hitboxes = Vec::with_capacity(32);
    let is_java = theme == UiTheme::Java;

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.03, 0.04, 0.06, 0.68]);

    let cols = 9usize;
    let slot_h = 0.11;
    let slot_w = slot_h / safe_aspect;
    let gap_x = slot_w * 0.15;
    let gap_y = slot_h * 0.16;
    let grid_w = cols as f32 * slot_w + (cols - 1) as f32 * gap_x;
    let pad_x = 0.06 / safe_aspect;
    let px0 = -grid_w * 0.5 - pad_x;
    let px1 = grid_w * 0.5 + pad_x;
    let py0 = -0.56;
    let py1 = 0.56;

    if is_java {
        push_java_bevel_panel(bg_out, px0, py0, px1, py1, safe_aspect);
    } else {
        push_rect(bg_out, px0 - 0.008 / safe_aspect, py0 - 0.008, px1 + 0.008 / safe_aspect, py1 + 0.008, [0.64, 0.46, 0.24, 0.96]);
        push_rect(bg_out, px0, py0, px1, py1, [0.13, 0.14, 0.18, 0.97]);
    }

    let hcol = if is_java { [0.25, 0.25, 0.25, 1.0] } else { [0.98, 0.86, 0.56, 1.0] };
    let ecol = if is_java { [0.35, 0.35, 0.35, 0.95] } else { [0.64, 0.70, 0.78, 0.95] };
    draw_text_left(top_out, "CHEST STORAGE (CLICK ITEM TO TAKE)", px0 + 0.04 / safe_aspect, py1 - 0.055, 0.0056, safe_aspect, hcol);
    draw_text_right(top_out, "ESC / E TO CLOSE", px1 - 0.04 / safe_aspect, py1 - 0.055, 0.0044, safe_aspect, ecol);

    let grid_top = py1 - 0.13;
    for row in 0..3 {
        for col in 0..cols {
            let idx = row * cols + col;
            let sx0 = -grid_w * 0.5 + col as f32 * (slot_w + gap_x);
            let sx1 = sx0 + slot_w;
            let sy1 = grid_top - row as f32 * (slot_h + gap_y);
            let sy0 = sy1 - slot_h;

            if is_java {
                push_java_recessed_slot(bg_out, sx0, sy0, sx1, sy1, safe_aspect);
            } else {
                push_rect(bg_out, sx0 - 0.003 / safe_aspect, sy0 - 0.003, sx1 + 0.003 / safe_aspect, sy1 + 0.003, [0.36, 0.38, 0.44, 0.88]);
                push_rect(bg_out, sx0, sy0, sx1, sy1, [0.18, 0.20, 0.25, 0.95]);
            }

            if let Some(slots) = chest_slots {
                if let Some(st) = &slots[idx] {
                    let def = &inv.catalog[st.catalog_idx];
                    let tile = inv.tile_for_catalog(st.catalog_idx);
                    let iy = slot_h * 0.12;
                    let ix = iy / safe_aspect;
                    push_tex_rect(tex_out, sx0 + ix, sy0 + iy, sx1 - ix, sy1 - iy, tile, def.tint);
                    if st.count > 1 {
                        let txt = format!("{}", st.count);
                        draw_text_right(top_out, &txt, sx1 - 0.004 / safe_aspect, sy0 + 0.016, 0.0038, safe_aspect, [0.05, 0.05, 0.05, 0.92]);
                        draw_text_right(top_out, &txt, sx1 - 0.006 / safe_aspect, sy0 + 0.018, 0.0038, safe_aspect, [0.98, 0.98, 0.98, 1.0]);
                    }
                }
            }
            hitboxes.push(UiHitbox { x0: sx0, y0: sy0, x1: sx1, y1: sy1, action: UiAction::ChestTakeSlot(idx) });
            maybe_push_slot_hover(top_out, cursor_ndc, sx0, sy0, sx1, sy1);
        }
    }

    let btn_y0 = py0 + 0.07;
    let btn_y1 = btn_y0 + 0.095;
    let label = format!("STORE HELD: {}", inv.selected_item_name().to_ascii_uppercase());
    push_button(bg_out, top_out, &mut hitboxes, -0.44, btn_y0, 0.44, btn_y1, &label, true, safe_aspect, UiAction::ChestStoreHeld);

    hitboxes
}

/// Interactive Video, Audio & Language Options Screen (26.3 blurred-panorama 3-zone layout + 150x20 grid).
#[allow(clippy::too_many_arguments)]
pub fn append_options_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_name: &str,
    upscaler_label: &str,
    bloom_enabled: bool,
    music_enabled: bool,
    fov_deg: f32,
    mouse_sens: f32,
    gpu_label: &str,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(12);
    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;

    if theme == UiTheme::Java {
        push_mc_26_3_menu_backdrop(bg_out, 0.68, -0.62, gp);
    } else {
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.06, 0.07, 0.10, 0.94]);
    }

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;
    let title = i18n::t("options.video_audio");
    draw_text_fitted_centered(top_out, &title, sh_x, 0.84 - sh_y, 1.10, 0.0072, safe_aspect, [0.14, 0.14, 0.14, 0.96]);
    draw_text_fitted_centered(top_out, &title, 0.0, 0.84, 1.10, 0.0072, safe_aspect, [1.0, 1.0, 1.0, 1.0]);

    let col_w = 150.0 * px;
    let gap_x = 8.0 * px;
    let bh = 20.0 * py;
    let gap_y = 4.0 * py;
    let mut y = 0.34;

    let fov_txt = format!("{}: {:.0}°", i18n::t("options.fov"), fov_deg);
    let sens_txt = format!("{}: {:.1}x", i18n::t("options.sensitivity"), mouse_sens);
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, -gap_x * 0.5 - col_w, y, -gap_x * 0.5, y + bh, &fov_txt, ButtonStyle::Normal, safe_aspect, UiAction::CycleFov);
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, gap_x * 0.5, y, gap_x * 0.5 + col_w, y + bh, &sens_txt, ButtonStyle::Normal, safe_aspect, UiAction::CycleSensitivity);
    y -= bh + gap_y;

    let up_txt = format!("{}: {upscaler_label}", i18n::t("options.upscaler"));
    let lang_txt = format!("{}: {}", i18n::t("options.language.title"), i18n::active_lang_name());
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, -gap_x * 0.5 - col_w, y, -gap_x * 0.5, y + bh, &up_txt, ButtonStyle::Normal, safe_aspect, UiAction::CycleUpscaler);
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, gap_x * 0.5, y, gap_x * 0.5 + col_w, y + bh, &lang_txt, ButtonStyle::Normal, safe_aspect, UiAction::OpenLanguage);
    y -= bh + gap_y;

    let sh_txt = format!("{}: {shader_name}...", i18n::t("menu.shaders"));
    let bl_val = if bloom_enabled { i18n::t("gui.on") } else { i18n::t("gui.off") };
    let bl_txt = format!("{}: {bl_val}", i18n::t("options.bloom"));
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, -gap_x * 0.5 - col_w, y, -gap_x * 0.5, y + bh, &sh_txt, ButtonStyle::Normal, safe_aspect, UiAction::OpenShaderPacks);
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, gap_x * 0.5, y, gap_x * 0.5 + col_w, y + bh, &bl_txt, ButtonStyle::Normal, safe_aspect, UiAction::ToggleBloom);
    y -= bh + gap_y;

    let mu_val = if music_enabled { i18n::t("gui.on") } else { i18n::t("gui.paused") };
    let mu_txt = format!("{}: {mu_val}", i18n::t("options.music"));
    let ui_txt = format!("{}: {}", i18n::t("menu.ui_style"), theme.label());
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, -gap_x * 0.5 - col_w, y, -gap_x * 0.5, y + bh, &mu_txt, ButtonStyle::Normal, safe_aspect, UiAction::ToggleMusic);
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, gap_x * 0.5, y, gap_x * 0.5 + col_w, y + bh, &ui_txt, ButtonStyle::Normal, safe_aspect, UiAction::ToggleUiTheme);

    let done_w = 200.0 * px;
    let done_y0 = -0.84;
    push_themed_button(theme, bg_out, top_out, &mut hitboxes, -done_w * 0.5, done_y0, done_w * 0.5, done_y0 + bh, &i18n::t("gui.done"), ButtonStyle::Primary, safe_aspect, UiAction::ResumeGame);
    draw_text_fitted_centered(
        top_out,
        &format!("GPU: {gpu_label}"),
        0.0,
        -0.93,
        1.40,
        0.0040,
        safe_aspect,
        [0.64, 0.64, 0.66, 0.92],
    );

    hitboxes
}

/// Authentic 1:1 Vanilla Minecraft Java Edition 26.3 Language Selection Screen
/// (Blurred panorama 3-zone overlay + 2px separators + 200x20 pure-black search box +
///  centered list with full-width black selected row + 6px scrollbar + disclaimer + Font Settings & Done).
pub fn append_language_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    append_language_screen_ex(bg_out, top_out, aspect, theme, "", (-2.0, -2.0))
}

pub fn append_language_screen_ex(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    theme: UiTheme,
    search_query: &str,
    cursor_ndc: (f32, f32),
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(16);
    let gp = VANILLA_GUI_PX;
    let px = gp / safe_aspect;
    let py = gp;

    // 1. 26.3 Three-zone dark overlay over blurred panorama + 2px horizontal separators
    let header_y = 0.54;
    let footer_y = -0.56;
    if theme == UiTheme::Java {
        push_mc_26_3_menu_backdrop(bg_out, header_y, footer_y, gp);
    } else {
        push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.06, 0.07, 0.10, 0.94]);
        push_mc_26_3_menu_backdrop(bg_out, header_y, footer_y, gp);
    }

    let sh_x = 0.85 * px;
    let sh_y = 0.85 * py;

    // 2. Header: centered white shadowed title "语言" + 200x20 pure-black focused search box
    let title = i18n::t("options.language.title");
    draw_text_fitted_centered(top_out, &title, sh_x, 0.86 - sh_y, 0.90, 0.0066, safe_aspect, [0.14, 0.14, 0.14, 0.96]);
    draw_text_fitted_centered(top_out, &title, 0.0, 0.86, 0.90, 0.0066, safe_aspect, [1.0, 1.0, 1.0, 1.0]);

    let search_w = 200.0 * px;
    let search_h = 20.0 * py;
    let search_y0 = 0.60;
    push_mc_search_box(
        bg_out,
        top_out,
        -search_w * 0.5,
        search_y0,
        search_w * 0.5,
        search_y0 + search_h,
        search_query,
        true,
        gp,
        safe_aspect,
    );

    // 3. Middle Scroll List: filtered languages, 18px row height, 286px selected pure-black box
    let active_code = i18n::active_lang_code();
    let filtered = i18n::filter_languages(search_query);
    let row_w = 286.0 * px;
    let row_h = 16.5 * py;
    let row_gap = 0.0;
    let max_visible = 8usize;
    let mut y = header_y - 2.5 * py - row_h;

    for &(orig_idx, lang) in filtered.iter().take(max_visible) {
        let selected = lang.code == active_code;
        let rx0 = -row_w * 0.5;
        let rx1 = row_w * 0.5;
        if selected {
            // Full-width pure-black `#000000` rectangle + crisp 1px `#A0A0A0`/`#FFFFFF` outer border
            push_rect(bg_out, rx0 - px, y - py, rx1 + px, y + row_h + py, [0.92, 0.92, 0.92, 1.0]);
            push_rect(bg_out, rx0, y, rx1, y + row_h, [0.0, 0.0, 0.0, 1.0]);
        }
        let label = format!("{} ({})", lang.native_name, lang.region);
        let cy = y + row_h * 0.5 + 0.3 * py;
        draw_text_fitted_centered(top_out, &label, sh_x, cy - sh_y, row_w * 0.92, 0.0052, safe_aspect, [0.12, 0.12, 0.12, 0.96]);
        draw_text_fitted_centered(top_out, &label, 0.0, cy, row_w * 0.92, 0.0052, safe_aspect, [1.0, 1.0, 1.0, 1.0]);
        hitboxes.push(UiHitbox {
            x0: rx0,
            y0: y,
            x1: rx1,
            y1: y + row_h,
            action: UiAction::SelectLanguage(orig_idx),
        });
        y -= row_h + row_gap;
    }

    // 4. Right-edge 6px vertical scrollbar (`#000000` track + `#C0C0C0` thumb)
    let sb_x0 = row_w * 0.5 + 6.0 * px;
    let visible_frac = (max_visible as f32 / filtered.len().max(1) as f32).clamp(0.18, 0.72);
    push_mc_scrollbar(
        bg_out,
        sb_x0,
        footer_y + 2.0 * py,
        header_y - 2.0 * py,
        0.0,
        visible_frac,
        gp,
        safe_aspect,
    );

    // 5. Footer: `#A0A0A0` shadowed disclaimer note + two 150x20 stone buttons (gap 8px)
    let note = i18n::t("options.language.note");
    draw_text_fitted_centered(top_out, &note, sh_x, -0.66 - sh_y, 1.40, 0.0046, safe_aspect, [0.10, 0.10, 0.10, 0.94]);
    draw_text_fitted_centered(top_out, &note, 0.0, -0.66, 1.40, 0.0046, safe_aspect, [0.627, 0.627, 0.627, 1.0]);

    let btn_w = 150.0 * px;
    let btn_gap = 8.0 * px;
    let bh = 20.0 * py;
    let by0 = -0.90;
    let by1 = by0 + bh;
    let lx0 = -btn_gap * 0.5 - btn_w;
    let lx1 = -btn_gap * 0.5;
    let rx0 = btn_gap * 0.5;
    let rx1 = btn_gap * 0.5 + btn_w;

    let is_hov = |x0: f32, y0: f32, x1: f32, y1: f32| {
        cursor_ndc.0 >= x0 && cursor_ndc.0 <= x1 && cursor_ndc.1 >= y0 && cursor_ndc.1 <= y1
    };

    push_themed_button_ex(
        theme, bg_out, top_out, &mut hitboxes,
        lx0, by0, lx1, by1,
        &i18n::t("options.font_settings"), ButtonStyle::Normal, safe_aspect,
        is_hov(lx0, by0, lx1, by1),
        UiAction::OpenOptions,
    );
    push_themed_button_ex(
        theme, bg_out, top_out, &mut hitboxes,
        rx0, by0, rx1, by1,
        &i18n::t("gui.done"), ButtonStyle::Primary, safe_aspect,
        is_hov(rx0, by0, rx1, by1),
        UiAction::OpenOptions,
    );

    hitboxes
}

/// Interactive Multiplayer Server List Screen (direct vanilla server connect).
pub fn append_multiplayer_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    servers: &[crate::settings::ServerEntry],
    pinger: &crate::server_pinger::ServerPinger,
    active_edition: rc_proto::ServerEdition,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(14);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.03, 0.04, 0.07, 0.76]);
    let (header, sub) = match active_edition {
        rc_proto::ServerEdition::Java => (
            "JAVA EDITION 26.4.1 SERVERS (TCP / PROTO 779)",
            "STRICTLY JAVA SERVERS | SWITCH TAB BELOW FOR BEDROCK EDITION",
        ),
        rc_proto::ServerEdition::Bedrock => (
            "BEDROCK EDITION 26.71 SERVERS (UDP RAKNET / PROTO 2259)",
            "STRICTLY BEDROCK SERVERS | SWITCH TAB BELOW FOR JAVA EDITION",
        ),
    };
    draw_text_centered(top_out, header, 0.0, 0.68, 0.0105, safe_aspect, [0.96, 0.98, 1.0, 1.0]);
    draw_text_centered(top_out, sub, 0.0, 0.57, 0.0040, safe_aspect, [0.64, 0.76, 0.88, 0.95]);

    // Dedicated Edition Switch Tabs (Java vs Bedrock clearly separated)
    let is_java = active_edition == rc_proto::ServerEdition::Java;
    push_button(
        bg_out,
        top_out,
        &mut hitboxes,
        -0.52,
        0.41,
        -0.02,
        0.50,
        "JAVA EDITION 26.4.1",
        is_java,
        safe_aspect,
        if is_java { UiAction::RefreshServers } else { UiAction::ToggleUiTheme },
    );
    push_button(
        bg_out,
        top_out,
        &mut hitboxes,
        0.02,
        0.41,
        0.52,
        0.50,
        "BEDROCK EDITION 26.71",
        !is_java,
        safe_aspect,
        if !is_java { UiAction::RefreshServers } else { UiAction::ToggleUiTheme },
    );

    let bw = 1.04;
    let bh = 0.135;
    let gap = 0.030;
    let mut y = 0.21;

    for (idx, srv) in servers
        .iter()
        .enumerate()
        .filter(|(_, s)| s.edition == active_edition)
        .take(4)
    {
        let (status_tag, status_col) = match pinger.status(idx) {
            Some(crate::server_pinger::ServerPingStatus::Online { latency_ms, online, max, version, .. }) => {
                let col = if *latency_ms < 120 {
                    [0.34, 0.94, 0.44, 0.98]
                } else if *latency_ms < 280 {
                    [0.96, 0.82, 0.24, 0.98]
                } else {
                    [0.94, 0.32, 0.28, 0.98]
                };
                (format!("{online}/{max}  {latency_ms}MS  {version}"), col)
            }
            Some(crate::server_pinger::ServerPingStatus::Pinging) => {
                ("PINGING...".to_owned(), [0.70, 0.80, 0.92, 0.92])
            }
            Some(crate::server_pinger::ServerPingStatus::Offline(_)) => {
                ("OFFLINE".to_owned(), [0.88, 0.32, 0.30, 0.94])
            }
            None => ("READY".to_owned(), [0.68, 0.76, 0.86, 0.90]),
        };
        let label = format!("[{}] {}  ({})", srv.edition.badge(), srv.name.to_ascii_uppercase(), srv.address);
        push_button(
            bg_out,
            top_out,
            &mut hitboxes,
            -bw * 0.5,
            y,
            bw * 0.5,
            y + bh,
            &label,
            idx == 0,
            safe_aspect,
            UiAction::ConnectServer(idx),
        );
        draw_text_right(
            top_out,
            &status_tag.to_ascii_uppercase(),
            bw * 0.5 - 0.024,
            y + 0.026,
            0.0038,
            safe_aspect,
            status_col,
        );
        y -= bh + gap;
    }

    push_button(bg_out, top_out, &mut hitboxes, -0.52, -0.74, -0.04, -0.63, "REFRESH PING", true, safe_aspect, UiAction::RefreshServers);
    push_button(bg_out, top_out, &mut hitboxes, 0.04, -0.74, 0.52, -0.63, "BACK TO MAIN MENU", false, safe_aspect, UiAction::OpenMainMenu);

    hitboxes
}

/// Interactive Pluggable Shader Packs Screen (switch live between Vanilla, BSL, Complementary, SEUS, or external ./shaders/<pack>/).
pub fn append_shader_packs_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    shader_packs: &[(String, String, bool)],
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let mut hitboxes = Vec::with_capacity(12);

    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.03, 0.04, 0.07, 0.74]);
    draw_text_centered(top_out, "SHADER PACKS (PLUGGABLE WGSL INTERFACE)", 0.0, 0.66, 0.011, safe_aspect, [0.96, 0.98, 1.0, 1.0]);
    draw_text_centered(
        top_out,
        "CLICK ANY PACK TO HOT-RELOAD PIPELINES | DROP CUSTOM WGSL IN ./SHADERS/<NAME>/",
        0.0,
        0.54,
        0.0040,
        safe_aspect,
        [0.64, 0.76, 0.88, 0.95],
    );

    let bw = 1.08;
    let bh = 0.11;
    let gap = 0.024;
    let mut y = 0.34;
    let mut active_desc = "";

    for (idx, (name, desc, is_active)) in shader_packs.iter().enumerate().take(6) {
        if *is_active {
            active_desc = desc.as_str();
        }
        let label = if *is_active {
            format!("[ACTIVE] {name}")
        } else {
            name.clone()
        };
        push_button(
            bg_out,
            top_out,
            &mut hitboxes,
            -bw * 0.5,
            y,
            bw * 0.5,
            y + bh,
            &label,
            *is_active,
            safe_aspect,
            UiAction::SelectShaderPack(idx),
        );
        y -= bh + gap;
    }

    if !active_desc.is_empty() {
        draw_text_centered(
            top_out,
            active_desc,
            0.0,
            -0.56,
            0.0044,
            safe_aspect,
            [0.52, 0.92, 0.66, 0.98],
        );
    }

    push_button(bg_out, top_out, &mut hitboxes, -0.44, -0.76, -0.02, -0.65, "OPTIONS", false, safe_aspect, UiAction::OpenOptions);
    push_button(bg_out, top_out, &mut hitboxes, 0.02, -0.76, 0.44, -0.65, "DONE (ESC)", true, safe_aspect, UiAction::ResumeGame);

    hitboxes
}

/// Interactive Vanilla Villager Trading Screen.
pub fn append_villager_trade_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let is_java = theme == UiTheme::Java;
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.03, 0.05, 0.72]);
    let (px0, py0, px1, py1) = (-0.64, -0.68, 0.64, 0.72);
    if is_java {
        push_java_bevel_panel(bg_out, px0, py0, px1, py1, safe_aspect);
    } else {
        push_rect(bg_out, px0, py0, px1, py1, [0.10, 0.12, 0.16, 0.96]);
    }
    let title_col = if is_java { [0.25, 0.25, 0.25, 1.0] } else { [0.95, 0.98, 1.0, 1.0] };
    draw_text_centered(top_out, "VILLAGER TRADING", 0.0, py1 - 0.065, 0.0072, safe_aspect, title_col);
    draw_text_centered(
        top_out,
        &format!("EMERALDS: {}   (CLICK OFFER TO TRADE)", inv.count_item("emerald")),
        0.0,
        py1 - 0.125,
        0.0044,
        safe_aspect,
        if is_java { [0.08, 0.44, 0.18, 1.0] } else { [0.34, 0.92, 0.56, 1.0] },
    );
    let mut hitboxes = Vec::new();
    let row_h = 0.115;
    let mut y1 = py1 - 0.19;
    for (i, offer) in crate::inventory::VILLAGER_TRADES.iter().enumerate() {
        let y0 = y1 - row_h;
        let can = inv.mode == crate::inventory::GameMode::Creative || inv.count_item(offer.cost_id) >= offer.cost_qty as u32;
        let bg = if can {
            if is_java { [0.46, 0.56, 0.46, 0.98] } else { [0.16, 0.34, 0.24, 0.96] }
        } else if is_java {
            [0.545, 0.545, 0.545, 0.96]
        } else {
            [0.16, 0.17, 0.20, 0.88]
        };
        push_rect(bg_out, px0 + 0.06, y0, px1 - 0.06, y1, bg);
        draw_text_centered(
            top_out,
            offer.label,
            0.0,
            (y0 + y1) * 0.5,
            0.0048,
            safe_aspect,
            if can { [1.0, 1.0, 1.0, 1.0] } else { [0.70, 0.70, 0.72, 0.88] },
        );
        hitboxes.push(UiHitbox { x0: px0 + 0.06, y0, x1: px1 - 0.06, y1, action: UiAction::ExecuteTrade(i) });
        y1 = y0 - 0.022;
    }
    hitboxes
}

/// Interactive Vanilla Brewing Stand Screen.
pub fn append_brewing_stand_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let is_java = theme == UiTheme::Java;
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.03, 0.05, 0.72]);
    let (px0, py0, px1, py1) = (-0.64, -0.58, 0.64, 0.64);
    if is_java {
        push_java_bevel_panel(bg_out, px0, py0, px1, py1, safe_aspect);
    } else {
        push_rect(bg_out, px0, py0, px1, py1, [0.10, 0.12, 0.16, 0.96]);
    }
    let title_col = if is_java { [0.25, 0.25, 0.25, 1.0] } else { [0.95, 0.98, 1.0, 1.0] };
    draw_text_centered(top_out, "BREWING STAND", 0.0, py1 - 0.065, 0.0072, safe_aspect, title_col);
    draw_text_centered(
        top_out,
        &format!("BLAZE POWDER: {}   (CLICK TO BREW)", inv.count_item("blaze_powder")),
        0.0,
        py1 - 0.125,
        0.0044,
        safe_aspect,
        if is_java { [0.58, 0.30, 0.06, 1.0] } else { [0.98, 0.68, 0.26, 1.0] },
    );
    let mut hitboxes = Vec::new();
    let row_h = 0.135;
    let mut y1 = py1 - 0.20;
    for (i, rec) in crate::inventory::BREW_RECIPES.iter().enumerate() {
        let y0 = y1 - row_h;
        let can = inv.mode == crate::inventory::GameMode::Creative
            || (inv.count_item("blaze_powder") >= 1 && inv.count_item(rec.reagent_id) >= 1);
        let bg = if can {
            if is_java { [0.44, 0.42, 0.60, 0.98] } else { [0.24, 0.18, 0.38, 0.96] }
        } else if is_java {
            [0.545, 0.545, 0.545, 0.96]
        } else {
            [0.16, 0.17, 0.20, 0.88]
        };
        push_rect(bg_out, px0 + 0.06, y0, px1 - 0.06, y1, bg);
        draw_text_centered(
            top_out,
            rec.label,
            0.0,
            (y0 + y1) * 0.5,
            0.0048,
            safe_aspect,
            if can { [1.0, 1.0, 1.0, 1.0] } else { [0.70, 0.70, 0.72, 0.88] },
        );
        hitboxes.push(UiHitbox { x0: px0 + 0.06, y0, x1: px1 - 0.06, y1, action: UiAction::BrewPotion(i) });
        y1 = y0 - 0.025;
    }
    hitboxes
}

/// True 3D perspective-projected articulated player paper doll for Java Classic Inventory.
/// Projects voxel limbs, equipped armor tiers, main-hand & off-hand items with cursor yaw/pitch,
/// back-face culling, directional face shading, and painter's Z-sorting.
#[allow(clippy::too_many_arguments)]
fn draw_3d_player_paper_doll(
    out: &mut Vec<HudVertex>,
    dx0: f32,
    dy0: f32,
    dx1: f32,
    dy1: f32,
    safe_aspect: f32,
    cursor_ndc: (f32, f32),
    inv: &PlayerInventory,
) {
    let cx = (dx0 + dx1) * 0.5;
    let cy = (dy0 + dy1) * 0.5 - 0.01;
    let scale_y = (dy1 - dy0) * 0.42;
    let scale_x = scale_y / safe_aspect;
    let body_yaw = ((cursor_ndc.0 - cx) * 0.95).clamp(-0.62, 0.62);
    let head_yaw = ((cursor_ndc.0 - cx) * 1.45).clamp(-0.88, 0.88);
    let head_pitch = ((cursor_ndc.1 - (dy0 + (dy1 - dy0) * 0.72)) * 0.90).clamp(-0.48, 0.48);

    let tier_rgb = |t: Option<crate::armor::ArmorTier>| -> Option<[f32; 3]> {
        match t? {
            crate::armor::ArmorTier::Leather => Some([0.58, 0.36, 0.20]),
            crate::armor::ArmorTier::Iron => Some([0.82, 0.84, 0.88]),
            crate::armor::ArmorTier::Gold => Some([0.96, 0.82, 0.28]),
            crate::armor::ArmorTier::Diamond => Some([0.28, 0.88, 0.86]),
        }
    };
    let skin = [0.80, 0.60, 0.46];
    let helm_col = tier_rgb(inv.armor_loadout.slots[0]);
    let chest_col = tier_rgb(inv.armor_loadout.slots[1]).unwrap_or([0.02, 0.66, 0.68]);
    let legs_col = tier_rgb(inv.armor_loadout.slots[2]).unwrap_or([0.22, 0.26, 0.62]);
    let boots_col = tier_rgb(inv.armor_loadout.slots[3]).unwrap_or([0.34, 0.34, 0.38]);
    let sleeve_col = tier_rgb(inv.armor_loadout.slots[1]).unwrap_or([0.02, 0.62, 0.64]);

    struct Quad3D {
        pts: [[f32; 2]; 4],
        depth: f32,
        color: [f32; 4],
    }
    let mut quads: Vec<Quad3D> = Vec::with_capacity(96);

    let rot_y = |p: [f32; 3], a: f32| -> [f32; 3] {
        let (s, c) = a.sin_cos();
        [p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c]
    };
    let rot_x = |p: [f32; 3], a: f32| -> [f32; 3] {
        let (s, c) = a.sin_cos();
        [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c]
    };

    let mut push_box = |min: [f32; 3], max: [f32; 3], pivot: [f32; 3], yaw: f32, pitch: f32, rgb: [f32; 3]| {
        let corners_local = [
            [min[0], min[1], min[2]],
            [max[0], min[1], min[2]],
            [max[0], max[1], min[2]],
            [min[0], max[1], min[2]],
            [min[0], min[1], max[2]],
            [max[0], min[1], max[2]],
            [max[0], max[1], max[2]],
            [min[0], max[1], max[2]],
        ];
        let mut world = [[0.0f32; 3]; 8];
        for (i, c) in corners_local.iter().enumerate() {
            let rel = [c[0] - pivot[0], c[1] - pivot[1], c[2] - pivot[2]];
            let p1 = rot_x(rel, pitch);
            let p2 = rot_y(p1, yaw);
            // Slight downward camera tilt (-0.12 rad) like Vanilla InventoryScreen
            let p3 = rot_x([p2[0] + pivot[0], p2[1] + pivot[1], p2[2] + pivot[2]], -0.10);
            world[i] = p3;
        }
        // 6 faces with outward CCW winding (looking from outside toward box center)
        let faces: [([usize; 4], f32); 6] = [
            ([4, 5, 6, 7], 0.96), // +Z front
            ([1, 0, 3, 2], 0.62), // -Z back
            ([5, 1, 2, 6], 0.78), // +X right
            ([0, 4, 7, 3], 0.74), // -X left
            ([7, 6, 2, 3], 1.00), // +Y top
            ([0, 1, 5, 4], 0.54), // -Y bottom
        ];
        let cam_z = 3.8f32;
        let focal = 3.1f32;
        let clamp_x0 = dx0 + 0.008 / safe_aspect;
        let clamp_x1 = dx1 - 0.008 / safe_aspect;
        let clamp_y0 = dy0 + 0.008;
        let clamp_y1 = dy1 - 0.008;
        for (idx, shade) in faces {
            let v0 = world[idx[0]];
            let v1 = world[idx[1]];
            let v2 = world[idx[2]];
            let v3 = world[idx[3]];
            let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
            let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
            let n = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let fc = [
                (v0[0] + v1[0] + v2[0] + v3[0]) * 0.25,
                (v0[1] + v1[1] + v2[1] + v3[1]) * 0.25,
                (v0[2] + v1[2] + v2[2] + v3[2]) * 0.25,
            ];
            let to_cam = [-fc[0], -fc[1], cam_z - fc[2]];
            if n[0] * to_cam[0] + n[1] * to_cam[1] + n[2] * to_cam[2] <= 0.0 {
                continue;
            }
            let mut pts = [[0.0f32; 2]; 4];
            for (k, v) in [v0, v1, v2, v3].iter().enumerate() {
                let denom = (cam_z - v[2]).max(0.5);
                let persp = focal / denom;
                let sx = (cx + v[0] * persp * scale_x).clamp(clamp_x0, clamp_x1);
                let sy = (cy + v[1] * persp * scale_y).clamp(clamp_y0, clamp_y1);
                pts[k] = [sx, sy];
            }
            quads.push(Quad3D {
                pts,
                depth: fc[2],
                color: [
                    (rgb[0] * shade).min(1.0),
                    (rgb[1] * shade).min(1.0),
                    (rgb[2] * shade).min(1.0),
                    1.0,
                ],
            });
        }
    };

    // Legs (with boot cuffs at bottom)
    push_box([-0.24, -0.92, -0.12], [-0.02, -0.66, 0.12], [0.0, 0.0, 0.0], body_yaw, 0.0, boots_col);
    push_box([0.02, -0.92, -0.12], [0.24, -0.66, 0.12], [0.0, 0.0, 0.0], body_yaw, 0.0, boots_col);
    push_box([-0.24, -0.66, -0.12], [-0.02, -0.16, 0.12], [0.0, 0.0, 0.0], body_yaw, 0.0, legs_col);
    push_box([0.02, -0.66, -0.12], [0.24, -0.16, 0.12], [0.0, 0.0, 0.0], body_yaw, 0.0, legs_col);
    // Torso
    push_box([-0.25, -0.16, -0.13], [0.25, 0.44, 0.13], [0.0, 0.0, 0.0], body_yaw, 0.0, chest_col);
    // Left & Right Arms (upper sleeve + forearm skin)
    push_box([-0.46, 0.18, -0.11], [-0.26, 0.44, 0.11], [0.0, 0.0, 0.0], body_yaw, 0.0, sleeve_col);
    push_box([-0.46, -0.14, -0.11], [-0.26, 0.18, 0.11], [0.0, 0.0, 0.0], body_yaw, 0.0, skin);
    push_box([0.26, 0.18, -0.11], [0.46, 0.44, 0.11], [0.0, 0.0, 0.0], body_yaw, 0.0, sleeve_col);
    push_box([0.26, -0.14, -0.11], [0.46, 0.18, 0.11], [0.0, 0.0, 0.0], body_yaw, 0.0, skin);

    // Main-hand equipped item in right hand (+X)
    if let Some(sel) = inv.selected_item() {
        push_box([0.30, -0.22, 0.08], [0.54, 0.06, 0.32], [0.0, 0.0, 0.0], body_yaw, 0.0, sel.hand_color);
    }
    // Off-hand equipped shield on left arm (-X)
    if inv.offhand_durability.is_some() {
        push_box([-0.56, -0.22, 0.06], [-0.42, 0.24, 0.20], [0.0, 0.0, 0.0], body_yaw, 0.0, [0.56, 0.40, 0.24]);
    }

    // Head (rotates independently toward cursor yaw & pitch)
    let neck = [0.0, 0.44, 0.0];
    push_box([-0.24, 0.44, -0.24], [0.24, 0.92, 0.24], neck, head_yaw, head_pitch, skin);
    // Hair or Helmet cap
    let cap = helm_col.unwrap_or([0.26, 0.17, 0.11]);
    push_box([-0.255, 0.78, -0.255], [0.255, 0.94, 0.255], neck, head_yaw, head_pitch, cap);
    // 3D-projected eyes on front face of head
    push_box([-0.15, 0.62, 0.235], [-0.05, 0.69, 0.255], neck, head_yaw, head_pitch, [0.16, 0.24, 0.62]);
    push_box([0.05, 0.62, 0.235], [0.15, 0.69, 0.255], neck, head_yaw, head_pitch, [0.16, 0.24, 0.62]);

    // Painter's sort back-to-front (smaller Z is farther from camera at +cam_z)
    quads.sort_by(|a, b| a.depth.partial_cmp(&b.depth).unwrap_or(std::cmp::Ordering::Equal));
    for q in quads {
        let [p0, p1, p2, p3] = q.pts;
        out.push(HudVertex { pos: p0, color: q.color });
        out.push(HudVertex { pos: p1, color: q.color });
        out.push(HudVertex { pos: p2, color: q.color });
        out.push(HudVertex { pos: p0, color: q.color });
        out.push(HudVertex { pos: p2, color: q.color });
        out.push(HudVertex { pos: p3, color: q.color });
    }
}

/// Interactive Vanilla 26.4.1 Smithing Table Screen (Template + Equipment + Material -> Result).
/// Supports Netherite Upgrade + all 18 Vanilla Armor Trim Smithing Templates.
pub fn append_smithing_table_screen(
    bg_out: &mut Vec<HudVertex>,
    top_out: &mut Vec<HudVertex>,
    aspect: f32,
    inv: &PlayerInventory,
    theme: UiTheme,
) -> Vec<UiHitbox> {
    let safe_aspect = aspect.max(0.5);
    let is_java = theme == UiTheme::Java;
    push_rect(bg_out, -1.0, -1.0, 1.0, 1.0, [0.02, 0.03, 0.05, 0.72]);
    let (px0, py0, px1, py1) = (-0.64, -0.56, 0.64, 0.60);
    if is_java {
        push_java_bevel_panel(bg_out, px0, py0, px1, py1, safe_aspect);
    } else {
        push_rect(bg_out, px0, py0, px1, py1, [0.10, 0.12, 0.16, 0.96]);
    }
    let title_col = if is_java { [0.25, 0.25, 0.25, 1.0] } else { [0.95, 0.98, 1.0, 1.0] };
    let sub_col = if is_java { [0.35, 0.35, 0.35, 1.0] } else { [0.76, 0.80, 0.88, 1.0] };
    draw_text_centered(top_out, "UPGRADE GEAR (SMITHING TABLE)", 0.0, py1 - 0.065, 0.0068, safe_aspect, title_col);
    draw_text_centered(
        top_out,
        "TEMPLATE  +  EQUIPMENT  +  MATERIAL  ->  RESULT",
        0.0,
        py1 - 0.135,
        0.0040,
        safe_aspect,
        sub_col,
    );

    // 3 Input Slots + Output Slot in Java Classic recessed slot style
    let slot_w = 0.15 / safe_aspect;
    let slot_h = 0.15;
    let slot_y0 = 0.12;
    let slot_y1 = slot_y0 + slot_h;
    let slot_xs = [-0.42, -0.22, -0.02, 0.32];
    let slot_labels = ["TMPL", "GEAR", "MAT", "OUT"];
    for (idx, &sx) in slot_xs.iter().enumerate() {
        let sx0 = sx - slot_w * 0.5;
        let sx1 = sx + slot_w * 0.5;
        if is_java {
            push_rect(bg_out, sx0 - 0.006, slot_y0 - 0.006, sx1 + 0.006, slot_y1 + 0.006, [0.216, 0.216, 0.216, 1.0]);
            push_rect(bg_out, sx0, slot_y0, sx1, slot_y1, [0.545, 0.545, 0.545, 1.0]);
        } else {
            push_rect(bg_out, sx0, slot_y0, sx1, slot_y1, [0.16, 0.18, 0.24, 0.96]);
        }
        draw_text_centered(top_out, slot_labels[idx], sx, slot_y0 - 0.038, 0.0038, safe_aspect, sub_col);
    }
    draw_text_centered(top_out, "=>", 0.15, slot_y0 + slot_h * 0.45, 0.0065, safe_aspect, title_col);

    // Compact summary of Vanilla 26.4.1 Smithing Templates (1 Netherite + 18 Armor Trims)
    let netherite_ingots = inv.count_item("netherite_ingot");
    draw_text_centered(
        top_out,
        &format!("19 VANILLA TEMPLATES SUPPORTED (NETHERITE INGOTS: {netherite_ingots})"),
        0.0,
        -0.12,
        0.0038,
        safe_aspect,
        if is_java { [0.32, 0.24, 0.10, 1.0] } else { [0.95, 0.80, 0.45, 1.0] },
    );
    draw_text_centered(
        top_out,
        "NETHERITE UPGRADE + 18 TRIMS: SENTRY DUNE COAST WILD TIDE WARD",
        0.0,
        -0.21,
        0.0034,
        safe_aspect,
        sub_col,
    );
    draw_text_centered(
        top_out,
        "SILENCE VEX RIB SNOUT EYE SPIRE WAYFINDER RAISER SHAPER HOST BOLT FLOW",
        0.0,
        -0.28,
        0.0034,
        safe_aspect,
        sub_col,
    );

    let mut hitboxes = Vec::new();
    push_button(
        bg_out,
        top_out,
        &mut hitboxes,
        -0.22,
        py0 + 0.05,
        0.22,
        py0 + 0.16,
        "CLOSE",
        false,
        safe_aspect,
        UiAction::ResumeGame,
    );
    hitboxes
}
