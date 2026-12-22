use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use rc_mesh::{PackedVertex, SectionMesh};
use rc_world::SectionPos;
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::assets::{ATLAS_COLS, VanillaAtlas};
use crate::camera::Camera;

const SHADOW_MAP_SIZE: u32 = 2048;
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct PostUniform {
    params: [f32; 4],
    texel_size: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct TemporalUniform {
    inv_view_proj: [[f32; 4]; 4],
    prev_view_proj: [[f32; 4]; 4],
    params: [f32; 4],
    jitter_dims: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct GpuGlobals {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    sun_dir_time: [f32; 4],
    core_tiles_a: [u32; 4],
    core_tiles_b: [u32; 4],
    core_tiles_c: [u32; 4],
    core_tiles_d: [u32; 4],
    core_tiles_e: [u32; 4],
    core_tiles_f: [u32; 4],
    core_tiles_g: [u32; 4],
    core_tiles_h: [u32; 4],
    bsl_params: [f32; 4],
    weather_params: [f32; 4],
    break_block: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct GpuPackedVertex {
    word0: u32,
    word1: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct GpuSectionInstance {
    offset: [f32; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct DrawIndexedIndirect {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct LineVertex {
    pos: [f32; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct EntityVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
    uv: [f32; 2],
    tex_mode: u32,
    tex_id: u32,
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
    pub offhand: OffhandRenderInfo,
}

pub struct UiOverlayData<'a> {
    pub screen: crate::ui::ScreenState,
    pub chat_messages: &'a [(String, f32)],
    pub chat_open: bool,
    pub chat_input: &'a str,
    pub debug_lines: &'a [String],
    pub inventory: &'a crate::inventory::PlayerInventory,
    pub held_label_alpha: f32,
    pub damage_flash: f32,
    pub underwater: bool,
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
    pub chest_slots: Option<&'a [Option<crate::inventory::ItemStack>; 27]>,
    pub music_enabled: bool,
    pub fov_deg: f32,
    pub mouse_sens: f32,
    pub bloom_enabled: bool,
    pub servers: &'a [crate::settings::ServerEntry],
    pub touch_hud: Option<&'a crate::touch::TouchHudSnapshot>,
    pub ui_theme: crate::ui::theme::UiTheme,
    pub player_xyz: [i32; 3],
    pub dimension_id: u32,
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
    pub debug_tools: &'a crate::vanilla_polish::DebugToolsState,
    pub ime_preedit: &'a str,
    pub attack_charge: f32,
    pub gamepad_connected: bool,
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
}

struct MegaBatch {
    vbo: wgpu::Buffer,
    ibo: wgpu::Buffer,
    instance_buf: wgpu::Buffer,
    indirect_buf: wgpu::Buffer,
    draws: Vec<DrawIndexedIndirect>,
    section_positions: Vec<SectionPos>,
    vbo_bytes: usize,
}

impl MegaBatch {
    fn from_parts(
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

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, use_indirect: bool) {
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
    fn draw_culled(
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
    fn draw_culled_back_to_front(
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

struct WorldGpu {
    atlas_tex: wgpu::Texture,
    atlas_width: u32,
    atlas_height: u32,
    #[allow(dead_code)]
    atlas_layers: u32,
    animated_tiles: Vec<crate::assets::AnimatedTileStrip>,
    last_anim_step: u64,
    shadow_view: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
    shadow_layout: wgpu::PipelineLayout,
    main_bgl: wgpu::BindGroupLayout,
    main_layout: wgpu::PipelineLayout,
    post_layout: wgpu::PipelineLayout,
    shadow_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    opaque_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    entity_pipeline: wgpu::RenderPipeline,
    hud_tex_pipeline: wgpu::RenderPipeline,
    hdr_view: wgpu::TextureView,
    history_views: [wgpu::TextureView; 2],
    taa_pipeline: wgpu::RenderPipeline,
    taa_bgl: wgpu::BindGroupLayout,
    taa_uniform_buf: wgpu::Buffer,
    taa_bind_groups: [wgpu::BindGroup; 2],
    post_pipeline: wgpu::RenderPipeline,
    post_bgl: wgpu::BindGroupLayout,
    post_sampler: wgpu::Sampler,
    post_uniform_buf: wgpu::Buffer,
    post_bind_group: wgpu::BindGroup,
    post_history_bind_groups: [wgpu::BindGroup; 2],
    global_uniform_buf: wgpu::Buffer,
    shadow_bind_group: wgpu::BindGroup,
    main_bind_group: wgpu::BindGroup,
    opaque_batch: Option<MegaBatch>,
    water_batch: Option<MegaBatch>,
    core_tiles_a: [u32; 4],
    core_tiles_b: [u32; 4],
    core_tiles_c: [u32; 4],
    core_tiles_d: [u32; 4],
    core_tiles_e: [u32; 4],
    core_tiles_f: [u32; 4],
    core_tiles_g: [u32; 4],
    core_tiles_h: [u32; 4],
}

pub struct GpuRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    upscaler: crate::upscaler::UpscalerMode,
    render_width: u32,
    render_height: u32,
    depth_view: wgpu::TextureView,
    hand_depth_view: wgpu::TextureView,
    frame_index: u64,
    prev_view_proj: Mat4,
    history_valid: bool,
    history_idx: usize,
    hud_pipeline: wgpu::RenderPipeline,
    crosshair_pipeline: wgpu::RenderPipeline,
    hud_shader: wgpu::ShaderModule,
    world: Option<WorldGpu>,
    supports_multi_draw_indirect: bool,
    pub backend_name: String,
    pub adapter_name: String,
    pub mega_vbo_bytes: usize,
    pub visible_sections: usize,
    pub total_sections: usize,
    section_count: usize,
    surface_supports_copy_src: bool,
    pending_screenshot_dir: Option<std::path::PathBuf>,
    last_screenshot_result: Option<Result<String, String>>,
}

impl GpuRenderer {
    /// Fast startup path: initialize only the surface + lightweight 2D HUD pipeline
    /// so the loading window renders its first frame immediately.
    pub fn new_splash(window: Arc<Window>, backend_override: Option<&str>) -> Self {
        let size = window.inner_size();
        let candidates = crate::platform::preferred_gpu_backends(backend_override);
        let mut chosen: Option<(wgpu::Surface<'static>, wgpu::Adapter)> = None;

        for (label, backends) in candidates {
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
                backends,
                ..Default::default()
            });
            let Ok(surface) = instance.create_surface(window.clone()) else {
                continue;
            };
            if let Some(adapter) = pollster::block_on(instance.request_adapter(
                &wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                },
            )) {
                println!("[gpu]   selected native backend: {label}");
                chosen = Some((surface, adapter));
                break;
            }
        }

        let (surface, adapter) = chosen.unwrap_or_else(|| {
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
            let surface = instance
                .create_surface(window)
                .expect("failed to create wgpu surface");
            let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: true,
            }))
            .expect("no compatible GPU adapter found");
            (surface, adapter)
        });

        let info = adapter.get_info();
        let backend_name = format!("{:?}", info.backend);
        let adapter_name = info.name;
        let supports_multi_draw_indirect = adapter
            .features()
            .contains(wgpu::Features::MULTI_DRAW_INDIRECT);

        let required_features = if supports_multi_draw_indirect {
            wgpu::Features::MULTI_DRAW_INDIRECT
        } else {
            wgpu::Features::empty()
        };

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("rustcraft-device"),
                required_features,
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .expect("failed to create wgpu device");

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .expect("surface reports no supported texture formats");

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
                wgpu::PresentMode::Mailbox
            } else {
                wgpu::PresentMode::AutoVsync
            },
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        let surface_supports_copy_src = config.usage.contains(wgpu::TextureUsages::COPY_SRC);
        surface.configure(&device, &config);

        let depth_view = create_depth_view(&device, config.width, config.height);
        let hand_depth_view = create_depth_view(&device, config.width, config.height);
        let hud_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-hud-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("hud.wgsl").into()),
        });
        let hud_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-hud-layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let hud_pipeline = build_hud_pipeline(&device, &hud_layout, &hud_shader, config.format, wgpu::BlendState::ALPHA_BLENDING);
        // Authentic Vanilla Java crosshair inversion: GL_ONE_MINUS_DST_COLOR / GL_ONE_MINUS_SRC_COLOR
        let crosshair_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::OneMinusDst,
                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let crosshair_pipeline = build_hud_pipeline(&device, &hud_layout, &hud_shader, config.format, crosshair_blend);

        let render_width = config.width;
        let render_height = config.height;
        Self {
            surface,
            device,
            queue,
            config,
            upscaler: crate::upscaler::UpscalerMode::Off,
            render_width,
            render_height,
            depth_view,
            hand_depth_view,
            frame_index: 0,
            prev_view_proj: Mat4::IDENTITY,
            history_valid: false,
            history_idx: 0,
            hud_pipeline,
            crosshair_pipeline,
            hud_shader,
            world: None,
            supports_multi_draw_indirect,
            backend_name,
            adapter_name,
            mega_vbo_bytes: 0,
            visible_sections: 0,
            total_sections: 0,
            section_count: 0,
            surface_supports_copy_src,
            pending_screenshot_dir: None,
            last_screenshot_result: None,
        }
    }

    /// Request a lossless PNG screenshot capture on the next rendered frame (`F2`).
    pub fn request_screenshot(&mut self, dir: std::path::PathBuf) {
        self.pending_screenshot_dir = Some(dir);
    }

    /// Take the outcome of the most recent screenshot capture, if any.
    pub fn take_screenshot_result(&mut self) -> Option<Result<String, String>> {
        self.last_screenshot_result.take()
    }

    /// Hot-reload server Resource Pack ZIP textures directly into the live GPU texture atlas.
    pub fn hot_reload_atlas(&mut self, atlas: &crate::assets::VanillaAtlas) -> bool {
        let Some(world) = self.world.as_mut() else {
            return false;
        };
        if atlas.width != world.atlas_width || atlas.height != world.atlas_height {
            let atlas_tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("rustcraft-vanilla-atlas"),
                size: wgpu::Extent3d {
                    width: atlas.width,
                    height: atlas.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
            world.main_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rustcraft-main-bg"),
                layout: &world.main_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: world.global_uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&world.shadow_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&world.shadow_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&atlas_view),
                    },
                ],
            });
            world.atlas_tex = atlas_tex;
            world.atlas_width = atlas.width;
            world.atlas_height = atlas.height;
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &world.atlas_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * atlas.width),
                rows_per_image: Some(atlas.height),
            },
            wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
        );
        world.animated_tiles = atlas.animated_tiles.clone();
        world.last_anim_step = u64::MAX;
        true
    }

    /// Drive 20 Hz `.mcmeta` animated texture strips (water/lava/fire/portal) into the live GPU atlas.
    fn tick_animated_atlas(&mut self, elapsed_secs: f32) {
        let Some(world) = self.world.as_mut() else {
            return;
        };
        if world.animated_tiles.is_empty() {
            return;
        }
        // Step at 40 Hz (half-tick resolution) so interpolated strips glide smoothly.
        let step = (elapsed_secs.max(0.0) * 40.0) as u64;
        if step == world.last_anim_step {
            return;
        }
        world.last_anim_step = step;
        let tick_20hz = elapsed_secs.max(0.0) * 20.0;
        let tile_sz = crate::assets::TILE_SIZE;
        let mut buf = [0u8; (crate::assets::TILE_SIZE * crate::assets::TILE_SIZE * 4) as usize];
        for strip in &world.animated_tiles {
            let col = strip.tile_index % ATLAS_COLS;
            let row = strip.tile_index / ATLAS_COLS;
            let x = col * tile_sz;
            let y = row * tile_sz;
            if x + tile_sz > world.atlas_width || y + tile_sz > world.atlas_height {
                continue;
            }
            strip.sample_rgba(tick_20hz, &mut buf);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &world.atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &buf,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(tile_sz * 4),
                    rows_per_image: Some(tile_sz),
                },
                wgpu::Extent3d {
                    width: tile_sz,
                    height: tile_sz,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    pub fn is_world_ready(&self) -> bool {
        self.world.is_some()
    }

    /// Upload the vanilla texture atlas, compile the 3D world/shadow/water shaders,
    /// and upload initial section mega-buffers.
    pub fn finish_world_init(
        &mut self,
        atlas: &VanillaAtlas,
        meshes: Vec<(SectionPos, SectionMesh)>,
        shader_pack: &dyn crate::shaders::ShaderPack,
    ) {
        let device = &self.device;
        let queue = &self.queue;
        let format = self.config.format;

        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rustcraft-shadow-map"),
            size: wgpu::Extent3d {
                width: SHADOW_MAP_SIZE,
                height: SHADOW_MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-shadow-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rustcraft-vanilla-atlas"),
            size: wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &atlas_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(atlas.width * 4),
                rows_per_image: Some(atlas.height),
            },
            wgpu::Extent3d {
                width: atlas.width,
                height: atlas.height,
                depth_or_array_layers: 1,
            },
        );
        let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-world-shader"),
            source: wgpu::ShaderSource::Wgsl(shader_pack.world_wgsl()),
        });

        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-shadow-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let main_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-main-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let c = atlas.core;
        let core_tiles_a = [c.stone, c.dirt, c.grass_top, c.grass_side];
        let core_tiles_b = [c.sand, c.oak_log_side, c.oak_log_top, c.oak_leaves];
        let core_tiles_c = [c.water_still, ATLAS_COLS, c.oak_planks, c.cobblestone];
        let core_tiles_d = [c.glass, c.bedrock, c.coal_ore, c.iron_ore];
        let core_tiles_e = [c.gold_ore, c.diamond_ore, c.bricks, c.crafting_table_side];
        let core_tiles_f = [c.crafting_table_top, c.torch, c.furnace_front, c.furnace_side];
        let core_tiles_g = [c.furnace_top, c.chest, c.glowstone, c.tall_grass];
        let core_tiles_h = [c.poppy, 0, 0, 0];

        let init_globals = GpuGlobals {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0; 4],
            sun_dir_time: [0.45, 0.80, 0.35, 0.0],
            core_tiles_a,
            core_tiles_b,
            core_tiles_c,
            core_tiles_d,
            core_tiles_e,
            core_tiles_f,
            core_tiles_g,
            core_tiles_h,
            bsl_params: [1.0, 0.0, 0.0, 1.05],
            weather_params: [0.0; 4],
            break_block: [0.0; 4],
        };
        let global_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-global-uniform"),
            contents: bytemuck::bytes_of(&init_globals),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rustcraft-shadow-bg"),
            layout: &shadow_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: global_uniform_buf.as_entire_binding(),
            }],
        });

        let main_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rustcraft-main-bg"),
            layout: &main_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: global_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
            ],
        });

        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-shadow-layout"),
            bind_group_layouts: &[&shadow_bgl],
            push_constant_ranges: &[],
        });
        let main_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-main-layout"),
            bind_group_layouts: &[&main_bgl],
            push_constant_ranges: &[],
        });

        let shadow_pipeline = build_shadow_pipeline(device, &shadow_layout, &shader);
        let sky_pipeline = build_sky_pipeline(device, &main_layout, &shader, HDR_FORMAT);
        let opaque_pipeline = build_pipeline(
            device,
            &main_layout,
            &shader,
            HDR_FORMAT,
            "rustcraft-opaque-pipeline",
            wgpu::BlendState::REPLACE,
            true,
            Some(wgpu::Face::Back),
        );
        let water_pipeline = build_pipeline(
            device,
            &main_layout,
            &shader,
            HDR_FORMAT,
            "rustcraft-water-pipeline",
            wgpu::BlendState::ALPHA_BLENDING,
            false,
            None,
        );
        let line_pipeline = build_line_pipeline(device, &shadow_layout, &self.hud_shader, HDR_FORMAT);
        let entity_pipeline = build_entity_pipeline(device, &main_layout, &self.hud_shader, HDR_FORMAT);
        let hud_tex_pipeline = build_hud_tex_pipeline(device, &main_layout, &self.hud_shader, format);

        // HDR offscreen color target (sized to internal upscaler resolution) + FSR 1.0 / Bloom post pass
        let hdr_view = create_hdr_view(device, self.render_width, self.render_height);
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-post-shader"),
            source: wgpu::ShaderSource::Wgsl(shader_pack.post_wgsl()),
        });
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-post-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-hdr-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let post_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-post-uniform"),
            contents: bytemuck::bytes_of(&PostUniform {
                params: [1.0, 1.0, 0.0, 0.0],
                texel_size: [
                    1.0 / self.config.width.max(1) as f32,
                    1.0 / self.config.height.max(1) as f32,
                    0.0,
                    0.0,
                ],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let post_bind_group = create_post_bind_group(
            device,
            &post_bgl,
            &post_uniform_buf,
            &hdr_view,
            &post_sampler,
        );
        let history_views = [
            create_hdr_view(device, self.config.width, self.config.height),
            create_hdr_view(device, self.config.width, self.config.height),
        ];
        let post_history_bind_groups = [
            create_post_bind_group(device, &post_bgl, &post_uniform_buf, &history_views[0], &post_sampler),
            create_post_bind_group(device, &post_bgl, &post_uniform_buf, &history_views[1], &post_sampler),
        ];
        let taa_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-taa-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("temporal.wgsl").into()),
        });
        let taa_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-taa-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let taa_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-taa-uniform"),
            contents: bytemuck::bytes_of(&TemporalUniform {
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                prev_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                params: [1.0, 1.0, 0.14, 0.0],
                jitter_dims: [0.0, 0.0, self.render_width as f32, self.render_height as f32],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let taa_bind_groups = [
            create_taa_bind_group(device, &taa_bgl, &taa_uniform_buf, &hdr_view, &history_views[0], &self.depth_view, &post_sampler),
            create_taa_bind_group(device, &taa_bgl, &taa_uniform_buf, &hdr_view, &history_views[1], &self.depth_view, &post_sampler),
        ];
        let taa_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-taa-layout"),
            bind_group_layouts: &[&taa_bgl],
            push_constant_ranges: &[],
        });
        let taa_pipeline = build_taa_pipeline(device, &taa_layout, &taa_shader, HDR_FORMAT);
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-post-layout"),
            bind_group_layouts: &[&post_bgl],
            push_constant_ranges: &[],
        });
        let post_pipeline = build_post_pipeline(device, &post_layout, &post_shader, format);

        self.world = Some(WorldGpu {
            atlas_tex,
            atlas_width: atlas.width,
            atlas_height: atlas.height,
            atlas_layers: 1,
            animated_tiles: atlas.animated_tiles.clone(),
            last_anim_step: u64::MAX,
            shadow_view,
            shadow_sampler,
            shadow_layout,
            main_bgl,
            main_layout,
            post_layout,
            shadow_pipeline,
            sky_pipeline,
            opaque_pipeline,
            water_pipeline,
            line_pipeline,
            entity_pipeline,
            hud_tex_pipeline,
            hdr_view,
            history_views,
            taa_pipeline,
            taa_bgl,
            taa_uniform_buf,
            taa_bind_groups,
            post_pipeline,
            post_bgl,
            post_sampler,
            post_uniform_buf,
            post_bind_group,
            post_history_bind_groups,
            global_uniform_buf,
            shadow_bind_group,
            main_bind_group,
            opaque_batch: None,
            water_batch: None,
            core_tiles_a,
            core_tiles_b,
            core_tiles_c,
            core_tiles_d,
            core_tiles_e,
            core_tiles_f,
            core_tiles_g,
            core_tiles_h,
        });
        self.upload_meshes(meshes);
    }

    /// Hot-reload the 3D world, shadow, sky, water & post-process GPU pipelines
    /// from any built-in or external `ShaderPack` at runtime.
    pub fn apply_shader_pack(&mut self, shader_pack: &dyn crate::shaders::ShaderPack) {
        let Some(world) = self.world.as_mut() else {
            return;
        };
        let world_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-world-shader-reloaded"),
            source: wgpu::ShaderSource::Wgsl(shader_pack.world_wgsl()),
        });
        let post_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-post-shader-reloaded"),
            source: wgpu::ShaderSource::Wgsl(shader_pack.post_wgsl()),
        });
        world.shadow_pipeline = build_shadow_pipeline(&self.device, &world.shadow_layout, &world_shader);
        world.sky_pipeline = build_sky_pipeline(&self.device, &world.main_layout, &world_shader, HDR_FORMAT);
        world.opaque_pipeline = build_pipeline(
            &self.device,
            &world.main_layout,
            &world_shader,
            HDR_FORMAT,
            "rustcraft-opaque-pipeline",
            wgpu::BlendState::REPLACE,
            true,
            Some(wgpu::Face::Back),
        );
        world.water_pipeline = build_pipeline(
            &self.device,
            &world.main_layout,
            &world_shader,
            HDR_FORMAT,
            "rustcraft-water-pipeline",
            wgpu::BlendState::ALPHA_BLENDING,
            false,
            None,
        );
        world.post_pipeline = build_post_pipeline(
            &self.device,
            &world.post_layout,
            &post_shader,
            self.config.format,
        );
    }

    pub fn render_loading(
        &mut self,
        progress: f32,
        stage: &str,
        detail: &str,
        elapsed_secs: f32,
    ) -> Result<(), wgpu::SurfaceError> {
        let verts = crate::ui::hud::build_loading_geometry(
            self.aspect(),
            progress,
            stage,
            detail,
            elapsed_secs,
            1.0,
        );
        let buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("splash-verts"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let output = self.surface.get_current_texture()?;
        let color_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rustcraft-splash-encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-splash-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.065,
                            g: 0.078,
                            b: 0.105,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.hud_pipeline);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..verts.len() as u32, 0..1);
        }
        let screenshot_job = if let Some(dir) = self.pending_screenshot_dir.take() {
            if self.surface_supports_copy_src && self.config.width > 0 && self.config.height > 0 {
                let padded = crate::screenshot::padded_row_bytes(self.config.width);
                let buf_size = (padded as u64) * (self.config.height as u64);
                let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("rustcraft-screenshot-staging"),
                    size: buf_size,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                encoder.copy_texture_to_buffer(
                    output.texture.as_image_copy(),
                    wgpu::TexelCopyBufferInfo {
                        buffer: &staging,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded),
                            rows_per_image: Some(self.config.height),
                        },
                    },
                    wgpu::Extent3d {
                        width: self.config.width,
                        height: self.config.height,
                        depth_or_array_layers: 1,
                    },
                );
                Some((staging, dir))
            } else {
                self.last_screenshot_result = Some(Err("GPU swapchain does not support COPY_SRC".to_owned()));
                None
            }
        } else {
            None
        };

        self.queue.submit(std::iter::once(encoder.finish()));
        if let Some((staging, dir)) = screenshot_job {
            let res = crate::screenshot::save_staging_buffer_png(
                &self.device,
                &staging,
                self.config.width,
                self.config.height,
                self.config.format,
                &dir,
            )
            .map(|(fname, _)| fname);
            self.last_screenshot_result = Some(res);
        }
        output.present();
        Ok(())
    }

    pub fn upload_meshes(&mut self, meshes: Vec<(SectionPos, SectionMesh)>) {
        self.section_count = meshes.len();
        let Some(world) = self.world.as_mut() else {
            return;
        };
        let (mut op_v, mut op_i, mut op_inst, mut op_d, mut op_pos) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut wt_v, mut wt_i, mut wt_inst, mut wt_d, mut wt_pos) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());

        for (pos, mesh) in meshes {
            let offset = [
                (pos.x * 16) as f32,
                (pos.y * 16) as f32,
                (pos.z * 16) as f32,
            ];
            append_batch(pos, offset, mesh.vertices, mesh.indices, &mut op_v, &mut op_i, &mut op_inst, &mut op_d, &mut op_pos);
            append_batch(pos, offset, mesh.water_vertices, mesh.water_indices, &mut wt_v, &mut wt_i, &mut wt_inst, &mut wt_d, &mut wt_pos);
        }

        world.opaque_batch =
            MegaBatch::from_parts(&self.device, "rustcraft-opaque-vbo", op_v, op_i, op_inst, op_d, op_pos);
        world.water_batch =
            MegaBatch::from_parts(&self.device, "rustcraft-water-vbo", wt_v, wt_i, wt_inst, wt_d, wt_pos);
        self.mega_vbo_bytes = world.opaque_batch.as_ref().map_or(0, |b| b.vbo_bytes)
            + world.water_batch.as_ref().map_or(0, |b| b.vbo_bytes);
    }

    pub fn set_upscaler(&mut self, mode: crate::upscaler::UpscalerMode) {
        self.upscaler = mode;
        self.rebuild_internal_targets();
    }

    pub fn internal_resolution(&self) -> (u32, u32) {
        (self.render_width, self.render_height)
    }

    fn rebuild_internal_targets(&mut self) {
        let (rw, rh) = self.upscaler.internal_size(self.config.width, self.config.height);
        self.render_width = rw;
        self.render_height = rh;
        self.depth_view = create_depth_view(&self.device, rw, rh);
        self.hand_depth_view = create_depth_view(&self.device, rw, rh);
        self.history_valid = false;
        if let Some(world) = self.world.as_mut() {
            world.hdr_view = create_hdr_view(&self.device, rw, rh);
            world.history_views = [
                create_hdr_view(&self.device, self.config.width, self.config.height),
                create_hdr_view(&self.device, self.config.width, self.config.height),
            ];
            world.post_bind_group = create_post_bind_group(
                &self.device,
                &world.post_bgl,
                &world.post_uniform_buf,
                &world.hdr_view,
                &world.post_sampler,
            );
            world.post_history_bind_groups = [
                create_post_bind_group(
                    &self.device,
                    &world.post_bgl,
                    &world.post_uniform_buf,
                    &world.history_views[0],
                    &world.post_sampler,
                ),
                create_post_bind_group(
                    &self.device,
                    &world.post_bgl,
                    &world.post_uniform_buf,
                    &world.history_views[1],
                    &world.post_sampler,
                ),
            ];
            world.taa_bind_groups = [
                create_taa_bind_group(
                    &self.device,
                    &world.taa_bgl,
                    &world.taa_uniform_buf,
                    &world.hdr_view,
                    &world.history_views[0],
                    &self.depth_view,
                    &world.post_sampler,
                ),
                create_taa_bind_group(
                    &self.device,
                    &world.taa_bgl,
                    &world.taa_uniform_buf,
                    &world.hdr_view,
                    &world.history_views[1],
                    &self.depth_view,
                    &world.post_sampler,
                ),
            ];
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.rebuild_internal_targets();
    }

    pub fn aspect(&self) -> f32 {
        self.config.width as f32 / self.config.height.max(1) as f32
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        camera: &Camera,
        elapsed_secs: f32,
        sun_angle: f32,
        target_block: Option<([i32; 3], [f32; 6])>,
        entities: &[EntityRenderInfo],
        block_entities: &[crate::block_entities::BlockEntityRenderInfo],
        dropped_items: &[crate::drops::DroppedItemRender],
        arrows: &[crate::projectiles::ArrowRender],
        particles: &[crate::particles::Particle],
        rain_drops: &[Vec3],
        held_item: HeldItemRenderInfo,
        selected_slot: usize,
        hotbar_icons: &[HotbarIcon],
        overlay: &UiOverlayData<'_>,
        fade_overlay_alpha: f32,
        fade_detail: &str,
    ) -> Result<Vec<crate::ui::UiHitbox>, wgpu::SurfaceError> {
        self.tick_animated_atlas(elapsed_secs);
        let Some(world) = self.world.as_ref() else {
            return Ok(Vec::new());
        };
        let aspect = self.aspect();
        let cam: Vec3 = camera.pos;
        let is_temporal = self.upscaler.is_temporal();
        let jitter_ndc = self.upscaler.halton_jitter_ndc(
            self.frame_index,
            self.render_width,
            self.render_height,
        );
        let unjittered_vp = camera.view_proj(aspect);
        let unjittered_inv_vp = unjittered_vp.inverse();
        let view_proj = if is_temporal {
            camera.view_proj_jittered(aspect, jitter_ndc)
        } else {
            unjittered_vp
        };
        let inv_view_proj = view_proj.inverse();

        // Full 360-degree day/night orbit centered over the island.
        let sun_dir = Vec3::new(sun_angle.cos() * 0.92, sun_angle.sin(), 0.38).normalize();
        let center = Vec3::new(8.0, 12.0, 8.0);
        let light_view = Mat4::look_at_rh(center + sun_dir * 130.0, center, Vec3::Y);
        let light_proj = Mat4::orthographic_rh(-105.0, 105.0, -105.0, 105.0, 10.0, 280.0);
        let light_view_proj = light_proj * light_view;

        let globals = GpuGlobals {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            camera_pos: [cam.x, cam.y, cam.z, 1.0],
            sun_dir_time: [sun_dir.x, sun_dir.y, sun_dir.z, elapsed_secs],
            core_tiles_a: world.core_tiles_a,
            core_tiles_b: world.core_tiles_b,
            core_tiles_c: world.core_tiles_c,
            core_tiles_d: world.core_tiles_d,
            core_tiles_e: world.core_tiles_e,
            core_tiles_f: world.core_tiles_f,
            core_tiles_g: world.core_tiles_g,
            core_tiles_h: [world.core_tiles_h[0], overlay.dimension_id, world.core_tiles_h[2], world.core_tiles_h[3]],
            bsl_params: overlay.shader_params.world_params,
            weather_params: [
                overlay.rain_strength,
                overlay.thunder_flash,
                overlay.break_progress,
                (overlay.moon_phase % 8) as f32,
            ],
            break_block: match overlay.break_block {
                Some([bx, by, bz]) if overlay.break_progress > 0.01 => [bx as f32, by as f32, bz as f32, 1.0],
                _ => [0.0, 0.0, 0.0, 0.0],
            },
        };
        self.queue
            .write_buffer(&world.global_uniform_buf, 0, bytemuck::bytes_of(&globals));
        if is_temporal {
            let taa_u = TemporalUniform {
                inv_view_proj: unjittered_inv_vp.to_cols_array_2d(),
                prev_view_proj: self.prev_view_proj.to_cols_array_2d(),
                params: [
                    1.0 / self.render_width.max(1) as f32,
                    1.0 / self.render_height.max(1) as f32,
                    self.upscaler.temporal_alpha(),
                    if self.history_valid { 1.0 } else { 0.0 },
                ],
                jitter_dims: [
                    jitter_ndc.0,
                    jitter_ndc.1,
                    self.render_width as f32,
                    self.render_height as f32,
                ],
            };
            self.queue
                .write_buffer(&world.taa_uniform_buf, 0, bytemuck::bytes_of(&taa_u));
        }
        let (post_w, post_h) = if is_temporal {
            (self.config.width.max(1), self.config.height.max(1))
        } else {
            (self.render_width.max(1), self.render_height.max(1))
        };
        let post_u = PostUniform {
            params: overlay.shader_params.post_params,
            texel_size: [
                1.0 / post_w as f32,
                1.0 / post_h as f32,
                if self.upscaler.is_active() { 1.0 } else { 0.0 },
                self.upscaler.rcas_sharpness(),
            ],
        };
        self.queue
            .write_buffer(&world.post_uniform_buf, 0, bytemuck::bytes_of(&post_u));

        let mut line_verts = Vec::new();
        if let Some((blk, aabb)) = target_block {
            line_verts.extend_from_slice(&build_outline_lines(blk, aabb));
        }
        let mut entity_verts =
            Vec::with_capacity(entities.len() * 216 + particles.len() * 36 + rain_drops.len() * 36);
        for ent in entities {
            if (ent.metadata_flags & 0x20) != 0 {
                continue; // Vanilla Invisible entity flag
            }
            append_voxel_humanoid(&mut entity_verts, ent);
            let origin = Vec3::new(ent.pos[0] as f32, ent.pos[1] as f32, ent.pos[2] as f32);
            let rot_y = glam::Mat3::from_rotation_y(-ent.yaw.to_radians());
            // Vanilla ground contact drop shadow
            push_entity_box(&mut entity_verts, origin, glam::Mat3::IDENTITY, Vec3::new(0.0, 0.015, 0.0), Vec3::new(0.32, 0.008, 0.32), 0.0, [0.05, 0.05, 0.06]);
            // Vanilla Elytra gliding wings (0x80)
            if (ent.metadata_flags & 0x80) != 0 {
                push_entity_box(&mut entity_verts, origin, rot_y, Vec3::new(-0.34, 1.05, -0.22), Vec3::new(0.28, 0.05, 0.45), -0.35, [0.58, 0.60, 0.68]);
                push_entity_box(&mut entity_verts, origin, rot_y, Vec3::new( 0.34, 1.05, -0.22), Vec3::new(0.28, 0.05, 0.45), -0.35, [0.58, 0.60, 0.68]);
            }
            // Vanilla On-Fire flames (0x01)
            if (ent.metadata_flags & 0x01) != 0 {
                push_entity_box(&mut entity_verts, origin, rot_y, Vec3::new(0.0, 0.90, 0.0), Vec3::new(0.36, 0.55, 0.36), 0.0, [1.0, 0.46, 0.08]);
            }
            // Vanilla Glowing outline accent (0x40)
            if (ent.metadata_flags & 0x40) != 0 {
                push_entity_box(&mut entity_verts, origin, rot_y, Vec3::new(0.0, 1.88, 0.0), Vec3::new(0.26, 0.03, 0.26), 0.0, [1.0, 0.96, 0.72]);
            }
            // Held main-hand weapon / tool when synced via SetEquipment (0x5F)
            if ent.equipment[0] > 0 {
                push_entity_box(&mut entity_verts, origin, rot_y, Vec3::new(0.36, 0.92, 0.34), Vec3::new(0.04, 0.04, 0.34), -0.45, [0.34, 0.88, 0.92]);
            }
        }
        for be in block_entities {
            append_block_entity(&mut entity_verts, *be);
        }
        for di in dropped_items {
            append_dropped_item(&mut entity_verts, *di);
        }
        for ar in arrows {
            append_arrow(&mut entity_verts, *ar);
        }
        for pt in particles {
            append_particle_cube(&mut entity_verts, pt);
        }
        for &drop_pos in rain_drops {
            append_rain_streak(&mut entity_verts, drop_pos);
        }
        let entity_buf = if entity_verts.is_empty() {
            None
        } else {
            Some((
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxel-entities-and-particles"),
                    contents: bytemuck::cast_slice(&entity_verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                entity_verts.len() as u32,
            ))
        };

        let show_in_game_hud = matches!(
            overlay.screen,
            crate::ui::ScreenState::InGame | crate::ui::ScreenState::Chat
        ) && !(overlay.hide_hud && overlay.screen == crate::ui::ScreenState::InGame);
        let mut hand_verts = Vec::with_capacity(144);
        if show_in_game_hud {
            append_first_person_hand(&mut hand_verts, camera, held_item);
        }
        let hand_buf = if hand_verts.is_empty() {
            None
        } else {
            Some((
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("first-person-hand"),
                    contents: bytemuck::cast_slice(&hand_verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                hand_verts.len() as u32,
            ))
        };
        {
            let mut dbg_pts: Vec<[f32; 3]> = Vec::new();
            if overlay.debug_chunk_borders {
                crate::debug_overlays::append_chunk_borders(&mut dbg_pts, camera.pos.to_array());
            }
            if overlay.debug_hitboxes && !overlay.hitbox_entities.is_empty() {
                crate::debug_overlays::append_entity_hitboxes(&mut dbg_pts, overlay.hitbox_entities);
            }
            overlay.world_border.append_border_lines(&mut dbg_pts, camera.pos.to_array());
            if !overlay.remote_block_cracks.is_empty() {
                crate::debug_overlays::append_block_crack_wireframes(&mut dbg_pts, overlay.remote_block_cracks);
            }
            for p in dbg_pts {
                line_verts.push(LineVertex { pos: p });
            }
        }
        let line_buf = if line_verts.is_empty() {
            None
        } else {
            Some((
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("target-and-entity-lines"),
                    contents: bytemuck::cast_slice(&line_verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                line_verts.len() as u32,
            ))
        };

        let offhand_hud = if overlay.ui_theme == crate::ui::theme::UiTheme::Java && held_item.offhand.occupied {
            Some(held_item.offhand)
        } else {
            None
        };
        let (crosshair_verts, mut hud_verts, mut hud_tex_verts) = if show_in_game_hud {
            build_hud_geometry(
                aspect,
                selected_slot,
                hotbar_icons,
                offhand_hud,
                overlay.screen == crate::ui::ScreenState::InGame && overlay.sleeping_fade < 0.05,
            )
        } else {
            (Vec::new(), Vec::with_capacity(512), Vec::with_capacity(256))
        };
        let mut hud_top_verts = Vec::with_capacity(512);
        if show_in_game_hud {
            if let Some(th) = overlay.touch_hud {
                if th.enabled {
                    append_touch_hud(
                        &mut hud_verts,
                        &mut hud_top_verts,
                        th,
                        self.config.width.max(1) as f32,
                        self.config.height.max(1) as f32,
                        aspect,
                    );
                }
            }
            crate::ui::hud::append_survival_hud(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                hotbar_icons,
                overlay.held_label_alpha,
                overlay.damage_flash,
                overlay.underwater,
                overlay.in_lava,
                overlay.blindness_strength,
                overlay.sleeping_fade,
                overlay.break_progress,
                overlay.ui_theme,
                overlay.player_xyz,
                overlay.offhand_slot,
                elapsed_secs,
            );
            crate::ui::hud::append_status_effects(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                &overlay.inventory.effects,
                elapsed_secs,
                overlay.ui_theme,
            );
            crate::ui::hud::append_chat_overlay(
                &mut hud_top_verts,
                aspect,
                overlay.chat_messages,
                overlay.chat_open,
                overlay.chat_input,
                overlay.chat_suggestions,
                overlay.chat_suggestion_idx,
                overlay.chat_scroll,
                elapsed_secs,
                overlay.ui_theme,
            );
            let wb_warn = overlay.world_border.warning_intensity(camera.pos.x as f64, camera.pos.z as f64);
            if wb_warn > 0.02 {
                let a = (wb_warn * 0.45).clamp(0.0, 0.50);
                crate::ui::font::push_rect(&mut hud_verts, -1.0, 0.88, 1.0, 1.0, [0.90, 0.08, 0.08, a]);
                crate::ui::font::push_rect(&mut hud_verts, -1.0, -1.0, 1.0, -0.88, [0.90, 0.08, 0.08, a]);
                crate::ui::font::push_rect(&mut hud_verts, -1.0, -0.88, -0.92, 0.88, [0.90, 0.08, 0.08, a]);
                crate::ui::font::push_rect(&mut hud_verts, 0.92, -0.88, 1.0, 0.88, [0.90, 0.08, 0.08, a]);
            }
            if overlay.ui_theme == crate::ui::theme::UiTheme::Java {
                overlay.subtitles.append_hud(
                    &mut hud_top_verts,
                    aspect,
                    camera.pos.to_array(),
                    camera.right().to_array(),
                );
            }
            if overlay.ui_theme == crate::ui::theme::UiTheme::Java {
                overlay.frame_graph.append_hud(&mut hud_top_verts, aspect);
            }
            crate::ui::multiplayer_hud::append_boss_bars(&mut hud_top_verts, aspect, overlay.mp_hud);
            crate::ui::scoreboard::append_scoreboard_sidebar(&mut hud_top_verts, aspect, &overlay.mp_hud.scoreboard, overlay.ui_theme);
            crate::ui::nametags::append_floating_nametags(
                &mut hud_top_verts,
                aspect,
                camera.view_proj(aspect),
                camera.pos.to_array(),
                overlay.nametags,
                overlay.ui_theme,
            );
            crate::ui::multiplayer_hud::append_titles_and_actionbar(&mut hud_top_verts, aspect, overlay.mp_hud);
            if overlay.tab_held {
                crate::ui::multiplayer_hud::append_tab_player_list(
                    &mut hud_top_verts,
                    aspect,
                    overlay.mp_hud,
                    overlay.local_username,
                    overlay.server_label,
                    overlay.ui_theme,
                );
            }
            crate::ui::hud::append_debug_hud(&mut hud_top_verts, aspect, overlay.debug_lines, overlay.ui_theme);
            #[cfg(feature = "optifine")]
            if overlay.optifine_cfg.show_fps && overlay.debug_lines.is_empty() {
                crate::optifine::ui::append_fps_corner(
                    &mut hud_top_verts,
                    aspect,
                    overlay.optifine_fps,
                    overlay.optifine_zooming,
                );
            }
        }
        let mut ui_hitboxes = match overlay.screen {
            crate::ui::ScreenState::MainMenu => crate::ui::screens::append_main_menu_with_cursor(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_name,
                overlay.inventory.mode,
                overlay.ui_theme,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::PauseMenu => crate::ui::screens::append_pause_menu(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_name,
                overlay.inventory.mode,
                overlay.weather_kind,
                overlay.ui_theme,
            ),
            crate::ui::ScreenState::Inventory => crate::ui::screens::append_inventory_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::CraftingTable => crate::ui::screens::append_crafting_table_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::Furnace => crate::ui::screens::append_furnace_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::VillagerTrade => crate::ui::screens::append_villager_trade_screen(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
            ),
            crate::ui::ScreenState::BrewingStand => crate::ui::screens::append_brewing_stand_screen(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
            ),
            crate::ui::ScreenState::SmithingTable => crate::ui::screens::append_smithing_table_screen(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
            ),
            crate::ui::ScreenState::Chest => crate::ui::screens::append_chest_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.chest_slots,
                overlay.ui_theme,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::Language => crate::ui::screens::append_language_screen_ex(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                "",
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::Options => crate::ui::screens::append_options_screen(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_name,
                overlay.upscaler_label,
                overlay.bloom_enabled,
                overlay.music_enabled,
                overlay.fov_deg,
                overlay.mouse_sens,
                &self.backend_name,
                overlay.ui_theme,
            ),
            crate::ui::ScreenState::ShaderPacks => crate::ui::screens::append_shader_packs_screen(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_packs,
            ),
            #[cfg(feature = "optifine")]
            crate::ui::ScreenState::OptiFine => crate::optifine::ui::append_optifine_screen(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.optifine_cfg,
                overlay.optifine_page,
                overlay.shader_name,
            ),
            crate::ui::ScreenState::Multiplayer => crate::ui::screens::append_multiplayer_screen(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.servers,
                overlay.server_pinger,
                overlay.edition_state.edition,
            ),
            crate::ui::ScreenState::Dead => {
                let (death_verts, death_hits) = crate::ui::multiplayer_hud::build_death_screen(
                    aspect,
                    [0.0, 0.0],
                    overlay.inventory.xp_level,
                    overlay.ui_theme,
                );
                hud_top_verts.extend(death_verts);
                death_hits
            }
            crate::ui::ScreenState::InGame | crate::ui::ScreenState::Chat => Vec::new(),
        };
        crate::edition::append_edition_feedback_hud(
            &mut hud_verts,
            &mut hud_top_verts,
            aspect,
            overlay.edition_state,
            overlay.screen == crate::ui::ScreenState::InGame,
        );
        let fade_buf = if fade_overlay_alpha > 0.005 {
            let fv = crate::ui::hud::build_loading_geometry(
                aspect,
                1.0,
                "READY",
                fade_detail,
                elapsed_secs,
                fade_overlay_alpha,
            );
            Some((
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("splash-fade-verts"),
                    contents: bytemuck::cast_slice(&fv),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                fv.len() as u32,
            ))
        } else {
            None
        };
        if hud_verts.is_empty() {
            hud_verts.push(HudVertex { pos: [0.0, 0.0], color: [0.0; 4] });
        }
        if matches!(overlay.screen, crate::ui::ScreenState::Inventory | crate::ui::ScreenState::CraftingTable) {
            crate::ui::bedrock_recipe_book::append_bedrock_recipe_book(
                &mut hud_top_verts,
                &mut ui_hitboxes,
                aspect,
                overlay.recipe_book,
                overlay.inventory,
            );
        }
        if overlay.screen == crate::ui::ScreenState::InGame && !overlay.hide_hud {
            // First-person arm & held item (with Java-exclusive offhand shield)
            let is_java = overlay.edition_state.edition == rc_proto::ServerEdition::Java;
            overlay.fp_arm.append_overlay(&mut hud_top_verts, [0.58, 0.72, 0.80, 0.96], is_java, aspect);
            // Totem of Undying pop-up animation
            overlay.totem_anim.append_overlay(&mut hud_top_verts, aspect);
            overlay.screen_filters.append_overlays(&mut hud_top_verts);
            if is_java {
                crate::vanilla_polish::draw_java_attack_cooldown(&mut hud_top_verts, overlay.attack_charge);
            }
            crate::vanilla_polish::draw_f3_f4_gamemode_wheel(&mut hud_top_verts, overlay.debug_tools, aspect);
            crate::vanilla_polish::draw_ime_preedit_bar(&mut hud_top_verts, overlay.ime_preedit, aspect);
            // Bedrock-exclusive Paper Doll (top-left)
            if !is_java {
                crate::ui::bedrock_native::draw_bedrock_paper_doll(
                    &mut hud_top_verts,
                    overlay.bedrock_native,
                    overlay.player_sneaking,
                    overlay.player_gliding,
                    aspect,
                );
            }
            if overlay.bedrock_native.emote_wheel_open {
                crate::ui::bedrock_native::draw_bedrock_emote_wheel(&mut hud_top_verts, aspect);
            }
        }
        if overlay.bedrock_native.active_form.is_some() {
            crate::ui::bedrock_native::draw_bedrock_modal_form(&mut hud_top_verts, overlay.bedrock_native, aspect);
        }
        if let Some((map_id, ref grid)) = overlay.active_map_preview {
            if overlay.screen == crate::ui::ScreenState::InGame && !overlay.hide_hud {
                crate::ui::vanilla_modals::draw_handheld_map_preview(&mut hud_top_verts, grid, map_id, aspect);
            }
        }
        if overlay.vanilla_modals.advancements_open {
            crate::ui::vanilla_modals::draw_advancements_overlay(
                &mut hud_top_verts,
                overlay.vanilla_modals,
                overlay.edition_state.edition,
                aspect,
            );
        } else if overlay.vanilla_modals.social_open {
            let names: Vec<String> = overlay
                .mp_hud
                .players
                .values()
                .map(|p| p.name.clone())
                .collect();
            crate::ui::vanilla_modals::draw_social_overlay(
                &mut hud_top_verts,
                overlay.vanilla_modals,
                &names,
                overlay.edition_state.edition,
                aspect,
            );
        } else if overlay.vanilla_modals.sign_editor_open {
            crate::ui::vanilla_modals::draw_sign_editor_overlay(&mut hud_top_verts, overlay.vanilla_modals, aspect);
        } else if overlay.vanilla_modals.book_open {
            crate::ui::vanilla_modals::draw_book_viewer_overlay(&mut hud_top_verts, overlay.vanilla_modals, aspect);
        } else if let Some(ref reason) = overlay.vanilla_modals.disconnected_reason {
            if overlay.screen == crate::ui::ScreenState::Multiplayer {
                crate::ui::vanilla_modals::draw_disconnected_overlay(
                    &mut hud_top_verts,
                    reason,
                    overlay.edition_state.edition,
                    aspect,
                );
            }
        }
        crate::ui::bedrock_recipe_book::append_bedrock_gamepad_legend(
            &mut hud_top_verts,
            aspect,
            overlay.screen,
            overlay.gamepad_connected,
        );
        let hud_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hud-verts"),
            contents: bytemuck::cast_slice(&hud_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let hud_tex_buf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hud-tex-verts"),
            contents: bytemuck::cast_slice(&hud_tex_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let hud_top_buf = if hud_top_verts.is_empty() {
            None
        } else {
            Some((
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("hud-top-verts"),
                    contents: bytemuck::cast_slice(&hud_top_verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                hud_top_verts.len() as u32,
            ))
        };

        let output = self.surface.get_current_texture()?;
        let color_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rustcraft-frame-encoder"),
            });

        // Pass 0: 2048x2048 sun shadow map depth pass (skipped in Pure Vanilla mode for max FPS).
        if overlay.shader_params.uses_shadows {
        if let Some(batch) = &world.opaque_batch {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &world.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&world.shadow_pipeline);
            pass.set_bind_group(0, &world.shadow_bind_group, &[]);
            batch.draw(&mut pass, self.supports_multi_draw_indirect);
        }
        }

        let mut frame_vis_secs = 0usize;
        let mut frame_tot_secs = 0usize;
        // Pass 1: Sky dome -> shadow-mapped opaque terrain -> Fresnel water -> block outline.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-world-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &world.hdr_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.53,
                            g: 0.74,
                            b: 0.94,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });

            pass.set_bind_group(0, &world.main_bind_group, &[]);
            pass.set_pipeline(&world.sky_pipeline);
            pass.draw(0..3, 0..1);

            let frustum = crate::frustum::Frustum::from_view_proj(unjittered_vp);
            if let Some(batch) = &world.opaque_batch {
                pass.set_pipeline(&world.opaque_pipeline);
                let (v, t) = batch.draw_culled(&mut pass, &frustum);
                frame_vis_secs += v;
                frame_tot_secs += t;
            }
            if let Some((ebuf, ecount)) = &entity_buf {
                pass.set_pipeline(&world.entity_pipeline);
                pass.set_vertex_buffer(0, ebuf.slice(..));
                pass.draw(0..*ecount, 0..1);
            }
            if let Some(batch) = &world.water_batch {
                pass.set_pipeline(&world.water_pipeline);
                let _ = batch.draw_culled_back_to_front(&mut pass, &frustum, camera.pos);
            }
            if let Some((buf, count)) = &line_buf {
                pass.set_bind_group(0, &world.shadow_bind_group, &[]);
                pass.set_pipeline(&world.line_pipeline);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }

        self.visible_sections = frame_vis_secs;
        self.total_sections = frame_tot_secs;
        // Pass 1.5: First-person 3D held hand / tool / block (fresh depth buffer prevents wall clipping).
        if let Some((hbuf, hcount)) = &hand_buf {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-hand-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &world.hdr_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.hand_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_bind_group(0, &world.main_bind_group, &[]);
            pass.set_pipeline(&world.entity_pipeline);
            pass.set_vertex_buffer(0, hbuf.slice(..));
            pass.draw(0..*hcount, 0..1);
        }

        // Pass 1.75: Temporal Anti-Aliasing / TSR Depth-Reprojection Resolve -> Native History Buffer
        let write_hist_idx = 1 - self.history_idx;
        if is_temporal {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-taa-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &world.history_views[write_hist_idx],
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&world.taa_pipeline);
            pass.set_bind_group(0, &world.taa_bind_groups[self.history_idx], &[]);
            pass.draw(0..3, 0..1);
        }

        // Pass 1.8: FSR 1.0 EASU+RCAS / TSR RCAS + BSL HDR Bloom & Vignette -> Swapchain
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-post-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&world.post_pipeline);
            if is_temporal {
                pass.set_bind_group(0, &world.post_history_bind_groups[write_hist_idx], &[]);
            } else {
                pass.set_bind_group(0, &world.post_bind_group, &[]);
            }
            pass.draw(0..3, 0..1);
        }

        let crosshair_buf = if crosshair_verts.is_empty() {
            None
        } else {
            Some((
                self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("crosshair-invert-vb"),
                    contents: bytemuck::cast_slice(&crosshair_verts),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                crosshair_verts.len() as u32,
            ))
        };

        // Pass 2: 2D Crosshair, Survival HUD, Inventory & Overlays.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-hud-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.hud_pipeline);
            pass.set_vertex_buffer(0, hud_buf.slice(..));
            pass.draw(0..hud_verts.len() as u32, 0..1);

            if let Some((xbuf, xcount)) = &crosshair_buf {
                pass.set_pipeline(&self.crosshair_pipeline);
                pass.set_vertex_buffer(0, xbuf.slice(..));
                pass.draw(0..*xcount, 0..1);
            }

            if !hud_tex_verts.is_empty() {
                pass.set_pipeline(&world.hud_tex_pipeline);
                pass.set_bind_group(0, &world.main_bind_group, &[]);
                pass.set_vertex_buffer(0, hud_tex_buf.slice(..));
                pass.draw(0..hud_tex_verts.len() as u32, 0..1);
            }

            if let Some((tbuf, tcount)) = &hud_top_buf {
                pass.set_pipeline(&self.hud_pipeline);
                pass.set_vertex_buffer(0, tbuf.slice(..));
                pass.draw(0..*tcount, 0..1);
            }

            if let Some((fbuf, fcount)) = &fade_buf {
                pass.set_pipeline(&self.hud_pipeline);
                pass.set_vertex_buffer(0, fbuf.slice(..));
                pass.draw(0..*fcount, 0..1);
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        self.frame_index = self.frame_index.wrapping_add(1);
        if is_temporal {
            self.prev_view_proj = unjittered_vp;
            self.history_idx = write_hist_idx;
            self.history_valid = true;
        } else {
            self.history_valid = false;
        }
        Ok(ui_hitboxes)
    }

    pub fn section_count(&self) -> usize {
        self.section_count
    }

    pub fn using_indirect(&self) -> bool {
        self.supports_multi_draw_indirect
    }
}

fn voxel_buffer_layouts() -> [wgpu::VertexBufferLayout<'static>; 2] {
    [
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuPackedVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Uint32,
                },
                wgpu::VertexAttribute {
                    offset: 4,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        },
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuSectionInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[wgpu::VertexAttribute {
                offset: 0,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x3,
            }],
        },
    ]
}

fn build_shadow_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    let layouts = voxel_buffer_layouts();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-shadow-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("shadow_vs"),
            buffers: &layouts,
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState {
                constant: 2,
                slope_scale: 2.0,
                clamp: 0.0,
            },
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn build_sky_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-sky-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("sky_vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("sky_fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn build_outline_lines(blk: [i32; 3], aabb: [f32; 6]) -> [LineVertex; 24] {
    let eps = 0.004;
    build_box_lines(
        blk[0] as f32 + aabb[0] - eps,
        blk[1] as f32 + aabb[1] - eps,
        blk[2] as f32 + aabb[2] - eps,
        blk[0] as f32 + aabb[3] + eps,
        blk[1] as f32 + aabb[4] + eps,
        blk[2] as f32 + aabb[5] + eps,
    )
}

fn build_box_lines(x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32) -> [LineVertex; 24] {
    let v = |x, y, z| LineVertex { pos: [x, y, z] };
    [
        v(x0, y0, z0), v(x1, y0, z0), v(x1, y0, z0), v(x1, y0, z1),
        v(x1, y0, z1), v(x0, y0, z1), v(x0, y0, z1), v(x0, y0, z0),
        v(x0, y1, z0), v(x1, y1, z0), v(x1, y1, z0), v(x1, y1, z1),
        v(x1, y1, z1), v(x0, y1, z1), v(x0, y1, z1), v(x0, y1, z0),
        v(x0, y0, z0), v(x0, y1, z0), v(x1, y0, z0), v(x1, y1, z0),
        v(x1, y0, z1), v(x1, y1, z1), v(x0, y0, z1), v(x0, y1, z1),
    ]
}

fn push_rect(out: &mut Vec<HudVertex>, x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 4]) {
    let v = |x, y| HudVertex { pos: [x, y], color };
    out.extend_from_slice(&[
        v(x0, y0), v(x1, y0), v(x1, y1),
        v(x0, y0), v(x1, y1), v(x0, y1),
    ]);
}

pub(crate) fn push_tex_rect(
    out: &mut Vec<HudTexVertex>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    tile_idx: u32,
    tint: [f32; 3],
) {
    let t = [tint[0], tint[1], tint[2], 1.0];
    let v = |x, y, u, vv| HudTexVertex {
        pos: [x, y],
        uv: [u, vv],
        tile_idx,
        _pad: 0,
        tint: t,
    };
    out.extend_from_slice(&[
        v(x0, y0, 0.0, 1.0), v(x1, y0, 1.0, 1.0), v(x1, y1, 1.0, 0.0),
        v(x0, y0, 0.0, 1.0), v(x1, y1, 1.0, 0.0), v(x0, y1, 0.0, 0.0),
    ]);
}

fn build_hud_geometry(
    aspect: f32,
    selected_slot: usize,
    hotbar_icons: &[HotbarIcon],
    offhand_hud: Option<OffhandRenderInfo>,
    show_crosshair: bool,
) -> (Vec<HudVertex>, Vec<HudVertex>, Vec<HudTexVertex>) {
    let mut xhair_out = Vec::with_capacity(12);
    let mut out = Vec::with_capacity(256);
    let mut tex_out = Vec::with_capacity((hotbar_icons.len() + 1) * 6);

    if show_crosshair {
        let arm_y = 0.024;
        let arm_x = arm_y / aspect.max(0.5);
        let th_y = 0.004;
        let th_x = th_y / aspect.max(0.5);
        // Full-white source with OneMinusDst / OneMinusSrc blend inverts bright sand to dark & dark obsidian to bright
        let white = [1.0, 1.0, 1.0, 1.0];
        push_rect(&mut xhair_out, -arm_x, -th_y, arm_x, th_y, white);
        push_rect(&mut xhair_out, -th_x, -arm_y, th_x, arm_y, white);
    }

    let n = hotbar_icons.len().max(1);
    let slot_h = 0.095;
    let slot_w = slot_h / aspect.max(0.5);
    let gap = slot_w * 0.14;
    let total_w = n as f32 * slot_w + (n - 1) as f32 * gap;
    let start_x = -total_w * 0.5;
    let base_y = -0.92;

    let pad_x = gap * 0.8;
    let pad_y = slot_h * 0.14;
    push_rect(
        &mut out,
        start_x - pad_x,
        base_y - pad_y,
        start_x + total_w + pad_x,
        base_y + slot_h + pad_y,
        [0.08, 0.09, 0.11, 0.72],
    );

    for (i, icon) in hotbar_icons.iter().enumerate() {
        let sx = start_x + i as f32 * (slot_w + gap);
        let border_col = if i == selected_slot {
            [1.0, 1.0, 1.0, 0.98]
        } else {
            [0.32, 0.34, 0.39, 0.70]
        };
        let b = if i == selected_slot { 0.008 } else { 0.003 };
        let bx = b / aspect.max(0.5);
        push_rect(&mut out, sx - bx, base_y - b, sx + slot_w + bx, base_y + slot_h + b, border_col);
        push_rect(&mut out, sx, base_y, sx + slot_w, base_y + slot_h, [0.16, 0.18, 0.21, 0.88]);
        if icon.occupied {
            let pop = icon.pop_scale.max(0.0);
            let lift_y = slot_h * 0.22 * pop;
            let extra_h = slot_h * 0.18 * pop;
            let extra_w = extra_h / aspect.max(0.5);
            let inset_y = slot_h * 0.10;
            let inset_x = inset_y / aspect.max(0.5);
            let packed_tile = icon.tile_idx | if icon.enchanted { 0x8000_0000 } else { 0 };
            push_tex_rect(
                &mut tex_out,
                sx + inset_x - extra_w * 0.5,
                base_y + inset_y + lift_y - extra_h * 0.25,
                sx + slot_w - inset_x + extra_w * 0.5,
                base_y + slot_h - inset_y + lift_y + extra_h * 0.75,
                packed_tile,
                icon.tint,
            );
        }
    }

    // Java off-hand slot real 16x16 atlas icon (sits left of hotbar with 4px Vanilla gap)
    if let Some(oh) = offhand_hud {
        let ox0 = start_x - slot_w - gap * 2.2;
        let inset_y = slot_h * 0.10;
        let inset_x = inset_y / aspect.max(0.5);
        let packed_tile = oh.tile_idx | if oh.enchanted { 0x8000_0000 } else { 0 };
        push_tex_rect(
            &mut tex_out,
            ox0 + inset_x,
            base_y + inset_y,
            ox0 + slot_w - inset_x,
            base_y + slot_h - inset_y,
            packed_tile,
            oh.tint,
        );
    }

    (xhair_out, out, tex_out)
}


fn append_touch_hud(
    bg_out: &mut Vec<HudVertex>,
    text_out: &mut Vec<HudVertex>,
    th: &crate::touch::TouchHudSnapshot,
    w: f32,
    h: f32,
    aspect: f32,
) {
    let to_ndc = |px: f32, py: f32| -> (f32, f32) {
        ((px / w) * 2.0 - 1.0, 1.0 - (py / h) * 2.0)
    };

    // 1. Virtual analog thumbstick base + knob
    let [cx, cy] = th.stick_center;
    let r = th.stick_radius;
    let (bx0, by1) = to_ndc(cx - r, cy - r);
    let (bx1, by0) = to_ndc(cx + r, cy + r);
    let base_alpha = if th.stick_active { 0.42 } else { 0.24 };
    push_rect(bg_out, bx0, by0, bx1, by1, [0.10, 0.12, 0.16, base_alpha]);
    let pad = 3.0;
    let (ix0, iy1) = to_ndc(cx - r + pad, cy - r + pad);
    let (ix1, iy0) = to_ndc(cx + r - pad, cy + r - pad);
    push_rect(bg_out, ix0, iy0, ix1, iy1, [0.85, 0.90, 0.96, base_alpha * 0.45]);

    let [kx, ky] = th.stick_knob;
    let kr = r * 0.40;
    let (kx0, ky1) = to_ndc(kx - kr, ky - kr);
    let (kx1, ky0) = to_ndc(kx + kr, ky + kr);
    let knob_col = if th.stick_active {
        [0.95, 0.97, 1.0, 0.78]
    } else {
        [0.82, 0.86, 0.92, 0.45]
    };
    push_rect(bg_out, kx0, ky0, kx1, ky1, knob_col);

    // 2. Bedrock-style translucent touch action buttons
    for btn in &th.buttons {
        let [x0, y0, x1, y1] = btn.rect;
        let (nx0, ny1) = to_ndc(x0, y0);
        let (nx1, ny0) = to_ndc(x1, y1);
        let fill = if btn.pressed {
            [0.32, 0.68, 0.96, 0.62]
        } else {
            [0.10, 0.12, 0.16, 0.42]
        };
        let border = if btn.pressed {
            [0.95, 0.98, 1.0, 0.90]
        } else {
            [0.72, 0.78, 0.86, 0.55]
        };
        let b_px = 2.0;
        let (ox0, oy1) = to_ndc(x0 - b_px, y0 - b_px);
        let (ox1, oy0) = to_ndc(x1 + b_px, y1 + b_px);
        push_rect(bg_out, ox0, oy0, ox1, oy1, border);
        push_rect(bg_out, nx0, ny0, nx1, ny1, fill);

        let mid_x = (nx0 + nx1) * 0.5;
        let mid_y = (ny0 + ny1) * 0.5 - 0.014;
        crate::ui::font::draw_text_centered(
            text_out,
            btn.kind.label(),
            mid_x,
            mid_y,
            0.0055,
            aspect,
            [1.0, 1.0, 1.0, 0.92],
        );
    }
}

fn append_batch(
    pos: SectionPos,
    offset: [f32; 3],
    verts: Vec<PackedVertex>,
    indices: Vec<u32>,
    out_verts: &mut Vec<GpuPackedVertex>,
    out_indices: &mut Vec<u32>,
    out_instances: &mut Vec<GpuSectionInstance>,
    out_draws: &mut Vec<DrawIndexedIndirect>,
    out_positions: &mut Vec<SectionPos>,
) {
    if indices.is_empty() || verts.is_empty() {
        return;
    }
    let base_vertex = out_verts.len() as i32;
    let first_index = out_indices.len() as u32;
    let first_instance = out_instances.len() as u32;
    let index_count = indices.len() as u32;

    out_verts.extend(verts.into_iter().map(|v| GpuPackedVertex {
        word0: v.word0,
        word1: v.word1,
    }));
    out_indices.extend(indices);
    out_instances.push(GpuSectionInstance { offset });
    out_draws.push(DrawIndexedIndirect {
        index_count,
        instance_count: 1,
        first_index,
        base_vertex,
        first_instance,
    });
    out_positions.push(pos);
}

#[allow(clippy::too_many_arguments)]
fn build_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    label: &str,
    blend: wgpu::BlendState,
    depth_write_enabled: bool,
    cull_mode: Option<wgpu::Face>,
) -> wgpu::RenderPipeline {
    let layouts = voxel_buffer_layouts();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &layouts,
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn build_line_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let v_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<LineVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[wgpu::VertexAttribute {
            offset: 0,
            shader_location: 0,
            format: wgpu::VertexFormat::Float32x3,
        }],
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-outline-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("line_vs"),
            buffers: &[v_layout],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("line_fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn build_hud_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
) -> wgpu::RenderPipeline {
    let v_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<HudVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: 8,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x4,
            },
        ],
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-hud-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("hud_vs"),
            buffers: &[v_layout],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("hud_fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn build_hud_tex_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let v_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<HudTexVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x2 },
            wgpu::VertexAttribute { offset: 8, shader_location: 1, format: wgpu::VertexFormat::Float32x2 },
            wgpu::VertexAttribute { offset: 16, shader_location: 2, format: wgpu::VertexFormat::Uint32 },
            wgpu::VertexAttribute { offset: 24, shader_location: 3, format: wgpu::VertexFormat::Float32x4 },
        ],
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-hud-tex-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("hud_tex_vs"),
            buffers: &[v_layout],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("hud_tex_fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rustcraft-depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}


fn build_entity_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let v_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<EntityVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
            wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x3 },
            wgpu::VertexAttribute { offset: 24, shader_location: 2, format: wgpu::VertexFormat::Float32x3 },
            wgpu::VertexAttribute { offset: 36, shader_location: 3, format: wgpu::VertexFormat::Float32x2 },
            wgpu::VertexAttribute { offset: 44, shader_location: 4, format: wgpu::VertexFormat::Uint32 },
            wgpu::VertexAttribute { offset: 48, shader_location: 5, format: wgpu::VertexFormat::Uint32 },
        ],
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-entity-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("entity_vs"),
            buffers: &[v_layout],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("entity_fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

fn tint_hurt(c: [f32; 3], hurt: f32) -> [f32; 3] {
    let h = hurt.clamp(0.0, 1.0) * 0.65;
    [c[0] * (1.0 - h) + 0.95 * h, c[1] * (1.0 - h) + 0.12 * h, c[2] * (1.0 - h) + 0.12 * h]
}

fn append_voxel_humanoid(out: &mut Vec<EntityVertex>, ent: &EntityRenderInfo) {
    let origin = Vec3::from_array(ent.pos);
    let amp = ent.limb_swing_amount.clamp(0.0, 1.0);
    // Exact Vanilla Minecraft sinusoidal gait: `sin(walk_dist * 0.6662) * 1.4 * limb_swing_amount`
    let swing = (ent.walk_phase * 0.6662).sin() * 0.62 * amp;
    let hurt = ent.hurt_flash;
    let death_tilt = glam::Mat3::from_rotation_z(ent.death_progress * std::f32::consts::FRAC_PI_2);
    let rot_y = glam::Mat3::from_rotation_y(ent.yaw) * death_tilt;
    let head_rot = glam::Mat3::from_rotation_y(ent.head_yaw) * glam::Mat3::from_rotation_x(-ent.head_pitch);

    // Subtle ground contact shadow disc beneath live mobs
    if ent.death_progress < 0.5 {
        let shadow_r = match ent.entity_type {
            16 => 0.22,
            17 => 0.52,
            10 | 11 | 12 => 0.42,
            _ => 0.34,
        };
        push_entity_box(
            out,
            origin,
            glam::Mat3::IDENTITY,
            Vec3::new(0.0, 0.015, 0.0),
            Vec3::new(shadow_r, 0.008, shadow_r),
            0.0,
            [0.06, 0.07, 0.08],
        );
    }

    // 16 = Chicken (white plumage, flapping wings, red wattle, orange beak & feet)
    if ent.entity_type == 16 {
        let white = tint_hurt([0.95, 0.95, 0.93], hurt);
        let beak = tint_hurt([0.92, 0.62, 0.16], hurt);
        let wattle = tint_hurt([0.82, 0.16, 0.16], hurt);
        let wing_flap = (ent.walk_phase * 1.8).sin().abs() * 0.45 * amp;
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.34, 0.0), Vec3::new(0.16, 0.14, 0.20), 0.0, white);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.54, 0.18), head_rot, Vec3::new(0.10, 0.12, 0.10), white);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.52, 0.30), head_rot, Vec3::new(0.05, 0.035, 0.06), beak);
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.46, 0.27), head_rot, Vec3::new(0.035, 0.045, 0.03), wattle);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.19, 0.36, 0.0), Vec3::new(0.03, 0.10, 0.14), wing_flap, white);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.19, 0.36, 0.0), Vec3::new(0.03, 0.10, 0.14), -wing_flap, white);
        push_entity_box(out, origin, rot_y, Vec3::new(-0.07, 0.10, 0.0), Vec3::new(0.03, 0.10, 0.03), swing, beak);
        push_entity_box(out, origin, rot_y, Vec3::new( 0.07, 0.10, 0.0), Vec3::new(0.03, 0.10, 0.03), -swing, beak);
        return;
    }

    let white_tint = tint_hurt([1.0, 1.0, 1.0], hurt);

    // 17 = Spider (64x64 UV carapace + emissive crimson eyes + 8 articulated legs)
    if ent.entity_type == 17 {
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.34, -0.32), glam::Mat3::IDENTITY, Vec3::new(0.28, 0.22, 0.34), white_tint, 17, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.32,  0.08), glam::Mat3::IDENTITY, Vec3::new(0.18, 0.16, 0.16), white_tint, 17, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.34,  0.36), head_rot, Vec3::new(0.18, 0.15, 0.16), white_tint, 17, (0, 0, 8, 8, 8));
        for (idx, z_off) in [-0.18_f32, -0.02, 0.14, 0.28].iter().enumerate() {
            let s = if idx % 2 == 0 { swing } else { -swing };
            push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.42, 0.22, *z_off), glam::Mat3::from_rotation_x(s), Vec3::new(0.26, 0.045, 0.045), white_tint, 17, (0, 16, 4, 12, 4));
            push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.42, 0.22, *z_off), glam::Mat3::from_rotation_x(-s), Vec3::new(0.26, 0.045, 0.045), white_tint, 17, (0, 16, 4, 12, 4));
        }
        return;
    }

    // 15 = Creeper (64x64 UV mottled leaf-green skin + crisp pixel face + fuse swell flash)
    if ent.entity_type == 15 {
        let swell_scale = 1.0 + ent.swell * 0.18;
        let flash = if ent.swell > 0.05 && ((ent.swell * 14.0) as i32 % 2 == 0) { 1.85 } else { 1.0 };
        let c_tint = [white_tint[0] * flash, white_tint[1] * flash, white_tint[2] * flash];
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.74, 0.0), glam::Mat3::IDENTITY, Vec3::new(0.18, 0.36, 0.12) * swell_scale, c_tint, 15, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.34, 0.0), head_rot, Vec3::new(0.23, 0.23, 0.23) * swell_scale, c_tint, 15, (0, 0, 8, 8, 8));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.11, 0.20,  0.14), glam::Mat3::from_rotation_x(swing), Vec3::new(0.09, 0.20, 0.09), c_tint, 15, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.11, 0.20,  0.14), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.09, 0.20, 0.09), c_tint, 15, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.11, 0.20, -0.14), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.09, 0.20, 0.09), c_tint, 15, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.11, 0.20, -0.14), glam::Mat3::from_rotation_x(swing), Vec3::new(0.09, 0.20, 0.09), c_tint, 15, (0, 16, 4, 12, 4));
        return;
    }

    // Quadruped passive mobs: 10=Pig, 11=Cow, 12=Sheep (64x64 UV textured face & hide)
    if matches!(ent.entity_type, 10 | 11 | 12) {
        let arch = ent.entity_type as u32;
        let body_half = if ent.entity_type == 12 {
            Vec3::new(0.32, 0.28, 0.48)
        } else {
            Vec3::new(0.28, 0.24, 0.44)
        };
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.60, 0.0), glam::Mat3::IDENTITY, body_half, white_tint, arch, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.78, 0.52), head_rot, Vec3::new(0.20, 0.20, 0.20), white_tint, arch, (0, 0, 8, 8, 8));
        if ent.entity_type == 10 {
            push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 0.73, 0.74), head_rot, Vec3::new(0.10, 0.07, 0.05), tint_hurt([0.88, 0.48, 0.52], hurt));
        } else if ent.entity_type == 11 {
            let horn = tint_hurt([0.82, 0.80, 0.78], hurt);
            push_entity_box_rot(out, origin, rot_y, Vec3::new(-0.18, 0.98, 0.52), head_rot, Vec3::new(0.03, 0.08, 0.03), horn);
            push_entity_box_rot(out, origin, rot_y, Vec3::new( 0.18, 0.98, 0.52), head_rot, Vec3::new(0.03, 0.08, 0.03), horn);
        }
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.16, 0.20,  0.28), glam::Mat3::from_rotation_x(swing), Vec3::new(0.08, 0.20, 0.08), white_tint, arch, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.16, 0.20,  0.28), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.08, 0.20, 0.08), white_tint, arch, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.16, 0.20, -0.28), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.08, 0.20, 0.08), white_tint, arch, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.16, 0.20, -0.28), glam::Mat3::from_rotation_x(swing), Vec3::new(0.08, 0.20, 0.08), white_tint, arch, (0, 16, 4, 12, 4));
        return;
    }

    // 18 = Villager (64x64 UV unibrow/emerald eyes, iconic nose, belted brown robe)
    if ent.entity_type == 18 {
        let skin = tint_hurt([0.84, 0.64, 0.48], hurt);
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.62, 0.0), head_rot, Vec3::new(0.22, 0.28, 0.22), white_tint, 18, (0, 0, 8, 8, 8));
        push_entity_box_rot(out, origin, rot_y, Vec3::new(0.0, 1.50, 0.25), head_rot, Vec3::new(0.055, 0.10, 0.055), skin);
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 0.96, 0.0), glam::Mat3::IDENTITY, Vec3::new(0.25, 0.40, 0.16), white_tint, 18, (16, 16, 8, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.02, 0.20), glam::Mat3::IDENTITY, Vec3::new(0.26, 0.10, 0.09), white_tint, 18, (40, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.12, 0.30, 0.0), glam::Mat3::from_rotation_x(-swing), Vec3::new(0.11, 0.30, 0.11), white_tint, 18, (0, 16, 4, 12, 4));
        push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.12, 0.30, 0.0), glam::Mat3::from_rotation_x(swing), Vec3::new(0.11, 0.30, 0.11), white_tint, 18, (0, 16, 4, 12, 4));
        return;
    }

    // Humanoids: 13=Zombie, 14=Skeleton, others=Player/NPC (exact Mojang 64x64 skin UV sheet)
    let (arch, arm_raise, slim_limbs) = match ent.entity_type {
        13 => (13u32, -1.35, false),
        14 => (14u32, -1.10, true),
        t => ((t.rem_euclid(2)) as u32, 0.0, t.rem_euclid(2) == 1),
    };
    let arm_w = if slim_limbs { 0.075 } else { 0.10 };
    let leg_w = if ent.entity_type == 14 { 0.06 } else { 0.11 };

    // Exact Mojang 64x64 UV boxes: Head(0,0,8,8,8), Body(16,16,8,12,4), RArm(40,16,4,12,4), LArm(32,48,4,12,4), RLeg(0,16,4,12,4), LLeg(16,48,4,12,4)
    push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.56, 0.0), head_rot, Vec3::new(0.24, 0.24, 0.24), white_tint, arch, (0, 0, 8, 8, 8));
    push_entity_box_uv64(out, origin, rot_y, Vec3::new(0.0, 1.00, 0.0), glam::Mat3::IDENTITY, Vec3::new(0.24, 0.34, 0.12), white_tint, arch, (16, 16, 8, 12, 4));
    push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.34, 1.00, 0.0), glam::Mat3::from_rotation_x(swing + arm_raise), Vec3::new(arm_w, 0.32, arm_w), white_tint, arch, (40, 16, 4, 12, 4));
    push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.34, 1.00, 0.0), glam::Mat3::from_rotation_x(-swing + arm_raise), Vec3::new(arm_w, 0.32, arm_w), white_tint, arch, (32, 48, 4, 12, 4));
    push_entity_box_uv64(out, origin, rot_y, Vec3::new(-0.12, 0.33, 0.0), glam::Mat3::from_rotation_x(-swing), Vec3::new(leg_w, 0.33, leg_w), white_tint, arch, (0, 16, 4, 12, 4));
    push_entity_box_uv64(out, origin, rot_y, Vec3::new( 0.12, 0.33, 0.0), glam::Mat3::from_rotation_x(swing), Vec3::new(leg_w, 0.33, leg_w), white_tint, arch, (16, 48, 4, 12, 4));

    // Player 64x64 Second Layer (inflated +0.024 Hat & Jacket overlays) + Waving Cape
    if ent.entity_type != 13 && ent.entity_type != 14 {
        let hat_uvs = moj_box_uvs_64(32, 0, 8, 8, 8);
        push_entity_box_ex(out, origin, rot_y, Vec3::new(0.0, 1.56, 0.0), head_rot, Vec3::new(0.264, 0.264, 0.264), white_tint, hat_uvs, 4, arch);
        let jacket_uvs = moj_box_uvs_64(16, 32, 8, 12, 4);
        push_entity_box_ex(out, origin, rot_y, Vec3::new(0.0, 1.00, 0.0), glam::Mat3::IDENTITY, Vec3::new(0.262, 0.358, 0.142), white_tint, jacket_uvs, 4, arch);
        let cape_pitch = 0.16 + amp * 0.42 + (ent.walk_phase * 0.7).sin().abs() * 0.08;
        let cape_col = tint_hurt([0.62, 0.12, 0.14], hurt);
        push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.96, -0.17 - amp * 0.12), Vec3::new(0.22, 0.38, 0.018), cape_pitch, cape_col);
    }
}

fn append_block_entity(out: &mut Vec<EntityVertex>, be: crate::block_entities::BlockEntityRenderInfo) {
    match be {
        crate::block_entities::BlockEntityRenderInfo::ChestLid { pos, yaw, lid_angle_rad } => {
            let base = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            let rot_y = glam::Mat3::from_rotation_y(yaw);
            // Hinge at the back edge of the chest (z = -0.44, y = 0.62)
            let hinge_world = base + rot_y * Vec3::new(0.0, 0.62, -0.44);
            let lid_rot = rot_y * glam::Mat3::from_rotation_x(-lid_angle_rad);
            // Oak chest lid box extending forward from hinge
            push_entity_box(
                out,
                hinge_world,
                lid_rot,
                Vec3::new(0.0, 0.16, 0.44),
                Vec3::new(0.44, 0.16, 0.44),
                0.0,
                [0.64, 0.44, 0.20],
            );
            // Golden latch clasp at the front of the lid
            push_entity_box(
                out,
                hinge_world,
                lid_rot,
                Vec3::new(0.0, 0.04, 0.89),
                Vec3::new(0.07, 0.10, 0.04),
                0.0,
                [0.88, 0.74, 0.24],
            );
        }
        crate::block_entities::BlockEntityRenderInfo::EnchantingBook { pos, book_yaw, book_open, bob_y } => {
            // Obsidian pedestal base + red velvet cloth
            let origin = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            push_entity_box(out, origin, glam::Mat3::IDENTITY, Vec3::new(0.0, 0.36, 0.0), Vec3::new(0.48, 0.36, 0.48), 0.0, [0.10, 0.07, 0.16]);
            push_entity_box(out, origin, glam::Mat3::IDENTITY, Vec3::new(0.0, 0.74, 0.0), Vec3::new(0.42, 0.03, 0.42), 0.0, [0.68, 0.14, 0.18]);
            // Floating rotating open spellbook
            let book_origin = origin + Vec3::new(0.0, 1.16 + bob_y, 0.0);
            let book_rot = glam::Mat3::from_rotation_y(book_yaw) * glam::Mat3::from_rotation_x(0.32);
            let spread = 0.25 + book_open * 0.95;
            let left_rot = book_rot * glam::Mat3::from_rotation_z(spread);
            let right_rot = book_rot * glam::Mat3::from_rotation_z(-spread);
            // Crimson leather covers + gold spine + cream parchment pages
            push_entity_box(out, book_origin, left_rot, Vec3::new(-0.14, 0.0, 0.0), Vec3::new(0.14, 0.025, 0.20), 0.0, [0.62, 0.14, 0.14]);
            push_entity_box(out, book_origin, right_rot, Vec3::new(0.14, 0.0, 0.0), Vec3::new(0.14, 0.025, 0.20), 0.0, [0.62, 0.14, 0.14]);
            push_entity_box(out, book_origin, left_rot, Vec3::new(-0.13, 0.03, 0.0), Vec3::new(0.12, 0.02, 0.18), 0.0, [0.95, 0.91, 0.78]);
            push_entity_box(out, book_origin, right_rot, Vec3::new(0.13, 0.03, 0.0), Vec3::new(0.12, 0.02, 0.18), 0.0, [0.95, 0.91, 0.78]);
            push_entity_box(out, book_origin, book_rot, Vec3::ZERO, Vec3::new(0.03, 0.035, 0.20), 0.0, [0.88, 0.74, 0.24]);
        }
        crate::block_entities::BlockEntityRenderInfo::SignPost { pos, yaw } => {
            let origin = Vec3::new(pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5);
            let rot_y = glam::Mat3::from_rotation_y(yaw);
            // Wooden post + oak sign plaque
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.34, 0.0), Vec3::new(0.05, 0.34, 0.05), 0.0, [0.46, 0.32, 0.16]);
            push_entity_box(out, origin, rot_y, Vec3::new(0.0, 0.84, 0.0), Vec3::new(0.46, 0.24, 0.04), 0.0, [0.66, 0.50, 0.28]);
        }
    }
}

fn append_dropped_item(out: &mut Vec<EntityVertex>, item: crate::drops::DroppedItemRender) {
    let rot_y = glam::Mat3::from_rotation_y(item.yaw);
    push_entity_box(
        out,
        item.pos,
        rot_y,
        Vec3::ZERO,
        Vec3::splat(0.14),
        0.0,
        item.color,
    );
}

fn append_arrow(out: &mut Vec<EntityVertex>, arrow: crate::projectiles::ArrowRender) {
    let dir = arrow.dir.normalize_or_zero();
    let forward = if dir.length_squared() < 0.001 { Vec3::NEG_Z } else { dir };
    let up_ref = if forward.y.abs() > 0.95 { Vec3::X } else { Vec3::Y };
    let right = up_ref.cross(forward).normalize_or_zero();
    let up = forward.cross(right).normalize_or_zero();
    let basis = glam::Mat3::from_cols(right, up, forward);
    // Wooden shaft
    push_entity_box(out, arrow.pos, basis, Vec3::ZERO, Vec3::new(0.025, 0.025, 0.34), 0.0, [0.56, 0.38, 0.18]);
    // Iron arrowhead tip
    push_entity_box(out, arrow.pos, basis, Vec3::new(0.0, 0.0, 0.36), Vec3::new(0.045, 0.045, 0.07), 0.0, [0.80, 0.82, 0.86]);
    // White feather fletching tail
    push_entity_box(out, arrow.pos, basis, Vec3::new(0.0, 0.0, -0.32), Vec3::new(0.07, 0.015, 0.09), 0.0, [0.94, 0.94, 0.96]);
    push_entity_box(out, arrow.pos, basis, Vec3::new(0.0, 0.0, -0.32), Vec3::new(0.015, 0.07, 0.09), 0.0, [0.94, 0.94, 0.96]);
}

/// Exact Mojang 64x64 skin/mob UV box unwrapper.
/// Returns `[u0, v0, u1, v1]` in normalized `0.0..1.0` UV space for each of the 6 faces:
/// `[0]=+X(Left), [1]=-X(Right), [2]=+Y(Top), [3]=-Y(Bottom), [4]=+Z(Front), [5]=-Z(Back)`.
fn moj_box_uvs_64(u: u32, v: u32, w: u32, h: u32, d: u32) -> [[f32; 4]; 6] {
    let f = |px: u32, py: u32, pw: u32, ph: u32| -> [f32; 4] {
        [px as f32 / 64.0, py as f32 / 64.0, (px + pw) as f32 / 64.0, (py + ph) as f32 / 64.0]
    };
    [
        f(u + d + w, v + d, d, h),     // +X
        f(u, v + d, d, h),             // -X
        f(u + d, v, w, d),             // +Y
        f(u + d + w, v, w, d),         // -Y
        f(u + d, v + d, w, h),         // +Z (Front face)
        f(u + d + w + d, v + d, w, h), // -Z (Back face)
    ]
}

#[allow(clippy::too_many_arguments)]
fn push_entity_box_ex(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
    face_uvs: [[f32; 4]; 6],
    tex_mode: u32,
    tex_id: u32,
) {
    let xform = |p: Vec3| origin + rot_y * (center + local_rot * p);
    let nform = |n: Vec3| (rot_y * (local_rot * n)).normalize().to_array();
    let (hx, hy, hz) = (half.x, half.y, half.z);
    let faces: [([Vec3; 4], Vec3); 6] = [
        ([Vec3::new( hx, -hy,  hz), Vec3::new( hx, -hy, -hz), Vec3::new( hx,  hy, -hz), Vec3::new( hx,  hy,  hz)], Vec3::X),
        ([Vec3::new(-hx, -hy, -hz), Vec3::new(-hx, -hy,  hz), Vec3::new(-hx,  hy,  hz), Vec3::new(-hx,  hy, -hz)], Vec3::NEG_X),
        ([Vec3::new(-hx,  hy,  hz), Vec3::new( hx,  hy,  hz), Vec3::new( hx,  hy, -hz), Vec3::new(-hx,  hy, -hz)], Vec3::Y),
        ([Vec3::new(-hx, -hy, -hz), Vec3::new( hx, -hy, -hz), Vec3::new( hx, -hy,  hz), Vec3::new(-hx, -hy,  hz)], Vec3::NEG_Y),
        ([Vec3::new(-hx, -hy,  hz), Vec3::new( hx, -hy,  hz), Vec3::new( hx,  hy,  hz), Vec3::new(-hx,  hy,  hz)], Vec3::Z),
        ([Vec3::new( hx, -hy, -hz), Vec3::new(-hx, -hy, -hz), Vec3::new(-hx,  hy, -hz), Vec3::new( hx,  hy, -hz)], Vec3::NEG_Z),
    ];
    for (fi, (pts, n)) in faces.iter().enumerate() {
        let wn = nform(*n);
        let wp = [xform(pts[0]).to_array(), xform(pts[1]).to_array(), xform(pts[2]).to_array(), xform(pts[3]).to_array()];
        let [u0, v0, u1, v1] = face_uvs[fi];
        // pts[0]=bottom-left, pts[1]=bottom-right, pts[2]=top-right, pts[3]=top-left
        let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
        for idx in [0, 1, 2, 0, 2, 3] {
            out.push(EntityVertex {
                pos: wp[idx],
                normal: wn,
                color,
                uv: uvs[idx],
                tex_mode,
                tex_id,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_entity_box_uv64(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
    arch_id: u32,
    box_uv: (u32, u32, u32, u32, u32),
) {
    let uvs = moj_box_uvs_64(box_uv.0, box_uv.1, box_uv.2, box_uv.3, box_uv.4);
    push_entity_box_ex(out, origin, rot_y, center, local_rot, half, color, uvs, 2, arch_id);
}

fn push_entity_box_rot(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    local_rot: glam::Mat3,
    half: Vec3,
    color: [f32; 3],
) {
    push_entity_box_ex(out, origin, rot_y, center, local_rot, half, color, [[0.0, 0.0, 1.0, 1.0]; 6], 0, 0);
}

fn push_entity_box(
    out: &mut Vec<EntityVertex>,
    origin: Vec3,
    rot_y: glam::Mat3,
    center: Vec3,
    half: Vec3,
    pitch_x: f32,
    color: [f32; 3],
) {
    let local_rot = glam::Mat3::from_rotation_x(pitch_x);
    push_entity_box_ex(out, origin, rot_y, center, local_rot, half, color, [[0.0, 0.0, 1.0, 1.0]; 6], 0, 0);
}

fn append_particle_cube(out: &mut Vec<EntityVertex>, pt: &crate::particles::Particle) {
    let s = pt.size * (pt.life / pt.max_life.max(0.01)).clamp(0.25, 1.0);
    push_entity_box(
        out,
        pt.pos,
        glam::Mat3::IDENTITY,
        Vec3::ZERO,
        Vec3::splat(s),
        0.0,
        pt.color,
    );
}

fn append_first_person_hand(
    out: &mut Vec<EntityVertex>,
    camera: &Camera,
    held: HeldItemRenderInfo,
) {
    let fwd = camera.forward().normalize();
    let right = camera.right().normalize();
    let up = right.cross(fwd).normalize();
    let basis = glam::Mat3::from_cols(right, up, -fwd);

    // Authentic Vanilla Minecraft swing curve: sin(sqrt(swing) * PI) + equip raise/lower drop
    let swing_arc = (held.swing_progress.clamp(0.0, 1.0).sqrt() * std::f32::consts::PI).sin();
    let equip_drop = (1.0 - held.equip_progress.clamp(0.0, 1.0)) * 0.28;
    let bob_x = (held.bob_phase * 0.5).cos() * 0.016;
    let bob_y = (held.bob_phase).sin().abs() * 0.018;

    let offset_cam = Vec3::new(
        0.27 + bob_x - swing_arc * 0.11,
        -0.23 - bob_y - equip_drop - swing_arc * 0.06,
        -0.44 + swing_arc * 0.09,
    );
    let world_origin = camera.pos + basis * offset_cam;
    let hand_rot = basis
        * glam::Mat3::from_rotation_y(-0.35 - swing_arc * 0.45)
        * glam::Mat3::from_rotation_x(-0.22 - swing_arc * 0.65);

    if !held.occupied {
        // Authentic 64x64 UV-mapped Steve right forearm (cyan sleeve cuff + skin hand)
        push_entity_box_uv64(
            out,
            world_origin,
            hand_rot,
            Vec3::new(0.02, -0.05, 0.04),
            glam::Mat3::from_rotation_x(-1.35),
            Vec3::new(0.055, 0.14, 0.055),
            [1.0, 1.0, 1.0],
            0,
            (40, 16, 4, 12, 4),
        );
    } else if held.is_tool {
        // Authentic Vanilla 3D extruded 16x16 tool/weapon (4 stacked depth slices + optional Enchantment Glint)
        let tool_rot = glam::Mat3::from_rotation_y(1.18) * glam::Mat3::from_rotation_z(-0.28);
        let mode = if held.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        let full = [[0.0, 0.0, 1.0, 1.0]; 6];
        for dz in [-0.010_f32, -0.0033, 0.0033, 0.010] {
            let slice_off = tool_rot * Vec3::new(0.0, 0.0, dz);
            push_entity_box_ex(
                out,
                world_origin,
                hand_rot,
                Vec3::new(0.0, 0.02, -0.02) + slice_off,
                tool_rot,
                Vec3::new(0.11, 0.11, 0.0035),
                held.tint,
                full,
                mode,
                held.tile_idx,
            );
        }
    } else {
        // Authentic 6-face Vanilla atlas-textured 3D held miniature block (+ optional Enchantment Glint)
        let mode = if held.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        push_entity_box_ex(
            out,
            world_origin,
            hand_rot,
            Vec3::ZERO,
            glam::Mat3::IDENTITY,
            Vec3::splat(0.085),
            held.tint,
            [[0.0, 0.0, 1.0, 1.0]; 6],
            mode,
            held.tile_idx,
        );
    }

    // Authentic Vanilla Java first-person bottom-left off-hand item (torch / shield / block)
    if held.offhand.occupied {
        let oh = held.offhand;
        let oh_offset = Vec3::new(-0.27 - bob_x, -0.24 - bob_y, -0.44);
        let oh_origin = camera.pos + basis * oh_offset;
        let oh_rot = basis
            * glam::Mat3::from_rotation_y(0.32)
            * glam::Mat3::from_rotation_x(-0.18);
        let mode = if oh.enchanted { 1u32 | 0x10u32 } else { 1u32 };
        if oh.is_shield {
            // Vanilla oak plank shield body + iron rim bands
            push_entity_box(
                out,
                oh_origin,
                oh_rot,
                Vec3::new(-0.02, -0.02, 0.02),
                Vec3::new(0.11, 0.19, 0.016),
                0.0,
                [0.64, 0.49, 0.29],
            );
            push_entity_box(
                out,
                oh_origin,
                oh_rot,
                Vec3::new(-0.02, 0.17, 0.02),
                Vec3::new(0.125, 0.022, 0.020),
                0.0,
                [0.70, 0.72, 0.75],
            );
            push_entity_box(
                out,
                oh_origin,
                oh_rot,
                Vec3::new(-0.02, -0.21, 0.02),
                Vec3::new(0.125, 0.022, 0.020),
                0.0,
                [0.70, 0.72, 0.75],
            );
        } else if oh.is_tool {
            let tool_rot = glam::Mat3::from_rotation_y(-1.18) * glam::Mat3::from_rotation_z(0.24);
            let full = [[0.0, 0.0, 1.0, 1.0]; 6];
            for dz in [-0.010_f32, -0.0033, 0.0033, 0.010] {
                let slice_off = tool_rot * Vec3::new(0.0, 0.0, dz);
                push_entity_box_ex(
                    out,
                    oh_origin,
                    oh_rot,
                    Vec3::new(0.0, 0.02, -0.02) + slice_off,
                    tool_rot,
                    Vec3::new(0.105, 0.105, 0.0035),
                    oh.tint,
                    full,
                    mode,
                    oh.tile_idx,
                );
            }
        } else {
            push_entity_box_ex(
                out,
                oh_origin,
                oh_rot,
                Vec3::ZERO,
                glam::Mat3::IDENTITY,
                Vec3::splat(0.082),
                oh.tint,
                [[0.0, 0.0, 1.0, 1.0]; 6],
                mode,
                oh.tile_idx,
            );
        }
    }
}

fn append_rain_streak(out: &mut Vec<EntityVertex>, pos: Vec3) {
    push_entity_box(
        out,
        pos,
        glam::Mat3::IDENTITY,
        Vec3::ZERO,
        Vec3::new(0.014, 0.34, 0.014),
        0.0,
        [0.62, 0.78, 0.96],
    );
}

fn create_hdr_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rustcraft-hdr-color"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HDR_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_post_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    hdr_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rustcraft-post-bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(hdr_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn build_post_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-post-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("post_vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("post_fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}


fn create_taa_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    curr_hdr_view: &wgpu::TextureView,
    history_hdr_view: &wgpu::TextureView,
    curr_depth_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rustcraft-taa-bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(curr_hdr_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(history_hdr_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(curr_depth_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn build_taa_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-taa-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("taa_vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("taa_fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}
