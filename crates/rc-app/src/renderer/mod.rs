use std::sync::Arc;

use glam::{Mat4, Vec3};
use rc_mesh::SectionMesh;
use rc_world::SectionPos;
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::assets::{ATLAS_COLS, VanillaAtlas};
use crate::camera::Camera;
use crate::entity_meshes::{
    append_arrow, append_block_entity, append_dropped_item, append_first_person_hand,
    append_particle_cube, append_rain_streak, append_voxel_humanoid, push_entity_box,
    push_entity_box_ex, push_entity_sprite_slice,
};

pub(super) const SHADOW_MAP_SIZE: u32 = 2048;
pub(super) const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

fn hash_shader_sources(world_wgsl: &str, post_wgsl: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in world_wgsl.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h ^= 0xFF;
    h = h.wrapping_mul(0x0000_0100_0000_01B3);
    for &b in post_wgsl.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

/// Extract a 16×16 RGBA tile from the loaded Vanilla atlas and run `rc_mesh::item_model`
/// greedy-merged 3D voxel extrusion (cached once per `tile_idx` on `WorldRenderer`).
fn extrude_atlas_tile(
    atlas_rgba: &[u8],
    atlas_width: u32,
    atlas_height: u32,
    tile_idx: u32,
) -> Vec<rc_mesh::item_model::ItemMeshQuad> {
    const TILE_PX: u32 = 16;
    let col = tile_idx % ATLAS_COLS;
    let row = tile_idx / ATLAS_COLS;
    let x0 = col.saturating_mul(TILE_PX);
    let y0 = row.saturating_mul(TILE_PX);
    if x0 + TILE_PX > atlas_width || y0 + TILE_PX > atlas_height {
        return Vec::new();
    }
    let mut tile = vec![0u8; (TILE_PX * TILE_PX * 4) as usize];
    let row_stride = (atlas_width * 4) as usize;
    for py in 0..TILE_PX {
        let src_off = ((y0 + py) as usize) * row_stride + (x0 as usize) * 4;
        let dst_off = (py * TILE_PX * 4) as usize;
        let len = (TILE_PX * 4) as usize;
        if src_off + len <= atlas_rgba.len() {
            tile[dst_off..dst_off + len].copy_from_slice(&atlas_rgba[src_off..src_off + len]);
        }
    }
    rc_mesh::item_model::extrude_item_texture_rgba(TILE_PX, TILE_PX, &tile).unwrap_or_default()
}


mod hud_geom;
mod pipelines;
mod types;

pub use hud_geom::{
    push_inventory_item_icon, push_isometric_block_icon, push_official_button_9slice,
    push_tex_rect_uv, push_tiled_gui_sprite, push_tiled_gui_sprite_clipped_x,
};
pub(crate) use hud_geom::push_tex_rect;
pub use types::{
    EntityRenderInfo, HeldItemRenderInfo, HotbarIcon, HudTexVertex, HudVertex, OffhandRenderInfo,
    UiOverlayData,
};
pub(crate) use types::EntityVertex;

use hud_geom::{append_touch_hud, build_hud_geometry, build_outline_lines};
use pipelines::{
    build_entity_pipeline, build_hud_pipeline, build_hud_tex_pipeline, build_line_pipeline,
    build_pipeline, build_post_pipeline, build_shadow_pipeline, build_sky_pipeline,
    build_taa_pipeline, create_depth_view, create_hdr_view, create_post_bind_group,
    create_taa_bind_group, select_present_mode,
};
use types::{
    GpuGlobals, GpuSectionEntry, LineVertex,
    PostUniform, TemporalUniform,
};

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
    paperdoll_pipeline: wgpu::RenderPipeline,
    hud_tex_pipeline: wgpu::RenderPipeline,
    hdr_view: wgpu::TextureView,
    history_views: [wgpu::TextureView; 2],
    taa_pipeline: wgpu::RenderPipeline,
    taa_bgl: wgpu::BindGroupLayout,
    taa_uniform_buf: wgpu::Buffer,
    taa_bind_groups: [wgpu::BindGroup; 2],
    post_pipeline: wgpu::RenderPipeline,
    shader_source_hash: u64,
    post_bgl: wgpu::BindGroupLayout,
    post_sampler: wgpu::Sampler,
    post_uniform_buf: wgpu::Buffer,
    post_bind_group: wgpu::BindGroup,
    post_history_bind_groups: [wgpu::BindGroup; 2],
    global_uniform_buf: wgpu::Buffer,
    paperdoll_uniform_buf: wgpu::Buffer,
    shadow_bind_group: wgpu::BindGroup,
    main_bind_group: wgpu::BindGroup,
    paperdoll_bind_group: wgpu::BindGroup,
    sections: std::collections::HashMap<SectionPos, GpuSectionEntry>,
    atlas_rgba: Vec<u8>,
    extruded_item_cache: std::cell::RefCell<std::collections::HashMap<u32, Vec<rc_mesh::item_model::ItemMeshQuad>>>,
    render_meta: [u32; 4],
    destroy_stages: [u32; 10],
}

struct PanoramaGpu {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniform_buf: wgpu::Buffer,
}

const PANORAMA_WGSL: &str = r#"
struct PanoUniform {
    params: vec4<f32>, // x = elapsed_secs, y = aspect, z = blur_amount (0..1), w = unused
};
@group(0) @binding(0) var<uniform> pano: PanoUniform;
@group(0) @binding(1) var pano_cube: texture_cube<f32>;
@group(0) @binding(2) var pano_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn panorama_vs(@builtin(vertex_index) vid: u32) -> VsOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(pts[vid], 0.0, 1.0);
    out.ndc = pts[vid];
    return out;
}

fn dir_for_ndc(ndc: vec2<f32>, aspect: f32, yaw: f32, pitch: f32) -> vec3<f32> {
    // 85-deg vertical FOV matching Vanilla Minecraft title panorama
    let tan_half_fov = 0.91633;
    let d0 = normalize(vec3<f32>(ndc.x * aspect * tan_half_fov, ndc.y * tan_half_fov, 1.0));
    let cp = cos(pitch);
    let sp = sin(pitch);
    let d1 = vec3<f32>(d0.x, d0.y * cp - d0.z * sp, d0.y * sp + d0.z * cp);
    let cy = cos(yaw);
    let sy = sin(yaw);
    return vec3<f32>(d1.x * cy + d1.z * sy, d1.y, -d1.x * sy + d1.z * cy);
}

@fragment
fn panorama_fs(in: VsOut) -> @location(0) vec4<f32> {
    let t = pano.params.x;
    let aspect = max(pano.params.y, 0.5);
    let blur = pano.params.z;
    // Calm Vanilla Minecraft title panorama drift (~1 revolution per 4.5 minutes)
    let yaw = t * 0.022;
    let pitch = sin(t * 0.04) * 0.025 - 0.04;

    if (blur < 0.05) {
        let dir = dir_for_ndc(in.ndc, aspect, yaw, pitch);
        return vec4<f32>(textureSample(pano_cube, pano_sampler, dir).rgb, 1.0);
    }

    // Silky 25-tap (5x5) Gaussian frosted-glass blur for 26.4.1 submenus
    let step_r = 0.0062 * blur;
    var acc = vec3<f32>(0.0);
    var wsum = 0.0;
    for (var ix = -2; ix <= 2; ix = ix + 1) {
        for (var iy = -2; iy <= 2; iy = iy + 1) {
            let dist2 = f32(ix * ix + iy * iy);
            let w = exp(-dist2 * 0.28);
            let off = vec2<f32>(f32(ix) * step_r / aspect, f32(iy) * step_r);
            let dir = dir_for_ndc(in.ndc + off, aspect, yaw, pitch);
            acc = acc + textureSample(pano_cube, pano_sampler, dir).rgb * w;
            wsum = wsum + w;
        }
    }
    return vec4<f32>(acc / wsum, 1.0);
}
"#;

/// Persistent grow-only GPU vertex buffer that reuses VRAM across frames via `queue.write_buffer`,
/// eliminating per-frame `device.create_buffer_init` allocations and driver churn.
struct DynamicVertexBuffer {
    label: &'static str,
    buf: Option<wgpu::Buffer>,
    capacity_bytes: u64,
}

impl DynamicVertexBuffer {
    fn new(label: &'static str) -> Self {
        Self { label, buf: None, capacity_bytes: 0 }
    }

    /// Upload `data` into the persistent GPU buffer, growing geometrically only when capacity is exceeded.
    /// Returns the vertex count (`0` if empty).
    fn upload<T: bytemuck::Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[T]) -> u32 {
        if data.is_empty() {
            return 0;
        }
        let raw: &[u8] = bytemuck::cast_slice(data);
        let needed = raw.len() as u64;
        if needed > self.capacity_bytes || self.buf.is_none() {
            let cap = needed.next_power_of_two().max(4096);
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
    fn slice_for<T>(&self, count: u32) -> Option<wgpu::BufferSlice<'_>> {
        if count == 0 {
            return None;
        }
        let bytes = (count as u64) * (std::mem::size_of::<T>() as u64);
        self.buf.as_ref().map(|b| b.slice(0..bytes))
    }
}

/// Reusable per-frame CPU + GPU scratch buffers owned by `GpuRenderer`.
struct FrameScratch {
    entity_verts: Vec<EntityVertex>,
    hand_verts: Vec<EntityVertex>,
    line_verts: Vec<LineVertex>,
    dbg_pts: Vec<[f32; 3]>,
    hud_top_verts: Vec<HudVertex>,
    doll_verts: Vec<EntityVertex>,
    entity_vb: DynamicVertexBuffer,
    hand_vb: DynamicVertexBuffer,
    line_vb: DynamicVertexBuffer,
    hud_vb: DynamicVertexBuffer,
    hud_tex_vb: DynamicVertexBuffer,
    hud_top_vb: DynamicVertexBuffer,
    crosshair_vb: DynamicVertexBuffer,
    doll_vb: DynamicVertexBuffer,
}

impl FrameScratch {
    fn new() -> Self {
        Self {
            entity_verts: Vec::with_capacity(2048),
            hand_verts: Vec::with_capacity(256),
            line_verts: Vec::with_capacity(256),
            dbg_pts: Vec::with_capacity(256),
            hud_top_verts: Vec::with_capacity(1024),
            doll_verts: Vec::with_capacity(512),
            entity_vb: DynamicVertexBuffer::new("voxel-entities-and-particles"),
            hand_vb: DynamicVertexBuffer::new("first-person-hand"),
            line_vb: DynamicVertexBuffer::new("target-and-entity-lines"),
            hud_vb: DynamicVertexBuffer::new("hud-verts"),
            hud_tex_vb: DynamicVertexBuffer::new("hud-tex-verts"),
            hud_top_vb: DynamicVertexBuffer::new("hud-top-verts"),
            crosshair_vb: DynamicVertexBuffer::new("crosshair-invert-vb"),
            doll_vb: DynamicVertexBuffer::new("rustcraft-paperdoll-3d-vb"),
        }
    }

    fn begin_frame(&mut self) {
        self.entity_verts.clear();
        self.hand_verts.clear();
        self.line_verts.clear();
        self.dbg_pts.clear();
        self.hud_top_verts.clear();
        self.doll_verts.clear();
        // Periodically cap outlier spikes so transient bursts never stay pinned in RAM.
        if self.entity_verts.capacity() > 262_144 {
            self.entity_verts.shrink_to(32_768);
        }
        if self.hud_top_verts.capacity() > 65_536 {
            self.hud_top_verts.shrink_to(8_192);
        }
    }
}

pub struct GpuRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    present_modes: Vec<wgpu::PresentMode>,
    upscaler: crate::upscaler::UpscalerMode,
    render_width: u32,
    render_height: u32,
    depth_view: wgpu::TextureView,
    hand_depth_view: wgpu::TextureView,
    paperdoll_depth_view: wgpu::TextureView,
    frame_index: u64,
    prev_view_proj: Mat4,
    history_valid: bool,
    history_idx: usize,
    hud_pipeline: wgpu::RenderPipeline,
    crosshair_pipeline: wgpu::RenderPipeline,
    hud_shader: wgpu::ShaderModule,
    world: Option<WorldGpu>,
    panorama: Option<PanoramaGpu>,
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
    scratch: FrameScratch,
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

        let present_modes = caps.present_modes.clone();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: select_present_mode(&present_modes, true),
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
        let paperdoll_depth_view = create_depth_view(&device, config.width, config.height);
        let hud_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-hud-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../hud.wgsl").into()),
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
            present_modes,
            upscaler: crate::upscaler::UpscalerMode::Off,
            render_width,
            render_height,
            depth_view,
            hand_depth_view,
            paperdoll_depth_view,
            frame_index: 0,
            prev_view_proj: Mat4::IDENTITY,
            history_valid: false,
            history_idx: 0,
            hud_pipeline,
            crosshair_pipeline,
            hud_shader,
            world: None,
            panorama: None,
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
            scratch: FrameScratch::new(),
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
            world.paperdoll_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rustcraft-paperdoll-bg"),
                layout: &world.main_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: world.paperdoll_uniform_buf.as_entire_binding(),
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
        world.atlas_rgba = atlas.rgba.clone();
        world.extruded_item_cache.borrow_mut().clear();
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

    /// Upload official `panorama_0..5.png` cubemap faces loaded from `assets/minecraft.jar`.
    pub fn set_vanilla_panorama(&mut self, pano: &crate::assets::VanillaPanorama) {
        let device = &self.device;
        let queue = &self.queue;
        let size = pano.size;
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rustcraft-vanilla-panorama-cube"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        // Map Mojang panorama_0..5 (0=+Z front, 1=+X right, 2=-Z back, 3=-X left, 4=+Y top, 5=-Y bottom)
        // to WebGPU cubemap layers (+X=0, -X=1, +Y=2, -Y=3, +Z=4, -Z=5).
        let cube_map: [(u32, usize); 6] = [
            (0, 1), // +X <- panorama_1 (right)
            (1, 3), // -X <- panorama_3 (left)
            (2, 4), // +Y <- panorama_4 (top)
            (3, 5), // -Y <- panorama_5 (bottom)
            (4, 0), // +Z <- panorama_0 (front)
            (5, 2), // -Z <- panorama_2 (back)
        ];
        for (layer, face_idx) in cube_map {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                    aspect: wgpu::TextureAspect::All,
                },
                &pano.faces[face_idx],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size * 4),
                    rows_per_image: Some(size),
                },
                wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
            );
        }

        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-panorama-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-panorama-uniform"),
            contents: bytemuck::cast_slice(&[0.0f32, 16.0 / 9.0, 0.0, 0.0]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-panorama-bgl"),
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
                        view_dimension: wgpu::TextureViewDimension::Cube,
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
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rustcraft-panorama-bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-panorama-shader"),
            source: wgpu::ShaderSource::Wgsl(PANORAMA_WGSL.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-panorama-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rustcraft-panorama-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("panorama_vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("panorama_fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.config.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        self.panorama = Some(PanoramaGpu {
            pipeline,
            bind_group,
            uniform_buf,
        });
        println!("[panorama] uploaded official 6-face {}x{} vanilla title panorama", size, size);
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
        let steve_skin_base = atlas.tile_index.get("entity/steve_skin_base").copied().unwrap_or(0);
        let render_meta = [ATLAS_COLS, 0, steve_skin_base, c.stone];
        let destroy_stages = c.destroy_stages;

        let init_globals = GpuGlobals {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0; 4],
            sun_dir_time: [0.45, 0.80, 0.35, 0.0],
            render_meta,
            bsl_params: [1.0, 0.0, 0.0, 1.05],
            weather_params: [0.0; 4],
            break_block: [0.0; 4],
            biome_sky_color: [0.0; 4],
            biome_fog_color: [0.0; 4],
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
        let paperdoll_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-paperdoll-globals"),
            contents: bytemuck::bytes_of(&GpuGlobals {
                view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos: [0.0, 1.0, 3.0, 0.0],
                sun_dir_time: [0.42, 0.72, 0.56, 0.0],
                render_meta,
                bsl_params: [0.0; 4],
                weather_params: [0.0; 4],
                break_block: [0.0; 4],
                biome_sky_color: [0.47, 0.65, 1.0, 1.0],
                biome_fog_color: [0.75, 0.85, 1.0, 1.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let paperdoll_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rustcraft-paperdoll-bg"),
            layout: &main_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: paperdoll_uniform_buf.as_entire_binding(),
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
        let paperdoll_pipeline = build_entity_pipeline(device, &main_layout, &self.hud_shader, format);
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
            source: wgpu::ShaderSource::Wgsl(include_str!("../temporal.wgsl").into()),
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
            paperdoll_pipeline,
            hud_tex_pipeline,
            hdr_view,
            history_views,
            taa_pipeline,
            taa_bgl,
            taa_uniform_buf,
            taa_bind_groups,
            post_pipeline,
            shader_source_hash: hash_shader_sources(&shader_pack.world_wgsl(), &shader_pack.post_wgsl()),
            post_bgl,
            post_sampler,
            post_uniform_buf,
            post_bind_group,
            post_history_bind_groups,
            global_uniform_buf,
            paperdoll_uniform_buf,
            shadow_bind_group,
            main_bind_group,
            paperdoll_bind_group,
            sections: std::collections::HashMap::new(),
            atlas_rgba: atlas.rgba.clone(),
            extruded_item_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
            render_meta,
            destroy_stages,
        });
        self.upload_meshes(meshes);
    }

    /// Hot-reload the 3D world, shadow, sky, water & post-process GPU pipelines
    /// from any built-in or external `ShaderPack` at runtime.
    /// Skips recompilation (0ms switch) when WGSL sources are unchanged, and uses a
    /// `wgpu` validation error scope so broken external shader packs never crash the client.
    pub fn apply_shader_pack(&mut self, shader_pack: &dyn crate::shaders::ShaderPack) -> Result<(), String> {
        let Some(world) = self.world.as_mut() else {
            return Ok(());
        };
        let world_wgsl = shader_pack.world_wgsl();
        let post_wgsl = shader_pack.post_wgsl();
        let src_hash = hash_shader_sources(&world_wgsl, &post_wgsl);
        if src_hash == world.shader_source_hash {
            return Ok(());
        }
        self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let world_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-world-shader-reloaded"),
            source: wgpu::ShaderSource::Wgsl(world_wgsl),
        });
        let post_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-post-shader-reloaded"),
            source: wgpu::ShaderSource::Wgsl(post_wgsl),
        });
        let shadow_pipeline = build_shadow_pipeline(&self.device, &world.shadow_layout, &world_shader);
        let sky_pipeline = build_sky_pipeline(&self.device, &world.main_layout, &world_shader, HDR_FORMAT);
        let opaque_pipeline = build_pipeline(
            &self.device,
            &world.main_layout,
            &world_shader,
            HDR_FORMAT,
            "rustcraft-opaque-pipeline",
            wgpu::BlendState::REPLACE,
            true,
            Some(wgpu::Face::Back),
        );
        let water_pipeline = build_pipeline(
            &self.device,
            &world.main_layout,
            &world_shader,
            HDR_FORMAT,
            "rustcraft-water-pipeline",
            wgpu::BlendState::ALPHA_BLENDING,
            false,
            None,
        );
        let post_pipeline = build_post_pipeline(
            &self.device,
            &world.post_layout,
            &post_shader,
            self.config.format,
        );
        if let Some(err) = pollster::block_on(self.device.pop_error_scope()) {
            return Err(format!("WGSL validation failed: {err}"));
        }
        world.shadow_pipeline = shadow_pipeline;
        world.sky_pipeline = sky_pipeline;
        world.opaque_pipeline = opaque_pipeline;
        world.water_pipeline = water_pipeline;
        world.post_pipeline = post_pipeline;
        world.shader_source_hash = src_hash;
        Ok(())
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
        let wrapped = meshes.into_iter().map(|(p, m)| (p, m, None)).collect();
        self.upload_meshes_with_biomes(wrapped);
    }

    /// Replace the entire per-section GPU cache (used on world load / dimension switch / clear).
    pub fn upload_meshes_with_biomes(
        &mut self,
        meshes: Vec<(SectionPos, SectionMesh, Option<([f32; 3], [f32; 3], [f32; 3])>)>,
    ) {
        let Some(world) = self.world.as_mut() else {
            self.section_count = meshes.len();
            return;
        };
        world.sections.clear();
        let mut total_bytes = 0usize;
        for (pos, mesh, biome_tints) in meshes {
            if let Some(entry) = GpuSectionEntry::from_mesh(&self.device, pos, &mesh, biome_tints) {
                total_bytes += entry.vbo_bytes();
                world.sections.insert(pos, entry);
            }
        }
        self.section_count = world.sections.len();
        self.mega_vbo_bytes = total_bytes;
    }

    /// O(1) incremental GPU upload for a single modified/streamed section (Sodium-style).
    pub fn upsert_section_mesh(
        &mut self,
        pos: SectionPos,
        mesh: &SectionMesh,
        biome_tints: Option<([f32; 3], [f32; 3], [f32; 3])>,
    ) {
        let Some(world) = self.world.as_mut() else {
            return;
        };
        if let Some(old) = world.sections.remove(&pos) {
            self.mega_vbo_bytes = self.mega_vbo_bytes.saturating_sub(old.vbo_bytes());
        }
        if let Some(entry) = GpuSectionEntry::from_mesh(&self.device, pos, mesh, biome_tints) {
            self.mega_vbo_bytes += entry.vbo_bytes();
            world.sections.insert(pos, entry);
        }
        self.section_count = world.sections.len();
    }

    /// O(1) VRAM reclamation for a single emptied/unloaded section.
    #[allow(dead_code)]
    pub fn remove_section_mesh(&mut self, pos: SectionPos) {
        let Some(world) = self.world.as_mut() else {
            return;
        };
        if let Some(old) = world.sections.remove(&pos) {
            self.mega_vbo_bytes = self.mega_vbo_bytes.saturating_sub(old.vbo_bytes());
            self.section_count = world.sections.len();
        }
    }

    /// Reclaim GPU buffers for unloaded chunk columns without touching remaining sections.
    pub fn remove_chunk_columns(&mut self, cols: &std::collections::HashSet<(i32, i32)>) {
        if cols.is_empty() {
            return;
        }
        let Some(world) = self.world.as_mut() else {
            return;
        };
        let mut reclaimed = 0usize;
        world.sections.retain(|sp, entry| {
            if cols.contains(&(sp.x, sp.z)) {
                reclaimed += entry.vbo_bytes();
                false
            } else {
                true
            }
        });
        self.mega_vbo_bytes = self.mega_vbo_bytes.saturating_sub(reclaimed);
        self.section_count = world.sections.len();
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
        self.paperdoll_depth_view = create_depth_view(&self.device, self.config.width, self.config.height);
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

    pub fn set_vsync(&mut self, vsync: bool) {
        let next = select_present_mode(&self.present_modes, vsync);
        if self.config.present_mode != next {
            self.config.present_mode = next;
            if self.config.width > 0 && self.config.height > 0 {
                self.surface.configure(&self.device, &self.config);
            }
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

        // Full 360-degree day/night orbit centered on the player (texel-snapped to eliminate shadow shimmer).
        let sun_dir = Vec3::new(sun_angle.cos() * 0.92, sun_angle.sin(), 0.38).normalize();
        let shadow_half = 105.0_f32;
        let texel_world = (shadow_half * 2.0) / 2048.0;
        let raw_center = Vec3::new(cam.x, cam.y, cam.z);
        let base_view = Mat4::look_at_rh(raw_center + sun_dir * 130.0, raw_center, Vec3::Y);
        let center_ls = base_view.transform_point3(raw_center);
        let snapped_ls = Vec3::new(
            (center_ls.x / texel_world).floor() * texel_world,
            (center_ls.y / texel_world).floor() * texel_world,
            center_ls.z,
        );
        let center = base_view.inverse().transform_point3(snapped_ls);
        let light_view = Mat4::look_at_rh(center + sun_dir * 130.0, center, Vec3::Y);
        let light_proj = Mat4::orthographic_rh(-shadow_half, shadow_half, -shadow_half, shadow_half, 10.0, 280.0);
        let light_view_proj = light_proj * light_view;

        let globals = GpuGlobals {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            camera_pos: [cam.x, cam.y, cam.z, overlay.camera_sky_exposure],
            sun_dir_time: [sun_dir.x, sun_dir.y, sun_dir.z, elapsed_secs],
            render_meta: [
                world.render_meta[0],
                (overlay.dimension_id & 0xFF)
                    | ((overlay.sodium_video.clouds as u32 & 0x3) << 8)
                    | ((overlay.sodium_video.hide_sky_flashes as u32) << 10)
                    | (((overlay.hand_light_level as u32) & 0xF) << 16)
                    | ((overlay.hand_light_soul as u32) << 20),
                world.render_meta[2],
                world.render_meta[3],
            ],
            bsl_params: overlay.shader_params.world_params,
            weather_params: [
                overlay.rain_strength,
                overlay.thunder_flash,
                overlay.break_progress,
                (overlay.moon_phase % 8) as f32,
            ],
            break_block: match overlay.break_block {
                Some([bx, by, bz]) if overlay.break_progress > 0.01 => {
                    let stage = (overlay.break_progress.clamp(0.0, 0.999) * 10.0) as usize;
                    let tile = world.destroy_stages[stage.min(9)];
                    let code = if tile > 0 { (tile + 2) as f32 } else { 1.0 };
                    [bx as f32, by as f32, bz as f32, code]
                }
                _ => [0.0, 0.0, 0.0, 0.0],
            },
            biome_sky_color: overlay.biome_sky_color,
            biome_fog_color: overlay.biome_fog_color,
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
            params: [
                overlay.shader_params.post_params[0],
                overlay.shader_params.post_params[1],
                overlay.shader_params.post_params[2],
                if overlay.sodium_video.show_vignette { overlay.shader_params.post_params[3] } else { 0.0 },
            ],
            texel_size: [
                1.0 / post_w as f32,
                1.0 / post_h as f32,
                if self.upscaler.is_active() { 1.0 } else { 0.0 },
                self.upscaler.rcas_sharpness(),
            ],
        };
        self.queue
            .write_buffer(&world.post_uniform_buf, 0, bytemuck::bytes_of(&post_u));

        self.scratch.begin_frame();
        let line_verts = &mut self.scratch.line_verts;
        if let Some((blk, aabb)) = target_block {
            line_verts.extend_from_slice(&build_outline_lines(blk, aabb));
        }
        let mut entity_verts = std::mem::take(&mut self.scratch.entity_verts);
        let needed_ent = entities.len() * 216 + particles.len() * 36 + rain_drops.len() * 36;
        if entity_verts.capacity() < needed_ent {
            entity_verts.reserve(needed_ent - entity_verts.len());
        }
        for ent in entities {
            if (ent.metadata_flags & 0x20) != 0 {
                continue; // Vanilla Invisible entity flag
            }
            append_voxel_humanoid(&mut entity_verts, ent);
            let origin = Vec3::new(ent.pos[0] as f32, ent.pos[1] as f32, ent.pos[2] as f32);
            let rot_y = glam::Mat3::from_rotation_y(-ent.yaw.to_radians());
            // Skip opaque box contact shadow (Vanilla uses soft alpha-blended radial decal, not a solid gray slab)
            // Vanilla On-Fire flames (0x01)
            if (ent.metadata_flags & 0x01) != 0 {
                push_entity_box(&mut entity_verts, origin, rot_y, Vec3::new(0.0, 0.90, 0.0), Vec3::new(0.36, 0.55, 0.36), 0.0, [1.0, 0.46, 0.08]);
            }
            // Vanilla Glowing outline accent (0x40)
            if (ent.metadata_flags & 0x40) != 0 {
                push_entity_box(&mut entity_verts, origin, rot_y, Vec3::new(0.0, 1.88, 0.0), Vec3::new(0.26, 0.03, 0.26), 0.0, [1.0, 0.96, 0.72]);
            }
            // Held main-hand item in third-person (local player renders actual atlas-textured 3D tool/torch/block)
            if camera.perspective != crate::camera::CameraPerspective::FirstPerson && ent.entity_type == 161 && held_item.occupied {
                let yaw_m = glam::Mat3::from_rotation_y(ent.yaw);
                let mode = if held_item.enchanted { 1u32 | 0x10u32 } else { 1u32 };
                if held_item.is_tool {
                    let tp_rot = glam::Mat3::from_rotation_y(std::f32::consts::FRAC_PI_2)
                        * glam::Mat3::from_rotation_z(-0.42);
                    for dz in [-0.008_f32, -0.004, 0.0, 0.004, 0.008] {
                        let off = tp_rot * Vec3::new(0.0, 0.0, dz);
                        push_entity_sprite_slice(
                            &mut entity_verts,
                            origin,
                            yaw_m,
                            Vec3::new(-0.36, 0.78, 0.30) + off,
                            tp_rot,
                            0.24,
                            0.24,
                            held_item.tint,
                            mode,
                            held_item.tile_idx,
                        );
                    }
                } else {
                    let blk_rot = glam::Mat3::from_rotation_y(0.65) * glam::Mat3::from_rotation_x(0.35);
                    push_entity_box_ex(
                        &mut entity_verts,
                        origin,
                        yaw_m,
                        Vec3::new(-0.36, 0.72, 0.24),
                        blk_rot,
                        Vec3::splat(0.145),
                        held_item.tint,
                        [[0.0, 0.0, 1.0, 1.0]; 6],
                        mode,
                        held_item.tile_idx,
                    );
                }
            } else if ent.equipment[0] > 0 {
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
        let cam_fwd = camera.forward();
        for pt in particles {
            // 1.21.9: Cull particles outside player's view frustum/range
            if !crate::particles::ParticleStore::is_particle_in_view(pt.pos, camera.pos, cam_fwd, 64.0) {
                continue;
            }
            append_particle_cube(&mut entity_verts, pt);
        }
        let max_weather_sq = (overlay.sodium_video.weather_radius.max(3) as f32 * 2.5).powi(2);
        for &drop_pos in rain_drops {
            // 1.21.11: Weather Effect Radius culling
            if (drop_pos - camera.pos).length_squared() > max_weather_sq {
                continue;
            }
            append_rain_streak(&mut entity_verts, drop_pos);
        }
        let entity_count = self.scratch.entity_vb.upload(&self.device, &self.queue, &entity_verts);
        self.scratch.entity_verts = entity_verts;

        let show_in_game_hud = matches!(
            overlay.screen,
            crate::ui::ScreenState::InGame | crate::ui::ScreenState::Chat
        ) && !(overlay.hide_hud && overlay.screen == crate::ui::ScreenState::InGame);
        let is_first_person = camera.perspective == crate::camera::CameraPerspective::FirstPerson;
        if show_in_game_hud && is_first_person {
            let mut cache_borrow = world.extruded_item_cache.borrow_mut();
            let extruded_ref = if held_item.occupied && held_item.is_tool {
                let tid = held_item.tile_idx;
                let w = world.atlas_width;
                let h = world.atlas_height;
                let rgba = &world.atlas_rgba;
                let quads = cache_borrow
                    .entry(tid)
                    .or_insert_with(|| extrude_atlas_tile(rgba, w, h, tid));
                if quads.is_empty() { None } else { Some(quads.as_slice()) }
            } else {
                None
            };
            append_first_person_hand(&mut self.scratch.hand_verts, camera, held_item, extruded_ref);
        }
        let hand_count = self.scratch.hand_vb.upload(&self.device, &self.queue, &self.scratch.hand_verts);
        {
            let dbg_pts = &mut self.scratch.dbg_pts;
            if overlay.debug_chunk_borders {
                crate::debug_overlays::append_chunk_borders(dbg_pts, camera.pos.to_array());
            }
            if overlay.debug_hitboxes && !overlay.hitbox_entities.is_empty() {
                crate::debug_overlays::append_entity_hitboxes(dbg_pts, overlay.hitbox_entities);
            }
            overlay.world_border.append_border_lines(dbg_pts, camera.pos.to_array());
            if !overlay.remote_block_cracks.is_empty() {
                crate::debug_overlays::append_block_crack_wireframes(dbg_pts, overlay.remote_block_cracks);
            }
            for &p in dbg_pts.iter() {
                self.scratch.line_verts.push(LineVertex { pos: p });
            }
        }
        let line_count = self.scratch.line_vb.upload(&self.device, &self.queue, &self.scratch.line_verts);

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
                overlay.screen == crate::ui::ScreenState::InGame && overlay.sleeping_fade < 0.05 && is_first_person,
                overlay.ui_theme,
            )
        } else {
            (Vec::new(), Vec::with_capacity(512), Vec::with_capacity(256))
        };
        let mut hud_top_verts = std::mem::take(&mut self.scratch.hud_top_verts);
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
                &mut hud_tex_verts,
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
                overlay.control_settings.main_hand_left,
                overlay.screen_filters.powder_snow_freeze,
                elapsed_secs,
            );
            crate::ui::hud::append_locator_bar(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                camera.pos.to_array(),
                camera.yaw,
                overlay.nametags,
            );
            crate::ui::hud::append_status_effects(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                &overlay.inventory.effects,
                elapsed_secs,
                overlay.ui_theme,
            );
            crate::ui::hud::append_chat_overlay_configured(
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
                crate::ui::hud::ChatRenderConfig {
                    visibility: overlay.sodium_video.chat_visibility,
                    text_opacity: overlay.sodium_video.chat_text_opacity,
                    bg_opacity: overlay.sodium_video.text_bg_opacity,
                    line_spacing: overlay.sodium_video.chat_line_spacing,
                },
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
            if overlay.autosave_indicator_timer > 0.01 {
                let a = (overlay.autosave_indicator_timer * 1.4).clamp(0.0, 1.0);
                let dots = match ((elapsed_secs * 3.0) as u32) % 4 {
                    0 => "",
                    1 => ".",
                    2 => "..",
                    _ => "...",
                };
                crate::ui::font::push_rect(&mut hud_top_verts, 0.56, -0.96, 0.97, -0.89, [0.06, 0.07, 0.10, 0.72 * a]);
                crate::ui::font::draw_text_right(
                    &mut hud_top_verts,
                    &format!("SAVING WORLD{dots}"),
                    0.955,
                    -0.925,
                    0.0040,
                    aspect.max(0.5),
                    [0.92, 0.96, 0.98, a],
                );
            }
            crate::ui::multiplayer_hud::append_boss_bars(&mut hud_top_verts, aspect, overlay.mp_hud);
            crate::ui::scoreboard::append_scoreboard_sidebar(&mut hud_top_verts, aspect, &overlay.mp_hud.scoreboard, overlay.ui_theme);
            crate::ui::nametags::append_floating_nametags_with_distance(
                &mut hud_top_verts,
                aspect,
                camera.view_proj(aspect),
                camera.pos.to_array(),
                overlay.nametags,
                overlay.ui_theme,
                overlay.sodium_video.name_tag_distance as f32,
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
            let toast_offset = if overlay.ui_theme == crate::UiTheme::Java {
                (overlay.edition_state.notices.len() as f32 * 0.138).min(0.55)
            } else {
                0.0
            };
            crate::ui::hud::append_debug_hud(&mut hud_top_verts, aspect, overlay.debug_lines, overlay.ui_theme, toast_offset);
            if overlay.debug_lines.is_empty() {
                crate::ui::screens::append_sodium_extra_hud_overlay(
                    &mut hud_verts,
                    &mut hud_top_verts,
                    aspect,
                    overlay.sodium_video,
                    overlay.current_fps,
                    [overlay.player_xyz[0] as f64, overlay.player_xyz[1] as f64, overlay.player_xyz[2] as f64],
                );
            }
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
        if matches!(
            overlay.screen,
            crate::ui::ScreenState::Inventory
                | crate::ui::ScreenState::CraftingTable
                | crate::ui::ScreenState::Furnace
                | crate::ui::ScreenState::VillagerTrade
                | crate::ui::ScreenState::BrewingStand
                | crate::ui::ScreenState::SmithingTable
                | crate::ui::ScreenState::Chest
        ) {
            // Authentic Vanilla Minecraft container world-dimming scrim (rgba ~16,16,16,0.68)
            crate::ui::font::push_rect(&mut hud_verts, -1.0, -1.0, 1.0, 1.0, [0.05, 0.05, 0.07, 0.66]);
        } else if overlay.screen == crate::ui::ScreenState::PauseMenu {
            crate::ui::font::push_rect(&mut hud_verts, -1.0, -1.0, 1.0, 1.0, [0.04, 0.04, 0.06, 0.50]);
        }
        crate::ui::theme::set_high_contrast(overlay.sodium_video.high_contrast);
        let mut ui_hitboxes = match overlay.screen {
            crate::ui::ScreenState::MainMenu => crate::ui::screens::append_main_menu_with_cursor(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_name,
                overlay.inventory.mode,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
                overlay.sodium_video.hide_splash_texts,
            ),
            crate::ui::ScreenState::SingleplayerWorlds => crate::ui::screens::append_singleplayer_worlds_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.local_worlds,
                overlay.selected_world_idx,
                overlay.world_search,
                overlay.world_scroll,
                &overlay.inventory.hud_sprites,
                overlay.pending_delete_world,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::CreateWorld => crate::ui::screens::append_create_world_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.create_world_draft,
                overlay.create_world_seed_focused,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::ConnectingLocalServer => crate::ui::screens::append_connecting_local_server_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.connecting_world_name,
                overlay.connecting_status,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::PauseMenu => crate::ui::screens::append_pause_menu_with_cursor(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_name,
                overlay.inventory.mode,
                overlay.weather_kind,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
                if overlay.sodium_video.music_toast { Some("C418 - Subwoofer Lullaby") } else { None },
            ),
            crate::ui::ScreenState::Inventory => crate::ui::screens::append_inventory_screen_with_tooltips(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
                overlay.cursor_ndc,
                overlay.debug_tools.advanced_tooltips_f3h,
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
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::BrewingStand => crate::ui::screens::append_brewing_stand_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::SmithingTable => crate::ui::screens::append_smithing_table_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.inventory,
                overlay.ui_theme,
                overlay.cursor_ndc,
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
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.language_search,
                overlay.language_scroll,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::Options => crate::ui::screens::append_options_screen_ex(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_name,
                overlay.music_enabled,
                overlay.fov_deg,
                overlay.mouse_sens,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::MusicSounds => crate::ui::screens::append_music_sounds_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.audio_settings,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::Controls => crate::ui::screens::append_controls_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.control_settings,
                overlay.mouse_sens,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::MouseSettings => crate::ui::screens::append_mouse_settings_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.control_settings,
                overlay.mouse_sens,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::KeyBinds => crate::ui::screens::append_key_binds_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.control_settings,
                overlay.keybind_scroll,
                overlay.keybind_listening,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::VideoSettings => crate::ui::screens::append_sodium_video_screen(
                &mut hud_verts,
                &mut hud_top_verts,
                aspect,
                overlay.sodium_video_tab,
                overlay.sodium_video,
                overlay.shader_packs,
                overlay.shader_name,
                overlay.upscaler_label,
                overlay.bloom_enabled,
                &self.adapter_name,
                overlay.current_fps,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::FontSettings => crate::ui::screens::append_font_settings_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.force_unicode_font,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::ShaderPacks => crate::ui::screens::append_shader_packs_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.shader_packs,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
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
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.servers,
                overlay.server_pinger,
                overlay.edition_state.edition,
                overlay.selected_server_idx,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::EditServer => crate::ui::screens::append_edit_server_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.server_form_name,
                overlay.server_form_addr,
                overlay.server_form_addr_focused,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::DirectConnect => crate::ui::screens::append_direct_connect_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.ui_theme,
                overlay.server_form_addr,
                &overlay.inventory.hud_sprites,
                overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::SkinCustomization => crate::ui::screens::append_skin_customization_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                overlay.sodium_video, overlay.control_settings.main_hand_left, overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::ChatSettings => crate::ui::screens::append_chat_settings_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                overlay.sodium_video, overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::AccessibilitySettings => crate::ui::screens::append_accessibility_settings_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                overlay.sodium_video, overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::ResourcePacks => crate::ui::screens::append_resource_packs_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::OnlineOptions => crate::ui::screens::append_online_telemetry_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                overlay.sodium_video, overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::CreditsAttribution => crate::ui::screens::append_credits_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::OpenToLan => crate::ui::screens::append_open_to_lan_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                overlay.sodium_video, overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::Realms => crate::ui::screens::append_realms_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                overlay.vanilla_modals, overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            s @ (crate::ui::ScreenState::Anvil
                | crate::ui::ScreenState::EnchantingTable
                | crate::ui::ScreenState::Stonecutter
                | crate::ui::ScreenState::Loom
                | crate::ui::ScreenState::Grindstone
                | crate::ui::ScreenState::CartographyTable
                | crate::ui::ScreenState::Beacon
                | crate::ui::ScreenState::Crafter) => crate::ui::screens::append_extra_station_screen(
                &mut hud_verts, &mut hud_tex_verts, &mut hud_top_verts, aspect,
                s, overlay.inventory.crafter_disabled_mask, overlay.ui_theme, &overlay.inventory.hud_sprites, overlay.cursor_ndc,
            ),
            crate::ui::ScreenState::Dead => crate::ui::multiplayer_hud::build_death_screen(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                aspect,
                overlay.cursor_ndc,
                overlay.inventory.xp_level,
                overlay.ui_theme,
                &overlay.inventory.hud_sprites,
            ),
            crate::ui::ScreenState::InGame | crate::ui::ScreenState::Chat => Vec::new(),
        };
        crate::edition::append_edition_feedback_hud(
            &mut hud_verts,
            &mut hud_tex_verts,
            &mut hud_top_verts,
            aspect,
            overlay.edition_state,
            &overlay.inventory.hud_sprites,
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
        // Keep hud_verts strictly triangle-aligned (no stray 1-vertex padding before overlays).
        if matches!(overlay.screen, crate::ui::ScreenState::Inventory | crate::ui::ScreenState::CraftingTable) {
            crate::ui::bedrock_recipe_book::append_bedrock_recipe_book(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &mut ui_hitboxes,
                aspect,
                overlay.recipe_book,
                overlay.inventory,
            );
        }
        if overlay.screen == crate::ui::ScreenState::InGame && !overlay.hide_hud {
            // 3D First-person hand & held item are rendered cleanly in Pass 1.5 (`append_first_person_hand`).
            let is_java = overlay.edition_state.edition == rc_proto::ServerEdition::Java;
            // Totem of Undying pop-up animation
            overlay.totem_anim.append_overlay(&mut hud_top_verts, aspect);
            overlay.screen_filters.append_overlays_with_scale(
                &mut hud_top_verts,
                overlay.sodium_video.darkness_pulsing as f32 / 100.0,
            );
            if is_java {
                crate::vanilla_polish::draw_java_attack_cooldown_mode(
                    &mut hud_top_verts,
                    overlay.attack_charge,
                    overlay.sodium_video.attack_indicator,
                    aspect,
                    overlay.control_settings.main_hand_left,
                );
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
            if overlay.screen == crate::ui::ScreenState::InGame && !overlay.hide_hud && !overlay.nametags.is_empty() {
                let gp = crate::ui::theme::VANILLA_GUI_PX;
                let px = gp / aspect.max(0.5);
                let py = gp;
                let bar_w = 182.0 * px;
                let bar_y = -0.96 + 24.0 * py;
                let cam_fwd = camera.forward();
                let cam_yaw = cam_fwd.z.atan2(cam_fwd.x);
                for (i, nt) in overlay.nametags.iter().enumerate() {
                    let dx = nt.world_pos[0] - camera.pos.x;
                    let dy = nt.world_pos[1] - camera.pos.y;
                    let dz = nt.world_pos[2] - camera.pos.z;
                    let target_yaw = dz.atan2(dx);
                    let mut rel = target_yaw - cam_yaw;
                    while rel > std::f32::consts::PI { rel -= std::f32::consts::TAU; }
                    while rel < -std::f32::consts::PI { rel += std::f32::consts::TAU; }
                    let frac = (rel / 1.05).clamp(-1.0, 1.0);
                    let mx = frac * (bar_w * 0.46);
                    let palette = [
                        [0.98, 0.78, 0.16, 1.0],
                        [0.24, 0.86, 0.92, 1.0],
                        [0.42, 0.92, 0.36, 1.0],
                        [0.96, 0.42, 0.62, 1.0],
                        [0.74, 0.52, 0.98, 1.0],
                    ];
                    let col = palette[i % palette.len()];
                    let sz_x = 3.2 * px;
                    let sz_y = 3.2 * py;
                    crate::ui::font::push_rect(&mut hud_top_verts, mx - sz_x - px, bar_y - sz_y - py, mx + sz_x + px, bar_y + sz_y + py, [0.0, 0.0, 0.0, 0.92]);
                    crate::ui::font::push_rect(&mut hud_top_verts, mx - sz_x, bar_y - sz_y, mx + sz_x, bar_y + sz_y, col);
                    if dy.abs() > 6.0 {
                        let ay = if dy > 0.0 { bar_y + sz_y + 2.5 * py } else { bar_y - sz_y - 3.5 * py };
                        crate::ui::font::push_rect(&mut hud_top_verts, mx - 1.5 * px, ay, mx + 1.5 * px, ay + 1.5 * py, [1.0, 1.0, 1.0, 0.95]);
                    }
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
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                overlay.edition_state.edition,
                aspect,
            );
        } else if overlay.vanilla_modals.social_open {
            let mut names: Vec<String> = overlay
                .mp_hud
                .players
                .values()
                .map(|p| p.name.clone())
                .collect();
            names.sort();
            let social_hbs = crate::ui::vanilla_modals::draw_social_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                &names,
                overlay.edition_state.edition,
                aspect,
            );
            ui_hitboxes.extend(social_hbs);
        } else if overlay.vanilla_modals.sign_editor_open {
            crate::ui::vanilla_modals::draw_sign_editor_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                aspect,
            );
        } else if overlay.vanilla_modals.book_open {
            crate::ui::vanilla_modals::draw_book_viewer_overlay(
                &mut hud_verts,
                &mut hud_tex_verts,
                &mut hud_top_verts,
                &overlay.inventory.hud_sprites,
                overlay.vanilla_modals,
                aspect,
            );
        } else if let Some(ref reason) = overlay.vanilla_modals.disconnected_reason {
            if overlay.screen == crate::ui::ScreenState::Multiplayer {
                crate::ui::vanilla_modals::draw_disconnected_overlay(
                    &mut hud_verts,
                    &mut hud_tex_verts,
                    &mut hud_top_verts,
                    &overlay.inventory.hud_sprites,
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
        let hud_count = self.scratch.hud_vb.upload(&self.device, &self.queue, &hud_verts);
        let hud_tex_count = self.scratch.hud_tex_vb.upload(&self.device, &self.queue, &hud_tex_verts);
        let hud_top_count = self.scratch.hud_top_vb.upload(&self.device, &self.queue, &hud_top_verts);
        self.scratch.hud_top_verts = hud_top_verts;

        let output = self.surface.get_current_texture()?;
        let color_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rustcraft-frame-encoder"),
            });

        // Pass 0: 2048x2048 sun shadow map depth pass (shadow-frustum culled, skipped in Pure Vanilla).
        if overlay.shader_params.uses_shadows && !world.sections.is_empty() {
            let shadow_frustum = crate::frustum::Frustum::from_view_proj(light_view_proj);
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
            for (&spos, sec) in &world.sections {
                if let Some(sub) = &sec.opaque {
                    if shadow_frustum.intersects_section(spos) {
                        pass.set_vertex_buffer(0, sub.vbo.slice(..));
                        pass.set_vertex_buffer(1, sec.instance_buf.slice(..));
                        pass.set_index_buffer(sub.ibo.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..sub.index_count, 0, 0..1);
                    }
                }
            }
        }

        let frame_vis_secs;
        let frame_tot_secs;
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
            let mut vis_opaque: Vec<(f32, &GpuSectionEntry)> = Vec::new();
            let mut vis_water: Vec<(f32, &GpuSectionEntry)> = Vec::new();
            frame_tot_secs = world.sections.len();
            for (&spos, sec) in &world.sections {
                if frustum.intersects_section(spos) {
                    let center = Vec3::new(
                        spos.x as f32 * 16.0 + 8.0,
                        spos.y as f32 * 16.0 + 8.0,
                        spos.z as f32 * 16.0 + 8.0,
                    );
                    let d2 = center.distance_squared(camera.pos);
                    if sec.opaque.is_some() {
                        vis_opaque.push((d2, sec));
                    }
                    if sec.water.is_some() {
                        vis_water.push((d2, sec));
                    }
                }
            }
            frame_vis_secs = vis_opaque.len();
            if !vis_opaque.is_empty() {
                vis_opaque.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                pass.set_pipeline(&world.opaque_pipeline);
                for (_, sec) in vis_opaque {
                    if let Some(sub) = &sec.opaque {
                        pass.set_vertex_buffer(0, sub.vbo.slice(..));
                        pass.set_vertex_buffer(1, sec.instance_buf.slice(..));
                        pass.set_index_buffer(sub.ibo.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..sub.index_count, 0, 0..1);
                    }
                }
            }
            if let Some(eslice) = self.scratch.entity_vb.slice_for::<EntityVertex>(entity_count) {
                pass.set_pipeline(&world.entity_pipeline);
                pass.set_vertex_buffer(0, eslice);
                pass.draw(0..entity_count, 0..1);
            }
            if !vis_water.is_empty() {
                vis_water.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
                pass.set_pipeline(&world.water_pipeline);
                for (_, sec) in vis_water {
                    if let Some(sub) = &sec.water {
                        pass.set_vertex_buffer(0, sub.vbo.slice(..));
                        pass.set_vertex_buffer(1, sec.instance_buf.slice(..));
                        pass.set_index_buffer(sub.ibo.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..sub.index_count, 0, 0..1);
                    }
                }
            }
            if let Some(lslice) = self.scratch.line_vb.slice_for::<LineVertex>(line_count) {
                pass.set_bind_group(0, &world.shadow_bind_group, &[]);
                pass.set_pipeline(&world.line_pipeline);
                pass.set_vertex_buffer(0, lslice);
                pass.draw(0..line_count, 0..1);
            }
        }

        self.visible_sections = frame_vis_secs;
        self.total_sections = frame_tot_secs;
        // Pass 1.5: First-person 3D held hand / tool / block (fresh depth buffer prevents wall clipping).
        if let Some(hslice) = self.scratch.hand_vb.slice_for::<EntityVertex>(hand_count) {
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
            pass.set_vertex_buffer(0, hslice);
            pass.draw(0..hand_count, 0..1);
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

        let modal_open = overlay.vanilla_modals.advancements_open
            || overlay.vanilla_modals.social_open
            || overlay.vanilla_modals.sign_editor_open
            || overlay.vanilla_modals.book_open;
        let crosshair_count = if crosshair_verts.is_empty() || modal_open {
            0
        } else {
            self.scratch.crosshair_vb.upload(&self.device, &self.queue, &crosshair_verts)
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
            let is_menu_panorama = overlay.screen == crate::ui::ScreenState::MainMenu
                || (!overlay.in_world_session
                    && matches!(
                        overlay.screen,
                        crate::ui::ScreenState::SingleplayerWorlds
                            | crate::ui::ScreenState::CreateWorld
                            | crate::ui::ScreenState::ConnectingLocalServer
                            | crate::ui::ScreenState::Language
                            | crate::ui::ScreenState::FontSettings
                            | crate::ui::ScreenState::Options
                            | crate::ui::ScreenState::MusicSounds
                            | crate::ui::ScreenState::Controls
                            | crate::ui::ScreenState::MouseSettings
                            | crate::ui::ScreenState::KeyBinds
                            | crate::ui::ScreenState::VideoSettings
                            | crate::ui::ScreenState::Multiplayer
                            | crate::ui::ScreenState::EditServer
                            | crate::ui::ScreenState::DirectConnect
                            | crate::ui::ScreenState::ShaderPacks
                            | crate::ui::ScreenState::SkinCustomization
                            | crate::ui::ScreenState::ChatSettings
                            | crate::ui::ScreenState::AccessibilitySettings
                            | crate::ui::ScreenState::ResourcePacks
                            | crate::ui::ScreenState::OnlineOptions
                            | crate::ui::ScreenState::CreditsAttribution
                    ));
            if is_menu_panorama {
                if let Some(pano) = &self.panorama {
                    let blur_amt = if overlay.screen == crate::ui::ScreenState::MainMenu {
                        0.0f32
                    } else {
                        (overlay.sodium_video.menu_blur as f32 / 10.0).clamp(0.0, 1.0)
                    };
                    let pano_speed = overlay.sodium_video.panorama_scroll_speed as f32 / 100.0;
                    self.queue.write_buffer(
                        &pano.uniform_buf,
                        0,
                        bytemuck::cast_slice(&[elapsed_secs * pano_speed, aspect, blur_amt, 0.0]),
                    );
                    pass.set_pipeline(&pano.pipeline);
                    pass.set_bind_group(0, &pano.bind_group, &[]);
                    pass.draw(0..3, 0..1);
                }
            }

            if let Some(hslice) = self.scratch.hud_vb.slice_for::<HudVertex>(hud_count) {
                pass.set_pipeline(&self.hud_pipeline);
                pass.set_vertex_buffer(0, hslice);
                pass.draw(0..hud_count, 0..1);
            }

            if let Some(xslice) = self.scratch.crosshair_vb.slice_for::<HudVertex>(crosshair_count) {
                pass.set_pipeline(&self.crosshair_pipeline);
                pass.set_vertex_buffer(0, xslice);
                pass.draw(0..crosshair_count, 0..1);
            }

            if let Some(tslice) = self.scratch.hud_tex_vb.slice_for::<HudTexVertex>(hud_tex_count) {
                pass.set_pipeline(&world.hud_tex_pipeline);
                pass.set_bind_group(0, &world.main_bind_group, &[]);
                pass.set_vertex_buffer(0, tslice);
                pass.draw(0..hud_tex_count, 0..1);
            }

            if let Some(top_slice) = self.scratch.hud_top_vb.slice_for::<HudVertex>(hud_top_count) {
                pass.set_pipeline(&self.hud_pipeline);
                pass.set_vertex_buffer(0, top_slice);
                pass.draw(0..hud_top_count, 0..1);
            }

            if let Some((fbuf, fcount)) = &fade_buf {
                pass.set_pipeline(&self.hud_pipeline);
                pass.set_vertex_buffer(0, fbuf.slice(..));
                pass.draw(0..*fcount, 0..1);
            }
        }

        // Pass 2.5: Real 3D Hardware-Rendered Inventory Paperdoll (Steve voxel model tracking mouse cursor)
        if overlay.screen == crate::ui::ScreenState::Inventory {
            if let Some((dx0, dy0, dx1, dy1)) =
                crate::ui::screens::paperdoll_rect_ndc(overlay.inventory, aspect)
            {
                let sw = self.config.width.max(1) as f32;
                let sh = self.config.height.max(1) as f32;
                let vx = ((dx0 * 0.5 + 0.5) * sw).clamp(0.0, sw - 1.0);
                let vy = ((0.5 - dy1 * 0.5) * sh).clamp(0.0, sh - 1.0);
                let vx1 = ((dx1 * 0.5 + 0.5) * sw).clamp(vx + 1.0, sw);
                let vy1 = ((0.5 - dy0 * 0.5) * sh).clamp(vy + 1.0, sh);
                let vw = (vx1 - vx).max(1.0);
                let vh = (vy1 - vy).max(1.0);

                let dcx = (dx0 + dx1) * 0.5;
                let dcy = (dy0 + dy1) * 0.5;
                let rel_x = (overlay.cursor_ndc.0 - dcx).clamp(-1.0, 1.0);
                let rel_y = (overlay.cursor_ndc.1 - dcy).clamp(-1.0, 1.0);
                let body_yaw = (rel_x * 0.52).clamp(-0.42, 0.42);
                let head_yaw = (rel_x * 0.65).clamp(-0.58, 0.58);
                let head_pitch = (-rel_y * 0.68).clamp(-0.50, 0.50);

                let doll_ent = EntityRenderInfo {
                    pos: [0.0, 0.0, 0.0],
                    yaw: body_yaw,
                    head_yaw,
                    head_pitch,
                    walk_phase: elapsed_secs * 1.4,
                    limb_swing_amount: 0.06,
                    entity_type: 160, // Classic Steve (even => arch 0, 4px classic arms)
                    hurt_flash: 0.0,
                    death_progress: 0.0,
                    swell: 0.0,
                    metadata_flags: 0,
                    equipment: [
                        0,
                        0,
                        overlay.inventory.armor_loadout.slots[0].map(|t| match t { crate::armor::ArmorTier::Leather => 1, crate::armor::ArmorTier::Iron => 2, crate::armor::ArmorTier::Gold => 3, crate::armor::ArmorTier::Diamond => 4 }).unwrap_or(0),
                        overlay.inventory.armor_loadout.slots[1].map(|t| match t { crate::armor::ArmorTier::Leather => 1, crate::armor::ArmorTier::Iron => 2, crate::armor::ArmorTier::Gold => 3, crate::armor::ArmorTier::Diamond => 4 }).unwrap_or(0),
                        overlay.inventory.armor_loadout.slots[2].map(|t| match t { crate::armor::ArmorTier::Leather => 1, crate::armor::ArmorTier::Iron => 2, crate::armor::ArmorTier::Gold => 3, crate::armor::ArmorTier::Diamond => 4 }).unwrap_or(0),
                        overlay.inventory.armor_loadout.slots[3].map(|t| match t { crate::armor::ArmorTier::Leather => 1, crate::armor::ArmorTier::Iron => 2, crate::armor::ArmorTier::Gold => 3, crate::armor::ArmorTier::Diamond => 4 }).unwrap_or(0),
                    ],
                };
                self.scratch.doll_verts.clear();
                crate::entity_meshes::append_voxel_humanoid(&mut self.scratch.doll_verts, &doll_ent);
                let doll_count = self.scratch.doll_vb.upload(&self.device, &self.queue, &self.scratch.doll_verts);
                if let Some(dslice) = self.scratch.doll_vb.slice_for::<EntityVertex>(doll_count) {
                    let doll_aspect = (vw / vh).max(0.2);
                    // Vanilla Minecraft InventoryScreen uses orthographic projection (zero perspective head enlargement)
                    let half_h = 1.18_f32;
                    let half_w = half_h * doll_aspect;
                    let doll_proj = Mat4::orthographic_rh(-half_w, half_w, -half_h, half_h, 0.1, 20.0);
                    let doll_view = Mat4::look_at_rh(
                        Vec3::new(0.0, 1.02, 4.0),
                        Vec3::new(0.0, 1.00, 0.0),
                        Vec3::Y,
                    );
                    let doll_vp = doll_proj * doll_view;
                    let doll_globals = GpuGlobals {
                        view_proj: doll_vp.to_cols_array_2d(),
                        inv_view_proj: doll_vp.inverse().to_cols_array_2d(),
                        light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                        camera_pos: [0.0, 1.02, 3.25, 0.0],
                        sun_dir_time: [0.38, 0.72, 0.58, elapsed_secs],
                        render_meta: world.render_meta,
                        bsl_params: [0.0; 4],
                        weather_params: [0.0; 4],
                        break_block: [0.0; 4],
                        biome_sky_color: [0.47, 0.65, 1.0, 1.0],
                        biome_fog_color: [0.75, 0.85, 1.0, 1.0],
                    };
                    self.queue.write_buffer(&world.paperdoll_uniform_buf, 0, bytemuck::bytes_of(&doll_globals));

                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("rustcraft-paperdoll-3d-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &color_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &self.paperdoll_depth_view,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(1.0),
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        occlusion_query_set: None,
                        timestamp_writes: None,
                    });
                    pass.set_viewport(vx, vy, vw, vh, 0.0, 1.0);
                    pass.set_scissor_rect(vx as u32, vy as u32, vw as u32, vh as u32);
                    pass.set_bind_group(0, &world.paperdoll_bind_group, &[]);
                    pass.set_pipeline(&world.paperdoll_pipeline);
                    pass.set_vertex_buffer(0, dslice);
                    pass.draw(0..doll_count, 0..1);
                }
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
