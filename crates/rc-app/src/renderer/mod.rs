use std::sync::Arc;

use glam::{Mat4, Vec3};
use winit::window::Window;

use crate::camera::Camera;

pub(super) const SHADOW_MAP_SIZE: u32 = 2048;
pub(super) const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

mod atlas_gpu;
mod chunk_pass;
mod entity_pass;
mod gpu_arena;
mod gpu_context;
mod hud_geom;
mod pipelines;
mod post_pass;
mod types;
mod ui_pass;

pub(crate) use hud_geom::push_tex_rect;
pub use hud_geom::{
    push_entity_atlas_subrect, push_inventory_item_icon, push_inventory_stack_icon,
    push_isometric_block_icon, push_official_button_9slice, push_tex_rect_uv,
    push_tiled_gui_sprite, push_tiled_gui_sprite_clipped_x, push_tiled_gui_sprite_clipped_y,
    push_tiled_gui_sprite_clipped_y_top_down,
};
pub(crate) use types::EntityVertex;
pub use types::{
    ActiveMapRenderInfo, CrossbowProjectile, EntityRenderInfo, HandUsePose, HeldItemRenderInfo,
    HotbarIcon, HudTexVertex, HudVertex, MapMarkerInfo, OffhandRenderInfo, RangedWeaponState,
    UiOverlayData,
};

use atlas_gpu::PanoramaGpu;
use gpu_context::GpuContext;
use pipelines::build_hud_pipeline;
use types::{FrameScratch, GpuGlobals, PostUniform, TemporalUniform, WorldGpu};

pub struct GpuRenderer {
    gpu: GpuContext,
    frame_index: u64,
    prev_view_proj: Mat4,
    history_valid: bool,
    fx_history_valid: bool,
    last_elapsed_secs: f32,
    history_idx: usize,
    hud_pipeline: wgpu::RenderPipeline,
    crosshair_pipeline: wgpu::RenderPipeline,
    glyph_atlas_tex: wgpu::Texture,
    glyph_bind_group: wgpu::BindGroup,
    hud_shader: wgpu::ShaderModule,
    world: Option<WorldGpu>,
    panorama: Option<PanoramaGpu>,
    pub backend_name: String,
    pub adapter_name: String,
    pub mega_vbo_bytes: usize,
    pub visible_sections: usize,
    pub total_sections: usize,
    pub occlusion_stats: rc_mesh::OcclusionStats,
    occlusion_traverser: rc_mesh::OcclusionGraphTraverser,
    visibility_generation: u64,
    section_count: usize,
    pending_screenshot_dir: Option<std::path::PathBuf>,
    in_flight_screenshots: Vec<crate::screenshot::InFlightScreenshot>,
    screenshot_done_tx: std::sync::mpsc::Sender<Result<std::path::PathBuf, String>>,
    screenshot_done_rx: std::sync::mpsc::Receiver<Result<std::path::PathBuf, String>>,
    last_screenshot_result: Option<Result<String, String>>,
    scratch: FrameScratch,
    pub last_gpu_submit_ms: f32,
    pub last_draw_calls: u32,
    pub arena_used_bytes: usize,
    pub arena_capacity_bytes: usize,
    pending_dynamic_uploads: crate::assets::skin_cache::DynamicUploadBudgetQueue,
    dynamic_upload_scratch: Vec<crate::assets::skin_cache::PendingDynamicUpload>,
    pending_glyph_uploads: std::collections::VecDeque<crate::ui::font::GlyphAtlasUpload>,
    pub(crate) modern_ui: Option<crate::ui::modern_ui::ModernUiBackend>,
}

impl GpuRenderer {
    /// Fast startup path: initialize only the surface + lightweight 2D HUD pipeline
    /// so the loading window renders its first frame immediately.
    pub fn new_splash(window: Arc<Window>, backend_override: Option<&str>) -> Self {
        let (gpu, backend_name, adapter_name) = GpuContext::new(window, backend_override);
        let hud_shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("rustcraft-ui-hud-shader"),
                source: wgpu::ShaderSource::Wgsl(crate::shaders::UI_HUD_WGSL.into()),
            });
        let glyph_size = crate::ui::font::GLYPH_ATLAS_SIZE;
        let glyph_atlas_tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rustcraft-glyph-atlas-1024"),
            size: wgpu::Extent3d {
                width: glyph_size,
                height: glyph_size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let glyph_atlas_view = glyph_atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let glyph_atlas_sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rustcraft-glyph-atlas-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let glyph_bgl = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("rustcraft-glyph-atlas-bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 14,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 15,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let glyph_bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rustcraft-glyph-atlas-bg"),
            layout: &glyph_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: wgpu::BindingResource::TextureView(&glyph_atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 15,
                    resource: wgpu::BindingResource::Sampler(&glyph_atlas_sampler),
                },
            ],
        });
        let hud_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("rustcraft-hud-layout"),
                bind_group_layouts: &[&glyph_bgl],
                push_constant_ranges: &[],
            });
        let hud_pipeline = build_hud_pipeline(
            &gpu.device,
            &hud_layout,
            &hud_shader,
            gpu.config.format,
            wgpu::BlendState::ALPHA_BLENDING,
        );
        // Authentic Vanilla Java crosshair inversion: GL_ONE_MINUS_DST_COLOR / GL_ONE_MINUS_SRC_COLOR
        let crosshair_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::OneMinusDst,
                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let crosshair_pipeline = build_hud_pipeline(
            &gpu.device,
            &hud_layout,
            &hud_shader,
            gpu.config.format,
            crosshair_blend,
        );

        let (ss_tx, ss_rx) = std::sync::mpsc::channel();
        Self {
            gpu,
            frame_index: 0,
            prev_view_proj: Mat4::IDENTITY,
            history_valid: false,
            fx_history_valid: false,
            last_elapsed_secs: 0.0,
            history_idx: 0,
            hud_pipeline,
            crosshair_pipeline,
            glyph_atlas_tex,
            glyph_bind_group,
            hud_shader,
            world: None,
            panorama: None,
            backend_name,
            adapter_name,
            mega_vbo_bytes: 0,
            visible_sections: 0,
            total_sections: 0,
            occlusion_stats: rc_mesh::OcclusionStats::default(),
            occlusion_traverser: rc_mesh::OcclusionGraphTraverser::new(),
            visibility_generation: 0,
            section_count: 0,
            pending_screenshot_dir: None,
            in_flight_screenshots: Vec::new(),
            screenshot_done_tx: ss_tx,
            screenshot_done_rx: ss_rx,
            last_screenshot_result: None,
            scratch: FrameScratch::new(),
            last_gpu_submit_ms: 0.0,
            last_draw_calls: 0,
            arena_used_bytes: 0,
            arena_capacity_bytes: 0,
            pending_dynamic_uploads: crate::assets::skin_cache::DynamicUploadBudgetQueue::new(),
            dynamic_upload_scratch: Vec::with_capacity(
                crate::assets::skin_cache::MAX_DYNAMIC_UPLOADS_PER_FRAME,
            ),
            pending_glyph_uploads: std::collections::VecDeque::with_capacity(64),
            modern_ui: None,
        }
    }

    pub fn is_world_ready(&self) -> bool {
        self.world.is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        camera: &Camera,
        elapsed_secs: f32,
        sun_angle: f32,
        target_block: Option<([i32; 3], &[[f32; 6]])>,
        entities: &[EntityRenderInfo],
        block_entities: &[crate::block_entities::BlockEntityRenderInfo],
        dropped_items: &[crate::drops::DroppedItemRender],
        arrows: &[crate::projectiles::ArrowRender],
        particles: &[crate::particles::Particle],
        precip_columns: &[crate::weather::PrecipColumn],
        lightning_bolts: &[crate::weather::LightningBolt],
        held_item: HeldItemRenderInfo,
        selected_slot: usize,
        hotbar_icons: &[HotbarIcon],
        overlay: &UiOverlayData<'_>,
        fade_overlay_alpha: f32,
        fade_detail: &str,
        ui_hitboxes: &mut Vec<crate::ui::UiHitbox>,
        chat_span_hitboxes: &mut Vec<crate::ui::multiplayer_hud::ChatSpanHitbox>,
        sample_world_light: impl Fn([f32; 3]) -> (u8, u8),
        modern_ui: Option<(&Window, &mut dyn FnMut(&egui::Context))>,
    ) -> Result<(), wgpu::SurfaceError> {
        self.flush_budgeted_dynamic_uploads();
        self.tick_animated_atlas(elapsed_secs);
        crate::ui::theme::set_active_gui_viewport(
            self.gpu.config.width,
            self.gpu.config.height,
            overlay.video_settings.gui_scale,
        );
        let Some(world) = self.world.as_ref() else {
            ui_hitboxes.clear();
            chat_span_hitboxes.clear();
            if let Some((win, build_ui)) = modern_ui {
                let output = self.gpu.surface.get_current_texture()?;
                let color_view = output
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder =
                    self.gpu
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("rustcraft-modern-ui-standalone-encoder"),
                        });
                {
                    let _clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("rustcraft-modern-ui-clear-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &color_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.047,
                                    g: 0.055,
                                    b: 0.075,
                                    a: 1.0,
                                }),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                }
                self.encode_modern_ui_pass(&mut encoder, &color_view, win, build_ui);
                let gpu_submit_t0 = std::time::Instant::now();
                self.gpu.queue.submit(std::iter::once(encoder.finish()));
                self.last_gpu_submit_ms = gpu_submit_t0.elapsed().as_secs_f32() * 1000.0;
                output.present();
                self.frame_index = self.frame_index.wrapping_add(1);
            }
            return Ok(());
        };
        let aspect = self.aspect();
        let cam: Vec3 = camera.pos;
        let is_temporal = self.gpu.upscaler.is_temporal();
        let jitter_ndc = self.gpu.upscaler.halton_jitter_ndc(
            self.frame_index,
            self.gpu.render_width,
            self.gpu.render_height,
        );
        let z_far =
            Camera::z_far_for_render_distance(overlay.video_settings.render_distance as u32);
        let unjittered_vp = camera.view_proj_with_z_far(aspect, z_far);
        let unjittered_inv_vp = unjittered_vp.inverse();
        let view_proj = if is_temporal {
            camera.view_proj_jittered_with_z_far(aspect, jitter_ndc, z_far)
        } else {
            unjittered_vp
        };
        let inv_view_proj = view_proj.inverse();

        // W73: 2-Cascade texel-snapped sun shadow matrices (Near 0..36m razor-sharp + Far 36..200m landscape).
        let sun_dir = Vec3::new(sun_angle.cos() * 0.92, sun_angle.sin(), 0.38).normalize();
        let build_snapped_cascade = |shadow_half: f32, pull_back: f32, z_far: f32| -> Mat4 {
            let texel_world = (shadow_half * 2.0) / SHADOW_MAP_SIZE as f32;
            let raw_center = Vec3::new(cam.x, cam.y, cam.z);
            let base_view = Mat4::look_at_rh(raw_center + sun_dir * pull_back, raw_center, Vec3::Y);
            let center_ls = base_view.transform_point3(raw_center);
            let snapped_ls = Vec3::new(
                (center_ls.x / texel_world).floor() * texel_world,
                (center_ls.y / texel_world).floor() * texel_world,
                center_ls.z,
            );
            let center = base_view.inverse().transform_point3(snapped_ls);
            let lv = Mat4::look_at_rh(center + sun_dir * pull_back, center, Vec3::Y);
            let lp = Mat4::orthographic_rh(
                -shadow_half,
                shadow_half,
                -shadow_half,
                shadow_half,
                4.0,
                z_far,
            );
            lp * lv
        };
        let light_view_proj = build_snapped_cascade(36.0, 100.0, 230.0);
        let light_view_proj_far = build_snapped_cascade(200.0, 220.0, 520.0);

        let globals = GpuGlobals {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            light_view_proj_far: light_view_proj_far.to_cols_array_2d(),
            camera_pos: [cam.x, cam.y, cam.z, overlay.camera_sky_exposure],
            sun_dir_time: [sun_dir.x, sun_dir.y, sun_dir.z, elapsed_secs],
            render_meta: [
                world.render_meta[0],
                (overlay.dimension_id & 0xFF)
                    | ((overlay.video_settings.clouds as u32 & 0x3) << 8)
                    | ((overlay.video_settings.hide_sky_flashes as u32) << 10)
                    | (((overlay.video_settings.mipmap_levels.min(4) as u32)
                        .min(world.atlas_mip_levels.saturating_sub(1))
                        & 0x7)
                        << 11)
                    | (((overlay.hand_light_level as u32) & 0xF) << 16)
                    | ((overlay.hand_light_soul as u32) << 20)
                    | (((overlay.video_settings.pom_mode.min(2) as u32) & 0x3) << 21),
                world.render_meta[2],
                world.render_meta[3],
            ],
            shader_params: overlay.shader_params.world_params,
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
            biome_water_fog_color: overlay.biome_water_fog_color,
        };
        self.gpu
            .queue
            .write_buffer(&world.global_uniform_buf, 0, bytemuck::bytes_of(&globals));
        if is_temporal {
            let taa_u = TemporalUniform {
                inv_view_proj: unjittered_inv_vp.to_cols_array_2d(),
                prev_view_proj: self.prev_view_proj.to_cols_array_2d(),
                params: [
                    1.0 / self.gpu.render_width.max(1) as f32,
                    1.0 / self.gpu.render_height.max(1) as f32,
                    self.gpu.upscaler.temporal_alpha(),
                    if self.history_valid { 1.0 } else { 0.0 },
                ],
                jitter_dims: [
                    jitter_ndc.0,
                    jitter_ndc.1,
                    self.gpu.render_width as f32,
                    self.gpu.render_height as f32,
                ],
            };
            self.gpu
                .queue
                .write_buffer(&world.taa_uniform_buf, 0, bytemuck::bytes_of(&taa_u));
        }
        let (post_w, post_h) = if is_temporal {
            (self.gpu.config.width.max(1), self.gpu.config.height.max(1))
        } else {
            (self.gpu.render_width.max(1), self.gpu.render_height.max(1))
        };
        let dist_scale = (overlay.video_settings.distortion_effects as f32 / 100.0).clamp(0.0, 1.0);
        let portal_raw = overlay.screen_filters.portal_distortion.clamp(0.0, 1.0);
        let nausea_raw = overlay.nausea_strength.clamp(0.0, 1.0);
        let darkness_scale =
            (overlay.video_settings.darkness_pulsing as f32 / 100.0).clamp(0.0, 1.0);
        let darkness_factor =
            (overlay.screen_filters.darkness_pulse * darkness_scale).clamp(0.0, 1.0);
        let post_aspect =
            (self.gpu.config.width.max(1) as f32) / (self.gpu.config.height.max(1) as f32);
        let post_u = PostUniform {
            params: [
                overlay.shader_params.post_params[0],
                overlay.shader_params.post_params[1],
                overlay.shader_params.post_params[2],
                if overlay.video_settings.show_vignette {
                    overlay.shader_params.post_params[3]
                } else {
                    0.0
                },
            ],
            texel_size: [
                1.0 / post_w as f32,
                1.0 / post_h as f32,
                if self.gpu.upscaler.is_active() {
                    1.0
                } else {
                    0.0
                },
                self.gpu.upscaler.rcas_sharpness(),
            ],
            effect_params: [
                portal_raw * dist_scale,
                nausea_raw * dist_scale,
                elapsed_secs,
                darkness_factor,
            ],
            portal_fade: [
                portal_raw,
                dist_scale,
                overlay.blindness_strength.clamp(0.0, 1.0),
                post_aspect,
            ],
        };
        self.gpu
            .queue
            .write_buffer(&world.post_uniform_buf, 0, bytemuck::bytes_of(&post_u));

        let ent = self.prepare_entity_pass_geometry(
            camera,
            unjittered_vp,
            light_view_proj,
            target_block,
            entities,
            block_entities,
            dropped_items,
            arrows,
            particles,
            precip_columns,
            lightning_bolts,
            held_item,
            overlay,
            sample_world_light,
        );
        let ui = self.prepare_ui_pass_geometry(
            camera,
            aspect,
            elapsed_secs,
            held_item,
            selected_slot,
            hotbar_icons,
            overlay,
            fade_overlay_alpha,
            fade_detail,
            ent.show_in_game_hud,
            ent.is_first_person,
            ui_hitboxes,
            chat_span_hitboxes,
        );

        let output = self.gpu.surface.get_current_texture()?;
        let color_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rustcraft-frame-encoder"),
            });

        // F32: Canonical 3D draw order:
        // 1) Terrain -> Opaque Entities -> 3D Clouds -> Water/Stained Glass -> Translucent Entities
        self.record_chunk_and_shadow_passes(
            &mut encoder,
            camera,
            light_view_proj,
            light_view_proj_far,
            overlay,
            &ent,
        );
        // 2) Particles & World Border / Outlines
        self.record_particles_and_border_pass(&mut encoder, &ent);
        // 3) First-Person Hand (isolated depth buffer)
        self.record_hand_pass(&mut encoder, ent.hand_count);
        let (write_hist_idx, post_on) = self.record_post_passes(
            &mut encoder,
            &color_view,
            cam,
            sun_dir,
            elapsed_secs,
            is_temporal,
            inv_view_proj,
            light_view_proj,
            light_view_proj_far,
            ent.entity_count,
            ent.total_translucent_count,
            overlay,
        );
        self.record_ui_pass(
            &mut encoder,
            &color_view,
            elapsed_secs,
            aspect,
            overlay,
            &ui,
        );
        self.record_paperdoll_pass(&mut encoder, &color_view, elapsed_secs, aspect, overlay);
        if let Some((win, build_ui)) = modern_ui {
            self.encode_modern_ui_pass(&mut encoder, &color_view, win, build_ui);
        }
        let screenshot_job = self.encode_screenshot_copy(&mut encoder, &output);

        let gpu_submit_t0 = std::time::Instant::now();
        self.gpu.queue.submit(std::iter::once(encoder.finish()));
        if let Some((staging, dir)) = screenshot_job {
            self.in_flight_screenshots
                .push(crate::screenshot::InFlightScreenshot::begin(
                    staging,
                    self.gpu.config.width,
                    self.gpu.config.height,
                    self.gpu.config.format,
                    dir,
                ));
        }
        self.last_gpu_submit_ms = gpu_submit_t0.elapsed().as_secs_f32() * 1000.0;
        output.present();
        self.frame_index = self.frame_index.wrapping_add(1);
        self.history_idx = write_hist_idx;
        self.last_elapsed_secs = elapsed_secs;
        self.fx_history_valid = post_on;
        if is_temporal {
            self.prev_view_proj = unjittered_vp;
            self.history_valid = true;
        } else {
            self.history_valid = false;
        }
        Ok(())
    }

    pub fn section_count(&self) -> usize {
        self.section_count
    }

    pub fn using_indirect(&self) -> bool {
        self.gpu.supports_multi_draw_indirect
    }

    /// R69 (v69): Capture live GPU/render telemetry for the F3 real-time profiler overlay.
    pub fn profiler_snapshot(
        &self,
        mesh_queue_depth: usize,
    ) -> crate::debug_overlays::ProfilerSnapshot {
        let cap = if self.arena_capacity_bytes > 0 {
            self.arena_capacity_bytes
        } else {
            self.slab_pool_bytes()
        };
        crate::debug_overlays::ProfilerSnapshot {
            draw_calls: self.last_draw_calls,
            visible_sections: self.visible_sections,
            total_sections: self.total_sections.max(self.section_count),
            arena_used_bytes: self.arena_used_bytes,
            arena_capacity_bytes: cap,
            mesh_queue_depth,
        }
    }
}

impl GpuRenderer {
    /// Lazily initialize the `egui` modern UI backend on first use.
    pub(crate) fn ensure_modern_ui(
        &mut self,
        window: &Window,
    ) -> &mut crate::ui::modern_ui::ModernUiBackend {
        if self.modern_ui.is_none() {
            self.modern_ui = Some(crate::ui::modern_ui::ModernUiBackend::new(
                window,
                &self.gpu.device,
                self.gpu.config.format,
            ));
        }
        self.modern_ui.as_mut().expect("modern_ui initialized")
    }

    /// Deliver a `winit` event (including IME) to `egui` when a modern management screen is active.
    /// Returns `true` when `egui` consumed the event and the game input handler should skip it.
    pub(crate) fn on_modern_ui_event(
        &mut self,
        window: &Window,
        event: &winit::event::WindowEvent,
    ) -> bool {
        let ui = self.ensure_modern_ui(window);
        let resp = ui.on_window_event(window, event);
        if resp.repaint {
            window.request_redraw();
        }
        resp.consumed
    }
}

#[cfg(test)]
mod slab_arena_regression_tests {
    use super::gpu_arena::FreeListAllocator;

    #[test]
    fn slab_freelist_2000_random_alloc_free_coalesces_with_zero_leak() {
        let cap: u32 = 1 << 20; // 1M elements
        let mut alloc = FreeListAllocator::new(cap);
        let mut live: Vec<(u32, u32)> = Vec::new();
        let mut rng: u64 = 0x5EED_CAFE_1234_5678;
        let next_u32 = |s: &mut u64| -> u32 {
            *s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (*s >> 32) as u32
        };

        for _ in 0..2000 {
            let do_alloc = live.is_empty() || (next_u32(&mut rng) % 100) < 55;
            if do_alloc {
                let len = (next_u32(&mut rng) % 4096) + 1;
                if let Some(offset) = alloc.alloc(len) {
                    live.push((offset, len));
                }
            } else {
                let idx = (next_u32(&mut rng) as usize) % live.len();
                let (off, len) = live.swap_remove(idx);
                alloc.free(off, len);
            }
        }

        // Release all remaining live intervals
        for (off, len) in live.drain(..) {
            alloc.free(off, len);
        }

        // Must coalesce completely back to a single full-capacity range with zero leak
        let full = alloc.alloc(cap);
        assert_eq!(
            full,
            Some(0),
            "FreeListAllocator leaked or failed to coalesce after 2000 ops"
        );
    }
}
