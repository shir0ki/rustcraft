use glam::{Mat4, Vec3};
use rc_mesh::SectionMesh;
use rc_world::SectionPos;
use wgpu::util::DeviceExt;

use rc_assets::{ATLAS_COLS, VanillaAtlas};
use rc_gameplay::camera::Camera;

use super::atlas_gpu::{
    EnvGpuTextures, atlas_mip_level_count, create_atlas_texture_and_upload,
    create_entity_atlas_texture_and_upload, create_pbr_atlas_texture_and_upload,
};
use super::entity_pass::EntityPassUploads;
use super::gpu_arena::{
    GpuArena, IndirectPageSpan, SlabAllocation, append_indirect_spans, append_indirect_spans_pairs,
};
use super::pipelines::{
    build_dynamic_mask_pipeline, build_entity_pipeline, build_entity_shadow_pipeline,
    build_entity_translucent_pipeline, build_fullscreen_hdr_pipeline, build_gtao_pipeline,
    build_hud_tex_pipeline, build_line_pipeline, build_particle_instanced_pipeline, build_pipeline,
    build_post_pipeline, build_shadow_color_pipeline, build_sky_pipeline, build_taa_pipeline,
    create_bloom_bind_group, create_bloom_mip_view, create_depth_texture_and_view,
    create_dynamic_mask_view, create_exposure_bind_group, create_gtao_bind_group,
    create_gtao_blur_bind_group, create_gtao_view, create_hdr_texture_and_view, create_hdr_view,
    create_post_bind_group, create_taa_bind_group, create_volumetric_bind_group,
    voxel_buffer_layouts,
};
use super::post_pass::hash_shader_sources;
use super::types::WorldGpu;
use super::types::{
    BloomUniform, EntityVertex, GpuGlobals, GpuSectionEntry, GtaoUniform, LineVertex, PostUniform,
    TemporalUniform, UiOverlayData, VolumetricUniform,
};
use super::{GpuRenderer, HDR_FORMAT, SHADOW_MAP_SIZE};

/// F31: Clamped hardware slope-scaled depth bias for Near CSM cascade (0..36m, 2048x2048).
/// Keeps constant bias minimal to avoid Peter Panning while `slope_scale` removes grazing-angle acne.
const SHADOW_NEAR_DEPTH_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState {
    constant: 1,
    slope_scale: 1.5,
    clamp: 0.01,
};

/// F31: Clamped hardware slope-scaled depth bias for Far CSM cascade (36..200m, 2048x2048).
const SHADOW_FAR_DEPTH_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState {
    constant: 2,
    slope_scale: 2.25,
    clamp: 0.02,
};

/// F31: Per-cascade shadow depth pipeline with dedicated clamped slope-scaled depth bias.
fn build_shadow_cascade_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    vs_entry: &str,
    label: &str,
    bias: wgpu::DepthBiasState,
) -> wgpu::RenderPipeline {
    let layouts = voxel_buffer_layouts();
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vs_entry),
            buffers: &layouts,
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("shadow_cutout_fs"),
            targets: &[],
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
            bias,
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

pub(super) fn build_cloud_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("rustcraft-cloud-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("sky_vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("cloud_fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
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

// Reusable per-frame CPU + GPU scratch buffers owned by `GpuRenderer`.

/// Draw arena-allocated section submeshes via hardware `multi_draw_indexed_indirect` when supported,
/// or fall back to an indexed draw loop binding each `GpuSlabPage` only on `page_id` transitions.
/// Returns the number of GPU draw calls issued.
#[inline]
fn draw_slab_allocs<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    arena: &'a GpuArena,
    allocs: &[SlabAllocation],
    indirect_buf: Option<&'a wgpu::Buffer>,
    spans: &[IndirectPageSpan],
) -> u32 {
    if let Some(ibuf) = indirect_buf {
        let cmd_stride = std::mem::size_of::<super::types::DrawIndexedIndirect>() as u64;
        let mut calls = 0u32;
        for span in spans {
            let Some(page) = arena.pages.get(span.page_id) else {
                continue;
            };
            pass.set_vertex_buffer(0, page.vbo.slice(..));
            pass.set_vertex_buffer(1, page.instance_buf.slice(..));
            pass.set_index_buffer(page.ibo.slice(..), wgpu::IndexFormat::Uint32);
            pass.multi_draw_indexed_indirect(
                ibuf,
                (span.first_cmd as u64) * cmd_stride,
                span.cmd_count,
            );
            calls += 1;
        }
        return calls;
    }
    let mut bound_page: Option<usize> = None;
    let mut calls = 0u32;
    for &a in allocs {
        if bound_page != Some(a.page_id) {
            let Some(page) = arena.pages.get(a.page_id) else {
                continue;
            };
            pass.set_vertex_buffer(0, page.vbo.slice(..));
            pass.set_vertex_buffer(1, page.instance_buf.slice(..));
            pass.set_index_buffer(page.ibo.slice(..), wgpu::IndexFormat::Uint32);
            bound_page = Some(a.page_id);
        }
        pass.draw_indexed(
            a.first_index..a.first_index + a.index_count,
            a.base_vertex,
            a.instance_slot..a.instance_slot + 1,
        );
        calls += 1;
    }
    calls
}

/// Draw `(distance_sq, SlabAllocation)` pairs via hardware `multi_draw_indexed_indirect` when supported,
/// or fall back to an indexed draw loop. Returns the number of GPU draw calls issued.
#[inline]
fn draw_slab_alloc_pairs<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    arena: &'a GpuArena,
    allocs: &[(f32, SlabAllocation)],
    indirect_buf: Option<&'a wgpu::Buffer>,
    spans: &[IndirectPageSpan],
) -> u32 {
    if let Some(ibuf) = indirect_buf {
        let cmd_stride = std::mem::size_of::<super::types::DrawIndexedIndirect>() as u64;
        let mut calls = 0u32;
        for span in spans {
            let Some(page) = arena.pages.get(span.page_id) else {
                continue;
            };
            pass.set_vertex_buffer(0, page.vbo.slice(..));
            pass.set_vertex_buffer(1, page.instance_buf.slice(..));
            pass.set_index_buffer(page.ibo.slice(..), wgpu::IndexFormat::Uint32);
            pass.multi_draw_indexed_indirect(
                ibuf,
                (span.first_cmd as u64) * cmd_stride,
                span.cmd_count,
            );
            calls += 1;
        }
        return calls;
    }
    let mut bound_page: Option<usize> = None;
    let mut calls = 0u32;
    for &(_, a) in allocs {
        if bound_page != Some(a.page_id) {
            let Some(page) = arena.pages.get(a.page_id) else {
                continue;
            };
            pass.set_vertex_buffer(0, page.vbo.slice(..));
            pass.set_vertex_buffer(1, page.instance_buf.slice(..));
            pass.set_index_buffer(page.ibo.slice(..), wgpu::IndexFormat::Uint32);
            bound_page = Some(a.page_id);
        }
        pass.draw_indexed(
            a.first_index..a.first_index + a.index_count,
            a.base_vertex,
            a.instance_slot..a.instance_slot + 1,
        );
        calls += 1;
    }
    calls
}

impl GpuRenderer {
    pub fn resort_nearby_water_sections(&mut self, cam_pos: [f32; 3]) {
        let Some(world) = self.world.as_mut() else {
            return;
        };
        // P1-F1-02: Expand translucent section resorting from 3x3x3 to 5x5x5, prioritized
        // nearest-first and capped at 16 non-empty translucent sections per frame.
        let sx = (cam_pos[0].floor() as i32).div_euclid(16);
        let sy = (cam_pos[1].floor() as i32).div_euclid(16);
        let sz = (cam_pos[2].floor() as i32).div_euclid(16);
        let mut candidates = [(0i32, SectionPos::new(0, 0, 0)); 125];
        let mut count = 0usize;
        for dy in -2..=2 {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    let pos = SectionPos::new(sx + dx, sy + dy, sz + dz);
                    if let Some(entry) = world.sections.get(&pos) {
                        if !entry.water_quad_centers.is_empty() {
                            candidates[count] = (dx * dx + dy * dy + dz * dz, pos);
                            count += 1;
                        }
                    }
                }
            }
        }
        let active = &mut candidates[..count];
        active.sort_unstable_by_key(|&(d2, _)| d2);
        let arena = &world.slab_arena;
        for &(_, pos) in active.iter().take(16) {
            if let Some(entry) = world.sections.get_mut(&pos) {
                let cam_local = [
                    cam_pos[0] - (pos.x * 16) as f32,
                    cam_pos[1] - (pos.y * 16) as f32,
                    cam_pos[2] - (pos.z * 16) as f32,
                ];
                entry.resort_water_indices(&self.gpu.queue, arena, cam_local);
            }
        }
    }

    pub fn finish_world_init(
        &mut self,
        atlas: &VanillaAtlas,
        meshes: Vec<(SectionPos, SectionMesh)>,
        shader_pack: &dyn rc_shaders::ShaderPack,
        shader_option_values: &rc_data::shader_pack_meta::ShaderOptionValues,
    ) {
        let device = &self.gpu.device;
        let queue = &self.gpu.queue;
        let format = self.gpu.config.format;

        // W73: 2-Cascade 2048x2048 Depth32Float shadow array (layer 0 = Near 0..36m, layer 1 = Far 36..200m)
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rustcraft-shadow-csm-array"),
            size: wgpu::Extent3d {
                width: SHADOW_MAP_SIZE,
                height: SHADOW_MAP_SIZE,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_array_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor {
            label: Some("rustcraft-shadow-csm-array-view"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            base_array_layer: 0,
            array_layer_count: Some(2),
            ..Default::default()
        });
        let shadow_cascade_views = [
            shadow_tex.create_view(&wgpu::TextureViewDescriptor {
                label: Some("rustcraft-shadow-cascade-near"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: 0,
                array_layer_count: Some(1),
                ..Default::default()
            }),
            shadow_tex.create_view(&wgpu::TextureViewDescriptor {
                label: Some("rustcraft-shadow-cascade-far"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: 1,
                array_layer_count: Some(1),
                ..Default::default()
            }),
        ];
        // W73: 1024x1024 translucent colored shadow map for stained glass, ice, slime & water
        let shadow_color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rustcraft-shadow-color-map"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_color_view =
            shadow_color_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-shadow-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let atlas_mip_levels = atlas_mip_level_count(atlas.width, atlas.height, 4);
        let (atlas_tex, atlas_view) =
            create_atlas_texture_and_upload(device, queue, atlas, atlas_mip_levels);
        let (atlas_normal_tex, atlas_normal_view) = create_pbr_atlas_texture_and_upload(
            device,
            queue,
            "rustcraft-vanilla-atlas-normal",
            atlas.width,
            atlas.height,
            &atlas.normal_rgba,
            &atlas.normal_mip_levels,
            atlas_mip_levels,
        );
        let (atlas_specular_tex, atlas_specular_view) = create_pbr_atlas_texture_and_upload(
            device,
            queue,
            "rustcraft-vanilla-atlas-specular",
            atlas.width,
            atlas.height,
            &atlas.specular_rgba,
            &atlas.specular_mip_levels,
            atlas_mip_levels,
        );
        let (entity_atlas_tex, entity_atlas_view) =
            create_entity_atlas_texture_and_upload(device, queue, &atlas.entity_atlas);
        let (gui_icon_tex, gui_icon_view) =
            Self::create_gui_icon_texture(device, queue, &atlas.gui_icon_atlas);
        let env_textures = EnvGpuTextures::new(device, queue, &atlas.env_textures);
        rc_ui::font::install_vanilla_font_sheets(&atlas.font_sheets);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-world-shader"),
            source: wgpu::ShaderSource::Wgsl(
                shader_pack.world_wgsl_with_options(shader_option_values),
            ),
        });

        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-shadow-bgl"),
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
                        view_dimension: wgpu::TextureViewDimension::D2Array,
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
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 12,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 13,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 14,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 15,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 16,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 17,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 18,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 19,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        // W75/W76: Read-only opaque scene color & depth snapshots for water refraction, Beer-Lambert depth, foam & SSR
        let (scene_opaque_color_tex, scene_opaque_color_view) = create_hdr_texture_and_view(
            device,
            self.gpu.render_width,
            self.gpu.render_height,
            "rustcraft-scene-opaque-color",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let (scene_opaque_depth_tex, scene_opaque_depth_view) = create_depth_texture_and_view(
            device,
            self.gpu.render_width,
            self.gpu.render_height,
            "rustcraft-scene-opaque-depth",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );

        let c = atlas.core;
        let steve_skin_base = atlas
            .tile_index
            .get("entity/steve_skin_base")
            .copied()
            .unwrap_or(0);
        let render_meta = [ATLAS_COLS, 0, steve_skin_base, c.stone];
        let destroy_stages = c.destroy_stages;
        let fire_tiles = [
            atlas.tile_index.get("block/fire_0").copied().unwrap_or(0),
            atlas.tile_index.get("block/fire_1").copied().unwrap_or(0),
        ];

        let init_globals = GpuGlobals {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            light_view_proj_far: Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0; 4],
            sun_dir_time: [0.45, 0.80, 0.35, 0.0],
            render_meta,
            shader_params: [1.0, 0.0, 0.0, 1.05],
            weather_params: [0.0; 4],
            break_block: [0.0; 4],
            biome_sky_color: [0.0; 4],
            biome_fog_color: [0.0; 4],
            biome_water_fog_color: [0.024, 0.175, 0.44, 24.0],
            fog_cloud_params: [192.0, 192.0, 0.0, 900.0],
        };
        let global_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-global-uniform"),
            contents: bytemuck::bytes_of(&init_globals),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rustcraft-shadow-bg"),
            layout: &shadow_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: global_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
            ],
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
                    resource: wgpu::BindingResource::TextureView(&shadow_array_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&entity_atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&env_textures.sun.view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&env_textures.moon_phases.view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&env_textures.clouds.view),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&env_textures.end_sky.view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&env_textures.rain.view),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&env_textures.snow.view),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(&env_textures.forcefield.view),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: wgpu::BindingResource::Sampler(&env_textures.sampler_clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: wgpu::BindingResource::Sampler(&env_textures.sampler_repeat),
                },
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: wgpu::BindingResource::TextureView(&gui_icon_view),
                },
                wgpu::BindGroupEntry {
                    binding: 15,
                    resource: wgpu::BindingResource::TextureView(&atlas_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 16,
                    resource: wgpu::BindingResource::TextureView(&atlas_specular_view),
                },
                wgpu::BindGroupEntry {
                    binding: 17,
                    resource: wgpu::BindingResource::TextureView(&shadow_color_view),
                },
                wgpu::BindGroupEntry {
                    binding: 18,
                    resource: wgpu::BindingResource::TextureView(&scene_opaque_color_view),
                },
                wgpu::BindGroupEntry {
                    binding: 19,
                    resource: wgpu::BindingResource::TextureView(&scene_opaque_depth_view),
                },
            ],
        });
        let paperdoll_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-paperdoll-globals"),
            contents: bytemuck::bytes_of(&GpuGlobals {
                view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                light_view_proj_far: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos: [0.0, 1.0, 3.0, 0.0],
                sun_dir_time: [0.42, 0.72, 0.56, 0.0],
                render_meta,
                shader_params: [0.0; 4],
                weather_params: [0.0; 4],
                break_block: [0.0; 4],
                biome_sky_color: [0.47, 0.65, 1.0, 1.0],
                biome_fog_color: [0.75, 0.85, 1.0, 1.0],
                biome_water_fog_color: [0.024, 0.175, 0.44, 24.0],
                fog_cloud_params: [192.0, 192.0, 0.0, 900.0],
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
                    resource: wgpu::BindingResource::TextureView(&shadow_array_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&entity_atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&env_textures.sun.view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&env_textures.moon_phases.view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&env_textures.clouds.view),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&env_textures.end_sky.view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&env_textures.rain.view),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&env_textures.snow.view),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(&env_textures.forcefield.view),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: wgpu::BindingResource::Sampler(&env_textures.sampler_clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: wgpu::BindingResource::Sampler(&env_textures.sampler_repeat),
                },
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: wgpu::BindingResource::TextureView(&gui_icon_view),
                },
                wgpu::BindGroupEntry {
                    binding: 15,
                    resource: wgpu::BindingResource::TextureView(&atlas_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 16,
                    resource: wgpu::BindingResource::TextureView(&atlas_specular_view),
                },
                wgpu::BindGroupEntry {
                    binding: 17,
                    resource: wgpu::BindingResource::TextureView(&shadow_color_view),
                },
                wgpu::BindGroupEntry {
                    binding: 18,
                    resource: wgpu::BindingResource::TextureView(&scene_opaque_color_view),
                },
                wgpu::BindGroupEntry {
                    binding: 19,
                    resource: wgpu::BindingResource::TextureView(&scene_opaque_depth_view),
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

        let shadow_near_pipeline = build_shadow_cascade_pipeline(
            device,
            &shadow_layout,
            &shader,
            "shadow_near_vs",
            "rustcraft-shadow-near-pipeline",
            SHADOW_NEAR_DEPTH_BIAS,
        );
        let shadow_far_pipeline = build_shadow_cascade_pipeline(
            device,
            &shadow_layout,
            &shader,
            "shadow_far_vs",
            "rustcraft-shadow-far-pipeline",
            SHADOW_FAR_DEPTH_BIAS,
        );
        let shadow_color_pipeline = build_shadow_color_pipeline(device, &shadow_layout, &shader);
        let sky_pipeline = build_sky_pipeline(device, &main_layout, &shader, HDR_FORMAT);
        let cloud_pipeline = build_cloud_pipeline(device, &main_layout, &shader, HDR_FORMAT);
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
        let entity_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-entity-shader"),
            source: wgpu::ShaderSource::Wgsl(rc_shaders::ENTITY_WGSL.into()),
        });
        let line_pipeline = build_line_pipeline(device, &shadow_layout, &entity_shader, HDR_FORMAT);
        let entity_pipeline =
            build_entity_pipeline(device, &main_layout, &entity_shader, HDR_FORMAT);
        let particle_instanced_pipeline =
            build_particle_instanced_pipeline(device, &main_layout, &entity_shader, HDR_FORMAT);
        let particle_quad_verts: [[f32; 2]; 4] =
            [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let particle_quad_indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
        let particle_quad_vbo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-particle-quad-vbo"),
            contents: bytemuck::cast_slice(&particle_quad_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let particle_quad_ibo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-particle-quad-ibo"),
            contents: bytemuck::cast_slice(&particle_quad_indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let entity_translucent_pipeline =
            build_entity_translucent_pipeline(device, &main_layout, &entity_shader, HDR_FORMAT);
        let entity_shadow_pipeline =
            build_entity_shadow_pipeline(device, &shadow_layout, &entity_shader);
        let paperdoll_pipeline =
            build_entity_pipeline(device, &main_layout, &entity_shader, format);
        let hud_tex_pipeline =
            build_hud_tex_pipeline(device, &main_layout, &self.hud_shader, format);

        // HDR offscreen color target (sized to internal upscaler resolution) + FSR 1.0 / Bloom post pass
        let (hdr_tex, hdr_view) = create_hdr_texture_and_view(
            device,
            self.gpu.render_width,
            self.gpu.render_height,
            "rustcraft-hdr-color",
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-post-shader"),
            source: wgpu::ShaderSource::Wgsl(
                shader_pack.post_wgsl_with_options(shader_option_values),
            ),
        });
        // W74: Half-resolution GTAO + Depth-Aware Bilateral Blur targets & pipelines
        let gtao_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-gtao-shader"),
            source: wgpu::ShaderSource::Wgsl(rc_shaders::GTAO_WGSL.into()),
        });
        let gtao_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-gtao-bgl"),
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
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let gtao_blur_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-gtao-blur-bgl"),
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
                    binding: 2,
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
        let gtao_raw_view = create_gtao_view(
            device,
            self.gpu.render_width,
            self.gpu.render_height,
            "rustcraft-gtao-raw",
        );
        let gtao_blur_view = create_gtao_view(
            device,
            self.gpu.render_width,
            self.gpu.render_height,
            "rustcraft-gtao-blur",
        );
        let gtao_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-gtao-uniform"),
            contents: bytemuck::bytes_of(&GtaoUniform {
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos: [0.0; 4],
                params: [
                    self.gpu.render_width.max(1) as f32,
                    self.gpu.render_height.max(1) as f32,
                    (self.gpu.render_width / 2).max(1) as f32,
                    (self.gpu.render_height / 2).max(1) as f32,
                ],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let gtao_bind_group =
            create_gtao_bind_group(device, &gtao_bgl, &gtao_uniform_buf, &self.gpu.depth_view);
        let gtao_blur_bind_group =
            create_gtao_blur_bind_group(device, &gtao_blur_bgl, &gtao_uniform_buf, &gtao_raw_view);
        let gtao_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-gtao-layout"),
            bind_group_layouts: &[&gtao_bgl],
            push_constant_ranges: &[],
        });
        let gtao_blur_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-gtao-blur-layout"),
            bind_group_layouts: &[&gtao_blur_bgl],
            push_constant_ranges: &[],
        });
        let gtao_pipeline = build_gtao_pipeline(
            device,
            &gtao_layout,
            &gtao_shader,
            "gtao_fs",
            "rustcraft-gtao-pipeline",
        );
        let gtao_blur_pipeline = build_gtao_pipeline(
            device,
            &gtao_blur_layout,
            &gtao_shader,
            "gtao_blur_fs",
            "rustcraft-gtao-blur-pipeline",
        );

        let post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-hdr-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // W77 + W78: 5-Level HDR Bloom Pyramid (`1/2..1/32`), 1x1 Auto-Exposure & Half-Res Volumetric God-Rays
        let bloom_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-bloom-exposure-shader"),
            source: wgpu::ShaderSource::Wgsl(rc_shaders::BLOOM_WGSL.into()),
        });
        let volumetric_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-volumetric-shader"),
            source: wgpu::ShaderSource::Wgsl(rc_shaders::VOLUMETRIC_WGSL.into()),
        });
        let bloom_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-bloom-bgl"),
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
        let exposure_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-exposure-bgl"),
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
        let volumetric_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rustcraft-volumetric-bgl"),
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
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let bloom_dims = [
            (
                (self.gpu.render_width / 2).max(1),
                (self.gpu.render_height / 2).max(1),
            ),
            (
                (self.gpu.render_width / 4).max(1),
                (self.gpu.render_height / 4).max(1),
            ),
            (
                (self.gpu.render_width / 8).max(1),
                (self.gpu.render_height / 8).max(1),
            ),
            (
                (self.gpu.render_width / 16).max(1),
                (self.gpu.render_height / 16).max(1),
            ),
            (
                (self.gpu.render_width / 32).max(1),
                (self.gpu.render_height / 32).max(1),
            ),
        ];
        let bloom_views = [
            create_bloom_mip_view(
                device,
                bloom_dims[0].0,
                bloom_dims[0].1,
                "rustcraft-bloom-mip0",
            ),
            create_bloom_mip_view(
                device,
                bloom_dims[1].0,
                bloom_dims[1].1,
                "rustcraft-bloom-mip1",
            ),
            create_bloom_mip_view(
                device,
                bloom_dims[2].0,
                bloom_dims[2].1,
                "rustcraft-bloom-mip2",
            ),
            create_bloom_mip_view(
                device,
                bloom_dims[3].0,
                bloom_dims[3].1,
                "rustcraft-bloom-mip3",
            ),
            create_bloom_mip_view(
                device,
                bloom_dims[4].0,
                bloom_dims[4].1,
                "rustcraft-bloom-mip4",
            ),
        ];
        let bloom_src_dims = [
            (self.gpu.render_width.max(1), self.gpu.render_height.max(1)),
            bloom_dims[0],
            bloom_dims[1],
            bloom_dims[2],
            bloom_dims[3],
        ];
        let bloom_down_uniforms: [wgpu::Buffer; 5] = std::array::from_fn(|i| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("rustcraft-bloom-down-u"),
                contents: bytemuck::bytes_of(&BloomUniform {
                    params: [
                        1.0 / bloom_src_dims[i].0 as f32,
                        1.0 / bloom_src_dims[i].1 as f32,
                        if i == 0 { 1.0 } else { 0.0 },
                        1.0,
                    ],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        });
        let bloom_up_uniforms: [wgpu::Buffer; 4] = std::array::from_fn(|i| {
            // Up pass i reads from mip (i + 1) and blends onto mip i
            let (sw, sh) = bloom_dims[i + 1];
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("rustcraft-bloom-up-u"),
                contents: bytemuck::bytes_of(&BloomUniform {
                    params: [1.0 / sw as f32, 1.0 / sh as f32, 0.0, 1.25],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        });
        let bloom_down_bgs = [
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_down_uniforms[0],
                &hdr_view,
                &post_sampler,
                "rustcraft-bloom-down-bg0",
            ),
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_down_uniforms[1],
                &bloom_views[0],
                &post_sampler,
                "rustcraft-bloom-down-bg1",
            ),
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_down_uniforms[2],
                &bloom_views[1],
                &post_sampler,
                "rustcraft-bloom-down-bg2",
            ),
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_down_uniforms[3],
                &bloom_views[2],
                &post_sampler,
                "rustcraft-bloom-down-bg3",
            ),
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_down_uniforms[4],
                &bloom_views[3],
                &post_sampler,
                "rustcraft-bloom-down-bg4",
            ),
        ];
        let bloom_up_bgs = [
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_up_uniforms[0],
                &bloom_views[1],
                &post_sampler,
                "rustcraft-bloom-up-bg0",
            ),
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_up_uniforms[1],
                &bloom_views[2],
                &post_sampler,
                "rustcraft-bloom-up-bg1",
            ),
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_up_uniforms[2],
                &bloom_views[3],
                &post_sampler,
                "rustcraft-bloom-up-bg2",
            ),
            create_bloom_bind_group(
                device,
                &bloom_bgl,
                &bloom_up_uniforms[3],
                &bloom_views[4],
                &post_sampler,
                "rustcraft-bloom-up-bg3",
            ),
        ];
        let bloom_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-bloom-layout"),
            bind_group_layouts: &[&bloom_bgl],
            push_constant_ranges: &[],
        });
        let bloom_down_pipeline = build_fullscreen_hdr_pipeline(
            device,
            &bloom_layout,
            &bloom_shader,
            "bloom_vs",
            "bloom_down_fs",
            wgpu::BlendState::REPLACE,
            "rustcraft-bloom-down-pipeline",
        );
        let bloom_up_pipeline = build_fullscreen_hdr_pipeline(
            device,
            &bloom_layout,
            &bloom_shader,
            "bloom_vs",
            "bloom_up_fs",
            wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::REPLACE,
            },
            "rustcraft-bloom-up-pipeline",
        );

        let exposure_views = [
            create_bloom_mip_view(device, 1, 1, "rustcraft-exposure-0"),
            create_bloom_mip_view(device, 1, 1, "rustcraft-exposure-1"),
        ];
        let exposure_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-exposure-uniform"),
            contents: bytemuck::bytes_of(&BloomUniform {
                params: [0.0, 0.0, 0.016, 0.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let exposure_bgs = [
            create_exposure_bind_group(
                device,
                &exposure_bgl,
                &exposure_uniform_buf,
                &bloom_views[4],
                &post_sampler,
                &exposure_views[0],
            ),
            create_exposure_bind_group(
                device,
                &exposure_bgl,
                &exposure_uniform_buf,
                &bloom_views[4],
                &post_sampler,
                &exposure_views[1],
            ),
        ];
        let exposure_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-exposure-layout"),
            bind_group_layouts: &[&exposure_bgl],
            push_constant_ranges: &[],
        });
        let exposure_pipeline = build_fullscreen_hdr_pipeline(
            device,
            &exposure_layout,
            &bloom_shader,
            "bloom_vs",
            "exposure_adapt_fs",
            wgpu::BlendState::REPLACE,
            "rustcraft-exposure-pipeline",
        );

        let godray_views = [
            create_bloom_mip_view(
                device,
                bloom_dims[0].0,
                bloom_dims[0].1,
                "rustcraft-godray-0",
            ),
            create_bloom_mip_view(
                device,
                bloom_dims[0].0,
                bloom_dims[0].1,
                "rustcraft-godray-1",
            ),
        ];
        let volumetric_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-volumetric-uniform"),
            contents: bytemuck::bytes_of(&VolumetricUniform {
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                light_view_proj_far: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos: [0.0; 4],
                sun_dir_rain: [0.45, 0.80, 0.35, 0.0],
                params: [1.0, 0.0, 0.0, 0.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let volumetric_bgs = [
            create_volumetric_bind_group(
                device,
                &volumetric_bgl,
                &volumetric_uniform_buf,
                &self.gpu.depth_view,
                &shadow_array_view,
                &shadow_sampler,
                &godray_views[0],
                &post_sampler,
            ),
            create_volumetric_bind_group(
                device,
                &volumetric_bgl,
                &volumetric_uniform_buf,
                &self.gpu.depth_view,
                &shadow_array_view,
                &shadow_sampler,
                &godray_views[1],
                &post_sampler,
            ),
        ];
        let volumetric_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rustcraft-volumetric-layout"),
            bind_group_layouts: &[&volumetric_bgl],
            push_constant_ranges: &[],
        });
        let volumetric_pipeline = build_fullscreen_hdr_pipeline(
            device,
            &volumetric_layout,
            &volumetric_shader,
            "vol_vs",
            "vol_fs",
            wgpu::BlendState::REPLACE,
            "rustcraft-volumetric-pipeline",
        );

        let dynamic_mask_view =
            create_dynamic_mask_view(device, self.gpu.render_width, self.gpu.render_height);
        let dynamic_mask_pipeline =
            build_dynamic_mask_pipeline(device, &main_layout, &entity_shader);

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
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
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
        let post_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-post-uniform"),
            contents: bytemuck::bytes_of(&PostUniform {
                params: [1.0, 1.0, 0.0, 0.0],
                texel_size: [
                    1.0 / self.gpu.config.width.max(1) as f32,
                    1.0 / self.gpu.config.height.max(1) as f32,
                    0.0,
                    0.0,
                ],
                effect_params: [0.0; 4],
                portal_fade: [0.0, 1.0, 0.0, 1.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let post_bind_groups = [
            create_post_bind_group(
                device,
                &post_bgl,
                &post_uniform_buf,
                &hdr_view,
                &post_sampler,
                &gtao_blur_view,
                &bloom_views[0],
                &godray_views[0],
                &exposure_views[0],
            ),
            create_post_bind_group(
                device,
                &post_bgl,
                &post_uniform_buf,
                &hdr_view,
                &post_sampler,
                &gtao_blur_view,
                &bloom_views[0],
                &godray_views[1],
                &exposure_views[1],
            ),
        ];
        let history_views = [
            create_hdr_view(device, self.gpu.config.width, self.gpu.config.height),
            create_hdr_view(device, self.gpu.config.width, self.gpu.config.height),
        ];
        let custom_post_views = [
            create_hdr_view(device, self.gpu.config.width, self.gpu.config.height),
            create_hdr_view(device, self.gpu.config.width, self.gpu.config.height),
        ];
        let custom_post_bind_groups = [
            create_post_bind_group(
                device,
                &post_bgl,
                &post_uniform_buf,
                &custom_post_views[0],
                &post_sampler,
                &gtao_blur_view,
                &bloom_views[0],
                &godray_views[0],
                &exposure_views[0],
            ),
            create_post_bind_group(
                device,
                &post_bgl,
                &post_uniform_buf,
                &custom_post_views[1],
                &post_sampler,
                &gtao_blur_view,
                &bloom_views[0],
                &godray_views[1],
                &exposure_views[1],
            ),
        ];
        let post_history_bind_groups = [
            create_post_bind_group(
                device,
                &post_bgl,
                &post_uniform_buf,
                &history_views[0],
                &post_sampler,
                &gtao_blur_view,
                &bloom_views[0],
                &godray_views[0],
                &exposure_views[0],
            ),
            create_post_bind_group(
                device,
                &post_bgl,
                &post_uniform_buf,
                &history_views[1],
                &post_sampler,
                &gtao_blur_view,
                &bloom_views[0],
                &godray_views[1],
                &exposure_views[1],
            ),
        ];
        let taa_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-taa-shader"),
            source: wgpu::ShaderSource::Wgsl(rc_shaders::TEMPORAL_WGSL.into()),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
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
                jitter_dims: [
                    0.0,
                    0.0,
                    self.gpu.render_width as f32,
                    self.gpu.render_height as f32,
                ],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let taa_bind_groups = [
            create_taa_bind_group(
                device,
                &taa_bgl,
                &taa_uniform_buf,
                &hdr_view,
                &history_views[0],
                &self.gpu.depth_view,
                &post_sampler,
                &dynamic_mask_view,
                &self.gpu.hand_depth_view,
            ),
            create_taa_bind_group(
                device,
                &taa_bgl,
                &taa_uniform_buf,
                &hdr_view,
                &history_views[1],
                &self.gpu.depth_view,
                &post_sampler,
                &dynamic_mask_view,
                &self.gpu.hand_depth_view,
            ),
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
            atlas_view,
            atlas_normal_tex,
            atlas_normal_view,
            atlas_specular_tex,
            atlas_specular_view,
            atlas_width: atlas.width,
            atlas_height: atlas.height,
            atlas_mip_levels,
            entity_atlas_tex,
            entity_atlas_view,
            entity_atlas_width: atlas.entity_atlas.width,
            entity_atlas_height: atlas.entity_atlas.height,
            gui_icon_tex,
            gui_icon_view,
            gui_icon_width: atlas.gui_icon_atlas.width,
            gui_icon_height: atlas.gui_icon_atlas.height,
            env_textures,
            entity_atlas_rects: atlas.entity_atlas.rects.clone(),
            particle_defs: atlas.particle_defs.clone(),
            dynamic_skin_pool: rc_assets::DynamicSkinPool::new(
                atlas.entity_atlas.dynamic_skin_slots.clone(),
                atlas.entity_atlas.dynamic_cape_slots.clone(),
                atlas.entity_atlas.dynamic_map_slots.clone(),
                atlas.entity_atlas.dynamic_banner_slots.clone(),
            ),
            banner_pattern_masks: rc_assets::BannerPatternMaskCache::from_entity_atlas(
                &atlas.entity_atlas,
            ),
            animated_tiles: atlas.animated_tiles.clone(),
            last_anim_step: u64::MAX,
            shadow_array_view,
            shadow_cascade_views,
            shadow_color_view,
            shadow_sampler,
            shadow_bgl,
            shadow_layout,
            main_bgl,
            main_layout,
            post_layout,
            shadow_near_pipeline,
            shadow_far_pipeline,
            shadow_color_pipeline,
            sky_pipeline,
            cloud_pipeline,
            opaque_pipeline,
            water_pipeline,
            line_pipeline,
            entity_pipeline,
            particle_instanced_pipeline,
            particle_quad_vbo,
            particle_quad_ibo,
            entity_translucent_pipeline,
            entity_shadow_pipeline,
            paperdoll_pipeline,
            hud_tex_pipeline,
            hdr_tex,
            hdr_view,
            scene_opaque_color_tex,
            scene_opaque_color_view,
            scene_opaque_depth_tex,
            scene_opaque_depth_view,
            history_views,
            taa_pipeline,
            taa_bgl,
            taa_uniform_buf,
            taa_bind_groups,
            gtao_raw_view,
            gtao_blur_view,
            gtao_bgl,
            gtao_blur_bgl,
            gtao_uniform_buf,
            gtao_bind_group,
            gtao_blur_bind_group,
            gtao_pipeline,
            gtao_blur_pipeline,
            bloom_bgl,
            exposure_bgl,
            volumetric_bgl,
            bloom_views,
            bloom_down_uniforms,
            bloom_up_uniforms,
            bloom_down_bgs,
            bloom_up_bgs,
            bloom_down_pipeline,
            bloom_up_pipeline,
            exposure_views,
            exposure_uniform_buf,
            exposure_bgs,
            exposure_pipeline,
            godray_views,
            volumetric_uniform_buf,
            volumetric_bgs,
            volumetric_pipeline,
            dynamic_mask_view,
            dynamic_mask_pipeline,
            post_pipeline,
            custom_post_passes: Vec::new(),
            active_pass_graph: None,
            shader_source_hash: hash_shader_sources(
                &shader_pack.world_wgsl_with_options(shader_option_values),
                &shader_pack.post_wgsl_with_options(shader_option_values),
                &shader_pack.extra_post_passes(shader_option_values),
            ),
            post_bgl,
            post_sampler,
            post_uniform_buf,
            post_bind_groups,
            post_history_bind_groups,
            custom_post_views,
            custom_post_bind_groups,
            global_uniform_buf,
            paperdoll_uniform_buf,
            shadow_bind_group,
            main_bind_group,
            paperdoll_bind_group,
            sections: std::collections::HashMap::new(),
            slab_arena: GpuArena::new(),
            occluder_only: std::collections::HashMap::new(),
            atlas_rgba: atlas.rgba.clone(),
            extruded_item_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
            render_meta,
            destroy_stages,
            fire_tiles,
        });
        self.upload_meshes(meshes);
    }

    /// Hot-reload the 3D world, shadow, sky, water & post-process GPU pipelines
    /// from any built-in or external `ShaderPack` at runtime.
    /// Skips recompilation (0ms switch) when WGSL sources are unchanged, and uses a
    /// `wgpu` validation error scope so broken external shader packs never crash the client.
    pub fn upload_meshes(&mut self, meshes: Vec<(SectionPos, SectionMesh)>) {
        let wrapped = meshes.into_iter().map(|(p, m)| (p, m, None)).collect();
        self.upload_meshes_with_biomes(wrapped);
    }

    /// Replace the entire per-section GPU cache (used on world load / dimension switch / clear).
    pub fn upload_meshes_with_biomes(
        &mut self,
        meshes: Vec<(
            SectionPos,
            SectionMesh,
            Option<([f32; 3], [f32; 3], [f32; 3])>,
        )>,
    ) {
        let Some(world) = self.world.as_mut() else {
            self.section_count = meshes.len();
            return;
        };
        world.sections.clear();
        world.slab_arena.clear();
        world.occluder_only.clear();
        let mut total_bytes = 0usize;
        for (pos, mesh, biome_tints) in meshes {
            if let Some(entry) = GpuSectionEntry::from_mesh(
                &self.gpu.device,
                &self.gpu.queue,
                &mut world.slab_arena,
                pos,
                &mesh,
                biome_tints,
            ) {
                total_bytes += entry.vbo_bytes();
                world.sections.insert(pos, entry);
            } else if mesh.visibility != rc_mesh::FaceConnectivity::ALL {
                world.occluder_only.insert(pos, mesh.visibility);
            }
        }
        self.section_count = world.sections.len();
        self.total_sections = world.sections.len();
        self.mega_vbo_bytes = total_bytes;
        self.arena_used_bytes = world.slab_arena.used_bytes();
        self.arena_capacity_bytes = world.slab_arena.allocated_pool_bytes();
        if world.sections.is_empty() {
            self.visible_sections = 0;
            self.history_valid = false;
            self.fx_history_valid = false;
        }
        self.visibility_generation = self.visibility_generation.wrapping_add(1);
    }

    /// O(1) incremental GPU upload for a single modified/streamed section.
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
            old.free_from_arena(&mut world.slab_arena);
        }
        world.occluder_only.remove(&pos);
        if let Some(entry) = GpuSectionEntry::from_mesh(
            &self.gpu.device,
            &self.gpu.queue,
            &mut world.slab_arena,
            pos,
            mesh,
            biome_tints,
        ) {
            self.mega_vbo_bytes += entry.vbo_bytes();
            world.sections.insert(pos, entry);
        } else if mesh.visibility != rc_mesh::FaceConnectivity::ALL {
            world.occluder_only.insert(pos, mesh.visibility);
        }
        self.section_count = world.sections.len();
        self.arena_used_bytes = world.slab_arena.used_bytes();
        self.arena_capacity_bytes = world.slab_arena.allocated_pool_bytes();
        self.visibility_generation = self.visibility_generation.wrapping_add(1);
    }

    /// True if `pos` passed the latest camera-origin directed occlusion graph traversal.
    #[inline]
    pub fn is_section_visible(&self, pos: SectionPos) -> bool {
        self.occlusion_traverser.is_visible(pos)
    }

    /// O(1) VRAM reclamation for a single emptied/unloaded section.
    #[allow(dead_code)]
    pub fn remove_section_mesh(&mut self, pos: SectionPos) {
        let Some(world) = self.world.as_mut() else {
            return;
        };
        let removed_occ = world.occluder_only.remove(&pos).is_some();
        if let Some(old) = world.sections.remove(&pos) {
            self.mega_vbo_bytes = self.mega_vbo_bytes.saturating_sub(old.vbo_bytes());
            old.free_from_arena(&mut world.slab_arena);
            self.section_count = world.sections.len();
            self.arena_used_bytes = world.slab_arena.used_bytes();
            self.arena_capacity_bytes = world.slab_arena.allocated_pool_bytes();
            self.visibility_generation = self.visibility_generation.wrapping_add(1);
        } else if removed_occ {
            self.visibility_generation = self.visibility_generation.wrapping_add(1);
        }
    }

    /// F34: Synchronously reclaim GPU slab allocations and occlusion entries for a single
    /// unloaded chunk column `(chunk_x, chunk_z)` without allocating a temporary `HashSet`.
    pub fn remove_chunk_column(&mut self, chunk_x: i32, chunk_z: i32) -> usize {
        let Some(world) = self.world.as_mut() else {
            return 0;
        };
        let mut reclaimed = 0usize;
        let prev_len = world.sections.len() + world.occluder_only.len();
        let arena = &mut world.slab_arena;
        world.sections.retain(|sp, entry| {
            if sp.x == chunk_x && sp.z == chunk_z {
                reclaimed += entry.vbo_bytes();
                entry.free_from_arena(arena);
                false
            } else {
                true
            }
        });
        world
            .occluder_only
            .retain(|sp, _| sp.x != chunk_x || sp.z != chunk_z);
        let removed = prev_len.saturating_sub(world.sections.len() + world.occluder_only.len());
        if removed > 0 {
            self.visibility_generation = self.visibility_generation.wrapping_add(1);
        }
        self.mega_vbo_bytes = self.mega_vbo_bytes.saturating_sub(reclaimed);
        self.section_count = world.sections.len();
        self.total_sections = world.sections.len();
        self.arena_used_bytes = world.slab_arena.used_bytes();
        self.arena_capacity_bytes = world.slab_arena.allocated_pool_bytes();
        removed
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
        let prev_len = world.sections.len() + world.occluder_only.len();
        let arena = &mut world.slab_arena;
        world.sections.retain(|sp, entry| {
            if cols.contains(&(sp.x, sp.z)) {
                reclaimed += entry.vbo_bytes();
                entry.free_from_arena(arena);
                false
            } else {
                true
            }
        });
        world
            .occluder_only
            .retain(|sp, _| !cols.contains(&(sp.x, sp.z)));
        if world.sections.len() + world.occluder_only.len() != prev_len {
            self.visibility_generation = self.visibility_generation.wrapping_add(1);
        }
        self.mega_vbo_bytes = self.mega_vbo_bytes.saturating_sub(reclaimed);
        self.section_count = world.sections.len();
        self.total_sections = world.sections.len();
        self.arena_used_bytes = world.slab_arena.used_bytes();
        self.arena_capacity_bytes = world.slab_arena.allocated_pool_bytes();
    }

    /// F34: Release all chunk VRAM, occlusion maps, extruded item cache, per-frame draw scratch,
    /// and temporal TAA/volumetric history on dimension switch, reconfiguration, or disconnect.
    pub fn clear_world_cache(&mut self) {
        if let Some(world) = self.world.as_mut() {
            world.sections.clear();
            world.slab_arena.clear();
            world.occluder_only.clear();
            world.extruded_item_cache.borrow_mut().clear();
        }
        self.scratch.shadow_near_allocs.clear();
        self.scratch.shadow_far_allocs.clear();
        self.scratch.shadow_color_allocs.clear();
        self.scratch.visible_opaque_sections.clear();
        self.scratch.visible_water_sections.clear();
        self.scratch.indirect_cmds.clear();
        self.scratch.indirect_spans_near.clear();
        self.scratch.indirect_spans_far.clear();
        self.scratch.indirect_spans_color.clear();
        self.scratch.indirect_spans_opaque.clear();
        self.scratch.indirect_spans_water.clear();
        self.section_count = 0;
        self.total_sections = 0;
        self.visible_sections = 0;
        self.mega_vbo_bytes = 0;
        self.arena_used_bytes = 0;
        self.arena_capacity_bytes = 0;
        self.last_draw_calls = 0;
        self.history_valid = false;
        self.fx_history_valid = false;
        self.visibility_generation = self.visibility_generation.wrapping_add(1);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_chunk_and_shadow_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        camera: &Camera,
        light_view_proj: Mat4,
        light_view_proj_far: Mat4,
        overlay: &UiOverlayData<'_>,
        ent: &EntityPassUploads,
    ) {
        let Some(world) = self.world.as_ref() else {
            return;
        };
        let cam_frustum = ent.cam_frustum;
        let entity_count = ent.entity_count;
        let entity_translucent_count = ent.entity_translucent_count;
        let entity_shadow_count = ent.entity_shadow_count;
        let line_count = ent.line_count;
        let use_shadows = overlay.shader_params.uses_shadows && !world.sections.is_empty();

        // 1. Collect & sort shadow-cascade visible sections before encoding passes so all
        //    DrawIndexedIndirect commands upload in one coalesced GPU transfer.
        if use_shadows {
            let shadow_frustum_near =
                rc_mesh::frustum::FrustumPlanes::from_view_proj(light_view_proj.to_cols_array_2d());
            let shadow_frustum_far = rc_mesh::frustum::FrustumPlanes::from_view_proj(
                light_view_proj_far.to_cols_array_2d(),
            );
            for (&spos, sec) in &world.sections {
                if let Some(alloc) = sec.opaque {
                    if shadow_frustum_near.intersects_section_padded(spos, 0.5) {
                        self.scratch.shadow_near_allocs.push(alloc);
                    }
                    if shadow_frustum_far.intersects_section_padded(spos, 0.5) {
                        self.scratch.shadow_far_allocs.push(alloc);
                    }
                }
                if overlay.shader_params.colored_shadows {
                    if let Some(alloc) = sec.water {
                        if shadow_frustum_near.intersects_section_padded(spos, 0.5) {
                            self.scratch.shadow_color_allocs.push(alloc);
                        }
                    }
                }
            }
            self.scratch
                .shadow_near_allocs
                .sort_unstable_by_key(|a| a.page_id);
            self.scratch
                .shadow_far_allocs
                .sort_unstable_by_key(|a| a.page_id);
            self.scratch
                .shadow_color_allocs
                .sort_unstable_by_key(|a| a.page_id);
        }

        // 2. Camera frustum + occlusion-graph traversal for main terrain & water passes.
        let cam_sec = SectionPos::new(
            (camera.pos.x.floor() as i32).div_euclid(16),
            (camera.pos.y.floor() as i32).div_euclid(16),
            (camera.pos.z.floor() as i32).div_euclid(16),
        );
        let mut min_sec_y = cam_sec.y;
        let mut max_sec_y = cam_sec.y;
        for &sp in world.sections.keys() {
            min_sec_y = min_sec_y.min(sp.y);
            max_sec_y = max_sec_y.max(sp.y);
        }
        let occ_rd = (overlay.video_settings.render_distance.max(2) as i32) + 2;
        self.occlusion_traverser.traverse(
            cam_sec,
            cam_frustum,
            occ_rd,
            min_sec_y,
            max_sec_y,
            self.visibility_generation,
            |sp| {
                if let Some(entry) = world.sections.get(&sp) {
                    entry.visibility
                } else if let Some(&vis) = world.occluder_only.get(&sp) {
                    vis
                } else {
                    // Loaded/unmeshed air sections default to ALL so distant terrain is never falsely occluded.
                    rc_mesh::FaceConnectivity::ALL
                }
            },
        );

        let frame_tot_secs = world.sections.len();
        let mut frame_frustum_secs = 0usize;
        let mut frame_drawn_secs = 0usize;
        let fog_cull_r = (overlay.video_settings.render_distance.max(2) as f32) * 16.0 + 28.0;
        let fog_cull_d2 = fog_cull_r * fog_cull_r;
        let use_fog_occ = overlay.video_settings.use_fog_occlusion;
        for (&spos, sec) in &world.sections {
            if cam_frustum.intersects_section(spos) {
                frame_frustum_secs += 1;
                if self.occlusion_traverser.is_visible(spos) {
                    let center = Vec3::new(
                        spos.x as f32 * 16.0 + 8.0,
                        spos.y as f32 * 16.0 + 8.0,
                        spos.z as f32 * 16.0 + 8.0,
                    );
                    let d2 = center.distance_squared(camera.pos);
                    if use_fog_occ && d2 > fog_cull_d2 {
                        continue;
                    }
                    frame_drawn_secs += 1;
                    if let Some(alloc) = sec.opaque {
                        self.scratch.visible_opaque_sections.push((d2, alloc));
                    }
                    if let Some(alloc) = sec.water {
                        self.scratch.visible_water_sections.push((d2, alloc));
                    }
                }
            }
        }
        let frame_vis_secs = frame_drawn_secs;

        // Sort opaque by (page_id, front-to-back) for single-bind Early-Z; water back-to-front.
        self.scratch
            .visible_opaque_sections
            .sort_unstable_by(|a, b| {
                a.1.page_id
                    .cmp(&b.1.page_id)
                    .then_with(|| a.0.total_cmp(&b.0))
            });
        self.scratch
            .visible_water_sections
            .sort_unstable_by(|a, b| b.0.total_cmp(&a.0));

        // 3. Hardware Multi-Draw Indirect batching (R64): pack all visible draws into one buffer.
        let use_indirect = self.gpu.supports_multi_draw_indirect
            && overlay.video_settings.allow_direct_memory_access;
        if use_indirect {
            self.scratch.indirect_cmds.clear();
            if use_shadows {
                append_indirect_spans(
                    &self.scratch.shadow_near_allocs,
                    &mut self.scratch.indirect_cmds,
                    &mut self.scratch.indirect_spans_near,
                );
                append_indirect_spans(
                    &self.scratch.shadow_far_allocs,
                    &mut self.scratch.indirect_cmds,
                    &mut self.scratch.indirect_spans_far,
                );
                if overlay.shader_params.colored_shadows {
                    append_indirect_spans(
                        &self.scratch.shadow_color_allocs,
                        &mut self.scratch.indirect_cmds,
                        &mut self.scratch.indirect_spans_color,
                    );
                }
            }
            append_indirect_spans_pairs(
                &self.scratch.visible_opaque_sections,
                &mut self.scratch.indirect_cmds,
                &mut self.scratch.indirect_spans_opaque,
            );
            append_indirect_spans_pairs(
                &self.scratch.visible_water_sections,
                &mut self.scratch.indirect_cmds,
                &mut self.scratch.indirect_spans_water,
            );
            self.scratch.indirect_buf.upload(
                &self.gpu.device,
                &self.gpu.queue,
                &self.scratch.indirect_cmds,
            );
        }

        let indirect_buf = if use_indirect {
            self.scratch.indirect_buf.buffer()
        } else {
            None
        };
        let mut frame_draw_calls = 0u32;

        // Pass 0: W73 2-Cascade 2048x2048 CSM (Near 0..36m + Far 36..200m, cutout alpha discard)
        //       + 1024x1024 Translucent Colored Shadow Map (stained glass, ice, slime, water).
        if use_shadows {
            // Pass 0a: Near Cascade (layer 0, 0..36m, opaque + cutout + entities)
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-shadow-near-pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &world.shadow_cascade_views[0],
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                });
                pass.set_pipeline(&world.shadow_near_pipeline);
                pass.set_bind_group(0, &world.shadow_bind_group, &[]);
                frame_draw_calls += draw_slab_allocs(
                    &mut pass,
                    &world.slab_arena,
                    &self.scratch.shadow_near_allocs,
                    indirect_buf,
                    &self.scratch.indirect_spans_near,
                );
                if let Some(eslice) = self
                    .scratch
                    .entity_shadow_vb
                    .slice_for::<EntityVertex>(entity_shadow_count)
                {
                    pass.set_pipeline(&world.entity_shadow_pipeline);
                    pass.set_vertex_buffer(0, eslice);
                    pass.draw(0..entity_shadow_count, 0..1);
                    frame_draw_calls += 1;
                }
            }

            // Pass 0b: Far Cascade (layer 1, 36..200m, distant terrain & forest shadows)
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-shadow-far-pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &world.shadow_cascade_views[1],
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    occlusion_query_set: None,
                    timestamp_writes: None,
                });
                pass.set_pipeline(&world.shadow_far_pipeline);
                pass.set_bind_group(0, &world.shadow_bind_group, &[]);
                frame_draw_calls += draw_slab_allocs(
                    &mut pass,
                    &world.slab_arena,
                    &self.scratch.shadow_far_allocs,
                    indirect_buf,
                    &self.scratch.indirect_spans_far,
                );
            }

            // Pass 0c: 1024x1024 Translucent Colored Shadow Map (stained glass, ice, slime, water)
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("rustcraft-shadow-color-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &world.shadow_color_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: None,
                });
                if overlay.shader_params.colored_shadows {
                    pass.set_pipeline(&world.shadow_color_pipeline);
                    pass.set_bind_group(0, &world.shadow_bind_group, &[]);
                    frame_draw_calls += draw_slab_allocs(
                        &mut pass,
                        &world.slab_arena,
                        &self.scratch.shadow_color_allocs,
                        indirect_buf,
                        &self.scratch.indirect_spans_color,
                    );
                }
            }
        }

        // Pass 1a: HDR 3D Sky, Opaque Terrain, Opaque/Cutout Entities & Clouds.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-world-opaque-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &world.hdr_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.45,
                            g: 0.68,
                            b: 1.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.gpu.depth_view,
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
            frame_draw_calls += 1;

            if !self.scratch.visible_opaque_sections.is_empty() {
                pass.set_pipeline(&world.opaque_pipeline);
                frame_draw_calls += draw_slab_alloc_pairs(
                    &mut pass,
                    &world.slab_arena,
                    &self.scratch.visible_opaque_sections,
                    indirect_buf,
                    &self.scratch.indirect_spans_opaque,
                );
            }
            if let Some(eslice) = self
                .scratch
                .entity_vb
                .slice_for::<EntityVertex>(entity_count)
            {
                pass.set_pipeline(&world.entity_pipeline);
                pass.set_vertex_buffer(0, eslice);
                pass.draw(0..entity_count, 0..1);
                frame_draw_calls += 1;
            }
            if let Some(pslice) = self
                .scratch
                .particle_vb
                .slice_for::<rc_gameplay::particles::ParticleInstance>(ent.particle_count)
            {
                pass.set_pipeline(&world.particle_instanced_pipeline);
                pass.set_vertex_buffer(0, world.particle_quad_vbo.slice(..));
                pass.set_vertex_buffer(1, pslice);
                pass.set_index_buffer(world.particle_quad_ibo.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..6, 0, 0..ent.particle_count);
                frame_draw_calls += 1;
            }
            // W42: Depth-tested 3D Fancy / 2D Fast clouds using real `clouds.png`
            if overlay.video_settings.clouds > 0 && overlay.dimension_id == 0 {
                pass.set_pipeline(&world.cloud_pipeline);
                pass.draw(0..3, 0..1);
                frame_draw_calls += 1;
            }
        }

        // W75/W76: Snapshot opaque HDR color & depth before translucent pass for water refraction, Beer-Lambert depth, foam & SSR.
        if overlay.shader_params.post_params[0] > 0.5 {
            let copy_extent = wgpu::Extent3d {
                width: self.gpu.render_width.max(1),
                height: self.gpu.render_height.max(1),
                depth_or_array_layers: 1,
            };
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &world.hdr_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &world.scene_opaque_color_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                copy_extent,
            );
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.gpu.depth_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::DepthOnly,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &world.scene_opaque_depth_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::DepthOnly,
                },
                copy_extent,
            );
        }

        // Pass 1b: Translucent water/glass (with real opaque refraction & SSR), translucent entities & block outline.
        if !self.scratch.visible_water_sections.is_empty()
            || entity_translucent_count > 0
            || line_count > 0
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rustcraft-world-translucent-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &world.hdr_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.gpu.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_bind_group(0, &world.main_bind_group, &[]);
            if !self.scratch.visible_water_sections.is_empty() {
                pass.set_pipeline(&world.water_pipeline);
                frame_draw_calls += draw_slab_alloc_pairs(
                    &mut pass,
                    &world.slab_arena,
                    &self.scratch.visible_water_sections,
                    indirect_buf,
                    &self.scratch.indirect_spans_water,
                );
            }
            if let Some(tslice) = self
                .scratch
                .entity_translucent_vb
                .slice_for::<EntityVertex>(entity_translucent_count)
            {
                pass.set_pipeline(&world.entity_translucent_pipeline);
                pass.set_vertex_buffer(0, tslice);
                pass.draw(0..entity_translucent_count, 0..1);
                frame_draw_calls += 1;
            }
            if let Some(lslice) = self.scratch.line_vb.slice_for::<LineVertex>(line_count) {
                pass.set_bind_group(0, &world.shadow_bind_group, &[]);
                pass.set_pipeline(&world.line_pipeline);
                pass.set_vertex_buffer(0, lslice);
                pass.draw(0..line_count, 0..1);
                frame_draw_calls += 1;
            }
        }

        self.last_draw_calls = frame_draw_calls;
        self.arena_used_bytes = world.slab_arena.used_bytes();
        self.arena_capacity_bytes = world.slab_arena.allocated_pool_bytes();
        self.visible_sections = frame_vis_secs;
        self.total_sections = frame_tot_secs;
        self.occlusion_stats = rc_mesh::OcclusionStats {
            drawn: frame_drawn_secs,
            frustum: frame_frustum_secs,
            total: frame_tot_secs,
        };
    }
}
