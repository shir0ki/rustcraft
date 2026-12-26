//! Off-thread GPU world pipeline, texture, uniform buffer & bind-group initialization.

use glam::Mat4;
use wgpu::util::DeviceExt;

use rc_assets::{ATLAS_COLS, VanillaAtlas};

use super::super::atlas_gpu::{
    EnvGpuTextures, atlas_mip_level_count, create_atlas_texture_and_upload,
    create_entity_atlas_texture_and_upload, create_pbr_atlas_texture_and_upload,
};
use super::super::gpu_arena::GpuArena;
use super::super::pipelines::{
    build_dynamic_mask_pipeline, build_entity_pipeline, build_entity_shadow_pipeline,
    build_entity_translucent_pipeline, build_fullscreen_hdr_pipeline, build_gtao_pipeline,
    build_hud_tex_pipeline, build_line_pipeline, build_particle_instanced_pipeline, build_pipeline,
    build_post_pipeline, build_shadow_color_pipeline, build_sky_pipeline, build_taa_pipeline,
    create_bloom_bind_group, create_bloom_mip_view, create_depth_texture_and_view,
    create_dynamic_mask_view, create_exposure_bind_group, create_gtao_bind_group,
    create_gtao_blur_bind_group, create_gtao_view, create_hdr_texture_and_view, create_hdr_view,
    create_post_bind_group, create_taa_bind_group, create_volumetric_bind_group,
};
use super::super::types::{
    BloomUniform, GpuGlobals, GtaoUniform, PostUniform, TemporalUniform, VolumetricUniform,
    WorldGpu,
};
use super::super::{GpuRenderer, HDR_FORMAT, SHADOW_MAP_SIZE};
use super::{
    GpuWorldInitContext, PreparedWorldGpu, SHADOW_FAR_DEPTH_BIAS, SHADOW_NEAR_DEPTH_BIAS,
    build_cloud_pipeline, build_shadow_cascade_pipeline,
};

impl GpuRenderer {
    pub fn build_world_gpu_offthread(
        ctx: &GpuWorldInitContext,
        atlas: &VanillaAtlas,
        world_wgsl: &str,
        post_wgsl: &str,
        shader_source_hash: u64,
    ) -> PreparedWorldGpu {
        let t_total = std::time::Instant::now();
        let device = &ctx.device;
        let queue = &ctx.queue;
        let format = ctx.format;
        let render_width = ctx.render_width;
        let render_height = ctx.render_height;
        let surface_width = ctx.surface_width;
        let surface_height = ctx.surface_height;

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
        let t_tex_ms = t_total.elapsed().as_secs_f32() * 1000.0;
        let t_pipe = std::time::Instant::now();

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-world-shader"),
            source: wgpu::ShaderSource::Wgsl(world_wgsl.into()),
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
            render_width,
            render_height,
            "rustcraft-scene-opaque-color",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let (scene_opaque_depth_tex, scene_opaque_depth_view) = create_depth_texture_and_view(
            device,
            render_width,
            render_height,
            "rustcraft-scene-opaque-depth",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );

        let c = atlas.core;
        let render_meta = [ATLAS_COLS, 0, 0, c.stone];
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
            build_hud_tex_pipeline(device, &main_layout, &ctx.hud_shader, format);

        // HDR offscreen color target (sized to internal upscaler resolution) + FSR 1.0 / Bloom post pass
        let (hdr_tex, hdr_view) = create_hdr_texture_and_view(
            device,
            render_width,
            render_height,
            "rustcraft-hdr-color",
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rustcraft-post-shader"),
            source: wgpu::ShaderSource::Wgsl(post_wgsl.into()),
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
            render_width,
            render_height,
            "rustcraft-gtao-raw",
        );
        let gtao_blur_view = create_gtao_view(
            device,
            render_width,
            render_height,
            "rustcraft-gtao-blur",
        );
        let gtao_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rustcraft-gtao-uniform"),
            contents: bytemuck::bytes_of(&GtaoUniform {
                inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                camera_pos: [0.0; 4],
                params: [
                    render_width.max(1) as f32,
                    render_height.max(1) as f32,
                    (render_width / 2).max(1) as f32,
                    (render_height / 2).max(1) as f32,
                ],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let gtao_bind_group =
            create_gtao_bind_group(device, &gtao_bgl, &gtao_uniform_buf, &ctx.depth_view);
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
                (render_width / 2).max(1),
                (render_height / 2).max(1),
            ),
            (
                (render_width / 4).max(1),
                (render_height / 4).max(1),
            ),
            (
                (render_width / 8).max(1),
                (render_height / 8).max(1),
            ),
            (
                (render_width / 16).max(1),
                (render_height / 16).max(1),
            ),
            (
                (render_width / 32).max(1),
                (render_height / 32).max(1),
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
            (render_width.max(1), render_height.max(1)),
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
                &ctx.depth_view,
                &shadow_array_view,
                &shadow_sampler,
                &godray_views[0],
                &post_sampler,
            ),
            create_volumetric_bind_group(
                device,
                &volumetric_bgl,
                &volumetric_uniform_buf,
                &ctx.depth_view,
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
            create_dynamic_mask_view(device, render_width, render_height);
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
                    1.0 / surface_width.max(1) as f32,
                    1.0 / surface_height.max(1) as f32,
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
            create_hdr_view(device, surface_width, surface_height),
            create_hdr_view(device, surface_width, surface_height),
        ];
        let custom_post_views = [
            create_hdr_view(device, surface_width, surface_height),
            create_hdr_view(device, surface_width, surface_height),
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
                    render_width as f32,
                    render_height as f32,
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
                &ctx.depth_view,
                &post_sampler,
                &dynamic_mask_view,
                &ctx.hand_depth_view,
            ),
            create_taa_bind_group(
                device,
                &taa_bgl,
                &taa_uniform_buf,
                &hdr_view,
                &history_views[1],
                &ctx.depth_view,
                &post_sampler,
                &dynamic_mask_view,
                &ctx.hand_depth_view,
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
        let t_pipe_ms = t_pipe.elapsed().as_secs_f32() * 1000.0;
        let t_total_ms = t_total.elapsed().as_secs_f32() * 1000.0;
        log::info!(
            "[gpu-init] off-thread WorldGpu build complete: textures={t_tex_ms:.0}ms, shaders_pipelines={t_pipe_ms:.0}ms, total={t_total_ms:.0}ms"
        );

        let world = WorldGpu {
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
            shader_source_hash,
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
        };
        PreparedWorldGpu {
            world,
            built_surface_size: (surface_width, surface_height),
            built_render_size: (render_width, render_height),
        }
    }
}
