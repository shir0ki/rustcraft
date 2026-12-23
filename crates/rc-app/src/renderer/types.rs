//! GPU vertex/uniform POD structs, public render snapshots, and mega-buffer batching.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use rc_world::SectionPos;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct PostUniform {
    pub(super) params: [f32; 4],
    pub(super) texel_size: [f32; 4],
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
pub(super) struct GpuGlobals {
    pub(super) view_proj: [[f32; 4]; 4],
    pub(super) inv_view_proj: [[f32; 4]; 4],
    pub(super) light_view_proj: [[f32; 4]; 4],
    pub(super) camera_pos: [f32; 4],
    pub(super) sun_dir_time: [f32; 4],
    pub(super) render_meta: [u32; 4],
    pub(super) bsl_params: [f32; 4],
    pub(super) weather_params: [f32; 4],
    pub(super) break_block: [f32; 4],
    pub(super) biome_sky_color: [f32; 4],
    pub(super) biome_fog_color: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub(super) struct GpuPackedVertex {
    pub(super) word0: u32,
    pub(super) word1: u32,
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

#[derive(Copy, Clone, Debug)]
pub struct HeldItemRenderInfo {
    #[allow(dead_code)]
    pub color: [f32; 3],
    pub tile_idx: u32,
    pub tint: [f32; 3],
    pub is_tool: bool,
    pub enchanted: bool,
    pub occupied: bool,
    pub swing_progress: f32,
    pub bob_phase: f32,
    pub equip_progress: f32,
    pub main_hand_left: bool,
    pub offhand: OffhandRenderInfo,
}

pub struct UiOverlayData<'a> {
    pub screen: crate::ui::ScreenState,
    pub in_world_session: bool,
    pub chat_messages: &'a [(String, f32)],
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
    pub upscaler_label: &'a str,
    pub weather_kind: crate::weather::WeatherKind,
    pub rain_strength: f32,
    pub thunder_flash: f32,
    pub moon_phase: u32,
    pub break_progress: f32,
    pub break_block: Option<[i32; 3]>,
    pub biome_sky_color: [f32; 4],
    pub biome_fog_color: [f32; 4],
    pub chest_slots: Option<&'a [Option<crate::inventory::ItemStack>; 27]>,
    pub music_enabled: bool,
    pub fov_deg: f32,
    pub mouse_sens: f32,
    pub bloom_enabled: bool,
    pub sodium_video_tab: u8,
    pub sodium_video: &'a crate::settings::SodiumVideoSettings,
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
    pub world_border: &'a crate::vanilla_systems::WorldBorderState,
    pub frame_graph: &'a crate::vanilla_systems::FrameTimeGraph,
    pub blindness_strength: f32,
    pub sleeping_fade: f32,
    pub cursor_ndc: (f32, f32),
    pub subtitles: &'a crate::ui::subtitles::SubtitleOverlayState,
    pub recipe_book: &'a crate::ui::bedrock_recipe_book::BedrockRecipeBookState,
    pub vanilla_modals: &'a crate::ui::vanilla_modals::VanillaModalState,
    pub active_map_preview: Option<(i32, Vec<[f32; 4]>)>,
    pub bedrock_native: &'a crate::ui::bedrock_native::BedrockNativeUiState,
    pub fp_arm: &'a crate::vanilla_models::FirstPersonArmState,
    pub totem_anim: &'a crate::vanilla_atmosphere::TotemPopAnim,
    pub player_sneaking: bool,
    pub player_gliding: bool,
    pub screen_filters: &'a crate::vanilla_polish::ScreenFilterState,
    pub local_worlds: &'a [crate::local_server::LocalWorldSummary],
    pub selected_world_idx: usize,
    pub pending_delete_world: Option<&'a str>,
    pub create_world_draft: &'a crate::local_server::LocalWorldConfig,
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
    pub gamepad_connected: bool,
    /// 1.18 Singleplayer World Autosave Indicator alpha/timer (>0 renders bottom-right badge)
    pub autosave_indicator_timer: f32,
    #[cfg(feature = "optifine")]
    pub optifine_cfg: &'a crate::optifine::OptiFineConfig,
    #[cfg(feature = "optifine")]
    pub optifine_page: crate::optifine::OptiFinePage,
    #[cfg(feature = "optifine")]
    pub optifine_fps: f32,
    #[cfg(feature = "optifine")]
    pub optifine_zooming: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct HudVertex {
    pub pos: [f32; 2],
    pub color: [f32; 4],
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
}

pub(super) struct GpuSubMesh {
    pub(super) vbo: wgpu::Buffer,
    pub(super) ibo: wgpu::Buffer,
    pub(super) index_count: u32,
    pub(super) vbo_bytes: usize,
}

pub(super) struct GpuSectionEntry {
    pub(super) instance_buf: wgpu::Buffer,
    pub(super) opaque: Option<GpuSubMesh>,
    pub(super) water: Option<GpuSubMesh>,
}

impl GpuSectionEntry {
    pub(super) fn from_mesh(
        device: &wgpu::Device,
        pos: SectionPos,
        mesh: &rc_mesh::SectionMesh,
        biome_tints: Option<([f32; 3], [f32; 3], [f32; 3])>,
    ) -> Option<Self> {
        let opaque = Self::build_submesh(device, "sec-opaque", &mesh.vertices, &mesh.indices);
        let water = Self::build_submesh(device, "sec-water", &mesh.water_vertices, &mesh.water_indices);
        if opaque.is_none() && water.is_none() {
            return None;
        }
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
            offset_has_tint: [(pos.x * 16) as f32, (pos.y * 16) as f32, (pos.z * 16) as f32, has_tint],
            grass_tint: g,
            foliage_tint: f,
            water_tint: w,
        };
        let instance_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sec-instance"),
            contents: bytemuck::bytes_of(&inst),
            usage: wgpu::BufferUsages::VERTEX,
        });
        Some(Self {
            instance_buf,
            opaque,
            water,
        })
    }

    fn build_submesh(
        device: &wgpu::Device,
        label: &str,
        verts: &[rc_mesh::PackedVertex],
        indices: &[u32],
    ) -> Option<GpuSubMesh> {
        if verts.is_empty() || indices.is_empty() {
            return None;
        }
        let gpu_verts: Vec<GpuPackedVertex> = verts
            .iter()
            .map(|v| GpuPackedVertex {
                word0: v.word0,
                word1: v.word1,
            })
            .collect();
        let vbo_bytes = gpu_verts.len() * std::mem::size_of::<GpuPackedVertex>();
        let vbo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(&gpu_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sec-ibo"),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        Some(GpuSubMesh {
            vbo,
            ibo,
            index_count: indices.len() as u32,
            vbo_bytes,
        })
    }

    #[inline]
    pub(super) fn vbo_bytes(&self) -> usize {
        self.opaque.as_ref().map_or(0, |s| s.vbo_bytes)
            + self.water.as_ref().map_or(0, |s| s.vbo_bytes)
    }
}

#[allow(dead_code)]
pub(super) struct MegaBatch {
    pub(super) vbo: wgpu::Buffer,
    pub(super) ibo: wgpu::Buffer,
    pub(super) instance_buf: wgpu::Buffer,
    pub(super) indirect_buf: wgpu::Buffer,
    pub(super) draws: Vec<DrawIndexedIndirect>,
    pub(super) section_positions: Vec<SectionPos>,
    pub(super) vbo_bytes: usize,
}

#[allow(dead_code)]
impl MegaBatch {
    pub(super) fn from_parts(
        device: &wgpu::Device,
        label: &str,
        verts: Vec<GpuPackedVertex>,
        indices: Vec<u32>,
        instances: Vec<GpuSectionInstance>,
        draws: Vec<DrawIndexedIndirect>,
        section_positions: Vec<SectionPos>,
    ) -> Option<Self> {
        if draws.is_empty() || verts.is_empty() || indices.is_empty() {
            return None;
        }
        let vbo_bytes = verts.len() * std::mem::size_of::<GpuPackedVertex>();
        let vbo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-mega-ibo"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let instance_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-section-instances"),
            contents: bytemuck::cast_slice(&instances),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indirect_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-indirect-draws"),
            contents: bytemuck::cast_slice(&draws),
            usage: wgpu::BufferUsages::INDIRECT,
        });
        Some(Self {
            vbo,
            ibo,
            instance_buf,
            indirect_buf,
            draws,
            section_positions,
            vbo_bytes,
        })
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, use_indirect: bool) {
        pass.set_vertex_buffer(0, self.vbo.slice(..));
        pass.set_vertex_buffer(1, self.instance_buf.slice(..));
        pass.set_index_buffer(self.ibo.slice(..), wgpu::IndexFormat::Uint32);
        if use_indirect {
            pass.multi_draw_indexed_indirect(&self.indirect_buf, 0, self.draws.len() as u32);
        } else {
            for d in &self.draws {
                pass.draw_indexed(
                    d.first_index..d.first_index + d.index_count,
                    d.base_vertex,
                    d.first_instance..d.first_instance + d.instance_count,
                );
            }
        }
    }

    /// Frustum-culled per-section rendering returning `(visible_sections, total_sections)`.
    pub(super) fn draw_culled_front_to_back(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frustum: &crate::frustum::Frustum,
        cam_pos: Vec3,
    ) -> (usize, usize) {
        pass.set_vertex_buffer(0, self.vbo.slice(..));
        pass.set_vertex_buffer(1, self.instance_buf.slice(..));
        pass.set_index_buffer(self.ibo.slice(..), wgpu::IndexFormat::Uint32);
        let mut ordered: Vec<(f32, &DrawIndexedIndirect)> = Vec::with_capacity(self.draws.len());
        for (d, &spos) in self.draws.iter().zip(self.section_positions.iter()) {
            if frustum.intersects_section(spos) {
                let center = Vec3::new(
                    spos.x as f32 * 16.0 + 8.0,
                    spos.y as f32 * 16.0 + 8.0,
                    spos.z as f32 * 16.0 + 8.0,
                );
                ordered.push((center.distance_squared(cam_pos), d));
            }
        }
        ordered.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let visible = ordered.len();
        for (_, d) in ordered {
            pass.draw_indexed(
                d.first_index..d.first_index + d.index_count,
                d.base_vertex,
                d.first_instance..d.first_instance + d.instance_count,
            );
        }
        (visible, self.draws.len())
    }

    #[allow(dead_code)]
    pub(super) fn draw_culled(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frustum: &crate::frustum::Frustum,
    ) -> (usize, usize) {
        pass.set_vertex_buffer(0, self.vbo.slice(..));
        pass.set_vertex_buffer(1, self.instance_buf.slice(..));
        pass.set_index_buffer(self.ibo.slice(..), wgpu::IndexFormat::Uint32);
        let mut visible = 0usize;
        for (d, &spos) in self.draws.iter().zip(self.section_positions.iter()) {
            if frustum.intersects_section(spos) {
                visible += 1;
                pass.draw_indexed(
                    d.first_index..d.first_index + d.index_count,
                    d.base_vertex,
                    d.first_instance..d.first_instance + d.instance_count,
                );
            }
        }
        (visible, self.draws.len())
    }

    /// Sort visible translucent sections back-to-front by squared distance to `cam_pos`.
    pub(super) fn draw_culled_back_to_front(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frustum: &crate::frustum::Frustum,
        cam_pos: Vec3,
    ) -> (usize, usize) {
        pass.set_vertex_buffer(0, self.vbo.slice(..));
        pass.set_vertex_buffer(1, self.instance_buf.slice(..));
        pass.set_index_buffer(self.ibo.slice(..), wgpu::IndexFormat::Uint32);
        let mut ordered: Vec<(f32, &DrawIndexedIndirect)> = Vec::new();
        for (d, &spos) in self.draws.iter().zip(self.section_positions.iter()) {
            if frustum.intersects_section(spos) {
                let center = Vec3::new(
                    spos.x as f32 * 16.0 + 8.0,
                    spos.y as f32 * 16.0 + 8.0,
                    spos.z as f32 * 16.0 + 8.0,
                );
                ordered.push((center.distance_squared(cam_pos), d));
            }
        }
        ordered.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, d) in &ordered {
            pass.draw_indexed(
                d.first_index..d.first_index + d.index_count,
                d.base_vertex,
                d.first_instance..d.first_instance + d.instance_count,
            );
        }
        (ordered.len(), self.draws.len())
    }
}
