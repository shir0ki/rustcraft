//! 2D HUD vertex layouts (`HudVertex`, `HudTexVertex`) and hotbar icon descriptors.

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct HudVertex {
    pub pos: [f32; 2],
    pub color: [f32; 4],
    /// Normalized UV in `[0.0, 1.0]` for 1024x1024 GPU Glyph Atlas quads, or `[-1.0, -1.0]` for solid rects.
    pub uv: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct HudTexVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub tile_idx: u32,
    pub _pad: u32,
    pub tint: [f32; 4],
}

#[derive(Copy, Clone)]
pub struct HotbarIcon {
    pub tile_idx: u32,
    pub tint: [f32; 3],
    pub count: u8,
    pub occupied: bool,
    pub enchanted: bool,
    pub durability: Option<f32>,
    pub pop_scale: f32,
    pub block_faces: Option<rc_inventory::BlockIconFaces>,
    /// W65: Optional second texture layer (`tile_idx`, `tint`) for potions, tipped arrows, leather armor, firework stars.
    pub overlay_tile: Option<(u32, [f32; 3])>,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct OffhandRenderInfo {
    pub occupied: bool,
    pub tile_idx: u32,
    pub tint: [f32; 3],
    pub is_tool: bool,
    pub is_shield: bool,
    pub shield_pattern_sig: Option<u64>,
    pub enchanted: bool,
}
