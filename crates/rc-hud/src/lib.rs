//! Pure-CPU 2D HUD geometry, glyph/Unicode font rasterizer, Vanilla GUI sprites,
//! viewport scaling, and HUD overlay widgets (subtitles, nametags, scoreboard, atmosphere, systems).
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod font;
pub mod hud_geom;
pub mod nametags;
pub mod scoreboard;
pub mod subtitles;
pub mod unicode_font;
pub mod vanilla_atmosphere;
pub mod vanilla_models;
pub mod vanilla_systems;
pub mod vanilla_ui_sprites;
pub mod vertices;
pub mod viewport;

pub use hud_geom::{
    push_entity_atlas_subrect, push_inventory_item_icon, push_inventory_stack_icon,
    push_isometric_block_icon, push_official_button_9slice, push_tex_rect, push_tex_rect_uv,
    push_tiled_gui_sprite, push_tiled_gui_sprite_clipped_x, push_tiled_gui_sprite_clipped_y,
    push_tiled_gui_sprite_clipped_y_top_down,
};
pub use vertices::{HotbarIcon, HudTexVertex, HudVertex, OffhandRenderInfo};
pub use viewport::{
    ButtonStyle, GuiViewport, UiTheme, active_gui_viewport, is_high_contrast,
    set_active_gui_viewport, set_high_contrast, vanilla_gui_px,
};
