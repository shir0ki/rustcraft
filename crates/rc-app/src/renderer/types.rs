//! GPU vertex/uniform POD structs, public render snapshots, and mega-buffer batching.

use super::atlas_gpu::EnvGpuTextures;
use super::gpu_arena::{DynamicIndirectBuffer, GpuArena, IndirectPageSpan, SlabAllocation};
use bytemuck::{Pod, Zeroable};
use rc_world::SectionPos;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct PostUniform {
    pub(super) params: [f32; 4],
    pub(super) texel_size: [f32; 4],
    pub(super) effect_params: [f32; 4],
    pub(super) portal_fade: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct TemporalUniform {
    pub(super) inv_view_proj: [[f32; 4]; 4],
    pub(super) prev_view_proj: [[f32; 4]; 4],
    pub(super) params: [f32; 4],
    pub(super) jitter_dims: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct GtaoUniform {
    pub(super) inv_view_proj: [[f32; 4]; 4],
    pub(super) camera_pos: [f32; 4],
    pub(super) params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct BloomUniform {
    pub(super) params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct VolumetricUniform {
    pub(super) inv_view_proj: [[f32; 4]; 4],
    pub(super) light_view_proj: [[f32; 4]; 4],
    pub(super) light_view_proj_far: [[f32; 4]; 4],
    pub(super) camera_pos: [f32; 4],
    pub(super) sun_dir_rain: [f32; 4],
    pub(super) params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct GpuGlobals {
    pub(super) view_proj: [[f32; 4]; 4],
    pub(super) inv_view_proj: [[f32; 4]; 4],
    pub(super) light_view_proj: [[f32; 4]; 4],
    pub(super) light_view_proj_far: [[f32; 4]; 4],
    pub(super) camera_pos: [f32; 4],
    pub(super) sun_dir_time: [f32; 4],
    pub(super) render_meta: [u32; 4],
    pub(super) shader_params: [f32; 4],
    pub(super) weather_params: [f32; 4],
    pub(super) break_block: [f32; 4],
    pub(super) biome_sky_color: [f32; 4],
    pub(super) biome_fog_color: [f32; 4],
    pub(super) biome_water_fog_color: [f32; 4], // rgb = linear underwater fog, w = visibility distance (blocks)
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct GpuPackedVertex {
    pub(super) word0: u32,
    pub(super) word1: u32,
    pub(super) word2: u32,
    pub(super) word3: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct GpuSectionInstance {
    pub(super) offset_has_tint: [f32; 4], // xyz = section world origin, w = 1.0 if real server biome tint
    pub(super) grass_tint: [f32; 4],      // rgb = linear grass tint
    pub(super) foliage_tint: [f32; 4],    // rgb = linear foliage tint
    pub(super) water_tint: [f32; 4],      // rgb = linear water tint
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct DrawIndexedIndirect {
    pub(super) index_count: u32,
    pub(super) instance_count: u32,
    pub(super) first_index: u32,
    pub(super) base_vertex: i32,
    pub(super) first_instance: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct LineVertex {
    pub(super) pos: [f32; 3],
    pub(super) color: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(crate) struct EntityVertex {
    pub(crate) pos: [f32; 3],
    pub(crate) normal: [f32; 3],
    pub(crate) color: [f32; 3],
    pub(crate) uv: [f32; 2],
    pub(crate) tex_mode: u32,
    pub(crate) tex_id: u32,
}

impl EntityVertex {
    /// Pack `(sky_light 0..15, block_light 0..15, hurt_flash 0..1)` into `tex_mode` high bits:
    /// - bits 0..3: `base_mode`
    /// - bit 4 (`0x10`): `enchanted`
    /// - bit 5 (`0x20`): `emissive_overlay`
    /// - bit 6 (`0x40`): `has_custom_light`
    /// - bits 8..11: `sky_light` (0..=15)
    /// - bits 12..15: `block_light` (0..=15)
    /// - bits 16..23: `hurt_flash_u8` (0..=255)
    #[inline]
    pub(crate) fn apply_light_and_hurt(&mut self, sky_light: u8, block_light: u8, hurt_flash: f32) {
        let sky = (sky_light.min(15) as u32) << 8;
        let blk = (block_light.min(15) as u32) << 12;
        let hurt = ((hurt_flash.clamp(0.0, 1.0) * 255.0).round() as u32) << 16;
        self.tex_mode = (self.tex_mode & 0x3F) | 0x40 | sky | blk | hurt;
    }
}

#[derive(Copy, Clone, Debug)]
pub struct EntityRenderInfo {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub walk_phase: f32,
    pub limb_swing_amount: f32,
    pub entity_type: i32,
    pub hurt_flash: f32,
    pub death_progress: f32,
    pub swell: f32,
    pub metadata_flags: u8,
    pub equipment: [i32; 6],
    pub sky_light: u8,
    pub block_light: u8,
    pub ground_y: Option<f32>,
    pub shadow_radius: f32,
    /// Deterministic UUID/entity hash for selecting default player skins & mob weapon variants.
    pub skin_seed: u64,
    /// True for baby humanoid mobs (0.75x head + 0.5x body/limbs).
    pub is_baby: bool,
    /// Player / entity 16-byte Mojang UUID (all-zero when unavailable).
    pub uuid: [u8; 16],
    /// Custom Mojang skin slim model flag (`Some(true)` = 3px Alex arms, `Some(false)` = 4px Steve arms).
    pub custom_skin_slim: Option<bool>,
    /// True when the player has a loaded or equipped Mojang cape.
    pub has_cape: bool,
    /// Horizontal movement speed (blocks/s) driving cape billow.
    pub speed_xz: f32,
    /// Vertical velocity (blocks/s) driving cape upward lift during falls.
    pub vel_y: f32,
    /// Item frame 8-way rotation (`0..=7`, angle = `rotation * 45°`).
    pub frame_rotation: u8,
    /// Resolved atlas tile index for mounted item inside an item frame (`0` = empty).
    pub frame_item_tile: u32,
    /// True when the mounted item inside an item frame is a filled map (renders full 16×16 borderless wall tile).
    pub frame_item_is_map: bool,
    /// True when the mounted item inside an item frame is a 3D block.
    pub frame_item_is_block: bool,
    /// True when the mounted item inside an item frame carries an enchantment glint.
    pub frame_item_enchanted: bool,
    /// RGB tint for mounted item inside an item frame.
    pub frame_item_tint: [f32; 3],
    /// Optional painting variant registry ID for `minecraft:painting` (96).
    pub painting_variant: Option<i32>,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct OffhandRenderInfo {
    pub occupied: bool,
    pub tile_idx: u32,
    pub tint: [f32; 3],
    pub is_tool: bool,
    pub is_shield: bool,
    pub enchanted: bool,
}

/// W52: Loaded projectile displayed inside a charged crossbow.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Default)]
pub enum CrossbowProjectile {
    #[default]
    None,
    Arrow,
    Firework,
}

/// W52: Active ranged weapon charge/load animation state for first- & third-person hands.
#[derive(Copy, Clone, Debug, Default)]
pub enum RangedWeaponState {
    #[default]
    None,
    Bow {
        charge: f32,
        pull_time: f32,
    },
    Crossbow {
        pulling: f32,
        charged: CrossbowProjectile,
    },
    Trident {
        charge: f32,
        riptide_spin: f32,
    },
}

/// W53: First-person interactive use pose for eating/drinking, archaeology brush, and goat horn.
#[derive(Copy, Clone, Debug, Default)]
pub enum HandUsePose {
    #[default]
    None,
    EatDrink {
        time: f32,
        is_drink: bool,
    },
    Brush {
        time: f32,
    },
    GoatHorn {
        time: f32,
    },
}

/// W54: Lightweight marker copied onto the first-person held map surface.
#[derive(Copy, Clone, Debug, Default)]
pub struct MapMarkerInfo {
    pub icon_type: i32,
    pub x: f32,
    pub z: f32,
    pub rot_rad: f32,
}

/// W54: Live map state rendered on single-hand or two-handed parchment map board.
#[derive(Copy, Clone, Debug, Default)]
pub struct ActiveMapRenderInfo {
    pub map_id: i32,
    pub player_yaw: f32,
    pub markers: [MapMarkerInfo; 8],
    pub marker_count: usize,
}

#[derive(Copy, Clone, Debug)]
pub struct HeldItemRenderInfo {
    #[allow(dead_code)]
    pub color: [f32; 3],
    pub tile_idx: u32,
    pub tint: [f32; 3],
    pub is_tool: bool,
    pub display_kind: rc_mesh::item_model::ItemDisplayKind,
    pub block_state: Option<rc_world::BlockStateId>,
    pub enchanted: bool,
    pub occupied: bool,
    pub swing_progress: f32,
    pub bob_phase: f32,
    pub equip_progress: f32,
    pub main_hand_left: bool,
    pub player_skin_uuid: [u8; 16],
    pub player_skin_seed: u64,
    pub player_skin_slim: Option<bool>,
    pub ranged_state: RangedWeaponState,
    pub weapon_time: f32,
    pub is_shield: bool,
    pub shield_block_blend: f32,
    pub hand_use_pose: HandUsePose,
    pub active_map: Option<ActiveMapRenderInfo>,
    pub fishing_bobber_pos: Option<[f32; 3]>,
    pub offhand: OffhandRenderInfo,
    /// F19: Multi-layer composite `(tile_idx, tint_rgb)` slots for first-person held item rendering.
    pub composite_layers: [Option<(u32, [f32; 3])>; 3],
}

pub struct UiOverlayData<'a> {
    pub screen: crate::ui::ScreenState,
    pub in_world_session: bool,
    pub chat_messages: &'a [crate::ui::hud::ChatLineView],
    pub chat_open: bool,
    pub chat_input: &'a str,
    pub debug_lines: &'a [String],
    pub inventory: &'a crate::inventory::PlayerInventory,
    pub held_label_alpha: f32,
    pub damage_flash: f32,
    pub underwater: bool,
    pub camera_sky_exposure: f32,
    pub shader_params: crate::shaders::ShaderFrameParams,
    pub shader_name: &'a str,
    pub shader_packs: &'a [(String, String, bool)],
    pub active_shader_meta: &'a rc_data::shader_pack_meta::ShaderPackMeta,
    pub active_shader_values: &'a rc_data::shader_pack_meta::ShaderOptionValues,
    pub shader_options_page: usize,
    pub upscaler_label: &'a str,
    pub weather_kind: crate::weather::WeatherKind,
    pub rain_strength: f32,
    pub thunder_flash: f32,
    pub moon_phase: u32,
    pub break_progress: f32,
    pub break_block: Option<[i32; 3]>,
    pub biome_sky_color: [f32; 4],
    pub biome_fog_color: [f32; 4],
    pub biome_water_fog_color: [f32; 4],
    pub chest_slots: Option<&'a [Option<crate::inventory::ItemStack>; 27]>,
    pub music_enabled: bool,
    pub current_music_track: Option<&'a str>,
    pub fov_deg: f32,
    pub mouse_sens: f32,
    pub bloom_enabled: bool,
    pub video_settings: &'a crate::settings::VideoSettings,
    pub audio_settings: &'a crate::settings::AudioSettings,
    pub control_settings: &'a crate::settings::ControlSettings,
    pub keybind_scroll: usize,
    pub keybind_listening: Option<usize>,
    pub current_fps: f32,
    pub servers: &'a [crate::settings::ServerEntry],
    pub touch_hud: Option<&'a crate::touch::TouchHudSnapshot>,
    pub ui_theme: crate::ui::theme::UiTheme,
    pub player_xyz: [i32; 3],
    pub dimension_id: u32,
    pub hand_light_level: u8,
    pub hand_light_soul: bool,
    pub mp_hud: &'a crate::ui::multiplayer_hud::MultiplayerHudState,
    pub tab_held: bool,
    pub local_username: &'a str,
    pub server_label: Option<&'a str>,
    pub server_pinger: &'a crate::server_pinger::ServerPinger,
    pub edition_state: &'a crate::edition::EditionState,
    pub nametags: &'a [crate::ui::nametags::NametagEntry],
    pub hide_hud: bool,
    pub offhand_slot: Option<(i32, i32)>,
    pub chat_suggestions: &'a [String],
    pub chat_suggestion_idx: usize,
    pub chat_scroll: usize,
    pub in_lava: bool,
    pub debug_chunk_borders: bool,
    pub debug_hitboxes: bool,
    pub remote_block_cracks: &'a [([i32; 3], u8)],
    pub hitbox_entities: &'a [([f32; 3], f32, f32, f32)],
    pub teams: &'a crate::vanilla_systems::TeamRegistry,
    pub world_border: &'a crate::vanilla_systems::WorldBorderState,
    pub frame_graph: &'a crate::vanilla_systems::FrameTimeGraph,
    pub frame_metrics: &'a crate::debug_overlays::FrameMetricsRing,
    pub blindness_strength: f32,
    pub nausea_strength: f32,
    pub sleeping_fade: f32,
    pub cursor_ndc: (f32, f32),
    pub subtitles: &'a crate::ui::subtitles::SubtitleOverlayState,
    #[cfg(feature = "bedrock-experimental")]
    pub recipe_book: &'a crate::ui::bedrock_recipe_book::BedrockRecipeBookState,
    pub vanilla_modals: &'a crate::ui::vanilla_modals::VanillaModalState,
    pub resource_packs: &'a [crate::assets::ScannedResourcePack],
    pub selected_resource_packs: &'a [String],
    pub active_map_preview: Option<(i32, Vec<[f32; 4]>)>,
    #[cfg(feature = "bedrock-experimental")]
    pub bedrock_native: &'a crate::ui::bedrock_native::BedrockNativeUiState,
    pub fp_arm: &'a crate::vanilla_models::FirstPersonArmState,
    pub totem_anim: &'a crate::vanilla_atmosphere::TotemPopAnim,
    pub totem_tile_idx: Option<u32>,
    pub player_sneaking: bool,
    pub player_gliding: bool,
    pub screen_filters: &'a crate::vanilla_polish::ScreenFilterState,
    #[cfg(feature = "offline-sandbox")]
    pub local_worlds: &'a [crate::local_server::LocalWorldSummary],
    #[cfg(feature = "offline-sandbox")]
    pub selected_world_idx: usize,
    #[cfg(feature = "offline-sandbox")]
    pub pending_delete_world: Option<&'a str>,
    #[cfg(feature = "offline-sandbox")]
    pub create_world_draft: &'a crate::local_server::LocalWorldConfig,
    #[cfg(feature = "offline-sandbox")]
    pub create_world_seed_focused: bool,
    pub connecting_world_name: &'a str,
    pub connecting_status: &'a str,
    pub language_search: &'a str,
    pub language_scroll: usize,
    pub world_search: &'a str,
    pub world_scroll: usize,
    pub selected_server_idx: usize,
    pub server_form_name: &'a str,
    pub server_form_addr: &'a str,
    pub server_form_addr_focused: bool,
    pub force_unicode_font: bool,
    pub debug_tools: &'a crate::vanilla_polish::DebugToolsState,
    pub ime_preedit: &'a str,
    pub attack_charge: f32,
    pub attack_target_in_range: bool,
    pub gamepad_connected: bool,
    /// 1.18 Singleplayer World Autosave Indicator alpha/timer (>0 renders bottom-right badge)
    pub autosave_indicator_timer: f32,
    pub held_block_quads: Option<&'a [rc_world::PrebakedModelQuad]>,
}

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
    pub block_faces: Option<crate::inventory::BlockIconFaces>,
    /// W65: Optional second texture layer (`tile_idx`, `tint`) for potions, tipped arrows, leather armor, firework stars.
    pub overlay_tile: Option<(u32, [f32; 3])>,
}

pub(super) struct GpuSectionEntry {
    pub(super) opaque: Option<SlabAllocation>,
    pub(super) water: Option<SlabAllocation>,
    /// Lightweight CPU quad centroids + 6-index tuples for incremental back-to-front translucent sorting.
    pub(super) water_quad_centers: Vec<([f32; 3], [u32; 6])>,
    /// 6-face light/visibility connectivity graph for camera-origin BFS occlusion culling.
    pub(super) visibility: rc_mesh::FaceConnectivity,
}

impl GpuSectionEntry {
    pub(super) fn from_mesh(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        arena: &mut GpuArena,
        pos: SectionPos,
        mesh: &rc_mesh::SectionMesh,
        biome_tints: Option<([f32; 3], [f32; 3], [f32; 3])>,
    ) -> Option<Self> {
        let (has_tint, g, f, w) = match biome_tints {
            Some((g, f, w)) => (
                1.0f32,
                [g[0], g[1], g[2], 1.0],
                [f[0], f[1], f[2], 1.0],
                [w[0], w[1], w[2], 1.0],
            ),
            None => (0.0f32, [1.0; 4], [1.0; 4], [1.0; 4]),
        };
        let inst = GpuSectionInstance {
            offset_has_tint: [
                (pos.x * 16) as f32,
                (pos.y * 16) as f32,
                (pos.z * 16) as f32,
                has_tint,
            ],
            grass_tint: g,
            foliage_tint: f,
            water_tint: w,
        };
        let opaque = arena.alloc_submesh(device, queue, &mesh.vertices, &mesh.indices, &inst);
        let water = arena.alloc_submesh(
            device,
            queue,
            &mesh.water_vertices,
            &mesh.water_indices,
            &inst,
        );
        if opaque.is_none() && water.is_none() {
            return None;
        }
        let water_quad_centers = if water.is_some() && mesh.water_indices.len() >= 12 {
            let mut quads = Vec::with_capacity(mesh.water_indices.len() / 6);
            for chunk in mesh.water_indices.chunks_exact(6) {
                let i0 = chunk[0] as usize;
                let i2 = chunk[2] as usize;
                if i0 < mesh.water_vertices.len() && i2 < mesh.water_vertices.len() {
                    let p0 = mesh.water_vertices[i0].position_f32();
                    let p2 = mesh.water_vertices[i2].position_f32();
                    let center = [
                        (p0[0] + p2[0]) * 0.5,
                        (p0[1] + p2[1]) * 0.5,
                        (p0[2] + p2[2]) * 0.5,
                    ];
                    quads.push((
                        center,
                        [chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5]],
                    ));
                }
            }
            quads
        } else {
            Vec::new()
        };
        Some(Self {
            opaque,
            water,
            water_quad_centers,
            visibility: mesh.visibility,
        })
    }

    pub(super) fn free_from_arena(&self, arena: &mut GpuArena) {
        if let Some(a) = self.opaque {
            arena.free_submesh(a);
        }
        if let Some(a) = self.water {
            arena.free_submesh(a);
        }
    }

    /// Re-sort translucent quads back-to-front relative to section-local camera coordinates
    /// and upload only the refreshed slab index slice via `queue.write_buffer`.
    pub(super) fn resort_water_indices(
        &mut self,
        queue: &wgpu::Queue,
        arena: &GpuArena,
        cam_local: [f32; 3],
    ) {
        if self.water_quad_centers.len() <= 1 {
            return;
        }
        let Some(water) = self.water else {
            return;
        };
        let cx = cam_local[0];
        let cy = cam_local[1];
        let cz = cam_local[2];
        self.water_quad_centers.sort_unstable_by(|a, b| {
            let da = (a.0[0] - cx).powi(2) + (a.0[1] - cy).powi(2) + (a.0[2] - cz).powi(2);
            let db = (b.0[0] - cx).powi(2) + (b.0[1] - cy).powi(2) + (b.0[2] - cz).powi(2);
            db.total_cmp(&da)
        });
        let mut sorted = Vec::with_capacity(self.water_quad_centers.len() * 6);
        for &(_, idx) in &self.water_quad_centers {
            sorted.extend_from_slice(&idx);
        }
        arena.update_indices(queue, water, &sorted);
    }

    #[inline]
    pub(super) fn vbo_bytes(&self) -> usize {
        self.opaque.map_or(0, |s| s.vbo_bytes) + self.water.map_or(0, |s| s.vbo_bytes)
    }
}

pub(super) struct WorldGpu {
    pub(super) atlas_tex: wgpu::Texture,
    pub(super) atlas_view: wgpu::TextureView,
    pub(super) atlas_normal_tex: wgpu::Texture,
    pub(super) atlas_normal_view: wgpu::TextureView,
    pub(super) atlas_specular_tex: wgpu::Texture,
    pub(super) atlas_specular_view: wgpu::TextureView,
    pub(super) atlas_width: u32,
    pub(super) atlas_height: u32,
    pub(super) atlas_mip_levels: u32,
    pub(super) entity_atlas_tex: wgpu::Texture,
    pub(super) entity_atlas_view: wgpu::TextureView,
    pub(super) entity_atlas_width: u32,
    pub(super) entity_atlas_height: u32,
    pub(super) gui_icon_tex: wgpu::Texture,
    pub(super) gui_icon_view: wgpu::TextureView,
    pub(super) gui_icon_width: u32,
    pub(super) gui_icon_height: u32,
    pub(super) env_textures: EnvGpuTextures,
    pub(super) entity_atlas_rects:
        std::collections::HashMap<String, crate::assets::EntityAtlasRect>,
    pub(super) particle_defs: std::collections::HashMap<String, Vec<String>>,
    pub(super) dynamic_skin_pool: crate::assets::DynamicSkinPool,
    pub(super) banner_pattern_masks: crate::assets::BannerPatternMaskCache,
    pub(super) animated_tiles: Vec<crate::assets::AnimatedTileStrip>,
    pub(super) last_anim_step: u64,
    pub(super) shadow_array_view: wgpu::TextureView,
    pub(super) shadow_cascade_views: [wgpu::TextureView; 2],
    pub(super) shadow_color_view: wgpu::TextureView,
    pub(super) shadow_sampler: wgpu::Sampler,
    pub(super) shadow_bgl: wgpu::BindGroupLayout,
    pub(super) shadow_layout: wgpu::PipelineLayout,
    pub(super) main_bgl: wgpu::BindGroupLayout,
    pub(super) main_layout: wgpu::PipelineLayout,
    pub(super) post_layout: wgpu::PipelineLayout,
    pub(super) shadow_near_pipeline: wgpu::RenderPipeline,
    pub(super) shadow_far_pipeline: wgpu::RenderPipeline,
    pub(super) shadow_color_pipeline: wgpu::RenderPipeline,
    pub(super) sky_pipeline: wgpu::RenderPipeline,
    pub(super) cloud_pipeline: wgpu::RenderPipeline,
    pub(super) opaque_pipeline: wgpu::RenderPipeline,
    pub(super) water_pipeline: wgpu::RenderPipeline,
    pub(super) line_pipeline: wgpu::RenderPipeline,
    pub(super) entity_pipeline: wgpu::RenderPipeline,
    pub(super) particle_instanced_pipeline: wgpu::RenderPipeline,
    pub(super) particle_quad_vbo: wgpu::Buffer,
    pub(super) particle_quad_ibo: wgpu::Buffer,
    pub(super) entity_translucent_pipeline: wgpu::RenderPipeline,
    pub(super) entity_shadow_pipeline: wgpu::RenderPipeline,
    pub(super) paperdoll_pipeline: wgpu::RenderPipeline,
    pub(super) hud_tex_pipeline: wgpu::RenderPipeline,
    pub(super) hdr_tex: wgpu::Texture,
    pub(super) hdr_view: wgpu::TextureView,
    pub(super) scene_opaque_color_tex: wgpu::Texture,
    pub(super) scene_opaque_color_view: wgpu::TextureView,
    pub(super) scene_opaque_depth_tex: wgpu::Texture,
    pub(super) scene_opaque_depth_view: wgpu::TextureView,
    pub(super) history_views: [wgpu::TextureView; 2],
    pub(super) taa_pipeline: wgpu::RenderPipeline,
    pub(super) taa_bgl: wgpu::BindGroupLayout,
    pub(super) taa_uniform_buf: wgpu::Buffer,
    pub(super) taa_bind_groups: [wgpu::BindGroup; 2],
    pub(super) gtao_raw_view: wgpu::TextureView,
    pub(super) gtao_blur_view: wgpu::TextureView,
    pub(super) gtao_bgl: wgpu::BindGroupLayout,
    pub(super) gtao_blur_bgl: wgpu::BindGroupLayout,
    pub(super) gtao_uniform_buf: wgpu::Buffer,
    pub(super) gtao_bind_group: wgpu::BindGroup,
    pub(super) gtao_blur_bind_group: wgpu::BindGroup,
    pub(super) gtao_pipeline: wgpu::RenderPipeline,
    pub(super) gtao_blur_pipeline: wgpu::RenderPipeline,
    pub(super) bloom_bgl: wgpu::BindGroupLayout,
    pub(super) exposure_bgl: wgpu::BindGroupLayout,
    pub(super) volumetric_bgl: wgpu::BindGroupLayout,
    pub(super) bloom_views: [wgpu::TextureView; 5],
    pub(super) bloom_down_uniforms: [wgpu::Buffer; 5],
    pub(super) bloom_up_uniforms: [wgpu::Buffer; 4],
    pub(super) bloom_down_bgs: [wgpu::BindGroup; 5],
    pub(super) bloom_up_bgs: [wgpu::BindGroup; 4],
    pub(super) bloom_down_pipeline: wgpu::RenderPipeline,
    pub(super) bloom_up_pipeline: wgpu::RenderPipeline,
    pub(super) exposure_views: [wgpu::TextureView; 2],
    pub(super) exposure_uniform_buf: wgpu::Buffer,
    pub(super) exposure_bgs: [wgpu::BindGroup; 2],
    pub(super) exposure_pipeline: wgpu::RenderPipeline,
    pub(super) godray_views: [wgpu::TextureView; 2],
    pub(super) volumetric_uniform_buf: wgpu::Buffer,
    pub(super) volumetric_bgs: [wgpu::BindGroup; 2],
    pub(super) volumetric_pipeline: wgpu::RenderPipeline,
    pub(super) dynamic_mask_view: wgpu::TextureView,
    pub(super) dynamic_mask_pipeline: wgpu::RenderPipeline,
    pub(super) post_pipeline: wgpu::RenderPipeline,
    pub(super) custom_post_passes: Vec<(String, wgpu::RenderPipeline)>,
    pub(super) active_pass_graph: Option<rc_shader_compat::ValidatedPassGraph>,
    pub(super) shader_source_hash: u64,
    pub(super) post_bgl: wgpu::BindGroupLayout,
    pub(super) post_sampler: wgpu::Sampler,
    pub(super) post_uniform_buf: wgpu::Buffer,
    pub(super) post_bind_groups: [wgpu::BindGroup; 2],
    pub(super) post_history_bind_groups: [wgpu::BindGroup; 2],
    /// Dedicated ping-pong intermediate HDR targets for external shader pack Pass 1.75 composites
    /// (isolated from TAA `history_views` to prevent temporal feedback corruption).
    pub(super) custom_post_views: [wgpu::TextureView; 2],
    pub(super) custom_post_bind_groups: [wgpu::BindGroup; 2],
    pub(super) global_uniform_buf: wgpu::Buffer,
    pub(super) paperdoll_uniform_buf: wgpu::Buffer,
    pub(super) shadow_bind_group: wgpu::BindGroup,
    pub(super) main_bind_group: wgpu::BindGroup,
    pub(super) paperdoll_bind_group: wgpu::BindGroup,
    pub(super) sections: std::collections::HashMap<SectionPos, GpuSectionEntry>,
    /// Fixed-page 16 MiB GPU slab arena pooling all section VBO/IBO/Instance allocations.
    pub(super) slab_arena: GpuArena,
    /// Connectivity for buried opaque sections with 0 exposed faces (avoids empty GPU buffers while still occluding).
    pub(super) occluder_only: std::collections::HashMap<SectionPos, rc_mesh::FaceConnectivity>,
    pub(super) atlas_rgba: Vec<u8>,
    pub(super) extruded_item_cache:
        std::cell::RefCell<std::collections::HashMap<u32, Vec<rc_mesh::item_model::ItemMeshQuad>>>,
    pub(super) render_meta: [u32; 4],
    pub(super) destroy_stages: [u32; 10],
}

pub(super) struct DynamicVertexBuffer {
    label: &'static str,
    buf: Option<wgpu::Buffer>,
    capacity_bytes: u64,
}

impl DynamicVertexBuffer {
    pub(super) fn new(label: &'static str) -> Self {
        Self {
            label,
            buf: None,
            capacity_bytes: 0,
        }
    }

    /// Upload `data` into the persistent GPU buffer, growing geometrically only when capacity is exceeded.
    /// Returns the vertex count (`0` if empty).
    pub(super) fn upload<T: bytemuck::Pod>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        data: &[T],
    ) -> u32 {
        if data.is_empty() {
            return 0;
        }
        let raw: &[u8] = bytemuck::cast_slice(data);
        let needed = raw.len() as u64;
        if needed > self.capacity_bytes || self.buf.is_none() {
            let cap = (self.capacity_bytes.saturating_mul(2))
                .max(needed.next_power_of_two())
                .max(4096);
            self.buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.capacity_bytes = cap;
        }
        if let Some(ref b) = self.buf {
            queue.write_buffer(b, 0, raw);
        }
        data.len() as u32
    }

    #[inline]
    pub(super) fn slice_for<T>(&self, count: u32) -> Option<wgpu::BufferSlice<'_>> {
        if count == 0 {
            return None;
        }
        let bytes = (count as u64) * (std::mem::size_of::<T>() as u64);
        self.buf.as_ref().map(|b| b.slice(0..bytes))
    }
}

pub(super) struct FrameScratch {
    pub(super) entity_verts: Vec<EntityVertex>,
    pub(super) entity_translucent_verts: Vec<EntityVertex>,
    pub(super) entity_shadow_verts: Vec<EntityVertex>,
    pub(super) entity_tmp_verts: Vec<EntityVertex>,
    pub(super) hand_verts: Vec<EntityVertex>,
    pub(super) line_verts: Vec<LineVertex>,
    pub(super) dbg_pts: Vec<[f32; 3]>,
    pub(super) hud_bg_verts: Vec<HudVertex>,
    pub(super) hud_tex_verts: Vec<HudTexVertex>,
    pub(super) hud_top_verts: Vec<HudVertex>,
    pub(super) crosshair_verts: Vec<HudVertex>,
    pub(super) doll_verts: Vec<EntityVertex>,
    pub(super) fade_verts: Vec<HudVertex>,
    pub(super) contact_shadows: Vec<([f32; 3], f32, f32)>,
    pub(super) particle_instances: Vec<crate::particles::ParticleInstance>,
    pub(super) visible_opaque_sections: Vec<(f32, SlabAllocation)>,
    pub(super) visible_water_sections: Vec<(f32, SlabAllocation)>,
    pub(super) shadow_near_allocs: Vec<SlabAllocation>,
    pub(super) shadow_far_allocs: Vec<SlabAllocation>,
    pub(super) shadow_color_allocs: Vec<SlabAllocation>,
    pub(super) indirect_cmds: Vec<DrawIndexedIndirect>,
    pub(super) indirect_spans_near: Vec<IndirectPageSpan>,
    pub(super) indirect_spans_far: Vec<IndirectPageSpan>,
    pub(super) indirect_spans_color: Vec<IndirectPageSpan>,
    pub(super) indirect_spans_opaque: Vec<IndirectPageSpan>,
    pub(super) indirect_spans_water: Vec<IndirectPageSpan>,
    pub(super) indirect_buf: DynamicIndirectBuffer,
    pub(super) entity_vb: DynamicVertexBuffer,
    pub(super) particle_vb: DynamicVertexBuffer,
    pub(super) entity_translucent_vb: DynamicVertexBuffer,
    pub(super) entity_shadow_vb: DynamicVertexBuffer,
    pub(super) hand_vb: DynamicVertexBuffer,
    pub(super) line_vb: DynamicVertexBuffer,
    pub(super) hud_vb: DynamicVertexBuffer,
    pub(super) hud_tex_vb: DynamicVertexBuffer,
    pub(super) hud_top_vb: DynamicVertexBuffer,
    pub(super) crosshair_vb: DynamicVertexBuffer,
    pub(super) fade_vb: DynamicVertexBuffer,
    pub(super) doll_vb: DynamicVertexBuffer,
}

impl FrameScratch {
    pub(super) fn new() -> Self {
        Self {
            entity_verts: Vec::with_capacity(2048),
            entity_translucent_verts: Vec::with_capacity(1024),
            entity_shadow_verts: Vec::with_capacity(2048),
            entity_tmp_verts: Vec::with_capacity(512),
            hand_verts: Vec::with_capacity(256),
            line_verts: Vec::with_capacity(256),
            dbg_pts: Vec::with_capacity(256),
            hud_bg_verts: Vec::with_capacity(1024),
            hud_tex_verts: Vec::with_capacity(512),
            hud_top_verts: Vec::with_capacity(1024),
            crosshair_verts: Vec::with_capacity(64),
            doll_verts: Vec::with_capacity(512),
            fade_verts: Vec::with_capacity(128),
            contact_shadows: Vec::with_capacity(64),
            particle_instances: Vec::with_capacity(512),
            visible_opaque_sections: Vec::with_capacity(512),
            visible_water_sections: Vec::with_capacity(256),
            shadow_near_allocs: Vec::with_capacity(512),
            shadow_far_allocs: Vec::with_capacity(512),
            shadow_color_allocs: Vec::with_capacity(256),
            indirect_cmds: Vec::with_capacity(2048),
            indirect_spans_near: Vec::with_capacity(16),
            indirect_spans_far: Vec::with_capacity(16),
            indirect_spans_color: Vec::with_capacity(16),
            indirect_spans_opaque: Vec::with_capacity(16),
            indirect_spans_water: Vec::with_capacity(16),
            indirect_buf: DynamicIndirectBuffer::new("rustcraft-chunk-indirect-cmds"),
            entity_vb: DynamicVertexBuffer::new("voxel-entities-opaque-cutout"),
            particle_vb: DynamicVertexBuffer::new("particles-instanced-vb"),
            entity_translucent_vb: DynamicVertexBuffer::new("voxel-entities-translucent"),
            entity_shadow_vb: DynamicVertexBuffer::new("voxel-entities-shadow"),
            hand_vb: DynamicVertexBuffer::new("first-person-hand"),
            line_vb: DynamicVertexBuffer::new("target-and-entity-lines"),
            hud_vb: DynamicVertexBuffer::new("hud-verts"),
            hud_tex_vb: DynamicVertexBuffer::new("hud-tex-verts"),
            hud_top_vb: DynamicVertexBuffer::new("hud-top-verts"),
            crosshair_vb: DynamicVertexBuffer::new("crosshair-invert-vb"),
            fade_vb: DynamicVertexBuffer::new("splash-fade-verts"),
            doll_vb: DynamicVertexBuffer::new("rustcraft-paperdoll-3d-vb"),
        }
    }

    pub(super) fn begin_frame(&mut self) {
        self.entity_verts.clear();
        self.entity_translucent_verts.clear();
        self.entity_shadow_verts.clear();
        self.entity_tmp_verts.clear();
        self.hand_verts.clear();
        self.line_verts.clear();
        self.dbg_pts.clear();
        self.hud_bg_verts.clear();
        self.hud_tex_verts.clear();
        self.hud_top_verts.clear();
        self.crosshair_verts.clear();
        self.doll_verts.clear();
        self.fade_verts.clear();
        self.contact_shadows.clear();
        self.particle_instances.clear();
        self.visible_opaque_sections.clear();
        self.visible_water_sections.clear();
        self.shadow_near_allocs.clear();
        self.shadow_far_allocs.clear();
        self.shadow_color_allocs.clear();
        self.indirect_cmds.clear();
        self.indirect_spans_near.clear();
        self.indirect_spans_far.clear();
        self.indirect_spans_color.clear();
        self.indirect_spans_opaque.clear();
        self.indirect_spans_water.clear();
        // Periodically cap outlier spikes so transient bursts never stay pinned in RAM.
        if self.entity_verts.capacity() > 262_144 {
            self.entity_verts.shrink_to(32_768);
        }
        if self.hud_top_verts.capacity() > 65_536 {
            self.hud_top_verts.shrink_to(8_192);
        }
    }
}
